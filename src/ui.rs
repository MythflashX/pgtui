use ratatui::{
    layout::{Constraint, Direction, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, ConnState, Focus, HeaderAction, MessageLevel, MiniKind, Overlay, ResultsTab};
use crate::editor::Mode;
use crate::highlight::{line_styles, LexState};
use crate::theme::{self, PANEL};
use crate::tree::NodeKind;
use crate::util::{centered_rect, human_duration, SPINNER};

/// Width of the explorer pane, wide enough for the longest database names in
/// the mock plus the port badge.
const EXPLORER_W: u16 = 34;

pub fn draw(f: &mut Frame, app: &mut App) {
    // Paint the whole terminal first so the gutters between panels show the
    // deep background rather than whatever was there before.
    f.render_widget(
        Block::default().style(Style::default().bg(theme::MAIN_BG)),
        f.area(),
    );

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // HUD header + rule
            Constraint::Min(5),
            Constraint::Length(1), // status bar
        ])
        .split(f.area());

    draw_header(f, app, root[0]);

    let main = root[1];
    // A one-cell gutter between panels, matching the mock's `gap`/`p` spacing —
    // without it adjacent frames collide into a doubled border.
    let (tree_area, right_area) = if app.show_tree {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .spacing(1)
            .constraints([Constraint::Length(EXPLORER_W), Constraint::Min(20)])
            .split(main);
        (Some(cols[0]), cols[1])
    } else {
        (None, main)
    };

    // Collapsed, the results panel keeps only its tab strip so the tabs stay
    // reachable and the editor takes the reclaimed height.
    let right = Layout::default()
        .direction(Direction::Vertical)
        .spacing(1)
        .constraints([
            Constraint::Min(5),
            if app.show_results {
                Constraint::Percentage(42)
            } else {
                Constraint::Length(1)
            },
        ])
        .split(right_area);

    if let Some(area) = tree_area {
        app.tree_rect = area;
        draw_tree(f, app, area);
    } else {
        app.tree_rect = Rect::default();
    }
    app.editor_rect = right[0];
    draw_editor(f, app, right[0]);
    app.results_rect = right[1];
    draw_results(f, app, right[1]);
    draw_status(f, app, root[2]);

    match app.overlay.clone() {
        Some(Overlay::Help) => draw_help(f),
        Some(Overlay::Picker { sel }) => draw_picker(f, app, sel),
        None => {}
    }
}

// ---- shared helpers ---------------------------------------------------------

fn span_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.width()).sum()
}

/// Lay out a HUD row: `left` flush left, `right` flush right, the gap between
/// them filled with `bg` so the bar reads as one solid strip.
fn hud_line<'a>(left: Vec<Span<'a>>, right: Vec<Span<'a>>, width: u16, bg: Color) -> Line<'a> {
    let pad = (width as usize)
        .saturating_sub(span_width(&left))
        .saturating_sub(span_width(&right));
    let mut spans = left;
    spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
    spans.extend(right);
    Line::from(spans)
}

/// A framed panel. Returns the inner area to draw into.
fn panel(f: &mut Frame, area: Rect, focused: bool) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(PANEL)
        .border_style(theme::frame(focused))
        .style(Style::default().bg(theme::PANEL_BG));
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

/// `// ` in structural red, the mock's readout separator.
fn sep() -> Span<'static> {
    sep_on(theme::PANEL_BG)
}

/// The same separator over a given panel fill.
fn sep_on(bg: Color) -> Span<'static> {
    Span::styled(
        theme::SEP,
        Style::default().fg(theme::CYBER_RED).bg(bg),
    )
}

// ---- top HUD ----------------------------------------------------------------

