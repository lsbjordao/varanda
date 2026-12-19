//! Themes: a colour palette for the toolbar plus a divider shape. bar.conf
//! draws the default theme; a saved choice is applied over it after every
//! reload. Menu + → Themes… previews each choice live in a tmux popup.
use crate::{base, cmd, err, write_private, Result};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    fs,
    io::{self, Write},
};

pub struct Theme {
    pub name: &'static str,
    title: &'static str,
    bar_bg: &'static str,
    bar_fg: &'static str,
    /// Workspaces button, active divider and the rename pencil.
    accent: &'static str,
    on_accent: &'static str,
    /// The active terminal's name on the toolbar.
    label: &'static str,
    button_bg: &'static str,
    button_fg: &'static str,
    /// The "▾ N minimized" button.
    muted_bg: &'static str,
    line: &'static str,
    soft: &'static str,
    soft_active: &'static str,
    gutter: &'static str,
    band: &'static str,
    band_active: &'static str,
    /// Inactive terminal titles in the wider title format.
    dim: &'static str,
    /// Divider colours use their darker variant.
    light: bool,
}

pub const THEMES: [Theme; 8] = [
    Theme {
        name: "varanda",
        title: "Varanda (default)",
        bar_bg: "#192532",
        bar_fg: "#dce7ed",
        accent: "#87dec1",
        on_accent: "#122431",
        label: "#98c6f7",
        button_bg: "#30475e",
        button_fg: "white",
        muted_bg: "#3c4f63",
        line: "#40516a",
        soft: "#2c3b4c",
        soft_active: "#4f9a86",
        gutter: "#151f29",
        band: "#1d2a38",
        band_active: "#22384a",
        dim: "#8a9cb0",
        light: false,
    },
    Theme {
        name: "nord",
        title: "Nord",
        bar_bg: "#2e3440",
        bar_fg: "#d8dee9",
        accent: "#88c0d0",
        on_accent: "#2e3440",
        label: "#81a1c1",
        button_bg: "#4c566a",
        button_fg: "#eceff4",
        muted_bg: "#434c5e",
        line: "#4c566a",
        soft: "#3b4252",
        soft_active: "#5e81ac",
        gutter: "#272c36",
        band: "#3b4252",
        band_active: "#434c5e",
        dim: "#aab4c8",
        light: false,
    },
    Theme {
        name: "dracula",
        title: "Dracula",
        bar_bg: "#282a36",
        bar_fg: "#f8f8f2",
        accent: "#bd93f9",
        on_accent: "#282a36",
        label: "#8be9fd",
        button_bg: "#44475a",
        button_fg: "#f8f8f2",
        muted_bg: "#6272a4",
        line: "#44475a",
        soft: "#343746",
        soft_active: "#8b6fc0",
        gutter: "#21222c",
        band: "#343746",
        band_active: "#44475a",
        dim: "#9aa3cc",
        light: false,
    },
    Theme {
        name: "gruvbox",
        title: "Gruvbox",
        bar_bg: "#282828",
        bar_fg: "#ebdbb2",
        accent: "#b8bb26",
        on_accent: "#282828",
        label: "#83a598",
        button_bg: "#504945",
        button_fg: "#ebdbb2",
        muted_bg: "#665c54",
        line: "#504945",
        soft: "#3c3836",
        soft_active: "#98971a",
        gutter: "#1d2021",
        band: "#32302f",
        band_active: "#3c3836",
        dim: "#a89984",
        light: false,
    },
    Theme {
        name: "solarized",
        title: "Solarized Dark",
        bar_bg: "#073642",
        bar_fg: "#93a1a1",
        accent: "#2aa198",
        on_accent: "#002b36",
        label: "#268bd2",
        button_bg: "#586e75",
        button_fg: "#fdf6e3",
        muted_bg: "#2f4b55",
        line: "#586e75",
        soft: "#174652",
        soft_active: "#2aa198",
        gutter: "#002630",
        band: "#0a3a46",
        band_active: "#134957",
        dim: "#93a1a1",
        light: false,
    },
    Theme { name: "monokai", title: "Monokai", bar_bg: "#272822", bar_fg: "#f8f8f2", accent: "#a6e22e", on_accent: "#272822", label: "#66d9ef", button_bg: "#49483e", button_fg: "#f8f8f2", muted_bg: "#75715e", line: "#49483e", soft: "#3e3d32", soft_active: "#a6e22e", gutter: "#1e1f1c", band: "#30312c", band_active: "#414339", dim: "#a6a69c", light: false },
    Theme { name: "tokyo", title: "Tokyo Night", bar_bg: "#1a1b26", bar_fg: "#c0caf5", accent: "#7aa2f7", on_accent: "#1a1b26", label: "#bb9af7", button_bg: "#292e42", button_fg: "#c0caf5", muted_bg: "#3b4261", line: "#3b4261", soft: "#24283b", soft_active: "#7dcfff", gutter: "#16161e", band: "#1b1d2b", band_active: "#2f3451", dim: "#7982a9", light: false },
    Theme { name: "catppuccin", title: "Catppuccin Mocha", bar_bg: "#1e1e2e", bar_fg: "#cdd6f4", accent: "#89b4fa", on_accent: "#1e1e2e", label: "#cba6f7", button_bg: "#313244", button_fg: "#cdd6f4", muted_bg: "#45475a", line: "#45475a", soft: "#28283d", soft_active: "#89dceb", gutter: "#181825", band: "#242438", band_active: "#363653", dim: "#9399b2", light: false },
];

