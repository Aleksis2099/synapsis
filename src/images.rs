//! Images pasted into a message: read from the clipboard (Ctrl+V) or from a
//! pasted file path, stored under `~/.local/share/synapsis/images/`, and sent
//! base64-encoded to models that accept images.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use ratatui::style::{Color, Style};
use ratatui::text::Span;

pub const MAX_BYTES: usize = 20 * 1024 * 1024;
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/// Image type from the first bytes of the file.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn ext(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}

pub fn dir() -> PathBuf {
    crate::config::data_dir().join("images")
}

/// Save image bytes and return the stored file's path.
pub fn store(bytes: &[u8]) -> Result<PathBuf> {
    let Some(mime) = sniff(bytes) else {
        bail!("{}", crate::lang::t("formato no soportado (usa PNG, JPEG, WebP o GIF)", "format not supported (use PNG, JPEG, WebP or GIF)"));
    };
    if bytes.len() > MAX_BYTES {
        bail!("{}", crate::tr!("la imagen pesa {} MB (máximo 20 MB)", "the image weighs {} MB (20 MB at most)", bytes.len() / (1024 * 1024)));
    }
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = dir.join(format!("{}.{}", uuid::Uuid::new_v4().simple(), ext(mime)));
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// Copy an image file into the store (so the chat keeps working if the original moves).
pub fn store_file(path: &Path) -> Result<PathBuf> {
    let meta = std::fs::metadata(path)?;
    if meta.len() as usize > MAX_BYTES {
        bail!("{}", crate::tr!("la imagen pesa {} MB (máximo 20 MB)", "the image weighs {} MB (20 MB at most)", meta.len() / (1024 * 1024)));
    }
    store(&std::fs::read(path)?)
}

/// (media type, base64 data) of a stored image, for the request body.
pub fn load_b64(path: &str) -> Option<(&'static str, String)> {
    let bytes = std::fs::read(path).ok()?;
    let mime = sniff(&bytes)?;
    Some((mime, crate::clipboard::base64(&bytes)))
}

pub fn size_label(path: &str) -> String {
    match std::fs::metadata(path) {
        Ok(m) if m.len() >= 1024 * 1024 => format!("{:.1} MB", m.len() as f64 / (1024.0 * 1024.0)),
        Ok(m) => format!("{} KB", m.len().div_ceil(1024)),
        Err(_) => crate::lang::t("no disponible", "not available").into(),
    }
}

pub fn is_image_path(p: &Path) -> bool {
    let e = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
}

/// The placeholder put in the input for the n-th pasted image (1-based).
pub fn placeholder(n: usize) -> String {
    crate::tr!("[Imagen #{n}]", "[Image #{n}]")
}

// ── preview ──────────────────────────────────────────────────────────────────

/// Largest preview, in terminal cells.
const PREVIEW_COLS: u32 = 40;
const PREVIEW_ROWS: u32 = 12;

/// Small copy of an image, decoded once per path (None if it cannot be read).
fn thumbnail(path: &str) -> Option<image::RgbaImage> {
    static CACHE: Mutex<BTreeMap<String, Option<image::RgbaImage>>> = Mutex::new(BTreeMap::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(path.to_string())
        .or_insert_with(|| {
            let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
            let small = img.width() <= PREVIEW_COLS && img.height() <= PREVIEW_ROWS * 2;
            Some(if small { img } else { img.thumbnail(PREVIEW_COLS, PREVIEW_ROWS * 2) }.to_rgba8())
        })
        .clone()
}

/// Lines of a preview at most `cols` wide. Each cell shows two pixels with a
/// half block (top one as text color, bottom one as background), so it works
/// in any terminal with colors. Transparent pixels show the background.
pub fn preview(path: &str, cols: usize) -> Vec<Vec<Span<'static>>> {
    let Some(mut img) = thumbnail(path) else { return Vec::new() };
    let cols = (cols as u32).min(PREVIEW_COLS);
    if img.width() > cols && cols > 0 {
        let h = (img.height() * cols / img.width()).max(1);
        img = image::imageops::resize(&img, cols, h, image::imageops::FilterType::Triangle);
    }
    let px = |x: u32, y: u32| {
        let p = img.get_pixel_checked(x, y)?;
        (p[3] >= 128).then(|| color(p[0], p[1], p[2]))
    };
    (0..img.height().div_ceil(2))
        .map(|row| {
            (0..img.width())
                .map(|x| match (px(x, row * 2), px(x, row * 2 + 1)) {
                    (Some(t), Some(b)) => Span::styled("▀", Style::default().fg(t).bg(b)),
                    (Some(t), None) => Span::styled("▀", Style::default().fg(t)),
                    (None, Some(b)) => Span::styled("▄", Style::default().fg(b)),
                    (None, None) => Span::raw(" "),
                })
                .collect()
        })
        .collect()
}

/// An image color; one that is exactly an interface color is nudged so the
/// theme does not swap it.
fn color(r: u8, g: u8, b: u8) -> Color {
    let c = Color::Rgb(r, g, b);
    if crate::theme::is_base(c) { Color::Rgb(r, g, b ^ 1) } else { c }
}

// ── clipboard ────────────────────────────────────────────────────────────────

/// Run a clipboard tool with a time limit; None if it is missing or fails.
fn run(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut child = Command::new(cmd)
        .args(args)
        .envs(crate::clipboard::UTF8)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    // PowerShell takes a while to start.
    let limit = Duration::from_secs(if cfg!(windows) { 10 } else { 3 });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let buf = reader.join().ok()?;
                return status.success().then_some(buf);
            }
            Ok(None) if start.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// What the clipboard holds: an image, text, or nothing usable.
pub enum Clip {
    Image(Vec<u8>),
    Text(String),
    Empty,
}

fn read_clipboard_macos() -> Clip {
    let script = |s: &str| run("osascript", &["-e", s]).map(|b| String::from_utf8_lossy(&b).trim().to_string());
    let types = script("clipboard info").unwrap_or_default();
    // Before images: a file copied in Finder also brings its icon.
    if types.contains("furl")
        && let Some(path) = script("POSIX path of (the clipboard as «class furl»)")
    {
        return Clip::Text(path);
    }
    if types.contains("PNGf")
        && let Some(bytes) = script("the clipboard as «class PNGf»").and_then(|s| applescript_data(&s))
        && sniff(&bytes).is_some()
    {
        return Clip::Image(bytes);
    }
    match run("pbpaste", &[]) {
        Some(b) if !b.is_empty() => Clip::Text(String::from_utf8_lossy(&b).to_string()),
        _ => Clip::Empty,
    }
}

/// Windows: files copied in the Explorer give their paths, an image is saved as a
/// PNG in the temporary folder and read from there.
fn read_clipboard_windows() -> Clip {
    let png = std::env::temp_dir().join(format!("synapsis-clip-{}.png", uuid::Uuid::new_v4().simple()));
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms, System.Drawing\n\
         [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)\n\
         $c = [Windows.Forms.Clipboard]\n\
         if ($c::ContainsFileDropList()) {{ 'files'; $c::GetFileDropList() }}\n\
         elseif ($c::ContainsImage()) {{ $c::GetImage().Save('{}', [Drawing.Imaging.ImageFormat]::Png); 'image' }}\n\
         elseif ($c::ContainsText()) {{ 'text'; $c::GetText() }}\n",
        png.display().to_string().replace('\'', "''"),
    );
    let args = ["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand", &crate::shell::encoded(&script)];
    let out = run(crate::shell::powershell(), &args).unwrap_or_default();
    let out = String::from_utf8_lossy(&out).replace("\r\n", "\n");
    let (kind, rest) = out.split_once('\n').unwrap_or((&out, ""));
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    match kind.trim() {
        "files" | "text" if !rest.is_empty() => Clip::Text(rest.to_string()),
        "image" => {
            let bytes = std::fs::read(&png).ok();
            let _ = std::fs::remove_file(&png);
            match bytes {
                Some(b) if sniff(&b).is_some() => Clip::Image(b),
                _ => Clip::Empty,
            }
        }
        _ => Clip::Empty,
    }
}

