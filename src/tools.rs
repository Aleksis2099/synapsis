//! Tools available to the model in agent mode.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};

use crate::llm::ToolSpec;

const MAX_OUTPUT: usize = 30_000;

pub fn specs() -> Vec<ToolSpec> {
    let t = |name: &str, description: &str, parameters: Value| ToolSpec {
        name: name.into(),
        description: description.into(),
        parameters,
    };
    vec![
        t(
            "list_dir",
            "List the entries of a directory (directories end with '/').",
            json!({"type": "object", "properties": {
                "path": {"type": "string", "description": "Directory path; defaults to the working directory."}
            }}),
        ),
        t(
            "glob",
            "Find files whose path matches a glob pattern such as '**/*.rs' or 'src/*.toml'. Respects .gitignore.",
            json!({"type": "object", "properties": {
                "pattern": {"type": "string", "description": "Glob pattern, matched against paths relative to `path`."},
                "path": {"type": "string", "description": "Directory to search in; defaults to the working directory."}
            }, "required": ["pattern"]}),
        ),
        t(
            "grep",
            "Search file contents with a regular expression. Returns matching lines as path:line: text. Respects .gitignore.",
            json!({"type": "object", "properties": {
                "pattern": {"type": "string", "description": "Regular expression (Rust regex syntax)."},
                "path": {"type": "string", "description": "File or directory to search; defaults to the working directory."},
                "include": {"type": "string", "description": "Optional glob to filter files, e.g. '*.py'."},
                "ignore_case": {"type": "boolean"}
            }, "required": ["pattern"]}),
        ),
        t(
            "read_file",
            "Read a text file. Returns lines prefixed with their line numbers.",
            json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "offset": {"type": "integer", "description": "First line to read (1-based)."},
                "limit": {"type": "integer", "description": "Maximum number of lines (default 2000)."}
            }, "required": ["path"]}),
        ),
        t(
            "edit_file",
            "Replace an exact string in a file. `old_string` must match exactly (including whitespace) and be unique unless replace_all is true. Read the file first.",
            json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"},
                "replace_all": {"type": "boolean"}
            }, "required": ["path", "old_string", "new_string"]}),
        ),
        t(
            "write_file",
            "Create or overwrite a file with the given content. Parent directories are created.",
            json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "content": {"type": "string"}
            }, "required": ["path", "content"]}),
        ),
        t(
            SHELL_TOOL,
            if cfg!(windows) {
                "Run a PowerShell command in the working directory and return stdout, stderr and the exit code. No stdin is available; do not start interactive programs or servers that never exit."
            } else {
                "Run a shell command with bash in the working directory and return stdout, stderr and the exit code. No stdin is available; do not start interactive programs or servers that never exit."
            },
            json!({"type": "object", "properties": {
                "command": {"type": "string"},
                "timeout_secs": {"type": "integer", "description": "Default 120, max 600."}
            }, "required": ["command"]}),
        ),
        t(
            ASK_USER,
            "Ask the user one question when you need a decision only they can make before going on (which approach, \
             the scope, a preference). Give 2 to 4 short options; the user picks one or writes their own answer, which \
             comes back as the result. Don't use it for what you can find out yourself, or to ask permission for tools.",
            json!({"type": "object", "properties": {
                "question": {"type": "string"},
                "options": {"type": "array", "items": {"type": "string"}, "description": "2 to 4 short choices."}
            }, "required": ["question", "options"]}),
        ),
        t(
            EXPLORE,
            "Send a read-only explorer to search the project for you, in its own context: it can list, glob, grep \
             and read files, and returns only a short report (paths, line numbers, the answer). Use it for broad \
             searches in large projects, so your context stays small. Describe exactly what to find out.",
            json!({"type": "object", "properties": {
                "task": {"type": "string", "description": "What to find out, e.g. 'Where is login validated, and how?'"}
            }, "required": ["task"]}),
        ),
        t(
            TODO,
            "Keep a checklist for a task with 3 or more steps, shown to the user. Each call replaces the whole list: \
             send every task with `done` true or false. Write it when you start and update it as you finish steps.",
            json!({"type": "object", "properties": {
                "items": {"type": "array", "items": {"type": "object", "properties": {
                    "task": {"type": "string"},
                    "done": {"type": "boolean"}
                }, "required": ["task", "done"]}}
            }, "required": ["items"]}),
        ),
    ]
}

/// The tool that runs commands. On Windows it has another name, so the model
/// writes PowerShell and not bash.
pub const SHELL_TOOL: &str = if cfg!(windows) { "powershell" } else { "bash" };

