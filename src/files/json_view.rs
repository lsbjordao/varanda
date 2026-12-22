//! Collapsible JSON tree. Rows are created when a branch opens, and long
//! lists open in groups, so large files stay responsive.
use super::json::{Doc, Kind, Step};
use gtk::{gdk, glib, pango, prelude::*};
use std::{cell::RefCell, rc::Rc};

const KEY: u32 = 0;
const VALUE: u32 = 1;
const KEY_COLOR: u32 = 2;
const COLOR: u32 = 3;
const TIP: u32 = 4;
const NODE: u32 = 5;
const START: u32 = 6;
const LEN: u32 = 7;

const NONE: u32 = u32::MAX;
const GROUP: usize = 200;
const LONG: usize = 80;
/// Rows that “Expand all” may open at once.
const BUDGET: usize = 3000;

pub struct JsonView {
    /// The buttons and the tree.
    pub page: gtk::Box,
    pub tree: gtk::TreeView,
    expand: gtk::Button,
    collapse: gtk::Button,
    note: gtk::Label,
    store: gtk::TreeStore,
    menu: gtk::Menu,
    doc: RefCell<Option<Doc>>,
}

/// One row: a value, or part of a long list.
#[derive(Clone, Copy)]
struct Row {
    node: u32,
    start: usize,
    len: usize,
}