fn draw_header(f: &mut Frame, app: &mut App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let bar = Rect {
        height: 1,
        ..area
    };
    f.render_widget(
        Block::default().style(Style::default().bg(theme::PANEL_BG)),
        bar,
    );

    let connected = app
        .active
        .as_ref()
        .and_then(|k| app.conn_states.get(k))
        .map(|s| *s == ConnState::Connected)
        .unwrap_or(false);

    let (dot, state_label, state_color) = if connected {
        ("■ ", "CONNECTED", theme::CYBER_YELLOW)
    } else if app.active.is_some() {
        ("■ ", "OFFLINE", theme::CYBER_RED)
    } else {
        ("■ ", "NO LINK", theme::MUTED_TEXT)
    };

    // Action chips first: they are the part that must never be clipped, so
    // they claim their width and the readouts fill whatever is left.
    const CHIPS: &[(HeaderAction, &str)] = &[
        (HeaderAction::Open, " OPEN "),
        (HeaderAction::Export, " EXPORT "),
        (HeaderAction::Explain, " EXPLAIN "),
        (HeaderAction::Run, " ▶ RUN [F5] "),
    ];
    let mut right: Vec<Span> = Vec::new();
    for (i, (action, label)) in CHIPS.iter().enumerate() {
        if i > 0 {
            right.push(Span::styled(" ", Style::default().bg(theme::PANEL_BG)));
        }
        let style = match action {
            HeaderAction::Run => theme::chip(theme::CYBER_YELLOW),
            HeaderAction::Explain => Style::default()
                .fg(theme::ON_RED_CONTAINER)
                .bg(theme::RED_CONTAINER)
                .add_modifier(Modifier::BOLD),
            _ => theme::chip_outline(),
        };
        right.push(Span::styled(*label, style));
    }

    let mut left = vec![
        Span::styled(" PGTUI ", theme::chip(theme::CYBER_YELLOW)),
        Span::styled(
            format!(" // v{} ", env!("CARGO_PKG_VERSION")),
            theme::label(theme::CYBER_RED),
        ),
        Span::styled(dot, Style::default().fg(state_color)),
        Span::styled(state_label, theme::label(state_color)),
    ];

    // Readouts are added longest-lived first and only while they fit, so a
    // narrow terminal sheds RTT, then the version, then the host — instead of
    // shoving the action chips off the right edge.
    let budget = (bar.width as usize).saturating_sub(span_width(&right));
    let push_if_fits = |left: &mut Vec<Span>, spans: Vec<Span<'static>>| {
        if span_width(left) + span_width(&spans) <= budget {
            left.extend(spans);
        }
    };

    let target = match &app.active {
        Some((conn, db)) => match app.cfg.connections.iter().find(|c| &c.name == conn) {
            Some(cc) => format!("{conn}/{db} @ {}:{}", cc.host, cc.port),
            None => format!("{conn}/{db}"),
        },
        None => "—".to_string(),
    };
    push_if_fits(
        &mut left,
        vec![
            Span::styled("  HOST: ", theme::dim()),
            Span::styled(target, Style::default().fg(theme::PRIMARY_TEXT)),
        ],
    );

    if let Some(ver) = app.active.as_ref().and_then(|k| app.server_version.get(k)) {
        push_if_fits(
            &mut left,
            vec![
                sep(),
                Span::styled(
                    format!("PG {ver}"),
                    Style::default().fg(theme::PRIMARY_CYAN),
                ),
            ],
        );
    }
    if let Some(rtt) = app.rtt {
        push_if_fits(
            &mut left,
            vec![
                sep(),
                Span::styled(format!("RTT {}", human_duration(rtt)), theme::dim()),
            ],
        );
    }

    // Record hit boxes from the right edge inward, mirroring the span order.
    app.header_chips.clear();
    let total_right = span_width(&right) as u16;
    let mut x = bar.x + bar.width.saturating_sub(total_right);
    for (i, (action, label)) in CHIPS.iter().enumerate() {
        if i > 0 {
            x += 1;
        }
        let w = label.width() as u16;
        app.header_chips.push((
            Rect {
                x,
                y: bar.y,
                width: w,
                height: 1,
            },
            *action,
        ));
        x += w;
    }

    f.render_widget(
        Paragraph::new(hud_line(left, right, bar.width, theme::PANEL_BG)),
        bar,
    );

    // Hard red rule under the HUD.
    if area.height > 1 {
        let rule = Rect {
            y: area.y + 1,
            height: 1,
            ..area
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(area.width as usize),
                Style::default().fg(theme::BORDER_RED).bg(theme::MAIN_BG),
            ))),
            rule,
        );
    }
}

// ---- explorer ---------------------------------------------------------------

fn draw_tree(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::Tree;
    let inner = panel(f, area, focused);
    if inner.height < 3 {
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header
            Constraint::Length(1), // filter
            Constraint::Min(1),
        ])
        .split(inner);

    // Header: [EXPLORER]  N DBS .......... NODE:01
    let db_count = app
        .active
        .as_ref()
        .map(|(conn, _)| app.tree.db_count(conn))
        .unwrap_or(0);
    let node_label = match &app.active {
        Some((conn, _)) => {
            let idx = app
                .cfg
                .connections
                .iter()
                .position(|c| &c.name == conn)
                .unwrap_or(0);
            format!("NODE:{:02}", idx + 1)
        }
        None => "NODE:--".to_string(),
    };
    f.render_widget(
        Block::default().style(Style::default().bg(theme::SECONDARY_PANEL)),
        rows[0],
    );
    f.render_widget(
        Paragraph::new(hud_line(
            vec![
                Span::styled("[EXPLORER] ", theme::panel_title(focused)),
                Span::styled(
                    format!("{db_count} DBS"),
                    Style::default()
                        .fg(theme::MUTED_TEXT)
                        .bg(theme::SECONDARY_PANEL),
                ),
            ],
            vec![Span::styled(
                format!("{node_label} "),
                Style::default()
                    .fg(theme::ERROR)
                    .bg(theme::SECONDARY_PANEL)
                    .add_modifier(Modifier::BOLD),
            )],
            rows[0].width,
            theme::SECONDARY_PANEL,
        )),
        rows[0],
    );

    // Filter row: shows the live `/` pattern, or the hint when idle.
    let filter = match &app.tree.search {
        Some(p) if !p.is_empty() => vec![
            Span::styled("⌕ ", Style::default().fg(theme::CYBER_YELLOW)),
            Span::styled(p.clone(), Style::default().fg(theme::PRIMARY_TEXT)),
            Span::styled("  [n/N]", theme::dim()),
        ],
        _ => vec![
            Span::styled("⌕ ", Style::default().fg(theme::CYBER_YELLOW)),
            Span::styled("Filter databases [/]", Style::default().fg(theme::SECONDARY_TEXT)),
        ],
    };
    f.render_widget(
        Block::default().style(Style::default().bg(theme::MAIN_BG)),
        rows[1],
    );
    f.render_widget(Paragraph::new(Line::from(filter)), rows[1]);

    let list = rows[2];
    app.tree.view_h = list.height as usize;
    app.tree.ensure_visible();

    let flat = app.tree.flatten();
    let mut lines: Vec<Line> = Vec::new();
    for (i, row) in flat
        .iter()
        .enumerate()
        .skip(app.tree.scroll)
        .take(list.height as usize)
    {
        let selected = i == app.tree.selected;
        // Selected rows get a yellow left rail, like the mock's border-l-2.
        let (rail, rail_style) = if selected {
            (
                "▌",
                Style::default()
                    .fg(theme::CYBER_YELLOW)
                    .bg(theme::YELLOW_CONTAINER),
            )
        } else {
            (" ", Style::default().bg(theme::PANEL_BG))
        };
        let base = if selected {
            Style::default()
                .fg(theme::ON_YELLOW_CONTAINER)
                .bg(theme::YELLOW_CONTAINER)
        } else {
            Style::default().bg(theme::PANEL_BG)
        };

        let indent = " ".repeat(row.depth);
        let arrow = if row.is_leaf {
            " "
        } else if row.expanded {
            "▾"
        } else {
            "▸"
        };

        let (icon, icon_color, label_color, bold) = match &row.kind {
            NodeKind::Server { conn } => {
                let connected = app
                    .conn_states
                    .iter()
                    .any(|((c, _), s)| c == conn && *s == ConnState::Connected);
                let connecting = app
                    .conn_states
                    .iter()
                    .any(|((c, _), s)| c == conn && *s == ConnState::Connecting);
                let color = if connected {
                    theme::CYBER_YELLOW
                } else if connecting {
                    theme::SECONDARY_ORANGE
                } else {
                    theme::MUTED_TEXT
                };
                ("■", color, theme::CYBER_YELLOW, true)
            }
            NodeKind::Database { conn, db } => {
                let active = app
                    .active
                    .as_ref()
                    .map(|(c, d)| c == conn && d == db)
                    .unwrap_or(false);
                let color = if active {
                    theme::CYBER_YELLOW
                } else {
                    theme::CYBER_RED
                };
                (
                    "▣",
                    color,
                    if active {
                        theme::CYBER_YELLOW
                    } else {
                        theme::PRIMARY_TEXT
                    },
                    active,
                )
            }
            NodeKind::Schema { .. } => ("◈", theme::PURPLE_ACCENT, theme::PRIMARY_TEXT, false),
            NodeKind::TablesFolder { .. } | NodeKind::ViewsFolder { .. } => {
                ("▸", theme::CYBER_RED, theme::MUTED_TEXT, false)
            }
            NodeKind::Table { .. } => ("▤", theme::PRIMARY_CYAN, theme::PRIMARY_TEXT, false),
            NodeKind::View { .. } => ("▥", theme::SUCCESS, theme::PRIMARY_TEXT, false),
        };

        let label_style = {
            let s = base.fg(if selected {
                theme::ON_YELLOW_CONTAINER
            } else {
                label_color
            });
            if bold {
                s.add_modifier(Modifier::BOLD)
            } else {
                s
            }
        };

        // Right-hand badge: the port on a server row, kind tag on a relation.
        let badge = match &row.kind {
            NodeKind::Server { conn } => app
                .cfg
                .connections
                .iter()
                .find(|c| &c.name == conn)
                .map(|c| format!(":{} ", c.port)),
            NodeKind::View { .. } => Some("view ".to_string()),
            _ => None,
        };
        let badge_w = badge.as_deref().map(|b| b.width()).unwrap_or(0);

        let mut spans = vec![
            Span::styled(rail, rail_style),
            Span::styled(format!("{indent}{arrow} "), base.fg(theme::SECONDARY_TEXT)),
            Span::styled(
                format!("{icon} "),
                base.fg(if selected {
                    theme::ON_YELLOW_CONTAINER
                } else {
                    icon_color
                }),
            ),
        ];
        // Clip the label to what is left after the prefix and the badge, so a
        // long database name can never bleed over the frame.
        let label_room = (list.width as usize)
            .saturating_sub(span_width(&spans))
            .saturating_sub(badge_w);
        spans.push(Span::styled(clip(&row.label, label_room), label_style));

        let used = span_width(&spans);
        let pad = (list.width as usize)
            .saturating_sub(used)
            .saturating_sub(badge_w);
        spans.push(Span::styled(" ".repeat(pad), base));
        if let Some(b) = badge {
            spans.push(Span::styled(
                b,
                base.fg(if selected {
                    theme::ON_YELLOW_CONTAINER
                } else {
                    theme::CYBER_YELLOW
                }),
            ));
        }
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), list);
}