/// The tool that asks the user a question with options.
pub const ASK_USER: &str = "ask_user";

/// The agent's checklist for long tasks.
pub const TODO: &str = "todo";

/// The read-only subagent, and the tools it may use.
pub const EXPLORE: &str = "explore";
pub const READ_TOOLS: [&str; 4] = ["list_dir", "glob", "grep", "read_file"];

/// The tasks of a `todo` call, and whether each is done.
pub fn todo_items(args: &Value) -> Vec<(String, bool)> {
    args.get("items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|i| Some((i.get("task")?.as_str()?.trim().to_string(), i.get("done").and_then(Value::as_bool).unwrap_or(false))))
                .filter(|(t, _)| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn todo(args: &Value) -> Result<String, String> {
    let items = todo_items(args);
    if items.is_empty() {
        return Err("`items` is empty: give the tasks as [{\"task\": \"…\", \"done\": false}]".into());
    }
    Ok(items.iter().map(|(t, d)| format!("{} {t}", if *d { "☑" } else { "☐" })).collect::<Vec<_>>().join("\n"))
}

/// The question and its options (empty ones left out, at most 4).
pub fn question(args: &Value) -> (String, Vec<String>) {
    let options = args
        .get("options")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|o| !o.is_empty()).map(String::from).take(4).collect())
        .unwrap_or_default();
    (s(args, "question").trim().to_string(), options)
}

pub fn needs_approval(name: &str) -> bool {
    matches!(name, "write_file" | "edit_file" | SHELL_TOOL)
}

/// True if the call edits a file inside `cwd`, following symlinks. `.git` is left
/// out because its hooks and config can run commands.
pub fn edits_project_file(name: &str, args: &Value, cwd: &Path) -> bool {
    if !matches!(name, "write_file" | "edit_file") || s(args, "path").trim().is_empty() {
        return false;
    }
    let path = resolve(cwd, s(args, "path"));
    if path.components().any(|c| c == std::path::Component::ParentDir) {
        return false;
    }
    let Ok(root) = cwd.canonicalize() else { return false };
    // New files: check the closest folder that exists. A dangling symlink counts
    // as existing, and then fails to canonicalize.
    let Some(base) = path.ancestors().find(|p| p.symlink_metadata().is_ok()) else { return false };
    let Ok(real) = base.canonicalize() else { return false };
    let Ok(rest) = path.strip_prefix(base) else { return false };
    let full = real.join(rest);
    full.strip_prefix(&root)
        .is_ok_and(|rel| !rel.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")))
}

fn s<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub fn resolve(cwd: &Path, p: &str) -> PathBuf {
    let p = p.trim();
    if p.is_empty() || p == "." {
        return cwd.to_path_buf();
    }
    if let Some(rest) = p.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { cwd.join(pb) }
}

/// One-line description of a call for the transcript.
pub fn summarize(name: &str, args: &Value) -> String {
    let one_line = |t: &str| {
        let first = t.lines().next().unwrap_or_default();
        let more = if t.lines().count() > 1 { " …" } else { "" };
        format!("{first}{more}")
    };
    match name {
        SHELL_TOOL => one_line(s(args, "command")),
        ASK_USER => one_line(s(args, "question")),
        EXPLORE => format!("«{}»", one_line(s(args, "task"))),
        "grep" => {
            let mut out = format!("/{}/", s(args, "pattern"));
            if !s(args, "path").is_empty() {
                out += &format!("{}{}", crate::lang::t(" en ", " in "), s(args, "path"));
            }
            if !s(args, "include").is_empty() {
                out += &format!(" ({})", s(args, "include"));
            }
            out
        }
        "glob" => s(args, "pattern").to_string(),
        "web_search" => format!("«{}»", s(args, "query")),
        "web_fetch" => s(args, "url").to_string(),
        "list_dir" => {
            let p = s(args, "path");
            if p.is_empty() { ".".into() } else { p.into() }
        }
        "write_file" => crate::tr!("{} ({} líneas)", "{} ({} lines)", s(args, "path"), s(args, "content").lines().count()),
        TODO => {
            let items = todo_items(args);
            let done = items.iter().filter(|(_, d)| *d).count();
            crate::tr!("{done}/{} hechas", "{done}/{} done", items.len())
        }
        _ => s(args, "path").to_string(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    Plain,
    Add,
    Del,
    Dim,
}

/// Lines shown in the approval dialog.
pub fn preview(name: &str, args: &Value) -> Vec<(PreviewKind, String)> {
    use PreviewKind::*;
    let mut out = Vec::new();
    match name {
        SHELL_TOOL => {
            for l in s(args, "command").lines() {
                out.push((Plain, format!("$ {l}")));
            }
        }
        "edit_file" => {
            out.push((Dim, crate::tr!("Archivo: {}", "File: {}", s(args, "path"))));
            for l in s(args, "old_string").lines() {
                out.push((Del, format!("- {l}")));
            }
            for l in s(args, "new_string").lines() {
                out.push((Add, format!("+ {l}")));
            }
            if args.get("replace_all").and_then(Value::as_bool) == Some(true) {
                out.push((Dim, crate::lang::t("(todas las apariciones)", "(every occurrence)").into()));
            }
        }
        "write_file" => {
            out.push((Dim, crate::tr!("Archivo: {}", "File: {}", s(args, "path"))));
            for l in s(args, "content").lines() {
                out.push((Add, format!("+ {l}")));
            }
        }
        _ => out.push((Plain, serde_json::to_string_pretty(args).unwrap_or_default())),
    }
    out
}

fn truncate_middle(text: String) -> String {
    if text.len() <= MAX_OUTPUT {
        return text;
    }
    let mut head_end = MAX_OUTPUT / 2;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = text.len() - MAX_OUTPUT / 2;
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    crate::tr!(
        "{}\n\n[… {} bytes omitidos …]\n\n{}",
        "{}\n\n[… {} bytes left out …]\n\n{}",
        &text[..head_end],
        tail_start - head_end,
        &text[tail_start..]
    )
}

pub async fn execute(name: &str, args: Value, cwd: PathBuf) -> Result<String, String> {
    let res = match name {
        SHELL_TOOL => bash(&args, &cwd).await,
        "read_file" | "write_file" | "edit_file" | "list_dir" | "glob" | "grep" => {
            let name = name.to_string();
            tokio::task::spawn_blocking(move || match name.as_str() {
                "read_file" => read_file(&args, &cwd),
                "write_file" => write_file(&args, &cwd),
                "edit_file" => edit_file(&args, &cwd),
                "list_dir" => list_dir(&args, &cwd),
                "glob" => glob(&args, &cwd),
                _ => grep(&args, &cwd),
            })
            .await
            .map_err(|e| e.to_string())?
        }
        TODO => todo(&args),
        other => Err(format!("Unknown tool: {other}")),
    };
    res.map(truncate_middle)
}

fn read_file(args: &Value, cwd: &Path) -> Result<String, String> {
    let path = resolve(cwd, s(args, "path"));
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Err(crate::tr!("{} parece un archivo binario", "{} looks like a binary file", path.display()));
    }
    let text = String::from_utf8_lossy(&bytes);
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(2000) as usize;
    let total = text.lines().count();
    let mut out = String::new();
    for (i, line) in text.lines().enumerate().skip(offset - 1).take(limit) {
        let line: String = line.chars().take(2000).collect();
        out.push_str(&format!("{:>6}\t{}\n", i + 1, line));
    }
    if total == 0 {
        out.push_str(crate::lang::t("(archivo vacío)", "(empty file)"));
    } else if offset - 1 + limit < total {
        out.push_str(&crate::tr!(
            "… ({} líneas más; usa offset para seguir leyendo)",
            "… ({} more lines; use offset to keep reading)",
            total - (offset - 1 + limit)
        ));
    }
    Ok(out)
}

fn write_file(args: &Value, cwd: &Path) -> Result<String, String> {
    let rel = s(args, "path");
    if rel.is_empty() {
        return Err("Missing `path`".into());
    }
    let path = resolve(cwd, rel);
    let content = s(args, "content");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let existed = path.exists();
    // Keep Windows line endings when the file had them.
    let crlf = existed && std::fs::read_to_string(&path).is_ok_and(|t| t.contains("\r\n")) && !content.contains('\r');
    let content = if crlf { content.replace('\n', "\r\n") } else { content.to_string() };
    let content = content.as_str();
    std::fs::write(&path, content).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(crate::tr!(
        "{} {} ({} líneas, {} bytes)",
        "{} {} ({} lines, {} bytes)",
        if existed { crate::lang::t("Sobrescrito", "Overwrote") } else { crate::lang::t("Creado", "Created") },
        path.display(),
        content.lines().count(),
        content.len()
    ))
}

fn edit_file(args: &Value, cwd: &Path) -> Result<String, String> {
    let path = resolve(cwd, s(args, "path"));
    let old = s(args, "old_string");
    let new = s(args, "new_string");
    let all = args.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if old.is_empty() {
        return Err("`old_string` is empty; use write_file to create files".into());
    }
    // Models write `\n`; files from Windows have `\r\n`.
    let (old, new) = if !text.contains(old) && text.contains("\r\n") && !old.contains('\r') {
        (old.replace('\n', "\r\n"), new.replace('\n', "\r\n"))
    } else {
        (old.to_string(), new.to_string())
    };
    let (old, new) = (old.as_str(), new.as_str());
    let count = text.matches(old).count();
    if count == 0 {
        // The same lines with different spaces at their ends: fine if there is only one place.
        if let Some((a, b)) = loose_match(&text, old) {
            let new = if old.ends_with('\n') { new.strip_suffix('\n').map(|n| n.strip_suffix('\r').unwrap_or(n)).unwrap_or(new) } else { new };
            let updated = format!("{}{new}{}", &text[..a], &text[b..]);
            std::fs::write(&path, updated).map_err(|e| e.to_string())?;
            return Ok(crate::tr!("Editado {} (1 reemplazo)", "Edited {} (1 replacement)", path.display()));
        }
        return Err(format!(
            "`old_string` not found in {}. Read the file again and copy the text exactly.",
            path.display()
        ));
    }
    if count > 1 && !all {
        return Err(format!(
            "`old_string` appears {count} times in {}. Add more context to make it unique, or set replace_all.",
            path.display()
        ));
    }
    let updated = if all { text.replace(old, new) } else { text.replacen(old, new, 1) };
    std::fs::write(&path, updated).map_err(|e| e.to_string())?;
    Ok(crate::tr!("Editado {} ({} reemplazo(s))", "Edited {} ({} replacement(s))", path.display(), if all { count } else { 1 }))
}

/// Where `old` is in `text` if lines may differ in trailing spaces: the byte range from the
/// start of the first line to the end of the last one (without its line ending). Only when
/// there is exactly one such place.
fn loose_match(text: &str, old: &str) -> Option<(usize, usize)> {
    let want: Vec<&str> = old.lines().map(str::trim_end).collect();
    if want.is_empty() || want.iter().all(|l| l.is_empty()) {
        return None;
    }
    let mut lines = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        lines.push((at, l.trim_end_matches(['\n', '\r'])));
        at += l.len();
    }
    let found: Vec<usize> = (0..lines.len().saturating_sub(want.len() - 1))
        .filter(|&i| want.iter().enumerate().all(|(k, w)| lines[i + k].1.trim_end() == *w))
        .collect();
    let [i] = found[..] else { return None };
    let (start, _) = lines[i];
    let (last_at, last) = lines[i + want.len() - 1];
    Some((start, last_at + last.len()))
}

fn list_dir(args: &Value, cwd: &Path) -> Result<String, String> {
    let path = resolve(cwd, s(args, "path"));
    let mut entries: Vec<String> = std::fs::read_dir(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .filter_map(|e| e.ok())
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { name + "/" } else { name }
        })
        .collect();
    entries.sort_by_key(|e| (!e.ends_with('/'), e.to_lowercase()));
    let total = entries.len();
    entries.truncate(500);
    let mut out = entries.join("\n");
    if total > 500 {
        out.push_str(&crate::tr!("\n… ({} entradas más)", "\n… ({} more entries)", total - 500));
    }
    if out.is_empty() {
        out = crate::lang::t("(directorio vacío)", "(empty directory)").into();
    }
    Ok(out)
}

fn walker(root: &Path) -> ignore::Walk {
    ignore::WalkBuilder::new(root).hidden(true).git_ignore(true).build()
}

fn glob(args: &Value, cwd: &Path) -> Result<String, String> {
    let root = resolve(cwd, s(args, "path"));
    let matcher = globset::Glob::new(s(args, "pattern"))
        .map_err(|e| e.to_string())?
        .compile_matcher();
    let mut out = Vec::new();
    for entry in walker(&root).filter_map(|e| e.ok()) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let rel = entry.path().strip_prefix(&root).unwrap_or(entry.path());
        if matcher.is_match(rel) {
            out.push(rel.display().to_string());
            if out.len() >= 500 {
                out.push(crate::lang::t("… (resultados truncados a 500)", "… (results cut at 500)").into());
                break;
            }
        }
    }
    if out.is_empty() {
        return Ok(crate::lang::t("Sin coincidencias", "No matches").into());
    }
    Ok(out.join("\n"))
}

