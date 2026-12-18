use super::{
    binding::Pane,
    delivery::{Mode, Target},
    Action, Result, Store, View,
};
use crate::foreground::App;
use gtk::{
    gdk, glib,
    prelude::*,
    Orientation::{Horizontal, Vertical},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

struct Preview {
    dimensions: String,
    pixels: Option<image::RgbaImage>,
}
fn preview(path: &Path) -> Option<Preview> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    use image::ImageDecoder;
    let (w, h) = decoder.dimensions();
    let pixels = if decoder.total_bytes() <= 256 * 1024 * 1024 {
        image::DynamicImage::from_decoder(decoder)
            .ok()
            .map(|i| i.thumbnail(80, 64).into_rgba8())
    } else {
        None
    };
    Some(Preview {
        dimensions: format!("{w} × {h}"),
        pixels,
    })
}

fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB"] {
        if n < 1024. {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.;
    }
    format!("{n:.1} TiB")
}

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.);
    l
}
fn button(text: &str) -> gtk::Button {
    gtk::Button::with_label(text)
}
fn class(w: &impl IsA<gtk::Widget>, name: &str) {
    w.style_context().add_class(name)
}

#[derive(Clone)]
struct Controls {
    window: gtk::Window,
    status: gtk::Label,
    tx: mpsc::Sender<Action>,
    busy: Rc<Cell<bool>>,
}
impl Controls {
    fn send(&self, action: Action) {
        if self.busy.replace(true) {
            return;
        }
        self.window.set_sensitive(false);
        if matches!(action, Action::Deliver(_)) {
            self.status.set_text("Checking the destination…")
        }
        if self.tx.send(action).is_err() {
            self.fail("Tray unavailable. Close and reopen Attach.");
        }
    }
    fn fail(&self, text: &str) {
        self.busy.set(false);
        self.window.set_sensitive(true);
        self.status.set_text(text)
    }
    fn connect(&self, b: &gtk::Button, action: impl Fn() -> Action + 'static) {
        let controls = self.clone();
        b.connect_clicked(move |_| controls.send(action()));
    }
    fn paste(&self, index: usize) {
        let formats = ["image/png", "image/jpeg", "image/webp"];
        if index == 0 && self.busy.replace(true) {
            return;
        }
        let Some(format) = formats.get(index) else {
            self.fail("Copy a PNG, JPEG or WebP image first.");
            return;
        };
        let c = self.clone();
        self.window.set_sensitive(false);
        gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).request_contents(
            &gdk::Atom::intern(format),
            move |_, data| {
                if data.length() > 0 {
                    c.busy.set(false);
                    c.send(Action::Capture(data.data()));
                } else {
                    c.paste(index + 1);
                }
            },
        );
    }
}

struct Row {
    image: gtk::Image,
    detail: gtk::Label,
    info: String,
}
impl Row {
    fn show(&self, preview: &Preview) {
        self.detail
            .set_text(&format!("{}  ·  {}", self.info, preview.dimensions));
        if let Some(buf) = &preview.pixels {
            let (w, h) = (buf.width() as i32, buf.height() as i32);
            let pix = gtk::gdk_pixbuf::Pixbuf::from_bytes(
                &glib::Bytes::from_owned(buf.as_raw().clone()),
                gtk::gdk_pixbuf::Colorspace::Rgb,
                true,
                8,
                w,
                h,
                w * 4,
            );
            self.image.set_from_pixbuf(Some(&pix));
        }
    }
}

fn make_row(
    list: &gtk::Box,
    c: &Controls,
    p: &Path,
    bytes: Option<u64>,
    i: usize,
    n: usize,
) -> Row {
    let line = gtk::Box::new(Horizontal, 10);
    class(&line, "file");
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_uppercase();
    let icon = match ext.as_str() {
        "PDF" => "application-pdf",
        "XLS" | "XLSX" | "ODS" | "CSV" => "x-office-spreadsheet",
        "DOC" | "DOCX" | "ODT" => "x-office-document",
        "PNG" | "JPEG" | "JPG" | "WEBP" => "image-x-generic",
        "RS" | "PY" | "XML" | "JS" | "JSON" | "YAML" => "text-x-script",
        _ => "text-x-generic",
    };
    let image = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Dialog);
    image.set_size_request(82, 64);
    line.add(&image);
    let text = gtk::Box::new(Vertical, 4);
    text.set_valign(gtk::Align::Center);
    let name = label(p.file_name().and_then(|s| s.to_str()).unwrap_or("File"));
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name.set_tooltip_text(p.to_str());
    class(&name, "name");
    let info = format!(
        "{ext}  ·  {}",
        bytes.map(size).unwrap_or_else(|| "Missing".into())
    );
    let detail = label(&info);
    detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
    class(&detail, "secondary");
    text.add(&name);
    text.add(&detail);
    line.pack_start(&text, true, true, 0);
    for (title, tip, j) in [
        ("↑", "Move up", i.checked_sub(1)),
        ("↓", "Move down", (i + 1 < n).then_some(i + 1)),
        ("×", "Remove", None),
    ] {
        let b = button(title);
        b.set_tooltip_text(Some(tip));
        b.set_valign(gtk::Align::Center);
        if title == "×" {
            c.connect(&b, move || Action::Remove(Some(i)));
        } else if let Some(j) = j {
            c.connect(&b, move || Action::Move(i, j));
        } else {
            b.set_sensitive(false)
        }
        line.add(&b);
    }
    list.add(&line);
    Row {
        image,
        detail,
        info,
    }
}

