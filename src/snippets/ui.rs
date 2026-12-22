pub(crate) mod desktop;
use super::{
    binding::{Check, Pane, INVALID},
    clipboard,
    document::{
        Document, Line, Span,
        Style::{self, *},
    },
    layout::{one, short, width, Action, Layout},
    state::{State, Turn},
    store::{self, Store},
};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind,
    },
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
pub use desktop::open;
use std::{
    collections::BTreeMap,
    io::{self, Write},
};
struct Terminal;
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            DisableBracketedPaste,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}
fn ansi(style: Style, rich: bool) -> &'static str {
    if rich {
        return match style {
            Selected => "1;38;2;18;36;49;48;2;135;222;193",
            Title | Head => "1;38;2;135;222;193",
            Sub => "1;38;2;152;198;247",
            Em => "3",
            Inline => "38;2;242;204;143;48;2;37;52;68",
            Dim => "38;2;112;134;153",
            Link(_) => "4;38;2;152;198;247",
            Code => "38;2;220;231;237;48;2;25;37;50",
            Keyword => "1;38;2;135;222;193;48;2;25;37;50",
            Style::Literal => "38;2;242;204;143;48;2;25;37;50",
            Number => "38;2;152;198;247;48;2;25;37;50",
            Comment => "38;2;153;176;198;48;2;25;37;50",
            _ => ansi(style, false),
        };
    }
    match style {
        Selected => "1;30;106",
        Title | Head => "1;96",
        Sub => "1;94",
        Strong => "1",
        Em => "3",
        Inline => "33",
        Link(_) => "4;94",
        Dim => "90",
        Keyword => "1;95;44",
        Style::Literal => "93;44",
        Number => "96;44",
        Comment => "97;44",
        Code => "97;44",
        Plain => "0",
    }
}
#[derive(Default)]
struct Screen {
    spans: Vec<(usize, usize, Span)>,
    hits: Vec<(usize, usize, usize, Action)>,
    turns: Vec<(usize, usize)>,
    color: bool,
    rich: bool,
}
impl Screen {
    fn put(&mut self, x: usize, y: usize, line: &Line, max: usize) {
        let mut left = max;
        for Span(s, style) in line {
            let part = short(s, left);
            let start = x + max - left;
            let cells = width(&part);
            let clipped = part.len() < s.len();
            if let Link(i) = style {
                self.hits
                    .push((start, start + cells, y, Action::Open(*i as usize)));
            }
            self.spans.push((start, y, Span(part, *style)));
            left = left.saturating_sub(cells);
            if left == 0 || clipped {
                break;
            }
        }
    }
    fn terminal(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        let _ = queue!(buf, Clear(ClearType::All));
        for (x, y, Span(part, style)) in &self.spans {
            let _ = queue!(buf, MoveTo(*x as u16, *y as u16));
            let code = if self.color {
                ansi(*style, self.rich)
            } else {
                match style {
                    Selected => "7;1",
                    Title => "1",
                    Head | Sub | Keyword | Strong => "1",
                    Link(_) | Em | Inline => "4",
                    _ => "0",
                }
            };
            let _ = queue!(buf, Print(format!("\x1b[0;{code}m{part}\x1b[0m")));
        }
        buf
    }
    fn button(&mut self, x: usize, y: usize, text: &str, action: Action, selected: bool) {
        let len = width(text);
        self.put(
            x,
            y,
            &one(text, if selected { Selected } else { Head }),
            len,
        );
        self.hits.push((x, x + len, y, action));
    }
    fn hit(&self, x: usize, y: usize) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|&&(a, b, r, _)| r == y && (a..b).contains(&x))
            .map(|v| v.3)
    }
}