/// Divider shapes. Their colours come from the theme.
pub const BORDERS: [(&str, &str); 5] = [
    ("lines", "Lines (default)"),
    ("soft", "Soft lines"),
    ("gutter", "Lines in a gutter"),
    ("quiet", "Soft lines, active title only"),
    ("band", "Soft band without lines"),
];

/// Divider colours: (name, title, on dark themes, on the light theme).
/// "theme" keeps each shape's own colour. The others paint the lines, or
/// the band, of inactive terminals; the active one keeps the theme's colours
/// so focus stays visible. A curated set, not free choice: each has a clear
/// hue, unlike the greys terminals use for text, and at least 3:1 contrast
/// (WCAG, non-text) on every theme's background. Tests enforce both.
pub const COLORS: [(&str, &str, &str, &str); 10] = [
    ("theme", "Theme colour", "", ""),
    ("blue", "Blue", "#5b8def", "#2f5fbf"),
    ("teal", "Teal", "#3fb6a8", "#0f766e"),
    ("green", "Green", "#7fbf6a", "#3f7f2a"),
    ("amber", "Amber", "#d4a23a", "#8a5a00"),
    ("rose", "Rose", "#d46a8a", "#a3324f"),
    ("purple", "Purple", "#9b7fd4", "#6b46b3"),
    ("cyan", "Cyan", "#56c8d8", "#16758a"),
    ("orange", "Orange", "#e08b4f", "#a65316"),
    ("pink", "Pink", "#d783c7", "#a33d91"),
];

const PLAIN_TITLE: &str = " #{@label} · #{pane_current_command} ";

/// The three tmux pane options for a theme, divider shape and colour.
fn borders(t: &Theme, shape: &str, color: &str) -> [String; 3] {
    let pick = |own: &'static str| -> String {
        COLORS
            .iter()
            .find(|c| c.0 == color && !c.2.is_empty())
            .map_or(own, |c| if t.light { c.3 } else { c.2 })
            .to_string()
    };
    let wide = format!(
        "  #{{?pane_active,#[fg={} bold],#[fg={}]}}#{{@label}}#[nobold] · #{{pane_current_command}}  ",
        t.accent, t.dim
    );
    let (border, active, title) = match shape {
        "soft" => (format!("fg={}", pick(t.soft)), format!("fg={}", t.soft_active), wide),
        "gutter" => (
            format!("fg={},bg={}", pick(t.line), t.gutter),
            format!("fg={},bg={}", t.accent, t.gutter),
            wide,
        ),
        "quiet" => {
            let c = pick(t.soft);
            (format!("fg={c}"), format!("fg={c}"), wide)
        }
        // The line takes the band's colour, so only a soft band remains. A
        // chosen colour only tints the band: titles are drawn on it.
        "band" => {
            let band = if pick(t.band) == t.band {
                t.band.to_string()
            } else {
                mix(&pick(t.band), t.band, 0.18)
            };
            (format!("bg={band},fg={band}"), format!("bg={0},fg={0}", t.band_active), wide)
        }
        _ => (format!("fg={}", pick(t.line)), format!("fg={}", t.accent), PLAIN_TITLE.into()),
    };
    [border, active, title]
}

