//! Optional, local question alerts. Screen text never leaves this poll.
use crate::{
    base, err,
    foreground::{foreground, App},
    snippets::binding::{query, Process},
    Result,
};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    f32::consts::TAU,
    fs,
    hash::{Hash, Hasher},
    io::Write,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

// Original, short two-note bell. Slightly inharmonic overtones fade first.
fn tone() -> Vec<u8> {
    let mut bytes = Vec::with_capacity(48_000);
    for i in 0..24_000 {
        let t = i as f32 / 48_000.;
        let mut sample = 0.;
        for (start, hz) in [(0., 987.77), (0.074, 1479.98)] {
            let age = t - start;
            if age >= 0. {
                let phase = TAU * hz * age;
                let envelope = (age * 500.).min(1.) * (-10.5 * age).exp();
                sample += envelope
                    * (phase.sin()
                        + 0.32 * (2.015 * phase).sin() * (-16. * age).exp()
                        + 0.13 * (3.76 * phase).sin() * (-45. * age).exp());
            }
        }
        let fade = ((0.5 - t) * 100.).min(1.);
        bytes.extend_from_slice(&((sample * fade * 7200.) as i16).to_le_bytes());
    }
    bytes
}

pub fn play() -> Result<()> {
    let audio = tone();
    for args in [
        &[
            "paplay",
            "--raw",
            "--rate=48000",
            "--channels=1",
            "--format=s16le",
            "--stream-name=Varanda",
        ][..],
        &[
            "pw-play",
            "--raw",
            "--rate=48000",
            "--channels=1",
            "--format=s16",
            "-",
        ],
        &[
            "aplay", "-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "1",
        ],
    ] {
        let Ok(mut child) = Command::new("timeout")
            .args(["-k", "0.2", "2"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let written = child.stdin.take().unwrap().write_all(&audio);
        if child.wait().is_ok_and(|s| s.success()) && written.is_ok() {
            return Ok(());
        }
    }
    Err("Could not play the chime. Check paplay, pw-play or aplay and the audio output.".into())
}

pub fn enabled() -> bool {
    base().join("chime").is_file()
}

pub fn set(on: bool) -> Result<()> {
    let path = base().join("chime");
    if on {
        if !base().is_dir() {
            crate::init()?;
        }
        crate::write_private(&path, "on\n")?;
        start()
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        }
    }
}

pub fn start() -> Result<()> {
    if crate::list()?.is_empty() {
        return Ok(());
    }
    // Launch from tmux so the monitor outlives the picker and detached clients.
    let bin = std::env::current_exe().map_err(err)?;
    if !bin.is_file() {
        return Err("Varanda was replaced. Reload it before starting the chime.".into());
    }
    crate::cmd(&[
        "set-environment",
        "-g",
        "VARANDA_CHIME_BIN",
        bin.to_str().ok_or("Invalid path.")?,
    ])?;
    crate::cmd(&[
        "run-shell",
        "-b",
        r#""$VARANDA_CHIME_BIN" chime watch #{pid}"#,
    ])?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    match args {
        [action] if action == "test" => play(),
        [action] if action == "status" => {
            println!(
                "Agent question chime is {}.",
                if enabled() { "on" } else { "off" }
            );
            Ok(())
        }
        [action] if action == "on" || action == "off" => set(action == "on"),
        [action, pid] if action == "watch" => watch(pid.parse().map_err(|_| "Invalid server.")?),
        _ => Err("Use varanda chime on, off, test or status.".into()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Signal {
    Dialog(u64),
    Question(u64),
    #[default]
    Idle,
}

fn fingerprint<'a>(lines: impl Iterator<Item = &'a str>) -> u64 {
    let mut hash = DefaultHasher::new();
    for word in lines.flat_map(str::split_whitespace) {
        word.hash(&mut hash);
    }
    hash.finish()
}

// Include the request and command details, but exclude the option cursor,
// editable notes and key hints. All three can change while the same dialog is open.
fn dialog_key(lines: &[&str]) -> u64 {
    let choices = lines.iter().rposition(|line| {
        let line = line.trim_start_matches(['›', '❯', '→']).trim_start();
        line.starts_with("1. ") || line.starts_with("1) ")
    });
    let end = choices.unwrap_or_else(|| lines.len().saturating_sub(1));
    let body = &lines[..end];
    let question = body.iter().rposition(|s| s.ends_with(['?', '？']));
    let start = match question {
        // Claude shows the operation above a generic confirmation question.
        Some(i) if body[i].starts_with("Do you want to proceed") => i.saturating_sub(2),
        Some(i) => i,
        None => body.len().saturating_sub(3),
    };
    fingerprint(body[start..].iter().copied())
}

fn signal(app: App, screen: &str) -> Signal {
    let (prompt, bullets) = match app {
        App::Codex => ('›', &['•'][..]),
        App::Claude => ('❯', &['⏺', '●'][..]),
        _ => return Signal::Idle,
    };
    let lines: Vec<_> = screen
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let footer = lines
        .iter()
        .rev()
        .take(4)
        .filter(|line| !line.starts_with(prompt))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let has_question = lines
        .iter()
        .any(|l| !l.starts_with(prompt) && l.ends_with(['?', '？']));
    let dialog = match app {
        App::Codex => {
            footer.contains("enter to submit answer")
                || footer.contains("to navigate questions")
                || footer.contains("enter to submit all")
                || (footer.contains("enter to confirm")
                    && footer.contains("esc to cancel")
                    && (has_question || footer.contains("yes, proceed")))
        }
        App::Claude => {
            footer.contains("esc to cancel")
                && (footer.contains("to select")
                    || footer.contains("to confirm")
                    || footer.contains("to submit")
                    || footer.contains("tab to amend")
                    || footer.contains("to navigate")
                    || lines.iter().any(|s| s.starts_with("❯ 1.")))
                && (has_question
                    || lines
                        .iter()
                        .any(|s| s.contains("Type something") || s.contains("Chat about this")))
        }
        _ => false,
    };
    if dialog {
        return Signal::Dialog(dialog_key(&lines));
    }
    // Only look above the input line. A draft ending in '?' is never a question
    // from the assistant. Require a visible assistant marker before the last line.
    let Some(index) = lines.iter().rposition(|line| line.starts_with(prompt)) else {
        return Signal::Idle;
    };
    let mut output = lines[..index]
        .iter()
        .rev()
        .copied()
        .filter(|s| !s.starts_with("──"));
    let Some(last) = output.find(|s| !s.starts_with(['✻', '✽', '✢', '✶', '✳', '✦', '✧']))
    else {
        return Signal::Idle;
    };
    let end = last.trim_end_matches(['*', '_', '”', '"', '’', '»', ')']);
    if !end.ends_with(['?', '？']) {
        return Signal::Idle;
    }
    let mut answer = Vec::new();
    for line in std::iter::once(last).chain(output) {
        if line.starts_with(prompt) {
            break;
        }
        answer.push(line);
        if line.starts_with(bullets) {
            return Signal::Question(fingerprint(answer.into_iter().rev()));
        }
    }
    Signal::Idle
}

#[derive(Default)]
struct Seen {
    agent: Option<Process>,
    visible: Signal,
}
impl Seen {
    fn update(&mut self, agent: Process, signal: Signal) -> bool {
        let changed = self.agent != Some(agent) || self.visible != signal;
        self.agent = Some(agent);
        self.visible = signal;
        changed && signal != Signal::Idle
    }
}

fn watch(server: u32) -> Result<()> {
    let Some(_guard) = crate::try_dialog_lock(&format!("agent.chime.{server}"))? else {
        return Ok(());
    };
    // Continue observing the panes during playback. Each event gets a separate
    // sound, including simultaneous requests in different workspaces.
    let (alerts, events) = mpsc::channel::<()>();
    thread::spawn(move || {
        for () in events {
            if !enabled() {
                break;
            }
            let _ = play();
        }
    });
    let mut seen = HashMap::<String, Seen>::new();
    let mut first = true;
    let mut failures = 0;
    while enabled() {
        let Ok(rows) = query(&[
            "list-panes",
            "-a",
            "-F",
            "#{pid} #{pane_id} #{pane_pid} #{pane_height} #{cursor_y} #{cursor_flag} #{pane_in_mode} #{@uid}",
        ]) else {
            failures += 1;
            if failures >= 3 {
                break;
            }
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        failures = 0;
        let mut next = HashMap::new();
        let mut has_agents = false;
        for row in rows.lines() {
            let fields: Vec<_> = row.split_whitespace().collect();
            let [pid, pane, root, height, cursor, cursor_flag, mode, uid] = fields.as_slice()
            else {
                continue;
            };
            if pid.parse() != Ok(server) {
                return Ok(());
            }
            if !crate::pane_id(pane) || !crate::valid(uid) {
                continue;
            }
            let state = next
                .entry(pane.to_string())
                .or_insert_with(|| seen.remove(*pane).unwrap_or_default());
            if *mode != "0" {
                continue;
            }
            let Some((root, _)) = root.parse().ok().and_then(Process::read) else {
                continue;
            };
            let Ok((agent, _, app @ (App::Codex | App::Claude))) = foreground(root) else {
                continue;
            };
            has_agents = true;
            let Ok(height) = height.parse::<usize>() else {
                continue;
            };
            let Ok(cursor) = cursor.parse::<usize>() else {
                continue;
            };
            // A selection dialog can hide the cursor and park it at (0,0).
            let end = if *cursor_flag == "0" {
                height
            } else {
                height.min(cursor + 12)
            };
            let start = end.saturating_sub(20).to_string();
            let end = end.saturating_sub(1).to_string();
            if let Ok(screen) = query(&["capture-pane", "-p", "-t", pane, "-S", &start, "-E", &end])
            {
                // Ignore blank frames during a redraw. The initial sample
                // establishes a baseline without replaying existing requests.
                if !screen.trim().is_empty() && state.update(agent, signal(app, &screen)) && !first
                {
                    let _ = alerts.send(());
                }
            }
        }
        seen = next;
        first = false;
        thread::sleep(Duration::from_millis(if has_agents { 250 } else { 1000 }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_only_from_assistant() {
        for (app, screen) in [
            (
                App::Codex,
                "• Posso instalar?\n\n› Ask Codex to do anything\n? for shortcuts",
            ),
            (
                App::Claude,
                "⏺ Quer continuar?\n✻ Cooked for 5s\n─────\n❯ \n─────",
            ),
            (App::Codex, "• Qual **opção?**\n› rascunho"),
        ] {
            assert!(matches!(signal(app, screen), Signal::Question(_)));
        }
        for (app, screen) in [
            (App::Bash, "• Qual?\n› "),
            (App::Codex, "• Done.\n› enter to submit answer"),
            (
                App::Codex,
                "• Finalizado.\n› Posso instalar?\n? for shortcuts",
            ),
            (App::Claude, "❯ Qual opção?\n⏺ Pronto.\n❯ "),
            (App::Codex, "• Pergunta?\n  Outra informação.\n› "),
        ] {
            assert_eq!(signal(app, screen), Signal::Idle)
        }
    }

    #[test]
    fn redraws_and_option_changes_do_not_repeat() {
        let agent = Process::current().unwrap();
        let mut seen = Seen::default();
        for (screen,expected) in [
            ("• Posso continuar?\n›",true),
            ("• Posso\n  continuar?\n› texto",false),
            ("• Qual opção?\n›",true),
            ("A ou B?\nenter to submit answer · esc to interrupt",true),
            ("A ou B?\n←/→ to navigate questions · esc to interrupt",false),
            ("• Trabalhando...",false),
            ("Would you like to run the following command?\nPress enter to confirm or esc to cancel",true),
        ] {assert_eq!(seen.update(agent,signal(App::Codex,screen)),expected)}
        assert!(matches!(
            signal(
                App::Claude,
                "Do you want to proceed?\n❯ 1. Yes\n  2. No\nEsc to cancel · Tab to amend"
            ),
            Signal::Dialog(_)
        ));
    }

    #[test]
    fn successive_dialogs_and_reopened_questions_ring_again() {
        let agent = Process::current().unwrap();
        for (app, hints, arrow) in [
            (App::Codex, "Press enter to confirm or esc to cancel", "›"),
            (App::Claude, "Enter to select · Esc to cancel", "❯"),
        ] {
            let mut seen = Seen::default();
            let dialog = |command: &str, first: bool| {
                let choices = if first {
                    format!("{arrow} 1. Yes\n  2. No")
                } else {
                    format!("  1. Yes\n{arrow} 2. No")
                };
                signal(
                    app,
                    &format!("Do you want to proceed?\n{command}\n{choices}\n{hints}"),
                )
            };
            assert!(seen.update(agent, dialog("one", true)));
            assert!(!seen.update(agent, dialog("one", false)));
            assert!(seen.update(agent, dialog("two", true)));
            assert!(!seen.update(agent, Signal::Idle));
            assert!(seen.update(agent, dialog("two", true)));
            assert!(!seen.update(agent, dialog("two", true)));
        }
        let mut seen = Seen::default();
        for file in ["one.txt", "two.txt"] {
            let request = format!("Edit {file}\nDo you want to proceed?\n❯ 1. Yes\n2. No\nEsc to cancel · Tab to amend");
            assert!(seen.update(agent, signal(App::Claude, &request)));
        }
        assert!(seen.update(agent, Signal::Question(7)));
        assert!(!seen.update(agent, Signal::Question(7)));
        assert!(!seen.update(agent, Signal::Idle));
        assert!(seen.update(agent, Signal::Question(7)));
    }

    #[test]
    fn bell_has_a_quiet_attack_and_tail() {
        let bytes = tone();
        assert_eq!(bytes.len(), 48000);
        let samples: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
            .collect();
        assert_eq!(samples[0], 0);
        assert!(samples.last().unwrap() < &5);
        assert!(samples.iter().all(|&s| s < 16000));
        for range in [0..3000, 3600..6500] {
            assert!(samples[range].iter().any(|&s| s > 5000));
        }
    }
}
