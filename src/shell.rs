//! `!command`: run a command in the user's shell, streaming its output, with sudo
//! support through a temporary SUDO_ASKPASS helper.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Long-running commands (package upgrades, builds) are allowed; Esc stops them.
const TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// A command run by the shell: bash, or PowerShell on Windows (`pwsh` if it is
/// installed, else the `powershell` every Windows has). With `merge`, errors go
/// through the same pipe as the output, so both come in the order they were
/// written, as in a terminal.
pub fn command(script: &str, merge: bool) -> tokio::process::Command {
    if cfg!(windows) {
        // UTF-8 out, so accents survive. The exit code: the last program's, or 1 if
        // a PowerShell command failed.
        let mut ps = String::from(
            "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)\n\
             $OutputEncoding = [Console]::OutputEncoding\n\
             $ProgressPreference = 'SilentlyContinue'\n\
             $Error.Clear()\n& {\n",
        );
        ps.push_str(script);
        ps.push_str(if merge { "\n} 2>&1 | ForEach-Object { \"$_\" }\n" } else { "\n}\n" });
        // Windows PowerShell also counts what programs write to stderr as errors.
        ps.push_str(
            "if ($LASTEXITCODE) { exit $LASTEXITCODE }\n\
             if ($Error | Where-Object { \"$($_.FullyQualifiedErrorId)\" -notlike 'NativeCommandError*' }) { exit 1 }\n",
        );
        let mut cmd = tokio::process::Command::new(powershell());
        cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded(&ps)]);
        cmd
    } else {
        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg("-c").arg(if merge { format!("exec 2>&1\n{script}") } else { script.to_string() });
        cmd
    }
}

/// A PowerShell script for `-EncodedCommand`: UTF-16 in base64, so there are no
/// quoting rules to get wrong.
pub fn encoded(script: &str) -> String {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    crate::clipboard::base64(&utf16)
}

/// `pwsh` (PowerShell 7) if it is on the PATH, else Windows PowerShell.
pub fn powershell() -> &'static str {
    static NAME: OnceLock<&str> = OnceLock::new();
    NAME.get_or_init(|| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&path).any(|d| d.join("pwsh.exe").is_file());
        if found { "pwsh" } else { "powershell" }
    })
}

/// What runs commands, for messages: "bash" or "PowerShell".
pub const NAME: &str = if cfg!(windows) { "PowerShell" } else { "bash" };