/// Bytes of a value that AppleScript prints as `«data PNGf89504E47…»`.
fn applescript_data(s: &str) -> Option<Vec<u8>> {
    let hex = s.strip_prefix("«data ")?.strip_suffix('»')?.as_bytes().get(4..)?;
    if hex.len() % 2 != 0 {
        return None;
    }
    let digit = |c: u8| (c as char).to_digit(16);
    hex.chunks(2).map(|c| Some((digit(c[0])? * 16 + digit(c[1])?) as u8)).collect()
}

pub fn read_clipboard() -> Clip {
    if cfg!(target_os = "macos") {
        return read_clipboard_macos();
    }
    if cfg!(windows) {
        return read_clipboard_windows();
    }
    let (types, get): (Vec<String>, Box<dyn Fn(&str) -> Option<Vec<u8>>>) = if wayland() {
        let types = run("wl-paste", &["--list-types"]).unwrap_or_default();
        (
            String::from_utf8_lossy(&types).lines().map(str::to_string).collect(),
            Box::new(|t: &str| run("wl-paste", &["--no-newline", "--type", t])),
        )
    } else if std::env::var_os("DISPLAY").is_some() {
        let types = run("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"]).unwrap_or_default();
        (
            String::from_utf8_lossy(&types).lines().map(str::to_string).collect(),
            Box::new(|t: &str| run("xclip", &["-selection", "clipboard", "-t", t, "-o"])),
        )
    } else {
        return Clip::Empty;
    };
    if let Some(t) = IMAGE_TYPES.iter().find(|t| types.iter().any(|x| x == *t))
        && let Some(bytes) = get(t)
        && sniff(&bytes).is_some()
    {
        return Clip::Image(bytes);
    }
    // File managers copy files as a list of URIs.
    if types.iter().any(|t| t == "text/uri-list")
        && let Some(b) = get("text/uri-list")
    {
        let text = String::from_utf8_lossy(&b).to_string();
        if !text.trim().is_empty() {
            return Clip::Text(text);
        }
    }
    for t in ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING", "TEXT"] {
        if types.iter().any(|x| x == t)
            && let Some(b) = get(t)
        {
            return Clip::Text(String::from_utf8_lossy(&b).to_string());
        }
    }
    Clip::Empty
}