fn files(window: &gtk::Window, c: &Controls) {
    let chooser = gtk::FileChooserDialog::with_buttons(
        Some("Add files"),
        Some(window),
        gtk::FileChooserAction::Open,
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("Add", gtk::ResponseType::Accept),
        ],
    );
    chooser.set_select_multiple(true);
    chooser.set_local_only(true);
    if chooser.run() == gtk::ResponseType::Accept {
        c.send(Action::Add(chooser.filenames()))
    }
    chooser.close();
}

fn drop_files(window: &gtk::Window, c: Controls) {
    window.drag_dest_set(
        gtk::DestDefaults::ALL,
        &[gtk::TargetEntry::new(
            "text/uri-list",
            gtk::TargetFlags::empty(),
            0,
        )],
        gdk::DragAction::COPY,
    );
    window.connect_drag_data_received(move |_, _, _, _, data, _, _| {
        if c.busy.get() {
            return;
        }
        let mut paths = vec![];
        for uri in data.uris() {
            match glib::filename_from_uri(&uri) {
                Ok((path, None)) => paths.push(path),
                Ok((path, Some(host))) if host == "localhost" => paths.push(path),
                _ => {
                    c.fail("Drop local files only.");
                    return;
                }
            }
        }
        c.send(Action::Add(paths))
    });
}

