//! Copy to the system clipboard: pbcopy (macOS), wl-copy / xclip / xsel, or OSC 52 as a fallback.

use std::io::Write;
use std::process::{Command, Stdio};

#[cfg(test)]
thread_local! {
    /// What tests "copied" (they must not touch the real clipboard).
    pub static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// pbcopy and pbpaste mangle accents without a UTF-8 locale.
pub const UTF8: Option<(&str, &str)> = if cfg!(target_os = "macos") { Some(("LC_CTYPE", "UTF-8")) } else { None };

pub fn copy(text: &str) -> &'static str {
    #[cfg(test)]
    {
        LAST.with(|l| *l.borrow_mut() = text.to_string());
        return "test";
    }
    #[allow(unreachable_code)]
    let tools: [(&'static str, &[&str]); 4] = [
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (cmd, args) in tools {
        let usable = match cmd {
            "pbcopy" => cfg!(target_os = "macos"),
            "wl-copy" => std::env::var_os("WAYLAND_DISPLAY").is_some(),
            _ => std::env::var_os("DISPLAY").is_some(),
        };
        if !usable {
            continue;
        }
        let Ok(mut child) = Command::new(cmd)
            .args(args)
            .envs(UTF8)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return cmd;
        }
    }
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = out.flush();
    "OSC 52"
}

/// Also set the "primary" selection (paste with the middle mouse button).
pub fn copy_primary(text: &str) {
    if cfg!(test) || cfg!(target_os = "macos") {
        return; // macOS has no primary selection
    }
    let (cmd, args): (&str, &[&str]) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-copy", &["--primary"])
    } else if std::env::var_os("DISPLAY").is_some() {
        ("xclip", &["-selection", "primary"])
    } else {
        return;
    };
    if let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}