// ── pasted paths ─────────────────────────────────────────────────────────────

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// One pasted item as a path: handles `file://` URIs, quotes and `\ ` escapes.
fn as_path(item: &str, cwd: &Path) -> Option<PathBuf> {
    let mut s = item.trim().to_string();
    if s.len() >= 2 && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"'))) {
        s = s[1..s.len() - 1].to_string();
    }
    if let Some(rest) = s.strip_prefix("file://") {
        s = percent_decode(rest.strip_prefix("localhost").unwrap_or(rest));
    }
    if !cfg!(windows) {
        s = s.replace("\\ ", " ");
    }
    if let Some(rest) = s.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        s = home.join(rest).to_string_lossy().to_string();
    }
    if s.is_empty() || s.contains('\n') {
        return None;
    }
    let p = PathBuf::from(&s);
    let p = if p.is_absolute() { p } else { cwd.join(p) };
    p.is_file().then_some(p)
}

/// If the pasted text is only file paths (drag and drop, or files copied in a
/// file manager), return them.
pub fn pasted_paths(text: &str, cwd: &Path) -> Option<Vec<PathBuf>> {
    let t = text.trim();
    if t.is_empty() || t.len() > 8192 {
        return None;
    }
    if let Some(p) = as_path(t, cwd) {
        return Some(vec![p]);
    }
    // One path per line (uri-list), or several quoted / escaped paths on one line.
    let lines: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let items: Vec<String> = if lines.len() > 1 {
        lines.iter().map(|s| s.to_string()).collect()
    } else {
        split_shell_words(t)
    };
    if items.len() < 2 {
        return None;
    }
    items.iter().map(|i| as_path(i, cwd)).collect()
}

