//! Rendering of the library's pages and popups (spec 0006 "Rendering"):
//! the title row, the windows (side by side from 60 columns, else the
//! focused one), their rows, and the popups over the page; on the search
//! page (spec 0007 "Rendering") the input and top-hit rows, then its four
//! windows in a 2 × 2 grid. Drawn from the UI model's public API only; the
//! queue page is drawn by `ui.rs`.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};
use tidal_player_core::library::{AlbumKind, MixSummary, TopHit};
use tidal_player_core::log::LogLevel;
use tidal_player_core::ui::tracking;
use tidal_player_core::ui::{
    COLLECTED_TRACKS, Header, HelpSection, Hints, LibraryLayout, Load, LyricsContent, LyricsView,
    NEW_PLAYLIST, PLAYLIST_NAME, Page, PageKind, Popup, ROLE_CATEGORIES, Row, Search, SearchFocus,
    State, Theme, Window, WindowKind, device_rows,
    logs::{self, LogsContent},
    popup::{self, DESCRIPTION, NEW_DESCRIPTION, PlaylistField},
    select,
    theme::{Component, PaletteColor},
};

use super::theme::{color, of};
use super::{Columns, clear, draw_prompt, fit, no_match_row, pad, tail, text_width};

/// From this many columns inside the frame a page draws its windows side
/// by side; below, only the focused one.
const SIDE_BY_SIDE: u16 = 60;
/// A mix page shows its subtitle as a second title row from this page
/// height (spec 0011 "Rendering").
const MIX_SUBTITLE_HEIGHT: u16 = 8;
/// A credits row shows the album column as well as the roles from this
/// window width.
const ROLES_WIDE: usize = 100;
/// The roles column of a wide credits row.
const ROLES_COLUMN: usize = 22;
/// The widest popup.
const POPUP_WIDTH: u16 = 50;
/// The `‹Tab›` marker in a window's title.
const TAB: &str = "‹Tab›";
/// The search input's label and the cursor block after its text while it
/// has the focus (spec 0007 "Rendering").
const SEARCH_LABEL: &str = "Search: ";
const SEARCH_CURSOR: &str = "▏";
const TOP_HIT_LABEL: &str = "Top hit: ";

/// What a window shows in place of its rows, or its rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    /// Its rows (or its own loading, failure or empty message).
    Rows,
    /// The page is being fetched: `Loading…`.
    Loading,
    /// Nothing: a search page before its first search.
    Blank,
}

/// Rows of a list window for a page area of `page` (the title row and the
/// window's two border rows excluded).
pub(super) fn list_height(page: Rect) -> usize {
    usize::from(page.height).saturating_sub(3)
}

/// What a window's title says about the others.
#[derive(Clone)]
enum Hint {
    /// The only window of its page.
    None,
    /// One of several, alone on the screen: `‹Tab›`.
    Tab,
    /// A pane of tabs (the window indices, in order; the slot's window is
    /// the active one): `A (n) │ B  [ ]`, and `‹Tab›` when `tab` (only the
    /// focused pane is on screen, other panes exist).
    Tabs { tabs: Vec<usize>, tab: bool },
    /// A browse page's sections (spec 0024 "Browse pages"): a strip that
    /// scrolls with the active tab, `…` on a side with more.
    Strip { tabs: Vec<usize> },
}

struct Slot {
    rect: Rect,
    window: usize,
    hint: Hint,
}

/// Draws the page on top of the history into `area`: the title row, then
/// the windows (or the failure message).
pub(super) fn render_page(state: &State, frame: &mut Frame, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let page = state.page();
    let look = state.theme();
    let width = usize::from(area.width);
    frame.render_widget(
        Paragraph::new(Line::styled(
            fit(&page.title(), width),
            of(look, Component::PageDesc),
        )),
        Rect { height: 1, ..area },
    );
    let mut body = Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    };
    // A mix's subtitle (spec 0011) or a playlist's description (spec 0022)
    // as a second, dim title row when the page is tall enough.
    let subtitle = match &page.header {
        Some(Header::Mix(MixSummary { subtitle, .. })) => subtitle.clone(),
        // An own tracking playlist's block is not shown (spec 0032).
        Some(Header::Playlist { playlist, .. }) => tracking::shown_description(playlist)
            .map(|text| text.lines().collect::<Vec<_>>().join(" ")),
        _ => None,
    };
    if let Some(subtitle) = subtitle
        && area.height >= MIX_SUBTITLE_HEIGHT
    {
        frame.render_widget(
            Paragraph::new(Line::styled(
                fit(&subtitle, width),
                of(look, Component::PlaylistDesc),
            )),
            Rect { height: 1, ..body },
        );
        body = Rect {
            y: body.y + 1,
            height: body.height - 1,
            ..body
        };
    }
    if body.height == 0 {
        return;
    }
    let body = match &page.search {
        Some(search) => search_rows(frame, look, page, search, body),
        None => body,
    };
    if body.height == 0 {
        return;
    }
    if page.lyrics.is_some() {
        render_lyrics(state, frame, page, body);
        return;
    }
    if page.logs.is_some() {
        render_logs(state, frame, page, body);
        return;
    }
    if let Load::Failed(message) = &page.load {
        let lines: Vec<Line> = wrap(message, width)
            .into_iter()
            .map(|l| Line::styled(l, of(look, Component::Error)))
            .collect();
        frame.render_widget(Paragraph::new(lines), body);
        return;
    }
    // A browse page has no window until it arrives (spec 0024 AC12).
    if matches!(page.kind, PageKind::Browse(_)) && page.windows.is_empty() {
        let (text, style) = match page.load {
            Load::Loading { .. } => ("Loading…", Style::new().add_modifier(Modifier::DIM)),
            _ => (
                "Nothing to show here",
                Style::new().add_modifier(Modifier::DIM),
            ),
        };
        frame.render_widget(Paragraph::new(Line::styled(text, style)), body);
        return;
    }
    let fill = if matches!(page.load, Load::Loading { .. }) {
        Fill::Loading
    } else if page.kind == PageKind::Search(String::new()) {
        Fill::Blank
    } else {
        Fill::Rows
    };
    for slot in slots(page, state.library_layout, body) {
        if slot.window >= page.windows.len() {
            continue;
        }
        render_window(
            frame,
            look,
            slot.rect,
            slot.window,
            &page.windows,
            page.windows_focused() && slot.window == page.focus,
            &slot.hint,
            fill,
        );
    }
}

