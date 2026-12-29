//! Drawing. Every clickable thing registers a (Rect, Hit) in `app.hits`.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use serde_json::Value;

use crate::agent::Approval;
use crate::lang::t;
use crate::tr;
use crate::app::{App, EntryKind, Hit, Modal, Picker, RenameTarget, Row, SelArea, Selection, SlashKind};
use crate::connect::{self, Field, KeyNeed, PRESETS, Step};
use crate::config::Auth;
use crate::config::Mode;
use crate::llm::{Message, Role};
use crate::markdown::{self, Rendered, spans_w, str_w};
use crate::session::{Fold, Session};
use crate::agent::AgentMode;
use crate::theme::*;
use crate::tools::{self, PreviewKind};

fn trunc(s: &str, w: usize) -> String {
    if str_w(s) <= w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut cur = 0;
    for c in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if cur + cw + 1 > w {
            break;
        }
        out.push(c);
        cur += cw;
    }
    out.push('…');
    out
}

fn agent_color(m: AgentMode) -> ratatui::style::Color {
    match m {
        AgentMode::Ask => PURPLE,
        AgentMode::Edits => GREEN,
        AgentMode::Plan => CYAN,
        AgentMode::Auto => ORANGE,
    }
}

fn agent_icon(m: AgentMode) -> &'static str {
    match m {
        AgentMode::Ask => "?",
        AgentMode::Edits => "✎",
        AgentMode::Plan => "≡",
        AgentMode::Auto => "»",
    }
}

fn hovered(app: &App, r: Rect) -> bool {
    app.hover.is_some_and(|(x, y)| r.contains(Position { x, y }))
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(2)).max(10);
    let h = h.min(area.height.saturating_sub(2)).max(5);
    Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    }
}

/// A one-line bar built left to right, with clickable segments.
struct Bar {
    spans: Vec<Span<'static>>,
    x: u16,
    y: u16,
    hits: Vec<(Rect, Hit)>,
}

impl Bar {
    fn new(area: Rect) -> Self {
        Self { spans: Vec::new(), x: area.x, y: area.y, hits: Vec::new() }
    }
    fn text(&mut self, s: impl Into<String>, st: Style) {
        let s = s.into();
        self.x += str_w(&s) as u16;
        self.spans.push(Span::styled(s, st));
    }
    fn button(&mut self, app: &App, s: impl Into<String>, st: Style, hit: Hit) {
        let s = s.into();
        let w = str_w(&s) as u16;
        let r = Rect { x: self.x, y: self.y, width: w, height: 1 };
        let st = if hovered(app, r) { st.bg(HOVER) } else { st };
        self.hits.push((r, hit));
        self.text(s, st);
    }
    fn width(&self) -> u16 {
        self.spans.iter().map(|s| str_w(&s.content) as u16).sum()
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    app.hits.clear();
    let area = f.area();
    let [top, main, status] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(3), Constraint::Length(1)]).areas(area);

    draw_top(f, app, top);

    let mut chat = main;
    app.l_sidebar = Rect::default();
    if app.sidebar_visible && main.width >= 60 {
        let w = app.sidebar_width.clamp(18, main.width / 2);
        let [side, rest] =
            Layout::horizontal([Constraint::Length(w), Constraint::Min(20)]).areas(main);
        app.l_sidebar = side;
        draw_sidebar(f, app, side);
        chat = rest;
    }

    if let Some(w) = todo_width(app, chat) {
        let [rest, panel] = Layout::horizontal([Constraint::Min(40), Constraint::Length(w)]).areas(chat);
        draw_todo(f, app, panel);
        chat = rest;
    }

    let text_w = chat.width.saturating_sub(4).max(4) as usize;
    let rows = app.input.visual_rows(text_w).len() as u16;
    // A question or an approval takes the place of the input, like in Claude Code,
    // so the chat above stays readable.
    let asking = app.cur().rt.approval.is_some();
    let ih = if asking {
        let max = (chat.height / 2).max(10).min(chat.height.saturating_sub(3));
        approval_height(app, chat.width).min(max)
    } else {
        rows.clamp(1, 10) + 2
    };
    let [msgs, input] = Layout::vertical([Constraint::Min(3), Constraint::Length(ih)]).areas(chat);
    draw_messages(f, app, msgs);
    if asking {
        app.l_input = Rect::default();
        app.l_input_text = Rect::default();
        draw_approval(f, app, input);
    } else {
        draw_input(f, app, input);
    }
    draw_status(f, app, status);
    app.l_slash = Rect::default();
    app.l_mention = Rect::default();
    if !asking {
        draw_slash_menu(f, app, input, main);
        draw_mention_menu(f, app, input, main);
        match app.modal {
            Modal::Picker(_) => draw_picker(f, app, area),
            Modal::Help => draw_help(f, app, area),
            Modal::ConfirmDelete(i) => draw_confirm(f, app, area, i),
            Modal::Connect(_) => draw_connect(f, app, area),
            Modal::Sudo(_) => draw_sudo(f, app, area),
            Modal::Rename(_) => draw_rename(f, app, area),
            Modal::Resume(_) => draw_resume(f, app, area),
            Modal::Theme => draw_theme(f, app, area),
            Modal::Btw(_) => draw_btw(f, app, area),
            Modal::None => {}
        }
    }
    apply(f.buffer_mut(), app.theme);
}

// ── tasks panel ──────────────────────────────────────────────────────────────

/// Width of the tasks panel, when the current chat has a `todo` list, it was not closed
/// and there is room for it next to the chat.
fn todo_width(app: &App, chat: Rect) -> Option<u16> {
    let s = app.cur();
    let (items, lists) = s.todo_list()?;
    if s.rt.todo_closed == Some(lists) || chat.width < 90 {
        return None;
    }
    let longest = items.iter().map(|(t, _)| str_w(t)).max().unwrap_or(0) as u16;
    Some((longest + 6).clamp(24, 40).min(chat.width / 3))
}

/// The agent's checklist: done tasks crossed out, the next one highlighted.
fn draw_todo(f: &mut Frame, app: &mut App, area: Rect) {
    let Some((items, _)) = app.cur().todo_list() else { return };
    let done = items.iter().filter(|(_, d)| *d).count();
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(fg(BORDER))
        .style(Style::default().bg(PANEL));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = inner.width.saturating_sub(4).max(4) as usize;
    let mut lines = vec![
        Line::from(vec![
            Span::styled(t(" Tareas ", " Tasks "), bold(PURPLE)),
            Span::styled(format!("{done}/{}", items.len()), fg(if done == items.len() { GREEN } else { DIM })),
        ]),
        Line::raw(""),
    ];
    let next = items.iter().position(|(_, d)| !d);
    for (i, (task, is_done)) in items.iter().enumerate() {
        let (mark, st) = if *is_done {
            ("☑ ", fg(FAINT).add_modifier(Modifier::CROSSED_OUT))
        } else if Some(i) == next {
            ("▸ ", bold(FG))
        } else {
            ("☐ ", fg(FG))
        };
        let mark_st = if *is_done { fg(GREEN) } else if Some(i) == next { fg(YELLOW) } else { fg(DIM) };
        let mut rows: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in task.split_whitespace() {
            if !cur.is_empty() && str_w(&cur) + 1 + str_w(word) > width {
                rows.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
        rows.push(cur);
        for (j, row) in rows.into_iter().enumerate() {
            let lead = if j == 0 { Span::styled(format!(" {mark}"), mark_st) } else { Span::raw("   ") };
            lines.push(Line::from(vec![lead, Span::styled(trunc(&row, width), st)]));
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
    // ✕ closes it until the agent writes a new list.
    let x = Rect { x: inner.x + inner.width.saturating_sub(3), y: inner.y, width: 3, height: 1 };
    let st = if hovered(app, x) { fg(RED).bg(HOVER) } else { fg(DIM) };
    f.render_widget(Paragraph::new(Span::styled(" ✕ ", st)), x);
    app.hits.push((x, Hit::CloseTodo));
}

// ── top bar ──────────────────────────────────────────────────────────────────

fn draw_top(f: &mut Frame, app: &mut App, area: Rect) {
    let s = app.cur();
    let mut bar = Bar::new(area);
    bar.button(app, " ☰ ", fg(DIM), Hit::ToggleSidebar);
    bar.text("◆ synapsis ", bold(PURPLE));
    bar.text(concat!("v", env!("CARGO_PKG_VERSION"), " "), fg(FAINT));
    bar.text("│ ", fg(FAINT));
    for mode in [Mode::Chat, Mode::Agent] {
        let active = s.mode == mode;
        let color = if mode == Mode::Chat { BLUE } else { PURPLE };
        let st = if active {
            Style::default().fg(PANEL).bg(color).add_modifier(Modifier::BOLD)
        } else {
            fg(DIM)
        };
        bar.button(app, format!(" {} ", mode.label()), st, Hit::SetMode(mode));
        bar.text(" ", Style::default());
    }
    bar.text("│ ", fg(FAINT));
    let model = if s.model.is_empty() {
        t(" elegir modelo ▾ ", " choose model ▾ ").to_string()
    } else {
        format!(" {} › {} ▾ ", s.provider, s.model)
    };
    let color = if s.model.is_empty() { YELLOW } else { CYAN };
    bar.button(app, model, fg(color), Hit::OpenPicker);

    // Right side: measured first, then built at its real position so hover works.
    let build_right = |start: Rect| {
        let mut right = Bar::new(start);
        if s.mode == Mode::Agent {
            let m = s.agent_mode();
            right.button(app, format!(" {} {} ⇥ ", agent_icon(m), m.label()), bold(agent_color(m)), Hit::CycleAgentMode);
            right.text(" ", Style::default());
        }
        right.button(app, t(" ? ayuda ", " ? help "), fg(DIM), Hit::Help);
        right
    };
    let rw = build_right(area).width();
    let rx = area.x + area.width.saturating_sub(rw);
    let right = build_right(Rect { x: rx, ..area });

    f.render_widget(Block::new().style(Style::default().bg(PANEL)), area);
    f.render_widget(Paragraph::new(Line::from(bar.spans)), area);
    let right_ok = rx > bar.x;
    if right_ok {
        let r = Rect { x: rx, y: area.y, width: rw, height: 1 };
        f.render_widget(Paragraph::new(Line::from(right.spans)), r);
    }
    let right_hits = right.hits;
    if right_ok {
        app.hits.extend(right_hits);
    }
    app.hits.extend(bar.hits);
}

// ── sidebar ──────────────────────────────────────────────────────────────────

/// Time of the last message, or the date if it was not today.
fn when(s: &Session) -> String {
    let today = s.updated_at.date_naive() == chrono::Local::now().date_naive();
    s.updated_at.format(if today { "%H:%M" } else { "%d/%m" }).to_string()
}

/// Icon of a chat that needs attention, with its urgency (0 is the most urgent).
fn chat_alert(s: &Session, spinner: usize) -> Option<(u8, String, Style)> {
    if s.rt.approval.is_some() {
        Some((0, "⚠".into(), bold(ORANGE)))
    } else if s.busy() {
        Some((1, SPINNER[spinner % SPINNER.len()].into(), fg(YELLOW)))
    } else if s.rt.unread {
        Some((2, "●".into(), fg(GREEN)))
    } else {
        None
    }
}

fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::new()
        .borders(Borders::RIGHT)
        .border_style(fg(if app.drag.is_some() { BLUE } else { BORDER }))
        .style(Style::default().bg(PANEL));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let divider = Rect { x: area.x + area.width - 1, y: area.y, width: 1, height: area.height };

    if inner.height < 3 {
        return;
    }
    let btn = Rect { x: inner.x, y: inner.y, width: inner.width, height: 1 };
    let st = if hovered(app, btn) { bold(GREEN).bg(HOVER) } else { bold(GREEN) };
    f.render_widget(Paragraph::new(Line::from(Span::styled(t(" ＋ Nuevo chat", " ＋ New chat"), st))).style(st), btn);
    app.hits.push((btn, Hit::NewSession));
    let header = Rect { y: inner.y + 1, height: 1, ..btn };
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" CHATS ({})", app.sessions.len()),
            fg(FAINT).add_modifier(Modifier::BOLD),
        ))),
        header,
    );

    let list = Rect { y: inner.y + 2, height: inner.height - 2, ..inner };
    let rows = app.sidebar_rows();
    let height = |r: &[Row]| r.iter().map(Row::height).sum::<u16>();
    if std::mem::take(&mut app.sidebar_reveal)
        && let Some(pos) = rows
            .iter()
            .position(|r| *r == Row::Chat(app.current))
            .or_else(|| rows.iter().position(|r| matches!(r, Row::Group(g) if *g == app.cur().group)))
    {
        // Show the title of the group too when the chat is its first one.
        let top = if pos > 0 && matches!(rows[pos - 1], Row::Group(_)) { pos - 1 } else { pos };
        app.sidebar_scroll = app.sidebar_scroll.min(top);
        while app.sidebar_scroll < pos && height(&rows[app.sidebar_scroll..=pos]) > list.height {
            app.sidebar_scroll += 1;
        }
    }
    let max_scroll = (0..rows.len()).find(|&i| height(&rows[i..]) <= list.height).unwrap_or(rows.len().saturating_sub(1));
    app.sidebar_scroll = app.sidebar_scroll.min(max_scroll);
    let w = list.width as usize;
    let mut hits = Vec::new();
    let mut y = list.y;
    for row in &rows[app.sidebar_scroll..] {
        let r = Rect { x: list.x, y, width: list.width, height: row.height() };
        if r.bottom() > list.bottom() {
            break;
        }
        y = r.bottom();
        let i = match row {
            Row::Chat(i) => *i,
            Row::Group(g) => {
                if g.is_empty() {
                    // Chats without a group: a line sets them apart.
                    let line = format!(" {}", "─".repeat(w.saturating_sub(2)));
                    f.render_widget(Paragraph::new(Span::styled(line, fg(BORDER))), r);
                    continue;
                }
                let folded = app.state.folded.contains(g);
                let hov = hovered(app, r);
                let color = app.group_color(g);
                let mut tail = Vec::new();
                if folded {
                    let chats: Vec<_> = app.sessions.iter().filter(|s| s.group == *g).collect();
                    tail.push(Span::styled(format!(" ({})", chats.len()), fg(DIM)));
                    // What its hidden chats need, the most urgent first.
                    let alert = chats.iter().filter_map(|s| chat_alert(s, app.spinner)).min_by_key(|a| a.0);
                    if let Some((_, icon, st)) = alert {
                        tail.push(Span::styled(format!(" {icon}"), st));
                    }
                }
                let room = w.saturating_sub(5 + spans_w(&tail) + if hov { 4 } else { 0 });
                let mut l = vec![
                    Span::styled(if folded { " ▸ " } else { " ▾ " }, fg(DIM)),
                    Span::styled("● ", fg(color)),
                    Span::styled(trunc(g, room), bold(color)),
                ];
                l.extend(tail);
                hits.push((r, Hit::FoldGroup(g.clone())));
                hits.push((Rect { x: r.x + 3, width: 2, ..r }.intersection(r), Hit::GroupColor(g.clone())));
                let used = spans_w(&l);
                if hov && w >= used + 3 {
                    l.push(Span::raw(" ".repeat(w - used - 2)));
                    l.push(Span::styled("✎", fg(CYAN)));
                    hits.push((Rect { x: r.right() - 3, width: 3, ..r }, Hit::RenameGroup(g.clone())));
                }
                let bg = if folded && app.cur().group == *g {
                    SEL
                } else if hov {
                    HOVER
                } else {
                    PANEL
                };
                f.render_widget(Paragraph::new(Line::from(l)).style(Style::default().bg(bg)), r);
                continue;
            }
        };
        let s = &app.sessions[i];
        let selected = i == app.current;
        let hov = hovered(app, r);
        let bg = if selected { SEL } else if hov { HOVER } else { PANEL };
        let (icon, icon_st) = if let Some((_, icon, st)) = chat_alert(s, app.spinner) {
            (icon, st)
        } else if s.mode == Mode::Agent {
            ("◇".to_string(), fg(PURPLE))
        } else {
            ("○".to_string(), fg(DIM))
        };
        let show_x = selected || hov;
        let title_w = w.saturating_sub(if show_x { 8 } else { 4 });
        let title_st = if selected { bold(FG) } else { fg(FG) };
        let mut l1 = vec![
            Span::raw(" "),
            Span::styled(icon, icon_st),
            Span::raw(" "),
            Span::styled(trunc(&s.display_title(), title_w), title_st),
        ];
        let used = spans_w(&l1);
        if show_x && w > used + 4 {
            l1.push(Span::raw(" ".repeat(w - used - 4)));
            l1.push(Span::styled("✎ ", fg(if selected { CYAN } else { DIM })));
            l1.push(Span::styled("✕", fg(if selected { RED } else { DIM })));
        }
        let when = when(s);
        let model = s.model.rsplit('/').next().unwrap_or(&s.model);
        // Marks: working in another synapsis (a window or the background one), and a draft not sent yet (not for the open chat).
        // First, so a narrow panel still shows them.
        let in_bg = if s.rt.background { t("trabajando · ", "working · ") } else { "" };
        let draft = if !selected && !s.draft.trim().is_empty() { t("✎ borrador · ", "✎ draft · ") } else { "" };
        let l2 = Line::from(Span::styled(
            trunc(&format!("   {in_bg}{draft}{} · {} · {}", when, s.mode.label().to_lowercase(), model), w),
            fg(DIM),
        ));
        f.render_widget(
            Paragraph::new(vec![Line::from(l1), l2]).style(Style::default().bg(bg)),
            r,
        );
        hits.push((r, Hit::SelectSession(i)));
        if show_x {
            hits.push((Rect { x: r.x + r.width.saturating_sub(5), y: r.y, width: 2, height: 1 }, Hit::RenameSession(i)));
            hits.push((Rect { x: r.x + r.width.saturating_sub(3), y: r.y, width: 3, height: 1 }, Hit::DeleteSession(i)));
        }
    }
    app.hits.extend(hits);
    app.hits.push((divider, Hit::Divider));
}

