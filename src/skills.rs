//! Skills: folders with a SKILL.md in ~/.config/synapsis/skills/.
//! Nothing is sent to the model unless the user calls one with `/name`, and then
//! only in that message.

use std::path::{Path, PathBuf};

use crate::config::config_dir;

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
}

pub fn skills_dir() -> PathBuf {
    config_dir().join("skills")
}

/// Every `<dir>/SKILL.md` under `root` (symlinked folders included).
pub fn discover_in(root: &Path) -> Vec<Skill> {
    let mut out: Vec<Skill> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let dir = e.path();
            let text = std::fs::read_to_string(dir.join("SKILL.md")).ok()?;
            let (meta, _) = split_frontmatter(&text);
            let folder = e.file_name().to_string_lossy().to_string();
            let name = field(meta, "name").filter(|n| !n.is_empty()).unwrap_or(folder);
            let name: String = name.chars().filter(|c| !c.is_whitespace()).collect();
            Some(Skill { name, description: field(meta, "description").unwrap_or_default(), dir })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

/// (frontmatter, body). Without a `---` header the whole file is the body.
fn split_frontmatter(text: &str) -> (&str, &str) {
    let t = text.trim_start_matches('\u{feff}');
    let Some(rest) = t.strip_prefix("---") else { return ("", t) };
    let rest = rest.trim_start_matches(['\r', '\n']);
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (&rest[..offset], &rest[offset + line.len()..]);
        }
        offset += line.len();
    }
    ("", t)
}

/// A top-level YAML scalar, including folded (`>`) and literal (`|`) blocks.
fn field(meta: &str, key: &str) -> Option<String> {
    let lines: Vec<&str> = meta.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(v) = line.strip_prefix(key).and_then(|r| r.strip_prefix(':')) else { continue };
        let v = v.trim();
        if v.is_empty() || v.starts_with('>') || v.starts_with('|') {
            let block: Vec<&str> = lines[i + 1..]
                .iter()
                .take_while(|l| l.starts_with(' ') || l.starts_with('\t') || l.is_empty())
                .map(|l| l.trim())
                .collect();
            return Some(block.join(" ").trim().to_string());
        }
        let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(v);
        let v = v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')).unwrap_or(v);
        return Some(v.to_string());
    }
    None
}

impl Skill {
    /// The instructions block sent to the model with the user's message.
    pub fn load(&self) -> std::io::Result<String> {
        let text = std::fs::read_to_string(self.dir.join("SKILL.md"))?;
        let (_, body) = split_frontmatter(&text);
        Ok(format!(
            "<skill name=\"{}\">\nThe user invoked this skill for this request. Follow its instructions.\n\
             Skill folder: {} (relative paths in the skill are relative to it; read the files it mentions with read_file when needed).\n\n{}\n</skill>",
            self.name,
            self.dir.display(),
            body.trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_skills() {
        let root = std::env::temp_dir().join(format!("synapsis-skills-{}", std::process::id()));
        let a = root.join("uno");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(
            a.join("SKILL.md"),
            "---\nname: mi-skill\ndescription: >\n  Hace cosas\n  útiles.\n---\n# Cuerpo\nPaso 1",
        )
        .unwrap();
        let b = root.join("sin-cabecera");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("SKILL.md"), "Solo texto").unwrap();
        std::fs::create_dir_all(root.join("vacia")).unwrap();

        let s = discover_in(&root);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "mi-skill");
        assert_eq!(s[0].description, "Hace cosas útiles.");
        assert_eq!(s[1].name, "sin-cabecera");
        let body = s[0].load().unwrap();
        assert!(body.contains("Paso 1") && !body.contains("description:"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
