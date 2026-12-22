// The desktop and terminal readers use the same layout, hit targets and
// permission checks. Only the desktop owns a window, independent of tmux.
use super::{
    Check, Event, KeyCode, MouseButton, MouseEventKind, Pane, Reading, Screen, Span, Style,
};
use crossterm::event::{KeyEvent, KeyModifiers, MouseEvent};
use gtk::{gdk, gio, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
    time::Duration,
};

const PAD: i32 = 10;
const DEFAULT: (i32, i32) = (900, 640);

fn dimensions(text: &str) -> Option<(i32, i32)> {
    let (w, h) = text.trim().split_once(' ')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    ((320..=16384).contains(&w) && (240..=16384).contains(&h)).then_some((w, h))
}

pub(crate) fn geometry(window: &gtk::ApplicationWindow, path: &Path) {
    let (w, h) = fs::read_to_string(path)
        .ok()
        .and_then(|s| dimensions(&s))
        .unwrap_or(DEFAULT);
    window.set_default_size(w, h);

    let size = Rc::new(Cell::new((w, h)));
    let last = size.clone();
    window.connect_size_allocate(move |window, _| {
        if !window.is_maximized()
            && !window
                .window()
                .is_some_and(|w| w.state().contains(gdk::WindowState::FULLSCREEN))
        {
            last.set(window.size());
        }
    });
    let path = path.to_owned();
    window.connect_delete_event(move |_, _| {
        let (w, h) = size.get();
        if fs::create_dir_all(path.parent().unwrap()).is_ok() {
            let _ = crate::write_private(&path, &format!("{w} {h}\n"));
        }
        glib::Propagation::Proceed
    });
}

fn style(style: Style, color: bool) -> &'static str {
    use Style::*;
    if !color {
        return match style {
            Selected => "foreground='#122431' background='#ffffff' weight='bold'",
            Head | Title | Sub | Strong | Keyword => "weight='bold'",
            Link(_) | Inline => "underline='single'",
            _ => "",
        };
    }
    match style {
        Selected => "foreground='#122431' background='#87dec1' weight='bold'",
        Head | Title | Keyword => "foreground='#87dec1' weight='bold'",
        Strong => "weight='bold'",
        Em => "style='italic'",
        Link(_) => "foreground='#98c6f7' underline='single'",
        Sub | Number => "foreground='#98c6f7'",
        Dim | Comment => "foreground='#9aafc1'",
        Inline | Literal => "foreground='#f2cc8f'",
        Plain | Code => "",
    }
}

struct Grid {
    layout: pango::Layout,
    width: i32,
    height: i32,
}
impl Grid {
    fn new(area: &gtk::DrawingArea) -> Self {
        let layout = area.create_pango_layout(Some("M"));
        layout.set_font_description(Some(&pango::FontDescription::from_string("Monospace 11")));
        let (width, height) = layout.pixel_size();
        Self {
            layout,
            width: width.max(1),
            height: height + 5,
        }
    }
    fn mouse(&self, (x, y): (f64, f64), kind: MouseEventKind) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column: ((x as i32 - PAD).max(0) / self.width) as u16,
            row: ((y as i32 - PAD).max(0) / self.height) as u16,
            modifiers: KeyModifiers::empty(),
        })
    }
    fn paint(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, screen: &Screen) {
        let bg = (0.065, 0.108, 0.151);
        cr.set_source_rgb(bg.0, bg.1, bg.2);
        let _ = cr.paint();
        let context = area.style_context();
        for (x, y, Span(text, kind)) in &screen.spans {
            let x = f64::from(PAD + *x as i32 * self.width);
            let y = f64::from(PAD + *y as i32 * self.height);
            let width = (super::width(text) as i32 * self.width) as f64;
            if width == 0. {
                continue;
            }
            if matches!(
                kind,
                Style::Code
                    | Style::Keyword
                    | Style::Literal
                    | Style::Number
                    | Style::Comment
                    | Style::Inline
            ) {
                cr.set_source_rgb(0.105, 0.16, 0.216);
            } else {
                cr.set_source_rgb(bg.0, bg.1, bg.2);
            }
            cr.rectangle(x, y, width, self.height as f64);
            let _ = cr.fill();
            self.layout.set_markup(&format!(
                "<span foreground='#dce7ed'><span {}>{}</span></span>",
                style(*kind, screen.color),
                glib::markup_escape_text(text)
            ));
            gtk::render_layout(&context, cr, x, y + 2., &self.layout);
        }
    }
}