// ── messages ─────────────────────────────────────────────────────────────────

fn gutter(color: ratatui::style::Color) -> Vec<Span<'static>> {
    vec![Span::styled("┃ ", fg(color))]
}

fn header(r: &mut Rendered, g: &[Span<'static>], label: Vec<Span<'static>>, copy: Option<&str>) {
    let mut l = g.to_vec();
    l.extend(label);
    if let Some(text) = copy.filter(|t| !t.trim().is_empty()) {
        l.push(Span::raw("  "));
        let x = spans_w(&l);
        let copy = t("⧉ copiar", "⧉ copy");
        l.push(Span::styled(copy, fg(FAINT)));
        r.push(Line::from(l));
        r.hit_last(x, str_w(copy), Hit::Copy(text.to_string()));
    } else {
        r.push(Line::from(l));
    }
}

fn tool_call_line(r: &mut Rendered, g: &[Span<'static>], name: &str, args: &str, width: usize) {
    let args: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let summary = tools::summarize(name, &args);
    let mut l = g.to_vec();
    l.push(Span::styled("⚙ ", fg(YELLOW)));
    l.push(Span::styled(name.to_string(), bold(YELLOW)));
    l.push(Span::raw(" "));
    let used = spans_w(&l);
    l.push(Span::styled(trunc(&summary, width.saturating_sub(used)), fg(FG)));
    r.push(Line::from(l));
}

/// The line that folds or unfolds an agent turn.
fn turn_line(r: &mut Rendered, g: &[Span<'static>], label: &str, turn: usize, width: usize) {
    let mut l = g.to_vec();
    let x = spans_w(&l);
    let label = trunc(label, width.saturating_sub(x));
    let w = str_w(&label);
    l.push(Span::styled(label, italic(DIM)));
    r.push(Line::from(l));
    r.hit_last(x, w, Hit::ToggleTurn(turn));
}

/// What a folded turn did, in one line: «▸ Pensamiento y 3 herramientas (bash ×2, read_file)».
fn turn_label(msgs: &[Message], turns: &[Option<usize>], turn: usize) -> String {
    let mut names: Vec<(String, usize)> = Vec::new();
    let mut thought = false;
    for (m, _) in msgs.iter().zip(turns).filter(|(_, t)| **t == Some(turn)) {
        if m.role != Role::Assistant {
            continue;
        }
        thought |= !m.reasoning.trim().is_empty();
        for c in &m.tool_calls {
            match names.iter_mut().find(|(n, _)| *n == c.name) {
                Some((_, k)) => *k += 1,
                None => names.push((c.name.clone(), 1)),
            }
        }
    }
    let n: usize = names.iter().map(|(_, k)| k).sum();
    let list = names
        .iter()
        .map(|(name, k)| if *k > 1 { format!("{name} ×{k}") } else { name.clone() })
        .collect::<Vec<_>>()
        .join(", ");
    let tools = if n == 1 {
        tr!("1 herramienta ({list})", "1 tool ({list})")
    } else {
        tr!("{n} herramientas ({list})", "{n} tools ({list})")
    };
    if thought {
        tr!("▸ Pensamiento y {tools} · clic para ver", "▸ Thinking and {tools} · click to show")
    } else {
        tr!("▸ {tools} · clic para ver", "▸ {tools} · click to show")
    }
}

/// How message `i` is drawn: agent turns fold once they are done, unless opened.
fn fold_for(s: &Session, turns: &[Option<usize>], live: Option<usize>, i: usize) -> Fold {
    let m = &s.messages[i];
    let Some(turn) = turns[i] else { return Fold::None };
    if !matches!(m.role, Role::Assistant | Role::Tool) || live == Some(turn) {
        return Fold::None;
    }
    let open = s.rt.open_turns.contains(&turn);
    if i == turn {
        if open {
            return Fold::OpenStart(turn);
        }
        let answer = s.messages[i..]
            .iter()
            .zip(&turns[i..])
            .filter(|(m, t)| **t == Some(turn) && m.role == Role::Assistant && m.tool_calls.is_empty())
            .map(|(m, _)| m.content.clone())
            .last()
            .unwrap_or_default();
        return Fold::Start(turn, turn_label(&s.messages, turns, turn), answer);
    }
    match (open, m.role) {
        (true, _) => Fold::None,
        (false, Role::Assistant) if m.tool_calls.is_empty() => Fold::Final,
        _ => Fold::Hidden,
    }
}

fn render_message(m: &Message, idx: usize, width: usize, expanded: bool, cont: bool, fold: &Fold) -> Rendered {
    let mut r = Rendered::default();
    if *fold == Fold::Hidden {
        return r;
    }
    match m.role {
        Role::User if m.summary => {
            let g = gutter(CYAN);
            let label = if expanded {
                t("▾ Resumen (clic para ocultar)", "▾ Summary (click to hide)")
            } else {
                t("▸ Resumen del chat (clic para ver)", "▸ Chat summary (click to show)")
            };
            header(&mut r, &g, vec![Span::styled(label, bold(CYAN))], Some(&m.content));
            r.hit_last(spans_w(&g), str_w(label), Hit::ToggleExpand(idx));
            if expanded {
                markdown::render(m.content.trim(), width, &g, fg(FG), &mut r);
            }
            let mut l = g.clone();
            l.push(Span::styled(
                t("El modelo recuerda desde aquí. Lo anterior sigue en pantalla.", "The model remembers from here on. What came before stays on screen."),
                italic(DIM),
            ));
            r.push(Line::from(l));
            r.push(Line::default());
        }
        Role::User => {
            let g = gutter(BLUE);
            let mut label = vec![Span::styled(t("Tú", "You"), bold(BLUE))];
            if m.plan == Some(true) {
                label.push(Span::styled("  ≡ plan", bold(CYAN)));
            }
            if m.web {
                label.push(Span::styled("  ⌕ web", bold(CYAN)));
            }
            if let Some(skill) = &m.skill {
                label.push(Span::styled(format!("  ⚡ {skill}"), bold(PURPLE)));
            }
            let n = m.files.iter().filter(|f| !crate::images::is_image_path(std::path::Path::new(f))).count();
            if n > 0 {
                label.push(Span::styled(
                    format!("  @ {n} {}", if n == 1 { t("archivo", "file") } else { t("archivos", "files") }),
                    bold(GREEN),
                ));
            }
            if !m.images.is_empty() {
                let n = m.images.len();
                label.push(Span::styled(
                    format!("  ▣ {n} {}", if n == 1 { t("imagen", "image") } else { t("imágenes", "images") }),
                    bold(YELLOW),
                ));
            }
            header(&mut r, &g, label, Some(&m.content));
            if m.files.is_empty() && m.images.is_empty() {
                markdown::plain(&m.content, width, &g, fg(FG), &mut r);
            } else {
                for line in m.content.split('\n') {
                    let spans = tag_spans(&line.replace('\t', "    "), &m.files);
                    r.extend(markdown::wrap(spans, width, &g, &g, true));
                }
            }
            for (i, path) in m.images.iter().enumerate() {
                let x = spans_w(&g);
                for row in crate::images::preview(path, width.saturating_sub(x)) {
                    let w = row.len();
                    let mut l = g.clone();
                    l.extend(row);
                    r.push(Line::from(l));
                    r.hit_last(x, w, Hit::OpenImage(path.clone()));
                }
                let mut l = g.clone();
                l.push(Span::styled(tr!("▣ Imagen #{} ", "▣ Image #{} ", i + 1), fg(YELLOW)));
                l.push(Span::styled(format!("· {} ", crate::images::size_label(path)), fg(DIM)));
                let x = spans_w(&l);
                let open = t("abrir", "open");
                l.push(Span::styled(open, fg(FAINT)));
                r.push(Line::from(l));
                r.hit_last(x, str_w(open), Hit::OpenImage(path.clone()));
            }
            r.push(Line::default());
        }
        Role::Assistant => {
            let g = gutter(PURPLE);
            if !cont {
                let model = m.model.clone().unwrap_or_else(|| t("asistente", "assistant").into());
                // Folded, the button copies the answer you see, not the hidden work.
                let copy = match fold {
                    Fold::Start(_, _, answer) => answer,
                    _ => &m.content,
                };
                header(
                    &mut r,
                    &g,
                    vec![Span::styled("◆ ", fg(PURPLE)), Span::styled(model, bold(PURPLE))],
                    Some(copy),
                );
            }
            match fold {
                Fold::Start(turn, label, _) => {
                    turn_line(&mut r, &g, label, *turn, width);
                    return r;
                }
                Fold::OpenStart(turn) => {
                    let label = t("▾ Trabajo del agente (clic para ocultar)", "▾ Agent's work (click to hide)");
                    turn_line(&mut r, &g, label, *turn, width);
                }
                _ => {}
            }
            if !m.reasoning.trim().is_empty() && *fold != Fold::Final {
                let n = m.reasoning.trim().lines().count();
                let label = if expanded {
                    t("▾ Pensamiento (clic para ocultar)", "▾ Thinking (click to hide)").to_string()
                } else {
                    tr!("▸ Pensamiento · {n} líneas (clic para ver)", "▸ Thinking · {n} lines (click to show)")
                };
                let mut l = g.clone();
                let x = spans_w(&l);
                let w = str_w(&label);
                l.push(Span::styled(label, italic(DIM)));
                r.push(Line::from(l));
                r.hit_last(x, w, Hit::ToggleExpand(idx));
                if expanded {
                    let mut gg = g.clone();
                    gg.push(Span::styled("│ ", fg(FAINT)));
                    markdown::plain(m.reasoning.trim(), width, &gg, italic(DIM), &mut r);
                }
            }
            if !m.content.trim().is_empty() {
                markdown::render(m.content.trim_end(), width, &g, fg(FG), &mut r);
            }
            for c in &m.tool_calls {
                tool_call_line(&mut r, &g, &c.name, &c.arguments, width);
            }
            if m.tool_calls.is_empty() {
                r.push(Line::default());
            }
        }
        Role::Tool => {
            let g = gutter(PURPLE);
            let st = if m.is_error { fg(RED) } else { fg(DIM) };
            let lines: Vec<&str> = m.content.trim_end().lines().collect();
            // The agent's checklist is short and worth seeing whole.
            let todo = m.tool_name.as_deref() == Some(tools::TODO) && !m.is_error;
            let limit = if expanded || todo { 400 } else { 3 };
            if lines.is_empty() {
                let mut l = g.clone();
                l.push(Span::styled(t("  ↳ (sin salida)", "  ↳ (no output)"), st));
                r.push(Line::from(l));
            }
            let body_w = width.saturating_sub(6);
            for (i, line) in lines.iter().take(limit).enumerate() {
                let mut first = g.clone();
                first.push(Span::styled(if i == 0 { "  ↳ " } else { "    " }, st));
                let mut cont_p = g.clone();
                cont_p.push(Span::raw("    "));
                if expanded {
                    let line = line.replace('\t', "    ");
                    r.extend(markdown::wrap(vec![Span::styled(line, st)], width, &first, &cont_p, false));
                } else {
                    first.push(Span::styled(trunc(&line.replace('\t', "    "), body_w), st));
                    r.push(Line::from(first));
                }
            }
            if lines.len() > 3 && !(todo && lines.len() <= limit) {
                let label = if expanded && lines.len() <= limit {
                    t("▴ ocultar", "▴ hide").to_string()
                } else if expanded {
                    tr!("… {} líneas más · ▴ ocultar", "… {} more lines · ▴ hide", lines.len() - limit)
                } else {
                    tr!("… +{} líneas (clic para ver)", "… +{} lines (click to show)", lines.len() - limit)
                };
                let mut l = g.clone();
                l.push(Span::raw("    "));
                let x = spans_w(&l);
                let w = str_w(&label);
                l.push(Span::styled(label, italic(FAINT)));
                r.push(Line::from(l));
                r.hit_last(x, w, Hit::ToggleExpand(idx));
            }
        }
        Role::Shell => {
            let g = gutter(ORANGE);
            let cmd = m.command.clone().unwrap_or_default();
            let cmd_line = cmd.lines().next().unwrap_or_default().to_string();
            header(
                &mut r,
                &g,
                vec![
                    Span::styled("$ ", bold(ORANGE)),
                    Span::styled(trunc(&cmd_line, width.saturating_sub(14)), bold(FG)),
                ],
                Some(&m.content),
            );
            output_lines(&mut r, &g, &m.content, expanded, 12, idx, fg(FG), width);
            let (label, st) = match m.exit_code {
                Some(0) => (t("✓ terminado", "✓ done").to_string(), fg(GREEN)),
                Some(c) => (tr!("✖ código de salida {c}", "✖ exit code {c}"), fg(RED)),
                None => (t("■ detenido", "■ stopped").to_string(), fg(YELLOW)),
            };
            let mut l = g.clone();
            l.push(Span::styled(label, st));
            r.push(Line::from(l));
            r.push(Line::default());
        }
        Role::Notice | Role::System => {
            let color = if m.is_error { RED } else { YELLOW };
            let g = gutter(color);
            let mut first = g.clone();
            first.push(Span::styled(if m.is_error { "✖ " } else { "• " }, fg(color)));
            let mut cont_p = g.clone();
            cont_p.push(Span::raw("  "));
            r.extend(markdown::wrap(
                vec![Span::styled(m.content.clone(), fg(color))],
                width,
                &first,
                &cont_p,
                true,
            ));
            r.push(Line::default());
        }
    }
    r
}

/// Text with the `@tags` that were sent as files highlighted.
fn tag_spans(line: &str, tags: &[String]) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut plain = String::new();
    for (i, word) in line.split(' ').enumerate() {
        if i > 0 {
            plain.push(' ');
        }
        let tagged = word
            .strip_prefix('@')
            .is_some_and(|w| tags.iter().any(|t| w == t || w.trim_end_matches([',', ';', ':', ')', '!', '?', '.']) == t));
        // `[Imagen #1]`, or `[Image #1]` when written in English.
        let opener = ["[Imagen ", "[Image "].into_iter().find(|o| plain.ends_with(o));
        let image = word.starts_with('#') && word.trim_end_matches([',', '.', ':', ';']).ends_with(']');
        if let Some(opener) = opener.filter(|_| image) {
            plain.truncate(plain.len() - opener.len());
            if !plain.is_empty() {
                out.push(Span::styled(std::mem::take(&mut plain), fg(FG)));
            }
            out.push(Span::styled(format!("{opener}{word}"), bold(YELLOW)));
        } else if tagged {
            if !plain.is_empty() {
                out.push(Span::styled(std::mem::take(&mut plain), fg(FG)));
            }
            out.push(Span::styled(word.to_string(), bold(GREEN)));
        } else {
            plain.push_str(word);
        }
    }
    if !plain.is_empty() {
        out.push(Span::styled(plain, fg(FG)));
    }
    out
}

fn is_continuation(msgs: &[Message], idx: usize) -> bool {
    msgs[..idx]
        .iter()
        .rev()
        .find(|m| m.role != Role::Notice)
        .is_some_and(|m| m.role == Role::Tool || (m.role == Role::Assistant && !m.tool_calls.is_empty()))
}

/// Command output: the first `limit` lines, or all of them when expanded.
#[allow(clippy::too_many_arguments)]
fn output_lines(
    r: &mut Rendered,
    g: &[Span<'static>],
    text: &str,
    expanded: bool,
    limit: usize,
    idx: usize,
    st: Style,
    width: usize,
) {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.is_empty() {
        let mut l = g.to_vec();
        l.push(Span::styled(t("(sin salida)", "(no output)"), italic(DIM)));
        r.push(Line::from(l));
        return;
    }
    let shown = if expanded { lines.len().min(2000) } else { limit };
    let mut pre = g.to_vec();
    pre.push(Span::styled("│ ", fg(FAINT)));
    for line in lines.iter().take(shown) {
        let line = line.replace('\t', "    ");
        if expanded {
            r.extend(markdown::wrap(vec![Span::styled(line, st)], width, &pre, &pre, false));
        } else {
            let mut l = pre.clone();
            l.push(Span::styled(trunc(&line, width.saturating_sub(spans_w(&pre))), st));
            r.push(Line::from(l));
        }
    }
    if lines.len() > limit {
        let label = if expanded && lines.len() <= shown {
            t("▴ ocultar", "▴ hide").to_string()
        } else if expanded {
            tr!("… {} líneas más · ▴ ocultar", "… {} more lines · ▴ hide", lines.len() - shown)
        } else {
            tr!("… +{} líneas (clic para ver todo)", "… +{} lines (click to show all)", lines.len() - shown)
        };
        let mut l = g.to_vec();
        let x = spans_w(&l);
        let w = str_w(&label);
        l.push(Span::styled(label, italic(FAINT)));
        r.push(Line::from(l));
        r.hit_last(x, w, Hit::ToggleExpand(idx));
    }
}

fn render_streaming(s: &Session, width: usize, spinner: usize) -> Option<Rendered> {
    let st = s.rt.stream.as_ref()?;
    let spin = SPINNER[spinner % SPINNER.len()];
    if let Some(cmd) = &st.shell {
        let g = gutter(ORANGE);
        let mut r = Rendered::default();
        let cmd_line = cmd.lines().next().unwrap_or_default().to_string();
        header(
            &mut r,
            &g,
            vec![
                Span::styled("$ ", bold(ORANGE)),
                Span::styled(trunc(&cmd_line, width.saturating_sub(8)), bold(FG)),
                Span::styled(format!("  {spin}"), fg(YELLOW)),
            ],
            None,
        );
        let out = crate::shell::clean(&st.text);
        let lines: Vec<&str> = out.trim_end().lines().collect();
        let mut pre = g.clone();
        pre.push(Span::styled("│ ", fg(FAINT)));
        let skip = lines.len().saturating_sub(20);
        if skip > 0 {
            let mut l = g.clone();
            l.push(Span::styled(tr!("… {skip} líneas anteriores", "… {skip} earlier lines"), italic(FAINT)));
            r.push(Line::from(l));
        }
        for line in &lines[skip..] {
            let mut l = pre.clone();
            l.push(Span::styled(trunc(&line.replace('\t', "    "), width.saturating_sub(4)), fg(FG)));
            r.push(Line::from(l));
        }
        let mut l = g.clone();
        l.push(Span::styled(tr!("{spin} ejecutando… (Esc para detener)", "{spin} running… (Esc to stop)"), italic(DIM)));
        r.push(Line::from(l));
        return Some(r);
    }
    let g = gutter(PURPLE);
    let mut r = Rendered::default();
    if !is_continuation(&s.messages, s.messages.len()) {
        header(
            &mut r,
            &g,
            vec![
                Span::styled("◆ ", fg(PURPLE)),
                Span::styled(s.model.clone(), bold(PURPLE)),
                Span::styled(format!("  {spin}"), fg(YELLOW)),
            ],
            None,
        );
    }
    if !st.reasoning.trim().is_empty() && st.text.is_empty() {
        let mut l = g.clone();
        l.push(Span::styled(tr!("{spin} Pensando…", "{spin} Thinking…"), italic(DIM)));
        r.push(Line::from(l));
        let tail: Vec<&str> = st.reasoning.trim().lines().rev().take(3).collect();
        for line in tail.into_iter().rev() {
            let mut l = g.clone();
            l.push(Span::styled("│ ", fg(FAINT)));
            let used = spans_w(&l);
            l.push(Span::styled(trunc(line, width.saturating_sub(used)), italic(FAINT)));
            r.push(Line::from(l));
        }
    }
    if !st.text.is_empty() {
        markdown::render(&st.text, width, &g, fg(FG), &mut r);
    }
    if let Some((name, bytes)) = &st.tool_progress {
        let mut l = g.clone();
        l.push(Span::styled("⚙ ", fg(YELLOW)));
        l.push(Span::styled(name.clone(), bold(YELLOW)));
        l.push(Span::styled(
            tr!("  {spin} preparando… {:.1} KB", "  {spin} preparing… {:.1} KB", *bytes as f64 / 1024.0),
            fg(DIM),
        ));
        r.push(Line::from(l));
    }
    // The call itself is already drawn with the message that made it.
    if let Some(call) = &st.running {
        let name = &call.name;
        let mut l = g.clone();
        l.push(Span::styled(tr!("  {spin} ejecutando {name}…", "  {spin} running {name}…"), fg(YELLOW)));
        r.push(Line::from(l));
        // The explorer's current step.
        if let Some(step) = &st.sub {
            let mut l = g.clone();
            l.push(Span::styled("    ↳ ", fg(FAINT)));
            let used = spans_w(&l);
            l.push(Span::styled(trunc(step, width.saturating_sub(used)), fg(DIM)));
            r.push(Line::from(l));
        }
    }
    if let Some(p) = &s.rt.approval {
        let mut l = g.clone();
        let waiting = if p.is_question() {
            t("  ⏸ esperando tu respuesta…", "  ⏸ waiting for your answer…")
        } else {
            t("  ⏸ esperando tu aprobación…", "  ⏸ waiting for your approval…")
        };
        l.push(Span::styled(waiting, bold(ORANGE)));
        r.push(Line::from(l));
    }
    if st.text.is_empty()
        && st.reasoning.trim().is_empty()
        && st.tool_progress.is_none()
        && st.running.is_none()
        && s.rt.approval.is_none()
    {
        let mut l = g.clone();
        l.push(Span::styled(tr!("{spin} pensando…", "{spin} thinking…"), italic(DIM)));
        r.push(Line::from(l));
    }
    // Messages waiting for the agent's next step.
    for m in s.rt.queue.lock().unwrap().iter() {
        let mut l = g.clone();
        l.push(Span::styled(t("  ⏳ en cola: ", "  ⏳ queued: "), fg(CYAN)));
        let used = spans_w(&l);
        let first = m.content.lines().next().unwrap_or_default();
        l.push(Span::styled(trunc(first, width.saturating_sub(used)), fg(FG)));
        r.push(Line::from(l));
    }
    Some(r)
}

fn draw_welcome(f: &mut Frame, app: &mut App, area: Rect) {
    let s = app.cur();
    let logo = [
        "█▀▀ ▀▄▀ █▄ █ ▄▀█ █▀█ █▀▀ █ █▀▀",
        "▄▄█  █  █ ▀█ █▀█ █▀▀ ▄▄█ █ ▄▄█",
    ];
    let model = if s.model.is_empty() {
        t("elige un modelo ▾", "choose a model ▾").to_string()
    } else {
        format!("{} › {} ▾", s.provider, s.model)
    };
    let mut lines: Vec<(Line<'static>, Option<Hit>)> = Vec::new();
    for l in logo {
        lines.push((Line::from(Span::styled(l, bold(PURPLE))), None));
    }
    lines.push((Line::from(Span::styled(t("Chat y agentes de IA en tu terminal", "AI chat and agents in your terminal"), fg(DIM))), None));
    lines.push((Line::default(), None));
    lines.push((
        Line::from(vec![Span::styled(t("Modelo  ", "Model   "), fg(DIM)), Span::styled(model, fg(CYAN))]),
        Some(Hit::OpenPicker),
    ));
    let mode_st = if s.mode == Mode::Agent { bold(PURPLE) } else { bold(BLUE) };
    lines.push((
        Line::from(vec![
            Span::styled(t("Modo    ", "Mode    "), fg(DIM)),
            Span::styled(s.mode.label(), mode_st),
            Span::styled(t("  (Shift+Tab para cambiar)", "  (Shift+Tab to change)"), fg(FAINT)),
        ]),
        Some(Hit::SetMode(s.mode.toggle())),
    ));
    if s.mode == Mode::Agent {
        let m = s.agent_mode();
        lines.push((
            Line::from(vec![
                Span::styled(t("Permiso ", "Access  "), fg(DIM)),
                Span::styled(m.label(), bold(agent_color(m))),
                Span::styled(t("  (Tab para cambiar)", "  (Tab to change)"), fg(FAINT)),
            ]),
            Some(Hit::CycleAgentMode),
        ));
    }
    lines.push((
        Line::from(vec![
            Span::styled(t("Carpeta ", "Folder  "), fg(DIM)),
            Span::styled(short_path(&app.cwd), fg(FG)),
        ]),
        None,
    ));
    lines.push((Line::default(), None));
    for (k, d) in [
        ("Enter", t("enviar", "send")),
        ("Shift+Enter", t("nueva línea", "new line")),
        (t("!comando", "!command"), t("ejecutar en la shell", "run in the shell")),
        ("Ctrl+P", t("cambiar de modelo", "change model")),
        ("Ctrl+N", t("nuevo chat", "new chat")),
        ("F1", t("todos los atajos", "all shortcuts")),
    ] {
        lines.push((
            Line::from(vec![Span::styled(format!("{k:>12}  "), fg(BLUE)), Span::styled(d, fg(DIM))]),
            None,
        ));
    }
    let h = lines.len() as u16;
    let w = 48u16.min(area.width);
    let r = Rect {
        x: area.x + area.width.saturating_sub(w) / 2,
        y: area.y + area.height.saturating_sub(h) / 2,
        width: w,
        height: h.min(area.height),
    };
    for (i, (line, hit)) in lines.into_iter().enumerate() {
        let lr = Rect { y: r.y + i as u16, height: 1, ..r };
        if lr.y >= area.y + area.height {
            break;
        }
        let style = if hit.is_some() && hovered(app, lr) { Style::default().bg(HOVER) } else { Style::default() };
        f.render_widget(Paragraph::new(line).style(style), lr);
        if let Some(hit) = hit {
            app.hits.push((lr, hit));
        }
    }
}

fn draw_messages(f: &mut Frame, app: &mut App, area: Rect) {
    app.l_messages = area;
    app.hits.push((area, Hit::Messages));
    let content = Rect {
        x: area.x + 1,
        y: area.y,
        width: area.width.saturating_sub(3),
        height: area.height,
    };
    let width = content.width as usize;
    let spinner = app.spinner;
    let idx = app.current;
    if app.sessions[idx].messages.is_empty() && app.sessions[idx].rt.stream.is_none() {
        draw_welcome(f, app, area);
        return;
    }

    // Render (or reuse) every message.
    {
        let s = &mut app.sessions[idx];
        let turns = crate::session::turns(&s.messages);
        // The turn the agent is still working on stays open, to follow what it does.
        let live = if s.busy() { turns.last().copied().flatten() } else { None };
        for i in 0..s.messages.len() {
            let exp = s.rt.expanded.contains(&i);
            let fold = fold_for(s, &turns, live, i);
            let fresh = matches!(s.rt.cache.get(&i), Some((w, e, f, _)) if *w as usize == width && *e == exp && *f == fold);
            if !fresh {
                let cont = s.messages[i].role == Role::Assistant && is_continuation(&s.messages, i);
                let r = render_message(&s.messages[i], i, width, exp, cont, &fold);
                s.rt.cache.insert(i, (width as u16, exp, fold, r));
            }
        }
    }
    let s = &app.sessions[idx];
    let streaming = render_streaming(s, width, spinner);
    let blocks: Vec<&Rendered> = (0..s.messages.len())
        .map(|i| &s.rt.cache[&i].3)
        .chain(streaming.iter())
        .collect();
    let total: usize = blocks.iter().map(|b| b.lines.len()).sum();
    let view = area.height as usize;
    let max_scroll = total.saturating_sub(view);
    let scroll = if s.rt.follow { max_scroll } else { s.rt.scroll.min(max_scroll) };

    let mut visible: Vec<Line<'static>> = Vec::with_capacity(view);
    let mut hits = Vec::new();
    let mut offset = 0;
    for b in &blocks {
        let n = b.lines.len();
        if offset + n > scroll && offset < scroll + view {
            for (li, line) in b.lines.iter().enumerate() {
                let g = offset + li;
                if g >= scroll && g < scroll + view {
                    visible.push(line.clone());
                }
            }
            for h in &b.hits {
                let g = offset + h.line;
                if g >= scroll && g < scroll + view {
                    let y = content.y + (g - scroll) as u16;
                    let x0 = content.x + h.x0.min(content.width);
                    let w = h.x1.min(content.width).saturating_sub(h.x0.min(content.width));
                    if w > 0 {
                        hits.push((Rect { x: x0, y, width: w, height: 1 }, h.hit.clone()));
                    }
                }
            }
        }
        offset += n;
        if offset >= scroll + view {
            break;
        }
    }
    drop(blocks);

    // Hover underline for clickable spans.
    let widths: Vec<usize> = visible.iter().map(|l| spans_w(&l.spans)).collect();
    f.render_widget(Paragraph::new(visible), content);
    for (r, _) in &hits {
        if hovered(app, *r) {
            f.buffer_mut().set_style(*r, Style::default().fg(CYAN).add_modifier(Modifier::UNDERLINED));
        }
    }
    if let Some(sel) = app.selection.filter(|s| s.area == SelArea::Messages && s.moved) {
        for (row, w) in widths.iter().enumerate() {
            if let Some((c0, c1)) = sel.cols(scroll + row) {
                highlight(f, content, row as u16, c0, c1.min(*w));
            }
        }
    }

    if total > view {
        let bar = Rect { x: area.x + area.width - 1, y: area.y, width: 1, height: area.height };
        let mut state = ScrollbarState::new(max_scroll + 1).position(scroll).viewport_content_length(view);
        f.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(Some("│"))
                .track_style(fg(FAINT))
                .thumb_symbol("┃")
                .thumb_style(fg(if app.drag.is_some() { BLUE } else { DIM })),
            bar,
            &mut state,
        );
        hits.push((Rect { x: bar.x.saturating_sub(1), width: 2, ..bar }, Hit::Scrollbar));
        if !s.rt.follow {
            let label = t(" ↓ nuevo abajo · End ", " ↓ new below · End ");
            let w = str_w(label) as u16;
            let r = Rect {
                x: area.x + area.width.saturating_sub(w + 3),
                y: area.y + area.height - 1,
                width: w,
                height: 1,
            };
            if s.busy() {
                f.render_widget(Paragraph::new(Span::styled(label, Style::default().fg(PANEL).bg(BLUE))), r);
            }
        }
    }
    let s = &mut app.sessions[idx];
    s.rt.max_scroll = max_scroll;
    s.rt.scroll = scroll;
    app.hits.extend(hits);
}

/// Paint columns [c0, c1) of a row of `area` as selected.
fn highlight(f: &mut Frame, area: Rect, row: u16, c0: usize, c1: usize) {
    let c1 = c1.min(area.width as usize);
    if c0 >= c1 || row >= area.height {
        return;
    }
    let r = Rect { x: area.x + c0 as u16, y: area.y + row, width: (c1 - c0) as u16, height: 1 };
    f.buffer_mut().set_style(r, Style::default().bg(SELECT).fg(FG));
}

/// Display columns [c0, c1) of a string.
fn slice_cols(s: &str, c0: usize, c1: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for ch in s.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if col >= c1 {
            break;
        }
        if col >= c0 {
            out.push(ch);
        }
        col += w;
    }
    out
}

/// The text of a mouse selection over the messages, as it reads on screen
/// (without the colored bar on the left of each message).
pub fn selection_text(app: &App, sel: &Selection) -> String {
    let width = app.l_messages.width.saturating_sub(3) as usize;
    let s = app.cur();
    let streaming = render_streaming(s, width, app.spinner);
    let lines = (0..s.messages.len())
        .filter_map(|i| s.rt.cache.get(&i).map(|c| &c.3))
        .chain(streaming.iter())
        .flat_map(|b| b.lines.iter());
    let ((a, _), (b, _)) = sel.range();
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.enumerate().take(b + 1).skip(a) {
        let Some((mut c0, c1)) = sel.cols(i) else { continue };
        let text: String = line.spans.iter().map(|sp| sp.content.as_ref()).collect();
        if text.starts_with("┃ ") {
            c0 = c0.max(2);
        }
        out.push(slice_cols(&text, c0, c1).trim_end().to_string());
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|l| l.is_empty()) {
        out.remove(0);
    }
    out.join("\n")
}

// ── input ────────────────────────────────────────────────────────────────────

fn draw_input(f: &mut Frame, app: &mut App, area: Rect) {
    app.l_input = area;
    let s = app.cur();
    let busy = s.busy();
    let mode = s.mode;
    let shell_mode = app.input.lines.first().is_some_and(|l| l.starts_with('!'));
    let color = if shell_mode {
        ORANGE
    } else if mode == Mode::Agent {
        PURPLE
    } else {
        BLUE
    };
    let label = if shell_mode { "Shell" } else { mode.label() };
    let mut title = vec![Span::styled("─ ", fg(color)), Span::styled(format!("{label} "), bold(color))];
    let agent = (mode == Mode::Agent && !shell_mode).then(|| s.agent_mode());
    let mode_x = area.x + 1 + spans_w(&title) as u16;
    if let Some(m) = agent {
        title.push(Span::styled(format!("· {} ", m.label()), bold(agent_color(m))));
    }
    let title_w = spans_w(&title) as u16;
    let mode_hit = Rect { x: mode_x, y: area.y, width: (area.x + 1 + title_w).saturating_sub(mode_x), height: 1 };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(fg(color))
        .title(Line::from(title));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let text = Rect { x: inner.x + 1, y: inner.y, width: inner.width.saturating_sub(2), height: inner.height };
    app.l_input_text = text;
    app.hits.push((area, Hit::Input));
    if agent.is_some() {
        app.hits.push((mode_hit, Hit::CycleAgentMode));
    }

    let w = text.width.max(2) as usize;
    let h = text.height.max(1) as usize;
    app.input.ensure_visible(w, h);
    if app.input.is_empty() {
        let hint = match agent {
            Some(m) => tr!("Pide algo al agente… ({})", "Ask the agent… ({})", m.describe()),
            None => t("Escribe un mensaje…", "Write a message…").into(),
        };
        f.render_widget(Paragraph::new(Span::styled(trunc(&hint, w), italic(FAINT))), text);
    } else {
        let rows = app.input.visual_rows(w);
        let lines: Vec<Line> = rows
            .iter()
            .skip(app.input.scroll)
            .take(h)
            .map(|&(li, s, e)| {
                Line::from(app.input.lines[li].chars().skip(s).take(e - s).collect::<String>())
            })
            .collect();
        let widths: Vec<usize> = lines.iter().map(|l| spans_w(&l.spans)).collect();
        f.render_widget(Paragraph::new(lines).style(fg(FG)), text);
        if let Some(sel) = app.selection.filter(|s| s.area == SelArea::Input && s.moved) {
            for (row, w) in widths.iter().enumerate() {
                if let Some((c0, c1)) = sel.cols(app.input.scroll + row) {
                    highlight(f, text, row as u16, c0, c1.min(*w));
                }
            }
        }
    }
    let modal_open = !matches!(app.modal, Modal::None) || app.cur().rt.approval.is_some();
    if !modal_open {
        let (vr, x) = app.input.cursor_visual(w);
        if vr >= app.input.scroll && vr < app.input.scroll + h {
            f.set_cursor_position(Position {
                x: text.x + x as u16,
                y: text.y + (vr - app.input.scroll) as u16,
            });
        }
    }

    // Hints on the top border, button on the bottom border.
    let hint = if shell_mode {
        t(" Enter ejecutar en la shell · el modelo verá la salida ", " Enter run in the shell · the model will see the output ")
    } else {
        t(" Enter enviar · ⇧Enter nueva línea · ! para la shell ", " Enter send · ⇧Enter new line · ! for the shell ")
    };
    let hw = str_w(hint) as u16;
    if area.width > hw + title_w + 6 {
        let r = Rect { x: area.x + area.width - hw - 2, y: area.y, width: hw, height: 1 };
        f.render_widget(Paragraph::new(Span::styled(hint, fg(FAINT))), r);
    }
    let (label, st, hit) = if busy {
        (t(" ■ Detener (Esc) ", " ■ Stop (Esc) "), Style::default().fg(PANEL).bg(RED).add_modifier(Modifier::BOLD), Hit::Stop)
    } else {
        (
            if shell_mode { t(" ➤ Ejecutar ", " ➤ Run ") } else { t(" ➤ Enviar ", " ➤ Send ") },
            Style::default().fg(PANEL).bg(color).add_modifier(Modifier::BOLD),
            Hit::Send,
        )
    };
    let bw = str_w(label) as u16;
    if area.width > bw + 4 {
        let r = Rect { x: area.x + area.width - bw - 2, y: area.y + area.height - 1, width: bw, height: 1 };
        let st = if hovered(app, r) { st.add_modifier(Modifier::REVERSED) } else { st };
        f.render_widget(Paragraph::new(Span::styled(label, st)), r);
        app.hits.push((r, hit));
    }
}

// ── status bar ───────────────────────────────────────────────────────────────

fn short_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    match dirs::home_dir() {
        Some(home) if s.starts_with(&home.display().to_string()) => {
            format!("~{}", &s[home.display().to_string().len()..])
        }
        _ => s,
    }
}

/// 1.2k, 32k, 1M: rounded down, so 32768 is the usual "32k".
fn fmt_tokens(n: u64) -> String {
    let short = |n: u64, unit: u64, s: &str| {
        let tenths = n * 10 / unit;
        if tenths >= 100 || tenths % 10 == 0 { format!("{}{s}", tenths / 10) } else { format!("{}.{}{s}", tenths / 10, tenths % 10) }
    };
    match n {
        1_000_000.. => short(n, 1_000_000, "M"),
        1000.. => short(n, 1000, "k"),
        _ => n.to_string(),
    }
}

fn draw_status(f: &mut Frame, app: &mut App, area: Rect) {
    f.render_widget(Block::new().style(Style::default().bg(PANEL)), area);
    let s = app.cur();
    let (context, context_color) = context_label(s.context, app.context_window(&s.provider, &s.model));
    let path = format!("{} ", short_path(&app.cwd));
    let right = if context.is_empty() { format!(" {path}") } else { format!(" {context} │ {path}") };
    let rw = (str_w(&right) as u16).min(area.width / 2);
    let left_w = area.width.saturating_sub(rw) as usize;
    let left = match app.status_text() {
        Some((msg, err)) => Span::styled(
            trunc(&format!(" {msg}"), left_w),
            if err { bold(RED) } else { fg(GREEN) },
        ),
        None => {
            let hint = if s.busy() {
                t(
                    " Enter pone en cola · /btw pregunta de paso · Esc detener · Ctrl+N otro chat · F1 ayuda",
                    " Enter queues · /btw side question · Esc stop · Ctrl+N another chat · F1 help",
                )
            } else {
                t(
                    " / comandos · ! shell · ⇧Tab chat/agente · Tab permisos · Ctrl+P modelo · Ctrl+N nuevo · F2 renombrar · F1 ayuda · Ctrl+Q salir",
                    " / commands · ! shell · ⇧Tab chat/agent · Tab access · Ctrl+P model · Ctrl+N new · F2 rename · F1 help · Ctrl+Q quit",
                )
            };
            Span::styled(trunc(hint, left_w), fg(DIM))
        }
    };
    f.render_widget(Paragraph::new(left), area);
    let r = Rect { x: area.x + area.width - rw, y: area.y, width: rw, height: 1 };
    let line = if context.is_empty() {
        Line::from(Span::styled(right, fg(DIM)))
    } else {
        Line::from(vec![
            Span::raw(" "),
            Span::styled(context, fg(context_color)),
            Span::styled(format!(" │ {path}"), fg(DIM)),
        ])
    };
    f.render_widget(Paragraph::new(line), r);
}

/// "contexto 12k/32k · 37%": what the model read and wrote at the last answer,
/// out of what fits. Yellow from 80% on, red from 95%, with a hint to summarize.
pub fn context_label(used: u64, window: Option<u64>) -> (String, ratatui::style::Color) {
    match (used, window) {
        (0, None) => (String::new(), DIM),
        (0, Some(w)) => (tr!("contexto –/{}", "context –/{}", fmt_tokens(w)), DIM),
        (u, None) => (tr!("contexto {}", "context {}", fmt_tokens(u)), DIM),
        (u, Some(w)) => {
            let pct = u * 100 / w.max(1);
            let label = tr!("contexto {}/{} · {pct}%", "context {}/{} · {pct}%", fmt_tokens(u), fmt_tokens(w));
            match pct {
                95.. => (format!("{label} · /compact"), RED),
                80.. => (format!("{label} · /compact"), YELLOW),
                _ => (label, DIM),
            }
        }
    }
}

// ── modals ───────────────────────────────────────────────────────────────────

fn modal_block(title: &str, color: ratatui::style::Color) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(fg(color))
        .title(Line::from(Span::styled(format!(" {title} "), bold(color))))
        .style(Style::default().bg(PANEL2))
}