// ---- editor -----------------------------------------------------------------

fn draw_editor(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::Editor;
    let inner = panel(f, area, focused);
    if inner.height < 2 {
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);

    // Tab strip + the mock's "SQL — QUERY1 | UTF-8" readout.
    f.render_widget(
        Block::default().style(Style::default().bg(theme::SECONDARY_PANEL)),
        rows[0],
    );
    app.editor_tab_rects.clear();
    let mut tabs: Vec<Span> = Vec::new();
    let mut tx = rows[0].x;
    for (i, t) in app.tabs.iter().enumerate() {
        let active = i == app.active_tab;
        let style = if active {
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::PANEL_BG)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(theme::MUTED_TEXT)
                .bg(theme::SECONDARY_PANEL)
        };
        let text = format!(" ▮ {}.sql ", t.name);
        let w = text.width() as u16;
        app.editor_tab_rects.push((
            Rect {
                x: tx,
                y: rows[0].y,
                width: w,
                height: 1,
            },
            i,
        ));
        tx += w;
        tabs.push(Span::styled(text, style));
    }
    let name = app.tabs[app.active_tab].name.to_uppercase();
    f.render_widget(
        Paragraph::new(hud_line(
            tabs,
            vec![
                Span::styled(
                    format!("SQL — {name} "),
                    Style::default()
                        .fg(theme::ERROR)
                        .bg(theme::SECONDARY_PANEL)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "│ ",
                    Style::default()
                        .fg(theme::BORDER_RED)
                        .bg(theme::SECONDARY_PANEL),
                ),
                Span::styled(
                    "UTF-8 ",
                    Style::default()
                        .fg(theme::CYBER_YELLOW)
                        .bg(theme::SECONDARY_PANEL)
                        .add_modifier(Modifier::BOLD),
                ),
            ],
            rows[0].width,
            theme::SECONDARY_PANEL,
        )),
        rows[0],
    );

    let code = rows[1];
    f.render_widget(
        Block::default().style(Style::default().bg(theme::MAIN_BG)),
        code,
    );

    let active_tab = app.active_tab;
    let mode = app.tabs[active_tab].mode;
    let editor = &mut app.tabs[active_tab];

    // Gutter: zero-padded number + a vertical rule, as in the mock.
    let digits = editor.lines.len().to_string().len().max(2);
    let gutter_w = (digits + 2) as u16; // number + space + rule
    let text_w = code.width.saturating_sub(gutter_w + 1) as usize;
    editor.view_h = code.height as usize;
    editor.view_w = text_w.max(1);
    editor.ensure_visible();

    app.editor_text_origin = (code.x, code.y, gutter_w + 1);

    // Lex from the top of the buffer so multi-line constructs highlight right.
    let mut state = LexState::Normal;
    let mut per_line_styles: Vec<Option<Vec<Style>>> = Vec::with_capacity(editor.lines.len());
    let last_visible = (editor.scroll_row + code.height as usize).min(editor.lines.len());
    for (idx, line) in editor.lines.iter().enumerate() {
        if idx >= last_visible {
            break;
        }
        let styles = line_styles(line, &mut state);
        per_line_styles.push(if idx >= editor.scroll_row {
            Some(styles)
        } else {
            None
        });
    }

    let selection = if editor.mode == Mode::Visual {
        editor.selection_range()
    } else {
        None
    };

    let mut lines: Vec<Line> = Vec::new();
    for (idx, line) in editor
        .lines
        .iter()
        .enumerate()
        .skip(editor.scroll_row)
        .take(code.height as usize)
    {
        let current = idx == editor.row;
        // The cursor line gets a raised background all the way across.
        let row_bg = if current {
            theme::SECONDARY_PANEL
        } else {
            theme::MAIN_BG
        };
        let styles = per_line_styles
            .get(idx)
            .and_then(|s| s.clone())
            .unwrap_or_default();

        let num_style = if current {
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(row_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::MUTED_TEXT).bg(row_bg)
        };
        let rule_style = Style::default()
            .fg(if current {
                theme::CYBER_YELLOW
            } else {
                theme::BORDER_RED
            })
            .bg(row_bg);

        let mut spans = vec![
            Span::styled(format!("{:0>w$} ", idx + 1, w = digits), num_style),
            Span::styled("│", rule_style),
            Span::styled(" ", Style::default().bg(row_bg)),
        ];

        let chars: Vec<char> = line.chars().collect();
        let mut col = editor.scroll_col;
        let mut width_used = 0usize;
        while col < chars.len() && width_used < text_w {
            // Never hand a control character to the terminal: it would move the
            // cursor by its own rules and desync the frame. Input is normalised
            // already, so this only catches older history entries.
            let (c, cw) = match chars[col] {
                '\t' => ('\u{2192}', 1),
                c if c.is_control() => ('\u{00b7}', 1),
                c => (c, c.width().unwrap_or(1)),
            };
            let mut style = styles.get(col).copied().unwrap_or_default().bg(row_bg);
            if let Some(((sr, sc), (er, ec))) = selection {
                let in_sel = (idx > sr || (idx == sr && col >= sc))
                    && (idx < er || (idx == er && col <= ec));
                if in_sel {
                    style = style
                        .bg(theme::YELLOW_CONTAINER)
                        .fg(theme::ON_YELLOW_CONTAINER);
                }
            }
            if focused && current && col == editor.col && mode != Mode::Insert {
                style = style.bg(theme::CYBER_YELLOW).fg(theme::ON_CYBER_YELLOW);
            }
            spans.push(Span::styled(c.to_string(), style));
            width_used += cw;
            col += 1;
        }
        // Block cursor past the end of the line (normal mode on a short line).
        if focused && current && mode != Mode::Insert && editor.col >= chars.len() {
            spans.push(Span::styled(
                " ",
                Style::default().bg(theme::CYBER_YELLOW),
            ));
            width_used += 1;
        }
        // Extend the cursor-line background to the right edge.
        if current {
            let pad = text_w.saturating_sub(width_used);
            spans.push(Span::styled(
                " ".repeat(pad),
                Style::default().bg(row_bg),
            ));
        }
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), code);

    if focused && mode == Mode::Insert && app.minibuffer.is_none() {
        let editor = &app.tabs[active_tab];
        let x = code.x
            + gutter_w
            + 1
            + editor
                .lines
                .get(editor.row)
                .map(|l| {
                    l.chars()
                        .skip(editor.scroll_col)
                        .take(editor.col.saturating_sub(editor.scroll_col))
                        .map(|c| c.width().unwrap_or(1) as u16)
                        .sum::<u16>()
                })
                .unwrap_or(0);
        let y = code.y + (editor.row - editor.scroll_row) as u16;
        f.set_cursor_position(Position::new(
            x.min(code.x + code.width.saturating_sub(1)),
            y,
        ));
    }
}