fn grep(args: &Value, cwd: &Path) -> Result<String, String> {
    let root = resolve(cwd, s(args, "path"));
    let re = regex::RegexBuilder::new(s(args, "pattern"))
        .case_insensitive(args.get("ignore_case").and_then(Value::as_bool).unwrap_or(false))
        .build()
        .map_err(|e| e.to_string())?;
    let include = match s(args, "include") {
        "" => None,
        g => Some(globset::Glob::new(g).map_err(|e| e.to_string())?.compile_matcher()),
    };
    let base = if root.is_file() { root.parent().unwrap_or(&root).to_path_buf() } else { root.clone() };
    let mut out = Vec::new();
    'files: for entry in walker(&root).filter_map(|e| e.ok()) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
        if let Some(m) = &include
            && !m.is_match(rel)
            && !entry.path().file_name().is_some_and(|n| m.is_match(n))
        {
            continue;
        }
        if entry.metadata().map(|m| m.len() > 4_000_000).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else { continue };
        if bytes.iter().take(8000).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                let line: String = line.trim_end().chars().take(300).collect();
                out.push(format!("{}:{}: {}", rel.display(), i + 1, line));
                if out.len() >= 300 {
                    out.push(crate::lang::t("… (resultados truncados a 300)", "… (results cut at 300)").into());
                    break 'files;
                }
            }
        }
    }
    if out.is_empty() {
        return Ok(crate::lang::t("Sin coincidencias", "No matches").into());
    }
    Ok(out.join("\n"))
}