/// Box with a search line, shared by the lists of models and chats. Returns the
/// area of the list, or None if it does not fit.
fn picker_frame(f: &mut Frame, app: &mut App, area: Rect, title: &str, hint: &str, filter: &str) -> Option<Rect> {
    let rect = centered(area, (area.width * 7 / 10).max(50), (area.height * 7 / 10).max(14));
    app.hits.push((area, Hit::CloseModal));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let block = modal_block(title, BLUE)
        .title_bottom(Line::from(Span::styled(format!(" {hint} "), fg(DIM))).right_aligned());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    if inner.height < 4 {
        return None;
    }
    let search = Line::from(vec![
        Span::styled(t(" Buscar: ", " Search: "), fg(DIM)),
        Span::styled(filter.to_string(), bold(FG)),
        Span::styled("▏", fg(BLUE)),
    ]);
    f.render_widget(Paragraph::new(search), Rect { height: 1, ..inner });
    f.render_widget(
        Paragraph::new(Span::styled("─".repeat(inner.width as usize), fg(BORDER))),
        Rect { y: inner.y + 1, height: 1, ..inner },
    );
    Some(Rect { y: inner.y + 2, height: inner.height - 2, ..inner })
}

/// Keep the selected row of a list of `len` rows visible in `h` lines.
fn picker_scroll(p: &mut Picker, len: usize, h: usize) {
    if p.sel < p.scroll {
        p.scroll = p.sel.saturating_sub(1);
    } else if p.sel >= p.scroll + h {
        p.scroll = p.sel + 1 - h;
    }
    p.scroll = p.scroll.min(len.saturating_sub(h));
}