// ---- results ----------------------------------------------------------------

fn draw_results(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::Results;

    // Collapsed: just the tab strip, no frame, sitting flush under the editor.
    if !app.show_results {
        draw_results_tabs(f, app, area);
        return;
    }

    let inner = panel(f, area, focused);
    if inner.height < 2 {
        return;
    }

    // Results keeps a one-line cell inspector pinned at the bottom.
    let show_inspector = app.results_tab == ResultsTab::Results && inner.height >= 4;
    let constraints = if show_inspector {
        vec![
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ]
    } else {
        vec![Constraint::Length(1), Constraint::Min(1)]
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    draw_results_tabs(f, app, rows[0]);

    let body = rows[1];
    f.render_widget(
        Block::default().style(Style::default().bg(theme::PANEL_BG)),
        body,
    );
    match app.results_tab {
        ResultsTab::Results => draw_grid(f, app, body, focused),
        ResultsTab::Messages => draw_messages(f, app, body),
        ResultsTab::History => draw_history(f, app, body, focused),
    }

    if show_inspector {
        draw_inspector(f, app, rows[2]);
    }
}

/// The Results / Messages / History strip, plus execution telemetry and the
/// collapse button. Each tab's rect is recorded so it can be clicked, and the
/// strip is drawn identically whether the panel is open or collapsed.
fn draw_results_tabs(f: &mut Frame, app: &mut App, area: Rect) {
    f.render_widget(
        Block::default().style(Style::default().bg(theme::SECONDARY_PANEL)),
        area,
    );

    app.results_tab_rects.clear();
    let mut tabs: Vec<Span> = Vec::new();
    let mut x = area.x;
    for (tab, label) in [
        (ResultsTab::Results, "RESULTS"),
        (ResultsTab::Messages, "MESSAGES"),
        (ResultsTab::History, "HISTORY"),
    ] {
        let active = app.results_tab == tab && app.show_results;
        let style = if active {
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::PANEL_BG)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(theme::MUTED_TEXT)
                .bg(theme::SECONDARY_PANEL)
        };
        let text = format!("  {label}  ");
        let w = text.width() as u16;
        app.results_tab_rects.push((
            Rect {
                x,
                y: area.y,
                width: w,
                height: 1,
            },
            tab,
        ));
        x += w;
        tabs.push(Span::styled(text, style));
    }

    let mut right: Vec<Span> = Vec::new();
    if app.busy_since.is_some() {
        right.push(Span::styled(
            format!("{} EXECUTING… ", SPINNER[app.spinner_idx]),
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::SECONDARY_PANEL)
                .add_modifier(Modifier::BOLD),
        ));
    } else if let Some((rows_n, dur)) = &app.last_stats {
        right.push(Span::styled(
            format!("{rows_n} ROWS"),
            Style::default()
                .fg(theme::PRIMARY_CYAN)
                .bg(theme::SECONDARY_PANEL)
                .add_modifier(Modifier::BOLD),
        ));
        right.push(sep_on(theme::SECONDARY_PANEL));
        right.push(Span::styled(
            format!("{} ", human_duration(*dur)),
            Style::default()
                .fg(theme::PRIMARY_CYAN)
                .bg(theme::SECONDARY_PANEL),
        ));
    }
    // Warn chip when the result set was clipped by row_limit.
    if let Some(g) = &app.grid {
        if g.rs.truncated {
            right.push(Span::styled(
                format!(" TRUNCATED @ {} ", g.rs.rows.len()),
                Style::default()
                    .fg(theme::ON_CYBER_RED)
                    .bg(theme::CYBER_RED)
                    .add_modifier(Modifier::BOLD),
            ));
        }
    }

    // Collapse / expand button, pinned to the right edge.
    let toggle = if app.show_results {
        " [▾] "
    } else {
        " [▸] "
    };
    let toggle_w = toggle.width() as u16;
    right.push(Span::styled(
        toggle,
        Style::default()
            .fg(theme::ON_CYBER_YELLOW)
            .bg(theme::CYBER_YELLOW)
            .add_modifier(Modifier::BOLD),
    ));
    app.results_toggle_rect = Rect {
        x: area.x + area.width.saturating_sub(toggle_w),
        y: area.y,
        width: toggle_w,
        height: 1,
    };

    f.render_widget(
        Paragraph::new(hud_line(tabs, right, area.width, theme::SECONDARY_PANEL)),
        area,
    );
}