/// Every option a theme sets, as (option, value).
fn options(t: &Theme, shape: &str, color: &str) -> Vec<(&'static str, String)> {
    let [border, active, title] = borders(t, shape, color);
    vec![
        ("@varanda_accent", t.accent.into()),
        ("@varanda_on_accent", t.on_accent.into()),
        ("@varanda_label", t.label.into()),
        ("@varanda_button_bg", t.button_bg.into()),
        ("@varanda_button_fg", t.button_fg.into()),
        ("@varanda_muted_bg", t.muted_bg.into()),
        ("pane-border-style", border),
        ("pane-active-border-style", active),
        ("pane-border-format", title),
        // Last: changing it redraws every status line with the new colours.
        ("status-style", format!("bg={},fg={}", t.bar_bg, t.bar_fg)),
    ]
}

/// The full choice: theme, divider shape and divider colour.
#[derive(Clone, Copy, PartialEq)]
pub struct Choice {
    theme: usize,
    shape: usize,
    color: usize,
}

/// Show a choice on the running Varanda server, in one tmux call.
pub fn apply(c: Choice) -> Result<()> {
    let opts = options(&THEMES[c.theme], BORDERS[c.shape].0, COLORS[c.color].0);
    let mut args = Vec::new();
    for (i, (name, value)) in opts.iter().enumerate() {
        if i > 0 {
            args.push(";");
        }
        args.extend(["set-option", "-g", name, value.as_str()]);
    }
    cmd(&args).map(|_| ())
}

fn theme(name: &str) -> Option<usize> {
    THEMES.iter().position(|t| t.name == name)
}
fn shape(name: &str) -> Option<usize> {
    BORDERS.iter().position(|b| b.0 == name)
}
fn color(name: &str) -> Option<usize> {
    COLORS.iter().position(|c| c.0 == name)
}
fn read(file: &str) -> Option<String> {
    Some(fs::read_to_string(base().join(file)).ok()?.trim().to_string())
}
/// The saved choice; anything missing or unknown falls back to the default.
pub fn saved() -> Choice {
    Choice {
        theme: read("theme").and_then(|n| theme(&n)).unwrap_or(0),
        shape: read("borders").and_then(|n| shape(&n)).unwrap_or(0),
        color: read("border-color").and_then(|n| color(&n)).unwrap_or(0),
    }
}
/// Apply the saved choice after bar.conf has reset the defaults.
pub fn restore() -> Result<()> {
    apply(saved())
}

/// Remember one choice. The default is stored as no file at all.
fn remember(file: &str, value: &str, default: &str) -> Result<()> {
    if !base().is_dir() {
        crate::init()?;
    }
    let path = base().join(file);
    if value == default {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        };
    }
    write_private(&path, &format!("{value}\n"))
}
fn save(c: Choice) -> Result<()> {
    remember("theme", THEMES[c.theme].name, THEMES[0].name)?;
    remember("borders", BORDERS[c.shape].0, BORDERS[0].0)?;
    remember("border-color", COLORS[c.color].0, COLORS[0].0)?;
    // Without a server the choice still applies at the next start.
    let _ = apply(c);
    Ok(())
}

/// `varanda themes …`, `varanda borders …` and `varanda borders color …`.
pub fn run(kind: &str, args: &[String]) -> Result<()> {
    let mut c = saved();
    let (args, list, index, label): (&[String], Vec<(&str, &str)>, &mut usize, &str) =
        match (kind, args.first().map(String::as_str)) {
            ("themes", _) => (
                args,
                THEMES.iter().map(|t| (t.name, t.title)).collect(),
                &mut c.theme,
                "theme",
            ),
            (_, Some("color")) => (
                &args[1..],
                COLORS.iter().map(|c| (c.0, c.1)).collect(),
                &mut c.color,
                "divider colour",
            ),
            _ => (args, BORDERS.to_vec(), &mut c.shape, "divider style"),
        };
    match args {
        [a] if a == "status" => {
            println!(
                "Theme: {} · dividers: {} · colour: {}",
                THEMES[c.theme].name, BORDERS[c.shape].0, COLORS[c.color].0
            );
            Ok(())
        }
        [a] if a == "list" => {
            for (i, (name, title)) in list.iter().enumerate() {
                let mark = if i == *index { "*" } else { " " };
                println!("{mark} {name:<10} {title}");
            }
            Ok(())
        }
        [name] => match list.iter().position(|(n, _)| n == name) {
            Some(i) => {
                *index = i;
                save(c)
            }
            None => Err(format!("Unknown {label} {name}. Add list to see the names.")),
        },
        _ => Err("Use varanda themes, varanda borders or varanda borders color with list, status or a name.".into()),
    }
}

