//! Lays out Markdown files with Reader's parser. Pure text and marks, so it
//! runs on a worker thread and tests need no display.
use super::highlight;
use crate::snippets::{
    document::{Document, Line, Node, Span, Style},
    extract::scan,
    layout::table_rows,
    state::Content,
};
use std::collections::HashMap;

const MAX_BYTES: usize = 1024 * 1024;
/// Same length, so swapping them moves nothing.
pub const COPY: &str = "  Copy  ";
pub const COPIED: &str = " Copied ";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    Heading(u8),
    Strong,
    Em,
    Inline,
    Link,
    Dim,
    Accent,
    /// Left indent of a list item or quote, in steps.
    Item(u8),
    Code,
    Table,
    /// The line above a code block, and its copy button.
    Bar,
    Button,
    /// A blank line between blocks.
    Gap,
    Color(u32, bool),
}

#[derive(Default)]
pub struct Rendered {
    pub text: String,
    /// Character ranges.
    pub marks: Vec<(i32, i32, Mark)>,
    pub links: Vec<(i32, i32, String)>,
    /// Copy buttons, with the code each one copies.
    pub copies: Vec<(i32, i32, String)>,
    /// GitHub-style heading anchors and their offsets.
    pub anchors: Vec<(String, i32)>,
    /// Tables are laid out for a width, so they follow the window.
    pub tables: bool,
    at: i32,
}

impl Rendered {
    fn push(&mut self, text: &str, marks: &[Mark]) {
        let end = self.at + text.chars().count() as i32;
        self.text.push_str(text);
        if end > self.at {
            self.marks.extend(marks.iter().map(|m| (self.at, end, *m)));
        }
        self.at = end;
    }

    /// Bold, italic and link text may hold more inline Markdown.
    fn inline(&mut self, doc: &mut Document, line: &Line, nested: bool) {
        for Span(text, style) in line {
            let start = self.at;
            let mark = match style {
                Style::Strong => Some(Mark::Strong),
                Style::Em => Some(Mark::Em),
                Style::Inline => Some(Mark::Inline),
                Style::Link(_) => Some(Mark::Link),
                Style::Dim => Some(Mark::Dim),
                Style::Head | Style::Title => Some(Mark::Accent),
                _ => None,
            };
            if nested && matches!(mark, Some(Mark::Strong | Mark::Em | Mark::Link)) {
                let inner = doc.inline(text);
                self.inline(doc, &inner, true);
            } else {
                self.push(text, &[]);
            }
            if let Some(mark) = mark.filter(|_| self.at > start) {
                self.marks.push((start, self.at, mark));
            }
            if let Style::Link(url) = style {
                if let Some(url) = doc.urls.get(usize::from(*url)) {
                    self.links.push((start, self.at, url.clone()));
                }
            }
        }
    }

    fn gap(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.push("\n", &[Mark::Gap]);
        }
    }

    fn anchor(&mut self, start: i32, seen: &mut HashMap<String, usize>) {
        let slug: String = self
            .text
            .lines()
            .next_back()
            .unwrap_or_default()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let n = seen.entry(slug.clone()).or_default();
        let name = match *n {
            0 => slug,
            n => format!("{slug}-{n}"),
        };
        *n += 1;
        self.anchors.push((name, start));
    }
}

