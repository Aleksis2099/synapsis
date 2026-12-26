//! `@ruta`: tag files or folders in a message; their contents go with that message.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

const MAX_FILES: usize = 20_000;
const MAX_FILE_BYTES: usize = 200_000;
const MAX_TOTAL_BYTES: usize = 600_000;

/// Files and folders under `root` (relative, folders end with '/'), .gitignore respected.
pub fn scan(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in ignore::WalkBuilder::new(root).hidden(true).max_depth(Some(12)).build().flatten() {
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let mut s = rel.to_string_lossy().to_string();
        // With `/` on Windows too, as you type it (Windows takes it as well).
        if cfg!(windows) {
            s = s.replace('\\', "/");
        }
        if entry.file_type().is_some_and(|t| t.is_dir()) {
            s.push('/');
        }
        out.push(s);
        if out.len() >= MAX_FILES {
            break;
        }
    }
    out
}

/// Best matches for `query`, best first.
pub fn rank(files: &[String], query: &str, limit: usize) -> Vec<String> {
    let q = query.to_lowercase();
    let mut scored: Vec<(u8, usize, &String)> = files
        .iter()
        .filter_map(|f| {
            let lower = f.to_lowercase();
            if lower == q {
                return None; // the folder you are already in
            }
            let name = lower.trim_end_matches('/').rsplit('/').next().unwrap_or(&lower);
            let score = if q.is_empty() {
                // No query: shallow entries first.
                if f.trim_end_matches('/').contains('/') { 4 } else { 0 }
            } else if lower.starts_with(&q) || name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else if lower.contains(&q) {
                2
            } else if is_subsequence(&q, &lower) {
                3
            } else {
                return None;
            };
            Some((score, f.len(), f))
        })
        .collect();
    scored.sort();
    scored.into_iter().take(limit).map(|(_, _, f)| f.clone()).collect()
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

pub fn resolve(cwd: &Path, p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { cwd.join(pb) }
}

/// `@tokens` in `text` that name an existing file or folder (as written).
pub fn find(text: &str, cwd: &Path) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:^|\s)@(\S+)").unwrap());
    let mut out: Vec<String> = Vec::new();
    for c in re.captures_iter(text) {
        let mut tok = c[1].to_string();
        // Allow "mira @src/main.rs, por favor".
        while !resolve(cwd, &tok).exists() && tok.ends_with([',', ';', ':', ')', '!', '?', '.', '"', '\'']) {
            tok.pop();
        }
        if !tok.is_empty() && resolve(cwd, &tok).exists() && !out.contains(&tok) {
            out.push(tok);
        }
    }
    out
}

/// The context block with the tagged files' contents (or folder listings).
pub fn build_context(tags: &[String], cwd: &Path) -> (String, Vec<String>) {
    let mut body = String::from("[The user tagged these files in their message; their current contents follow.]\n");
    let mut warnings = Vec::new();
    let mut total = 0;
    for tag in tags {
        let path = resolve(cwd, tag);
        if path.is_dir() {
            let mut entries: Vec<String> = std::fs::read_dir(&path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    if e.path().is_dir() { n + "/" } else { n }
                })
                .collect();
            entries.sort();
            entries.truncate(300);
            body.push_str(&format!("<folder path=\"{tag}\">\n{}\n</folder>\n", entries.join("\n")));
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                warnings.push(format!("@{tag}: {e}"));
                continue;
            }
        };
        if bytes.iter().take(8000).any(|&b| b == 0) {
            warnings.push(crate::tr!("@{tag} es binario: no se envía", "@{tag} is binary: not sent"));
            body.push_str(&format!("<file path=\"{tag}\">(binary file, not included)</file>\n"));
            continue;
        }
        let room = MAX_TOTAL_BYTES.saturating_sub(total).min(MAX_FILE_BYTES);
        let mut text = String::from_utf8_lossy(&bytes).to_string();
        let mut note = String::new();
        if text.len() > room {
            let mut cut = room;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            note = format!("\n[… truncated: only the first {} KB are included]", cut / 1024);
            warnings.push(crate::tr!("@{tag} es grande: se envían los primeros {} KB", "@{tag} is big: only its first {} KB are sent", cut / 1024));
        }
        total += text.len();
        body.push_str(&format!("<file path=\"{tag}\">\n{}{note}\n</file>\n", text.trim_end()));
    }
    (body, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_ranking() {
        let root = std::env::temp_dir().join(format!("synapsis-mentions-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(root.join("README.md"), "hola").unwrap();

        let files = scan(&root);
        assert!(files.contains(&"src/".to_string()) && files.contains(&"src/main.rs".to_string()));
        assert_eq!(rank(&files, "main", 5)[0], "src/main.rs");
        assert_eq!(rank(&files, "cargo", 5)[0], "Cargo.toml");
        assert_eq!(rank(&files, "smr", 5), vec!["src/main.rs"], "subsequence match");

        let tags = find("mira @src/main.rs, y @noexiste y @src/ y correo@x.com", &root);
        assert_eq!(tags, vec!["src/main.rs", "src/"]);
        let (body, warn) = build_context(&tags, &root);
        assert!(warn.is_empty());
        assert!(body.contains("<file path=\"src/main.rs\">\nfn main() {}\n</file>"));
        assert!(body.contains("<folder path=\"src/\">\nmain.rs\n</folder>"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
