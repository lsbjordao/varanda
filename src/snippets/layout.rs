use super::{
    document::{
        safe, Align, Document, Line, Node, Span,
        Style::{self, *},
    },
    highlight::highlight,
    state::{Content, Turn},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub fn width(s: &str) -> usize {
    s.width()
}
pub fn short(s: &str, max: usize) -> String {
    let mut n = 0;
    safe(s)
        .graphemes(true)
        .take_while(|g| {
            n += width(g);
            n <= max
        })
        .collect()
}
pub fn one(s: &str, style: Style) -> Line {
    vec![Span(s.into(), style)]
}
pub fn wrap(line: &Line, w: usize) -> Vec<Line> {
    let mut rows = vec![];
    let mut current = Line::new();
    let mut x = 0;
    for Span(text, style) in line {
        for g in safe(text).graphemes(true) {
            let g = if g == "\t" { &"    "[..4 - x % 4] } else { g };
            let n = width(g);
            if x + n > w && x > 0 {
                rows.push(std::mem::take(&mut current));
                x = 0;
            }
            if let Some(last) = current.last_mut().filter(|p| p.1 == *style) {
                last.0.push_str(g);
            } else {
                current.push(Span(g.into(), *style));
            }
            x += n;
        }
    }
    rows.push(current);
    rows
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Action {
    Block(usize),
    Url(usize),
    Open(usize),
    Markdown,
    Tab(usize),
    Select(usize),
    All,
    Close,
    Refresh,
    Turn(usize),
}
#[derive(Default, Clone)]
pub struct Row {
    pub line: Line,
    pub button: Option<Action>,
    pub code: Option<usize>,
}
#[derive(Default)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub headers: Vec<usize>,
    pub links: Vec<usize>,
    // Raw and very tall snippets use offsets, never a heap allocation per line.
    ranges: Vec<(u32, u32)>,
    tall: Option<usize>,
    heading: Option<Line>,
    prompt: Vec<(u32, u32)>,
    agent: bool,
}
/// A bordered table wrapped to `w` columns, for the Explorer window.
pub fn table_rows(table: &[Vec<Line>], aligns: &[Align], w: usize) -> Vec<Line> {
    let mut layout = Layout::default();
    layout.table(table, aligns, w);
    layout.rows.into_iter().map(|r| r.line).collect()
}
impl Layout {
    pub fn len(&self) -> usize {
        self.intro() + self.ranges.len() + self.rows.len()
    }
    fn intro(&self) -> usize {
        usize::from(self.heading.is_some()) + self.prompt.len() + usize::from(self.agent)
    }
    pub fn turn(
        doc: &Document,
        turn: &Turn,
        tab: usize,
        block: usize,
        w: usize,
        all: bool,
    ) -> Self {
        let mut layout = if let Content::Message(msg) = &turn.content {
            let mut l = Self::default();
            l.paragraph("", &one(msg, Dim), w);
            l
        } else {
            Self::build(doc, tab, block, w, all)
        };
        if turn.number > 0 {
            let mut title = format!("── Turn {} ", turn.number);
            if tab != 1 {
                if let Some(prompt) = &turn.prompt {
                    title.push_str("· You ");
                    layout.prompt = Self::ranges(prompt, w);
                }
                layout.agent = true;
            }
            layout.heading = Some(vec![
                Span(title.clone(), Sub),
                Span("─".repeat(w.saturating_sub(width(&title))), Dim),
            ]);
            let intro = layout.intro();
            for row in layout.headers.iter_mut().chain(&mut layout.links) {
                *row += intro;
            }
        }
        layout
    }
    pub fn first_block(&self, start: usize, count: usize) -> Option<usize> {
        let intro = self.intro();
        self.rows
            .get(start.saturating_sub(intro)..)?
            .iter()
            .take(count.saturating_sub(intro.saturating_sub(start)))
            .find_map(|r| r.code)
    }
    fn index(&mut self, text: &str, w: usize) {
        self.ranges = Self::ranges(text, w);
    }
    fn ranges(text: &str, w: usize) -> Vec<(u32, u32)> {
        let mut ranges = Vec::new();
        let mut start = 0;
        let mut x = 0;
        for (i, g) in text.grapheme_indices(true) {
            if matches!(g, "\n" | "\r\n") {
                ranges.push((start as u32, i as u32));
                start = i + g.len();
                x = 0;
                continue;
            }
            let n = if g == "\t" {
                4 - x % 4
            } else if g.chars().any(super::extract::unsafe_char) {
                1
            } else {
                width(g)
            };
            if x > 0 && x + n > w {
                ranges.push((start as u32, i as u32));
                start = i;
                x = 0;
            }
            x += n;
        }
        if start < text.len() {
            ranges.push((start as u32, text.len() as u32));
        }
        ranges
    }
    pub fn visible<'a>(
        &'a self,
        doc: &Document,
        turn: &Turn,
        start: usize,
        count: usize,
        w: usize,
    ) -> std::borrow::Cow<'a, [Row]> {
        let intro = self.intro();
        if start >= intro && self.ranges.is_empty() {
            return std::borrow::Cow::Borrowed(
                &self.rows[start - intro..(start + count).min(self.len()) - intro],
            );
        }
        let mut rows = Vec::new();
        let text = if let Some(i) = self.tall {
            &doc.blocks[i].body
        } else {
            doc.source.as_deref().unwrap_or("")
        };
        for y in start..(start + count).min(self.len()) {
            if y < intro {
                let line = if y == 0 {
                    self.heading.clone().unwrap()
                } else if let Some(&(a, b)) = self.prompt.get(y - 1) {
                    let s = &turn.prompt.as_deref().unwrap()[a as usize..b as usize];
                    wrap(&one(s, Plain), w).remove(0)
                } else {
                    one("Assistant", Head)
                };
                rows.push(Row {
                    line,
                    ..Row::default()
                });
                continue;
            }
            let y = y - intro;
            if self.ranges.is_empty() {
                rows.push(self.rows[y].clone());
                continue;
            }
            if self.tall.is_some() && (y == 0 || y + 1 == self.len() - intro) {
                rows.push(self.rows[usize::from(y != 0)].clone());
                continue;
            }
            let (a, b) = self.ranges[y - usize::from(self.tall.is_some())];
            let s = &text[a as usize..b as usize];
            let mut line =
                wrap(&one(s, if self.tall.is_some() { Code } else { Plain }), w).remove(0);
            if self.tall.is_some() {
                line.insert(0, Span("│ ".into(), Dim));
            }
            rows.push(Row {
                line,
                button: None,
                code: self.tall,
            });
        }
        std::borrow::Cow::Owned(rows)
    }
    fn push(&mut self, line: Line) {
        // One blank line separates blocks; Markdown spacing never stacks.
        let blank = |l: &Line| l.iter().all(|s| s.0.trim().is_empty());
        if blank(&line)
            && self
                .rows
                .last()
                .is_none_or(|r| blank(&r.line) && r.code.is_none())
        {
            return;
        }
        self.rows.push(Row {
            line,
            ..Row::default()
        });
    }
    fn paragraph(&mut self, pre: &str, line: &Line, w: usize) {
        let continuation = if pre.contains('│') {
            pre.replace(['•', '☑', '☐'], " ")
        } else {
            " ".repeat(width(pre))
        };
        for (i, mut parts) in wrap(line, w.saturating_sub(width(pre)).max(4))
            .into_iter()
            .enumerate()
        {
            // List markers use the accent; quote bars stay muted.
            parts.insert(
                0,
                Span(
                    if i == 0 {
                        pre.to_owned()
                    } else {
                        continuation.clone()
                    },
                    if pre.contains(['│', '↗']) {
                        Dim
                    } else {
                        Head
                    },
                ),
            );
            self.push(parts);
        }
    }
    fn table(&mut self, table: &[Vec<Line>], aligns: &[Align], w: usize) {
        let n = table[0].len();
        // Measure as wrap() draws: tabs expand to the next 4-column stop.
        let text_width = |l: &Line| {
            wrap(l, usize::MAX)[0]
                .iter()
                .map(|s| width(&s.0))
                .sum::<usize>()
        };
        let mut widths: Vec<usize> = (0..n)
            .map(|k| {
                table
                    .iter()
                    .map(|r| r.get(k).map_or(0, text_width))
                    .max()
                    .unwrap_or(0)
                    .max(1)
            })
            .collect();
        // Columns fit their content. When the table is too wide, the widest
        // column wraps first, down to a readable minimum.
        let room = w.saturating_sub(3 * n + 1);
        const MIN: usize = 6;
        let floor: usize = widths.iter().map(|&c| c.min(MIN)).sum();
        if floor > room {
            // Too narrow for a grid: one labelled line per field.
            if table.len() == 1 {
                let mut line = Line::new();
                for (k, key) in table[0].iter().enumerate() {
                    if k > 0 {
                        line.push(Span(" · ".into(), Dim));
                    }
                    line.extend(key.iter().map(|s| Span(s.0.clone(), Head)));
                }
                self.paragraph("", &line, w);
            }
            for row in &table[1..] {
                for (key, value) in table[0].iter().zip(row) {
                    let mut line: Line = key.iter().map(|s| Span(s.0.clone(), Head)).collect();
                    line.push(Span("  ".into(), Plain));
                    line.extend(value.iter().cloned());
                    self.paragraph("", &line, w);
                }
                self.push(one(&"─".repeat(w), Dim));
            }
            return;
        }
        let mut excess = widths.iter().sum::<usize>().saturating_sub(room);
        while excess > 0 {
            let (k, &max) = widths
                .iter()
                .enumerate()
                .max_by_key(|&(_, &c)| c)
                .unwrap_or((0, &0));
            let second = widths
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != k)
                .map(|(_, &c)| c)
                .max()
                .unwrap_or(MIN)
                .max(MIN);
            let cut = excess.min(max.saturating_sub(second).max(1));
            widths[k] = max - cut;
            excess -= cut;
        }
        let border = |l: &str, m: &str, r: &str| {
            let mut s = l.to_owned();
            for (k, c) in widths.iter().enumerate() {
                if k > 0 {
                    s.push_str(m);
                }
                s.push_str(&"─".repeat(c + 2));
            }
            s.push_str(r);
            one(&s, Dim)
        };
        self.push(border("╭", "┬", "╮"));
        for (i, row) in table.iter().enumerate() {
            let cells: Vec<Vec<Line>> = row
                .iter()
                .enumerate()
                .map(|(k, cell)| {
                    let cell: Line = if i == 0 {
                        cell.iter()
                            .map(|s| Span(s.0.clone(), if s.1 == Plain { Head } else { s.1 }))
                            .collect()
                    } else {
                        cell.clone()
                    };
                    wrap(&cell, widths[k])
                })
                .collect();
            for j in 0..cells.iter().map(Vec::len).max().unwrap_or(1) {
                let mut line = vec![Span("│ ".into(), Dim)];
                for (k, col) in cells.iter().enumerate() {
                    if k > 0 {
                        line.push(Span(" │ ".into(), Dim));
                    }
                    let part = col.get(j).cloned().unwrap_or_default();
                    let pad = widths[k].saturating_sub(text_width(&part));
                    let (before, after) = match aligns.get(k) {
                        Some(Align::Right) => (pad, 0),
                        Some(Align::Center) => (pad / 2, pad - pad / 2),
                        _ => (0, pad),
                    };
                    line.push(Span(" ".repeat(before), Plain));
                    line.extend(part);
                    line.push(Span(" ".repeat(after), Plain));
                }
                line.push(Span(" │".into(), Dim));
                self.push(line);
            }
            if i == 0 {
                self.push(border("├", "┼", "┤"));
            }
        }
        self.push(border("╰", "┴", "╯"));
    }
    fn code(&mut self, doc: &Document, i: usize, w: usize) {
        let block = &doc.blocks[i];
        self.headers.push(self.rows.len());
        let name = if block.language == "text" {
            "Text"
        } else {
            &block.language
        };
        self.rows.push(Row {
            line: one(
                &format!("╭─ {}  ·  {}", i + 1, short(name, w.saturating_sub(21))),
                Head,
            ),
            button: Some(Action::Block(i)),
            code: Some(i),
        });
        if block.body.lines().count() > 20000 {
            self.tall = Some(i);
            self.index(&block.body, w - 4);
            self.push(one(&format!("╰{}╯", "─".repeat(w - 2)), Dim));
            return;
        }
        for (index, s) in block.body.lines().enumerate() {
            let spans = if index < 2000 {
                highlight(&block.language, s)
            } else {
                one(s, Code)
            };
            for mut line in wrap(&spans, w - 4) {
                let used: usize = line.iter().map(|s| width(&s.0)).sum();
                line.insert(0, Span("│ ".into(), Dim));
                line.push(Span(
                    format!("{} │", " ".repeat((w - 4).saturating_sub(used))),
                    Code,
                ));
                self.rows.push(Row {
                    line,
                    button: None,
                    code: Some(i),
                });
            }
        }
        self.push(one(&format!("╰{}╯", "─".repeat(w - 2)), Dim));
    }
    // Every block in one scrolling list. Very tall blocks need the offset
    // view, so All shows their header and leaves the body to single view.
    fn all(&mut self, doc: &Document, w: usize) {
        for (i, block) in doc.blocks.iter().enumerate() {
            if i > 0 {
                self.push(vec![]);
            }
            if block.body.lines().count() > 20000 {
                self.headers.push(self.rows.len());
                self.rows.push(Row {
                    line: one(
                        &format!(
                            "╭─ {}  ·  {}",
                            i + 1,
                            short(
                                if block.language == "text" {
                                    "Text"
                                } else {
                                    &block.language
                                },
                                w.saturating_sub(21)
                            )
                        ),
                        Head,
                    ),
                    button: Some(Action::Block(i)),
                    code: Some(i),
                });
                self.rows.push(Row {
                    line: one("╰ Too long to show with All. Press a, then choose it.", Dim),
                    button: None,
                    code: Some(i),
                });
            } else {
                self.code(doc, i, w);
            }
        }
    }
    pub fn build(doc: &Document, tab: usize, index: usize, w: usize, all: bool) -> Self {
        let mut l = Self::default();
        match tab {
            1 if doc.blocks.is_empty() => l.paragraph(
                "",
                &one(
                    doc.warning.unwrap_or("No code blocks in this response"),
                    Dim,
                ),
                w,
            ),
            1 if all => l.all(doc, w),
            1 => l.code(doc, index, w),
            2 => l.index(doc.source.as_deref().unwrap_or(""), w),
            _ => {
                for node in &doc.nodes {
                    match node {
                        Node::Heading(n, line) => {
                            l.push(vec![]);
                            let style = match n {
                                1 => Title,
                                2 => Head,
                                3 => Sub,
                                _ => Strong,
                            };
                            let mut line = line.clone();
                            for span in &mut line {
                                if span.1 == Plain {
                                    span.1 = style;
                                }
                            }
                            l.paragraph("", &line, w);
                            // Only the title gets a rule; more lines than
                            // that read as clutter next to tables and code.
                            if *n == 1 {
                                l.push(one(&"━".repeat(w), Head));
                            }
                        }
                        Node::Rule => {
                            l.push(vec![]);
                            l.push(one(&"─".repeat(w), Dim));
                            l.push(vec![]);
                        }
                        Node::Text(prefix, line) => l.paragraph(prefix, line, w),
                        Node::Code(i) => l.code(doc, *i, w),
                        Node::Table(rows, aligns) => {
                            l.push(vec![]);
                            l.table(rows, aligns, w);
                            l.push(vec![]);
                        }
                        Node::Url(i) => {
                            l.links.push(l.rows.len());
                            let first = l.rows.len();
                            l.paragraph("  ↗ ", &one(&doc.urls[*i], Dim), w - 11);
                            l.rows[first].button = Some(Action::Url(*i));
                        }
                    }
                }
            }
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::state::Content;
    #[test]
    fn widths_and_style() {
        let d=Document::new(Content::Markdown("Setext\n===\n\\# literal\n#123 C#\n**bold** _em_ `one`\n|Name|Words|More|\n|---|---|---|\n|中|🌵|abc|\n".into()));
        for w in [30, 40, 80, 120] {
            let l = Layout::build(&d, 0, 0, w, false);
            let text = l
                .rows
                .iter()
                .map(|r| r.line.iter().map(|s| s.0.as_str()).collect::<String>())
                .collect::<Vec<_>>();
            assert!(text.iter().all(|s| width(s) <= w));
            let all = text.join("\n");
            assert!(
                all.contains("# literal")
                    && all.contains("#123 C#")
                    && all.contains("bold em one")
                    && all.contains("中")
            );
            assert!(!all.contains("==="));
            // Content-sized grid fits every width here.
            assert!(all.contains("╭") && all.contains(" │ "));
        }
    }
    #[test]
    fn tables_rules_and_spacing() {
        let md = "# T\n\n\n\nIntro\n\n***\n\n|A|Num|\n|:-:|--:|\n|x|1|\n|**bold** y|22|\n";
        let d = Document::new(Content::Markdown(md.into()));
        let l = Layout::build(&d, 0, 0, 60, false);
        let text: Vec<String> = l
            .rows
            .iter()
            .map(|r| r.line.iter().map(|s| s.0.as_str()).collect())
            .collect();
        // Blank lines never stack.
        assert!(!text
            .windows(2)
            .any(|w| w[0].trim().is_empty() && w[1].trim().is_empty()));
        // A thematic break draws a rule instead of literal stars.
        assert!(!text.iter().any(|s| s.contains("***")));
        // Inline Markdown renders inside cells; columns size to content.
        let body: Vec<&String> = text.iter().filter(|s| s.starts_with("│ ")).collect();
        assert_eq!(body.len(), 3, "{text:?}");
        assert_eq!(body[1], "│   x    │   1 │");
        assert_eq!(body[2], "│ bold y │  22 │");
        assert!(text.iter().all(|s| width(s) <= 60));
        // Too narrow for a grid: labelled lines instead.
        let wide = "|".to_owned()
            + &"long header |".repeat(8)
            + "\n|"
            + &"---|".repeat(8)
            + "\n|"
            + &"v|".repeat(8)
            + "\n";
        let d = Document::new(Content::Markdown(wide));
        let l = Layout::build(&d, 0, 0, 30, false);
        assert!(l
            .rows
            .iter()
            .all(|r| !r.line.iter().any(|s| s.0.contains('┬'))));
    }
}
#[cfg(test)]
mod review {
    use super::*;
    use crate::snippets::state::Content;
    fn text(md: &str, w: usize) -> String {
        let d = Document::new(Content::Markdown(md.into()));
        Layout::build(&d, 0, 0, w, false)
            .rows
            .iter()
            .map(|r| r.line.iter().map(|s| s.0.as_str()).collect::<String>() + "\n")
            .collect()
    }
    #[test]
    fn edge_cases() {
        // A header-only table still shows at narrow widths.
        let t = text("|aaaaaaa|b|c|d|e|f|g|h|i|\n|-|-|-|-|-|-|-|-|-|\n", 28);
        assert!(t.contains("aaaaaaa"), "{t}");
        // A list item before --- stays a list item and the rule draws.
        let t = text("- item\n---\n", 40);
        assert!(t.contains("• item") && t.contains("────"), "{t}");
        // Tabs in cells are measured as drawn.
        let t = text("|x\ty|\n|-|\n|1|\n", 40);
        assert_eq!(t.lines().filter(|l| l.contains('x')).count(), 1, "{t}");
    }
}