fn draw_grid(f: &mut Frame, app: &mut App, area: Rect, focused: bool) {
    let Some(grid) = &mut app.grid else {
        let hint = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "// NO DATA STREAM",
                Style::default()
                    .fg(theme::CYBER_RED)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "run a query with [CTRL+ENTER] or [F5]",
                Style::default().fg(theme::SECONDARY_TEXT),
            )),
        ])
        .centered();
        f.render_widget(hint, area);
        app.grid_cols.clear();
        return;
    };
    if area.height < 3 {
        return;
    }
    // Header row + red rule beneath it.
    grid.view_h = area.height as usize - 2;
    grid.ensure_visible();

    // Advance col_off until the selected column fits in the viewport.
    let width = area.width as usize;
    loop {
        let mut used = 0usize;
        let mut fits = false;
        for c in grid.col_off..grid.rs.columns.len() {
            used += grid.widths[c] as usize + 1;
            if c == grid.sel_col {
                fits = used <= width;
                break;
            }
            if used > width {
                break;
            }
        }
        if fits || grid.col_off >= grid.sel_col {
            break;
        }
        grid.col_off += 1;
    }

    let visible_cols: Vec<usize> = {
        let mut v = Vec::new();
        let mut used = 0usize;
        for c in grid.col_off..grid.rs.columns.len() {
            let w = grid.widths[c] as usize + 1;
            if used + w > width && !v.is_empty() {
                break;
            }
            used += w;
            v.push(c);
        }
        v
    };

    // Record column geometry for mouse hit testing.
    app.grid_cols.clear();
    let mut gx = area.x;
    for &c in &visible_cols {
        let w = grid.widths[c];
        app.grid_cols.push((c, gx, w));
        gx += w + 1;
    }
    app.grid_rows_y = area.y + 2;

    let has_visual = grid.visual();

    let mut lines: Vec<Line> = Vec::new();

    // Header: uppercase, cyber yellow, column-separated.
    let mut spans = Vec::new();
    for &c in &visible_cols {
        let w = grid.widths[c] as usize;
        let name = clip_pad(&grid.rs.columns[c].to_uppercase(), w);
        let st = Style::default()
            .fg(theme::CYBER_YELLOW)
            .bg(theme::SECONDARY_PANEL)
            .add_modifier(Modifier::BOLD);
        spans.push(Span::styled(name, st));
        spans.push(Span::styled(
            "│",
            Style::default()
                .fg(theme::BORDER)
                .bg(theme::SECONDARY_PANEL),
        ));
    }
    let used = span_width(&spans);
    spans.push(Span::styled(
        " ".repeat((area.width as usize).saturating_sub(used)),
        Style::default().bg(theme::SECONDARY_PANEL),
    ));
    lines.push(Line::from(spans));

    // Red rule under the header.
    lines.push(Line::from(Span::styled(
        "─".repeat(area.width as usize),
        Style::default().fg(theme::CYBER_RED).bg(theme::PANEL_BG),
    )));

    for (ri, row) in grid
        .rs
        .rows
        .iter()
        .enumerate()
        .skip(grid.row_off)
        .take(grid.view_h)
    {
        // Zebra striping, as in the mock's alternating row fills.
        let zebra = if ri % 2 == 0 {
            theme::PANEL_BG
        } else {
            theme::SECONDARY_PANEL
        };
        let mut spans = Vec::new();
        for &c in &visible_cols {
            let w = grid.widths[c] as usize;
            let (text, fg) = match row.get(c) {
                Some(Some(v)) => (clip_pad(v, w), theme::PRIMARY_TEXT),
                // NULL reads as a warning tint, never as data.
                Some(None) => (clip_pad("NULL", w), theme::SECONDARY_ORANGE),
                None => (clip_pad("", w), theme::PRIMARY_TEXT),
            };
            let cursor = ri == grid.sel_row && c == grid.sel_col;
            let in_visual = has_visual && grid.in_selection(ri, c);

            let style = if cursor && focused {
                Style::default()
                    .fg(theme::ON_CYBER_YELLOW)
                    .bg(theme::CYBER_YELLOW)
                    .add_modifier(Modifier::BOLD)
            } else if in_visual {
                // Without this the whole visual selection was invisible.
                Style::default()
                    .fg(theme::ON_YELLOW_CONTAINER)
                    .bg(theme::YELLOW_CONTAINER)
            } else if ri == grid.sel_row && focused {
                Style::default().fg(fg).bg(theme::RED_CONTAINER)
            } else {
                Style::default().fg(fg).bg(zebra)
            };
            spans.push(Span::styled(text, style));
            spans.push(Span::styled(
                "│",
                Style::default().fg(theme::BORDER).bg(zebra),
            ));
        }
        let used = span_width(&spans);
        spans.push(Span::styled(
            " ".repeat((area.width as usize).saturating_sub(used)),
            Style::default().bg(zebra),
        ));
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// The pinned `[CELL] value ... ROW r / COL c` strip under the grid.
fn draw_inspector(f: &mut Frame, app: &App, area: Rect) {
    f.render_widget(
        Block::default().style(Style::default().bg(theme::MAIN_BG)),
        area,
    );
    let (value, position) = match &app.grid {
        Some(g) if !g.rs.rows.is_empty() => {
            let v = g.selected_cell_text().unwrap_or_default();
            let (rows, cols) = g.selection_size();
            let pos = if g.visual() {
                format!("SEL {rows}×{cols} ")
            } else {
                format!("ROW {} / COL {} ", g.sel_row + 1, g.sel_col + 1)
            };
            (v.replace(['\n', '\r', '\t'], " "), pos)
        }
        _ => ("—".to_string(), String::new()),
    };
    let left = vec![
        Span::styled(
            "[CELL] ",
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::MAIN_BG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            clip(&value, area.width.saturating_sub(24) as usize),
            Style::default().fg(theme::PRIMARY_TEXT).bg(theme::MAIN_BG),
        ),
    ];
    let right = vec![Span::styled(
        position,
        Style::default()
            .fg(theme::CYBER_RED)
            .bg(theme::MAIN_BG)
            .add_modifier(Modifier::BOLD),
    )];
    f.render_widget(
        Paragraph::new(hud_line(left, right, area.width, theme::MAIN_BG)),
        area,
    );
}

fn clip(s: &str, w: usize) -> String {
    if s.width() <= w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(1);
        if used + cw > w.saturating_sub(1) {
            break;
        }
        out.push(c);
        used += cw;
    }
    out.push('…');
    out
}