/// None when the file passes the parser's limits.
pub fn render(source: &str, columns: usize) -> Option<Rendered> {
    if source.len() > MAX_BYTES {
        return None;
    }
    let mut doc = Document::new(Content::Markdown(flow(source)?));
    if doc.warning.is_some() {
        return None;
    }
    let mut out = Rendered::default();
    let mut seen = HashMap::new();
    for node in std::mem::take(&mut doc.nodes) {
        match node {
            Node::Heading(level, line) => {
                out.gap();
                let start = out.at;
                out.inline(&mut doc, &line, true);
                out.anchor(start, &mut seen);
                out.push("\n", &[]);
                out.marks
                    .push((start, out.at, Mark::Heading(level.min(6) as u8)));
                out.gap();
            }
            Node::Text(prefix, line) => {
                if line.is_empty() && prefix.trim().is_empty() {
                    out.gap();
                    continue;
                }
                let start = out.at;
                let marker = prefix.trim_start_matches(' ');
                let spaces = prefix.len() - marker.len();
                let mark = if marker.contains('│') {
                    Mark::Dim
                } else {
                    Mark::Accent
                };
                out.push(marker, &[mark]);
                out.inline(&mut doc, &line, true);
                out.push("\n", &[]);
                if !prefix.is_empty() {
                    out.marks
                        .push((start, out.at, Mark::Item((spaces / 2) as u8)));
                }
            }
            Node::Rule => {
                out.gap();
                out.push(&format!("{}\n", "─".repeat(columns.min(40))), &[Mark::Dim]);
                out.gap();
            }
            Node::Table(rows, aligns) => {
                out.gap();
                out.tables = true;
                let start = out.at;
                let rows: Vec<Vec<Line>> = rows
                    .iter()
                    .map(|r| r.iter().map(|c| flatten(&mut doc, c)).collect())
                    .collect();
                for mut row in table_rows(&rows, &aligns, columns) {
                    for span in &mut row {
                        span.0 = span.0.replace(PIPE, "|");
                    }
                    out.inline(&mut doc, &row, false);
                    out.push("\n", &[]);
                }
                out.marks.push((start, out.at, Mark::Table));
                out.gap();
            }
            Node::Code(i) => {
                let block = doc.blocks.get(i)?;
                out.gap();
                let bar = out.at;
                if block.language != "text" {
                    out.push(&block.language, &[Mark::Dim]);
                }
                // The view keeps this tab stop at the right edge.
                out.push("\t", &[]);
                let button = out.at;
                out.push(COPY, &[Mark::Button]);
                // Without the last line break, a shell does not run the paste.
                let body = block.body.strip_suffix('\n').unwrap_or(&block.body);
                out.copies.push((button, out.at, body.into()));
                out.push("\n", &[]);
                out.marks.push((bar, out.at, Mark::Bar));
                let start = out.at;
                for (from, to, rgb, italic) in highlight::code(&block.language, &block.body) {
                    out.marks
                        .push((start + from, start + to, Mark::Color(rgb, italic)));
                }
                out.push(&block.body, &[]);
                if !block.body.ends_with('\n') {
                    out.push("\n", &[]);
                }
                out.marks.push((start, out.at, Mark::Code));
                out.gap();
            }
            // Reader lists addresses under the text. Here links are clicked.
            Node::Url(_) => {}
        }
    }
    Some(out)
}

/// Stands for an escaped pipe while a table is split into cells.
const PIPE: char = '\u{e000}';

/// Table cells are measured before they are drawn, so markup inside bold or
/// link text is resolved first. The innermost style wins, and links stay whole.
fn flatten(doc: &mut Document, line: &Line) -> Line {
    let mut out = Line::new();
    for Span(text, style) in line {
        if !matches!(style, Style::Strong | Style::Em | Style::Link(_)) {
            out.push(Span(text.clone(), *style));
            continue;
        }
        let inner = doc.inline(text);
        for Span(text, inner) in flatten(doc, &inner) {
            let link = matches!(style, Style::Link(_));
            let style = if link || inner == Style::Plain {
                *style
            } else {
                inner
            };
            out.push(Span(text, style));
        }
    }
    out
}

fn list_item(s: &str) -> bool {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &s[digits..];
    if digits == 0 {
        ["- ", "* ", "+ "].iter().any(|m| rest.starts_with(m))
    } else {
        digits <= 9 && (rest.starts_with(". ") || rest.starts_with(") "))
    }
}

/// Lines made of one repeated mark: rules and heading underlines.
fn ruler(s: &str) -> bool {
    let bare: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    !bare.is_empty()
        && matches!(bare[0], '-' | '=' | '*' | '_')
        && bare.iter().all(|c| *c == bare[0])
}

fn starts_block(s: &str) -> bool {
    let s = s.trim_start();
    s.is_empty() || s.starts_with(['#', '>', '|', '<']) || list_item(s) || ruler(s)
}

fn delimiter(s: &str) -> bool {
    s.contains('|') && s.contains('-') && s.trim().chars().all(|c| "|-: \t".contains(c))
}