fn cut(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// Items covered by each group when `len` items need grouping.
fn step(len: usize) -> usize {
    let mut step = GROUP;
    while len.div_ceil(step) > GROUP {
        step *= GROUP;
    }
    step
}

impl JsonView {
    pub fn new() -> Rc<Self> {
        let (s, n) = (glib::Type::STRING, glib::Type::U32);
        let store = gtk::TreeStore::new(&[s, s, s, s, s, n, n, n]);
        let tree = gtk::TreeView::with_model(&store);
        tree.set_headers_visible(false);
        tree.set_enable_search(false);
        tree.set_activate_on_single_click(true);
        tree.set_tooltip_column(TIP as i32);
        tree.style_context().add_class("json");
        let column = gtk::TreeViewColumn::new();
        column.set_spacing(12);
        for (text, color) in [(KEY, KEY_COLOR), (VALUE, COLOR)] {
            let cell = gtk::CellRendererText::new();
            if text == VALUE {
                cell.set_property("ellipsize", pango::EllipsizeMode::End);
            }
            TreeViewColumnExt::pack_start(&column, &cell, text == VALUE);
            TreeViewColumnExt::add_attribute(&column, &cell, "text", text as i32);
            TreeViewColumnExt::add_attribute(&column, &cell, "foreground", color as i32);
        }
        tree.append_column(&column);
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bar.style_context().add_class("tools");
        let button = |label: &str| {
            let b = gtk::Button::with_label(label);
            b.set_focus_on_click(false);
            bar.add(&b);
            b
        };
        let (expand, collapse) = (button("Expand all"), button("Collapse all"));
        let note = gtk::Label::new(None);
        bar.add(&note);
        let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        scroll.add(&tree);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.add(&bar);
        page.pack_start(&scroll, true, true, 0);
        let view = Rc::new(Self {
            page,
            tree,
            expand,
            collapse,
            note,
            store,
            menu: gtk::Menu::new(),
            doc: RefCell::default(),
        });
        view.connect();
        view
    }

    fn connect(self: &Rc<Self>) {
        let v = Rc::downgrade(self);
        self.expand.connect_clicked(move |_| {
            if let Some(v) = v.upgrade() {
                let whole = v.expand(v.store.iter_first());
                v.note.set_text(if whole {
                    ""
                } else {
                    "Large file: only the first branches were opened"
                });
            }
        });
        let v = Rc::downgrade(self);
        self.collapse.connect_clicked(move |_| {
            if let Some(v) = v.upgrade() {
                v.note.set_text("");
                v.tree.collapse_all();
                // The top level stays in view.
                v.tree.expand_row(&gtk::TreePath::new_first(), false);
            }
        });
        let v = Rc::downgrade(self);
        self.tree.connect_test_expand_row(move |_, row, _| {
            if let Some(v) = v.upgrade() {
                v.fill(row);
            }
            glib::Propagation::Proceed
        });
        self.tree.connect_row_activated(|tree, path, _| {
            if !tree.collapse_row(path) {
                tree.expand_row(path, false);
            }
        });
        type Act = fn(&JsonView);
        let actions: [(&str, Act); 4] = [
            ("Copy value", |v| v.copy(false)),
            ("Copy path", |v| v.copy(true)),
            ("Expand all inside", JsonView::expand_all),
            ("Collapse", |v| {
                if let Some(path) = v.selected().and_then(|(row, _)| v.store.path(&row)) {
                    v.tree.collapse_row(&path);
                }
            }),
        ];
        for (label, act) in actions {
            let item = gtk::MenuItem::with_label(label);
            let v = Rc::downgrade(self);
            item.connect_activate(move |_| {
                if let Some(v) = v.upgrade() {
                    act(&v);
                }
            });
            self.menu.append(&item);
        }
        self.menu.show_all();
        self.menu.set_attach_widget(Some(&self.tree));
        let v = Rc::downgrade(self);
        self.tree.connect_button_press_event(move |tree, event| {
            if event.button() != 3 {
                return glib::Propagation::Proceed;
            }
            let (x, y) = event.position();
            if let (Some(v), Some((Some(path), ..))) =
                (v.upgrade(), tree.path_at_pos(x as i32, y as i32))
            {
                tree.selection().select_path(&path);
                v.menu.popup_at_pointer(Some(event));
            }
            glib::Propagation::Stop
        });
        let v = Rc::downgrade(self);
        self.tree.connect_key_press_event(move |_, key| {
            let ctrl = key.state().contains(gdk::ModifierType::CONTROL_MASK);
            let c = gdk::keys::constants::c;
            match v.upgrade().filter(|_| ctrl && key.keyval() == c) {
                Some(v) => {
                    v.copy(false);
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        });
    }

    fn row(&self, at: &gtk::TreeIter) -> Option<Row> {
        let get = |column: u32| self.store.value(at, column as i32).get::<u32>().ok();
        let node = get(NODE)?;
        (node != NONE).then_some(Row {
            node,
            start: get(START)? as usize,
            len: get(LEN)? as usize,
        })
    }

    fn add(&self, doc: &Doc, parent: Option<&gtk::TreeIter>, row: Row) {
        let node = &doc.nodes[row.node as usize];
        let count = node.children.len();
        let group = row.len != count;
        let (key, key_color) = if group {
            let last = row.start + row.len - 1;
            (format!("{} … {last}", row.start), "#6b8296")
        } else if row.node == 0 {
            (String::new(), "#6b8296")
        } else {
            match &node.key {
                Some(key) => {
                    // Escapes stay visible, without the quotes.
                    let quoted = format!("{key:?}");
                    (cut(&quoted[1..quoted.len() - 1], 120), "#98c6f7")
                }
                None => (doc.position(row.node).to_string(), "#6b8296"),
            }
        };
        let mut tip = None;
        let (value, color) = match node.kind {
            _ if group => (String::new(), "#9aafc1"),
            Kind::Object | Kind::Array => {
                let object = node.kind == Kind::Object;
                let text = match (object, count) {
                    (true, 0) => "{ }".into(),
                    (false, 0) => "[ ]".into(),
                    (true, 1) => "{ 1 key }".into(),
                    (false, 1) => "[ 1 item ]".into(),
                    (true, n) => format!("{{ {n} keys }}"),
                    (false, n) => format!("[ {n} items ]"),
                };
                (text, "#9aafc1")
            }
            Kind::String => {
                let raw = doc.raw(row.node);
                if raw.len() > LONG {
                    let plain = cut(&doc.plain(row.node), 1500);
                    tip = Some(glib::markup_escape_text(&plain).to_string());
                }
                (cut(raw, 400), "#f2cc8f")
            }
            Kind::Number => (cut(doc.raw(row.node), 400), "#f0a58f"),
            Kind::Word => (doc.raw(row.node).into(), "#c9b6f2"),
        };
        let at = self.store.append(parent);
        self.store.set(
            &at,
            &[
                (KEY, &key),
                (VALUE, &value),
                (KEY_COLOR, &key_color),
                (COLOR, &color),
                (TIP, &tip),
                (NODE, &row.node),
                (START, &(row.start as u32)),
                (LEN, &(row.len as u32)),
            ],
        );
        if row.len > 0 {
            let wait = self.store.append(Some(&at));
            self.store.set(&wait, &[(NODE, &NONE)]);
        }
    }

    /// Replace the placeholder under a row with its real rows.
    fn fill(&self, at: &gtk::TreeIter) {
        let doc = self.doc.borrow();
        let Some(doc) = doc.as_ref() else { return };
        let Some(wait) = self.store.iter_children(Some(at)) else {
            return;
        };
        let (Some(row), None) = (self.row(at), self.row(&wait)) else {
            return;
        };
        let children = &doc.nodes[row.node as usize].children;
        if row.len > GROUP {
            let step = step(row.len);
            for start in (row.start..row.start + row.len).step_by(step) {
                let len = step.min(row.start + row.len - start);
                self.add(doc, Some(at), Row { start, len, ..row });
            }
        } else {
            for &node in &children[row.start..row.start + row.len] {
                let len = doc.nodes[node as usize].children.len();
                self.add(
                    doc,
                    Some(at),
                    Row {
                        node,
                        start: 0,
                        len,
                    },
                );
            }
        }
        self.store.remove(&wait);
    }

    /// Open every branch above a value and return its row.
    fn reveal(&self, node: u32) -> Option<gtk::TreeIter> {
        let indexes: Vec<usize> = {
            let doc = self.doc.borrow();
            let doc = doc.as_ref()?;
            let mut up = vec![];
            let mut id = node;
            while id != 0 {
                up.push(doc.position(id));
                id = doc.nodes[id as usize].parent;
            }
            up.reverse();
            up
        };
        let mut at = self.store.iter_first()?;
        for index in indexes {
            loop {
                self.fill(&at);
                let row = self.row(&at)?;
                let offset = index - row.start;
                let grouped = row.len > GROUP;
                let nth = if grouped {
                    offset / step(row.len)
                } else {
                    offset
                };
                at = self.store.iter_nth_child(Some(&at), nth as i32)?;
                if !grouped {
                    break;
                }
            }
        }
        if let Some(parent) = self.store.iter_parent(&at) {
            self.tree.expand_to_path(&self.store.path(&parent)?);
        }
        Some(at)
    }

    fn selected(&self) -> Option<(gtk::TreeIter, Row)> {
        let (_, at) = self.tree.selection().selected()?;
        Some((at, self.row(&at)?))
    }

    /// Show a new version of the file, keeping open branches and selection.
    pub fn set(&self, doc: Doc) {
        let mut open: Vec<Vec<Step>> = vec![];
        let mut selected = None;
        let scroll = self.tree.vadjustment().map(|a| a.value());
        if let Some(old) = self.doc.borrow().as_ref() {
            self.tree.map_expanded_rows(|_, path| {
                let row = self.store.iter(path).and_then(|at| self.row(&at));
                if let Some(row) = row.filter(|_| open.len() < BUDGET) {
                    if row.len == old.nodes[row.node as usize].children.len() {
                        open.push(old.steps(row.node));
                    }
                }
            });
            selected = self.selected().map(|(_, row)| old.steps(row.node));
        }
        let first = self.doc.borrow().is_none();
        self.store.clear();
        let len = doc.nodes[0].children.len();
        let small = doc.nodes.len() <= 60;
        self.add(
            &doc,
            None,
            Row {
                node: 0,
                start: 0,
                len,
            },
        );
        self.doc.replace(Some(doc));
        let resolve = |steps: &[Step]| self.doc.borrow().as_ref()?.resolve(steps);
        if first {
            open.push(vec![]);
        }
        for steps in &open {
            if let Some(at) = resolve(steps).and_then(|id| self.reveal(id)) {
                if let Some(path) = self.store.path(&at) {
                    self.tree.expand_row(&path, false);
                }
            }
        }
        if first && small {
            self.expand(self.store.iter_first());
        }
        if let Some(at) = selected
            .and_then(|s| resolve(&s))
            .and_then(|id| self.reveal(id))
        {
            self.tree.selection().select_iter(&at);
        }
        if let (false, Some(value), Some(a)) = (first, scroll, self.tree.vadjustment()) {
            // The new rows get their height on the next layout.
            glib::idle_add_local_once(move || a.set_value(value));
        }
    }

    /// Open every branch below a row. False when the row limit stopped it.
    fn expand(&self, top: Option<gtk::TreeIter>) -> bool {
        let mut queue: std::collections::VecDeque<_> = top.into_iter().collect();
        let mut left = BUDGET;
        while let Some(at) = queue.pop_front() {
            if !self.store.iter_has_child(&at) {
                continue;
            }
            self.fill(&at);
            if let Some(path) = self.store.path(&at) {
                self.tree.expand_row(&path, false);
            }
            let n = self.store.iter_n_children(Some(&at));
            left = left.saturating_sub(n as usize);
            if left == 0 {
                return false;
            }
            queue.extend((0..n).filter_map(|i| self.store.iter_nth_child(Some(&at), i)));
        }
        true
    }

    fn expand_all(&self) {
        self.expand(self.selected().map(|s| s.0));
    }

    fn copy(&self, path: bool) {
        let doc = self.doc.borrow();
        if let (Some(doc), Some((_, row))) = (doc.as_ref(), self.selected()) {
            let text = if path {
                doc.path(row.node)
            } else {
                doc.plain(row.node)
            };
            gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&text);
        }
    }

    pub fn find(&self, query: &str, forward: bool, typing: bool) -> bool {
        let from = self.selected().map_or(0, |(_, row)| row.node);
        let hit = {
            let doc = self.doc.borrow();
            doc.as_ref()
                .and_then(|d| d.find(query, from, forward, typing))
        };
        let Some(at) = hit.and_then(|id| self.reveal(id)) else {
            return false;
        };
        self.tree.selection().select_iter(&at);
        let path = self.store.path(&at);
        self.tree
            .scroll_to_cell(path.as_ref(), None::<&gtk::TreeViewColumn>, true, 0.4, 0.);
        true
    }

    /// Status text: the selected value's path, and how strict the file is.
    pub fn describe(&self) -> Vec<String> {
        let doc = self.doc.borrow();
        let Some(doc) = doc.as_ref() else {
            return vec![];
        };
        let mut out = vec!["JSON".to_owned()];
        if let Some((_, row)) = self.selected() {
            out.push(cut(&doc.path(row.node), 200));
        }
        if doc.relaxed {
            out.push("Has comments or trailing commas".into());
        }
        out
    }
}

#[cfg(test)]
pub use tests::exercise;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_stay_small() {
        assert_eq!(step(201), 200);
        assert_eq!(step(40_000), 200);
        assert_eq!(step(40_001), 40_000);
        assert_eq!((cut("olá", 3), cut("olá", 2)), ("olá".into(), "ol…".into()));
    }

    /// Called by the window test, which owns the display.
    pub fn exercise() {
        let view = JsonView::new();
        let open = |text: String| super::super::json::parse(text, false).unwrap();
        let list: Vec<String> = (0..50_000).map(|i| format!("{{\"id\": {i}}}")).collect();
        let text = format!("{{\"b\": [{}], \"a\": \"x\"}}", list.join(","));
        view.set(open(text.clone()));
        // Only what is open has rows.
        let root = view.store.iter_first().unwrap();
        assert_eq!(view.store.iter_n_children(Some(&root)), 2);
        assert!(view.find("49999", true, true));
        let id = |v: &JsonView| {
            let doc = v.doc.borrow();
            doc.as_ref().unwrap().path(v.selected().unwrap().1.node)
        };
        assert_eq!(id(&view), ".b[49999].id");
        view.set(open(text.replace("\"x\"", "\"y\"")));
        assert_eq!(id(&view), ".b[49999].id", "a reload keeps the selection");
        assert!(!view.find("absent", true, false));
        view.copy(true);
        let copied = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).wait_for_text();
        assert_eq!(copied.as_deref(), Some(".b[49999].id"));
        view.expand.clicked();
        assert!(!view.note.text().is_empty(), "large files stop early");
        view.set(open(r#"{"a": {"b": {"c": [1, {"d": 2}]}}, "e": 3}"#.into()));
        let opened = || {
            let n = std::cell::Cell::new(0);
            view.tree.map_expanded_rows(|_, _| n.set(n.get() + 1));
            n.get()
        };
        view.collapse.clicked();
        assert_eq!(opened(), 1);
        view.expand.clicked();
        assert_eq!((opened(), view.note.text().as_str()), (5, ""));
        view.collapse.clicked();
        assert_eq!(opened(), 1);
        view.set(open("[1]".into()));
        assert_eq!(view.store.iter_n_children(None), 1);
    }
}