fn draw_theme(f: &mut Frame, app: &mut App, area: Rect) {
    let rect = centered(area, 44, THEMES.len() as u16 + 2);
    app.hits.push((area, Hit::CloseModal));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let hint = Line::from(Span::styled(t(" ↑↓ ver · Enter guardar · Esc cancelar ", " ↑↓ preview · Enter save · Esc cancel "), fg(DIM))).right_aligned();
    let block = modal_block(t("Tema", "Theme"), BLUE).title_bottom(hint);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    for (i, t) in THEMES.iter().enumerate().take(inner.height as usize) {
        let r = Rect { y: inner.y + i as u16, height: 1, ..inner };
        let saved = i == index(&app.state.theme);
        let line = Line::from(vec![
            Span::styled(if saved { "  ● " } else { "    " }, fg(GREEN)),
            Span::styled(if t.name == "Claro" { self::t("Claro", "Light") } else { t.name }, fg(FG)),
        ]);
        let bg = if i == app.theme { SEL } else if hovered(app, r) { HOVER } else { PANEL2 };
        f.render_widget(Paragraph::new(line).style(Style::default().bg(bg)), r);
        app.hits.push((r, Hit::PickTheme(i)));
    }
}

/// Previous chats, to continue one.
fn draw_resume(f: &mut Frame, app: &mut App, area: Rect) {
    let entries = app.resume_entries();
    let Modal::Resume(p) = &app.modal else { return };
    let filter = p.filter.clone();
    let hint = t("↑↓ mover · Enter continuar · Esc cerrar · escribe para buscar", "↑↓ move · Enter continue · Esc close · type to search");
    let Some(list) = picker_frame(f, app, area, t("Continuar un chat", "Continue a chat"), hint, &filter) else { return };
    let h = list.height as usize;
    let Modal::Resume(p) = &mut app.modal else { return };
    picker_scroll(p, entries.len(), h);
    let (sel, scroll) = (p.sel, p.scroll);
    if entries.is_empty() {
        f.render_widget(Paragraph::new(Span::styled(t("    Ningún chat coincide", "    No chat matches"), italic(DIM))), list);
    }
    for (row, (pos, &i)) in entries.iter().enumerate().skip(scroll).take(h).enumerate() {
        let r = Rect { y: list.y + row as u16, height: 1, ..list };
        let w = r.width as usize;
        let s = &app.sessions[i];
        let group = if s.group.is_empty() { String::new() } else { trunc(&format!("● {}", s.group), w / 3) };
        let right = format!("  {} ", when(s));
        let title = trunc(&s.display_title(), w.saturating_sub(4 + str_w(&group) + str_w(&right)));
        let gap = w.saturating_sub(2 + str_w(&title) + str_w(&group) + str_w(&right));
        let line = Line::from(vec![
            Span::styled(format!("  {title}"), fg(FG)),
            Span::raw(" ".repeat(gap)),
            Span::styled(group, fg(app.group_color(&s.group))),
            Span::styled(right, fg(DIM)),
        ]);
        let st = if pos == sel {
            Style::default().bg(SEL).add_modifier(Modifier::BOLD)
        } else if hovered(app, r) {
            Style::default().bg(HOVER)
        } else {
            Style::default()
        };
        f.render_widget(Paragraph::new(line).style(st), r);
        app.hits.push((r, Hit::ResumeEntry(i)));
    }
}

