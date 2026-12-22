use std::{
    path::Path,
    str::FromStr,
    sync::OnceLock,
    time::{Duration, Instant},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{
        Color, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
    },
    parsing::{SyntaxReference, SyntaxSet},
    util::LinesWithEndings,
};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_LINE: usize = 2000;
const BUDGET: Duration = Duration::from_secs(5);
const PLAIN: u32 = 0xdce7ed;

/// Character range, 0xRRGGBB colour and italics.
pub type Span = (i32, i32, u32, bool);

#[derive(Default)]
pub struct Highlighted {
    pub language: String,
    pub spans: Vec<Span>,
}

fn color(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color { r, g, b, a: 255 }
}

// Varanda's own palette, shared with Reader.
fn theme() -> Theme {
    let item = |scope, rgb, style: Option<FontStyle>| ThemeItem {
        scope: ScopeSelectors::from_str(scope).unwrap(),
        style: StyleModifier {
            foreground: Some(color(rgb)),
            background: None,
            font_style: style,
        },
    };
    Theme {
        settings: ThemeSettings {
            foreground: Some(color(PLAIN)),
            ..Default::default()
        },
        scopes: vec![
            item("comment", 0x9aafc1, Some(FontStyle::ITALIC)),
            item("string, markup.raw, markup.inserted", 0xf2cc8f, None),
            item("constant, support.constant", 0xf0a58f, None),
            item("keyword, storage, markup.heading", 0x87dec1, None),
            item("keyword.operator", 0xb8cad8, None),
            item(
                "entity.name, support.function, variable.function, markup.underline.link",
                0x98c6f7,
                None,
            ),
            item(
                "support.type, entity.other.attribute-name, variable.parameter",
                0xc9b6f2,
                None,
            ),
        ],
        ..Default::default()
    }
}

fn loaded() -> &'static (SyntaxSet, Theme) {
    static LOADED: OnceLock<(SyntaxSet, Theme)> = OnceLock::new();
    LOADED.get_or_init(|| (two_face::syntax::extra_newlines(), theme()))
}

/// A fenced block, by the language name written on its fence.
pub fn code(language: &str, text: &str) -> Vec<Span> {
    match loaded().0.find_syntax_by_token(language) {
        Some(syntax) => paint(syntax, text),
        None => vec![],
    }
}

/// Runs on a worker thread. Large files keep plain text, and a slow grammar
/// stops at the time budget with the rest left plain.
pub fn highlight(path: &Path, text: &str) -> Highlighted {
    let (set, _) = loaded();
    let find = |s: Option<&std::ffi::OsStr>| set.find_syntax_by_extension(s?.to_str()?);
    let Some(syntax) = find(path.file_name())
        .or_else(|| find(path.extension()))
        .or_else(|| set.find_syntax_by_first_line(text.lines().next()?))
    else {
        return Highlighted::default();
    };
    Highlighted {
        language: syntax.name.clone(),
        spans: paint(syntax, text),
    }
}

fn paint(syntax: &SyntaxReference, text: &str) -> Vec<Span> {
    let (set, theme) = loaded();
    let mut spans: Vec<Span> = vec![];
    if text.len() > MAX_BYTES {
        return spans;
    }
    let started = Instant::now();
    let mut lines = HighlightLines::new(syntax, theme);
    let mut at = 0;
    for line in LinesWithEndings::from(text) {
        if line.len() > MAX_LINE {
            at += line.chars().count() as i32;
            continue;
        }
        if started.elapsed() > BUDGET {
            break;
        }
        let Ok(parts) = lines.highlight_line(line, set) else {
            break;
        };
        for (style, part) in parts {
            let end = at + part.chars().count() as i32;
            let Color { r, g, b, .. } = style.foreground;
            let rgb = u32::from_be_bytes([0, r, g, b]);
            let italic = style.font_style.contains(FontStyle::ITALIC);
            if rgb != PLAIN || italic {
                match spans.last_mut() {
                    Some(last) if (last.1, last.2, last.3) == (at, rgb, italic) => last.1 = end,
                    _ => spans.push((at, end, rgb, italic)),
                }
            }
            at = end;
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_project_files() {
        for (file, language) in [
            ("main.rs", "Rust"),
            ("Cargo.toml", "TOML"),
            ("app.ts", "TypeScript"),
            ("app.tsx", "TypeScriptReact"),
            ("Dockerfile", "Dockerfile"),
            ("analysis.R", "R"),
            ("data.json", "JSON"),
        ] {
            assert_eq!(highlight(Path::new(file), "x\n").language, language);
        }
        let script = highlight(Path::new("run"), "#!/bin/bash\n");
        assert!(script.language.contains("bash"), "{}", script.language);
        assert_eq!(highlight(Path::new("notes"), "hello\n").language, "");
    }

    #[test]
    fn spans_count_characters() {
        let text = "let é = \"olá\"; // fim\n";
        let spans = highlight(Path::new("a.rs"), text).spans;
        let chars: Vec<char> = text.chars().collect();
        let part = |s: &Span| chars[s.0 as usize..s.1 as usize].iter().collect::<String>();
        assert!(spans.iter().any(|s| part(s) == "\"olá\""), "{spans:?}");
        assert!(spans.iter().any(|s| s.3 && part(s).starts_with("// fim")));
    }
}
