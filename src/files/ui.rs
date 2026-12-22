use super::{
    changes, create, destination, highlight,
    history::{Edit, History},
    icons::Icons,
    json,
    json_view::JsonView,
    list, markdown, outside, read, remove, rename, write, Content, Entry, Kept, Stamp, Unsaved,
};
use crate::{
    snippets::{clipboard, ui::desktop::geometry},
    Result,
};
use gtk::{gdk, gio, glib, pango, prelude::*, Orientation::*};
use std::{
    cell::{Cell, RefCell},
    collections::{hash_map::DefaultHasher, HashMap, HashSet},
    ffi::OsString,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

const NAME: u32 = 0;
const ICON: u32 = 1;
const NODE: u32 = 2;
/// Rows that carry a message instead of a file.
const NOTE: u64 = u64::MAX;

struct Loaded {
    stamp: Option<Stamp>,
    row: Option<gtk::TreeIter>,
}

struct Tab {
    path: RefCell<PathBuf>,
    page: gtk::Stack,
    title: gtk::Label,
    view: gtk::TextView,
    notice: gtk::Label,
    stamp: Cell<Option<Stamp>>,
    /// Discards highlighting computed for an older version of the file.
    version: Cell<u64>,
    language: RefCell<String>,
    latin1: Cell<bool>,
    /// Markdown files only.
    markdown: Option<Markdown>,
    /// JSON files only.
    json: Option<Rc<JsonView>>,
    /// Editor mode: the text itself, open for typing.
    source: Cell<bool>,
    /// Why the file can only be shown as source.
    refused: RefCell<Option<String>>,
    /// Discards views prepared after a newer one was requested.
    request: Cell<u64>,
    history: RefCell<History>,
    /// The buffer is being filled by Varanda, not edited by the user.
    filling: Cell<bool>,
    /// The file changed on disk while it had unsaved edits.
    conflict: Cell<bool>,
    /// The file was deleted and its text not edited since.
    orphan: Cell<bool>,
    /// Counts changes to the text, and which one the rendered view shows.
    edits: Cell<u64>,
    drawn: Cell<u64>,
    bom: Cell<bool>,
    crlf: Cell<bool>,
}

struct Markdown {
    view: gtk::TextView,
    links: RefCell<Vec<(i32, i32, String)>>,
    copies: RefCell<Vec<(i32, i32, String)>>,
    anchors: RefCell<Vec<(String, i32)>>,
    tables: Cell<bool>,
    /// Width of the last layout requested. Tables follow the window.
    columns: Cell<usize>,
    /// A heading to show once the text is ready.
    goal: RefCell<Option<String>>,
}

fn extension(path: &Path) -> String {
    let e = path.extension().unwrap_or_default();
    e.to_string_lossy().to_lowercase()
}

/// One JSON value per line.
fn is_json_lines(path: &Path) -> bool {
    ["jsonl", "ndjson"].contains(&extension(path).as_str())
}

fn is_json(path: &Path) -> bool {
    is_json_lines(path)
        || ["json", "jsonc", "geojson", "webmanifest"].contains(&extension(path).as_str())
}

fn is_markdown(path: &Path) -> bool {
    ["md", "markdown", "mdx", "qmd", "rmd"].contains(&extension(path).as_str())
}

/// Turn a buffer into `new`, leaving unchanged lines and the cursor alone.
fn update(buffer: &gtk::TextBuffer, new: &str) {
    let old = text(buffer);
    for (from, to, with) in changes(&old, new).into_iter().rev() {
        buffer.delete(
            &mut buffer.iter_at_offset(from),
            &mut buffer.iter_at_offset(to),
        );
        buffer.insert(&mut buffer.iter_at_offset(from), &with);
    }
    if old.is_empty() {
        buffer.place_cursor(&buffer.start_iter());
    }
}

/// Replace every tag. `name` identifies a style and `set` describes it once.
fn tag<T: Copy>(
    buffer: &gtk::TextBuffer,
    spans: impl Iterator<Item = (i32, i32, T)>,
    name: impl Fn(T) -> String,
    set: impl Fn(T, &gtk::TextTag),
) {
    let (start, end) = buffer.bounds();
    buffer.remove_all_tags(&start, &end);
    let table = buffer.tag_table().expect("buffers own a tag table");
    for (from, to, style) in spans {
        let name = name(style);
        let tag = table.lookup(&name).unwrap_or_else(|| {
            let tag = gtk::TextTag::new(Some(&name));
            set(style, &tag);
            table.add(&tag);
            tag
        });
        buffer.apply_tag(
            &tag,
            &buffer.iter_at_offset(from),
            &buffer.iter_at_offset(to),
        );
    }
}

fn color(tag: &gtk::TextTag, rgb: u32, italic: bool) {
    tag.set_foreground(Some(&format!("#{rgb:06x}")));
    if italic {
        tag.set_style(pango::Style::Italic);
    }
}

fn markdown_tag(mark: markdown::Mark, tag: &gtk::TextTag) {
    use markdown::Mark::*;
    match mark {
        Heading(level) => {
            tag.set_property(
                "scale",
                [1.7, 1.4, 1.2, 1.1, 1.0, 1.0][usize::from(level) - 1],
            );
            tag.set_property("weight", 700);
            tag.set_property("pixels-above-lines", 8);
            color(tag, 0x87dec1, false);
        }
        Strong => tag.set_property("weight", 700),
        Em => tag.set_style(pango::Style::Italic),
        Inline => {
            tag.set_property("family", "monospace");
            tag.set_background(Some("#1b2937"));
            color(tag, 0xf2cc8f, false);
        }
        Link => {
            tag.set_underline(pango::Underline::Single);
            color(tag, 0x98c6f7, false);
        }
        Dim => color(tag, 0x6b8296, false),
        Accent => color(tag, 0x87dec1, false),
        Item(step) => {
            tag.set_property("left-margin", MARGIN + 10 + 12 * i32::from(step));
            // Wrapped lines hang under the text, not under the marker.
            tag.set_property("indent", -16);
        }
        Code => {
            tag.set_property("family", "monospace");
            tag.set_property("paragraph-background", "#1b2937");
            tag.set_property("left-margin", MARGIN + 14);
            tag.set_property("pixels-below-lines", 0);
        }
        Table => {
            tag.set_property("family", "monospace");
            tag.set_property("pixels-below-lines", 0);
        }
        Bar => {
            tag.set_property("family", "monospace");
            tag.set_property("scale", BAR_SCALE);
            tag.set_property("paragraph-background", "#22344a");
            tag.set_property("left-margin", MARGIN + 14);
            tag.set_property("pixels-above-lines", 4);
            tag.set_property("pixels-below-lines", 4);
        }
        Button => {
            tag.set_background(Some("#405e79"));
            color(tag, 0xffffff, false);
        }
        Gap => tag.set_property("scale", 0.5),
        Color(rgb, italic) => color(tag, rgb, italic),
    }
}

const MARGIN: i32 = 28;
const BAR_SCALE: f64 = 0.85;

impl Markdown {
    fn new() -> Self {
        let view = gtk::TextView::new();
        view.set_editable(false);
        view.set_cursor_visible(false);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_left_margin(MARGIN);
        view.set_right_margin(MARGIN);
        view.set_top_margin(16);
        view.set_bottom_margin(32);
        view.set_pixels_below_lines(3);
        class(&view, "rendered");
        view.connect_size_allocate(|view, _| {
            // Not during the allocation itself, which this would restart.
            let view = view.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(view) = view.upgrade() {
                    place_buttons(&view);
                }
            });
        });
        Self {
            view,
            links: RefCell::default(),
            copies: RefCell::default(),
            anchors: RefCell::default(),
            tables: Cell::new(false),
            columns: Cell::new(0),
            goal: RefCell::default(),
        }
    }

    /// The link and the copy button at a point, if any.
    fn hit(&self, point: (f64, f64)) -> (Option<String>, Option<(i32, String)>) {
        let Some(at) = self.offset_at(point) else {
            return (None, None);
        };
        let on = |l: &&(i32, i32, String)| (l.0..l.1).contains(&at);
        let link = self.links.borrow().iter().find(on).map(|l| l.2.clone());
        let copies = self.copies.borrow();
        (link, copies.iter().find(on).map(|c| (c.0, c.2.clone())))
    }

    fn copy(&self, at: i32, code: &str) {
        gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(code);
        self.label(at, markdown::COPY, markdown::COPIED);
        let view = self.view.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            if let Some(view) = view.upgrade() {
                relabel(&view, at, markdown::COPIED, markdown::COPY);
            }
        });
    }

    fn label(&self, at: i32, old: &str, new: &str) {
        relabel(&self.view, at, old, new);
    }

    fn offset_at(&self, (x, y): (f64, f64)) -> Option<i32> {
        let (x, y) =
            self.view
                .window_to_buffer_coords(gtk::TextWindowType::Text, x as i32, y as i32);
        Some(self.view.iter_at_position(x, y)?.0.offset())
    }

    fn show_goal(&self) {
        let Some(goal) = self.goal.take() else { return };
        let anchors = self.anchors.borrow();
        if let Some((_, at)) = anchors.iter().find(|a| a.0 == goal) {
            let buffer = self.view.buffer().expect("text views own a buffer");
            buffer.place_cursor(&buffer.iter_at_offset(*at));
            let (view, at) = (self.view.downgrade(), *at);
            glib::spawn_future_local(async move {
                // Line heights settle a little after the text is filled in.
                for wait in [0, 60, 250, 600] {
                    glib::timeout_future(Duration::from_millis(wait)).await;
                    let Some(view) = view.upgrade() else { return };
                    let Some(buffer) = view.buffer() else { return };
                    if buffer.cursor_position() != at {
                        return;
                    }
                    if let Some(mark) = buffer.get_insert() {
                        view.scroll_to_mark(&mark, 0., true, 0., 0.);
                    }
                }
            });
        }
    }
}

/// Keep the copy buttons at the right edge, whatever the width.
fn place_buttons(view: &gtk::TextView) {
    let table = view.buffer().and_then(|b| b.tag_table());
    let Some(bar) = table.and_then(|t| t.lookup("Bar")) else {
        return;
    };
    let label = view.create_pango_layout(Some(markdown::COPY));
    let look = pango::AttrList::new();
    look.insert(pango::AttrString::new_family("monospace"));
    look.insert(pango::AttrFloat::new_scale(BAR_SCALE));
    label.set_attributes(Some(&look));
    // One pixel to spare, or rounding could wrap the button.
    let room = view.visible_rect().width() - (MARGIN + 14) - MARGIN;
    let at = (room - label.pixel_size().0 - 1).max(1);
    let old: Option<pango::TabArray> = bar.property("tabs");
    if old.is_none_or(|t| t.tab(0).1 != at) {
        let mut tabs = pango::TabArray::new(1, true);
        tabs.set_tab(0, pango::TabAlign::Left, at);
        bar.set_property("tabs", &tabs);
    }
}

/// Swap a button's label for one of the same length. Does nothing when the
/// text there changed meanwhile.
fn relabel(view: &gtk::TextView, at: i32, old: &str, new: &str) {
    let Some(buffer) = view.buffer() else { return };
    let end = at + old.chars().count() as i32;
    let (from, to) = (buffer.iter_at_offset(at), buffer.iter_at_offset(end));
    if buffer.text(&from, &to, true).as_deref() != Some(old) {
        return;
    }
    let tags = from.tags();
    buffer.delete(
        &mut buffer.iter_at_offset(at),
        &mut buffer.iter_at_offset(end),
    );
    buffer.insert(&mut buffer.iter_at_offset(at), new);
    for tag in &tags {
        buffer.apply_tag(tag, &buffer.iter_at_offset(at), &buffer.iter_at_offset(end));
    }
}

/// `%20` and friends, as editors write them in links.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) if b[i] == b'%' => {
                out.push(byte);
                i += 3;
            }
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The project file a relative link names. Links never leave the project.
fn local(root: &Path, from: &Path, link: &str) -> std::result::Result<PathBuf, &'static str> {
    let link = percent_decode(link);
    let base = match link.strip_prefix('/') {
        Some(rest) => root.join(rest),
        None => from.parent().unwrap_or(root).join(&link),
    };
    let mut path = PathBuf::new();
    for part in base.components() {
        match part {
            std::path::Component::ParentDir => {
                path.pop();
            }
            std::path::Component::CurDir => {}
            part => path.push(part),
        }
    }
    let real = std::fs::canonicalize(&path).map_err(|_| "Link target not found")?;
    if !real.starts_with(root) {
        return Err("This link leaves the project");
    }
    if real.is_dir() {
        return Err("This link is a folder: open it in the tree");
    }
    Ok(path)
}