async fn bash(args: &Value, cwd: &Path) -> Result<String, String> {
    let command = s(args, "command");
    if command.trim().is_empty() {
        return Err("Missing `command`".into());
    }
    let secs = args.get("timeout_secs").and_then(Value::as_u64).unwrap_or(120).clamp(1, 600);
    let child = crate::shell::command(command, false)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TERM", "dumb")
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| crate::tr!("no se pudo ejecutar {}: {e}", "could not run {}: {e}", crate::shell::NAME))?;
    match tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await {
        Err(_) => Err(crate::tr!("El comando superó el tiempo límite de {secs}s y se detuvo", "The command went over the {secs}s time limit and was stopped")),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str("[stderr]\n");
                text.push_str(&err);
            }
            let code = out.status.code().map(|c| c.to_string()).unwrap_or(crate::lang::t("señal", "signal").into());
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!("[exit code: {code}]"));
            if out.status.success() { Ok(text) } else { Err(text) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn todo_list() {
        let args = json!({"items": [{"task": "Leer el código", "done": true}, {"task": "Escribir tests", "done": false}, {"task": " "}]});
        let out = execute(TODO, args.clone(), std::env::temp_dir()).await.unwrap();
        assert_eq!(out, "☑ Leer el código\n☐ Escribir tests");
        assert_eq!(summarize(TODO, &args), "1/2 hechas");
        assert!(!needs_approval(TODO));
        assert!(execute(TODO, json!({"items": []}), std::env::temp_dir()).await.is_err());
        assert!(specs().iter().any(|s| s.name == TODO));
    }

    #[test]
    fn tolerant_edits() {
        let dir = std::env::temp_dir().join(format!("synapsis-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        let edit = |old: &str, new: &str| edit_file(&json!({"path": "a.txt", "old_string": old, "new_string": new}), &dir);
        let read = || std::fs::read_to_string(&file).unwrap();

        // A file from Windows (\r\n) edited with \n.
        std::fs::write(&file, "uno\r\ndos\r\ntres\r\n").unwrap();
        edit("uno\ndos\n", "UNO\nDOS\n").unwrap();
        assert_eq!(read(), "UNO\r\nDOS\r\ntres\r\n");
        // write_file keeps its line endings.
        write_file(&json!({"path": "a.txt", "content": "x\ny\n"}), &dir).unwrap();
        assert_eq!(read(), "x\r\ny\r\n");

        // Spaces at the end of lines don't matter, when the place is unique.
        std::fs::write(&file, "fn a() {  \n    1\t\n}\nfn b() {}\n").unwrap();
        edit("fn a() {\n    1\n}\n", "fn a() {\n    2\n}\n").unwrap();
        assert_eq!(read(), "fn a() {\n    2\n}\nfn b() {}\n");
        // Two such places, or none: the usual error.
        std::fs::write(&file, "x \ny\nx\t\ny\n").unwrap();
        assert!(edit("x\ny", "z").unwrap_err().contains("not found"));
        assert!(edit("nada", "z").unwrap_err().contains("not found"));
        assert_eq!(read(), "x \ny\nx\t\ny\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