fn keyboard(key: &gdk::EventKey) -> Option<Event> {
    if key.state().intersects(
        gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::MOD1_MASK
            | gdk::ModifierType::SUPER_MASK,
    ) {
        return None;
    }
    shortcut(key.keyval()).map(|code| Event::Key(KeyEvent::new(code, KeyModifiers::empty())))
}

fn shortcut(key: gdk::keys::Key) -> Option<KeyCode> {
    use gdk::keys::constants as k;
    Some(match key {
        k::Tab => KeyCode::Tab,
        k::ISO_Left_Tab => KeyCode::BackTab,
        k::Up => KeyCode::Up,
        k::Down => KeyCode::Down,
        k::Left => KeyCode::Left,
        k::Right => KeyCode::Right,
        k::Home => KeyCode::Home,
        k::End => KeyCode::End,
        k::Page_Up => KeyCode::PageUp,
        k::Page_Down => KeyCode::PageDown,
        k::Return | k::KP_Enter => KeyCode::Enter,
        k::Escape => return None,
        key => KeyCode::Char(key.to_unicode()?),
    })
}

struct Desktop {
    pane: Pane,
    reading: RefCell<Check<Reading>>,
    screen: RefCell<Screen>,
    grid: Grid,
}
impl Desktop {
    fn input(&self, event: Option<Event>) {
        let mut reading = self.reading.borrow_mut();
        if let Ok(r) = reading.as_mut() {
            let action = event.and_then(|e| r.viewer.event(e, &self.screen.borrow()));
            if let Err(reason) = r.handle(&self.pane, action) {
                *reading = Err(reason);
                self.screen.replace(Screen::default());
            }
        }
    }
    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
        let w = ((area.allocated_width() - 2 * PAD) / self.grid.width).max(1) as usize;
        let h = ((area.allocated_height() - 2 * PAD) / self.grid.height).max(1) as usize;
        let screen = match &mut *self.reading.borrow_mut() {
            Ok(r) => r.viewer.draw(w, h, true),
            Err(reason) => {
                let mut s = Screen::default();
                for (i, row) in super::super::layout::wrap(&super::one(reason, Style::Strong), w)
                    .iter()
                    .enumerate()
                {
                    s.put(0, i, row, w);
                }
                s
            }
        };
        self.grid.paint(area, cr, &screen);
        self.screen.replace(screen);
    }
}