struct Ui {
    root: PathBuf,
    store: gtk::TreeStore,
    icons: Icons,
    tree: gtk::TreeView,
    nodes: RefCell<Vec<(PathBuf, bool)>>,
    loaded: RefCell<HashMap<PathBuf, Loaded>>,
    notebook: gtk::Notebook,
    tabs: RefCell<Vec<Rc<Tab>>>,
    status: gtk::Label,
    search: gtk::SearchBar,
    entry: gtk::SearchEntry,
    menu: gtk::Menu,
    /// Opens the current tab in the default program.
    external: gtk::Button,
    modes: gtk::Box,
    viewer: gtk::RadioButton,
    editor: gtk::RadioButton,
    /// The file the context menu was opened on.
    target: RefCell<Option<PathBuf>>,
}

fn class(w: &impl IsA<gtk::Widget>, name: &str) {
    w.style_context().add_class(name);
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let s = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    s.add(child);
    s
}

/// Names from disk may hold line breaks or invalid UTF-8.
fn shown(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

fn text(buffer: &gtk::TextBuffer) -> String {
    let (start, end) = buffer.bounds();
    buffer
        .text(&start, &end, true)
        .map(Into::into)
        .unwrap_or_default()
}

fn draw_numbers(view: &gtk::TextView, cr: &gtk::cairo::Context) {
    let gutter = gtk::TextWindowType::Left;
    let Some(window) = TextViewExt::window(view, gutter) else {
        return;
    };
    if !gtk::cairo_should_draw_window(cr, &window) {
        return;
    }
    let Some(buffer) = view.buffer() else { return };
    let visible = view.visible_rect();
    let layout = view.create_pango_layout(None);
    let width = view.border_window_size(gutter);
    let context = view.style_context();
    let first = view.line_at_y(visible.y()).0.line();
    for n in first..buffer.line_count() {
        let (y, _) = view.line_yrange(&buffer.iter_at_line(n));
        if y > visible.y() + visible.height() {
            break;
        }
        layout.set_markup(&format!("<span foreground='#6b8296'>{}</span>", n + 1));
        let (_, y) = view.buffer_to_window_coords(gutter, 0, y);
        let x = width - 10 - layout.pixel_size().0;
        gtk::render_layout(&context, cr, x.into(), y.into(), &layout);
    }
}

impl Tab {
    fn new(path: PathBuf) -> Rc<Self> {
        let view = gtk::TextView::new();
        view.set_editable(false);
        view.set_monospace(true);
        view.set_left_margin(8);
        // Page Up, arrows and selection work, as in an editor.
        view.set_cursor_visible(true);
        view.connect_local("draw", true, |v| {
            if let (Ok(view), Ok(cr)) = (
                v[0].get::<gtk::TextView>(),
                v[1].get::<gtk::cairo::Context>(),
            ) {
                draw_numbers(&view, &cr);
            }
            Some(false.to_value())
        });
        let notice = gtk::Label::new(None);
        notice.set_line_wrap(true);
        notice.set_justify(gtk::Justification::Center);
        class(&notice, "notice");
        let page = gtk::Stack::new();
        page.add_named(&scrolled(&view), "text");
        page.add_named(&notice, "notice");
        let markdown = is_markdown(&path).then(Markdown::new);
        if let Some(m) = &markdown {
            page.add_named(&scrolled(&m.view), "rendered");
        }
        let json = is_json(&path).then(JsonView::new);
        if let Some(j) = &json {
            page.add_named(&j.page, "json");
        }
        let title = gtk::Label::new(None);
        title.set_ellipsize(pango::EllipsizeMode::Middle);
        Rc::new(Self {
            path: RefCell::new(path),
            page,
            title,
            view,
            notice,
            stamp: Cell::new(None),
            version: Cell::new(0),
            language: RefCell::default(),
            latin1: Cell::new(false),
            markdown,
            json,
            source: Cell::new(false),
            refused: RefCell::default(),
            request: Cell::new(0),
            history: RefCell::default(),
            filling: Cell::new(false),
            conflict: Cell::new(false),
            orphan: Cell::new(false),
            edits: Cell::new(0),
            drawn: Cell::new(0),
            bom: Cell::new(false),
            crlf: Cell::new(false),
        })
    }

    fn buffer(&self) -> gtk::TextBuffer {
        self.view.buffer().expect("text views own a buffer")
    }

    /// Whether Viewer and Editor differ: there is a rendered form, and the
    /// text can be edited.
    fn has_modes(&self) -> bool {
        (self.markdown.is_some() || self.json.is_some()) && self.has_content() && !self.latin1.get()
    }

    fn is_text(&self) -> bool {
        self.page.visible_child_name().as_deref() == Some("text")
    }

    fn path(&self) -> PathBuf {
        self.path.borrow().clone()
    }

    fn modified(&self) -> bool {
        self.buffer().is_modified()
    }

    fn save(&self, force: bool) -> std::result::Result<(), Unsaved> {
        if !self.has_content() || self.latin1.get() {
            return Err(Unsaved::Failed("This file is read-only here.".into(), None));
        }
        let mut out = text(&self.buffer());
        if self.crlf.get() {
            // Lines typed here end in a bare line feed.
            out = out.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        if self.bom.get() {
            out.insert(0, '\u{feff}');
        }
        let stamp = write(&self.path(), &out, self.stamp.get(), force).inspect_err(|e| {
            if let Unsaved::Failed(_, Some(touched)) = e {
                self.stamp.set(Some(*touched));
                // No undo step is known to match the disk now.
                self.history.borrow_mut().mark_unsaved();
            }
        })?;
        self.orphan.set(false);
        self.stamp.set(Some(stamp));
        self.conflict.set(false);
        self.history.borrow_mut().mark_saved();
        self.buffer().set_modified(false);
        Ok(())
    }

    /// Undo or redo one step.
    fn step(&self, back: bool) {
        let edits = {
            let mut history = self.history.borrow_mut();
            if back {
                history.undo()
            } else {
                history.redo()
            }
        };
        let buffer = self.buffer();
        self.filling.set(true);
        for e in &edits {
            let mut at = buffer.iter_at_offset(e.at);
            if e.insert {
                buffer.insert(&mut at, &e.text);
            } else {
                let end = e.at + e.text.chars().count() as i32;
                buffer.delete(&mut at, &mut buffer.iter_at_offset(end));
            }
        }
        self.filling.set(false);
        if let Some(e) = edits.last() {
            self.orphan.set(false);
            let after = if e.insert {
                e.text.chars().count() as i32
            } else {
                0
            };
            buffer.place_cursor(&buffer.iter_at_offset(e.at + after));
            if let Some(mark) = buffer.get_insert() {
                self.view.scroll_to_mark(&mark, 0.1, false, 0., 0.);
            }
        }
        buffer.set_modified(!self.history.borrow().is_saved());
    }

    /// What Tab inserts, following the file's own style.
    fn unit(&self) -> String {
        let text = text(&self.buffer());
        let tabs = matches!(extension(&self.path()).as_str(), "go" | "mk")
            || self.path().file_name().is_some_and(|n| n == "Makefile");
        let first = text
            .lines()
            .take(2000)
            .find(|l| l.starts_with(['\t', ' ']) && !l.trim().is_empty() && !l.starts_with(" *"));
        match first {
            Some(l) if l.starts_with('\t') => "\t".into(),
            None if tabs => "\t".into(),
            Some(l) if l.len() - l.trim_start().len() == 2 => "  ".into(),
            _ => "    ".into(),
        }
    }

    fn indent(&self, more: bool) {
        let buffer = self.buffer();
        let unit = self.unit();
        buffer.begin_user_action();
        match buffer.selection_bounds() {
            Some((start, end)) if start.line() != end.line() || !more => {
                // A selection ending at a line's start leaves that line out.
                let last = end.line() - i32::from(end.starts_line() && end.line() > start.line());
                for line in start.line()..=last {
                    self.indent_line(line, &unit, more);
                }
            }
            _ if more => {
                buffer.delete_selection(true, true);
                buffer.insert_at_cursor(&unit);
            }
            _ => {
                let line = buffer.iter_at_offset(buffer.cursor_position()).line();
                self.indent_line(line, &unit, false);
            }
        }
        buffer.end_user_action();
    }

    fn indent_line(&self, line: i32, unit: &str, more: bool) {
        let buffer = self.buffer();
        let mut start = buffer.iter_at_line(line);
        let mut end = start;
        if more {
            if !start.ends_line() {
                buffer.insert(&mut start, unit);
            }
            return;
        }
        for c in unit.chars() {
            if end.char() != Some(c) {
                break;
            }
            end.forward_char();
        }
        if end.offset() > start.offset() {
            buffer.delete(&mut start, &mut end);
        }
    }

    /// A new line starts under the text of the one above.
    fn new_line(&self) {
        let buffer = self.buffer();
        buffer.begin_user_action();
        buffer.delete_selection(true, true);
        let at = buffer.iter_at_offset(buffer.cursor_position());
        let before = buffer.text(&buffer.iter_at_line(at.line()), &at, true);
        let blank: String = before
            .iter()
            .flat_map(|s| s.chars())
            .take_while(|c| matches!(c, ' ' | '\t'))
            .collect();
        buffer.insert_at_cursor(&format!("\n{blank}"));
        buffer.end_user_action();
        if let Some(mark) = buffer.get_insert() {
            self.view.scroll_to_mark(&mark, 0.02, false, 0., 0.);
        }
    }

    fn set_gutter(&self) {
        let digits = self.buffer().line_count().to_string().len().max(3);
        let layout = self.view.create_pango_layout(Some(&"0".repeat(digits)));
        let width = layout.pixel_size().0 + 20;
        if self.view.border_window_size(gtk::TextWindowType::Left) != width {
            self.view
                .set_border_window_size(gtk::TextWindowType::Left, width);
        }
    }

    fn has_content(&self) -> bool {
        self.page
            .visible_child_name()
            .is_some_and(|n| n != "notice")
    }

    fn focus(&self) {
        match (self.shown_view(), &self.json) {
            (Some(view), _) => view.grab_focus(),
            (None, Some(j)) if self.has_content() => j.tree.grab_focus(),
            _ => {}
        }
    }

    /// The text on screen, unless a notice is.
    fn shown_view(&self) -> Option<&gtk::TextView> {
        match self.page.visible_child_name()?.as_str() {
            "text" => Some(&self.view),
            "rendered" => self.markdown.as_ref().map(|m| &m.view),
            _ => None,
        }
    }

    /// Pick source or rendered for a file that holds text.
    fn show_text(&self) {
        // Files without a rendered form are always open for typing.
        let rich = self.markdown.is_some() || self.json.is_some();
        self.view
            .set_editable((self.source.get() || !rich) && !self.latin1.get());
        let plain = self.source.get() || self.refused.borrow().is_some();
        self.page.set_visible_child_name(if plain {
            "text"
        } else if self.markdown.is_some() {
            "rendered"
        } else if self.json.is_some() {
            "json"
        } else {
            "text"
        });
    }

    fn color(&self, spans: &[highlight::Span]) {
        tag(
            &self.buffer(),
            spans.iter().map(|s| (s.0, s.1, (s.2, s.3))),
            |(rgb, italic)| format!("{rgb:06x}{italic}"),
            |(rgb, italic), tag| color(tag, rgb, italic),
        );
    }
}

impl Ui {
    fn current(&self) -> Option<Rc<Tab>> {
        let page = self.notebook.nth_page(self.notebook.current_page())?;
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|t| *t.page.upcast_ref::<gtk::Widget>() == page)
            .cloned()
    }

    fn update_status(&self) {
        let Some(tab) = self.current() else {
            self.status.set_text(&shown(&self.root));
            self.modes.hide();
            self.external.hide();
            return;
        };
        let full = tab.path();
        let path = full.strip_prefix(&self.root).unwrap_or(&full);
        let mut parts = vec![shown(path)];
        let refused = tab.refused.borrow();
        self.modes.set_visible(tab.has_modes());
        self.external.show();
        if tab.source.get() {
            self.editor.set_active(true);
        } else {
            self.viewer.set_active(true);
        }
        if let Some(reason) = refused
            .as_ref()
            .filter(|_| tab.is_text() && tab.drawn.get() == tab.edits.get())
        {
            parts.push(reason.clone());
        }
        if let Some(j) = tab
            .json
            .as_ref()
            .filter(|_| !tab.is_text() && tab.has_content())
        {
            parts.extend(j.describe());
        }
        if tab.is_text() {
            let buffer = tab.buffer();
            let line = buffer.iter_at_offset(buffer.cursor_position()).line() + 1;
            parts.push(format!("Line {line} of {}", buffer.line_count()));
            let language = tab.language.borrow();
            if !language.is_empty() {
                parts.push(language.clone());
            }
            if tab.latin1.get() {
                parts.push("Not UTF-8, shown as Latin-1, read-only".into());
            }
        }
        if tab.modified() {
            parts.push("Unsaved, Ctrl+S saves".into());
        }
        if tab.conflict.get() {
            parts.push("Also changed on disk".into());
        }
        if tab.stamp.get().is_none() {
            parts.push("No longer on disk".into());
        }
        self.status.set_text(&parts.join("   ·   "));
    }

    /// Two open `mod.rs` files need their folder to be told apart.
    fn retitle(&self) {
        let tabs = self.tabs.borrow();
        for tab in tabs.iter() {
            let path = tab.path();
            let name = path.file_name();
            let twin = tabs.iter().filter(|t| t.path().file_name() == name).count() > 1;
            let folder = path.parent().and_then(Path::file_name);
            let title = match (name, folder) {
                (Some(n), Some(f)) if twin => Path::new(f).join(n),
                (Some(n), _) => n.into(),
                _ => path.clone(),
            };
            let mut title = shown(&title);
            if tab.modified() {
                title.insert_str(0, "● ");
            }
            // A scrollable notebook gives an ellipsized label its minimum.
            tab.title
                .set_width_chars(title.chars().count().min(28) as i32);
            tab.title.set_text(&title);
        }
    }

    /// Show the file as it is on disk now.
    fn reload(self: &Rc<Self>, tab: &Rc<Tab>) {
        let (stamp, content) = read(&tab.path());
        tab.stamp.set(stamp);
        tab.version.set(tab.version.get() + 1);
        match content {
            Content::Notice(message) => {
                tab.buffer().set_modified(false);
                tab.conflict.set(false);
                tab.orphan.set(false);
                tab.notice.set_text(&message);
                tab.page.set_visible_child_name("notice");
            }
            Content::Text {
                text: new,
                latin1,
                bom,
            } => {
                let buffer = tab.buffer();
                tab.filling.set(true);
                update(&buffer, &new);
                tab.filling.set(false);
                tab.history.borrow_mut().reset();
                tab.orphan.set(false);
                buffer.set_modified(false);
                tab.conflict.set(false);
                if latin1 {
                    tab.source.set(false);
                }
                tab.bom.set(bom);
                let breaks = new.matches('\n').count();
                tab.crlf
                    .set(breaks > 0 && new.matches("\r\n").count() == breaks);
                tab.latin1.set(latin1);
                tab.set_gutter();
                tab.show_text();
                self.render(tab);
                let version = tab.version.get();
                let (ui, tab) = (Rc::downgrade(self), Rc::downgrade(tab));
                glib::spawn_future_local(async move {
                    let Some(path) = tab.upgrade().map(|t| t.path()) else {
                        return;
                    };
                    let work = gio::spawn_blocking(move || highlight::highlight(&path, &new));
                    let Ok(done) = work.await else { return };
                    let (Some(ui), Some(tab)) = (ui.upgrade(), tab.upgrade()) else {
                        return;
                    };
                    if tab.version.get() == version {
                        tab.color(&done.spans);
                        tab.language.replace(done.language);
                        ui.update_status();
                    }
                });
            }
        }
        self.update_status();
    }

    /// Columns that fit in the content area, for tables.
    fn columns(&self, tab: &Tab) -> usize {
        let ten = tab.view.create_pango_layout(Some("0000000000"));
        let room = self.notebook.allocated_width() - 2 * MARGIN - 20;
        (room * 10 / ten.pixel_size().0.max(1)).clamp(24, 120) as usize
    }

    fn render(self: &Rc<Self>, tab: &Rc<Tab>) {
        let request = tab.request.get() + 1;
        tab.request.set(request);
        tab.drawn.set(tab.edits.get());
        let source = text(&tab.buffer());
        if tab.json.is_some() {
            return self.render_json(tab, source, request);
        }
        if tab.markdown.is_none() {
            return;
        }
        let columns = self.columns(tab);
        if let Some(m) = &tab.markdown {
            m.columns.set(columns);
        }
        let (ui, tab) = (Rc::downgrade(self), Rc::downgrade(tab));
        glib::spawn_future_local(async move {
            let work = gio::spawn_blocking(move || markdown::render(&source, columns));
            let done = work.await.unwrap_or_default();
            let (Some(ui), Some(tab)) = (ui.upgrade(), tab.upgrade()) else {
                return;
            };
            let Some(m) = &tab.markdown else { return };
            if tab.request.get() != request {
                return;
            }
            let reason = "Too complex to render, shown as source";
            tab.refused
                .replace(done.is_none().then(|| reason.to_owned()));
            if let Some(done) = done {
                let buffer = m.view.buffer().expect("text views own a buffer");
                update(&buffer, &done.text);
                tag(
                    &buffer,
                    done.marks.into_iter(),
                    |mark| format!("{mark:?}"),
                    markdown_tag,
                );
                place_buttons(&m.view);
                m.links.replace(done.links);
                m.copies.replace(done.copies);
                m.anchors.replace(done.anchors);
                m.tables.set(done.tables);
                m.show_goal();
            }
            if tab.has_content() {
                tab.show_text();
            }
            ui.update_status();
        });
    }

    fn render_json(self: &Rc<Self>, tab: &Rc<Tab>, source: String, request: u64) {
        let lines = is_json_lines(&tab.path());
        let (ui, tab) = (Rc::downgrade(self), Rc::downgrade(tab));
        glib::spawn_future_local(async move {
            let done = gio::spawn_blocking(move || json::parse(source, lines)).await;
            let done = done.unwrap_or_else(|_| Err("Cannot parse this file".into()));
            let (Some(ui), Some(tab)) = (ui.upgrade(), tab.upgrade()) else {
                return;
            };
            if tab.request.get() != request {
                return;
            }
            // A broken file shows its source, with the line to look at.
            let reason = match (done, &tab.json) {
                (Ok(doc), Some(j)) => {
                    j.set(doc);
                    None
                }
                (result, _) => result.err(),
            };
            tab.refused.replace(reason);
            if tab.has_content() {
                tab.show_text();
            }
            ui.update_status();
        });
    }

    /// Viewer shows Markdown and JSON rendered. Editor shows their text.
    fn set_mode(self: &Rc<Self>, edit: bool) {
        let Some(tab) = self.current() else { return };
        if tab.source.get() == edit || !tab.has_modes() {
            return;
        }
        tab.source.set(edit);
        if !edit && tab.drawn.get() != tab.edits.get() {
            // Show the text as edited, not as saved.
            self.render(&tab);
        }
        tab.show_text();
        tab.focus();
        self.update_status();
    }

    /// Follow a link. Project files open here, web addresses in the browser.
    fn follow(self: &Rc<Self>, tab: &Rc<Tab>, link: &str, new_tab: bool) {
        // Tolerate a title: [text](file.md "Title").
        let link = match link.strip_prefix('<').and_then(|l| l.split_once('>')) {
            Some((inside, _)) => inside,
            None => link.split_whitespace().next().unwrap_or_default(),
        };
        let result = if link.starts_with("https://") || link.starts_with("http://") {
            clipboard::open(link)
        } else if link.contains("://") || link.starts_with("mailto:") {
            Err("Only web and project links can be opened")
        } else {
            let (path, goal) = link.split_once('#').unwrap_or((link, ""));
            let target = if path.is_empty() {
                Ok(tab.path())
            } else {
                local(&self.root, &tab.path(), path)
            };
            target.map(|target| {
                self.open(&target, new_tab);
                let Some(tab) = self.current() else { return };
                if let Some(m) = tab.markdown.as_ref().filter(|_| !goal.is_empty()) {
                    m.goal.replace(Some(percent_decode(goal).to_lowercase()));
                    // Otherwise the pending layout shows it.
                    if !m.anchors.borrow().is_empty() {
                        m.show_goal();
                    }
                }
            })
        };
        if let Err(reason) = result {
            self.status
                .set_text(&format!("{reason}: {}", shown(Path::new(link))));
        }
    }

    /// Show a passing message, then the file's own status again.
    fn tell(self: &Rc<Self>, message: &str) {
        self.status.set_text(message);
        let (ui, message) = (Rc::downgrade(self), message.to_string());
        glib::timeout_add_local_once(Duration::from_secs(4), move || {
            if let Some(ui) = ui.upgrade().filter(|ui| ui.status.text() == message) {
                ui.update_status();
            }
        });
    }

    /// Hand a file or folder to the program the desktop uses for its type.
    fn open_outside(self: &Rc<Self>, path: &Path) {
        let name = shown(Path::new(path.file_name().unwrap_or_default()));
        let mut child = match clipboard::launch(path.as_os_str()) {
            Ok(child) => child,
            Err(reason) => return self.tell(reason),
        };
        let unsaved = self
            .tabs_in(path)
            .iter()
            .any(|t| t.path() == path && t.modified());
        self.tell(&if unsaved {
            format!("Opening the saved version of {name}, without your unsaved text")
        } else {
            format!("Opening {name} in its default program")
        });
        // The opener may live as long as the program, so wait elsewhere.
        let ui = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let done = gio::spawn_blocking(move || child.wait()).await;
            let opened = matches!(done, Ok(Ok(status)) if status.success());
            if let Some(ui) = ui.upgrade().filter(|_| !opened) {
                ui.tell(&format!("No program could open {name}"));
            }
        });
    }

    /// Ask before losing or overwriting text. Returns the chosen button.
    fn ask(&self, message: &str, buttons: &[(&str, gtk::ResponseType)]) -> gtk::ResponseType {
        let window = self
            .tree
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());
        let dialog = gtk::MessageDialog::new(
            window.as_ref(),
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Question,
            gtk::ButtonsType::None,
            message,
        );
        for (label, response) in buttons {
            dialog.add_button(label, *response);
        }
        let choice = dialog.run();
        // Closing is only queued, and a second question would swallow it.
        // SAFETY: nothing else holds this dialog.
        unsafe { dialog.destroy() };
        choice
    }

    /// Save, asking when another program changed the file. False keeps the
    /// text unsaved.
    fn save(self: &Rc<Self>, tab: &Rc<Tab>) -> bool {
        use gtk::ResponseType::{Accept, Cancel, Reject};
        let name = shown(Path::new(tab.path().file_name().unwrap_or_default()));
        let mut result = tab.save(false);
        if result == Err(Unsaved::Changed) {
            let gone = !tab.path().exists();
            let what = if gone {
                "was deleted"
            } else {
                "changed on disk"
            };
            let message = format!("“{name}” {what} after you opened it.");
            let mut buttons = vec![
                ("Cancel", Cancel),
                ("Load from disk, losing my edits", Reject),
                ("Save my text", Accept),
            ];
            if gone {
                buttons.remove(1);
            }
            result = match self.ask(&message, &buttons) {
                Accept => tab.save(true),
                Reject => {
                    self.reload(tab);
                    return true;
                }
                _ => return false,
            };
        }
        if let Err(Unsaved::Failed(reason, _)) = &result {
            let message =
                format!("Could not save “{name}”.\n{reason}\nYour text is still open here.");
            self.ask(&message, &[("Close", Cancel)]);
        }
        if result.is_ok() {
            self.render(tab);
        }
        self.update_status();
        result.is_ok()
    }

    /// Close a tab, asking first when it has unsaved text.
    fn request_close(self: &Rc<Self>, tab: &Rc<Tab>) {
        if self.settle(std::slice::from_ref(tab)) {
            self.close(tab);
        }
    }

    /// Save or discard unsaved text. False means stay.
    fn settle(self: &Rc<Self>, tabs: &[Rc<Tab>]) -> bool {
        use gtk::ResponseType::{Accept, Cancel, Reject};
        let unsaved: Vec<_> = tabs.iter().filter(|t| t.modified()).collect();
        if unsaved.is_empty() {
            return true;
        }
        let names: Vec<_> = unsaved
            .iter()
            .map(|t| shown(t.path().strip_prefix(&self.root).unwrap_or(&t.path())))
            .collect();
        let message = format!("Save changes before closing?\n{}", names.join("\n"));
        let buttons = [("Cancel", Cancel), ("Discard", Reject), ("Save", Accept)];
        match self.ask(&message, &buttons) {
            Accept => unsaved.into_iter().all(|t| self.save(t)),
            Reject => true,
            _ => false,
        }
    }

    fn recolor(self: &Rc<Self>, tab: &Rc<Tab>) {
        const LIVE: i32 = 200_000;
        tab.version.set(tab.version.get() + 1);
        let version = tab.version.get();
        if tab.buffer().char_count() > LIVE {
            return;
        }
        let (ui, tab) = (Rc::downgrade(self), Rc::downgrade(tab));
        glib::spawn_future_local(async move {
            glib::timeout_future(Duration::from_millis(250)).await;
            // Typing went on: a later call colours the newer text.
            let Some(tab) = tab.upgrade().filter(|t| t.version.get() == version) else {
                return;
            };
            tab.set_gutter();
            let (path, text) = (tab.path(), text(&tab.buffer()));
            let work = gio::spawn_blocking(move || highlight::highlight(&path, &text));
            let Ok(done) = work.await else { return };
            if let Some(ui) = ui.upgrade().filter(|_| tab.version.get() == version) {
                tab.color(&done.spans);
                tab.language.replace(done.language);
                ui.update_status();
            }
        });
    }

    fn connect_editing(self: &Rc<Self>, tab: &Rc<Tab>) {
        let buffer = tab.buffer();
        let t = Rc::downgrade(tab);
        let record = move |at: i32, text: &str, insert: bool| {
            if let Some(t) = t.upgrade().filter(|t| !t.filling.get()) {
                t.history.borrow_mut().record(Edit {
                    at,
                    text: text.into(),
                    insert,
                });
            }
        };
        let r = record.clone();
        buffer.connect_insert_text(move |_, at, text| r(at.offset(), text, true));
        buffer.connect_delete_range(move |buffer, start, end| {
            let gone = buffer.text(start, end, true).unwrap_or_default();
            record(start.offset(), &gone, false);
        });
        let t = Rc::downgrade(tab);
        buffer.connect_begin_user_action(move |_| {
            if let Some(t) = t.upgrade() {
                t.history.borrow_mut().begin();
            }
        });
        let t = Rc::downgrade(tab);
        buffer.connect_end_user_action(move |_| {
            if let Some(t) = t.upgrade() {
                t.history.borrow_mut().end();
            }
        });
        let (ui, t) = (Rc::downgrade(self), Rc::downgrade(tab));
        buffer.connect_changed(move |_| {
            let (Some(ui), Some(t)) = (ui.upgrade(), t.upgrade()) else {
                return;
            };
            t.edits.set(t.edits.get() + 1);
            if !t.filling.get() {
                t.orphan.set(false);
            }
            if t.is_text() {
                if !t.filling.get() {
                    // Stay in the source when a view finishes behind it.
                    t.source.set(true);
                }
                ui.recolor(&t);
            }
        });
        let ui = Rc::downgrade(self);
        buffer.connect_modified_changed(move |_| {
            if let Some(ui) = ui.upgrade() {
                ui.retitle();
                ui.update_status();
            }
        });
        let t = Rc::downgrade(tab);
        tab.view.connect_key_press_event(move |view, key| {
            use gdk::keys::constants as k;
            let held = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::MOD1_MASK;
            let Some(t) = t.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if !view.is_editable() || key.state().intersects(held) {
                return glib::Propagation::Proceed;
            }
            match key.keyval() {
                k::Return | k::KP_Enter => t.new_line(),
                k::Tab => t.indent(true),
                k::ISO_Left_Tab => t.indent(false),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }

    fn connect_links(self: &Rc<Self>, tab: &Rc<Tab>) {
        let Some(m) = &tab.markdown else { return };
        let (ui, t) = (Rc::downgrade(self), Rc::downgrade(tab));
        m.view.connect_button_release_event(move |view, event| {
            let selecting = view.buffer().is_some_and(|b| b.has_selection());
            if let (1, false, Some(tab)) = (event.button(), selecting, t.upgrade()) {
                let Some(m) = &tab.markdown else {
                    return glib::Propagation::Proceed;
                };
                let (link, copy) = m.hit(event.position());
                if let Some((at, code)) = copy {
                    m.copy(at, &code);
                }
                if let Some(link) = link {
                    let new_tab = event.state().contains(gdk::ModifierType::CONTROL_MASK);
                    let ui = ui.clone();
                    // Following may close this tab: let the click finish first.
                    glib::idle_add_local_once(move || {
                        if let Some(ui) = ui.upgrade() {
                            ui.follow(&tab, &link, new_tab);
                        }
                    });
                }
            }
            glib::Propagation::Proceed
        });
        let t = Rc::downgrade(tab);
        m.view.connect_motion_notify_event(move |view, event| {
            let (link, copy) = t
                .upgrade()
                .and_then(|t| Some(t.markdown.as_ref()?.hit(event.position())))
                .unwrap_or_default();
            let tip = link.or(copy.map(|_| "Copy this code".into()));
            if let Some(window) = TextViewExt::window(view, gtk::TextWindowType::Text) {
                let name = if tip.is_some() { "pointer" } else { "text" };
                window.set_cursor(gdk::Cursor::from_name(&window.display(), name).as_ref());
            }
            view.set_tooltip_text(tip.as_deref());
            glib::Propagation::Proceed
        });
    }

    /// Show a file in the current tab, or in one of its own. A file that is
    /// already open keeps its tab.
    fn open(self: &Rc<Self>, path: &Path, new_tab: bool) {
        let known = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.path() == path)
            .cloned();
        if let Some(tab) = known {
            self.notebook
                .set_current_page(self.notebook.page_num(&tab.page));
            return;
        }
        let replaced = self.current().filter(|t| !new_tab && !t.modified());
        let tab = Tab::new(path.into());
        let head = gtk::Box::new(Horizontal, 8);
        let close = gtk::Button::with_label("×");
        close.set_relief(gtk::ReliefStyle::None);
        close.set_focus_on_click(false);
        close.set_tooltip_text(Some("Close (Ctrl+W)"));
        head.add(&tab.title);
        head.add(&close);
        head.set_tooltip_text(Some(&shown(path)));
        head.show_all();
        tab.page.show_all();
        let (ui, t) = (Rc::downgrade(self), Rc::downgrade(&tab));
        close.connect_clicked(move |_| {
            if let (Some(ui), Some(t)) = (ui.upgrade(), t.upgrade()) {
                ui.request_close(&t);
            }
        });
        let ui = Rc::downgrade(self);
        tab.buffer().connect_cursor_position_notify(move |_| {
            if let Some(ui) = ui.upgrade() {
                ui.update_status();
            }
        });
        self.connect_links(&tab);
        self.connect_editing(&tab);
        if let Some(j) = &tab.json {
            let ui = Rc::downgrade(self);
            j.tree.selection().connect_changed(move |_| {
                if let Some(ui) = ui.upgrade() {
                    ui.update_status();
                }
            });
        }
        self.tabs.borrow_mut().push(tab.clone());
        let place = replaced
            .as_ref()
            .and_then(|old| self.notebook.page_num(&old.page));
        let n = self.notebook.insert_page(&tab.page, Some(&head), place);
        self.notebook.set_tab_reorderable(&tab.page, true);
        self.retitle();
        self.reload(&tab);
        self.notebook.set_current_page(Some(n));
        if let Some(old) = replaced {
            self.close(&old);
        }
    }

    /// Where a new file or folder goes: the selected folder, or the one that
    /// holds the selected file.
    fn place(&self) -> PathBuf {
        let selected = self.tree.selection().selected();
        match selected.and_then(|(_, row)| {
            // “Empty folder” stands for the folder above it.
            self.node(&row)
                .or_else(|| self.node(&self.store.iter_parent(&row)?))
        }) {
            Some((path, true)) => path,
            Some((path, false)) => path.parent().unwrap_or(&self.root).into(),
            None => self.root.clone(),
        }
    }

    /// Show a path in the tree, opening the folders above it.
    fn show_in_tree(&self, path: &Path) {
        let Ok(inside) = path.strip_prefix(&self.root) else {
            return;
        };
        let mut parent: Option<gtk::TreeIter> = None;
        let mut at = self.root.clone();
        for part in inside {
            if self.loaded.borrow().get(&at).map(|l| l.stamp) != Some(Stamp::of(&at)) {
                self.sync(&at, parent.as_ref());
            }
            at.push(part);
            let n = self.store.iter_n_children(parent.as_ref());
            let row = (0..n)
                .filter_map(|i| self.store.iter_nth_child(parent.as_ref(), i))
                .find(|row| self.node(row).is_some_and(|(p, _)| p == at));
            let Some(row) = row else { return };
            parent = Some(row);
        }
        if let Some(path) = parent.and_then(|row| self.store.path(&row)) {
            self.tree.expand_to_path(&path);
            self.tree.selection().select_path(&path);
            self.tree
                .scroll_to_cell(Some(&path), None::<&gtk::TreeViewColumn>, false, 0., 0.);
        }
    }

    fn make(
        self: &Rc<Self>,
        dir: &Path,
        name: &str,
        folder: bool,
    ) -> std::result::Result<(), String> {
        let taken = dir.join(name.trim());
        let open = self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.path() == taken && t.modified());
        if open {
            return Err("That file is still open with unsaved text. Save it instead.".into());
        }
        let path = create(dir, name, folder)?;
        self.loaded
            .borrow_mut()
            .entry(dir.into())
            .and_modify(|l| l.stamp = None);
        self.show_in_tree(&path);
        if !folder {
            self.open(&path, false);
            if let Some(tab) = self.current() {
                // An empty file is there to be written.
                tab.source.set(true);
                if tab.has_content() {
                    tab.show_text();
                }
                tab.focus();
                self.update_status();
            }
        }
        Ok(())
    }

    fn selected(&self) -> Option<(PathBuf, bool)> {
        let (_, row) = self.tree.selection().selected()?;
        self.node(&row)
    }

    /// Tabs showing a path or something inside it.
    fn tabs_in(&self, path: &Path) -> Vec<Rc<Tab>> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .filter(|t| t.path().starts_with(path))
            .cloned()
            .collect()
    }

    /// Remove without asking. Tabs with unsaved text stay open.
    fn discard(self: &Rc<Self>, path: &Path, forever: bool) -> std::result::Result<(), Kept> {
        remove(path, forever)?;
        for tab in self.tabs_in(path) {
            if !tab.modified() {
                self.close(&tab);
            }
        }
        self.poll();
        Ok(())
    }

    fn ask_delete(self: &Rc<Self>) {
        use gtk::ResponseType::{Accept, Cancel};
        let Some((path, dir)) = self.selected() else {
            return;
        };
        let name = shown(path.strip_prefix(&self.root).unwrap_or(&path));
        let inside = if dir && !path.is_symlink() {
            " and everything inside it"
        } else {
            ""
        };
        let mut message = format!("Move “{name}”{inside} to the trash?");
        if let Some(real) = path.parent().and_then(|p| outside(&self.root, p)) {
            let real = shown(&real);
            message.push_str(&format!("\nIt is outside this project, in {real}."));
        }
        if self.tabs_in(&path).iter().any(|t| t.modified()) {
            message.push_str("\nTabs with unsaved text stay open.");
        }
        if self.ask(&message, &[("Cancel", Cancel), ("Move to trash", Accept)]) != Accept {
            return;
        }
        let mut result = self.discard(&path, false);
        if result == Err(Kept::NoTrash) {
            let message = format!(
                "This disk has no trash. Delete “{name}”{inside} permanently?\nThis cannot be undone."
            );
            let buttons = [("Cancel", Cancel), ("Delete permanently", Accept)];
            if self.ask(&message, &buttons) != Accept {
                return;
            }
            result = self.discard(&path, true);
        }
        if let Err(Kept::Failed(reason)) = result {
            let message = format!("Could not delete “{name}”.\n{reason}");
            self.ask(&message, &[("Close", Cancel)]);
            // Part of a folder may be gone.
            self.poll();
        }
    }

    /// Rename or move. Open tabs follow, with their unsaved text.
    fn relocate(self: &Rc<Self>, from: &Path, typed: &str) -> std::result::Result<(), String> {
        let to = destination(&self.root, from, typed)?;
        if to == from {
            return Ok(());
        }
        if self.tabs_in(&to).iter().any(|t| t.modified()) {
            return Err("That file is still open with unsaved text.".into());
        }
        let moving: Vec<_> = self
            .tabs_in(from)
            .into_iter()
            .map(|t| {
                let current = t.stamp.get().is_some() && Stamp::of(&t.path()) == t.stamp.get();
                (t, current)
            })
            .collect();
        rename(from, &to)?;
        for (tab, current) in moving {
            let old = tab.path();
            let new = match old.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => to.clone(),
                Ok(rest) => to.join(rest),
                Err(_) => continue,
            };
            tab.path.replace(new.clone());
            if let Some(head) = tab.title.parent() {
                head.set_tooltip_text(Some(&shown(&new)));
            }
            if current {
                // Renaming touches the file's times, not its text.
                // A relative link may lead to another file from its new place:
                // then the old stamp stays, to reload or warn.
                let now = Stamp::of(&new);
                let same = now
                    .zip(tab.stamp.get())
                    .is_some_and(|(a, b)| a.same_text(&b));
                if same {
                    tab.stamp.set(now);
                }
            }
            let kind = |p: &Path| (is_markdown(p), is_json(p), is_json_lines(p));
            if kind(&old) == kind(&new) {
                self.recolor(&tab);
            } else if !tab.modified() {
                self.reopen(&tab);
            }
        }
        self.retitle();
        self.poll();
        self.show_in_tree(&to);
        self.update_status();
        Ok(())
    }

    /// Rebuild a tab in place, for a name that now means another view.
    fn reopen(self: &Rc<Self>, old: &Rc<Tab>) {
        let shown = self.current();
        let path = old.path();
        self.notebook
            .set_current_page(self.notebook.page_num(&old.page));
        self.tabs.borrow_mut().retain(|t| !Rc::ptr_eq(t, old));
        let place = self.notebook.page_num(&old.page);
        self.open(&path, true);
        if let Some(new) = self.current() {
            self.notebook.reorder_child(&new.page, place);
        }
        self.notebook.remove_page(self.notebook.page_num(&old.page));
        if let Some(shown) = shown.filter(|t| !Rc::ptr_eq(t, old)) {
            self.notebook
                .set_current_page(self.notebook.page_num(&shown.page));
        }
        self.update_status();
    }

    fn ask_move(self: &Rc<Self>) {
        let Some((path, _)) = self.selected() else {
            return;
        };
        let now = shown(path.strip_prefix(&self.root).unwrap_or(&path));
        // Select the name without its folders or extension, ready to retype.
        let start = now.rfind('/').map_or(0, |i| i + 1);
        let end = match now[start..].rfind('.') {
            Some(dot) if dot > 0 && !path.is_dir() => start + dot,
            _ => now.len(),
        };
        let select = (
            now[..start].chars().count() as i32,
            now[..end].chars().count() as i32,
        );
        let ui = Rc::downgrade(self);
        let initial = now.clone();
        self.prompt(
            ("Rename or move", "Apply"),
            "Path inside the project. End with “/” to move into a folder.",
            (&initial, select),
            move |typed| match ui.upgrade() {
                Some(ui) if typed != now => ui.relocate(&path, typed),
                _ => Ok(()),
            },
        );
    }

    fn ask_new(self: &Rc<Self>, folder: bool) {
        let dir = self.place();
        let inside = dir.strip_prefix(&self.root).unwrap_or(&dir);
        let place = if inside.as_os_str().is_empty() {
            "the project root".into()
        } else {
            shown(inside)
        };
        let place = match outside(&self.root, &dir) {
            Some(real) => format!("{place}, outside this project: {}", shown(&real)),
            None => place,
        };
        let what = if folder { "New folder" } else { "New file" };
        let ui = Rc::downgrade(self);
        self.prompt(
            (what, "Create"),
            &format!("Create in {place}"),
            ("", (0, 0)),
            move |name| match ui.upgrade() {
                Some(ui) => ui.make(&dir, name, folder),
                None => Ok(()),
            },
        );
    }

    /// Ask for a name. The dialog stays open while `act` reports a problem.
    fn prompt(
        &self,
        (title, button): (&str, &str),
        text: &str,
        (initial, select): (&str, (i32, i32)),
        act: impl Fn(&str) -> std::result::Result<(), String> + 'static,
    ) {
        let window = self
            .tree
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());
        let dialog = gtk::Dialog::with_buttons(
            Some(title),
            window.as_ref(),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                (button, gtk::ResponseType::Ok),
            ],
        );
        dialog.set_default_response(gtk::ResponseType::Ok);
        let content = dialog.content_area();
        content.set_spacing(8);
        content.set_border_width(12);
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.);
        let name = gtk::Entry::new();
        name.set_width_chars(44);
        name.set_text(initial);
        name.set_activates_default(true);
        let problem = gtk::Label::new(None);
        problem.set_xalign(0.);
        content.add(&label);
        content.add(&name);
        content.add(&problem);
        let entry = name.clone();
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Ok {
                if let Err(reason) = act(&name.text()) {
                    problem.set_text(&reason);
                    name.grab_focus();
                    return;
                }
            }
            dialog.close();
        });
        dialog.show_all();
        entry.grab_focus();
        entry.select_region(select.0, select.1);
    }

    /// Select the row and offer its actions. True for files, which can open.
    fn offer(&self, path: &gtk::TreePath) -> bool {
        self.tree.selection().select_path(path);
        let node = self.store.iter(path).and_then(|row| self.node(&row));
        let file = node.filter(|(_, dir)| !dir).map(|(file, _)| file);
        let found = file.is_some();
        self.target.replace(file);
        found
    }

    fn close(&self, tab: &Rc<Tab>) {
        self.tabs.borrow_mut().retain(|t| !Rc::ptr_eq(t, tab));
        self.notebook.remove_page(self.notebook.page_num(&tab.page));
        self.retitle();
        self.update_status();
    }

    fn node(&self, row: &gtk::TreeIter) -> Option<(PathBuf, bool)> {
        let id: u64 = self.store.value(row, NODE as i32).get().ok()?;
        self.nodes.borrow().get(usize::try_from(id).ok()?).cloned()
    }

    fn add(
        &self,
        parent: Option<&gtk::TreeIter>,
        after: Option<&gtk::TreeIter>,
        name: &str,
        icon: Option<gtk::cairo::Surface>,
        id: u64,
    ) -> gtk::TreeIter {
        let row = self.store.insert_after(parent, after);
        self.store.set(&row, &[(NAME, &name), (NODE, &id)]);
        if let Some(icon) = icon {
            self.store.set_value(&row, ICON, &icon.to_value());
        }
        row
    }

    /// Match a folder's rows to the disk. Surviving rows are kept, so open
    /// folders and the selection stay as they are.
    fn sync(&self, dir: &Path, parent: Option<&gtk::TreeIter>) {
        let stamp = Stamp::of(dir);
        let (entries, note) = match list(dir) {
            Ok((e, 0)) if e.is_empty() => (e, Some("Empty folder".into())),
            Ok((e, 0)) => (e, None),
            Ok((e, more)) => (e, Some(format!("{more} more not shown"))),
            Err(e) => (vec![], Some(format!("Cannot read this folder: {e}"))),
        };
        let wanted: HashSet<&Entry> = entries.iter().collect();
        let mut kept: HashMap<OsString, gtk::TreeIter> = HashMap::new();
        let mut stale = vec![];
        for i in 0..self.store.iter_n_children(parent) {
            let Some(row) = self.store.iter_nth_child(parent, i) else {
                break;
            };
            let entry = self.node(&row).and_then(|(path, dir)| {
                let name = path.file_name()?.to_owned();
                Some(Entry { name, dir })
            });
            match entry {
                Some(e) if wanted.contains(&e) => {
                    kept.insert(e.name, row);
                }
                e => stale.push((row, e)),
            }
        }
        // Add before removing: a folder left without rows would collapse.
        let mut last: Option<gtk::TreeIter> = None;
        for e in &entries {
            let row = kept.remove(&e.name).unwrap_or_else(|| {
                let id = {
                    let mut nodes = self.nodes.borrow_mut();
                    nodes.push((dir.join(&e.name), e.dir));
                    nodes.len() as u64 - 1
                };
                let icon = self.icons.get(Path::new(&e.name), e.dir);
                let name = shown(Path::new(&e.name));
                let row = self.add(parent, last.as_ref(), &name, icon, id);
                if e.dir {
                    self.add(Some(&row), None, "Loading…", None, NOTE);
                }
                row
            });
            last = Some(row);
        }
        if let Some(note) = note {
            self.add(parent, last.as_ref(), &note, None, NOTE);
        }
        let selected = self.selected();
        for (row, entry) in stale {
            if let Some(e) = entry.filter(|e| e.dir) {
                let gone = dir.join(e.name);
                self.loaded
                    .borrow_mut()
                    .retain(|p, _| !p.starts_with(&gone));
            }
            self.store.remove(&row);
        }
        if selected.is_some() && self.selected() != selected {
            // GTK selects the next row, which nobody chose to act on.
            self.tree.selection().unselect_all();
        }
        self.loaded.borrow_mut().insert(
            dir.into(),
            Loaded {
                stamp,
                row: parent.cloned(),
            },
        );
    }

    fn expand(&self, row: &gtk::TreeIter) {
        if let Some((path, true)) = self.node(row) {
            if !self.loaded.borrow().contains_key(&path) {
                self.sync(&path, Some(row));
            }
        }
    }

    /// Follow changes on disk to loaded folders and open files.
    fn poll(self: &Rc<Self>) {
        let mut dirs: Vec<PathBuf> = self.loaded.borrow().keys().cloned().collect();
        dirs.sort(); // Parents first: syncing one forgets removed children.
        for dir in dirs {
            let now = Stamp::of(&dir);
            let row = match self.loaded.borrow().get(&dir) {
                Some(l) if l.stamp != now => l.row,
                _ => continue,
            };
            self.sync(&dir, row.as_ref());
        }
        if let Some(tab) = self.current() {
            // Tables follow the window's width.
            let laid = tab.markdown.as_ref().filter(|m| m.tables.get());
            if laid.is_some_and(|m| m.columns.get() != self.columns(&tab)) {
                self.render(&tab);
            }
        }
        let tabs = self.tabs.borrow().clone();
        for tab in tabs {
            let now = Stamp::of(&tab.path());
            if tab.orphan.get() && now.is_some() {
                // Replaced rather than deleted, and nobody typed meanwhile.
                if matches!(read(&tab.path()).1, Content::Text { .. }) {
                    self.reload(&tab);
                    continue;
                }
                // Something without text took the name: keep the only copy.
                tab.orphan.set(false);
            }
            if tab.modified() {
                // Never replace unsaved text. Saving asks what to keep.
                let conflict = now != tab.stamp.get();
                if tab.conflict.replace(conflict) != conflict {
                    self.update_status();
                }
                continue;
            }
            if now == tab.stamp.get() {
                continue;
            }
            if now.is_none() {
                // This tab may hold the only copy: treat it as unsaved.
                tab.stamp.set(None);
                if tab.has_content() && !tab.latin1.get() {
                    tab.orphan.set(true);
                    tab.history.borrow_mut().mark_unsaved();
                    tab.buffer().set_modified(true);
                }
                self.update_status();
            } else {
                self.reload(&tab);
            }
        }
    }

    fn find(&self, forward: bool, typing: bool) {
        let query = self.entry.text();
        let style = self.entry.style_context();
        style.remove_class("error");
        let Some(tab) = self.current() else { return };
        if query.is_empty() {
            return;
        }
        let Some(view) = tab.shown_view() else {
            let tree = tab.json.as_ref().filter(|_| tab.has_content());
            if tree.is_some_and(|j| !j.find(&query, forward, typing)) {
                style.add_class("error");
            }
            return;
        };
        let buffer = view.buffer().expect("text views own a buffer");
        let (start, end) = buffer.selection_bounds().unwrap_or_else(|| {
            let at = buffer.iter_at_offset(buffer.cursor_position());
            (at, at)
        });
        let flags = gtk::TextSearchFlags::CASE_INSENSITIVE;
        let hit = if forward {
            // While typing, a longer query may still match in place.
            let from = if typing { &start } else { &end };
            from.forward_search(&query, flags, None)
                .or_else(|| buffer.start_iter().forward_search(&query, flags, None))
        } else {
            start
                .backward_search(&query, flags, None)
                .or_else(|| buffer.end_iter().backward_search(&query, flags, None))
        };
        if let Some((from, to)) = hit {
            buffer.select_range(&from, &to);
            if let Some(mark) = buffer.get_insert() {
                view.scroll_to_mark(&mark, 0.15, false, 0., 0.);
            }
        } else {
            style.add_class("error");
        }
    }

    fn end_search(&self) {
        self.search.set_search_mode(false);
        if let Some(tab) = self.current() {
            tab.focus();
        }
    }

    fn key(self: &Rc<Self>, key: gdk::keys::Key, state: gdk::ModifierType) -> glib::Propagation {
        use gdk::keys::constants as k;
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        match key {
            k::f | k::F if ctrl => {
                if self.current().is_some_and(|t| t.has_content()) {
                    self.search.set_search_mode(true);
                    self.entry.grab_focus();
                }
            }
            k::w | k::W if ctrl => {
                if let Some(tab) = self.current() {
                    self.request_close(&tab);
                }
            }
            k::s | k::S if ctrl => {
                if let Some(tab) = self.current().filter(|t| t.modified()) {
                    self.save(&tab);
                }
            }
            k::z | k::Z | k::y | k::Y if ctrl => match self.current() {
                Some(tab) if tab.view.is_editable() && tab.view.has_focus() => {
                    tab.step(!shift && matches!(key, k::z | k::Z));
                }
                _ => return glib::Propagation::Proceed,
            },
            // Text views would take these for horizontal scrolling.
            k::Page_Up | k::KP_Page_Up if ctrl => self.notebook.prev_page(),
            k::Page_Down | k::KP_Page_Down if ctrl => self.notebook.next_page(),
            k::Delete | k::KP_Delete if self.tree.has_focus() => self.ask_delete(),
            k::e | k::E if ctrl => {
                if let Some(tab) = self.current() {
                    self.set_mode(!tab.source.get());
                }
            }
            k::F2 => self.ask_move(),
            k::F3 if self.search.is_search_mode() => self.find(!shift, false),
            k::Return | k::KP_Enter if self.entry.has_focus() => self.find(!shift, false),
            k::Escape if self.search.is_search_mode() => self.end_search(),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }
}