/// `sudo` with a password is for Linux and macOS; on Windows `sudo …` runs as typed.
pub fn uses_sudo(cmd: &str) -> bool {
    if cfg!(windows) {
        return false;
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(^|[\s;&|(`$])sudo(\s|$)").unwrap()).is_match(cmd)
}

/// Strip ANSI escapes and resolve carriage returns (progress bars) for display.
pub fn clean(raw: &str) -> String {
    static ANSI: OnceLock<Regex> = OnceLock::new();
    let re = ANSI.get_or_init(|| {
        Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[()][0-9A-Za-z]").unwrap()
    });
    let text = re.replace_all(raw, "").replace("\r\n", "\n");
    text.split('\n')
        .map(|l| l.rsplit('\r').find(|s| !s.is_empty()).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A private directory holding the password and a script that prints it, for
/// `sudo -A`. Removed when dropped (also when the command is stopped).
struct AskPass {
    dir: PathBuf,
}

impl AskPass {
    #[cfg(not(unix))]
    fn new(_password: &str) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    #[cfg(unix)]
    fn new(password: &str) -> std::io::Result<Self> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let base = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("synapsis-sudo-{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let me = AskPass { dir };
        let pw = me.dir.join("pw");
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&pw)?;
        f.write_all(password.as_bytes())?;
        f.write_all(b"\n")?;
        let mut s = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(me.script())?;
        write!(s, "#!/bin/sh\nexec cat '{}'\n", pw.display())?;
        Ok(me)
    }

    fn script(&self) -> PathBuf {
        self.dir.join("askpass")
    }
}

impl Drop for AskPass {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// True if sudo would ask for a password (no NOPASSWD rule / no cached credentials).
pub async fn sudo_needs_password() -> bool {
    let child = tokio::process::Command::new("sudo")
        .args(["-n", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    !matches!(tokio::time::timeout(Duration::from_secs(5), child).await, Ok(Ok(s)) if s.success())
}

pub async fn sudo_check_password(password: &str) -> bool {
    let Ok(mut child) = tokio::process::Command::new("sudo")
        .args(["-S", "-p", "", "-v"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{password}\n").as_bytes()).await;
    }
    matches!(tokio::time::timeout(Duration::from_secs(20), child.wait()).await, Ok(Ok(s)) if s.success())
}

pub struct Outcome {
    pub output: String,
    pub code: Option<i32>,
    pub timed_out: bool,
}

/// Run `command` with bash (PowerShell on Windows) in `cwd`, calling `on_chunk` with output as it arrives.
pub async fn run(
    command: &str,
    cwd: &Path,
    sudo_password: Option<&str>,
    on_chunk: impl Fn(String),
) -> Outcome {
    let askpass = match sudo_password {
        Some(pw) => match AskPass::new(pw) {
            Ok(a) => Some(a),
            Err(e) => {
                return Outcome {
                    output: crate::tr!("no se pudo preparar sudo: {e}", "could not prepare sudo: {e}"),
                    code: None,
                    timed_out: false,
                };
            }
        },
        None => None,
    };
    let mut script = String::new();
    if askpass.is_some() {
        // Every `sudo` in the command asks the helper instead of a terminal.
        script.push_str("sudo() { command sudo -A \"$@\"; }\n");
    }
    script.push_str(command);

    let mut cmd = self::command(&script, true);
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TERM", "dumb")
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .env("SYSTEMD_PAGER", "cat")
        .kill_on_drop(true);
    if let Some(a) = &askpass {
        cmd.env("SUDO_ASKPASS", a.script());
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Outcome { output: crate::tr!("no se pudo ejecutar {NAME}: {e}", "could not run {NAME}: {e}"), code: None, timed_out: false };
        }
    };
    let mut out = child.stdout.take().expect("stdout");
    let mut err = child.stderr.take().expect("stderr");
    let (mut bo, mut be) = ([0u8; 8192], [0u8; 8192]);
    let mut raw: Vec<u8> = Vec::new();
    let (mut o_done, mut e_done) = (false, false);
    let deadline = tokio::time::sleep(TIMEOUT);
    tokio::pin!(deadline);
    while !(o_done && e_done) {
        tokio::select! {
            r = out.read(&mut bo), if !o_done => match r {
                Ok(0) | Err(_) => o_done = true,
                Ok(n) => {
                    raw.extend_from_slice(&bo[..n]);
                    on_chunk(String::from_utf8_lossy(&bo[..n]).into_owned());
                }
            },
            r = err.read(&mut be), if !e_done => match r {
                Ok(0) | Err(_) => e_done = true,
                Ok(n) => {
                    raw.extend_from_slice(&be[..n]);
                    on_chunk(String::from_utf8_lossy(&be[..n]).into_owned());
                }
            },
            _ = &mut deadline => {
                let _ = child.kill().await;
                return Outcome {
                    output: clean(&String::from_utf8_lossy(&raw)),
                    code: None,
                    timed_out: true,
                };
            }
        }
    }
    let code = child.wait().await.ok().and_then(|s| s.code());
    drop(askpass);
    Outcome { output: clean(&String::from_utf8_lossy(&raw)), code, timed_out: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn detects_sudo() {
        assert!(uses_sudo("sudo pacman -Syu"));
        assert!(uses_sudo("echo x | sudo tee /etc/f"));
        assert!(uses_sudo("ls && sudo ls"));
        assert!(!uses_sudo("pseudocode"));
        assert!(!uses_sudo("echo sudoku"));
    }

    #[test]
    fn cleans_output() {
        assert_eq!(clean("\x1b[31mrojo\x1b[0m"), "rojo");
        assert_eq!(clean("10%\r50%\r100%\nfin"), "100%\nfin");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn runs_and_streams() {
        let chunks = std::sync::Mutex::new(String::new());
        let o = run("echo hola; echo error >&2; exit 3", Path::new("/tmp"), None, |c| {
            chunks.lock().unwrap().push_str(&c)
        })
        .await;
        assert_eq!(o.code, Some(3));
        assert!(o.output.contains("hola") && o.output.contains("error"));
        assert!(chunks.lock().unwrap().contains("hola"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn output_keeps_its_order() {
        let cmd = "for i in $(seq 1 200); do echo o$i; echo e$i >&2; done";
        let o = run(cmd, Path::new("/tmp"), None, |_| {}).await;
        let want: Vec<String> = (1..=200).flat_map(|i| [format!("o{i}"), format!("e{i}")]).collect();
        assert_eq!(o.output.lines().collect::<Vec<_>>(), want);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn powershell_runs_in_order() {
        let tmp = std::env::temp_dir();
        assert!(!uses_sudo("sudo winget upgrade"), "on Windows sudo runs as typed");
        let chunks = std::sync::Mutex::new(String::new());
        let o = run("Write-Output 'mañana ✓'; cmd /c \"echo error 1>&2\"; cmd /c exit 3", &tmp, None, |c| {
            chunks.lock().unwrap().push_str(&c)
        })
        .await;
        assert_eq!(o.code, Some(3), "{}", o.output);
        assert!(o.output.contains("mañana ✓") && o.output.contains("error"), "{}", o.output);
        assert!(chunks.lock().unwrap().contains("mañana"));

        // Errors and output in the order they were written.
        let cmd = "foreach ($i in 1..30) { \"o$i\"; cmd /c \"echo e$i 1>&2\" }";
        let o = run(cmd, &tmp, None, |_| {}).await;
        let want: Vec<String> = (1..=30).flat_map(|i| [format!("o{i}"), format!("e{i}")]).collect();
        assert_eq!(o.output.lines().map(str::trim).collect::<Vec<_>>(), want);
        assert_eq!(o.code, Some(0), "text in stderr alone is not a failure");

        // A PowerShell error fails; `exit` gives its code.
        assert_eq!(run("Get-Item no-existe-esto", &tmp, None, |_| {}).await.code, Some(1));
        assert_eq!(run("exit 4", &tmp, None, |_| {}).await.code, Some(4));
        assert_eq!(run("$x = 1", &tmp, None, |_| {}).await.code, Some(0));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn askpass_helper_works_and_is_removed() {
        // Use a fake `sudo` that runs the askpass program, as `sudo -A` would.
        let dir = std::env::temp_dir().join(format!("synapsis-fakesudo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let o = run(
            "command() { shift; \"$SUDO_ASKPASS\"; echo \"args:$*\"; }; sudo whoami; ls -d \"$(dirname \"$SUDO_ASKPASS\")\"; env | grep -c secreto || true",
            &dir,
            Some("secreto"),
            |_| {},
        )
        .await;
        assert!(o.output.contains("secreto"), "{}", o.output);
        assert!(o.output.contains("args:-A whoami"), "{}", o.output);
        // The password is not in the environment of the command.
        assert!(o.output.trim_end().ends_with('0'), "{}", o.output);
        let helper_dir = o.output.lines().find(|l| l.contains("synapsis-sudo-")).unwrap().trim().to_string();
        assert!(!Path::new(&helper_dir).exists(), "helper dir must be removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