/// Split on spaces, keeping quoted parts and `\ ` together.
fn split_shell_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => quote = Some(c),
            // On Windows `\` is part of the path, not an escape.
            (None, '\\') if !cfg!(windows) => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_half_blocks() {
        let path = std::env::temp_dir().join(format!("synapsis-preview-{}.png", std::process::id()));
        // 2×4 pixels: red over green, blue over transparent; the bottom row is all transparent.
        let mut img = image::RgbaImage::new(2, 4);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(0, 1, image::Rgba([0, 255, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([0, 0, 255, 255]));
        img.save(&path).unwrap();
        let p = path.to_str().unwrap();

        let rows = preview(p, 80);
        assert_eq!(rows.len(), 2, "four pixels tall → two lines");
        let cells: Vec<_> = rows.iter().map(|r| r.iter().map(|s| (s.content.to_string(), s.style.fg, s.style.bg)).collect::<Vec<_>>()).collect();
        assert_eq!(cells[0][0], ("▀".into(), Some(Color::Rgb(255, 0, 0)), Some(Color::Rgb(0, 255, 0))));
        assert_eq!(cells[0][1], ("▀".into(), Some(Color::Rgb(0, 0, 255)), None));
        assert_eq!(cells[1], vec![(" ".to_string(), None, None); 2]);

        // A big image fits in the width it is given, and a missing one shows nothing.
        let wide = path.with_extension("wide.png");
        image::RgbaImage::from_pixel(400, 100, image::Rgba([9, 9, 9, 255])).save(&wide).unwrap();
        let rows = preview(wide.to_str().unwrap(), 20);
        assert!(rows.iter().all(|r| r.len() == 20), "{:?}", rows.iter().map(Vec::len).collect::<Vec<_>>());
        assert_eq!(rows.len(), 3);
        assert!(preview("/no/existe.png", 40).is_empty());

        // A pixel with exactly an interface color keeps its own color under any theme.
        let Color::Rgb(r, g, b) = crate::theme::FG else { unreachable!() };
        assert!(!crate::theme::is_base(color(r, g, b)));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&wide);
    }

    #[test]
    fn paths_and_sniffing() {
        let root = std::env::temp_dir().join(format!("synapsis-img-{}", std::process::id()));
        std::fs::create_dir_all(root.join("mis fotos")).unwrap();
        let png = b"\x89PNG\r\n\x1a\n0000IHDR";
        std::fs::write(root.join("mis fotos/a b.png"), png).unwrap();
        std::fs::write(root.join("c.png"), png).unwrap();
        let a = root.join("mis fotos/a b.png");
        let c = root.join("c.png");

        assert_eq!(sniff(png), Some("image/png"));
        assert_eq!(sniff(b"hola"), None);
        let one = |t: &str| pasted_paths(t, &root);
        assert_eq!(one(&format!("'{}'", a.display())), Some(vec![a.clone()]));
        if cfg!(unix) {
            assert_eq!(one(&a.display().to_string().replace(' ', "\\ ")), Some(vec![a.clone()]));
        }
        // As Windows Terminal drops files: each one in double quotes.
        assert_eq!(one(&format!("\"{}\" \"{}\"", a.display(), c.display())), Some(vec![a.clone(), c.clone()]));
        assert_eq!(one(&format!("file://{}", a.display().to_string().replace(' ', "%20"))), Some(vec![a.clone()]));
        assert_eq!(one("c.png"), Some(vec![c.clone()]));
        assert_eq!(one(&format!("'{}' {}", a.display(), c.display())), Some(vec![a.clone(), c.clone()]));
        assert_eq!(one("hola mundo"), None);
        assert_eq!(one("c.png y algo más"), None);
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(applescript_data("«data PNGf89504E47»").unwrap(), b"\x89PNG");
        for bad in ["hola", "«data PN»", "«data PNGf895»", "«data PNGfzz»", "«data ñandú»"] {
            assert_eq!(applescript_data(bad), None);
        }
    }
}