/// Menu + → Themes…: open the live picker over the client that clicked.
pub fn open(p: &str, client: Option<&str>) -> Result<()> {
    let pid = client.ok_or("Reload the toolbar with varanda --reload to use Themes.")?;
    let (_, tty) = crate::snippets::binding::client(pid)?;
    let size = cmd(&["display-message", "-p", "-c", &tty, "#{client_width} #{client_height}"])?;
    let (w, h) = size
        .split_once(' ')
        .and_then(|(w, h)| Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?)))
        .ok_or("Could not read the window size.")?;
    // Three lists side by side when they fit, otherwise one at a time.
    let (pw, ph) = if w >= WIDE_W + 2 && h >= WIDE_H + 2 {
        (WIDE_W, WIDE_H)
    } else {
        (NARROW_W.min(w.saturating_sub(2)), NARROW_H.min(h.saturating_sub(2)))
    };
    if pw < NARROW_W || ph < NARROW_H {
        return Err(format!(
            "The window is too small for Themes ({w}×{h}). Enlarge it, or run varanda themes list in a shell."
        ));
    }
    let exe = std::env::current_exe().map_err(err)?;
    let bin = exe.to_str().ok_or("The installation path must be valid UTF-8.")?;
    let (pw, ph) = (pw.to_string(), ph.to_string());
    use std::os::unix::process::CommandExt;
    let e = crate::tmux()
        .args([
            "display-popup", "-E", "-c", &tty, "-t", p, "-w", &pw, "-h", &ph, "-T", " Themes ",
            "--", bin, "themes", "pick", &tty,
        ])
        .exec();
    Err(e.to_string())
}

/// Popup sizes, border included: three columns, or one list at a time.
const WIDE_W: u16 = 78;
const WIDE_H: u16 = 16;
const NARROW_W: u16 = 40;
const NARROW_H: u16 = 14;

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

/// `amount` of colour `a` over colour `b`, as #rrggbb.
fn mix(a: &str, b: &str, amount: f32) -> String {
    let (Some(x), Some(y)) = (rgb(a), rgb(b)) else {
        return b.to_string();
    };
    let m = |p: u8, q: u8| (p as f32 * amount + q as f32 * (1.0 - amount)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", m(x.0, y.0), m(x.1, y.1), m(x.2, y.2))
}

fn rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
/// A few blocks of the theme's own colours.
fn swatch(t: &Theme) -> String {
    [t.bar_bg, t.accent, t.label, t.button_bg]
        .iter()
        .filter_map(|c| rgb(c))
        .map(|(r, g, b)| format!("\x1b[38;2;{r};{g};{b}m██"))
        .collect::<String>()
        + "\x1b[0m"
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The popup: arrows preview at once, Enter keeps. Anything else that ends
/// it (Esc, q, Ctrl+C, a closed terminal, a detached client, an error) puts
/// back the saved choice, so a preview never outlives the picker.
pub fn pick(tty: Option<&str>) -> Result<()> {
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGHUP, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
    }
    let kept = (|| {
        terminal::enable_raw_mode().map_err(err)?;
        let _screen = Screen;
        execute!(io::stdout(), EnterAlternateScreen, Hide).map_err(err)?;
        choose(tty)
    })();
    match kept {
        Ok(Some(c)) => save(c),
        Ok(None) => apply(saved()),
        Err(e) => {
            let _ = apply(saved());
            Err(e)
        }
    }
}

/// Wait up to `ms` for keyboard input. `None` means the terminal is gone:
/// tmux closes the popup's pty without a signal, and crossterm would then
/// spin on end-of-file inside its own poll instead of returning.
fn input(ms: i32) -> Option<bool> {
    let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd for the duration of the call.
    let r = unsafe { libc::poll(&mut fd, 1, ms) };
    if r < 0 {
        return (io::Error::last_os_error().kind() == io::ErrorKind::Interrupted).then_some(false);
    }
    if fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
        return None;
    }
    Some(r > 0)
}

