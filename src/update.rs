//! `syn update`: runs the installer from GitHub when it has a newer version.

use std::cmp::Ordering;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::AsyncWriteExt;

const RAW: &str = "https://raw.githubusercontent.com/Aleksis2099/synapsis/main";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub async fn run() -> Result<()> {
    let latest = latest_version(&download("Cargo.toml").await?)?;
    match compare(&latest, CURRENT)? {
        Ordering::Equal => println!("Ya tienes la última versión: synapsis {CURRENT}"),
        Ordering::Less => println!("Tu versión ({CURRENT}) es más nueva que la de GitHub ({latest}). No se cambia nada."),
        Ordering::Greater => {
            println!("Actualizando synapsis {CURRENT} → {latest}\n");
            // Downloaded whole before running it, so a cut connection can't run half a script.
            install(&download("install.sh").await?).await?;
            println!("Novedades: https://github.com/Aleksis2099/synapsis/blob/main/CHANGELOG.md");
        }
    }
    Ok(())
}

async fn download(file: &str) -> Result<String> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?;
    let get = async { http.get(format!("{RAW}/{file}")).send().await?.error_for_status()?.text().await };
    get.await.with_context(|| format!("no se pudo descargar {file} de GitHub"))
}

async fn install(script: &str) -> Result<()> {
    let mut cmd = tokio::process::Command::new("bash");
    cmd.arg("-s").stdin(Stdio::piped());
    // Replace this very program, wherever it was installed (PREFIX/bin/syn).
    if std::env::var_os("SYNAPSIS_PREFIX").is_none()
        && let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent().filter(|d| d.ends_with("bin"))
        && let Some(prefix) = bin.parent()
    {
        cmd.env("SYNAPSIS_PREFIX", prefix);
    }
    let mut child = cmd.spawn().context("no se pudo ejecutar bash")?;
    let mut stdin = child.stdin.take().context("no se pudo ejecutar bash")?;
    let sent = stdin.write_all(script.as_bytes()).await;
    drop(stdin);
    if !child.wait().await?.success() {
        bail!("la actualización no terminó; sigues con synapsis {CURRENT}");
    }
    Ok(sent?)
}

fn latest_version(manifest: &str) -> Result<String> {
    let t: toml::Table = manifest.parse().context("Cargo.toml de GitHub no válido")?;
    let v = t.get("package").and_then(|p| p.get("version")).and_then(|v| v.as_str());
    Ok(v.context("GitHub no indica la versión")?.to_string())
}

fn compare(a: &str, b: &str) -> Result<Ordering> {
    let parts = |v: &str| v.split('.').map(str::parse).collect::<Result<Vec<u64>, _>>();
    let parse = |v: &str| parts(v).with_context(|| format!("versión no válida: {v}"));
    Ok(parse(a)?.cmp(&parse(b)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(latest_version(include_str!("../Cargo.toml")).unwrap(), CURRENT);
        assert!(latest_version("404: Not Found").is_err());
        assert_eq!(compare("0.10.0", "0.9.3").unwrap(), Ordering::Greater);
        assert_eq!(compare("0.6.0", "0.6.0").unwrap(), Ordering::Equal);
        assert_eq!(compare("0.5.9", "0.6.0").unwrap(), Ordering::Less);
        assert!(compare("x", "0.6.0").is_err());
    }
}