#[cfg(test)]
mod live {
    /// Replaces the clipboard, so it only runs in CI (there is no other Mac to try it on).
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn macos_clipboard() {
        use super::{Clip, read_clipboard, run};
        let png = std::env::temp_dir().join("synapsis-clip.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n0000IHDR").unwrap();
        let set = |what: &str| {
            let script = format!("set the clipboard to ({what} \"{}\"{})", png.display(), if what == "read" { " as «class PNGf»" } else { "" });
            assert!(run("osascript", &["-e", &script]).is_some(), "{script}");
        };
        // What the clipboard holds, for the message when a check fails.
        let got = |c: &Clip| {
            let info = run("osascript", &["-e", "clipboard info"]).unwrap_or_default();
            let c = match c {
                Clip::Image(b) => format!("imagen de {} bytes", b.len()),
                Clip::Text(t) => format!("texto {t:?}"),
                Clip::Empty => "nada".into(),
            };
            format!("{c}; clipboard info: {}", String::from_utf8_lossy(&info).trim())
        };
        // The clipboard of GitHub's Macs sometimes comes back empty: up to 3 tries.
        let check = |what: &str, ok: &dyn Fn(&Clip) -> bool| {
            for attempt in 1..=3 {
                set(what);
                let c = read_clipboard();
                if ok(&c) {
                    return;
                }
                assert!(attempt < 3, "{what}: {}", got(&c));
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        };
        let image = std::fs::read(&png).unwrap();
        check("read", &|c| matches!(c, Clip::Image(b) if *b == image));
        check("POSIX file", &|c| matches!(c, Clip::Text(t) if t.ends_with("synapsis-clip.png")));
        // `copy` itself is replaced in tests: do what it does.
        let mut child = std::process::Command::new("pbcopy")
            .envs(crate::clipboard::UTF8)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), "mañana ✓".as_bytes()).unwrap();
        child.wait().unwrap();
        let c = read_clipboard();
        assert!(matches!(&c, Clip::Text(t) if t == "mañana ✓"), "text: {}", got(&c));
    }

    /// Replaces the clipboard, so it only runs in CI, like the one for macOS.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn windows_clipboard() {
        use super::{Clip, read_clipboard, run};
        let set = |what: &str| {
            let script = format!("Add-Type -AssemblyName System.Windows.Forms, System.Drawing\n$c = [Windows.Forms.Clipboard]\n{what}");
            let args = ["-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand", &crate::shell::encoded(&script)];
            assert!(run(crate::shell::powershell(), &args).is_some(), "{what}");
        };
        let shown = |c: &Clip| match c {
            Clip::Image(b) => format!("imagen de {} bytes", b.len()),
            Clip::Text(t) => format!("texto {t:?}"),
            Clip::Empty => "nada".into(),
        };
        set("$c::SetImage((New-Object Drawing.Bitmap 3, 2))");
        let c = read_clipboard();
        assert!(matches!(&c, Clip::Image(b) if b.starts_with(b"\x89PNG")), "image: {}", shown(&c));
        let file = std::env::temp_dir().join("synapsis clip.png");
        std::fs::write(&file, b"x").unwrap();
        set(&format!(
            "$l = New-Object Collections.Specialized.StringCollection\n$null = $l.Add('{}')\n$c::SetFileDropList($l)",
            file.display()
        ));
        let c = read_clipboard();
        assert!(matches!(&c, Clip::Text(t) if *t == file.display().to_string()), "file: {}", shown(&c));
        set("$c::SetText('mañana ✓')");
        let c = read_clipboard();
        assert!(matches!(&c, Clip::Text(t) if t == "mañana ✓"), "text: {}", shown(&c));
        let _ = std::fs::remove_file(&file);
    }

    /// Needs an image in the clipboard: wl-copy < foto.png
    #[test]
    #[ignore]
    fn clipboard_image() {
        match super::read_clipboard() {
            super::Clip::Image(b) => println!("imagen {:?}, {} bytes", super::sniff(&b), b.len()),
            super::Clip::Text(t) => panic!("texto: {t:?}"),
            super::Clip::Empty => panic!("vacío"),
        }
    }
}
