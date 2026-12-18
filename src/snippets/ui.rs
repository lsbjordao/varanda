use super::{
    binding::{Check, Pane, INVALID},
    clipboard,
    document::{
        Document, Line, Span,
        Style::{self, *},
    },
    layout::{one, short, width, Action, Layout},
    state::{Content, State},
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
use std::io::{self, Write};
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
    buf: Vec<u8>,
    hits: Vec<(usize, usize, usize, Action)>,
    color: bool,
    rich: bool,
}
impl Screen {
    fn put(&mut self, x: usize, y: usize, line: &Line, max: usize) {
        let mut left = max;
        let _ = queue!(self.buf, MoveTo(x as u16, y as u16));
        for Span(s, style) in line {
            let part = short(s, left);
            if let Link(i) = style {
                let start = x + max - left;
                self.hits
                    .push((start, start + width(&part), y, Action::Open(*i as usize)));
            }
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
            let _ = queue!(self.buf, Print(format!("\x1b[0;{code}m{part}\x1b[0m")));
            left = left.saturating_sub(width(&part));
            if left == 0 || part.len() < s.len() {
                break;
            }
        }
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
    message: Option<std::string::String>,
    tab: usize,
    block: usize,
    url: usize,
    offset: [usize; 3],
    layout: Layout,
    size: (usize, usize),
    page: usize,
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
        let content = std::mem::replace(&mut state.content, Content::Blocks(vec![]));
        let message = match &content {
            Content::Message(m) => Some(m.clone()),
            _ => None,
        };
        let doc = Document::new(content);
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
            message,
            tab,
            block: 0,
            url: 0,
            offset: [0; 3],
            layout: Layout::default(),
            size: (0, 0),
            page: 1,
            feedback,
            updated: false,
            all: false,
            jump: false,
        }
    }
    fn select(&mut self, tab: usize, index: usize) {
        if tab != 1 && self.doc.source.is_none() {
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
        if tab == 1 && self.tab != 1 && self.all {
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
    fn scroll(&mut self, delta: isize) {
        let max = self.layout.len().saturating_sub(self.page);
        let y = self.offset[self.tab].saturating_add_signed(delta).min(max);
        self.offset[self.tab] = y;
        if self.listing() {
            if let Some(i) = self
                .layout
                .rows
                .iter()
                .skip(y)
                .take(self.page)
                .find_map(|r| r.code)
            {
                self.block = i;
            }
        }
    }
    fn draw(&mut self, w: usize, h: usize) -> Screen {
        let mut screen = Screen {
            rich: std::env::var("COLORTERM")
                .is_ok_and(|s| matches!(s.as_str(), "truecolor" | "24bit")),
            color: std::env::var_os("NO_COLOR").is_none(),
            ..Screen::default()
        };
        let _ = queue!(screen.buf, Clear(ClearType::All));
        if w < 30 || h < 10 {
            screen.put(0, 0, &one("Resize · Esc closes", Strong), w);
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
        screen.put(1, 0, &one(&self.title, Strong), w - 6 - width(&position));
        screen.put(
            w - 5 - width(&position),
            0,
            &one(&position, Head),
            width(&position),
        );
        screen.button(w - 4, 0, " × ", Action::Close, false);
        let mut x = 1;
        for (i, text) in [" Rendered ", " Snippets ", " Raw "].iter().enumerate() {
            if self.doc.source.is_none() && i != 1 {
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
        if self.tab == 1 && count > 1 {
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
        let cw = if self.tab == 0 {
            middle.min(100)
        } else {
            middle
        };
        let x0 = if middle > cw + 1 { 2 } else { 1 };
        if self.size != (w, h) {
            // A resize keeps the end of the response in view: rows rewrap,
            // so the old offset would stop short of the last block.
            let end = self.size != (0, 0)
                && self.layout.len() > 0
                && self.offset[self.tab] + old_page >= self.layout.len();
            self.size = (w, h);
            self.layout = if self.message.is_some() {
                Layout::default()
            } else {
                Layout::build(&self.doc, self.tab, self.block, cw, self.all)
            };
            if end {
                self.offset[self.tab] = usize::MAX;
            }
        }
        if std::mem::take(&mut self.jump) {
            self.offset[1] = self.layout.headers.get(self.block).copied().unwrap_or(0);
        }
        if let Some(msg) = &self.message {
            for (i, line) in super::layout::wrap(&one(msg, Plain), middle)
                .iter()
                .take(self.page)
                .enumerate()
            {
                screen.put(1, y + i, line, middle);
            }
        }
        let start = self.offset[self.tab].min(self.layout.len().saturating_sub(self.page));
        self.offset[self.tab] = start;
        for (i, row) in self
            .layout
            .visible(&self.doc, start, self.page, cw)
            .iter()
            .enumerate()
        {
            if let Some(n) = row.code {
                screen.hits.push((x0, x0 + cw, y + i, Action::Select(n)));
            }
            screen.put(x0, y + i, &row.line, cw);
            if let Some(Action::Url(u)) = row.button {
                // The footnote URL opens too; its Copy URL button stays on top.
                screen.hits.push((x0, x0 + cw, y + i, Action::Open(u)));
            }
            if let Some(action) = row.button {
                let label = self.label(
                    action,
                    if matches!(action, Action::Url(_)) {
                        " Copy URL "
                    } else {
                        " Copy "
                    },
                );
                screen.button(
                    x0 + cw - width(label),
                    y + i,
                    label,
                    action,
                    action == Action::Block(self.block),
                );
            }
        }
        let feedback = self
            .feedback
            .map(|f| f.1)
            .or(self.doc.warning)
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
            1 if self.doc.blocks.len() > 1 => "← → Block · c Copy · a All",
            1 => "← → Block · c Copy",
            _ => "m Copy Markdown",
        };
        screen.put(11, h - 2, &one(help, Dim), w - 12);
        let keys = if w < 46 {
            "Esc Close · Tab · ↑↓ · r"
        } else {
            "Esc Close · Tab · ↑↓ · PgUp/Dn · r Refresh"
        };
        screen.put(1, h - 1, &one(keys, Dim), middle);
        screen
    }
    fn event(&mut self, e: Event, screen: &Screen) -> Option<Action> {
        match e {
            Event::Mouse(m) => match m.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    return screen.hit(m.column.into(), m.row.into())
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
                    Tab | BackTab if self.doc.source.is_some() => {
                        let mut tab = (self.tab + if k.code == Tab { 1 } else { 2 }) % 3;
                        if self.doc.warning.is_some() && tab == 0 {
                            tab = if k.code == Tab { 1 } else { 2 };
                        }
                        return Some(Action::Tab(tab));
                    }
                    Char('m') if self.tab != 1 => return Some(Action::Markdown),
                    Char('a') if self.tab == 1 && n > 1 => return Some(Action::All),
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
                self.jump = self.all;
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
                let url = &self.doc.urls[i];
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
fn show(pane: Pane, full: bool) -> io::Result<()> {
    let (mut state, mut version) = match snapshot(&pane) {
        Ok(s) => s,
        Err(e) => return error(e),
    };
    let mut viewer = Viewer::new(&pane, &mut state, full);
    loop {
        let (w, h) = terminal::size()?;
        let screen = viewer.draw(w.into(), h.into());
        let mut stdout = io::stdout().lock();
        stdout.write_all(&screen.buf)?;
        stdout.flush()?;
        drop(stdout);
        // Only a visible popup checks for revocation while idle. No tmux
        // subprocess or Markdown parse is needed to check an unchanged file.
        let action = loop {
            let input = event::poll(std::time::Duration::from_secs(1))?;
            if input {
                break viewer.event(event::read()?, &screen);
            }
            if state.expired(store::now())
                || !state.agent.live()
                || Store::open(false).and_then(|s| s.version(&pane)) != Ok(version)
            {
                break None;
            }
        };
        if action == Some(Action::Close) {
            return Ok(());
        }
        let copying = matches!(
            action,
            Some(Action::Block(_) | Action::Url(_) | Action::Open(_) | Action::Markdown)
        );
        if copying && !Pane::resolve(&pane.id).is_ok_and(|p| p.key == pane.key) {
            drop(viewer);
            return error(INVALID);
        }
        let current = Store::open(false).and_then(|s| s.version(&pane));
        if copying
            || action == Some(Action::Refresh)
            || current != Ok(version)
            || state.expired(store::now())
            || !state.agent.live()
        {
            let Ok((mut s, v)) = snapshot(&pane) else {
                drop(viewer);
                return error("Access revoked or agent ended.");
            };
            if !identity(&state, &s) || state.expired(store::now()) {
                drop(viewer);
                return error("Expired or session changed. Reopen Reader.");
            }
            version = v;
            if action == Some(Action::Refresh) {
                let (tab, all) = (viewer.tab, viewer.all);
                viewer = Viewer::new(&pane, &mut s, tab != 1);
                viewer.all = all;
                if tab == 2 {
                    viewer.select(2, 0);
                }
                state = s;
                continue;
            }
            viewer.updated = state.revision != s.revision;
        }
        if let Some(a) = action {
            viewer.act(a);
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
