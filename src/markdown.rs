//! Lightweight markdown → styled, pre-wrapped terminal lines.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::Hit;
use crate::theme::*;

/// A clickable region on one rendered line.
#[derive(Clone)]
pub struct LineHit {
    pub line: usize,
    pub x0: u16,
    pub x1: u16,
    pub hit: Hit,
}

#[derive(Default, Clone)]
pub struct Rendered {
    pub lines: Vec<Line<'static>>,
    pub hits: Vec<LineHit>,
}

impl Rendered {
    pub fn push(&mut self, line: Line<'static>) {
        self.lines.push(line);
    }
    pub fn extend(&mut self, lines: Vec<Line<'static>>) {
        self.lines.extend(lines);
    }
    /// Register a hit on the last line, for a span starting at display column `x`.
    pub fn hit_last(&mut self, x: usize, w: usize, hit: Hit) {
        if let Some(line) = self.lines.len().checked_sub(1) {
            self.hits.push(LineHit { line, x0: x as u16, x1: (x + w) as u16, hit });
        }
    }
}

pub fn str_w(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

pub fn spans_w(sp: &[Span]) -> usize {
    sp.iter().map(|s| str_w(&s.content)).sum()
}

/// Greedy wrap of styled spans. `first` prefixes the first line, `cont` the rest.
/// With `words = false` text is split anywhere (used for code).
pub fn wrap(
    spans: Vec<Span<'static>>,
    width: usize,
    first: &[Span<'static>],
    cont: &[Span<'static>],
    words: bool,
) -> Vec<Line<'static>> {
    let cont_w = spans_w(cont);
    let width = width.max(spans_w(first) + 2).max(cont_w + 2);
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut cur: Vec<Span<'static>> = first.to_vec();
    let mut plen = cur.len();
    let mut cur_w = spans_w(first);
    let mut start_w = cur_w;
    let mut continuation = false;

    let mut tokens: Vec<(String, Style)> = Vec::new();
    for sp in spans {
        if !words {
            tokens.push((sp.content.into_owned(), sp.style));
            continue;
        }
        let mut buf = String::new();
        let mut buf_space = false;
        for c in sp.content.chars() {
            let sp_c = c.is_whitespace();
            if !buf.is_empty() && sp_c != buf_space {
                tokens.push((std::mem::take(&mut buf), sp.style));
            }
            buf_space = sp_c;
            buf.push(c);
        }
        if !buf.is_empty() {
            tokens.push((buf, sp.style));
        }
    }

    macro_rules! push {
        ($t:expr, $st:expr) => {{
            let t: String = $t;
            cur_w += str_w(&t);
            let mergeable = cur.len() > plen;
            match cur.last_mut() {
                Some(last) if mergeable && last.style == $st => last.content.to_mut().push_str(&t),
                _ => cur.push(Span::styled(t, $st)),
            }
        }};
    }
    macro_rules! flush {
        () => {{
            out.push(Line::from(std::mem::take(&mut cur)));
            cur = cont.to_vec();
            plen = cur.len();
            cur_w = cont_w;
            start_w = cur_w;
            continuation = true;
        }};
    }

    for (tok, style) in tokens {
        let tw = str_w(&tok);
        let is_space = words && tok.chars().all(char::is_whitespace);
        if is_space {
            if continuation && cur_w == start_w {
                continue;
            }
            if cur_w + tw <= width {
                push!(tok, style);
            } else {
                flush!();
            }
            continue;
        }
        if cur_w + tw <= width {
            push!(tok, style);
            continue;
        }
        if words && tw <= width - cont_w && cur_w > start_w {
            flush!();
            push!(tok, style);
            continue;
        }
        for ch in tok.chars() {
            let chw = ch.width().unwrap_or(0);
            if cur_w + chw > width && cur_w > start_w {
                flush!();
            }
            push!(ch.to_string(), style);
        }
    }
    out.push(Line::from(cur));
    out
}

/// Inline markdown: **bold**, *italic*, `code`, ~~strike~~, [links](url).
pub fn inline(text: &str, base: Style) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut buf = String::new();
    let (mut b, mut it, mut st) = (false, false, false);
    let style = |b: bool, it: bool, st: bool| {
        let mut s = base;
        if b {
            s = s.add_modifier(Modifier::BOLD);
        }
        if it {
            s = s.add_modifier(Modifier::ITALIC);
        }
        if st {
            s = s.add_modifier(Modifier::CROSSED_OUT);
        }
        s
    };
    let mut i = 0;
    macro_rules! flush {
        () => {
            if !buf.is_empty() {
                out.push(Span::styled(std::mem::take(&mut buf), style(b, it, st)));
            }
        };
    }
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '`'
            && let Some(end) = chars[i + 1..].iter().position(|&x| x == '`')
        {
            flush!();
            let code: String = chars[i + 1..i + 1 + end].iter().collect();
            out.push(Span::styled(code, Style::default().fg(ORANGE).bg(CODE_BG)));
            i += end + 2;
            continue;
        }
        if c == '*' && next == Some('*') {
            flush!();
            b = !b;
            i += 2;
            continue;
        }
        if c == '~' && next == Some('~') {
            flush!();
            st = !st;
            i += 2;
            continue;
        }
        if c == '*' && (it || next.is_some_and(|n| !n.is_whitespace())) {
            flush!();
            it = !it;
            i += 1;
            continue;
        }
        if c == '['
            && let Some(close) = chars[i..].iter().position(|&x| x == ']')
            && chars.get(i + close + 1) == Some(&'(')
            && let Some(pclose) = chars[i + close + 1..].iter().position(|&x| x == ')')
        {
            flush!();
            let label: String = chars[i + 1..i + close].iter().collect();
            out.push(Span::styled(
                label,
                style(b, it, st).fg(CYAN).add_modifier(Modifier::UNDERLINED),
            ));
            i += close + 1 + pclose + 1;
            continue;
        }
        buf.push(c);
        i += 1;
    }
    flush!();
    out
}