pub fn open(pane: Pane, store: Store, target: Option<Target>) -> Result<()> {
    gtk::init().map_err(|_| "A GTK desktop display is required.")?;
    let css = gtk::CssProvider::new();
    css.load_from_data(include_bytes!("style.css"))?;
    gtk::StyleContext::add_provider_for_screen(
        &gdk::Screen::default().ok_or("Missing display.")?,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(&format!("Varanda · Attachments · {}", pane.label));
    window.set_default_size(720, 570);
    window.set_position(gtk::WindowPosition::Center);
    let root = gtk::Box::new(Vertical, 12);
    class(&root, "tray");
    window.add(&root);
    let top = gtk::Box::new(Horizontal, 12);
    let title = label("Attachments");
    class(&title, "title");
    top.pack_start(&title, true, true, 0);
    let app = target.as_ref().map(|t| t.app);
    let dest = label(&format!(
        "{}   ·   {}",
        pane.label,
        match app {
            Some(App::Codex) => "Codex",
            Some(App::Claude) => "Claude Code",
            Some(App::Bash) => "Bash",
            Some(App::Manual) => "Manual · local program",
            None => "Unverified prompt",
        }
    ));
    class(&dest, "target");
    top.add(&dest);
    root.add(&top);
    let tools = gtk::Box::new(Horizontal, 8);
    class(&tools, "drop");
    tools.pack_start(&label("Drop files here"), true, true, 0);
    let add = button("Add files…");
    let paste = button("Clipboard   Ctrl+V");
    tools.add(&add);
    tools.add(&paste);
    root.add(&tools);
    let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    let list = gtk::Box::new(Vertical, 6);
    scroll.add(&list);
    root.pack_start(&scroll, true, true, 0);
    let counts = gtk::Box::new(Horizontal, 8);
    let total = label("");
    let clear = button("Clear tray");
    counts.pack_start(&total, true, true, 0);
    counts.add(&clear);
    root.add(&counts);
    let status = label("");
    status.set_line_wrap(true);
    status.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    status.set_max_width_chars(76);
    class(&status, "secondary");
    root.add(&status);
    let foot = gtk::Box::new(Horizontal, 10);
    let mode = gtk::ComboBoxText::new();
    if app == Some(App::Bash) {
        mode.append_text("Shell escaped");
    } else if app == Some(App::Manual) {
        mode.append_text("Path list");
    } else {
        for s in ["Auto · Individual paths", "Path list"] {
            mode.append_text(s)
        }
    }
    mode.set_active(Some(0));
    let send = button("Paste into terminal");
    class(&send, "deliver");
    foot.add(&mode);
    foot.pack_end(&send, false, false, 0);
    root.add(&foot);
    let review = gtk::Box::new(Horizontal, 8);
    let keep = button("Keep for retry");
    let done = button("Mark as pasted");
    review.add(&keep);
    review.add(&done);
    root.add(&review);

    let (tx, rx) = mpsc::channel();
    let (results, views) = mpsc::channel::<View>();
    let c = Controls {
        window: window.clone(),
        status,
        tx,
        busy: Rc::new(Cell::new(false)),
    };
    let controls = c.clone();
    add.connect_clicked(move |_| files(&controls.window, &controls));
    let controls = c.clone();
    paste.connect_clicked(move |_| controls.paste(0));
    c.connect(&clear, || Action::Remove(None));
    c.connect(&done, || Action::Resolve(true));
    c.connect(&keep, || Action::Resolve(false));
    let controls = c.clone();
    send.connect_clicked(move |_| {
        if matches!(app,Some(App::Bash | App::Manual)) {
            let message = if app==Some(App::Bash) {
                "Paste quoted paths at the Bash cursor? Check that you are at a command prompt, outside quotes. Review before pressing Enter."
            } else {
                "Paste quoted paths into the configured local program? Check that it is ready for text input and is not asking for credentials."
            };
            let dialog=gtk::MessageDialog::new(Some(&controls.window),gtk::DialogFlags::MODAL,
                gtk::MessageType::Question,gtk::ButtonsType::OkCancel,message);
            dialog.set_title("Confirm path paste");
            let ok=dialog.run()==gtk::ResponseType::Ok;
            dialog.close();
            if !ok {return}
        }
        controls.send(Action::Deliver(if mode.active()==Some(1){Mode::List}else{Mode::Auto}))
    });
    drop_files(&window, c.clone());
    let controls = c.clone();
    window.connect_key_press_event(move |w, event| {
        if event.state().contains(gdk::ModifierType::CONTROL_MASK)
            && event.keyval() == gdk::keys::constants::v
        {
            controls.paste(0);
        } else if event.keyval() == gdk::keys::constants::Escape {
            w.close()
        } else {
            return glib::Propagation::Proceed;
        }
        glib::Propagation::Stop
    });
    let busy = c.busy.clone();
    window.connect_delete_event(move |_, _| {
        if busy.get() {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.connect_destroy(|_| gtk::main_quit());
    std::thread::spawn(move || super::worker(pane, store, target, rx, results));
    let (load, jobs) = mpsc::channel::<PathBuf>();
    let (ready, previews) = mpsc::channel();
    std::thread::spawn(move || {
        for p in jobs {
            let result = preview(&p);
            if ready.send((p, result)).is_err() {
                break;
            }
        }
    });
    let mut cache = HashMap::<PathBuf, Preview>::new();
    let mut loading = HashSet::new();
    let mut rows = HashMap::<PathBuf, Row>::new();
    window.show_all();
    review.hide();
    c.send(Action::Open);
    glib::timeout_add_local(Duration::from_millis(30), move || {
        if let Ok(view) = views.try_recv() {
            for child in list.children() {
                list.remove(&child)
            }
            rows.clear();
            let n = view.rows.len();
            let bytes = view
                .rows
                .iter()
                .filter_map(|r| r.1)
                .fold(0u64, u64::saturating_add);
            total.set_text(&format!("{n} pending   ·   {}", size(bytes)));
            if n == 0 {
                let empty = label(
                    "Add files or paste a screenshot.\nClosing this window keeps pending items.",
                );
                empty.set_justify(gtk::Justification::Center);
                empty.set_xalign(0.5);
                class(&empty, "secondary");
                list.pack_start(&empty, true, true, 40);
            }
            for (i, (p, len)) in view.rows.into_iter().enumerate() {
                let row = make_row(&list, &c, &p, len, i, n);
                if let Some(preview) = cache.get(&p) {
                    row.show(preview)
                } else if len.is_some() && loading.insert(p.clone()) {
                    let _ = load.send(p.clone());
                }
                rows.insert(p, row);
            }
            cache.retain(|p, _| rows.contains_key(p));
            list.show_all();
            let edit = view.uncertain == 0;
            review.set_visible(!edit);
            foot.set_visible(edit);
            tools.set_sensitive(edit);
            list.set_sensitive(edit);
            clear.set_sensitive(n > 0 && edit);
            send.set_sensitive(n > 0 && edit && app.is_some());
            let message = if !edit {
                format!(
                    "Check the first {} item(s) in your prompt. Their last paste was interrupted.",
                    view.uncertain
                )
            } else if !view.status.is_empty() {
                view.status
            } else if app.is_none() {
                "Delivery paused. Reopen Attach at a local Codex, Claude Code or Bash prompt."
                    .into()
            } else {
                "Pastes paths at the cursor without Enter. The application decides which images to attach.".into()
            };
            c.fail(&message);
            if view.delivered {
                c.window.close();
            }
        }
        while let Ok((p, result)) = previews.try_recv() {
            loading.remove(&p);
            if let (Some(row), Some(preview)) = (rows.get(&p), result) {
                row.show(&preview);
                cache.insert(p, preview);
            }
        }
        glib::ControlFlow::Continue
    });
    gtk::main();
    Ok(())
}
