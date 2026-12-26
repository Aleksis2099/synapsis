//! `syn update`: runs the installer from GitHub when it has a newer version.

use std::cmp::Ordering;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::tr;
use tokio::io::AsyncWriteExt;

const INSTALLER: &str = if cfg!(windows) {
    "https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1"
} else {
    "https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.sh"
};
/// Redirects to `…/releases/tag/vX.Y.Z`. The Cargo.toml in `main` can be ahead
/// of it: a release takes some minutes to build.
const LATEST: &str = "https://github.com/Aleksis2099/synapsis/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub async fn run() -> Result<()> {
    let latest = latest_version(get(LATEST).await?.url().path())?;
    match compare(&latest, CURRENT)? {
        Ordering::Equal => println!("{}", tr!("Ya tienes la última versión: synapsis {CURRENT}", "You already have the latest version: synapsis {CURRENT}")),
        Ordering::Less => println!(
            "{}",
            tr!(
                "Tu versión ({CURRENT}) es más nueva que la de GitHub ({latest}). No se cambia nada.",
                "Your version ({CURRENT}) is newer than GitHub's ({latest}). Nothing changes."
            )
        ),
        Ordering::Greater => {
            println!("{}\n", tr!("Actualizando synapsis {CURRENT} → {latest}", "Updating synapsis {CURRENT} → {latest}"));
            // Downloaded whole before running it, so a cut connection can't run half a script.
            install(&get(INSTALLER).await?.text().await?).await?;
            println!("{} https://github.com/Aleksis2099/synapsis/blob/main/CHANGELOG.md", crate::lang::t("Novedades:", "What's new (in Spanish):"));
        }
    }
    Ok(())
}

async fn get(url: &str) -> Result<reqwest::Response> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?;
    let get = async { http.get(url).send().await?.error_for_status() };
    get.await.with_context(|| tr!("no se pudo consultar {url}", "could not reach {url}"))
}

async fn install(script: &str) -> Result<()> {
    let shell = crate::shell::NAME;
    // bash reads the script from its input; PowerShell gets it whole as the command.
    let mut cmd = if cfg!(windows) {
        crate::shell::command(script, false)
    } else {
        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg("-s");
        cmd
    };
    cmd.stdin(if cfg!(windows) { Stdio::null() } else { Stdio::piped() });
    // Replace this very program, wherever it was installed (PREFIX/bin/syn).
    if std::env::var_os("SYNAPSIS_PREFIX").is_none()
        && let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent().filter(|d| d.ends_with("bin"))
        && let Some(prefix) = bin.parent()
    {
        cmd.env("SYNAPSIS_PREFIX", prefix);
    }
    let mut child = cmd.spawn().with_context(|| tr!("no se pudo ejecutar {shell}", "could not run {shell}"))?;
    let sent = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(script.as_bytes()).await,
        None => Ok(()),
    };
    if !child.wait().await?.success() {
        bail!("{}", tr!("la actualización no terminó; sigues con synapsis {CURRENT}", "the update didn't finish; you still have synapsis {CURRENT}"));
    }
    Ok(sent?)
}

/// Version in the path of the latest release.
fn latest_version(path: &str) -> Result<String> {
    let (_, v) = path.rsplit_once("/releases/tag/v").context(crate::lang::t("todavía no hay ninguna versión publicada en GitHub", "there is no version published on GitHub yet"))?;
    Ok(v.to_string())
}

fn compare(a: &str, b: &str) -> Result<Ordering> {
    let parts = |v: &str| v.split('.').map(str::parse).collect::<Result<Vec<u64>, _>>();
    let parse = |v: &str| parts(v).with_context(|| tr!("versión no válida: {v}", "invalid version: {v}"));
    Ok(parse(a)?.cmp(&parse(b)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(latest_version("/Aleksis2099/synapsis/releases/tag/v0.8.0").unwrap(), "0.8.0");
        assert!(latest_version("/Aleksis2099/synapsis/releases").is_err());
        assert_eq!(compare("0.10.0", "0.9.3").unwrap(), Ordering::Greater);
        assert_eq!(compare("0.6.0", "0.6.0").unwrap(), Ordering::Equal);
        assert_eq!(compare("0.5.9", "0.6.0").unwrap(), Ordering::Less);
        assert!(compare("x", "0.6.0").is_err());
    }
}