/// The client still shows the popup.
fn attached(tty: &str) -> bool {
    cmd(&["list-clients", "-F", "#{client_tty}"]).map_or(true, |l| l.lines().any(|t| t == tty))
}

fn choose(tty: Option<&str>) -> Result<Option<Choice>> {
    let mut c = saved();
    let mut col = 0;
    let mut idle = 0;
    loop {
        draw(c, col).map_err(err)?;
        // Wake regularly to notice a hangup or a client that went away.
        // Keys crossterm already buffered come first.
        while !event::poll(std::time::Duration::ZERO).map_err(err)? {
            match input(250) {
                None => return Ok(None),
                Some(true) => break,
                Some(false) => {}
            }
            idle += 1;
            if STOP.load(std::sync::atomic::Ordering::SeqCst)
                || idle % 4 == 0 && tty.is_some_and(|t| !attached(t))
            {
                return Ok(None);
            }
        }
        if STOP.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(None);
        }
        let Event::Key(k) = event::read().map_err(err)? else {
            continue;
        };
        if k.kind == KeyEventKind::Release {
            continue;
        }
        let before = c;
        let (cur, len) = match col {
            0 => (&mut c.theme, THEMES.len()),
            1 => (&mut c.shape, BORDERS.len()),
            _ => (&mut c.color, COLORS.len()),
        };
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => *cur = (*cur + len - 1) % len,
            KeyCode::Down | KeyCode::Char('j') => *cur = (*cur + 1) % len,
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => col = (col + 1) % 3,
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => col = (col + 2) % 3,
            KeyCode::Enter => return Ok(Some(c)),
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return Ok(None),
            KeyCode::Esc | KeyCode::Char('q') => return Ok(None),
            _ => {}
        }
        if c != before {
            apply(c)?;
        }
    }
}