fn heading_level(t: &str) -> Option<(usize, &str)> {
    let n = t.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&n) && t[n..].starts_with(' ') { Some((n, t[n..].trim())) } else { None }
}

fn list_item(t: &str) -> Option<(String, &str)> {
    for p in ["- [ ] ", "* [ ] "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(("☐ ".into(), rest));
        }
    }
    for p in ["- [x] ", "- [X] ", "* [x] "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(("☑ ".into(), rest));
        }
    }
    for p in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(("• ".into(), rest));
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=3).contains(&digits) {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((format!("{}. ", &t[..digits]), r));
        }
    }
    None
}

/// Render markdown `text` into `out`, every line prefixed by `gutter`.
pub fn render(text: &str, width: usize, gutter: &[Span<'static>], base: Style, out: &mut Rendered) {
    let gw = spans_w(gutter);
    let mut in_code = false;
    let mut code = String::new();
    let mut header_hit: Option<usize> = None;
    let code_style = Style::default().fg(FG).bg(CODE_BG);

    let open_code = |out: &mut Rendered, lang: &str| -> usize {
        let mut l = gutter.to_vec();
        let label = if lang.is_empty() { crate::lang::t("código", "code").to_string() } else { lang.to_string() };
        l.push(Span::styled(format!("╭─ {label} "), fg(FAINT)));
        let x = gw + str_w(&label) + 4;
        l.push(Span::styled(crate::lang::t("⧉ copiar", "⧉ copy"), fg(DIM)));
        out.push(Line::from(l));
        x
    };

    let mut lines = text.split('\n').peekable();
    while let Some(raw) = lines.next() {
        let line = raw.replace('\t', "    ");
        let trimmed = line.trim_start();
        // A table: every line that follows starting with `|`.
        if !in_code && trimmed.starts_with('|') {
            let mut rows = vec![trimmed.trim_end().to_string()];
            while let Some(next) = lines.peek().map(|l| l.trim()).filter(|l| l.starts_with('|')) {
                rows.push(next.to_string());
                lines.next();
            }
            table(&rows, width, gutter, base, out);
            continue;
        }
        if trimmed.starts_with("```") {
            if !in_code {
                in_code = true;
                code.clear();
                let x = open_code(out, trimmed.trim_start_matches('`').trim());
                header_hit = Some(x);
                out.hits.push(LineHit {
                    line: out.lines.len() - 1,
                    x0: x as u16,
                    x1: (x + str_w(crate::lang::t("⧉ copiar", "⧉ copy"))) as u16,
                    hit: Hit::Copy(String::new()),
                });
            } else {
                in_code = false;
                if let (Some(_), Some(h)) = (header_hit.take(), out.hits.last_mut()) {
                    h.hit = Hit::Copy(code.trim_end_matches('\n').to_string());
                }
                let mut l = gutter.to_vec();
                l.push(Span::styled("╰─", fg(FAINT)));
                out.push(Line::from(l));
            }
            continue;
        }
        if in_code {
            code.push_str(raw);
            code.push('\n');
            let mut first = gutter.to_vec();
            first.push(Span::styled("│ ", fg(FAINT)));
            let content = if line.is_empty() { " ".to_string() } else { line.clone() };
            out.extend(wrap(vec![Span::styled(content, code_style)], width, &first, &first, false));
            continue;
        }
        if trimmed.is_empty() {
            out.push(Line::from(gutter.to_vec()));
            continue;
        }
        let indent = line.len() - trimmed.len();
        if let Some((level, title)) = heading_level(trimmed) {
            let color = match level {
                1 => PURPLE,
                2 => BLUE,
                _ => CYAN,
            };
            let st = base.fg(color).add_modifier(Modifier::BOLD);
            let mut spans = Vec::new();
            if level <= 2 {
                spans.push(Span::styled(if level == 1 { "█ " } else { "▍ " }, st));
            }
            spans.extend(inline(title, st));
            out.extend(wrap(spans, width, gutter, gutter, true));
            continue;
        }
        if trimmed.len() >= 3
            && (trimmed.chars().all(|c| c == '-')
                || trimmed.chars().all(|c| c == '*')
                || trimmed.chars().all(|c| c == '_'))
        {
            let mut l = gutter.to_vec();
            l.push(Span::styled("─".repeat(width.saturating_sub(gw).min(60)), fg(FAINT)));
            out.push(Line::from(l));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            let mut pre = gutter.to_vec();
            pre.push(Span::styled("┃ ", fg(FAINT)));
            out.extend(wrap(inline(rest.trim_start(), italic(DIM)), width, &pre, &pre, true));
            continue;
        }
        if let Some((bullet, rest)) = list_item(trimmed) {
            let pad = " ".repeat(indent.min(12));
            let mut first = gutter.to_vec();
            first.push(Span::raw(pad.clone()));
            first.push(Span::styled(bullet.clone(), fg(BLUE)));
            let mut cont = gutter.to_vec();
            cont.push(Span::raw(format!("{pad}{}", " ".repeat(str_w(&bullet)))));
            out.extend(wrap(inline(rest, base), width, &first, &cont, true));
            continue;
        }
        let mut first = gutter.to_vec();
        if indent > 0 {
            first.push(Span::raw(" ".repeat(indent.min(12))));
        }
        out.extend(wrap(inline(trimmed, base), width, &first, gutter, true));
    }
    if in_code && let Some(h) = out.hits.last_mut() {
        h.hit = Hit::Copy(code.trim_end_matches('\n').to_string());
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

/// The cells of a `| a | b |` row. A `|` inside `code` or written `\|` is text.
fn table_cells(row: &str) -> Vec<String> {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let row = row.strip_suffix('|').filter(|r| !r.ends_with('\\')).unwrap_or(row);
    let (mut cells, mut cur, mut code) = (Vec::new(), String::new(), false);
    let mut chars = row.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => cur.push(chars.next().unwrap()),
            '`' => {
                code = !code;
                cur.push(c);
            }
            '|' if !code => cells.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

/// `|---|:---:|--:|`: the alignment of each column, or None if it isn't that row.
fn table_aligns(row: &str) -> Option<Vec<Align>> {
    table_cells(row)
        .iter()
        .map(|c| {
            let dashes = c.trim_matches(':');
            (!dashes.is_empty() && dashes.chars().all(|ch| ch == '-')).then_some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

/// Column widths that fit in `room`: columns narrower than an equal share keep
/// their width, and the rest share what is left.
fn fit_columns(natural: &[usize], room: usize) -> Vec<usize> {
    if natural.iter().sum::<usize>() <= room {
        return natural.to_vec();
    }
    let mut widths = vec![0; natural.len()];
    let mut open: Vec<usize> = (0..natural.len()).collect();
    let mut left = room;
    loop {
        let share = left / open.len().max(1);
        let (fits, rest): (Vec<usize>, Vec<usize>) = open.iter().partition(|&&i| natural[i] <= share);
        if fits.is_empty() {
            for (k, &i) in rest.iter().enumerate() {
                widths[i] = share + usize::from(k < left % rest.len().max(1));
            }
            return widths;
        }
        for &i in &fits {
            widths[i] = natural[i];
            left -= natural[i];
        }
        open = rest;
        if open.is_empty() {
            return widths;
        }
    }
}

/// A markdown table drawn with borders: aligned columns, and cells that don't
/// fit wrap inside their column. Without the `|---|` row it stays as written.
fn table(rows: &[String], width: usize, gutter: &[Span<'static>], base: Style, out: &mut Rendered) {
    let gw = spans_w(gutter);
    let aligns = rows.get(1).and_then(|r| table_aligns(r));
    let ncols = aligns.as_ref().map_or(0, Vec::len);
    // Each column takes 3 more columns: its border and a space on each side.
    let room = width.saturating_sub(gw + 1 + 3 * ncols);
    let Some(aligns) = aligns.filter(|_| room >= 4 * ncols) else {
        for r in rows {
            out.extend(wrap(vec![Span::styled(r.clone(), base)], width, gutter, gutter, false));
        }
        return;
    };
    let head = base.add_modifier(Modifier::BOLD);
    let cells: Vec<Vec<Vec<Span<'static>>>> = std::iter::once(&rows[0])
        .chain(&rows[2..])
        .enumerate()
        .map(|(r, row)| {
            let mut c = table_cells(row);
            c.resize(ncols, String::new());
            c.iter().map(|t| inline(t, if r == 0 { head } else { base })).collect()
        })
        .collect();
    let natural: Vec<usize> = (0..ncols).map(|i| cells.iter().map(|r| spans_w(&r[i])).max().unwrap_or(0).max(1)).collect();
    let widths = fit_columns(&natural, room);
    let wrapped: Vec<Vec<Vec<Line<'static>>>> = cells
        .into_iter()
        .map(|row| row.into_iter().zip(&widths).map(|(c, &w)| wrap(c, w, &[], &[], true)).collect())
        .collect();
    // Rows of several lines read better with a line between them.
    let ruled = wrapped.iter().skip(1).any(|row| row.iter().any(|c| c.len() > 1));
    let border = |l: &str, mid: &str, r: &str| {
        let mut line = gutter.to_vec();
        let parts: Vec<String> = widths.iter().map(|&w| "─".repeat(w + 2)).collect();
        line.push(Span::styled(format!("{l}{}{r}", parts.join(mid)), fg(FAINT)));
        Line::from(line)
    };
    out.push(border("┌", "┬", "┐"));
    for (r, row) in wrapped.iter().enumerate() {
        if r == 1 || (r > 1 && ruled) {
            out.push(border("├", "┼", "┤"));
        }
        for k in 0..row.iter().map(Vec::len).max().unwrap_or(1) {
            let mut line = gutter.to_vec();
            for (i, cell) in row.iter().enumerate() {
                line.push(Span::styled(if i == 0 { "│ " } else { " │ " }, fg(FAINT)));
                let mut spans: Vec<Span<'static>> = cell.get(k).map(|l| l.spans.clone()).unwrap_or_default();
                // Without the space a wrapped line can end with, so alignment is exact.
                if let Some(last) = spans.last_mut() {
                    last.content = last.content.trim_end().to_string().into();
                }
                let used = spans_w(&spans);
                let gap = widths[i].saturating_sub(used);
                let (before, after) = match aligns[i] {
                    Align::Left => (0, gap),
                    Align::Right => (gap, 0),
                    Align::Center => (gap / 2, gap - gap / 2),
                };
                line.push(Span::raw(" ".repeat(before)));
                line.extend(spans);
                line.push(Span::raw(" ".repeat(after)));
            }
            line.push(Span::styled(" │", fg(FAINT)));
            out.push(Line::from(line));
        }
    }
    out.push(border("└", "┴", "┘"));
}

/// Plain text (no markdown), wrapped with a gutter.
pub fn plain(text: &str, width: usize, gutter: &[Span<'static>], style: Style, out: &mut Rendered) {
    for raw in text.split('\n') {
        let line = raw.replace('\t', "    ");
        out.extend(wrap(vec![Span::styled(line, style)], width, gutter, gutter, true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &Rendered) -> Vec<String> {
        out.lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    #[test]
    fn tables() {
        let md = "Antes\n\n| # | Modelo | Fortalezas | Precio |\n|---|---|:--|--:|\n\
                  | 1 | **GPT-6.3 Astra** | Líder general (CTO Index 98.5), texto Arena top | $8 / $40 |\n\
                  | 10 | **GLM-5.3-Flash** | 💰 **Mejor relación** precio/potencia | $0.02 |\nDespués";
        for width in [120, 60] {
            let mut out = Rendered::default();
            render(md, width, &[Span::raw("  ")], Style::default(), &mut out);
            let lines = text(&out);
            println!("{}", lines.join("\n"));
            assert_eq!(lines[0], "  Antes");
            assert!(lines.iter().any(|l| l.starts_with("  ┌─") && l.ends_with('┐')));
            assert!(lines.iter().any(|l| l.contains("│ GPT-6.3 Astra")), "bold without the asterisks");
            assert!(!lines.iter().any(|l| l.contains("**") || l.contains("|---")));
            assert_eq!(lines.last().unwrap(), "  Después");
            // Every row of the table is as wide as its borders, and fits.
            let table: Vec<&String> = lines.iter().filter(|l| l.contains('│') || l.contains('┌') || l.contains('└')).collect();
            let w = str_w(table[0]);
            assert!(w <= width && table.iter().all(|l| str_w(l) == w), "{width}: {table:#?}");
        }
        // Right-aligned prices; one line per row when it all fits.
        let mut out = Rendered::default();
        render(md, 140, &[], Style::default(), &mut out);
        let lines = text(&out);
        let row = lines.iter().find(|l| l.contains("GLM")).unwrap();
        assert!(row.ends_with("  $0.02 │"), "{row}");
        assert_eq!(lines.iter().filter(|l| l.starts_with('├')).count(), 1, "only under the header");

        // Without the |---| row it is not a table; a | inside `code` is text.
        let mut out = Rendered::default();
        render("| solo una línea |", 80, &[], Style::default(), &mut out);
        assert_eq!(text(&out), ["| solo una línea |"]);
        assert_eq!(table_cells("| `a|b` | c \\| d |"), ["`a|b`", "c | d"]);
        assert_eq!(fit_columns(&[3, 50, 40], 40), [3, 19, 18]);
    }
}