/// Match a table row to its header, as GitHub does.
fn fit(row: &str, columns: usize) -> String {
    let row = row.trim().replace("\\|", &PIPE.to_string());
    let row = row.strip_prefix('|').unwrap_or(&row);
    let row = row.strip_suffix('|').unwrap_or(row);
    let mut cells: Vec<&str> = row.split('|').map(str::trim).collect();
    cells.resize(columns, "");
    format!("| {} |", cells.join(" | "))
}

/// Images become links to the picture, and a linked badge keeps its link.
fn images(line: &str) -> String {
    let mut out = String::new();
    let mut code = false;
    let mut s = line;
    while let Some(c) = s.chars().next() {
        code ^= c == '`';
        let badge = s.starts_with("[![");
        if !code && (badge || s.starts_with("![")) {
            let body = &s[if badge { 3 } else { 2 }..];
            if let Some((alt, (src, tail))) = body
                .split_once("](")
                .filter(|(alt, _)| !alt.contains(']'))
                .and_then(|(alt, rest)| Some((alt, rest.split_once(')')?)))
            {
                let alt = if alt.is_empty() { "image" } else { alt };
                if let Some(rest) = tail.strip_prefix("](").filter(|_| badge) {
                    out.push_str(&format!("[{alt}]("));
                    s = rest;
                    continue;
                } else if !badge {
                    out.push_str(&format!("[{alt}]({src})"));
                    s = tail;
                    continue;
                }
            }
        }
        out.push(c);
        s = &s[c.len_utf8()..];
    }
    out
}

fn indent(s: &str) -> usize {
    s.len() - s.trim_start_matches(' ').len()
}