struct Viewer {
    doc: Document,
    title: std::string::String,
    turns: Vec<Turn>,
    index: usize,
    full: bool,
    tab: usize,
    block: usize,
    url: usize,
    offset: [usize; 3],
    layout: Layout,
    previews: BTreeMap<usize, (Document, Layout)>,
    size: (usize, usize),
    page: usize,
    first_visible: usize,
    at_bottom: bool,
    feedback: Option<(Action, &'static str)>,
    updated: bool,
    // Snippets lists every block at once instead of one at a time.
    all: bool,
    jump: bool,
}
impl Viewer {
    fn new(pane: &Pane, state: &mut State, full: bool) -> Self {
        let time = state.received % 86400;
        let mut title = format!("{} · {}", state.provider.name(), pane.label);
        if state.received > 0 {
            title.push_str(&format!(
                " · {:02}:{:02} UTC",
                time / 3600,
                time % 3600 / 60
            ));
        }
        let mut turns = std::mem::take(&mut state.previous);
        let index = turns.len();
        turns.push(std::mem::take(&mut state.current));
        let doc = Document::new(turns[index].content.clone());
        let tab = if full && state.full {
            if doc.warning.is_some() {
                2
            } else {
                0
            }
        } else {
            1
        };
        let feedback = if full && !state.full {
            Some((Action::Refresh, "Enable with varanda reader launch"))
        } else {
            None
        };
        Self {
            doc,
            title,
            turns,
            index,
            full: state.full,
            tab,
            block: 0,
            url: 0,
            offset: [0; 3],
            layout: Layout::default(),
            previews: BTreeMap::new(),
            size: (0, 0),
            page: 1,
            first_visible: index,
            at_bottom: false,
            feedback,
            updated: false,
            all: index > 0,
            jump: false,
        }
    }
    fn focus(&mut self, index: usize) {
        if self.index != index {
            self.index = index;
            self.doc = self
                .previews
                .remove(&index)
                .map(|p| p.0)
                .unwrap_or_else(|| Document::new(self.turns[index].content.clone()));
            if self.tab == 0 && self.doc.warning.is_some() {
                self.tab = 2;
            }
        }
        self.offset = [0; 3];
        self.block = 0;
        self.url = 0;
        self.jump = false;
        self.size = (0, 0);
        self.feedback = None;
    }
    fn select(&mut self, tab: usize, index: usize) {
        if tab != 1 && !self.full {
            return;
        }
        if self.block != index && !self.all {
            self.offset[1] = 0;
        }
        let tab = if tab == 0 && self.doc.warning.is_some() {
            2
        } else {
            tab
        };
        // Only a single Snippets view depends on the block. Rebuilding a
        // long All or Rendered list on every selection would lag.
        let same = tab == self.tab && (tab != 1 || self.all);
        // Rendered scrolling may have moved the selection: show it in All.
        if tab == 1 && self.tab != 1 && self.all && self.block > 0 {
            self.jump = true;
        }
        self.block = index;
        self.tab = tab;
        if !same {
            self.size = (0, 0);
        }
        self.feedback = None;
    }
    fn label(&self, action: Action, normal: &'static str) -> &'static str {
        if self.feedback == Some((action, "Copied")) {
            " Copied "
        } else {
            normal
        }
    }
    fn listing(&self) -> bool {
        self.tab == 0 || (self.tab == 1 && self.all)
    }
    fn continuous(&self) -> bool {
        self.tab != 1 || self.all
    }
    fn max_offset(&self) -> usize {
        if self.continuous() && self.index + 1 < self.turns.len() {
            self.layout.len().saturating_sub(1)
        } else {
            self.layout.len().saturating_sub(self.page)
        }
    }
    fn scroll(&mut self, delta: isize) {
        let start = self.offset[self.tab];
        if self.continuous() {
            if delta == isize::MIN {
                self.focus(0);
                return;
            }
            if delta == isize::MAX {
                self.focus(self.turns.len() - 1);
                self.offset[self.tab] = usize::MAX;
                return;
            }
            if delta < 0 && delta.unsigned_abs() > start && self.index > 0 {
                if self.first_visible < self.index {
                    self.focus(self.index - 1);
                    return;
                }
                let size = self.size;
                self.focus(self.index - 1);
                self.build(size.0);
                self.size = size;
                self.offset[self.tab] = self
                    .layout
                    .len()
                    .saturating_sub(delta.unsigned_abs() - start);
                self.follow_block();
                return;
            }
            if delta > 0
                && (self.at_bottom || start + delta as usize >= self.layout.len())
                && self.index + 1 < self.turns.len()
            {
                self.focus(self.index + 1);
                return;
            }
        }
        self.offset[self.tab] = start.saturating_add_signed(delta).min(self.max_offset());
        self.follow_block();
    }
    fn follow_block(&mut self) {
        if self.listing() {
            if let Some(i) = self.layout.first_block(self.offset[self.tab], self.page) {
                self.block = i;
            }
        }
    }
    fn column(&self, w: usize) -> usize {
        if self.tab == 0 {
            (w - 2).min(100)
        } else {
            w - 2
        }
    }
    fn build(&mut self, w: usize) {
        self.previews.clear();
        self.layout = Layout::turn(
            &self.doc,
            &self.turns[self.index],
            self.tab,
            self.block,
            self.column(w),
            self.all,
        );
    }
    fn draw(&mut self, w: usize, h: usize, desktop: bool) -> Screen {
        let mut screen = Screen {
            rich: std::env::var("COLORTERM")
                .is_ok_and(|s| matches!(s.as_str(), "truecolor" | "24bit")),
            color: std::env::var_os("NO_COLOR").is_none(),
            ..Screen::default()
        };
        if w < 30 || h < 10 {
            screen.put(
                0,
                0,
                &one(
                    if desktop {
                        "Resize window"
                    } else {
                        "Resize · Esc closes"
                    },
                    Strong,
                ),
                w,
            );
            self.size = (0, 0);
            return screen;
        }
        let w = w.min(300);
        let count = self.doc.blocks.len();
        let middle = w - 2;
        let position = if count == 0 {
            std::string::String::new()
        } else {
            format!(" {}/{}", self.block + 1, count)
        };
        let mut left = 1;
        if self.turns.len() > 1 {
            let label = format!(
                " Turn {}/{} ",
                self.turns[self.index].number,
                self.turns.last().unwrap().number
            );
            screen.button(
                left,
                0,
                "‹",
                Action::Turn(self.index.saturating_sub(1)),
                false,
            );
            screen.put(left + 1, 0, &one(&label, Strong), width(&label));
            left += width(&label) + 1;
            screen.button(
                left,
                0,
                "›",
                Action::Turn((self.index + 1).min(self.turns.len() - 1)),
                false,
            );
            left += 2;
        }
        screen.put(
            left,
            0,
            &one(&self.title, Strong),
            (w - 5 - width(&position)).saturating_sub(left),
        );
        screen.put(
            w - 5 - width(&position),
            0,
            &one(&position, Head),
            width(&position),
        );
        if !desktop {
            screen.button(w - 4, 0, " × ", Action::Close, false);
        }
        let mut x = 1;
        for (i, text) in [" Rendered ", " Snippets ", " Raw "].iter().enumerate() {
            if !self.full && i != 1 {
                continue;
            }
            screen.button(x, 1, text, Action::Tab(i), self.tab == i);
            x += width(text) + 1;
        }
        let mut y = 2;
        if self.doc.source.is_some() && self.tab != 1 {
            let label = self.label(Action::Markdown, " Copy Markdown ");
            let (x, row) = if w > 46 {
                (w - width(label) - 1, 1)
            } else {
                y += 1;
                (1, 2)
            };
            screen.button(x, row, label, Action::Markdown, false);
        }
        if self.tab == 1 && (count > 1 || self.turns.len() > 1) {
            let (x, row) = if w > 46 {
                (w - 6, 1)
            } else {
                y += 1;
                (1, 2)
            };
            screen.button(x, row, " All ", Action::All, self.all);
        }
        if self.tab == 1 && count > 1 && !self.all {
            let visible = count.min(if h >= 15 && w >= 48 { 3 } else { 1 });
            let start = self.block.saturating_sub(1).min(count - visible);
            let start = if visible == 1 { self.block } else { start };
            for i in start..start + visible {
                let block = &self.doc.blocks[i];
                let sample = block
                    .body
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim();
                let text = short(
                    &format!(
                        " {}  {}  {}",
                        i + 1,
                        block.language,
                        short(&sample.replace('\t', "    "), middle)
                    ),
                    if visible == 1 { middle - 6 } else { middle },
                );
                screen.button(1, y, &text, Action::Select(i), i == self.block);
                y += 1;
            }
            if visible == 1 {
                screen.button(
                    w - 7,
                    y - 1,
                    " ‹ ",
                    Action::Select((self.block + count - 1) % count),
                    false,
                );
                screen.button(
                    w - 4,
                    y - 1,
                    " › ",
                    Action::Select((self.block + 1) % count),
                    false,
                );
            }
        }
        let old_page = self.page;
        self.page = h - y - 3;
        // Rendered reads as a column: long lines tire the eye, and Copy
        // buttons stay next to their block instead of across the screen.
        let cw = self.column(w);
        let x0 = if middle > cw + 1 { 2 } else { 1 };
        if self.size != (w, h) {
            // A resize keeps the end of the response in view: rows rewrap,
            // so the old offset would stop short of the last block.
            let end = self.size != (0, 0)
                && self.index + 1 == self.turns.len()
                && self.layout.len() > 0
                && self.offset[self.tab] + old_page >= self.layout.len();
            self.size = (w, h);
            self.build(w);
            if end {
                self.offset[self.tab] = usize::MAX;
            }
        }
        if std::mem::take(&mut self.jump) {
            self.offset[1] = self.layout.headers.get(self.block).copied().unwrap_or(0);
        }
        let end = self.offset[self.tab] == usize::MAX;
        self.offset[self.tab] = self.offset[self.tab].min(self.max_offset());
        if end {
            self.follow_block();
        }
        // Lay out only turns that intersect the viewport. Block and link
        // indices are local to each answer, even when several share a screen.
        let bottom = y + self.page;
        let mut first = self.index;
        let mut last = self.index;
        let preview = |index: usize| {
            let turn = &self.turns[index];
            let doc = Document::new(turn.content.clone());
            let tab = if self.tab == 0 && doc.warning.is_some() {
                2
            } else {
                self.tab
            };
            let layout = Layout::turn(&doc, turn, tab, 0, cw, self.all);
            (doc, layout)
        };
        // If the latest turn is short, fill the space above it with complete
        // turns. Keyboard copy still belongs to the highlighted turn.
        if self.continuous() && self.offset[self.tab] == 0 {
            let mut room = self.page.saturating_sub(self.layout.len());
            for i in self.index + 1..self.turns.len() {
                if room == 0 {
                    break;
                }
                let next = self.previews.entry(i).or_insert_with(|| preview(i));
                room = room.saturating_sub(next.1.len());
            }
            while first > 0 && room > 1 {
                let prev = self
                    .previews
                    .entry(first - 1)
                    .or_insert_with(|| preview(first - 1));
                if prev.1.len() > room {
                    break;
                }
                room -= prev.1.len();
                first -= 1;
            }
        }
        self.first_visible = first;
        self.at_bottom = false;
        for index in first..self.turns.len() {
            if y >= bottom || (index != self.index && !self.continuous()) {
                break;
            }
            last = index;
            let turn = &self.turns[index];
            let (doc, layout, start) = if index == self.index {
                (&self.doc, &self.layout, self.offset[self.tab])
            } else {
                let (doc, layout) = self.previews.entry(index).or_insert_with(|| preview(index));
                (&*doc, &*layout, 0)
            };
            self.at_bottom = index + 1 == self.turns.len() && layout.len() - start <= bottom - y;
            screen.turns.push((y, index));
            let top = y;
            for row in layout.visible(doc, turn, start, bottom - y, cw).iter() {
                if let Some(n) = row.code {
                    screen.hits.push((x0, x0 + cw, y, Action::Select(n)));
                }
                screen.put(x0, y, &row.line, cw);
                if y == top && start == 0 && index == self.index && self.turns.len() > 1 {
                    let heading = format!(" Turn {} ", turn.number);
                    screen.put(x0 + 2, y, &one(&heading, Selected), width(&heading));
                }
                if let Some(Action::Url(u)) = row.button {
                    // The footnote URL opens too; its Copy URL button stays on top.
                    screen.hits.push((x0, x0 + cw, y, Action::Open(u)));
                }
                if let Some(action) = row.button {
                    let normal = if matches!(action, Action::Url(_)) {
                        " Copy URL "
                    } else {
                        " Copy "
                    };
                    let label = if index == self.index && self.feedback == Some((action, "Copied"))
                    {
                        " Copied "
                    } else {
                        normal
                    };
                    screen.button(
                        x0 + cw - width(label),
                        y,
                        label,
                        action,
                        index == self.index && action == Action::Block(self.block),
                    );
                }

                y += 1;
            }
        }
        self.previews
            .retain(|idx, _| (first.saturating_sub(1)..=last).contains(idx));
        let feedback = self
            .feedback
            .map(|f| f.1)
            .or(self.doc.warning)
            .or_else(|| (self.turns[0].number > 1).then_some("Earlier turns omitted · size limit"))
            .unwrap_or("");
        let status = if self.updated && matches!(self.feedback,Some((_,msg)) if msg!="Copied") {
            feedback
        } else if self.updated {
            "New response available"
        } else {
            feedback
        };
        screen.put(1, h - 3, &one(status, Strong), w - 2);
        screen.button(1, h - 2, " Refresh ", Action::Refresh, self.updated);
        let help = match self.tab {
            0 if w < 55 => "c Code · m MD · y URL · o Open",
            0 => "Click link opens · c Copy · m Markdown · u URL · y Copy · o Open",
            1 if self.doc.blocks.len() > 1 || self.turns.len() > 1 => "← → Block · c Copy · a All",
            1 => "← → Block · c Copy",
            _ => "m Copy Markdown",
        };
        screen.put(11, h - 2, &one(help, Dim), w - 12);
        let keys = if desktop && self.turns.len() > 1 {
            "Tab · ↑↓ · [ ] Turn · Home/End · r Refresh"
        } else if desktop {
            "Tab · ↑↓ · PgUp/Dn · r Refresh"
        } else if self.turns.len() > 1 && w < 55 {
            "Esc · Tab · ↑↓ · [ ] Turn"
        } else if self.turns.len() > 1 {
            "Esc Close · Tab · ↑↓ · [ ] Turn · Home/End · r Refresh"
        } else if w < 46 {
            "Esc Close · Tab · ↑↓ · r"
        } else {
            "Esc Close · Tab · ↑↓ · PgUp/Dn · r Refresh"
        };
        screen.put(1, h - 1, &one(keys, Dim), middle);
        screen
    }
    fn event(&mut self, e: Event, screen: &Screen) -> Option<Action> {
        match e {
            Event::Mouse(m) if self.size != (0, 0) => match m.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    let y = usize::from(m.row);
                    let hit = screen.hit(m.column.into(), y);
                    if y < self.size.1.saturating_sub(3) {
                        if let Some(&(_, index)) =
                            screen.turns.iter().rev().find(|&&(row, _)| row <= y)
                        {
                            if index != self.index {
                                self.focus(index);
                            }
                        }
                    }
                    return hit;
                }
                MouseEventKind::ScrollDown => self.scroll(3),
                MouseEventKind::ScrollUp => self.scroll(-3),
                _ => {}
            },
            Event::Key(k)
                if k.kind != KeyEventKind::Release
                    && !k
                        .modifiers
                        .intersects(event::KeyModifiers::CONTROL | event::KeyModifiers::ALT) =>
            {
                use KeyCode::*;
                let n = self.doc.blocks.len();
                match k.code {
                    Esc => return Some(Action::Close),
                    Char('r') => return Some(Action::Refresh),
                    _ if self.size == (0, 0) => {}
                    Char('[') if self.index > 0 => return Some(Action::Turn(self.index - 1)),
                    Char(']') if self.index + 1 < self.turns.len() => {
                        return Some(Action::Turn(self.index + 1))
                    }
                    Tab | BackTab if self.full => {
                        let mut tab = (self.tab + if k.code == Tab { 1 } else { 2 }) % 3;
                        if self.doc.warning.is_some() && tab == 0 {
                            tab = if k.code == Tab { 1 } else { 2 };
                        }
                        return Some(Action::Tab(tab));
                    }
                    Char('m') if self.tab != 1 => return Some(Action::Markdown),
                    Char('a') if self.tab == 1 && (n > 1 || self.turns.len() > 1) => {
                        return Some(Action::All)
                    }
                    Char('c') | Enter if self.tab == 2 => return Some(Action::Markdown),
                    Char('c') | Enter if n > 0 => return Some(Action::Block(self.block)),
                    Char('y') if self.tab == 0 && !self.doc.urls.is_empty() => {
                        return Some(Action::Url(self.url))
                    }
                    Char('o') if self.tab == 0 && !self.doc.urls.is_empty() => {
                        return Some(Action::Open(self.url))
                    }
                    Char('u') if self.tab == 0 && !self.layout.links.is_empty() => {
                        self.url = self
                            .layout
                            .links
                            .iter()
                            .position(|&p| p > self.offset[0])
                            .unwrap_or(0);
                        self.offset[0] = self.layout.links[self.url];
                    }
                    Left | Right if n > 0 && self.tab != 2 => {
                        let next = (self.block + if k.code == Left { n - 1 } else { 1 }) % n;
                        if self.listing() {
                            self.offset[self.tab] = self.layout.headers[next];
                        }
                        return Some(Action::Select(next));
                    }
                    Up => self.scroll(-1),
                    Down => self.scroll(1),
                    PageDown => self.scroll(self.page as isize),
                    PageUp => self.scroll(-(self.page as isize)),
                    Home => self.scroll(isize::MIN),
                    End => self.scroll(isize::MAX),
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }
    fn act(&mut self, action: Action) {
        let text = match action {
            Action::Turn(i) => {
                self.focus(i);
                return;
            }
            Action::Tab(i) => {
                self.select(i, self.block);
                return;
            }
            Action::Select(i) => {
                self.select(self.tab, i);
                return;
            }
            Action::All => {
                self.all = !self.all;
                self.offset[1] = 0;
                self.jump = self.all && self.block > 0;
                self.size = (0, 0);
                self.feedback = None;
                return;
            }
            Action::Block(i) => {
                self.block = i;
                self.doc.blocks.get(i).map(|b| b.body.as_str())
            }
            Action::Markdown => self.doc.source.as_deref(),
            Action::Open(i) => {
                self.url = i;
                let Some(url) = self.doc.urls.get(i) else {
                    return;
                };
                self.feedback = Some((
                    action,
                    clipboard::open(url).err().unwrap_or("Opened in browser"),
                ));
                return;
            }
            Action::Url(i) => {
                self.url = i;
                let Some(url) = self.doc.urls.get(i) else {
                    return;
                };
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    self.feedback = Some((action, "Only HTTP(S) links can be copied."));
                    return;
                }
                Some(url.as_str())
            }
            _ => None,
        };
        if let Some(text) = text {
            self.feedback = Some((action, clipboard::copy(text).err().unwrap_or("Copied")));
        }
    }
}
fn error(reason: &str) -> io::Result<()> {
    loop {
        execute!(
            io::stdout(),
            Clear(ClearType::All),
            MoveTo(0, 0),
            Print(reason),
            Print("\r\nEsc Close")
        )?;
        match event::read()? {
            Event::Key(k) if k.code == KeyCode::Esc => return Ok(()),
            Event::Mouse(m) if matches!(m.kind, MouseEventKind::Down(_)) => return Ok(()),
            _ => {}
        }
    }
}
type Version = (u64, i64, i64);
fn snapshot(pane: &Pane) -> Check<(State, Version)> {
    let store = Store::open(false)?;
    let state = store.get(pane)?;
    Ok((state, store.version(pane)?))
}
fn identity(old: &State, new: &State) -> bool {
    old.generation == new.generation
        && old.epoch == new.epoch
        && old.session == new.session
        && old.full == new.full
        && old.agent == new.agent
}
// The desktop window and terminal fallback share the same authorization
// checks, including when copying an older turn after a new reply arrives.
struct Reading {
    state: State,
    version: Version,
    viewer: Viewer,
}
impl Reading {
    fn new(pane: &Pane, full: bool) -> Check<Self> {
        let (mut state, version) = snapshot(pane)?;
        let viewer = Viewer::new(pane, &mut state, full);
        Ok(Self {
            state,
            version,
            viewer,
        })
    }
    fn changed(&self, pane: &Pane) -> bool {
        self.state.expired(store::now())
            || !self.state.agent.live()
            || Store::open(false).and_then(|s| s.version(pane)) != Ok(self.version)
    }
    fn handle(&mut self, pane: &Pane, action: Option<Action>) -> Check<()> {
        let copying = matches!(
            action,
            Some(Action::Block(_) | Action::Url(_) | Action::Open(_) | Action::Markdown)
        );
        if copying && !Pane::resolve(&pane.id).is_ok_and(|p| p.key == pane.key) {
            return Err(INVALID);
        }
        if copying || action == Some(Action::Refresh) || self.changed(pane) {
            let (mut s, v) = snapshot(pane).map_err(|_| "Access revoked or agent ended.")?;
            if !identity(&self.state, &s) || self.state.expired(store::now()) {
                return Err("Expired or session changed. Reopen Reader.");
            }
            self.version = v;
            let viewer = &mut self.viewer;
            if action == Some(Action::Refresh) {
                let (tab, all, multiple) = (viewer.tab, viewer.all, viewer.turns.len() > 1);
                *viewer = Viewer::new(pane, &mut s, tab != 1);
                if multiple || all {
                    viewer.all = all;
                }
                if tab == 2 {
                    viewer.select(2, 0);
                }
                self.state = s;
                return Ok(());
            }
            viewer.updated = self.state.revision != s.revision;
        }
        if let Some(a) = action {
            self.viewer.act(a);
        }
        Ok(())
    }
}
fn show(pane: Pane, full: bool) -> io::Result<()> {
    let mut reading = match Reading::new(&pane, full) {
        Ok(r) => r,
        Err(e) => return error(e),
    };
    loop {
        let (w, h) = terminal::size()?;
        let screen = reading.viewer.draw(w.into(), h.into(), false);
        let mut stdout = io::stdout().lock();
        stdout.write_all(&screen.terminal())?;
        stdout.flush()?;
        drop(stdout);
        let action = loop {
            if event::poll(std::time::Duration::from_secs(1))? {
                break reading.viewer.event(event::read()?, &screen);
            }
            if reading.changed(&pane) {
                break None;
            }
        };
        if action == Some(Action::Close) {
            return Ok(());
        }
        if let Err(reason) = reading.handle(&pane, action) {
            drop(reading);
            drop(screen);
            return error(reason);
        }
    }
}
pub fn run(id: &str, key: &str, full: bool) -> Check<()> {
    let pane = Pane::resolve(id)?;
    if pane.key != key {
        return Err(INVALID);
    }
    terminal::enable_raw_mode().map_err(|_| INVALID)?;
    let _term = Terminal;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        Hide,
        EnableMouseCapture,
        EnableBracketedPaste
    )
    .map_err(|_| INVALID)?;
    show(pane, full).map_err(|_| "Reader closed.")
}