fn draw_picker(f: &mut Frame, app: &mut App, area: Rect) {
    let entries = app.picker_entries();
    let Modal::Picker(p) = &app.modal else { return };
    let filter = p.filter.clone();
    let hint = t(
        "↑↓ mover · Enter elegir · Esc cerrar · Ctrl+R recargar · escribe proveedor/modelo para uno propio",
        "↑↓ move · Enter choose · Esc close · Ctrl+R reload · type provider/model for your own",
    );
    let Some(list) = picker_frame(f, app, area, t("Elegir modelo", "Choose model"), hint, &filter) else { return };
    let h = list.height as usize;
    let Modal::Picker(p) = &mut app.modal else { return };
    picker_scroll(p, entries.len(), h);
    let (sel, scroll) = (p.sel, p.scroll);
    let (cur_p, cur_m) = (app.cur().provider.clone(), app.cur().model.clone());
    let mut hits = Vec::new();
    for (row, (i, e)) in entries.iter().enumerate().skip(scroll).take(h).enumerate() {
        let r = Rect { y: list.y + row as u16, height: 1, ..list };
        let w = r.width as usize;
        let line = match e.kind {
            EntryKind::Header => Line::from(vec![
                Span::styled(format!(" {}", e.label), bold(PURPLE)),
                Span::styled(format!("  {}", e.detail), fg(FAINT)),
            ]),
            EntryKind::Info => Line::from(Span::styled(trunc(&format!("    {}", e.label), w), italic(DIM))),
            EntryKind::Action => {
                let color = if e.provider.is_empty() { GREEN } else { YELLOW };
                let pad = if e.provider.is_empty() { " " } else { "    " };
                Line::from(Span::styled(trunc(&format!("{pad}{}", e.label), w), fg(color)))
            }
            EntryKind::Model => {
                let current = e.provider == cur_p && e.model == cur_m;
                Line::from(vec![
                    Span::styled(if current { "  ● " } else { "    " }, fg(GREEN)),
                    Span::styled(trunc(&e.label, w.saturating_sub(5)), fg(FG)),
                ])
            }
        };
        let selectable = matches!(e.kind, EntryKind::Model | EntryKind::Action);
        let st = if selectable && i == sel {
            Style::default().bg(SEL).add_modifier(Modifier::BOLD)
        } else if selectable && hovered(app, r) {
            Style::default().bg(HOVER)
        } else {
            Style::default()
        };
        f.render_widget(Paragraph::new(line).style(st), r);
        if selectable {
            hits.push((r, Hit::PickEntry(i)));
        }
    }
    app.l_picker = list;
    app.hits.extend(hits);
}