pub fn open(pane: Pane, full: bool) -> crate::Result<()> {
    // Use the live pane identity for window reuse, but the stable terminal
    // UID for the size, so it survives swaps, renames and layout restores.
    let id = format!("org.varanda.Reader.P{}", pane.key.replace('-', "_"));
    let app = gtk::Application::new(Some(&id), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let area = gtk::DrawingArea::new();
    let desktop = Rc::new(Desktop {
        grid: Grid::new(&area),
        reading: RefCell::new(Err("Opening Reader…")),
        screen: RefCell::new(Screen::default()),
        pane,
    });
    area.set_size_request(
        (30 * desktop.grid.width + 2 * PAD).max(320),
        (10 * desktop.grid.height + 2 * PAD).max(240),
    );
    let d = desktop.clone();
    area.connect_draw(move |area, cr| {
        d.draw(area, cr);
        glib::Propagation::Stop
    });
    area.add_events(
        gdk::EventMask::BUTTON_PRESS_MASK
            | gdk::EventMask::SCROLL_MASK
            | gdk::EventMask::SMOOTH_SCROLL_MASK,
    );
    let d = desktop.clone();
    area.connect_button_press_event(move |area, e| {
        if e.button() == 1 {
            d.input(Some(
                d.grid
                    .mouse(e.position(), MouseEventKind::Down(MouseButton::Left)),
            ));
            area.queue_draw();
        }
        glib::Propagation::Stop
    });
    let d = desktop.clone();
    area.connect_scroll_event(move |area, e| {
        let kind = match e.direction() {
            gdk::ScrollDirection::Up => MouseEventKind::ScrollUp,
            gdk::ScrollDirection::Down => MouseEventKind::ScrollDown,
            gdk::ScrollDirection::Smooth if e.delta().1 > 0. => MouseEventKind::ScrollDown,
            gdk::ScrollDirection::Smooth if e.delta().1 < 0. => MouseEventKind::ScrollUp,
            _ => return glib::Propagation::Proceed,
        };
        d.input(Some(d.grid.mouse(e.position(), kind)));
        area.queue_draw();
        glib::Propagation::Stop
    });
    let d = desktop.clone();
    app.connect_command_line(move |app, command| {
        let full = command.arguments().get(1).is_some_and(|s| s == "reader");
        let mut reading = d.reading.borrow_mut();
        if let Ok(r) = reading.as_mut() {
            if r.handle(&d.pane, None).is_err() {
                *reading = Err("Session changed.");
            }
        }
        if let Ok(r) = reading.as_mut() {
            r.viewer.select(usize::from(!full), r.viewer.block);
        } else {
            *reading = Reading::new(&d.pane, full);
        }
        drop(reading);
        if let Some(window) = app.active_window() {
            area.queue_draw();
            window.present();
            return glib::ExitCode::SUCCESS;
        }
        let window = gtk::ApplicationWindow::new(app);
        let title = format!("Varanda · Reader · {}", d.pane.label);
        window.set_title(&title);
        let bar = gtk::HeaderBar::new();
        bar.set_title(Some(&title));
        bar.set_show_close_button(true);
        bar.set_decoration_layout(Some(":close"));
        window.set_titlebar(Some(&bar));
        geometry(
            &window,
            &crate::base()
                .join("reader")
                .join(format!("{}.size", d.pane.uid)),
        );
        let reader = d.clone();
        let canvas = area.clone();
        window.connect_key_press_event(move |_, key| {
            if let Some(e) = keyboard(key) {
                reader.input(Some(e));
                canvas.queue_draw();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add(&area);
        window.show_all();
        let reader = d.clone();
        let canvas = area.clone();
        glib::timeout_add_local(Duration::from_millis(750), move || {
            if reader
                .reading
                .borrow()
                .as_ref()
                .is_ok_and(|r| r.changed(&reader.pane))
            {
                reader.input(None);
                canvas.queue_draw();
            }
            glib::ControlFlow::Continue
        });
        glib::ExitCode::SUCCESS
    });
    if app.run_with_args(&["varanda", if full { "reader" } else { "snippets" }])
        == glib::ExitCode::SUCCESS
    {
        Ok(())
    } else {
        Err("Unable to open the Reader window.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_dimensions_only() {
        assert_eq!(dimensions("775 560\n"), Some((775, 560)));
        for invalid in ["", "0 0", "-1 300", "320 100", "800 600 20", "800 1000000"] {
            assert_eq!(dimensions(invalid), None);
        }
    }

    #[test]
    fn desktop_shortcuts_do_not_close_the_window() {
        use gdk::keys::constants as k;
        assert_eq!(shortcut(k::Escape), None);
        assert_eq!(shortcut(k::Tab), Some(KeyCode::Tab));
        assert_eq!(shortcut(k::Page_Up), Some(KeyCode::PageUp));
    }
}