/// Rows of each list, as (heading, rows, selected row).
fn lists(c: Choice) -> [(&'static str, Vec<String>, usize); 3] {
    let light = THEMES[c.theme].light;
    [
        ("Theme", THEMES.iter().map(|t| format!("{:<17} {}", t.title, swatch(t))).collect(), c.theme),
        ("Dividers", BORDERS.iter().map(|b| b.1.to_string()).collect(), c.shape),
        (
            "Divider colour",
            COLORS
                .iter()
                .map(|(_, title, dark, lite)| match rgb(if light { lite } else { dark }) {
                    Some((r, g, b)) => format!("{title:<12} \x1b[38;2;{r};{g};{b}m━━\x1b[0m"),
                    None => title.to_string(),
                })
                .collect(),
            c.color,
        ),
    ]
}

fn row(out: &mut impl Write, x: u16, y: u16, text: &str, selected: bool, active: bool) -> io::Result<()> {
    let marker = if selected { "›" } else { " " };
    // Reverse video marks the cursor of the list in use; bold marks the
    // current value of the others. Swatches keep their own colours.
    let style = match (selected, active) {
        (true, true) => "\x1b[7m",
        (true, false) => "\x1b[1m",
        _ => "",
    };
    queue!(out, MoveTo(x, y), Print(format!("{style}{marker} {text}\x1b[0m")))
}

fn draw(c: Choice, col: usize) -> io::Result<()> {
    let mut out = io::stdout();
    let (w, _) = terminal::size().unwrap_or((NARROW_W - 2, NARROW_H - 2));
    queue!(out, Clear(ClearType::All))?;
    let lists = lists(c);
    let footer;
    if w >= WIDE_W - 2 {
        for (i, (head, rows, sel)) in lists.iter().enumerate() {
            let x = [1, 29, 59][i];
            let active = i == col;
            let head = if active { format!("\x1b[1;4m{head}\x1b[0m") } else { format!("\x1b[2m{head}\x1b[0m") };
            queue!(out, MoveTo(x + 2, 0), Print(head))?;
            for (r, text) in rows.iter().enumerate() {
                row(&mut out, x, 2 + r as u16, text, r == *sel, active)?;
            }
        }
        footer = "↑↓ preview   Tab/←→ switch list   Enter keep   Esc undo";
    } else {
        // One list at a time; the headings act as tabs.
        let mut x = 1;
        for (i, (head, _, _)) in lists.iter().enumerate() {
            let head = if i == col { format!("\x1b[1;4m{head}\x1b[0m") } else { format!("\x1b[2m{head}\x1b[0m") };
            queue!(out, MoveTo(x, 0), Print(head))?;
            x += [6, 9, 15][i];
        }
        let (_, rows, sel) = &lists[col];
        for (r, text) in rows.iter().enumerate() {
            row(&mut out, 1, 2 + r as u16, text, r == *sel, true)?;
        }
        footer = "↑↓ preview  Tab list  Enter  Esc";
    }
    queue!(
        out,
        MoveTo(1, 10),
        Print(format!("\x1b[2m{footer}\x1b[0m")),
        MoveTo(1, 11),
        Print("\x1b[2mApplies to all workspaces.\x1b[0m")
    )?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_paints_inactive_dividers_only() {
        let t = &THEMES[0];
        for (shape, _) in BORDERS {
            let [own, own_active, _] = borders(t, shape, "theme");
            let [blue, blue_active, _] = borders(t, shape, "blue");
            assert_ne!(own, blue, "{shape}");
            // The band is only tinted by the colour; the others use it as is.
            assert_eq!(blue.contains("#5b8def"), shape != "band", "{shape}");
            if shape != "quiet" {
                assert_eq!(own_active, blue_active, "{shape}");
            }
        }
    }

    #[test]
    fn default_theme_matches_the_toolbar() {
        for (name, value) in options(&THEMES[0], BORDERS[0].0, COLORS[0].0) {
            let line = format!("set -g {name} '{value}'");
            assert!(crate::BAR.contains(&line), "bar.conf lacks: {line}");
        }
    }

    #[test]
    fn names_are_unique_plain_and_colours_valid() {
        for (i, t) in THEMES.iter().enumerate() {
            assert!(t.name.bytes().all(|b| b.is_ascii_lowercase()), "{}", t.name);
            assert!(THEMES[i + 1..].iter().all(|o| o.name != t.name));
            for c in [t.bar_bg, t.accent, t.label, t.button_bg, t.muted_bg, t.line, t.soft,
                t.soft_active, t.gutter, t.band, t.band_active, t.dim, t.on_accent, t.bar_fg]
            {
                assert!(rgb(c).is_some() && c.len() == 7, "{} {c}", t.name);
            }
        }
        for (i, b) in BORDERS.iter().enumerate() {
            assert!(BORDERS[i + 1..].iter().all(|o| o.0 != b.0));
        }
        for (i, c) in COLORS.iter().enumerate() {
            assert!(COLORS[i + 1..].iter().all(|o| o.0 != c.0));
            assert!(i == 0 || rgb(c.2).is_some() && rgb(c.3).is_some(), "{}", c.0);
        }
    }

    /// WCAG 2 relative luminance and contrast ratio.
    fn contrast(a: &str, b: &str) -> f64 {
        let lum = |h: &str| {
            let (r, g, b) = rgb(h).unwrap();
            let f = |c: u8| {
                let c = c as f64 / 255.0;
                if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn divider_colours_contrast_and_are_not_grey() {
        for t in &THEMES {
            // The theme's bar, plus pure black or white for the terminal itself.
            let backgrounds = [t.bar_bg, if t.light { "#ffffff" } else { "#000000" }];
            for c in &COLORS[1..] {
                let hex = if t.light { c.3 } else { c.2 };
                let (r, g, b) = rgb(hex).unwrap();
                let chroma = r.max(g).max(b) - r.min(g).min(b);
                assert!(chroma >= 80, "{} is greyish ({chroma})", c.0);
                for bg in backgrounds {
                    let ratio = contrast(hex, bg);
                    assert!(ratio >= 3.0, "{} on {} ({}): {ratio:.2}", c.0, bg, t.name);
                }
            }
        }
    }

    #[test]
    fn titles_stay_readable_on_a_tinted_band() {
        for t in &THEMES {
            for c in &COLORS {
                let [border, _, _] = borders(t, "band", c.0);
                let band = border.strip_prefix("bg=").unwrap().split(',').next().unwrap();
                let ratio = contrast(t.dim, band);
                assert!(ratio >= 3.0, "{} {} band {band}: {ratio:.2}", t.name, c.0);
            }
        }
    }

    #[test]
    fn every_shape_gives_distinct_options() {
        let all: Vec<_> = BORDERS.iter().map(|b| borders(&THEMES[0], b.0, "theme")).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|o| o != a));
        }
    }
}