fn buttons(f: &mut Frame, app: &mut App, y: u16, area: Rect, items: &[(&str, ratatui::style::Color, Hit)]) {
    let total: u16 = items.iter().map(|(l, _, _)| str_w(l) as u16 + 2).sum();
    let mut x = area.x + area.width.saturating_sub(total) / 2;
    for (label, color, hit) in items {
        let w = str_w(label) as u16;
        let r = Rect { x, y, width: w, height: 1 };
        let st = if hovered(app, r) {
            Style::default().fg(PANEL).bg(*color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(*color).bg(PANEL).add_modifier(Modifier::BOLD)
        };
        f.render_widget(Paragraph::new(Span::styled(label.to_string(), st)), r);
        app.hits.push((r, hit.clone()));
        x += w + 2;
    }
}

/// The question of an `ask_user` call, wrapped to `w` columns.
fn question_lines(question: &str, w: usize) -> Vec<Line<'static>> {
    let g = vec![Span::raw(" ")];
    markdown::wrap(vec![Span::styled(question.to_string(), bold(FG))], w, &g, &g, true)
}

/// Rows the question or approval box wants at this width (it sits where the input was).
fn approval_height(app: &App, width: u16) -> u16 {
    let Some(p) = &app.cur().rt.approval else { return 0 };
    if p.is_question() {
        let (question, options) = tools::question(&p.args);
        let asked = question_lines(&question, width.saturating_sub(4) as usize).len();
        (asked + options.len() + 6) as u16
    } else {
        tools::preview(&p.call.name, &p.args).len() as u16 + 6
    }
}

/// A question from the agent (`ask_user`): its options, and a line for your own answer.
fn draw_question(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(p) = &app.cur().rt.approval else { return };
    let (question, options) = tools::question(&p.args);
    let (sel, typed) = (p.sel, p.typed.clone());
    let rect = area;
    let w = rect.width.saturating_sub(4) as usize;
    let asked = question_lines(&question, w);
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let hint = t(
        " número: elegir · escribe tu respuesta · Enter enviar · Esc cerrar ",
        " number: choose · type your answer · Enter send · Esc close ",
    );
    let block = modal_block(t("? El agente pregunta", "? The agent asks"), CYAN)
        .title_bottom(Line::from(Span::styled(hint, fg(DIM))).right_aligned());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let row = |y: u16| Rect { x: inner.x, y, width: inner.width, height: 1 };
    let last = inner.bottom().saturating_sub(2);
    let mut y = inner.y;
    for l in asked {
        if y >= last {
            break;
        }
        f.render_widget(Paragraph::new(l), row(y));
        y += 1;
    }
    y += 1;
    let style = |app: &App, r: Rect, chosen: bool| {
        if chosen {
            Style::default().bg(SEL).add_modifier(Modifier::BOLD)
        } else if hovered(app, r) {
            Style::default().bg(HOVER)
        } else {
            Style::default()
        }
    };
    let mut hits = Vec::new();
    for (i, o) in options.iter().enumerate() {
        if y >= last {
            break;
        }
        let r = row(y);
        let line = Line::from(vec![Span::styled(format!("  {}  ", i + 1), bold(CYAN)), Span::styled(trunc(o, w.saturating_sub(4)), fg(FG))]);
        f.render_widget(Paragraph::new(line).style(style(app, r, i == sel)), r);
        hits.push((r, Hit::AnswerOption(i)));
        y += 1;
    }
    // Your own answer; the end of it when it is long.
    let r = row(y.min(last));
    let room = w.saturating_sub(4);
    let visible: String = typed.chars().skip(typed.chars().count().saturating_sub(room)).collect();
    let own = options.len();
    let text = if typed.is_empty() {
        Span::styled(t("Otra respuesta: escribe aquí…", "Another answer: type here…"), italic(FAINT))
    } else {
        Span::styled(visible.clone(), bold(FG))
    };
    f.render_widget(Paragraph::new(Line::from(vec![Span::styled("  ✎  ", bold(CYAN)), text])).style(style(app, r, sel == own)), r);
    hits.push((r, Hit::AnswerOwn));
    if sel == own {
        f.set_cursor_position(Position { x: r.x + 5 + str_w(&visible) as u16, y: r.y });
    }
    app.hits.extend(hits);
    buttons(f, app, inner.bottom() - 1, inner, &[(t("[ No responder · Esc ]", "[ Don't answer · Esc ]"), DIM, Hit::Approve(Approval::Deny))]);
}

fn draw_approval(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(p) = &app.cur().rt.approval else { return };
    if p.is_question() {
        return draw_question(f, app, area);
    }
    let preview = tools::preview(&p.call.name, &p.args);
    let name = p.call.name.clone();
    let what = match name.as_str() {
        tools::SHELL_TOOL => t("ejecutar un comando", "run a command"),
        "edit_file" => t("editar un archivo", "edit a file"),
        "write_file" => t("escribir un archivo", "write a file"),
        _ => t("usar una herramienta", "use a tool"),
    };
    let rect = area;
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let block = modal_block(t("⚠ Aprobación requerida", "⚠ Approval needed"), ORANGE);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let w = inner.width.saturating_sub(2) as usize;
    let mut lines = vec![
        Line::from(vec![
            Span::styled(tr!(" El agente quiere {what}: ", " The agent wants to {what}: "), fg(FG)),
            Span::styled(name, bold(YELLOW)),
        ]),
        Line::default(),
    ];
    let room = inner.height.saturating_sub(4) as usize;
    let shown = if preview.len() > room { room.saturating_sub(1) } else { preview.len() };
    for (kind, text) in preview.iter().take(shown) {
        let st = match kind {
            PreviewKind::Add => fg(GREEN),
            PreviewKind::Del => fg(RED),
            PreviewKind::Dim => fg(DIM),
            PreviewKind::Plain => bold(FG),
        };
        lines.push(Line::from(Span::styled(format!(" {}", trunc(&text.replace('\t', "    "), w)), st)));
    }
    if preview.len() > shown {
        lines.push(Line::from(Span::styled(
            tr!(" … {} líneas más", " … {} more lines", preview.len() - shown),
            italic(DIM),
        )));
    }
    f.render_widget(Paragraph::new(lines), inner);
    let y = inner.y + inner.height - 1;
    buttons(
        f,
        app,
        y,
        inner,
        &[
            (t("[ Permitir · y ]", "[ Allow · y ]"), GREEN, Hit::Approve(Approval::Allow)),
            (t("[ Permitir siempre · a ]", "[ Always allow · a ]"), BLUE, Hit::Approve(Approval::AllowAlways)),
            (t("[ Denegar · n ]", "[ Deny · n ]"), RED, Hit::Approve(Approval::Deny)),
        ],
    );
}

fn draw_confirm(f: &mut Frame, app: &mut App, area: Rect, idx: usize) {
    let title = app.sessions.get(idx).map(|s| s.display_title()).unwrap_or_default();
    let rect = centered(area, 56, 7);
    app.hits.push((area, Hit::CloseModal));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let block = modal_block(t("Borrar chat", "Delete chat"), RED);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let w = inner.width.saturating_sub(4) as usize;
    f.render_widget(
        Paragraph::new(vec![
            Line::default(),
            Line::from(Span::styled(trunc(&tr!("  ¿Borrar «{title}»?", "  Delete “{title}”?"), w + 2), fg(FG))),
        ]),
        inner,
    );
    buttons(
        f,
        app,
        inner.y + inner.height - 1,
        inner,
        &[
            (t("[ Borrar · y ]", "[ Delete · y ]"), RED, Hit::ConfirmDelete(true)),
            (t("[ Cancelar · n ]", "[ Cancel · n ]"), DIM, Hit::ConfirmDelete(false)),
        ],
    );
}

fn draw_rename(f: &mut Frame, app: &mut App, area: Rect) {
    let Modal::Rename(r) = &app.modal else { return };
    let (title, hint) = match &r.target {
        RenameTarget::Title(_) => (
            t("Renombrar chat", "Rename chat"),
            t("Vacío: nombre automático (el primer mensaje)", "Empty: automatic name (the first message)"),
        ),
        RenameTarget::ChatGroup(_) => (t("Grupo del chat", "Chat group"), t("Vacío: sin grupo", "Empty: no group")),
        RenameTarget::Group(_) => (
            t("Renombrar grupo", "Rename group"),
            t("Vacío: deshacer el grupo (no borra los chats)", "Empty: undo the group (keeps its chats)"),
        ),
    };
    let groups = if matches!(r.target, RenameTarget::ChatGroup(_)) { app.groups() } else { Vec::new() };
    let rect = centered(area, 60, if groups.is_empty() { 9 } else { 11 });
    let boxr = Rect { x: rect.x + 2, y: rect.y + 2, width: rect.width.saturating_sub(4), height: 4 };
    let bb = Block::bordered().border_type(BorderType::Rounded).border_style(fg(CYAN));
    let inner = bb.inner(boxr);
    let text = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    app.l_rename = text;
    let Modal::Rename(r) = &mut app.modal else { return };
    let (w, h) = (text.width.max(2) as usize, text.height.max(1) as usize);
    r.field.ensure_visible(w, h);
    let lines: Vec<Line> = r
        .field
        .visual_rows(w)
        .iter()
        .skip(r.field.scroll)
        .take(h)
        .map(|&(li, s, e)| Line::from(r.field.lines[li].chars().skip(s).take(e - s).collect::<String>()))
        .collect();
    let (row, col) = r.field.cursor_visual(w);
    let cursor = Position { x: text.x + col as u16, y: text.y + row.saturating_sub(r.field.scroll) as u16 };
    let empty = r.field.is_empty();

    app.hits.push((area, Hit::CloseModal));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    f.render_widget(modal_block(title, CYAN), rect);
    f.render_widget(bb, boxr);
    if empty {
        f.render_widget(Paragraph::new(Span::styled(trunc(hint, w), italic(FAINT))), text);
    } else {
        f.render_widget(Paragraph::new(lines).style(bold(FG)), text);
    }
    f.set_cursor_position(cursor);
    app.hits.push((text, Hit::RenameField));
    if !groups.is_empty() {
        // Existing groups: click one, or Tab to go through them.
        let row = Rect { x: rect.x + 2, y: rect.y + 6, width: rect.width.saturating_sub(4), height: 1 };
        f.render_widget(Paragraph::new(Span::styled("Tab:", fg(DIM))), row);
        let mut x = row.x + 5;
        for g in groups {
            let label = format!("● {g}");
            let r = Rect { x, width: str_w(&label) as u16, ..row };
            if r.right() > row.right() {
                f.render_widget(Paragraph::new(Span::styled("…", fg(DIM))), Rect { width: 1, ..r }.intersection(row));
                break;
            }
            let st = fg(app.group_color(&g)).bg(if hovered(app, r) { HOVER } else { PANEL2 });
            f.render_widget(Paragraph::new(Span::styled(label, st)), r);
            app.hits.push((r, Hit::PickGroup(g)));
            x = r.right() + 2;
        }
    }
    buttons(
        f,
        app,
        rect.y + rect.height - 2,
        rect,
        &[
            (t("[ Cancelar · Esc ]", "[ Cancel · Esc ]"), DIM, Hit::CloseModal),
            (t("[ Guardar ↵ ]", "[ Save ↵ ]"), GREEN, Hit::RenameSubmit),
        ],
    );
}