fn build(app: &gtk::Application, root: &Path) -> Rc<Ui> {
    let name = shown(Path::new(root.file_name().unwrap_or(root.as_os_str())));
    let window = gtk::ApplicationWindow::new(app);
    let title = format!("Varanda · Explorer · {name}");
    window.set_title(&title);
    let bar = gtk::HeaderBar::new();
    bar.set_title(Some(&title));
    bar.set_subtitle(Some(&shown(root)));
    bar.set_show_close_button(true);
    bar.set_decoration_layout(Some(":minimize,maximize,close"));
    let modes = gtk::Box::new(Horizontal, 0);
    class(&modes, "linked");
    let viewer = gtk::RadioButton::with_label("Viewer");
    let editor = gtk::RadioButton::with_label_from_widget(&viewer, "Editor");
    for (button, tip) in [
        (&viewer, "Read the rendered file (Ctrl+E)"),
        (&editor, "Edit the text (Ctrl+E)"),
    ] {
        button.set_mode(false);
        button.set_focus_on_click(false);
        button.set_tooltip_text(Some(tip));
        button.show();
        modes.add(button);
    }
    modes.set_no_show_all(true);
    bar.pack_end(&modes);
    let external = gtk::Button::with_label("↗");
    external.set_tooltip_text(Some("Open this file in its default program"));
    external.set_focus_on_click(false);
    external.set_no_show_all(true);
    bar.pack_end(&external);
    window.set_titlebar(Some(&bar));
    geometry(&window, &crate::base().join("files.size"));

    let store = gtk::TreeStore::new(&[
        glib::Type::STRING,
        gtk::cairo::Surface::static_type(),
        glib::Type::U64,
    ]);
    let tree = gtk::TreeView::with_model(&store);
    tree.set_headers_visible(false);
    tree.set_activate_on_single_click(true);
    tree.set_search_column(NAME as i32);
    let column = gtk::TreeViewColumn::new();
    let icon = gtk::CellRendererPixbuf::new();
    column.set_spacing(6);
    TreeViewColumnExt::pack_start(&column, &icon, false);
    TreeViewColumnExt::add_attribute(&column, &icon, "surface", ICON as i32);
    let label = gtk::CellRendererText::new();
    TreeViewColumnExt::pack_start(&column, &label, true);
    TreeViewColumnExt::add_attribute(&column, &label, "text", NAME as i32);
    tree.append_column(&column);

    let notebook = gtk::Notebook::new();
    notebook.set_scrollable(true);
    notebook.set_show_border(false);
    let entry = gtk::SearchEntry::new();
    entry.set_width_chars(36);
    entry.set_placeholder_text(Some("Find · Enter next · Shift+Enter previous"));
    let search = gtk::SearchBar::new();
    search.add(&entry);
    search.connect_entry(&entry);
    let content = gtk::Box::new(Vertical, 0);
    content.add(&search);
    content.pack_start(&notebook, true, true, 0);

    let panes = gtk::Paned::new(Horizontal);
    let side = scrolled(&tree);
    side.set_size_request(140, -1);
    panes.pack1(&side, false, false);
    panes.pack2(&content, true, false);
    panes.set_position(260);
    let status = gtk::Label::new(None);
    status.set_xalign(0.);
    status.set_ellipsize(pango::EllipsizeMode::Middle);
    class(&status, "status");
    let all = gtk::Box::new(Vertical, 0);
    class(&all, "files");
    all.pack_start(&panes, true, true, 0);
    all.add(&status);
    window.add(&all);

    let ui = Rc::new(Ui {
        root: root.into(),
        store,
        icons: Icons::new(window.scale_factor()),
        tree,
        nodes: RefCell::default(),
        loaded: RefCell::default(),
        notebook,
        tabs: RefCell::default(),
        status,
        search,
        entry,
        menu: gtk::Menu::new(),
        external,
        modes,
        viewer,
        editor,
        target: RefCell::default(),
    });
    ui.sync(root, None);
    ui.update_status();

    let u = Rc::downgrade(&ui);
    window.connect_delete_event(move |_, _| {
        let Some(ui) = u.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let tabs = ui.tabs.borrow().clone();
        if ui.settle(&tabs) {
            glib::Propagation::Proceed
        } else {
            glib::Propagation::Stop
        }
    });
    let u = Rc::downgrade(&ui);
    ui.tree.connect_test_expand_row(move |_, row, _| {
        if let Some(ui) = u.upgrade() {
            ui.expand(row);
        }
        glib::Propagation::Proceed
    });
    let u = Rc::downgrade(&ui);
    ui.tree.connect_row_activated(move |tree, path, _| {
        let Some(ui) = u.upgrade() else { return };
        let node = ui.store.iter(path).and_then(|row| ui.node(&row));
        match node {
            Some((_, true)) if tree.row_expanded(path) => {
                tree.collapse_row(path);
            }
            Some((_, true)) => {
                tree.expand_row(path, false);
            }
            Some((file, false)) => ui.open(&file, false),
            None => {}
        }
    });
    let u = Rc::downgrade(&ui);
    ui.editor.connect_toggled(move |editor| {
        if let Some(ui) = u.upgrade() {
            ui.set_mode(editor.is_active());
        }
    });
    let u = Rc::downgrade(&ui);
    ui.external.connect_clicked(move |_| {
        let Some(ui) = u.upgrade() else { return };
        if let Some(tab) = ui.current() {
            ui.open_outside(&tab.path());
        }
    });
    for (label, new_tab) in [("Open", false), ("Open in new tab", true)] {
        let item = gtk::MenuItem::with_label(label);
        let u = Rc::downgrade(&ui);
        item.connect_activate(move |_| {
            let Some(ui) = u.upgrade() else { return };
            let file = ui.target.borrow().clone();
            if let Some(file) = file {
                ui.open(&file, new_tab);
            }
        });
        ui.menu.append(&item);
    }
    for (label, icon, folder) in [
        ("New file…", "document-new-symbolic", false),
        ("New folder…", "folder-new-symbolic", true),
    ] {
        let item = gtk::MenuItem::with_label(label);
        let u = Rc::downgrade(&ui);
        item.connect_activate(move |_| {
            if let Some(ui) = u.upgrade() {
                ui.ask_new(folder);
            }
        });
        ui.menu.append(&item);
        let button = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
        button.set_tooltip_text(Some(label));
        button.set_focus_on_click(false);
        let u = Rc::downgrade(&ui);
        button.connect_clicked(move |_| {
            if let Some(ui) = u.upgrade() {
                ui.ask_new(folder);
            }
        });
        bar.pack_start(&button);
    }
    let rename = gtk::MenuItem::with_label("Rename or move…");
    let u = Rc::downgrade(&ui);
    rename.connect_activate(move |_| {
        if let Some(ui) = u.upgrade() {
            ui.ask_move();
        }
    });
    // After the four items above come those that need a selected row.
    let outside = gtk::MenuItem::with_label("Open in default program");
    let u = Rc::downgrade(&ui);
    outside.connect_activate(move |_| {
        let Some(ui) = u.upgrade() else { return };
        if let Some((path, _)) = ui.selected() {
            ui.open_outside(&path);
        }
    });
    ui.menu.append(&outside);
    ui.menu.append(&rename);
    let delete = gtk::MenuItem::with_label("Move to trash…");
    let u = Rc::downgrade(&ui);
    delete.connect_activate(move |_| {
        if let Some(ui) = u.upgrade() {
            ui.ask_delete();
        }
    });
    ui.menu.append(&delete);
    let button = gtk::Button::from_icon_name(Some("user-trash-symbolic"), gtk::IconSize::Button);
    button.set_tooltip_text(Some("Move the selected item to the trash (Delete)"));
    button.set_focus_on_click(false);
    button.set_sensitive(false);
    let u = Rc::downgrade(&ui);
    button.connect_clicked(move |_| {
        if let Some(ui) = u.upgrade() {
            ui.ask_delete();
        }
    });
    let u = Rc::downgrade(&ui);
    ui.tree.selection().connect_changed({
        let button = button.clone();
        move |_| {
            if let Some(ui) = u.upgrade() {
                button.set_sensitive(ui.selected().is_some());
            }
        }
    });
    bar.pack_start(&button);
    ui.menu.show_all();
    ui.menu.set_attach_widget(Some(&ui.tree));
    let u = Rc::downgrade(&ui);
    ui.tree.connect_button_press_event(move |tree, event| {
        if event.button() != 3 {
            return glib::Propagation::Proceed;
        }
        let (x, y) = event.position();
        if let Some(ui) = u.upgrade() {
            let file = match tree.path_at_pos(x as i32, y as i32) {
                Some((Some(path), ..)) => ui.offer(&path),
                // Below the last row: the project root.
                _ => {
                    tree.selection().unselect_all();
                    false
                }
            };
            for item in ui.menu.children().iter().take(2) {
                item.set_visible(file);
            }
            for item in ui.menu.children().iter().skip(4) {
                item.set_visible(ui.selected().is_some());
            }
            ui.menu.popup_at_pointer(Some(event));
        }
        glib::Propagation::Stop
    });
    let u = Rc::downgrade(&ui);
    // After the default handler, so the current page is already the new one.
    ui.notebook.connect_local("switch-page", true, move |_| {
        if let Some(ui) = u.upgrade() {
            ui.update_status();
        }
        None
    });
    let u = Rc::downgrade(&ui);
    ui.entry.connect_changed(move |_| {
        if let Some(ui) = u.upgrade() {
            ui.find(true, true);
        }
    });
    let u = Rc::downgrade(&ui);
    window.connect_key_press_event(move |_, key| match u.upgrade() {
        Some(ui) => ui.key(key.keyval(), key.state()),
        None => glib::Propagation::Proceed,
    });
    let u = Rc::downgrade(&ui);
    glib::timeout_add_local(Duration::from_secs(1), move || match u.upgrade() {
        Some(ui) => {
            ui.poll();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    window.show_all();
    ui.tree.grab_focus();
    ui
}

/// One window per project: opening it again raises the existing one.
pub fn window(root: &Path) -> Result<()> {
    let root =
        std::fs::canonicalize(root).map_err(|e| format!("Cannot open {}: {e}", root.display()))?;
    if !root.is_dir() {
        return Err(format!("{} is not a folder.", root.display()));
    }
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    let id = format!("org.varanda.Files.P{:016x}", hash.finish());
    let app = gtk::Application::new(Some(&id), gio::ApplicationFlags::empty());
    let open: RefCell<Option<Rc<Ui>>> = RefCell::default();
    app.connect_activate(move |app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let css = gtk::CssProvider::new();
        if css.load_from_data(include_bytes!("style.css")).is_ok() {
            if let Some(screen) = gdk::Screen::default() {
                let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
                gtk::StyleContext::add_provider_for_screen(&screen, &css, priority);
            }
        }
        open.replace(Some(build(app, &root)));
    });
    if app.run_with_args(&["varanda"]) == glib::ExitCode::SUCCESS {
        Ok(())
    } else {
        Err("Unable to open the Explorer window.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};

    fn settle(ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            while gtk::events_pending() {
                gtk::main_iteration();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn snapshot(app: &gtk::Application, shot: &std::ffi::OsStr) {
        let window = app.active_window().unwrap();
        let (w, h) = (window.allocated_width(), window.allocated_height());
        let surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, w, h).unwrap();
        window.draw(&gtk::cairo::Context::new(&surface).unwrap());
        gdk::pixbuf_get_from_surface(&surface, 0, 0, w, h)
            .unwrap()
            .savev(shot, "png", &[])
            .unwrap();
    }

    /// Click the other mode.
    fn flip(ui: &Rc<Ui>) {
        let edit = !ui.current().unwrap().source.get();
        let button = if edit { &ui.editor } else { &ui.viewer };
        button.clicked();
        assert_eq!(ui.current().unwrap().source.get(), edit);
    }

    fn rows(ui: &Ui, parent: Option<&gtk::TreeIter>) -> Vec<String> {
        (0..ui.store.iter_n_children(parent))
            .map(|i| {
                let row = ui.store.iter_nth_child(parent, i).unwrap();
                ui.store.value(&row, NAME as i32).get().unwrap()
            })
            .collect()
    }

    /// Run through tests/files.sh, which provides a private display and HOME.
    #[test]
    #[ignore = "needs a GTK display: run tests/files.sh"]
    fn window_follows_the_project() {
        let root = PathBuf::from(std::env::var_os("VARANDA_FILES_TEST").unwrap());
        for d in ["src/a", "src/b", "empty"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        let body: String = (1..=400)
            .map(|n| format!("fn item_{n}() {{ let olá = \"{n}\"; }} // note\n"))
            .collect();
        fs::write(root.join("src/a/mod.rs"), &body).unwrap();
        fs::write(root.join("src/b/mod.rs"), "mod b;\n").unwrap();
        for f in [
            "analysis.R",
            "app.py",
            "app.ts",
            "Cargo.toml",
            "Dockerfile",
            "notes",
            "query.sql",
            "README.md",
            "table.csv",
        ] {
            fs::write(root.join("src/a").join(f), "").unwrap();
        }
        fs::write(root.join("logo.png"), b"\x89PNG\0").unwrap();
        gtk::init().unwrap();
        let app = gtk::Application::new(None, gio::ApplicationFlags::NON_UNIQUE);
        app.register(gio::Cancellable::NONE).unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(include_bytes!("style.css")).unwrap();
        gtk::StyleContext::add_provider_for_screen(
            &gdk::Screen::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let ui = build(&app, &root);
        settle(300);
        assert_eq!(rows(&ui, None), ["empty", "src", "logo.png"]);
        let first = ui.store.iter_first().unwrap();
        let icon: Option<gtk::cairo::Surface> = ui.store.value(&first, ICON as i32).get().unwrap();
        assert!(icon.is_some());

        // A click activates the row: folders open, files show their text.
        let click = |path: &str| {
            let path = gtk::TreePath::from_string(path);
            ui.tree.row_activated(&path, &ui.tree.column(0).unwrap());
            settle(100);
        };
        click("0");
        click("1");
        click("1:0");
        click("1:0:5");
        let src = ui.store.iter_nth_child(None, 1).unwrap();
        assert_eq!(rows(&ui, Some(&src)), ["a", "b"]);
        let tab = ui.current().unwrap();
        assert_eq!(text(&tab.buffer()), body);
        // Plain text has nothing to render: no modes, ready to type.
        assert!(tab.view.is_editable() && !tab.modified());
        assert!(!ui.modes.is_visible() && ui.external.is_visible());
        ui.set_mode(true);
        assert!(!tab.source.get());
        settle(1500);
        assert_eq!(*tab.language.borrow(), "Rust");
        assert!(!tab.buffer().iter_at_offset(0).tags().is_empty());

        // Search wraps and selects.
        ui.search.set_search_mode(true);
        ui.entry.set_text("ITEM_300");
        settle(300);
        let (from, _) = tab.buffer().selection_bounds().unwrap();
        assert_eq!(from.line(), 299);
        let scroll = tab.view.visible_rect().y();
        assert!(scroll > 0);

        // An edit on disk shows up without moving the view.
        fs::write(
            root.join("src/a/mod.rs"),
            body.replace("item_2()", "early()")
                .replace("item_301()", "changed()"),
        )
        .unwrap();
        fs::write(root.join("src/new.rs"), "").unwrap();
        fs::remove_dir_all(root.join("src/b")).unwrap();
        settle(2500);
        assert!(text(&tab.buffer()).contains("fn changed()"));
        assert_eq!(tab.view.visible_rect().y(), scroll);
        let (from, _) = tab.buffer().selection_bounds().unwrap();
        assert_eq!(from.line(), 299);
        assert_eq!(rows(&ui, Some(&src)), ["a", "new.rs"]);
        let open = gtk::TreePath::from_string("1:0");
        assert!(ui.tree.row_expanded(&open), "folders stay open");

        // Same file, same tab. Equal names gain their folder.
        click("1:0:5");
        assert_eq!(ui.notebook.n_pages(), 1);
        fs::create_dir(root.join("src/b")).unwrap();
        fs::write(root.join("src/b/mod.rs"), "mod b;\n").unwrap();
        ui.open(&root.join("src/b/mod.rs"), true);
        assert_eq!(tab.title.text(), "a/mod.rs");
        fs::remove_file(root.join("src/b/mod.rs")).unwrap();
        settle(1500);
        assert!(ui.status.text().contains("No longer on disk"));
        assert_eq!(text(&ui.current().unwrap().buffer()), "mod b;\n");
        ui.close(&ui.current().unwrap());
        assert_eq!(tab.title.text(), "mod.rs");
        settle(100);
        assert!(!tab.title.layout().unwrap().is_ellipsized());
        // A click reuses the current tab. The menu opens another one.
        click("1:1");
        assert_eq!(ui.notebook.n_pages(), 1);
        click("1:2");
        assert_eq!(ui.notebook.n_pages(), 1);
        assert_eq!(ui.current().unwrap().path(), root.join("src/new.rs"));
        let menu = |path: &str, item: usize| {
            assert!(ui.offer(&gtk::TreePath::from_string(path)));
            let item = ui.menu.children()[item].clone();
            item.downcast::<gtk::MenuItem>().unwrap().activate();
            settle(100);
        };
        assert!(!ui.offer(&gtk::TreePath::from_string("1")), "folders");
        menu("1:0:5", 0);
        assert_eq!(ui.notebook.n_pages(), 1);
        let tab = ui.current().unwrap();
        settle(300);
        ui.search.set_search_mode(true);
        ui.entry.set_text("");
        ui.entry.set_text("ITEM_300");
        menu("2", 1);
        assert_eq!(ui.notebook.n_pages(), 2);
        assert_eq!(ui.notebook.page_num(&tab.page), Some(0));
        assert!(!ui.current().unwrap().is_text());
        click("1:0:5");
        assert_eq!(ui.notebook.n_pages(), 2, "open files keep their tab");
        click("2");

        // New entries appear selected in the tree, and files open.
        ui.tree.selection().unselect_all();
        assert_eq!(ui.place(), root);
        ui.offer(&gtk::TreePath::from_string("1:0:0"));
        assert_eq!(ui.place(), root.join("src/a"));
        ui.make(&root.join("empty"), "made", true).unwrap();
        assert_eq!(ui.place(), root.join("empty/made"));
        ui.make(&root.join("empty/made"), "new.json", false)
            .unwrap();
        assert_eq!(
            ui.current().unwrap().path(),
            root.join("empty/made/new.json")
        );
        assert!(ui.make(&root.join("empty"), "made", false).is_err());

        // Deleting goes to the trash and spares unsaved text.
        let doomed = root.join("doomed");
        fs::create_dir(&doomed).unwrap();
        fs::write(doomed.join("clean.txt"), "clean").unwrap();
        fs::write(doomed.join("dirty.txt"), "dirty").unwrap();
        let before = ui.current().unwrap();
        ui.open(&doomed.join("clean.txt"), true);
        ui.open(&doomed.join("dirty.txt"), true);
        let dirty = ui.current().unwrap();
        dirty.buffer().insert_at_cursor("typed ");
        let pages = ui.notebook.n_pages();
        ui.discard(&doomed, false).unwrap();
        assert!(!doomed.exists());
        assert!(!rows(&ui, None).contains(&"doomed".to_owned()));
        assert_eq!(ui.notebook.n_pages(), pages - 1);
        assert_eq!(text(&dirty.buffer()), "typed dirty");
        let trash = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
        let kept = trash.join("Trash/files/doomed/clean.txt");
        assert_eq!(fs::read(kept).unwrap(), b"clean");
        ui.close(&dirty);
        ui.notebook
            .set_current_page(ui.notebook.page_num(&before.page));

        // Renaming: tabs follow with their text, saved or not.
        let before = ui.current().unwrap();
        fs::create_dir_all(root.join("old/sub")).unwrap();
        fs::write(root.join("old/sub/a.txt"), "# a").unwrap();
        fs::write(root.join("old/b.txt"), "b").unwrap();
        ui.open(&root.join("old/sub/a.txt"), true);
        let a = ui.current().unwrap();
        a.buffer().insert_at_cursor("new ");
        ui.open(&root.join("old/b.txt"), true);
        settle(200);
        let pages = ui.notebook.n_pages();
        assert!(ui.relocate(&root.join("old"), "src").is_err());
        ui.relocate(&root.join("old"), "moved").unwrap();
        settle(1300);
        assert_eq!(a.path(), root.join("moved/sub/a.txt"));
        assert!(a.modified() && !a.conflict.get());
        assert_eq!(ui.place(), root.join("moved"));
        a.save(false).unwrap();
        assert!(!root.join("old").exists());
        assert_eq!(fs::read(root.join("moved/sub/a.txt")).unwrap(), b"new # a");
        // Another extension means another view, in the same place.
        let place = ui.notebook.page_num(&a.page);
        ui.relocate(&a.path(), "moved/a.md").unwrap();
        settle(500);
        assert_eq!(ui.notebook.n_pages(), pages);
        let moved = ui.tabs_in(&root.join("moved/a.md")).remove(0);
        assert!(moved.markdown.is_some());
        assert_eq!(ui.notebook.page_num(&moved.page), place);
        for tab in ui.tabs_in(&root.join("moved")) {
            ui.close(&tab);
        }
        fs::remove_dir_all(root.join("moved")).unwrap();
        ui.notebook
            .set_current_page(ui.notebook.page_num(&before.page));

        // A relative link leads elsewhere from another folder: no stale text.
        for (dir, body) in [("one", "first"), ("two", "second")] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("t.txt"), body).unwrap();
        }
        std::os::unix::fs::symlink("t.txt", root.join("one/link.txt")).unwrap();
        ui.open(&root.join("one/link.txt"), true);
        let link = ui.current().unwrap();
        ui.relocate(&root.join("one/link.txt"), "two/").unwrap();
        settle(300);
        assert_eq!(text(&link.buffer()), "second");
        link.buffer().insert_at_cursor("mine ");
        ui.relocate(&root.join("two/link.txt"), "one/").unwrap();
        assert_eq!(link.save(false), Err(Unsaved::Changed));
        assert_eq!(fs::read(root.join("one/t.txt")).unwrap(), b"first");
        ui.close(&link);
        fs::remove_dir_all(root.join("one")).unwrap();
        fs::remove_dir_all(root.join("two")).unwrap();
        ui.notebook
            .set_current_page(ui.notebook.page_num(&before.page));

        // The default program gets the path itself. Failures are reported.
        let odd = root.join("a b $(x)%20.pdf");
        fs::write(&odd, b"%PDF\0").unwrap();
        ui.open(&odd, true);
        let pdf = ui.current().unwrap();
        assert!(ui.external.is_visible() && !ui.modes.is_visible());
        ui.external.clicked();
        assert!(ui.status.text().contains("default program"));
        settle(500);
        let log = root.parent().unwrap().join("opened");
        assert_eq!(
            fs::read_to_string(&log).unwrap(),
            format!("{}\n", shown(&odd))
        );
        ui.close(&pdf);
        fs::remove_file(&odd).unwrap();
        ui.poll();
        ui.show_in_tree(&root.join("src"));
        let item = ui.menu.children()[4].clone();
        item.downcast::<gtk::MenuItem>().unwrap().activate();
        settle(500);
        let last = fs::read_to_string(&log).unwrap();
        assert_eq!(last.lines().last(), Some(shown(&root.join("src")).as_str()));
        ui.open_outside(&root.join("refused"));
        settle(500);
        assert_eq!(ui.status.text(), "No program could open refused");
        settle(4000);
        assert!(!ui.status.text().contains("refused"), "messages pass");
        ui.notebook
            .set_current_page(ui.notebook.page_num(&before.page));

        // JSON opens as a tree. Broken files show their source and the line.
        settle(400);
        let json = ui.current().unwrap();
        assert!(json.is_text() && ui.status.text().contains("Invalid JSON at line 1"));
        fs::write(
            json.path(),
            r#"{"name": "varanda", "version": 1.10, "tags": ["tmux", "gtk"], "ok": true, "nested": {"deep": null}}"#,
        )
        .unwrap();
        settle(1600);
        assert!(json.is_text(), "a new file stays ready for typing");
        flip(&ui);
        assert!(!json.is_text() && ui.modes.is_visible());
        ui.search.set_search_mode(true);
        ui.entry.set_text("deep");
        settle(200);
        assert!(
            ui.status.text().contains(".nested.deep"),
            "{}",
            ui.status.text()
        );
        if let Some(shot) = std::env::var_os("VARANDA_JSON_SHOT") {
            snapshot(&app, &shot);
        }
        flip(&ui);
        assert!(json.is_text());
        super::super::json_view::exercise();
        ui.entry.set_text("ITEM_300");
        ui.close(&json);
        fs::remove_dir_all(root.join("empty/made")).unwrap();
        ui.open(&root.join("logo.png"), true);

        // Editing: undo, saving, and no silent loss on either side.
        let path = root.join("edit.py");
        fs::write(&path, "def f():\r\n  pass\r\n").unwrap();
        ui.open(&path, true);
        settle(300);
        let edit = ui.current().unwrap();
        let buffer = edit.buffer();
        let end = |b: &gtk::TextBuffer| b.place_cursor(&b.end_iter());
        buffer.place_cursor(&buffer.iter_at_offset(16));
        edit.new_line();
        buffer.insert_at_cursor("return 1");
        assert!(edit.modified() && edit.title.text().starts_with('●'));
        edit.step(true);
        edit.step(true);
        assert!(!edit.modified(), "undo returns to the saved text");
        edit.step(false);
        edit.step(false);
        let control = gdk::ModifierType::CONTROL_MASK;
        let _ = ui.key(gdk::keys::constants::s, control);
        assert!(!edit.modified());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "def f():\r\n  pass\r\n  return 1\r\n"
        );
        settle(1300);
        buffer.select_range(&buffer.start_iter(), &buffer.end_iter());
        edit.indent(true);
        assert!(text(&buffer).starts_with("  def f():\r\n    pass"));
        edit.indent(false);
        assert!(text(&buffer).starts_with("def f():\r\n  pass"));
        // Another program writes while there are unsaved edits.
        end(&buffer);
        buffer.insert_at_cursor("mine");
        fs::write(&path, "theirs").unwrap();
        settle(1500);
        assert!(text(&buffer).ends_with("mine"));
        assert!(ui.status.text().contains("Also changed on disk"));
        assert_eq!(edit.save(false), Err(Unsaved::Changed));
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        // A click keeps the unsaved tab and opens another.
        let pages = ui.notebook.n_pages();
        ui.open(&root.join("src/a/app.py"), false);
        assert_eq!(ui.notebook.n_pages(), pages + 1);
        ui.close(&ui.current().unwrap());
        edit.save(true).unwrap();
        assert!(fs::read_to_string(&path).unwrap().ends_with("mine"));
        // Real dialogs: one question may lead to another, and none stays.
        fn dialogs() -> Vec<gtk::MessageDialog> {
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::MessageDialog>().ok())
                .filter(|d| d.is_visible())
                .collect()
        }
        fs::write(root.join("asked.txt"), "one").unwrap();
        ui.open(&root.join("asked.txt"), true);
        let asked = ui.current().unwrap();
        asked.buffer().insert_at_cursor("mine ");
        fs::write(root.join("asked.txt"), "someone else").unwrap();
        let answers = Rc::new(Cell::new(0));
        let count = answers.clone();
        let robot = glib::timeout_add_local(Duration::from_millis(150), move || {
            if let Some(d) = dialogs().first() {
                count.set(count.get() + 1);
                d.response(gtk::ResponseType::Accept);
            }
            glib::ControlFlow::Continue
        });
        ui.request_close(&asked);
        robot.remove();
        settle(300);
        assert_eq!(answers.get(), 2, "save, then overwrite");
        assert!(dialogs().is_empty(), "no question stays on screen");
        assert_eq!(fs::read(root.join("asked.txt")).unwrap(), b"mine one");
        assert!(ui.tabs_in(&root.join("asked.txt")).is_empty());

        // Losing the selected row selects nothing else.
        ui.poll();
        ui.show_in_tree(&root.join("asked.txt"));
        assert!(ui.selected().is_some());
        fs::remove_file(root.join("asked.txt")).unwrap();
        ui.poll();
        assert_eq!(ui.selected(), None);
        // The note inside an empty folder stands for that folder.
        fs::create_dir(root.join("void")).unwrap();
        ui.poll();
        ui.show_in_tree(&root.join("void"));
        let (_, row) = ui.tree.selection().selected().unwrap();
        ui.tree.expand_row(&ui.store.path(&row).unwrap(), false);
        ui.tree
            .selection()
            .select_iter(&ui.store.iter_children(Some(&row)).unwrap());
        assert!(ui.selected().is_none() && ui.place() == root.join("void"));
        fs::remove_dir(root.join("void")).unwrap();
        ui.notebook
            .set_current_page(ui.notebook.page_num(&edit.page));

        // Deleted on disk: the tab holds the only copy, so nothing drops it.
        let last = fs::read_to_string(&path).unwrap();
        let held = text(&buffer);
        fs::remove_file(&path).unwrap();
        settle(1500);
        assert!(edit.modified() && ui.status.text().contains("No longer on disk"));
        assert!(ui.make(&root, "edit.py", false).is_err());
        ui.open(&root.join("src/a/app.py"), false);
        assert_eq!(ui.notebook.n_pages(), pages + 1);
        ui.close(&ui.current().unwrap());
        // A folder takes the name: the text stays.
        fs::create_dir(&path).unwrap();
        settle(1500);
        assert!(edit.modified() && edit.has_content() && text(&buffer) == held);
        fs::remove_dir(&path).unwrap();
        fs::write(&path, &last).unwrap();
        ui.reload(&edit);
        fs::remove_file(&path).unwrap();
        settle(1500);
        assert!(edit.modified());
        // Replaced by another program, as some editors do: just reload.
        fs::write(&path, "back").unwrap();
        settle(1500);
        assert!(!edit.modified() && text(&buffer) == "back");
        fs::remove_file(&path).unwrap();
        settle(1500);
        edit.save(false).unwrap();
        assert!(!edit.modified() && fs::read(&path).unwrap() == b"back" && !last.is_empty());
        ui.close(&edit);
        fs::remove_file(&path).unwrap();

        // Rendered views follow undo, also back to the saved text.
        let path = root.join("undo.md");
        fs::write(&path, "original").unwrap();
        ui.open(&path, true);
        settle(400);
        let note = ui.current().unwrap();
        flip(&ui);
        note.buffer().place_cursor(&note.buffer().start_iter());
        note.buffer().insert_at_cursor("EDITED ");
        flip(&ui);
        settle(400);
        flip(&ui);
        note.step(true);
        assert!(!note.modified());
        flip(&ui);
        settle(400);
        let view = note.shown_view().unwrap().buffer().unwrap();
        assert_eq!(text(&view), "original\n");
        ui.close(&note);
        fs::remove_file(&path).unwrap();
        ui.open(&root.join("logo.png"), true);

        // Markdown is rendered, its links work and the source stays one
        // click away.
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(
            root.join("docs/more info.md"),
            format!(
                "# Other\n\n{}## Deep part\n\n{}",
                "Some words here.\n\n".repeat(300),
                "end\n\n".repeat(80)
            ),
        )
        .unwrap();
        fs::write(root.join("outside"), "").unwrap();
        fs::write(
            root.join("guide.md"),
            "# Guide\n\nA **bold** word and\na [link](docs/more%20info.md#deep-part).\n\n- one\n- two\n  - three with `code`\n\n> quoted\n\n| Name | Value |\n| --- | ---: |\n| x | 1 |\n\n```rust\nfn main() {}\n```\n",
        )
        .unwrap();
        ui.open(&root.join("guide.md"), true);
        settle(800);
        let guide = ui.current().unwrap();
        let shown_text = || {
            text(
                &ui.current()
                    .unwrap()
                    .shown_view()
                    .unwrap()
                    .buffer()
                    .unwrap(),
            )
        };
        assert!(shown_text().starts_with("Guide\n\nA bold word and a link.\n"));
        assert!(ui.modes.is_visible());
        if let Some(shot) = std::env::var_os("VARANDA_MARKDOWN_SHOT") {
            snapshot(&app, &shot);
        }
        // The copy button, found where it is drawn.
        let m = guide.markdown.as_ref().unwrap();
        let (at, _, code) = m.copies.borrow()[0].clone();
        assert_eq!(code, "fn main() {}");
        let buffer = m.view.buffer().unwrap();
        let place = m.view.iter_location(&buffer.iter_at_offset(at + 3));
        let (x, y) = m.view.buffer_to_window_coords(
            gtk::TextWindowType::Text,
            place.x() + place.width() / 2,
            place.y() + place.height() / 2,
        );
        assert_eq!(m.hit((x.into(), y.into())).1, Some((at, code.clone())));
        // The language at the left and the button at the right, in any width.
        let window = m
            .view
            .toplevel()
            .unwrap()
            .downcast::<gtk::Window>()
            .unwrap();
        let (width, height) = window.size();
        for change in [0, 180, 0] {
            window.resize(width + change, height);
            settle(400);
            let spot = |at| m.view.iter_location(&buffer.iter_at_offset(at));
            let (language, button) = (spot(at - 5), spot(at));
            let last = spot(at + 7);
            assert_eq!(window.size().0, width + change);
            assert_eq!((language.x(), language.y()), (MARGIN + 14, button.y()));
            let gap = m.view.visible_rect().width() - MARGIN - last.x() - last.width();
            assert!((0..=3).contains(&gap), "{gap} at {change}");
        }
        let before = text(&buffer);
        m.copy(at, &code);
        assert!(text(&buffer).contains(markdown::COPIED));
        let tags = |at| buffer.iter_at_offset(at).tags().len();
        assert_eq!(tags(at), 2);
        let copied = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).wait_for_text();
        assert_eq!(copied.as_deref(), Some("fn main() {}"));
        settle(1700);
        assert_eq!((text(&buffer), tags(at)), (before, 2));
        flip(&ui);
        assert!(guide.is_text() && shown_text().starts_with("# Guide"));
        flip(&ui);
        fs::write(root.join("guide.md"), "# Changed\n").unwrap();
        settle(1800);
        assert_eq!(shown_text(), "Changed\n\n");
        for (link, reason) in [
            ("../../etc/passwd", "not found"),
            ("missing.md", "not found"),
            ("docs", "folder"),
            ("mailto:a@b.c", "Only web"),
        ] {
            ui.follow(&guide, link, false);
            assert!(ui.status.text().contains(reason), "{}", ui.status.text());
        }
        assert!(local(&root, &guide.path(), "/../../../../../etc/passwd").is_err());
        let pages = ui.notebook.n_pages();
        ui.follow(&guide, "docs/more%20info.md#deep-part", false);
        settle(500);
        assert_eq!(ui.notebook.n_pages(), pages);
        let other = ui.current().unwrap();
        assert_eq!(other.path(), root.join("docs/more info.md"));
        let buffer = other.shown_view().unwrap().buffer().unwrap();
        settle(1000);
        let at = buffer.iter_at_offset(buffer.cursor_position());
        assert!(text(&buffer)[..].contains("Deep part") && at.line() > 300);
        let view = other.shown_view().unwrap();
        let (seen, y) = (view.visible_rect(), view.iter_location(&at).y());
        assert!(
            (seen.y()..seen.y() + seen.height()).contains(&y),
            "{seen:?} {y}"
        );
        ui.close(&other);
        fs::remove_dir_all(root.join("docs")).unwrap();
        fs::remove_file(root.join("guide.md")).unwrap();
        fs::remove_file(root.join("outside")).unwrap();
        ui.notebook.set_current_page(Some(1));
        settle(1200);

        let page = |key| {
            let _ = ui.key(key, gdk::ModifierType::CONTROL_MASK);
            ui.notebook.current_page()
        };
        assert_eq!(page(gdk::keys::constants::Page_Up), Some(0));
        assert_eq!(page(gdk::keys::constants::Page_Down), Some(1));
        assert_eq!(page(gdk::keys::constants::Page_Up), Some(0));

        // A file that starts empty opens at its first line.
        ui.open(&root.join("src/new.rs"), true);
        fs::write(root.join("src/new.rs"), "a\nb\n").unwrap();
        settle(1500);
        let filled = ui.current().unwrap();
        assert_eq!(filled.buffer().cursor_position(), 0);
        ui.close(&filled);

        ui.notebook.set_current_page(Some(0));
        settle(500);
        assert!(
            ui.status.text().contains("Line 300"),
            "{}",
            ui.status.text()
        );
        if let Some(shot) = std::env::var_os("VARANDA_FILES_SHOT") {
            snapshot(&app, &shot);
        }
    }
}