/// Draws the lyrics page (spec 0021 "Rendering"): one bordered window with
/// the lyrics, or the message that replaces them.
fn render_lyrics(state: &State, frame: &mut Frame, page: &Page, area: Rect) {
    let (Some(view), Some(content)) = (&page.lyrics, page.lyrics_content()) else {
        return;
    };
    let look = state.theme();
    let title = of(look, Component::BlockTitle).add_modifier(Modifier::BOLD);
    let room = usize::from(area.width).saturating_sub(2);
    let block = Block::bordered()
        .border_style(of(look, Component::Border))
        .title(Line::styled(fit(&view.window_title(), room), title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let (width, height) = (usize::from(inner.width), usize::from(inner.height));
    let lines = match content {
        LyricsContent::Failed(message) => message_lines(message, width, of(look, Component::Error)),
        LyricsContent::Plain(_) | LyricsContent::Synced(_) => {
            lyrics_lines(look, view, state, width, height)
        }
        other => {
            let dim = Style::new().add_modifier(Modifier::DIM);
            message_lines(&other.message().unwrap_or_default(), width, dim)
        }
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The rows of the lyrics window: the lines wrapped by display width, the
/// current line (and the ones before it) styled, from the first row that
/// the view's place gives (spec 0021 "Following").
fn lyrics_lines(
    look: &Theme,
    view: &LyricsView,
    state: &State,
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let Some(lyrics) = &view.lyrics else {
        return Vec::new();
    };
    let texts: Vec<&str> = if view.is_synced() {
        lyrics.synced.iter().map(|l| l.text.as_str()).collect()
    } else {
        lyrics.plain.lines().collect()
    };
    let position = state.position;
    let current = view.current(position);
    let played = view.played(position);
    // The wrapped rows of each line, with the row each starts at.
    let mut rows: Vec<(usize, String)> = Vec::new();
    let mut first_rows = Vec::with_capacity(texts.len());
    for (n, text) in texts.iter().enumerate() {
        first_rows.push(rows.len());
        let shown = if current == Some(n) && text.trim().is_empty() {
            "♪"
        } else {
            text
        };
        let wrapped = wrap(shown, width);
        if wrapped.is_empty() {
            rows.push((n, String::new()));
        }
        rows.extend(wrapped.into_iter().map(|row| (n, row)));
    }
    let start = if view.is_synced() && view.following {
        let first = current.map_or(0, |n| first_rows[n]);
        first.saturating_sub(height / 2)
    } else {
        first_rows
            .get(view.offset(position, height))
            .copied()
            .unwrap_or(0)
    };
    let alignment = if view.right_to_left() {
        Alignment::Right
    } else {
        Alignment::Left
    };
    rows.into_iter()
        .skip(start)
        .take(height)
        .map(|(n, row)| {
            let style = if !view.is_synced() {
                Style::new()
            } else if current == Some(n) {
                of(look, Component::LyricsPlaying)
            } else if n < played {
                of(look, Component::LyricsPlayed)
            } else {
                Style::new()
            };
            Line::styled(row, style).alignment(alignment)
        })
        .collect()
}

/// Draws the logs page (spec 0027 "The page"): one bordered window with
/// the lines, wrapped by display width, the last one on the last row while
/// following; or the message that replaces them. An `ERROR` line is in the
/// `error` component's style, a `WARN` line in the palette's yellow.
fn render_logs(state: &State, frame: &mut Frame, page: &Page, area: Rect) {
    let Some(view) = &page.logs else {
        return;
    };
    let look = state.theme();
    let title = of(look, Component::BlockTitle).add_modifier(Modifier::BOLD);
    let room = usize::from(area.width).saturating_sub(2);
    let block = Block::bordered()
        .border_style(of(look, Component::Border))
        .title(Line::styled(fit(&logs::title(state), room), title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let (width, height) = (usize::from(inner.width), usize::from(inner.height));
    let content = logs::content(state);
    if let Some(message) = content.message() {
        let style = match content {
            LogsContent::Failed(_) => of(look, Component::Error),
            _ => Style::new().add_modifier(Modifier::DIM),
        };
        frame.render_widget(Paragraph::new(message_lines(&message, width, style)), inner);
        return;
    }
    let warn = Style::new().fg(color(look.palette_color(PaletteColor::Yellow)));
    // The wrapped rows of each line, with the line each belongs to.
    let mut rows: Vec<(usize, Line<'static>)> = Vec::new();
    let mut first_rows = Vec::new();
    for (n, drawn) in logs::shown(state).into_iter().enumerate() {
        first_rows.push(rows.len());
        let style = match drawn.level {
            LogLevel::Error => of(look, Component::Error),
            LogLevel::Warn => warn,
            _ => Style::new(),
        };
        let wrapped = wrap_keeping_spaces(&drawn.text, width);
        if wrapped.is_empty() {
            rows.push((n, Line::styled(String::new(), style)));
        }
        rows.extend(wrapped.into_iter().map(|row| (n, Line::styled(row, style))));
    }
    let start = if view.following {
        rows.len().saturating_sub(height)
    } else {
        first_rows.get(logs::offset(state)).copied().unwrap_or(0)
    };
    let lines: Vec<Line<'static>> = rows
        .into_iter()
        .skip(start)
        .take(height)
        .map(|(_, line)| line)
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// `text` cut into rows of at most `width` columns, at a space when there
/// is one in reach, else anywhere; spaces inside a row stay as they are (the
/// level column's padding), the ones at a cut go.
fn wrap_keeping_spaces(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut row = String::new();
    for token in text.split_inclusive(' ') {
        let mut token = token.to_owned();
        loop {
            if text_width(&row) + text_width(token.trim_end_matches(' ')) <= width {
                row.push_str(&token);
                break;
            }
            if !row.is_empty() {
                rows.push(std::mem::take(&mut row).trim_end().to_owned());
                continue;
            }
            // A word wider than a row: cut it.
            let mut head = String::new();
            for c in token.chars() {
                if text_width(&head) + text_width(c.encode_utf8(&mut [0; 4])) > width {
                    break;
                }
                head.push(c);
            }
            if head.is_empty() {
                // A character wider than the window: nothing can show it.
                return rows;
            }
            token = token[head.len()..].to_owned();
            rows.push(head);
        }
    }
    if !row.trim().is_empty() {
        rows.push(row.trim_end().to_owned());
    }
    rows
}

/// Draws a search page's input row and, when there is one, its top-hit
/// row at the top of `body` (spec 0007 "Rendering"); returns the rows
/// left for the windows.
fn search_rows(frame: &mut Frame, look: &Theme, page: &Page, search: &Search, body: Rect) -> Rect {
    let width = usize::from(body.width);
    let focused = search.focus == SearchFocus::Input;
    // The end of the query stays in view, one column kept for the cursor.
    let room = width.saturating_sub(text_width(SEARCH_LABEL) + 1);
    let query = if text_width(&search.input) <= room {
        search.input.clone()
    } else {
        format!("…{}", tail(&search.input, room.saturating_sub(1)))
    };
    let cursor = if focused { SEARCH_CURSOR } else { "" };
    // `prompt`, bold while it has the focus; else dim, not bold (spec
    // 0017 "State cues on top of the theme").
    let prompt = of(look, Component::Prompt);
    let style = if focused {
        prompt.add_modifier(Modifier::BOLD)
    } else {
        prompt
            .remove_modifier(Modifier::BOLD)
            .add_modifier(Modifier::DIM)
    };
    frame.render_widget(
        Paragraph::new(Line::styled(
            fit(&format!("{SEARCH_LABEL}{query}{cursor}"), width),
            style,
        )),
        Rect { height: 1, ..body },
    );
    let mut rest = Rect {
        y: body.y + 1,
        height: body.height - 1,
        ..body
    };
    if let Some(hit) = &search.top_hit
        && rest.height > 0
        && page.load == Load::Idle
    {
        let mut style = Style::new();
        if matches!(hit, TopHit::Track(t) if !t.streamable) {
            style = style.add_modifier(Modifier::DIM);
        }
        if search.focus == SearchFocus::TopHit {
            style = style.patch(of(look, Component::Selection));
        }
        frame.render_widget(
            Paragraph::new(Line::styled(fit(&top_hit_row(hit), width), style)),
            Rect { height: 1, ..rest },
        );
        rest.y += 1;
        rest.height -= 1;
    }
    rest
}

/// `Top hit: Pierce The Veil · artist`.
fn top_hit_row(hit: &TopHit) -> String {
    let (name, kind) = match hit {
        TopHit::Track(t) => (t.title.as_str(), "track"),
        TopHit::Album(a) => (a.title.as_str(), "album"),
        TopHit::Artist(a) => (a.name.as_str(), "artist"),
        TopHit::Playlist(p) => (p.title.as_str(), "playlist"),
    };
    format!("{TOP_HIT_LABEL}{name} · {kind}")
}

/// Where each drawn window goes (spec 0006 "Rendering").
fn slots(page: &Page, layout: LibraryLayout, body: Rect) -> Vec<Slot> {
    if page.windows.is_empty() {
        return Vec::new();
    }
    let focus = page.focus.min(page.windows.len() - 1);
    if matches!(page.kind, PageKind::Browse(_)) && page.windows.len() > 1 {
        return vec![Slot {
            rect: body,
            window: focus,
            hint: Hint::Strip {
                tabs: page.panes.first().cloned().unwrap_or_default(),
            },
        }];
    }
    if page.windows.len() == 1 {
        return vec![Slot {
            rect: body,
            window: 0,
            hint: Hint::None,
        }];
    }
    if body.width < SIDE_BY_SIDE {
        return vec![Slot {
            rect: body,
            window: focus,
            hint: pane_hint(page, page.focused_pane(), true),
        }];
    }
    let split = |at: u16| {
        let left = Rect { width: at, ..body };
        let right = Rect {
            x: body.x + at,
            width: body.width - at,
            ..body
        };
        (left, right)
    };
    match page.kind {
        PageKind::Library => {
            // `[layout] library` (spec 0008): the percentages sum to at
            // most 99, so *Artists* always keeps some columns.
            let percent = |p: u16| (u32::from(body.width) * u32::from(p.min(98)) / 100) as u16;
            let (playlists, rest) = split(percent(layout.playlist_percent));
            let w = percent(layout.album_percent).min(rest.width);
            let albums = Rect { width: w, ..rest };
            let artists = Rect {
                x: rest.x + w,
                width: rest.width - w,
                ..rest
            };
            [playlists, albums, artists]
                .into_iter()
                .enumerate()
                .map(|(window, rect)| Slot {
                    rect,
                    window,
                    hint: Hint::None,
                })
                .collect()
        }
        PageKind::Search(_) => {
            // Tracks | Albums over Artists | Playlists, each half the
            // width and half the height.
            let left = body.width / 2;
            let top = body.height - body.height / 2;
            let column = |x: u16, width: u16| {
                [
                    Rect {
                        x,
                        width,
                        height: top,
                        ..body
                    },
                    Rect {
                        x,
                        y: body.y + top,
                        width,
                        height: body.height - top,
                    },
                ]
            };
            let [tracks, artists] = column(body.x, left);
            let [albums, playlists] = column(body.x + left, body.width - left);
            [tracks, albums, artists, playlists]
                .into_iter()
                .enumerate()
                .map(|(window, rect)| Slot {
                    rect,
                    window,
                    hint: Hint::None,
                })
                .collect()
        }
        PageKind::Artist(_) => {
            let (left, right) = split(body.width * 60 / 100);
            // Each pane shows its active tab.
            [left, right]
                .into_iter()
                .enumerate()
                .filter_map(|(pane, rect)| {
                    Some(Slot {
                        rect,
                        window: *page.panes.get(pane)?.get(*page.tabs.get(pane)?)?,
                        hint: pane_hint(page, pane, false),
                    })
                })
                .collect()
        }
        _ => vec![Slot {
            rect: body,
            window: focus,
            hint: Hint::Tab,
        }],
    }
}

/// The hint of `pane`'s window: its tabs when it has several, else `‹Tab›`
/// when alone on the screen.
fn pane_hint(page: &Page, pane: usize, alone: bool) -> Hint {
    let tabs = page.panes[pane].clone();
    if tabs.len() > 1 {
        Hint::Tabs {
            tabs,
            tab: alone && page.panes.len() > 1,
        }
    } else if alone {
        Hint::Tab
    } else {
        Hint::None
    }
}

#[allow(clippy::too_many_arguments)]
fn render_window(
    frame: &mut Frame,
    look: &Theme,
    area: Rect,
    active: usize,
    windows: &[Window],
    focused: bool,
    hint: &Hint,
    fill: Fill,
) {
    let window = &windows[active];
    let room = usize::from(area.width).saturating_sub(2);
    // The focused window's title is bold; another's title and border dim
    // (spec 0017 "State cues on top of the theme").
    let title = of(look, Component::BlockTitle);
    let base = if focused {
        title.add_modifier(Modifier::BOLD)
    } else {
        title.add_modifier(Modifier::DIM)
    };
    let title = match hint {
        Hint::None => Line::styled(fit(&window_title(window), room), base),
        Hint::Tab => Line::styled(fit(&format!("{} {TAB}", window_title(window)), room), base),
        Hint::Strip { tabs } => strip(
            look,
            base,
            windows,
            tabs,
            active,
            room,
            area.width < SIDE_BY_SIDE,
        ),
        Hint::Tabs { tabs, tab } => {
            let suffix = if *tab {
                format!("  [ ] {TAB}")
            } else {
                "  [ ]".to_owned()
            };
            // The active tab is highlighted; the others are named only.
            let mut spans = Vec::new();
            let mut text = String::new();
            for (n, &at) in tabs.iter().enumerate() {
                if n > 0 {
                    spans.push(Span::styled(" │ ", base));
                    text += " │ ";
                }
                let name = if at == active {
                    let title = window_title(window);
                    spans.push(Span::styled(
                        title.clone(),
                        base.patch(of(look, Component::Selection)),
                    ));
                    title
                } else {
                    let name = windows
                        .get(at)
                        .map_or(String::new(), |w| w.kind.name().to_owned());
                    spans.push(Span::styled(name.clone(), base));
                    name
                };
                text += &name;
            }
            spans.push(Span::styled(suffix.clone(), base));
            text += &suffix;
            if text_width(&text) <= room {
                Line::from(spans)
            } else {
                // The other tabs' names are the first thing a narrow title
                // gives up.
                Line::styled(
                    fit(&format!("{}{suffix}", window_title(window)), room),
                    base,
                )
            }
        }
    };
    let border = of(look, Component::Border);
    let block = Block::bordered()
        .border_style(if focused {
            border
        } else {
            border.add_modifier(Modifier::DIM)
        })
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let lines = window_lines(
        look,
        window,
        fill,
        focused,
        usize::from(inner.width),
        usize::from(inner.height),
    );
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The widest a tab's name is drawn in a strip, the active one aside.
const TAB_NAME_MAX: usize = 24;
/// Between two tabs of a strip, and the marks of a side with more.
const TAB_SEPARATOR: &str = " │ ";
const MORE_LEFT: &str = "… │ ";
const MORE_RIGHT: &str = " │ …";

/// A browse page's tab strip in `room` columns (spec 0024 "Browse
/// pages"): as many tabs as fit around the active one, `…` on a side with
/// more, and `[ ]` after them. Narrow (under 60 columns): the active tab's
/// name and `[ ]`, as the artist page's.
fn strip(
    look: &Theme,
    base: Style,
    windows: &[Window],
    tabs: &[usize],
    active: usize,
    room: usize,
    narrow: bool,
) -> Line<'static> {
    const SUFFIX: &str = "  [ ]";
    let current = windows.get(active).map(window_title).unwrap_or_default();
    let selected = base.patch(of(look, Component::Selection));
    let Some(at) = tabs.iter().position(|&t| t == active) else {
        return Line::styled(fit(&current, room), base);
    };
    let names: Vec<String> = tabs
        .iter()
        .map(|&t| {
            if t == active {
                current.clone()
            } else {
                windows
                    .get(t)
                    .map_or(String::new(), |w| fit(&w.tab_name(), TAB_NAME_MAX))
            }
        })
        .collect();
    let suffix = text_width(SUFFIX);
    if narrow {
        let name = fit(&current, room.saturating_sub(suffix));
        return Line::from(vec![
            Span::styled(name, selected),
            Span::styled(SUFFIX, base),
        ]);
    }
    // Grows around the active tab, one side then the other, while it fits.
    let last = names.len() - 1;
    let total = |lo: usize, hi: usize| {
        let inner: usize = names[lo..=hi].iter().map(|n| text_width(n)).sum();
        inner
            + text_width(TAB_SEPARATOR) * (hi - lo)
            + if lo > 0 { text_width(MORE_LEFT) } else { 0 }
            + if hi < last { text_width(MORE_RIGHT) } else { 0 }
            + suffix
    };
    let (mut lo, mut hi) = (at, at);
    loop {
        let mut grew = false;
        if hi < last && total(lo, hi + 1) <= room {
            hi += 1;
            grew = true;
        }
        if lo > 0 && total(lo - 1, hi) <= room {
            lo -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    // The active tab alone may not fit: its name gives way.
    let mut spans = Vec::new();
    if lo > 0 {
        spans.push(Span::styled(MORE_LEFT, base));
    }
    for (n, name) in names.iter().enumerate().take(hi + 1).skip(lo) {
        if n > lo {
            spans.push(Span::styled(TAB_SEPARATOR, base));
        }
        if n == at {
            let fixed = total(lo, hi) - text_width(name);
            spans.push(Span::styled(
                fit(name, room.saturating_sub(fixed)),
                selected,
            ));
        } else {
            spans.push(Span::styled(name.clone(), base));
        }
    }
    if hi < last {
        spans.push(Span::styled(MORE_RIGHT, base));
    }
    spans.push(Span::styled(SUFFIX, base));
    Line::from(spans)
}

/// `window`'s title with the selection's parts after the filter's: `Albums
/// (14 · /pierce · 3 matches · 2 selected, 1 hidden · motion)` (spec 0020
/// "How it looks").
fn window_title(window: &Window) -> String {
    let title = window.title();
    let parts = select::window_marks(window).title_parts();
    with_marks(title, title_has_parts(window), &parts)
}

/// Whether `window`'s title already has a parenthesis of parts.
fn title_has_parts(window: &Window) -> bool {
    window.title() != window.tab_name()
}

/// `title` with `parts` joined by ` · ` inside its parenthesis, or in a new
/// one when `has_parts` is false.
pub(super) fn with_marks(title: String, has_parts: bool, parts: &[String]) -> String {
    if parts.is_empty() {
        return title;
    }
    let parts = parts.join(" · ");
    match title.strip_suffix(')') {
        Some(head) if has_parts => format!("{head} · {parts})"),
        _ => format!("{title} ({parts})"),
    }
}

fn message_lines(text: &str, width: usize, style: Style) -> Vec<Line<'static>> {
    wrap(text, width)
        .into_iter()
        .map(|l| Line::styled(l, style))
        .collect()
}

/// The visible rows of `window`, scrolled to keep the cursor in view.
fn window_lines(
    look: &Theme,
    window: &Window,
    fill: Fill,
    focused: bool,
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let dim = Style::new().add_modifier(Modifier::DIM);
    let red = of(look, Component::Error);
    if fill == Fill::Blank {
        return Vec::new();
    }
    // Nothing fetched yet (or the page is being fetched again).
    if fill == Fill::Loading || (window.total.is_none() && !matches!(window.load, Load::Failed(_)))
    {
        return message_lines("Loading…", width, dim);
    }
    // A filter matching nothing (spec 0012 "Drawing"): `Loading more…` or
    // the failure under it while the list loads on its behalf.
    if window.is_empty() && window.filtering() {
        let mut lines = vec![Line::styled(no_match_row(&window.filter.text, width), dim)];
        match &window.load {
            Load::Idle => {}
            Load::Loading { .. } => lines.push(Line::styled("Loading more…", dim)),
            Load::Failed(message) => lines.push(Line::styled(fit(message, width), red)),
        }
        return lines.into_iter().take(height).collect();
    }
    if window.is_empty() {
        return match &window.load {
            Load::Failed(message) => message_lines(message, width, red),
            Load::Loading { .. } => message_lines("Loading more…", width, dim),
            Load::Idle => message_lines(&window.empty_message(), width, dim),
        };
    }

    // Spec 0020 "How it looks": a `+ ` marker column once the window has a
    // selection, dropped when the window is too narrow for it.
    let marked = select::window_rows(window);
    let marker = !marked.is_empty() && width >= MARKER_MIN_WIDTH;
    let width = if marker { width - MARKER_WIDTH } else { width };
    // A section of several kinds puts the kind first on each row (spec
    // 0024 "Browse pages").
    let kinds = window.rows.is_mixed();
    let full = width;
    let width = if kinds {
        width.saturating_sub(KIND_COLUMN + 2)
    } else {
        width
    };
    let count = window.len();
    let number = window.total.map_or(count, |t| t as usize).max(count);
    let columns = Columns::new(width, number);
    let dated_columns = Columns::dated(width, number);
    let credits_columns =
        (width >= ROLES_WIDE).then(|| Columns::new(width.saturating_sub(2 + ROLES_COLUMN), number));
    let mut rows: Vec<Line<'static>> = (0..count)
        .filter_map(|i| {
            let row = window.row(i)?;
            // Spec 0017 "State cues on top of the theme".
            let mut style = if i % 2 == 1 {
                of(look, Component::SecondaryRow)
            } else {
                Style::new()
            };
            if row.track().is_some_and(|t| !t.streamable) {
                style = style.add_modifier(Modifier::DIM);
            }
            // The selection holds positions in the loaded list, `i` the
            // place among the rows shown (spec 0020 bug: under a filter).
            let is_marked = window.index(i).is_some_and(|r| marked.contains(&r));
            if is_marked {
                style = style.patch(of(look, Component::SelectedRow));
            }
            if i == window.cursor {
                style = style.patch(of(look, Component::Selection));
                if !focused {
                    style = style.add_modifier(Modifier::DIM);
                }
            }
            let text = match row {
                Row::Track(track) => match window.index(i).and_then(|r| window.rows.released(r)) {
                    // Spec 0032: the release date stands for the duration.
                    Some(date) => {
                        dated_columns.track_row_with(i, track, "  ", None, &date.to_string())
                    }
                    None => columns.track_row(i, track, "  ", None),
                },
                Row::Credit(credit) => {
                    let roles = credit
                        .roles
                        .iter()
                        .map(|r| format!("{r:?}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    match &credits_columns {
                        Some(wide) => format!(
                            "{}  {}",
                            wide.track_row(i, &credit.track, "  ", None),
                            pad(&fit(&roles, ROLES_COLUMN), ROLES_COLUMN)
                        ),
                        None => columns.track_row(i, &credit.track, "  ", Some(&roles)),
                    }
                }
                Row::Album(album) => album_row(album, width),
                // A search's playlists are not the user's: no heart.
                Row::Playlist(playlist) => {
                    let hearts = !matches!(
                        window.kind,
                        WindowKind::SearchPlaylists | WindowKind::BrowseSection
                    );
                    // A mixed section's kind column stands where the
                    // heart's room would: a row of `width` without it.
                    // Spec 0032: `↻ ` marks a tracking playlist of the library.
                    let tracks = window.kind == WindowKind::Playlists
                        && tracking::of_playlist(playlist).is_some();
                    if kinds {
                        let row = playlist_row(playlist, width + 2, hearts, tracks);
                        row.strip_prefix("  ").map(str::to_owned).unwrap_or(row)
                    } else {
                        playlist_row(playlist, width, hearts, tracks)
                    }
                }
                // Drawn as a playlist of the user's own, no heart (spec
                // 0028).
                Row::Collected(count) => playlist_row(
                    &tidal_player_core::library::PlaylistSummary {
                        uuid: String::new(),
                        title: COLLECTED_TRACKS.to_owned(),
                        tracks: count,
                        duration: None,
                        own: true,
                        description: None,
                        public: false,
                    },
                    width,
                    false,
                    false,
                ),
                Row::Artist(artist) => fit(&artist.name, width),
                Row::Link(link) => fit(&link.title, width),
                // `title  subtitle` (spec 0011 "Rendering").
                Row::Mix(mix) => match &mix.subtitle {
                    Some(subtitle) => fit(&format!("{}  {subtitle}", mix.title), width),
                    None => fit(&mix.title, width),
                },
            };
            let text = match window
                .index(i)
                .and_then(|r| window.rows.kind_label(r))
                .filter(|_| kinds && full > KIND_COLUMN + 2)
            {
                Some(kind) => format!("{}  {text}", pad(kind, KIND_COLUMN)),
                None => text,
            };
            let lead = match (marker, is_marked) {
                (false, _) => None,
                (true, true) => Some(Span::raw(MARKER)),
                (true, false) => Some(Span::raw(NO_MARKER)),
            };
            // A followed playlist's `♥` in `like`.
            Some(match text.strip_prefix(HEART) {
                Some(rest) => Line::from(
                    lead.into_iter()
                        .chain([
                            Span::styled(HEART, of(look, Component::Like)),
                            Span::raw(rest.to_owned()),
                        ])
                        .collect::<Vec<_>>(),
                )
                .style(style),
                None => Line::from(
                    lead.into_iter()
                        .chain([Span::raw(text)])
                        .collect::<Vec<_>>(),
                )
                .style(style),
            })
        })
        .collect();
    match &window.load {
        Load::Idle => {}
        Load::Loading { .. } => rows.push(Line::styled("Loading more…", dim)),
        Load::Failed(message) => rows.push(Line::styled(fit(message, width), red)),
    }
    let offset = scroll(window.cursor, height, rows.len());
    rows.into_iter().skip(offset).take(height).collect()
}

/// The kind column of a mixed browse section: `Playlist` is the widest.
const KIND_COLUMN: usize = 8;

/// The marker before a selected row, and the blanks before the others.
const MARKER: &str = "+ ";
const NO_MARKER: &str = "  ";
const MARKER_WIDTH: usize = 2;
/// The marker column is dropped below this window width.
const MARKER_MIN_WIDTH: usize = 10;

/// The mark before a tracking playlist's title (spec 0032).
const TRACKING_MARK: &str = "↻ ";

/// The heart before a favorite (followed) playlist.
const HEART: &str = "♥";

/// The first row shown: the cursor stays in the middle of the view once
/// the list scrolls.
fn scroll(cursor: usize, height: usize, rows: usize) -> usize {
    cursor
        .saturating_sub(height / 2)
        .min(rows.saturating_sub(height))
}

/// `title  artists  2012 EP`: the year column goes with the artists as
/// the window narrows.
fn album_row(album: &tidal_player_core::library::AlbumSummary, width: usize) -> String {
    let artists = album
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let kind = match album.kind {
        AlbumKind::Album => None,
        AlbumKind::Ep => Some("EP"),
        AlbumKind::Single => Some("Single"),
    };
    let year = album.year.map(|y| y.to_string());
    let right = if width >= 44 {
        [year, kind.map(str::to_owned)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    } else if width >= 30 {
        year.unwrap_or_default()
    } else {
        String::new()
    };
    let rw = match width {
        44.. => 11,
        30.. => 4,
        _ => 0,
    };
    if width < 20 {
        return fit(&album.title, width);
    }
    let gap = if rw > 0 { 2 } else { 0 };
    let avail = width - rw - gap - 2;
    let title = avail * 3 / 5;
    let by = avail - title;
    let mut row = format!(
        "{}  {}",
        pad(&fit(&album.title, title), title),
        pad(&fit(&artists, by), by)
    );
    if rw > 0 {
        row += &format!("  {right:>rw$}");
    }
    row
}

/// `♥ title   42`: a favorite (followed) playlist has the heart, when
/// `hearts` (not in search results, spec 0007 decision 5, nor on browse
/// pages, spec 0024: neither answer says whether it is followed).
fn playlist_row(
    playlist: &tidal_player_core::library::PlaylistSummary,
    width: usize,
    hearts: bool,
    tracking: bool,
) -> String {
    let prefix = if hearts && !playlist.own {
        "♥ "
    } else if tracking {
        TRACKING_MARK
    } else {
        "  "
    };
    let count = playlist.tracks.map(|n| n.to_string()).unwrap_or_default();
    const COUNT: usize = 5;
    if width < 2 + 1 + COUNT + 4 {
        return fit(&format!("{prefix}{}", playlist.title), width);
    }
    let title = width - 2 - 1 - COUNT;
    format!(
        "{prefix}{} {count:>COUNT$}",
        pad(&fit(&playlist.title, title), title)
    )
}

// --- popups ----------------------------------------------------------------------------

/// Draws the open popup, if any, over the page area (centred, at most 50
/// columns wide, clipped to the page). The name prompt takes `prompt_row`
/// like the open prompt does.
pub(super) fn render_popup(state: &State, frame: &mut Frame, page: Option<Rect>, prompt_row: Rect) {
    let Some(popup) = state.popup.as_ref() else {
        return;
    };
    let look = state.theme();
    let prompt = match popup {
        Popup::NewPlaylist {
            name,
            description: None,
            ..
        } => Some((PLAYLIST_NAME, name)),
        Popup::NewPlaylist {
            description: Some(text),
            ..
        } => Some((NEW_DESCRIPTION, text)),
        Popup::EditPlaylist { field, text, .. } => Some(match field {
            PlaylistField::Title => (PLAYLIST_NAME, text),
            PlaylistField::Description => (DESCRIPTION, text),
        }),
        _ => None,
    };
    if let Some((label, text)) = prompt {
        draw_prompt(frame, prompt_row, look, label, text);
        return;
    }
    let Some(page) = page else {
        return;
    };
    match popup {
        Popup::Devices { list, cursor } => {
            let selected = state.player.as_ref().map(|p| p.device.as_str());
            let rows = device_rows(list, selected);
            let name_width = rows.iter().map(|r| text_width(&r.name)).max().unwrap_or(0);
            let labels: Vec<String> = rows
                .iter()
                .map(|r| {
                    let mark = if r.selected { '●' } else { ' ' };
                    format!("{mark} {}   {}", pad(&r.name, name_width), r.description)
                })
                .collect();
            let status = list.status().map(|text| (text, Modifier::DIM));
            list_popup(
                frame, look, page, "Devices", &labels, *cursor, status, "", 6,
            );
        }
        Popup::Themes { cursor, active } => {
            // Spec 0017 "The Themes popup": `●` on the theme in use when it
            // opened.
            let labels: Vec<String> = state
                .themes
                .list()
                .iter()
                .enumerate()
                .map(|(i, theme)| {
                    let mark = if i == *active { '●' } else { ' ' };
                    format!("{mark} {}", theme.name)
                })
                .collect();
            list_popup(frame, look, page, "Themes", &labels, *cursor, None, "", 6);
        }
        Popup::Actions {
            title,
            actions,
            cursor,
        } => {
            let labels: Vec<String> = actions.iter().map(|a| a.label()).collect();
            menu(frame, look, page, title, &labels, *cursor, None);
        }
        Popup::AddToPlaylist {
            playlists,
            cursor,
            tracks,
        } => {
            let mut labels = vec![NEW_PLAYLIST.to_owned()];
            labels.extend(popup.own_playlists().iter().map(|p| p.title.clone()));
            let status = match &playlists.load {
                Load::Idle => None,
                Load::Loading { .. } => Some(("Loading…".to_owned(), Modifier::DIM)),
                Load::Failed(message) => Some((message.clone(), Modifier::empty())),
            };
            menu(
                frame,
                look,
                page,
                &tracks.picker_title(),
                &labels,
                *cursor,
                status,
            );
        }
        Popup::Confirm {
            question,
            on_yes,
            scroll,
        } => confirm_popup(
            frame,
            look,
            page,
            question,
            &popup::target_lines(on_yes),
            *scroll,
        ),
        // Spec 0020 "The selection actions popup": each action with its
        // fixed key after it.
        Popup::SelectionActions {
            title,
            actions,
            cursor,
            ..
        } => {
            let widest = actions
                .iter()
                .map(|a| text_width(a.label()))
                .max()
                .unwrap_or(0);
            let labels: Vec<String> = actions
                .iter()
                .map(|a| {
                    let key = a.key().map_or(String::new(), |k| format!("  {k}"));
                    format!("{}{key}", pad(a.label(), widest))
                })
                .collect();
            menu(frame, look, page, title, &labels, *cursor, None);
        }
        Popup::Roles { checked, cursor } => {
            let labels: Vec<String> = ROLE_CATEGORIES
                .iter()
                .zip(checked)
                .map(|(category, on)| format!("[{}] {category:?}", if *on { 'x' } else { ' ' }))
                .collect();
            menu(frame, look, page, "Roles", &labels, *cursor, None);
        }
        // Spec 0032: `[x] name`, the tracked artists first.
        Popup::TrackedArtists(picker) => {
            let labels: Vec<String> = picker
                .visible()
                .iter()
                .map(|a| {
                    format!(
                        "[{}] {}",
                        if picker.is_checked(a) { 'x' } else { ' ' },
                        a.name
                    )
                })
                .collect();
            let mut title = format!("Tracked artists in {}", picker.title());
            if picker.typing || !picker.filter.is_empty() {
                title += &format!(" · /{}", picker.filter);
            }
            let status = picker.status().map(|(text, failed)| {
                (
                    text,
                    if failed {
                        Modifier::empty()
                    } else {
                        Modifier::DIM
                    },
                )
            });
            menu(frame, look, page, &title, &labels, picker.cursor, status);
        }
        // Spec 0034: *All artists*, then `[x] name` with its since on the
        // right.
        Popup::Update(picker) => {
            let rows = picker.visible();
            let widest = rows
                .iter()
                .map(|r| text_width(&picker.label(*r)))
                .max()
                .unwrap_or(0);
            let labels: Vec<String> = rows
                .iter()
                .map(|r| {
                    let right = picker.since_text(*r);
                    if right.is_empty() {
                        picker.label(*r)
                    } else {
                        format!("{}  {right}", pad(&picker.label(*r), widest))
                    }
                })
                .collect();
            let mut title = picker.title();
            if picker.typing || !picker.filter.is_empty() {
                title += &format!(" · /{}", picker.filter);
            }
            menu(frame, look, page, &title, &labels, picker.cursor, None);
        }
        Popup::NewPlaylist { .. } | Popup::EditPlaylist { .. } => {}
    }
}

/// A `y/n` question with its target list under it (spec 0020 "Removing
/// the selection"): the list starts at line `scroll` and shows what fits
/// the page, the popup keeping its height as the list scrolls.
fn confirm_popup(
    frame: &mut Frame,
    look: &Theme,
    page: Rect,
    question: &str,
    targets: &[popup::TargetLine],
    scroll: usize,
) {
    let room = usize::from(POPUP_WIDTH.min(page.width)).saturating_sub(4);
    let widest = targets
        .iter()
        .map(|t| text_width(&t.text) + if t.heading { 0 } else { TARGET_INDENT })
        .max()
        .unwrap_or(0);
    let inner_width = text_width(question).max(widest).min(room).max(1);
    let lines = wrap(question, inner_width);
    let want_w = lines
        .iter()
        .map(|l| text_width(l))
        .chain([widest])
        .max()
        .unwrap_or(0)
        + 4;
    let fits = usize::from(page.height).saturating_sub(2 + lines.len());
    let rect = centred(page, want_w, lines.len() + targets.len().min(fits) + 2);
    let block = Block::bordered().border_style(of(look, Component::Border));
    let inner = block.inner(rect);
    clear(frame, rect, look);
    frame.render_widget(block, rect);
    let width = usize::from(inner.width).saturating_sub(1);
    let first = scroll.min(targets.len().saturating_sub(1));
    let mut rows: Vec<Line> = lines
        .into_iter()
        .map(|l| Line::raw(format!(" {l}")))
        .collect();
    rows.extend(targets.iter().skip(first).take(fits).map(|t| {
        if t.heading {
            Line::styled(
                format!(" {}", fit(&t.text, width)),
                Style::new().add_modifier(Modifier::BOLD),
            )
        } else {
            let indent = " ".repeat(TARGET_INDENT);
            Line::raw(format!(
                " {indent}{}",
                fit(&t.text, width.saturating_sub(TARGET_INDENT))
            ))
        }
    }));
    frame.render_widget(Paragraph::new(rows), inner);
}

/// The indent of a target under its question.
const TARGET_INDENT: usize = 2;

/// A bordered list popup titled `title` with `labels` as rows and one
/// optional status row below them.
fn menu(
    frame: &mut Frame,
    look: &Theme,
    page: Rect,
    title: &str,
    labels: &[String],
    cursor: usize,
    status: Option<(String, Modifier)>,
) {
    list_popup(frame, look, page, title, labels, cursor, status, " ", 4);
}

/// [`menu`], with each row (and the status row) after `lead`, and `extra`
/// columns beside the widest row (borders included).
#[allow(clippy::too_many_arguments)]
fn list_popup(
    frame: &mut Frame,
    look: &Theme,
    page: Rect,
    title: &str,
    labels: &[String],
    cursor: usize,
    status: Option<(String, Modifier)>,
    lead: &str,
    extra: usize,
) {
    let widest = labels
        .iter()
        .map(|l| text_width(l))
        .chain(std::iter::once(text_width(title)))
        .chain(status.iter().map(|(text, _)| text_width(text)))
        .max()
        .unwrap_or(0);
    let rows = labels.len() + usize::from(status.is_some());
    let rect = centred(page, (widest + extra).max(24), rows + 2);
    let block = Block::bordered()
        .border_style(of(look, Component::Border))
        .title(Line::styled(
            fit(title, usize::from(rect.width).saturating_sub(2)),
            of(look, Component::BlockTitle).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    clear(frame, rect, look);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = usize::from(inner.width);
    let height = usize::from(inner.height);
    let mut lines: Vec<(String, Style)> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let style = if i == cursor {
                of(look, Component::Selection)
            } else {
                Style::new()
            };
            (pad(&fit(&format!("{lead}{label}"), width), width), style)
        })
        .collect();
    if let Some((text, modifier)) = status {
        lines.push((
            fit(&format!("{lead}{text}"), width),
            Style::new().add_modifier(modifier),
        ));
    }
    let offset = cursor
        .saturating_sub(height - 1)
        .min(lines.len().saturating_sub(height));
    frame.render_widget(
        Paragraph::new(
            lines
                .into_iter()
                .skip(offset)
                .take(height)
                .map(|(text, style)| Line::styled(text, style))
                .collect::<Vec<_>>(),
        ),
        inner,
    );
}

/// A `width` × `height` rectangle centred in `area`, at most 50 columns
/// wide and clipped to `area`.
fn centred(area: Rect, width: usize, height: usize) -> Rect {
    let width = u16::try_from(width)
        .unwrap_or(u16::MAX)
        .min(POPUP_WIDTH)
        .min(area.width);
    let height = u16::try_from(height).unwrap_or(u16::MAX).min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

// --- the keys help (spec 0008) ---------------------------------------------------------

/// The help's share of the page area, and its smallest size.
const HELP_PERCENT: u16 = 80;
const HELP_MIN: (u16, u16) = (40, 10);
/// The help's footer without a filter.
const HELP_FOOTER: &str = "/ filter · enter run · esc close";

/// Draws the keys help, if open, over everything else: centred on the page
/// area (the inside of the frame when there is none), 80 % of it, at least
/// 40 × 10, clipped to `screen`.
/// Where the keys help is drawn, when it is open.
pub(super) fn help_rect(state: &State, page: Option<Rect>, screen: Rect) -> Option<Rect> {
    state.help.as_ref()?;
    let page = page.unwrap_or_else(|| Block::bordered().inner(screen));
    let size = |side: u16, min: u16, room: u16| {
        (u32::from(side) * u32::from(HELP_PERCENT) / 100)
            .max(u32::from(min))
            .min(u32::from(room)) as u16
    };
    let width = size(page.width, HELP_MIN.0, screen.width);
    let height = size(page.height, HELP_MIN.1, screen.height);
    // Centred on the page, moved back inside the screen.
    let place = |start: u16, len: u16, want: u16, screen_start: u16, screen_len: u16| {
        let centre = i32::from(start) + i32::from(len) / 2;
        let lo = i32::from(screen_start);
        let hi = i32::from(screen_start) + i32::from(screen_len) - i32::from(want);
        (centre - i32::from(want) / 2).clamp(lo, hi.max(lo)) as u16
    };
    let rect = Rect {
        x: place(page.x, page.width, width, screen.x, screen.width),
        y: place(page.y, page.height, height, screen.y, screen.height),
        width,
        height,
    };
    Some(rect)
}

pub(super) fn render_help(state: &State, frame: &mut Frame, page: Option<Rect>, screen: Rect) {
    let (Some(open), Some(rect)) = (state.help.as_ref(), help_rect(state, page, screen)) else {
        return;
    };
    let look = state.theme();
    let block = Block::bordered()
        .border_style(of(look, Component::Border))
        .title(Line::styled(
            fit("Keys", usize::from(rect.width).saturating_sub(2)),
            of(look, Component::BlockTitle).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    clear(frame, rect, look);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = usize::from(inner.width);
    let footer = if open.typing || !open.filter.is_empty() {
        let cursor = if open.typing { SEARCH_CURSOR } else { "" };
        let keys = if open.typing {
            "enter keep · esc clear"
        } else {
            "enter run · esc clear"
        };
        format!("/{}{cursor} · {keys}", open.filter)
    } else {
        HELP_FOOTER.to_owned()
    };
    let body_height = usize::from(inner.height - 1);
    let sections = tidal_player_core::ui::visible(state);
    let (lines, highlighted) = match tidal_player_core::ui::no_match(state) {
        Some(filter) => (
            vec![(
                fit(&format!(" No keys match \"{filter}\""), width),
                Style::new().add_modifier(Modifier::DIM),
            )],
            None,
        ),
        None => help_lines(look, &sections, open.cursor, width),
    };
    // The highlighted row stays in view; the top shows first.
    let offset = highlighted
        .unwrap_or(0)
        .saturating_sub(body_height.saturating_sub(1))
        .min(lines.len().saturating_sub(body_height));
    let mut shown: Vec<Line> = lines
        .into_iter()
        .skip(offset)
        .take(body_height)
        .map(|(text, style)| Line::styled(text, style))
        .collect();
    shown.resize(body_height, Line::raw(""));
    shown.push(Line::styled(
        fit(&format!(" {footer}"), width),
        Style::new().add_modifier(Modifier::DIM),
    ));
    frame.render_widget(Paragraph::new(shown), inner);
}

/// The help's lines (section headings and rows) for `width` columns, and
/// the index of the highlighted row's line. The key column is as wide as
/// the widest keys; the help text is cut to what is left.
fn help_lines(
    look: &Theme,
    sections: &[HelpSection],
    cursor: usize,
    width: usize,
) -> (Vec<(String, Style)>, Option<usize>) {
    let keys_width = sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(|row| text_width(&row.keys))
        .max()
        .unwrap_or(0);
    let at = tidal_player_core::ui::locate(sections, cursor);
    let mut lines = Vec::new();
    let mut highlighted = None;
    for (s, section) in sections.iter().enumerate() {
        lines.push((
            fit(&format!(" {}", section.title), width),
            of(look, Component::TableHeader),
        ));
        for (r, row) in section.rows.iter().enumerate() {
            let keys = format!("   {}  ", pad(&row.keys, keys_width));
            let room = width.saturating_sub(text_width(&keys));
            let text = fit(&format!("{keys}{}", fit(&row.text, room)), width);
            let mut style = Style::new();
            if row.dim {
                style = style.add_modifier(Modifier::DIM);
            }
            if at == Some((s, r)) {
                style = style.patch(of(look, Component::Selection));
                highlighted = Some(lines.len());
            }
            lines.push((pad(&text, width), style));
        }
    }
    (lines, highlighted)
}

// --- text ------------------------------------------------------------------------------

/// `text` broken into lines of at most `width` columns, at spaces where it
/// can (a longer word is cut).
fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let mut word = word.to_owned();
        loop {
            let gap = usize::from(!current.is_empty());
            if text_width(&current) + gap + text_width(&word) <= width {
                if gap == 1 {
                    current.push(' ');
                }
                current.push_str(&word);
                break;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                continue;
            }
            // A word wider than the line: cut it.
            let mut head = String::new();
            let mut used = 0;
            let mut rest = String::new();
            for c in word.chars() {
                let w = text_width(c.encode_utf8(&mut [0; 4]));
                if rest.is_empty() && used + w <= width {
                    head.push(c);
                    used += w;
                } else {
                    rest.push(c);
                }
            }
            if head.is_empty() {
                // A single character wider than the line.
                break;
            }
            lines.push(head);
            word = rest;
            if word.is_empty() {
                break;
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

// --- the key-sequence hint (spec 0013) -------------------------------------------

/// The widest a hint column gets.
const HINT_COLUMN: usize = 32;
/// Spaces between hint columns.
const HINT_GAP: usize = 3;

/// The hint box laid out in a page area (spec 0013 "Where and how it is
/// drawn").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HintBox {
    /// The box, borders included: docked at the bottom of the page area.
    pub rect: Rect,
    /// The title on the top border (`g …`).
    pub title: String,
    /// Every column's width.
    pub width: usize,
    /// The cells, row by row (filled column by column): the text, already
    /// cut to the column, and whether it is dim.
    pub rows: Vec<Vec<(String, bool)>>,
}

/// Lays `hints` out in the page area `area`; `None` when the area is too
/// small for one.
pub(super) fn hint_layout(hints: &Hints, area: Rect) -> Option<HintBox> {
    if area.height < 3 || area.width < 12 || hints.entries.is_empty() {
        return None;
    }
    // At most the page area less its title row, borders included.
    let room = usize::from(area.height - 1).saturating_sub(2);
    if room == 0 {
        return None;
    }
    let inner = usize::from(area.width - 2);
    let texts: Vec<(String, bool)> = hints
        .entries
        .iter()
        .map(|entry| {
            let text = if entry.more > 0 {
                format!("{}  +{}", entry.key, entry.more)
            } else {
                format!("{}  {}", entry.key, entry.text)
            };
            (text, entry.dim)
        })
        .collect();
    let widest = texts.iter().map(|(t, _)| text_width(t)).max().unwrap_or(0);
    let width = widest.min(HINT_COLUMN).min(inner);
    let columns = ((inner + HINT_GAP) / (width + HINT_GAP)).max(1);
    let count = texts.len();
    let rows = count.div_ceil(columns).min(room);
    let capacity = rows * columns;
    // What does not fit gives its place to `… +N more` in the last cell.
    let mut cells: Vec<(String, bool)> = if count > capacity {
        let shown = capacity - 1;
        let mut cells = texts[..shown].to_vec();
        cells.push((format!("… +{} more", count - shown), false));
        cells
    } else {
        texts
    };
    for cell in &mut cells {
        cell.0 = fit(&cell.0, width);
    }
    // Column by column: cell `i` is in column `i / rows`, row `i % rows`.
    let mut grid: Vec<Vec<(String, bool)>> = vec![Vec::new(); rows];
    for (i, cell) in cells.into_iter().enumerate() {
        grid[i % rows].push(cell);
    }
    let height = u16::try_from(rows + 2).unwrap_or(area.height);
    Some(HintBox {
        rect: Rect {
            y: area.bottom() - height,
            height,
            ..area
        },
        title: fit(&format!("{} …", hints.prefix), inner),
        width,
        rows: grid,
    })
}

/// Draws the hint for the pending keys, if the state has one and the page
/// area has room.
pub(super) fn render_hint(state: &State, frame: &mut Frame, page: Option<Rect>) {
    let (Some(hints), Some(page)) = (tidal_player_core::ui::hints(state), page) else {
        return;
    };
    let Some(hint) = hint_layout(&hints, page) else {
        return;
    };
    let look = state.theme();
    let block = Block::bordered()
        .border_style(of(look, Component::Border))
        .title(Line::styled(
            hint.title.clone(),
            of(look, Component::BlockTitle).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(hint.rect);
    clear(frame, hint.rect, look);
    frame.render_widget(block, hint.rect);
    let dim = Style::new().add_modifier(Modifier::DIM);
    let lines: Vec<Line> = hint
        .rows
        .iter()
        .map(|cells| {
            let mut spans = Vec::new();
            for (i, (text, is_dim)) in cells.iter().enumerate() {
                if i > 0 {
                    spans.push(Span::raw(" ".repeat(HINT_GAP)));
                }
                let style = if *is_dim { dim } else { Style::new() };
                spans.push(Span::styled(pad(text, hint.width), style));
            }
            Line::from(spans)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