fn draw_help(f: &mut Frame, app: &mut App, area: Rect) {
    let rows: &[(&str, &str)] = &[
        ("", t("Conversación", "Conversation")),
        ("Enter", t("Enviar mensaje", "Send message")),
        ("Shift+Enter · Alt+Enter · Ctrl+J", t("Nueva línea", "New line")),
        ("↑ / ↓", t("Mover cursor · historial con la entrada vacía", "Move cursor · history when the input is empty")),
        (t("!comando", "!command"), t("Ejecutar en la shell (también con sudo)", "Run in the shell (sudo too)")),
        (t("@archivo", "@file"), t("Etiquetar un archivo o carpeta (va su contenido)", "Tag a file or folder (its content goes along)")),
        (t("/web <pregunta>", "/web <question>"), t("Buscar en internet en ese mensaje", "Search the internet for that message")),
        (t("/btw <pregunta>", "/btw <question>"), t("Pregunta de paso: no queda en el chat ni interrumpe", "Side question: not kept in the chat, doesn't interrupt")),
        (t("Enter mientras trabaja", "Enter while it works"), t("Poner un mensaje en cola: el agente lo lee en su siguiente paso", "Queue a message: the agent reads it at its next step")),
        ("Esc · Ctrl+C", t("Detener la respuesta o el comando", "Stop the answer or the command")),
        ("Ctrl+Y", t("Copiar la última respuesta", "Copy the last answer")),
        ("Ctrl+V · Alt+V", t("Pegar imagen o texto (en Windows, Alt+V)", "Paste an image or text (on Windows, Alt+V)")),
        (t("PgUp / PgDn · rueda", "PgUp / PgDn · wheel"), t("Desplazar el chat", "Scroll the chat")),
        ("", t("Modos y modelos", "Modes and models")),
        ("Shift+Tab · Ctrl+T", t("Cambiar entre Chat y Agente", "Switch between Chat and Agent")),
        ("Tab", t("Agente: Preguntar → Aceptar ediciones → Plan → Auto", "Agent: Ask → Accept edits → Plan → Auto")),
        ("Ctrl+P", t("Elegir proveedor y modelo (y conectar otros)", "Choose provider and model (and connect others)")),
        ("Ctrl+O", t("Activar o quitar el modo Auto del agente", "Turn the agent's Auto mode on or off")),
        ("", "Chats"),
        ("Ctrl+N", t("Nuevo chat", "New chat")),
        ("Ctrl+R · /resume", t("Continuar un chat anterior", "Continue an earlier chat")),
        (t("F3 · /group <nombre>", "F3 · /group <name>"), t("Poner el chat en un grupo", "Put the chat in a group")),
        (t("F2 · doble clic · ✎", "F2 · double click · ✎"), t("Cambiar el nombre del chat", "Rename the chat")),
        ("Alt+↑ / Alt+↓", t("Chat anterior / siguiente", "Previous / next chat")),
        ("Ctrl+B", t("Mostrar u ocultar el panel", "Show or hide the panel")),
        ("Ctrl+Q", t("Salir", "Quit")),
        ("", t("Ratón", "Mouse")),
        (t("clic", "click"), t("Botones, chats, modelo, modo, ⧉ copiar, ▸ expandir", "Buttons, chats, model, mode, ⧉ copy, ▸ expand")),
        (t("título de un grupo", "a group's title"), t("Plegar o desplegar · ● cambia el color · ✎ renombrar", "Fold or unfold · ● changes the color · ✎ rename")),
        (t("arrastrar borde", "drag the border"), t("Cambiar el ancho del panel lateral", "Change the width of the side panel")),
        (t("arrastrar sobre texto", "drag over text"), t("Seleccionar y copiar al soltar", "Select, and copy on release")),
        (t("soltar archivos", "drop files"), t("Imágenes se adjuntan · otros se etiquetan con @", "Images are attached · others are tagged with @")),
        ("", t("Comandos (escribe / para ver el menú)", "Commands (type / to see the menu)")),
        (t("/connect [proveedor]", "/connect [provider]"), t("Añadir un proveedor o su API key", "Add a provider or its API key")),
        (t("/nombre-skill <petición>", "/skill-name <request>"), t("Usar una skill de ~/.config/synapsis/skills", "Use a skill from ~/.config/synapsis/skills")),
        ("/title", t("Sugerir un nombre para el chat según lo que se habla", "Suggest a name for the chat from what it's about")),
        ("/retry", t("Repetir la última respuesta", "Repeat the last answer")),
        ("/compact", t("Resumir un chat largo para que el modelo no olvide", "Summarize a long chat so the model doesn't forget")),
        ("/theme", t("Cambiar los colores", "Change the colors")),
        ("/language", t("Cambiar el idioma (español o inglés)", "Change the language (Spanish or English)")),
    ];
    // As wide as its longest line, so nothing is cut (when the window allows it).
    let key_w = rows.iter().map(|(k, _)| str_w(k)).max().unwrap_or(0) + 2;
    let desc_w = rows.iter().map(|(_, d)| str_w(d)).max().unwrap_or(0);
    let rect = centered(area, (key_w + desc_w + 7) as u16, rows.len() as u16 + 4);
    app.hits.push((area, Hit::CloseModal));
    f.render_widget(Clear, rect);
    let title = tr!("Ayuda · synapsis v{}", "Help · synapsis v{}", env!("CARGO_PKG_VERSION"));
    let block = modal_block(&title, BLUE).title_bottom(
        Line::from(Span::styled(t(" cualquier tecla o clic para cerrar ", " any key or click to close "), fg(DIM))).right_aligned(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, d)| {
            if k.is_empty() {
                Line::from(Span::styled(format!(" {d}"), bold(PURPLE)))
            } else {
                Line::from(vec![
                    Span::styled(format!("   {k}{}", " ".repeat(key_w - str_w(k))), fg(CYAN)),
                    Span::styled(d.to_string(), fg(FG)),
                ])
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

// ── /btw ─────────────────────────────────────────────────────────────────────

/// A side question and its answer, over the chat; it never becomes part of it.
fn draw_btw(f: &mut Frame, app: &mut App, area: Rect) {
    let Modal::Btw(b) = &app.modal else { return };
    let rect = centered(area, (area.width * 7 / 10).max(50), (area.height * 6 / 10).max(12));
    app.hits.push((area, Hit::CloseModal));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let block = modal_block(t("Pregunta de paso (/btw)", "Side question (/btw)"), CYAN).title_bottom(
        Line::from(Span::styled(
            t(" ↑↓ desplazar · Ctrl+Y copiar · otra tecla cierra · no queda en el chat ", " ↑↓ scroll · Ctrl+Y copy · any other key closes · not kept in the chat "),
            fg(DIM),
        ))
        .right_aligned(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let w = inner.width.saturating_sub(2).max(10) as usize;
    let mut out = Rendered::default();
    markdown::plain(&b.question, w, &[Span::styled(" › ", bold(CYAN))], bold(FG), &mut out);
    out.push(Line::raw(""));
    match &b.answer {
        None => out.push(Line::from(Span::styled(
            tr!(" {} pensando…", " {} thinking…", SPINNER[app.spinner % SPINNER.len()]),
            fg(DIM),
        ))),
        Some(Ok(a)) => markdown::render(a, w, &[Span::raw(" ")], fg(FG), &mut out),
        Some(Err(e)) => out.push(Line::from(Span::styled(tr!(" No se pudo responder: {e}", " Could not answer: {e}"), fg(RED)))),
    }
    let max = (out.lines.len() as u16).saturating_sub(inner.height);
    let scroll = b.scroll.min(max);
    if let Modal::Btw(b) = &mut app.modal {
        b.scroll = scroll;
    }
    f.render_widget(Paragraph::new(out.lines).scroll((scroll, 0)), inner);
}

// ── /connect wizard ──────────────────────────────────────────────────────────

fn mask(key: &str) -> String {
    let n = key.chars().count();
    if n <= 6 {
        return "•".repeat(n);
    }
    let tail: String = key.chars().skip(n - 4).collect();
    format!("{}{}", "•".repeat((n - 4).min(40)), tail)
}

fn draw_connect(f: &mut Frame, app: &mut App, area: Rect) {
    let Modal::Connect(c) = &app.modal else { return };
    let step = c.step.clone();
    let height = if step == Step::Choose { 24 } else { 16 };
    let rect = centered(area, 76, height);
    // Clicking outside only closes the dialog where nothing typed would be lost.
    let outside = if matches!(step, Step::Choose | Step::Done(_)) { Hit::CloseModal } else { Hit::ModalBody };
    app.hits.push((area, outside));
    app.hits.push((rect, Hit::ModalBody));
    f.render_widget(Clear, rect);

    let fields = c.fields();
    let bottom = match &step {
        Step::Choose => t(" ↑↓ mover · Enter elegir · escribe para buscar · Esc cerrar ", " ↑↓ move · Enter choose · type to search · Esc close ").to_string(),
        Step::Field(fl) => {
            let pos = fields.iter().position(|x| x == fl).unwrap_or(0) + 1;
            tr!(" paso {pos}/{} · Enter seguir · Esc atrás ", " step {pos}/{} · Enter next · Esc back ", fields.len())
        }
        _ => String::new(),
    };
    let block = modal_block(t("Conectar proveedor", "Connect a provider"), GREEN)
        .title_bottom(Line::from(Span::styled(bottom, fg(DIM))).right_aligned());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    if inner.height < 6 {
        return;
    }
    let w = inner.width.saturating_sub(2) as usize;
    let btn_y = inner.y + inner.height - 1;

    match step {
        Step::Choose => {
            let Modal::Connect(c) = &mut app.modal else { return };
            let list_idx = connect::filtered(&c.filter);
            c.sel = c.sel.min(list_idx.len().saturating_sub(1));
            let search = Line::from(vec![
                Span::styled(t(" Buscar: ", " Search: "), fg(DIM)),
                Span::styled(c.filter.clone(), bold(FG)),
                Span::styled("▏", fg(GREEN)),
            ]);
            f.render_widget(Paragraph::new(search), Rect { height: 1, ..inner });
            f.render_widget(
                Paragraph::new(Span::styled("─".repeat(inner.width as usize), fg(BORDER))),
                Rect { y: inner.y + 1, height: 1, ..inner },
            );
            let list = Rect { y: inner.y + 2, height: inner.height - 2, ..inner };
            let h = list.height as usize;
            if c.sel < c.scroll {
                c.scroll = c.sel;
            } else if c.sel >= c.scroll + h {
                c.scroll = c.sel + 1 - h;
            }
            let (sel, scroll) = (c.sel, c.scroll);
            let mut hits = Vec::new();
            for (row, (pos, &pi)) in list_idx.iter().enumerate().skip(scroll).take(h).enumerate() {
                let p = &PRESETS[pi];
                let r = Rect { y: list.y + row as u16, height: 1, ..list };
                let existing = (!p.id.is_empty()).then(|| app.cfg.provider(p.id)).flatten();
                let (status, st) = match existing {
                    Some(e) if e.needs_key() && e.is_ready() => (t("✓ conectado", "✓ connected"), fg(GREEN)),
                    Some(e) if e.needs_key() => (t("sin clave", "no key"), fg(FAINT)),
                    Some(_) => (t("✓ configurado", "✓ configured"), fg(GREEN)),
                    None => ("", fg(FAINT)),
                };
                let line = Line::from(vec![
                    Span::styled(format!("  {:<32}", connect::label(p)), fg(FG)),
                    Span::styled(format!("{:<15}", connect::group(p)), fg(DIM)),
                    Span::styled(status, st),
                ]);
                let style = if pos == sel {
                    Style::default().bg(SEL).add_modifier(Modifier::BOLD)
                } else if hovered(app, r) {
                    Style::default().bg(HOVER)
                } else {
                    Style::default()
                };
                f.render_widget(Paragraph::new(line).style(style), r);
                hits.push((r, Hit::ConnectPreset(pi)));
            }
            app.hits.extend(hits);
        }
        Step::Field(field) => {
            let Modal::Connect(c) = &app.modal else { return };
            let p = c.preset();
            let mut lines = vec![
                Line::from(Span::styled(format!(" {}", connect::label(p)), bold(PURPLE))),
                Line::default(),
            ];
            let (prompt, hint) = match field {
                Field::Name => (
                    t("Nombre para este proveedor:", "Name for this provider:").to_string(),
                    t(
                        "Aparece en el selector de modelos, p. ej. «mi-servidor». Sin espacios.",
                        "It shows in the model list, e.g. \"my-server\". No spaces.",
                    )
                    .to_string(),
                ),
                Field::Url => (
                    t("URL base de la API:", "API base URL:").to_string(),
                    match p.kind {
                        crate::config::ProviderKind::Openai => t(
                            "Suele terminar en /v1 (synapsis añade /chat/completions).",
                            "It usually ends in /v1 (synapsis adds /chat/completions).",
                        ),
                        crate::config::ProviderKind::Anthropic => {
                            t("Sin /v1 al final (synapsis añade /v1/messages).", "Without /v1 at the end (synapsis adds /v1/messages).")
                        }
                        crate::config::ProviderKind::Ollama => {
                            t("La dirección de Ollama, p. ej. http://192.168.1.10:11434", "Ollama's address, e.g. http://192.168.1.10:11434")
                        }
                    }
                    .to_string(),
                ),
                Field::Key => {
                    let saved = app.cfg.provider(&c.name).is_some_and(|x| x.saved_key.is_some());
                    let hint = if c.env_key_set() {
                        let env = p.env.unwrap_or_default();
                        tr!("Ya tienes {env} exportada: deja vacío para usarla.", "You already export {env}: leave empty to use it.")
                    } else if saved {
                        t("Ya hay una clave guardada: deja vacío para mantenerla.", "A key is already saved: leave empty to keep it.").to_string()
                    } else if p.key == KeyNeed::Optional {
                        t("Opcional: deja vacío si el servidor no pide clave.", "Optional: leave empty if the server needs no key.").to_string()
                    } else {
                        t(
                            "Pégala con Ctrl+Shift+V (o el atajo de pegar de tu terminal).",
                            "Paste it with Ctrl+Shift+V (or your terminal's paste shortcut).",
                        )
                        .to_string()
                    };
                    ("API key:".to_string(), hint)
                }
            };
            lines.push(Line::from(Span::styled(format!(" {prompt}"), fg(FG))));
            lines.push(Line::from(Span::styled(trunc(&format!(" {hint}"), w + 1), fg(DIM))));
            f.render_widget(Paragraph::new(lines), inner);

            // The text box.
            let boxr = Rect { x: inner.x + 1, y: inner.y + 5, width: inner.width.saturating_sub(2), height: 3 };
            let bb = Block::bordered().border_type(BorderType::Rounded).border_style(fg(GREEN));
            let tr = bb.inner(boxr);
            f.render_widget(bb, boxr);
            let shown = if field == Field::Key { mask(&c.field) } else { c.field.clone() };
            let tw = tr.width.saturating_sub(2) as usize;
            // Show the end of long values.
            let visible: String = {
                let chars: Vec<char> = shown.chars().collect();
                let skip = chars.len().saturating_sub(tw);
                chars[skip..].iter().collect()
            };
            f.render_widget(Paragraph::new(Span::styled(format!(" {visible}"), bold(FG))), tr);
            f.set_cursor_position(Position { x: tr.x + 1 + str_w(&visible) as u16, y: tr.y });

            let mut below = Vec::new();
            if let Some(e) = &c.error {
                below.push(Line::from(Span::styled(trunc(&format!(" ✖ {e}"), w + 1), bold(RED))));
            }
            if field == Field::Key {
                below.push(Line::from(Span::styled(
                    trunc(&tr!(" Se guarda en {} (solo tu usuario puede leerlo).", " Saved in {} (only your user can read it).", short_path(&Auth::path())), w + 1),
                    fg(FAINT),
                )));
            }
            f.render_widget(Paragraph::new(below), Rect { y: inner.y + 9, height: 3, ..inner });
            let last = fields.last() == Some(&field);
            let next = if last { t("[ Probar y guardar ↵ ]", "[ Test and save ↵ ]") } else { t("[ Siguiente ↵ ]", "[ Next ↵ ]") };
            buttons(f, app, btn_y, inner, &[(t("[ ← Atrás ]", "[ ← Back ]"), DIM, Hit::ConnectBack), (next, GREEN, Hit::ConnectNext)]);
        }
        Step::Testing => {
            let Modal::Connect(c) = &app.modal else { return };
            let spin = SPINNER[app.spinner % SPINNER.len()];
            let lines = vec![
                Line::from(Span::styled(format!(" {}", connect::label(c.preset())), bold(PURPLE))),
                Line::default(),
                Line::from(Span::styled(tr!(" {spin} Probando la conexión…", " {spin} Testing the connection…"), fg(YELLOW))),
                Line::from(Span::styled(trunc(&format!("   {}", c.url), w), fg(DIM))),
            ];
            f.render_widget(Paragraph::new(lines), inner);
            buttons(f, app, btn_y, inner, &[(t("[ Cancelar · Esc ]", "[ Cancel · Esc ]"), DIM, Hit::ConnectBack)]);
        }
        Step::Failed(err) => {
            let Modal::Connect(c) = &app.modal else { return };
            let mut lines = vec![
                Line::from(Span::styled(format!(" {}", connect::label(c.preset())), bold(PURPLE))),
                Line::default(),
                Line::from(Span::styled(t(" ✖ No se pudo conectar:", " ✖ Could not connect:"), bold(RED))),
            ];
            let g = vec![Span::raw("   ")];
            lines.extend(markdown::wrap(vec![Span::styled(err, fg(RED))], w, &g, &g, true).into_iter().take(6));
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                trunc(t(" Revisa la clave o la URL. Si el servicio no tiene lista de modelos,", " Check the key or the URL. If the service has no list of models,"), w + 1),
                fg(DIM),
            )));
            lines.push(Line::from(Span::styled(
                trunc(t(" guárdalo igualmente y escribe proveedor/modelo en el selector.", " save it anyway and type provider/model in the model list."), w + 1),
                fg(DIM),
            )));
            f.render_widget(Paragraph::new(lines), inner);
            buttons(
                f,
                app,
                btn_y,
                inner,
                &[
                    (t("[ Editar ↵ ]", "[ Edit ↵ ]"), BLUE, Hit::ConnectNext),
                    (t("[ Guardar igualmente · g ]", "[ Save anyway · g ]"), YELLOW, Hit::ConnectSaveAnyway),
                    (t("[ Cancelar ]", "[ Cancel ]"), DIM, Hit::CloseModal),
                ],
            );
        }
        Step::Done(n) => {
            let Modal::Connect(c) = &app.modal else { return };
            let mut lines = vec![
                Line::from(Span::styled(format!(" {}", connect::label(c.preset())), bold(PURPLE))),
                Line::default(),
                Line::from(Span::styled(tr!(" ✓ «{}» conectado y guardado", " ✓ “{}” connected and saved", c.name), bold(GREEN))),
                Line::from(Span::styled(
                    if n > 0 {
                        tr!("   {n} modelos disponibles.", "   {n} models available.")
                    } else {
                        tr!("   La API no devolvió modelos: en el selector escribe {}/modelo.", "   The API returned no models: in the model list type {}/model.", c.name)
                    },
                    fg(FG),
                )),
            ];
            if let Some(e) = &c.error {
                lines.push(Line::default());
                lines.push(Line::from(Span::styled(trunc(&format!(" ⚠ {e}"), w + 1), fg(YELLOW))));
            }
            f.render_widget(Paragraph::new(lines), inner);
            buttons(f, app, btn_y, inner, &[(t("[ Elegir modelo ↵ ]", "[ Choose model ↵ ]"), GREEN, Hit::ConnectNext)]);
        }
    }
}

// ── sudo password ────────────────────────────────────────────────────────────

fn draw_sudo(f: &mut Frame, app: &mut App, area: Rect) {
    let Modal::Sudo(p) = &app.modal else { return };
    let (command, field_len, error, checking) =
        (p.command.clone(), p.field.chars().count(), p.error.clone(), p.checking);
    let rect = centered(area, 70, 13);
    app.hits.push((area, Hit::ModalBody));
    f.render_widget(Clear, rect);
    let block = modal_block(t("Contraseña de sudo", "sudo password"), ORANGE).title_bottom(
        Line::from(Span::styled(t(" Enter ejecutar · Esc cancelar ", " Enter run · Esc cancel "), fg(DIM))).right_aligned(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let w = inner.width.saturating_sub(2) as usize;
    let first = command.lines().next().unwrap_or_default();
    let lines = vec![
        Line::from(Span::styled(t(" El comando necesita permisos de administrador:", " The command needs administrator rights:"), fg(FG))),
        Line::from(vec![Span::styled(" $ ", bold(ORANGE)), Span::styled(trunc(first, w.saturating_sub(3)), bold(FG))]),
    ];
    f.render_widget(Paragraph::new(lines), inner);
    let boxr = Rect { x: inner.x + 1, y: inner.y + 3, width: inner.width.saturating_sub(2), height: 3 };
    let bb = Block::bordered().border_type(BorderType::Rounded).border_style(fg(ORANGE));
    let tr = bb.inner(boxr);
    f.render_widget(bb, boxr);
    let dots = "•".repeat(field_len.min(tr.width.saturating_sub(3) as usize));
    f.render_widget(Paragraph::new(Span::styled(format!(" {dots}"), bold(FG))), tr);
    if !checking {
        f.set_cursor_position(Position { x: tr.x + 1 + dots.chars().count() as u16, y: tr.y });
    }
    let status = if checking {
        Line::from(Span::styled(
            tr!(" {} comprobando…", " {} checking…", SPINNER[app.spinner % SPINNER.len()]),
            fg(YELLOW),
        ))
    } else if let Some(e) = error {
        Line::from(Span::styled(format!(" ✖ {e}"), bold(RED)))
    } else {
        Line::from(Span::styled(t(" Solo se guarda en memoria, 5 minutos. Nunca se envía al modelo.", " Kept only in memory, for 5 minutes. Never sent to the model."), fg(FAINT)))
    };
    f.render_widget(Paragraph::new(status), Rect { y: inner.y + 7, height: 1, ..inner });
    buttons(
        f,
        app,
        inner.y + inner.height - 1,
        inner,
        &[(t("[ Cancelar ]", "[ Cancel ]"), DIM, Hit::CloseModal), (t("[ Ejecutar ↵ ]", "[ Run ↵ ]"), ORANGE, Hit::SudoSubmit)],
    );
}

// ── "/" and "@" menus ────────────────────────────────────────────────────────

/// A list popup above the input box. Returns its area and the new scroll.
#[allow(clippy::too_many_arguments)]
fn popup(
    f: &mut Frame,
    app: &mut App,
    input: Rect,
    bounds: Rect,
    title: &str,
    hint: &str,
    color: ratatui::style::Color,
    rows: Vec<Line<'static>>,
    sel: usize,
    scroll: usize,
    hit: fn(usize) -> Hit,
) -> Option<(Rect, usize)> {
    if rows.is_empty() {
        return None;
    }
    let visible = rows.len().min(8);
    let h = visible as u16 + 2;
    if input.y < bounds.y + h {
        return None;
    }
    let rect = Rect { x: input.x, y: input.y - h, width: input.width, height: h };
    let sel = sel.min(rows.len() - 1);
    let mut scroll = scroll;
    if sel < scroll {
        scroll = sel;
    } else if sel >= scroll + visible {
        scroll = sel + 1 - visible;
    }
    f.render_widget(Clear, rect);
    let block = modal_block(title, color)
        .title_bottom(Line::from(Span::styled(hint.to_string(), fg(DIM))).right_aligned());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let mut hits = Vec::new();
    for (row, (i, line)) in rows.into_iter().enumerate().skip(scroll).take(visible).enumerate() {
        let r = Rect { y: inner.y + row as u16, height: 1, ..inner };
        let st = if i == sel {
            Style::default().bg(SEL)
        } else if hovered(app, r) {
            Style::default().bg(HOVER)
        } else {
            Style::default()
        };
        f.render_widget(Paragraph::new(line).style(st), r);
        hits.push((r, hit(i)));
    }
    app.hits.push((rect, Hit::ModalBody));
    app.hits.extend(hits);
    Some((rect, scroll))
}

fn draw_slash_menu(f: &mut Frame, app: &mut App, input: Rect, bounds: Rect) {
    let items = app.slash_items();
    if items.is_empty() {
        return;
    }
    let name_w = items.iter().map(|i| str_w(&i.name) + str_w(i.args) + 2).max().unwrap_or(10).min(34);
    let desc_w = (input.width as usize).saturating_sub(name_w + 7);
    let rows: Vec<Line<'static>> = items
        .iter()
        .map(|it| {
            let (icon, color) = if it.kind == SlashKind::Skill { ("⚡", PURPLE) } else { (" ", CYAN) };
            let left = format!("/{} {}", it.name, it.args);
            Line::from(vec![
                Span::styled(format!(" {icon} "), fg(color)),
                Span::styled(format!("/{}", it.name), bold(color)),
                Span::styled(format!(" {}", it.args), fg(FAINT)),
                Span::raw(" ".repeat(name_w.saturating_sub(str_w(&left)) + 1)),
                Span::styled(trunc(&it.desc, desc_w), fg(DIM)),
            ])
        })
        .collect();
    let title = if items.iter().any(|i| i.kind == SlashKind::Skill) { t("Comandos y skills", "Commands and skills") } else { t("Comandos", "Commands") };
    let hint = t(" ↑↓ mover · Tab completar · Enter elegir · Esc cerrar ", " ↑↓ move · Tab complete · Enter choose · Esc close ");
    if let Some((r, scroll)) =
        popup(f, app, input, bounds, title, hint, CYAN, rows, app.slash_sel, app.slash_scroll, Hit::SlashItem)
    {
        app.l_slash = r;
        app.slash_scroll = scroll;
    }
}

fn draw_mention_menu(f: &mut Frame, app: &mut App, input: Rect, bounds: Rect) {
    let items = app.mention_items();
    if items.is_empty() {
        return;
    }
    let w = (input.width as usize).saturating_sub(8);
    let rows: Vec<Line<'static>> = items
        .iter()
        .map(|p| {
            let dir = p.ends_with('/');
            let (icon, color) = if dir { ("▸", BLUE) } else { ("·", FAINT) };
            let (parent, name) = match p.trim_end_matches('/').rsplit_once('/') {
                Some((a, b)) => (format!("{a}/"), format!("{b}{}", if dir { "/" } else { "" })),
                None => (String::new(), p.clone()),
            };
            Line::from(vec![
                Span::styled(format!(" {icon} "), fg(color)),
                Span::styled(trunc(&parent, w / 2), fg(DIM)),
                Span::styled(trunc(&name, w.saturating_sub(str_w(&parent).min(w / 2))), bold(if dir { BLUE } else { FG })),
            ])
        })
        .collect();
    let hint = t(" ↑↓ mover · Tab/Enter etiquetar · Esc cerrar ", " ↑↓ move · Tab/Enter tag · Esc close ");
    if let Some((r, scroll)) = popup(
        f,
        app,
        input,
        bounds,
        t("Etiquetar archivo", "Tag a file"),
        hint,
        GREEN,
        rows,
        app.mention_sel,
        app.mention_scroll,
        Hit::MentionItem,
    ) {
        app.l_mention = r;
        app.mention_scroll = scroll;
    }
}