fn clip_pad(s: &str, w: usize) -> String {
    // Render newlines/tabs inline so every row stays exactly one line tall.
    let text: String = s
        .chars()
        .map(|c| match c {
            '\n' | '\r' => '⏎',
            '\t' => '→',
            c => c,
        })
        .collect();

    let mut out = String::new();
    let mut used = 0usize;
    if text.as_str().width() > w {
        // Reserve the last column for the ellipsis so clipping is always visible.
        for c in text.chars() {
            let cw = c.width().unwrap_or(1);
            if used + cw > w.saturating_sub(1) {
                break;
            }
            out.push(c);
            used += cw;
        }
        out.push('…');
        used += 1;
    } else {
        out = text;
        used = out.as_str().width();
    }
    for _ in used..w {
        out.push(' ');
    }
    out
}

fn draw_messages(f: &mut Frame, app: &App, area: Rect) {
    let h = area.height as usize;
    let mut all: Vec<Line> = Vec::new();
    for m in &app.messages {
        let (tag, color) = match m.level {
            MessageLevel::Info => ("[OK]  ", theme::SUCCESS),
            MessageLevel::Notice => ("[WARN]", theme::SECONDARY_ORANGE),
            MessageLevel::Error => ("[ERR] ", theme::CYBER_RED),
        };
        for (i, part) in m.text.lines().enumerate() {
            if i == 0 {
                all.push(Line::from(vec![
                    Span::styled(
                        format!(" {} ", m.time),
                        Style::default().fg(theme::SECONDARY_TEXT),
                    ),
                    Span::styled(
                        format!("{tag} "),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(part.to_string(), Style::default().fg(color)),
                ]));
            } else {
                all.push(Line::from(vec![
                    Span::raw("              "),
                    Span::styled(part.to_string(), Style::default().fg(color)),
                ]));
            }
        }
    }
    let total = all.len();
    let end = total.saturating_sub(app.messages_scroll);
    let start = end.saturating_sub(h);
    let visible: Vec<Line> = all[start..end].to_vec();
    f.render_widget(Paragraph::new(visible), area);
}

fn draw_history(f: &mut Frame, app: &mut App, area: Rect, focused: bool) {
    let (filtered, sel) = app.history_view();
    app.history_sel = sel;
    let mut lines: Vec<Line> = Vec::new();
    let h = area.height as usize;
    if !app.history_filter.is_empty() {
        lines.push(Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(theme::CYBER_YELLOW)),
            Span::styled(
                app.history_filter.clone(),
                Style::default().fg(theme::PRIMARY_TEXT),
            ),
            Span::styled(
                "   [/] change · [ENTER] load · [r] run · [y] copy",
                Style::default().fg(theme::SECONDARY_TEXT),
            ),
        ]));
    }
    let list_h = h.saturating_sub(lines.len());
    let scroll = sel
        .saturating_sub(list_h.saturating_sub(1) / 2)
        .min(filtered.len().saturating_sub(list_h));
    for (vi, &hi) in filtered.iter().enumerate().skip(scroll).take(list_h) {
        let e = &app.history[hi];
        let selected = vi == sel;
        let base = if selected && focused {
            Style::default()
                .fg(theme::ON_YELLOW_CONTAINER)
                .bg(theme::YELLOW_CONTAINER)
        } else {
            Style::default().bg(theme::PANEL_BG)
        };
        let ok = if e.ok {
            Span::styled("OK ", base.fg(theme::SUCCESS).add_modifier(Modifier::BOLD))
        } else {
            Span::styled(
                "ERR",
                base.fg(theme::CYBER_RED).add_modifier(Modifier::BOLD),
            )
        };
        // Flatten to one line so multi-line queries stay recognizable.
        let preview: String = e
            .sql
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(160)
            .collect();
        let dur = e
            .duration_ms
            .map(|ms| format!("{ms:>5}ms"))
            .unwrap_or_else(|| "      ".into());
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {} ", e.timestamp.format("%m-%d %H:%M")),
                base.fg(theme::SECONDARY_TEXT),
            ),
            ok,
            Span::styled(format!(" {dur} "), base.fg(theme::PRIMARY_CYAN)),
            Span::styled(
                format!("{}·{} ", e.connection, e.database),
                base.fg(theme::PURPLE_ACCENT),
            ),
            Span::styled(preview, base.fg(theme::PRIMARY_TEXT)),
        ]));
    }
    if filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            " // NO HISTORY",
            Style::default().fg(theme::SECONDARY_TEXT),
        )));
    }
    f.render_widget(Paragraph::new(lines), area);
}