/// Leading tabs as spaces, also after a list marker.
fn untab(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    loop {
        if let Some(tail) = rest.strip_prefix('\t') {
            out.push_str(&" ".repeat(4 - out.len() % 4));
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix(' ') {
            out.push(' ');
            rest = tail;
        } else {
            break;
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match rest.as_bytes().get(digits) {
        Some(b'-' | b'*' | b'+') if digits == 0 => 1,
        Some(b'.' | b')') if digits > 0 => digits + 1,
        _ => 0,
    };
    if marker > 0 && rest[marker..].starts_with('\t') {
        out.push_str(&rest[..marker]);
        out.push(' ');
        rest = rest[marker..].trim_start_matches('\t');
    }
    out + rest
}

/// Rewrite the code forms Reader's parser does not know as closed fences
/// indented with spaces: indented blocks, tabs, and a fence still open at the
/// end, as while an agent is writing the file.
fn plain_blocks(source: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut fence: Option<(String, usize)> = None;
    let mut list = false;
    let mut blank = true;
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = untab(lines[i]);
        let text = line.trim();
        if let Some((mark, spaces)) = &fence {
            let closes = text.starts_with(mark.as_str())
                && text.chars().all(|c| mark.starts_with(c))
                && indent(&line) < spaces + 4;
            out.push(if closes || *spaces > 0 {
                line.clone()
            } else {
                lines[i].into()
            });
            if closes {
                fence = None;
            }
            i += 1;
            continue;
        }
        let first = text.chars().next().unwrap_or(' ');
        let run = text.chars().take_while(|c| *c == first).count();
        let code = indent(&line) >= 4 && blank && !list && !text.is_empty();
        if code {
            let start = i;
            while i < lines.len() {
                let line = untab(lines[i]);
                if indent(&line) < 4 && !line.trim().is_empty() {
                    break;
                }
                i += 1;
            }
            while lines[i - 1].trim().is_empty() {
                i -= 1;
            }
            let body: Vec<String> = lines[start..i].iter().map(|l| untab(l)).collect();
            let longest = body
                .iter()
                .map(|l| l.chars().filter(|c| *c == '~').count())
                .max();
            let mark = "~".repeat(longest.unwrap_or(0).max(2) + 1);
            out.push(mark.clone());
            out.extend(body.iter().map(|l| l.get(4..).unwrap_or("").to_owned()));
            out.push(mark);
            blank = false;
            continue;
        }
        if matches!(first, '`' | '~')
            && run >= 3
            && !(first == '`' && text[run..].contains('`'))
            && (indent(&line) < 4 || list)
        {
            fence = Some((first.to_string().repeat(run), indent(&line)));
        } else if list_item(line.trim_start()) {
            list = true;
        } else if blank && !text.is_empty() && indent(&line) == 0 {
            list = false;
        }
        blank = text.is_empty();
        out.push(line);
        i += 1;
    }
    if let Some((mark, spaces)) = fence {
        out.push(format!("{}{mark}", " ".repeat(spaces)));
    }
    out.join("\n")
}

/// Reader's parser takes one line per paragraph. Files wrap theirs, so join
/// the lines first. Fenced code is copied as it is.
fn flow(source: &str) -> Option<String> {
    let source = &source.replace("\r\n", "\n");
    let front = source.strip_prefix("---\n").and_then(|rest| {
        let (yaml, body) = rest.split_once("\n---\n")?;
        (!yaml.contains("```")).then(|| format!("```yaml\n{yaml}\n```\n\n{body}"))
    });
    let source = &plain_blocks(front.as_deref().unwrap_or(source));
    let (_, fences) = scan(source).ok()?;
    let mut fences = fences.into_iter().peekable();
    let lines: Vec<&str> = source.lines().collect();
    let mut out: Vec<String> = vec![];
    // Whether the next line may continue the last one.
    let mut open = false;
    let mut table = 0;
    let mut i = 0;
    while i < lines.len() {
        if let Some(fence) = fences.next_if(|f| f.start == i) {
            out.extend(lines[fence.clone()].iter().map(|l| l.to_string()));
            i = fence.end;
            (open, table) = (false, 0);
            continue;
        }
        let line = lines[i];
        i += 1;
        if table > 0 && line.contains('|') {
            out.push(if delimiter(line) {
                line.into()
            } else {
                fit(&images(line), table)
            });
            continue;
        }
        table = 0;
        if line.contains('|') && lines.get(i).is_some_and(|l| delimiter(l)) {
            let head = line.trim().replace("\\|", &PIPE.to_string());
            let head = head.strip_prefix('|').unwrap_or(&head);
            table = head.strip_suffix('|').unwrap_or(head).split('|').count();
            out.push(fit(&images(line), table));
            open = false;
            continue;
        }
        let quoted = |s: &str| s.trim_start().strip_prefix('>').map(str::to_owned);
        let last = out.last().filter(|_| open);
        let more = match (last.and_then(|l| quoted(l)), quoted(line)) {
            (Some(_), Some(inner)) => Some(inner),
            _ => Some(line.to_owned()),
        }
        .filter(|s| open && !starts_block(s));
        if let (Some(more), Some(last)) = (more, out.last_mut()) {
            last.push(' ');
            last.push_str(&images(more.trim()));
        } else {
            out.push(images(line));
        }
        let text = line.trim_start().trim_start_matches(['>', ' ']);
        open = !(text.is_empty()
            || text.starts_with(['#', '<'])
            || text.starts_with("[!")
            || ruler(text)
            || line.ends_with("  ")
            || line.ends_with('\\'));
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(r: &Rendered, mark: Mark) -> Vec<String> {
        let chars: Vec<char> = r.text.chars().collect();
        r.marks
            .iter()
            .filter(|m| m.2 == mark)
            .map(|m| chars[m.0 as usize..m.1 as usize].iter().collect())
            .collect()
    }

    #[test]
    fn joins_wrapped_paragraphs_only() {
        for (source, expected) in [
            ("one\ntwo\n\nthree", "one two\n\nthree"),
            ("- a\n  b\n- c", "- a b\n- c"),
            ("> a\n> b", "> a b"),
            ("# T\ntext", "# T\ntext"),
            ("Title\n===\ntext", "Title\n===\ntext"),
            ("```\na\nb\n```\nc", "```\na\nb\n```\nc"),
            ("a  \nb", "a  \nb"),
            ("text\n| a |\n|---|\n| 1 |", "text\n| a |\n|---|\n| 1 |"),
        ] {
            assert_eq!(flow(source).unwrap(), expected, "{source:?}");
        }
        assert!(flow("---\ntitle: x\n---\nhi")
            .unwrap()
            .starts_with("```yaml\ntitle: x\n```"));
    }

    #[test]
    fn uneven_tables_and_images() {
        let r = render("| a | b |\n|---|---|\n| 1 |\n| x\\|y | 2 | 3 |\n", 60).unwrap();
        assert!(r.tables && r.text.contains("x|y") && !r.text.contains('3'));
        let wide = "|a|b|c|d|e|f|\n|-|-|-|-|-|-|\n|1|2|3|4|5|6|\n";
        assert!(render(wide, 80).unwrap().text.contains('6'));
        assert_eq!(images("![](a.png) `![b](c)`"), "[image](a.png) `![b](c)`");
        assert_eq!(images("[![ci](b.svg)](https://x.y)"), "[ci](https://x.y)");
    }

    #[test]
    fn marks_and_links_count_characters() {
        let r = render(
            "# Olá, mundo\n\nVeja **o [guia](docs/a.md)**.\n\n```rust\nfn é() {}\n```\n## Olá, mundo\n",
            80,
        )
        .unwrap();
        assert_eq!(marked(&r, Mark::Heading(1)), ["Olá, mundo\n"]);
        assert_eq!(marked(&r, Mark::Strong), ["o guia"]);
        assert_eq!(marked(&r, Mark::Code), ["fn é() {}\n"]);
        assert_eq!(marked(&r, Mark::Link), ["guia"]);
        assert_eq!(marked(&r, Mark::Button), [COPY]);
        let (from, to, code) = &r.copies[0];
        assert_eq!((to - from, code.as_str()), (8, "fn é() {}"));
        assert_eq!(COPY.chars().count(), COPIED.chars().count());
        assert_eq!(r.links[0].2, "docs/a.md");
        let names: Vec<_> = r.anchors.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(names, ["olá-mundo", "olá-mundo-1"]);
        assert!(r.marks.iter().any(|m| matches!(m.2, Mark::Color(..))));
    }

    #[test]
    fn keeps_what_files_really_contain() {
        let text = |s: &str| render(s, 80).unwrap().text;
        let r = render("## 1. Setup\n", 80).unwrap();
        assert_eq!((r.text.trim(), &*r.anchors[0].0), ("1. Setup", "1-setup"));
        for (source, code) in [
            (
                "Run:\n\n    make clean\n\n    make install\n\nend",
                "make clean\n\nmake install\n",
            ),
            ("- a\n\n\t```sh\n\tcmd1\n\tcmd2\n\t```\n", "cmd1\ncmd2\n"),
            ("```\nunclosed\nline", "unclosed\nline\n"),
            ("```make\nall:\n\techo\n```\n", "all:\n\techo\n"),
            ("a\n\n\tx ~~~~ y\n", "x ~~~~ y\n"),
        ] {
            let r = render(source, 80).unwrap();
            assert_eq!(marked(&r, Mark::Code), [code], "{source:?}");
        }
        assert_eq!(text("-\ta\n-\tb"), "• a\n• b\n");
        assert_eq!(text("- a\n\n    more\n").matches("more").count(), 1);
        assert!(marked(&render("- a\n\n    more\n", 80).unwrap(), Mark::Code).is_empty());
        assert_eq!(
            images("wow![1] see [docs](x.md)"),
            "wow![1] see [docs](x.md)"
        );
        assert!(text("---\r\ntitle: x\r\n---\r\nhi").contains("title: x\n"));
        let r = render("| a |\n|---|\n| **[y](z.md)** [`f`](x.md) |\n", 80).unwrap();
        assert!(r.text.contains("│ y f │"), "{}", r.text);
        assert_eq!(r.links.len(), 2);
    }

    #[test]
    fn renders_this_project() {
        for text in [
            include_str!("../../README.md"),
            include_str!("../../CHANGELOG.md"),
            include_str!("../../docs/reader.md"),
        ] {
            let r = render(text, 90).expect("within limits");
            assert_eq!(r.text.chars().count() as i32, r.at);
        }
    }
}