// ---- status bar / minibuffer ------------------------------------------------

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    f.render_widget(
        Block::default().style(Style::default().bg(theme::PANEL_BG)),
        area,
    );

    if let Some(mb) = &app.minibuffer {
        let masked = matches!(mb.kind, MiniKind::Password { .. });
        let shown: String = if masked {
            "•".repeat(mb.input.chars().count())
        } else {
            mb.input.clone()
        };
        let line = Line::from(vec![
            Span::styled(
                format!(" {} ", mb.prompt),
                theme::chip(theme::CYBER_YELLOW),
            ),
            Span::styled(" ", Style::default().bg(theme::PANEL_BG)),
            Span::styled(
                shown,
                Style::default().fg(theme::PRIMARY_TEXT).bg(theme::PANEL_BG),
            ),
        ]);
        f.render_widget(Paragraph::new(line), area);
        let x = area.x + mb.prompt.chars().count() as u16 + 3 + mb.cursor as u16;
        f.set_cursor_position(Position::new(x.min(area.x + area.width - 1), area.y));
        return;
    }

    // Focused pane / editor mode, as a knocked-out chip.
    let (label, color) = match app.focus {
        Focus::Editor if app.vim() => match app.tabs[app.active_tab].mode {
            Mode::Normal => ("NORMAL", theme::PRIMARY_CYAN),
            Mode::Insert => ("INSERT", theme::SUCCESS),
            Mode::Visual => ("VISUAL", theme::PURPLE_ACCENT),
        },
        Focus::Editor => ("EDITOR", theme::SUCCESS),
        Focus::Tree => ("EXPLORER", theme::CYBER_YELLOW),
        Focus::Results => ("RESULTS", theme::SECONDARY_ORANGE),
    };
    let mut left = vec![
        Span::styled(format!(" {label} "), theme::chip(color)),
        Span::styled("  ", Style::default().bg(theme::PANEL_BG)),
    ];

    match &app.active {
        Some((conn, db)) => {
            let connected = app
                .conn_states
                .get(&(conn.clone(), db.clone()))
                .map(|s| *s == ConnState::Connected)
                .unwrap_or(false);
            left.push(Span::styled(
                "■ ",
                Style::default()
                    .fg(if connected {
                        theme::CYBER_RED
                    } else {
                        theme::MUTED_TEXT
                    })
                    .bg(theme::PANEL_BG),
            ));
            left.push(Span::styled(
                format!("{}/{}", conn.to_uppercase(), db.to_uppercase()),
                Style::default()
                    .fg(theme::PRIMARY_TEXT)
                    .bg(theme::PANEL_BG)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        None => {
            left.push(Span::styled(
                "■ NOT CONNECTED",
                Style::default().fg(theme::MUTED_TEXT).bg(theme::PANEL_BG),
            ));
        }
    }

    if app.txn_open {
        left.push(sep_on(theme::PANEL_BG));
        left.push(Span::styled(" TXN ", theme::chip(theme::SECONDARY_ORANGE)));
    }

    if app.busy_since.is_some() {
        left.push(sep_on(theme::PANEL_BG));
        left.push(Span::styled(
            format!("{} EXEC…", SPINNER[app.spinner_idx]),
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::PANEL_BG)
                .add_modifier(Modifier::BOLD),
        ));
    } else if let Some((_, dur)) = &app.last_stats {
        left.push(sep_on(theme::PANEL_BG));
        left.push(Span::styled(
            format!("EXEC: OK ({})", human_duration(*dur)),
            Style::default()
                .fg(theme::CYBER_YELLOW)
                .bg(theme::PANEL_BG)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if let Some((msg, is_err)) = &app.status {
        left.push(sep_on(theme::PANEL_BG));
        left.push(Span::styled(
            msg.clone(),
            Style::default()
                .fg(if *is_err {
                    theme::CYBER_RED
                } else {
                    theme::SUCCESS
                })
                .bg(theme::PANEL_BG),
        ));
    }

    // Keycap hints, bracket-coloured like the mock's footer.
    let keys: &[(&str, &str, Color)] = &[
        ("[CTRL+ENTER]", "RUN", theme::CYBER_YELLOW),
        ("[F5]", "EXEC", theme::CYBER_YELLOW),
        ("[/]", "FIND", theme::PRIMARY_CYAN),
        ("[CTRL+O]", "PANE", theme::PRIMARY_CYAN),
        ("[?]", "HELP", theme::CYBER_RED),
        ("[:]", "CMD", theme::CYBER_RED),
    ];
    let mut right: Vec<Span> = Vec::new();
    for (cap, what, color) in keys {
        right.push(Span::styled(
            *cap,
            Style::default()
                .fg(*color)
                .bg(theme::PANEL_BG)
                .add_modifier(Modifier::BOLD),
        ));
        right.push(Span::styled(
            format!(" {what}  "),
            Style::default().fg(theme::MUTED_TEXT).bg(theme::PANEL_BG),
        ));
    }

    f.render_widget(
        Paragraph::new(hud_line(left, right, area.width, theme::PANEL_BG)),
        area,
    );
}

// ---- overlays ---------------------------------------------------------------

fn overlay_panel(f: &mut Frame, w: u16, h: u16, title: &str) -> Rect {
    let area = centered_rect(f.area(), w, h);
    f.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(PANEL)
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(theme::ON_CYBER_YELLOW)
                .bg(theme::CYBER_YELLOW)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(theme::CYBER_RED).bg(theme::PANEL_BG))
        .style(Style::default().bg(theme::PANEL_BG));
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

fn draw_picker(f: &mut Frame, app: &App, sel: usize) {
    let h = (app.cfg.connections.len() as u16 + 3).clamp(5, 24);
    let inner = overlay_panel(f, 62, h, "CONNECT — [ENTER] LINK · [ESC] ABORT");
    let mut lines = Vec::new();
    if app.cfg.connections.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" // NO NODES. EDIT {}", crate::config::config_path().display()),
            Style::default().fg(theme::SECONDARY_ORANGE),
        )));
    }
    for (i, c) in app
        .connections_by_recency()
        .into_iter()
        .filter_map(|idx| app.cfg.connections.get(idx))
        .enumerate()
    {
        let connected = app
            .conn_states
            .iter()
            .any(|((n, _), s)| *n == c.name && *s == ConnState::Connected);
        let selected = i == sel;
        let base = if selected {
            Style::default()
                .fg(theme::ON_YELLOW_CONTAINER)
                .bg(theme::YELLOW_CONTAINER)
        } else {
            Style::default().bg(theme::PANEL_BG)
        };
        let mut spans = vec![
            Span::styled(
                if selected { "▌" } else { " " },
                base.fg(theme::CYBER_YELLOW),
            ),
            Span::styled(
                "■ ",
                base.fg(if connected {
                    theme::CYBER_YELLOW
                } else {
                    theme::MUTED_TEXT
                }),
            ),
            Span::styled(
                format!("{:<16}", c.name),
                base.fg(if selected {
                    theme::ON_YELLOW_CONTAINER
                } else {
                    theme::PRIMARY_TEXT
                })
                .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{}@{}:{}/{}", c.user, c.host, c.port, c.dbname()),
                base.fg(theme::SECONDARY_TEXT),
            ),
        ];
        let used = span_width(&spans);
        spans.push(Span::styled(
            " ".repeat((inner.width as usize).saturating_sub(used)),
            base,
        ));
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_help(f: &mut Frame) {
    let inner = overlay_panel(f, 74, 31, "HELP — ANY KEY TO CLOSE");

    let entries: &[(&str, &str)] = &[
        ("CTRL+ENTER / F5", "Execute buffer (selection in visual mode)"),
        ("F9  /  :stmt", "Execute statement under cursor"),
        ("CTRL+P", "Connection picker"),
        ("CTRL+H/J/K/L", "Move between panes (left/down/up/right)"),
        ("CTRL+E", "Toggle / focus explorer"),
        ("CTRL+B", "Collapse / expand the results panel"),
        ("CTRL+O", "Cycle focus editor → results → explorer"),
        ("CTRL+T / CTRL+W", "New / close SQL tab"),
        ("TAB / SHIFT+TAB", "Next / previous SQL tab"),
        ("CTRL+G", "Query history"),
        ("CTRL+C", "Cancel running query"),
        ("[ / ]", "Switch results tabs (in results pane)"),
        ("", ""),
        ("i a I A o O", "Enter insert mode"),
        ("ESC", "Back to normal mode"),
        ("h j k l  w b e  0 ^ $", "Vim motions"),
        ("gg / G, CTRL+D/U/F/B", "Jump / scroll"),
        ("v", "Visual selection"),
        ("dd yy p x u CTRL+R", "Delete / yank / paste / undo / redo"),
        ("/  n  N", "Search in editor / explorer"),
        ("r (explorer)", "Refresh node"),
        ("v / V / a (results)", "Visual cell / row select, select all"),
        ("y / Y (results)", "Copy selection as TSV / CSV"),
        ("", ""),
        (":q", "Quit"),
        (":run  :explain [analyze]", "Execute / explain current SQL"),
        (":begin :commit :rollback", "Transaction control"),
        (":export ~/out.csv", "Export results as CSV"),
        (":connect [name]  :disconnect", "Manage connections"),
        (":clear  :history  :help", "Utilities"),
    ];
    let lines: Vec<Line> = entries
        .iter()
        .map(|(k, v)| {
            if k.is_empty() {
                return Line::from("");
            }
            Line::from(vec![
                Span::styled(
                    format!(" {k:<26}"),
                    Style::default()
                        .fg(theme::CYBER_YELLOW)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled((*v).to_string(), Style::default().fg(theme::PRIMARY_TEXT)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}
