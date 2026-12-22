use super::{
    extract::{scan, unsafe_char, Block},
    state::Content,
};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Style {
    #[default]
    Plain,
    Title,
    Head,
    Strong,
    Em,
    Inline,
    // The index into Document::urls, so a click opens the right address.
    Link(u16),
    Dim,
    Keyword,
    Literal,
    Number,
    Comment,
    Selected,
    Code,
    Sub,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Debug, Clone)]
pub struct Span(pub String, pub Style);
pub type Line = Vec<Span>;
#[derive(Debug)]
pub enum Node {
    Heading(usize, Line),
    Text(String, Line),
    Table(Vec<Vec<Line>>, Vec<Align>),
    Rule,
    Code(usize),
    Url(usize),
}
#[derive(Default)]
pub struct Document {
    pub source: Option<String>,
    pub blocks: Vec<Block>,
    pub nodes: Vec<Node>,
    pub urls: Vec<String>,
    pub warning: Option<&'static str>,
}
pub fn safe(s: &str) -> String {
    s.chars()
        .map(|c| if unsafe_char(c) { '�' } else { c })
        .collect()
}
impl Document {
    pub fn new(content: Content) -> Self {
        let mut doc = Self::default();
        match content {
            Content::Markdown(md) => {
                match scan(&md) {
                    Ok((blocks, ranges)) => {
                        doc.blocks = blocks;
                        if doc.parse(&md, &ranges).is_err() {
                            doc.nodes.clear();
                            doc.urls.clear();
                            doc.warning = Some("Formatting limit. Use Raw.");
                        }
                    }
                    Err(()) => {
                        doc.warning = Some("Code or nesting limit. Use Raw. Block copy disabled.")
                    }
                }
                doc.source = Some(md);
            }
            Content::Blocks(b) => doc.blocks = b,
            Content::Message(_) => {}
        }
        doc
    }

    fn parse(&mut self, md: &str, ranges: &[std::ops::Range<usize>]) -> Result<(), ()> {
        if md.lines().count() > 20000 {
            return Err(());
        }
        let lines: Vec<_> = md.lines().collect();
        let mut i = 0;
        let mut next = 0;
        let mut spans = 0;
        let mut table_work = 0;
        while i < lines.len() {
            if let Some(r) = ranges.get(next).filter(|r| r.start == i) {
                self.nodes.push(Node::Code(next));
                i = r.end;
                next += 1;
                continue;
            }
            let s = lines[i];
            i += 1;
            if s.len() > 32768 {
                return Err(());
            }
            let following = lines.get(i).map(|s| s.trim()).unwrap_or("");
            if s.contains('|')
                && following.contains('|')
                && cells(following)?.iter().all(|s| {
                    let s = s.trim_matches(':');
                    !s.is_empty() && s.bytes().all(|b| b == b'-')
                })
            {
                let aligns = cells(following)?
                    .iter()
                    .map(|c| match (c.starts_with(':'), c.ends_with(':')) {
                        (true, true) => Align::Center,
                        (false, true) => Align::Right,
                        _ => Align::Left,
                    })
                    .collect::<Vec<_>>();
                let mut table = vec![cells(s)?];
                i += 1;
                while i < lines.len()
                    && lines[i].contains('|')
                    && !ranges.get(next).is_some_and(|r| r.start == i)
                {
                    let row = cells(lines[i])?;
                    if row.len() != table[0].len() {
                        return Err(());
                    }
                    // Narrow tables repeat field names on every row.
                    table_work += s.len() + row.len() * 64;
                    if table_work > 1024 * 1024 {
                        return Err(());
                    }
                    table.push(row);
                    i += 1;
                }
                // Cells take inline Markdown; their links follow the table.
                let first = self.urls.len();
                let mut rows = Vec::with_capacity(table.len());
                for row in table {
                    let line: Vec<Line> = row.iter().map(|c| self.inline(c)).collect();
                    spans += line.iter().map(Vec::len).sum::<usize>();
                    rows.push(line);
                }
                if spans > 50000 || self.urls.len() > 512 {
                    return Err(());
                }
                let n = rows[0].len();
                let mut aligns = aligns;
                aligns.resize(n, Align::Left);
                self.nodes.push(Node::Table(rows, aligns));
                for url in first..self.urls.len() {
                    self.nodes.push(Node::Url(url));
                }
                continue;
            }
            let bare: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            if bare.len() >= 3
                && s.len() - s.trim_start().len() <= 3
                && ["-", "*", "_"]
                    .iter()
                    .any(|m| bare.bytes().all(|b| b == m.as_bytes()[0]))
            {
                self.nodes.push(Node::Rule);
                continue;
            }
            let t = s.trim_start_matches(' ');
            let hashes = t.bytes().take_while(|&b| b == b'#').count();
            let mut level = 0;
            let mut content = s;
            if s.len() - t.len() <= 3
                && (1..=6).contains(&hashes)
                && (hashes == t.len() || t[hashes..].starts_with([' ', '\t']))
            {
                level = hashes;
                content = t[hashes..].trim();
                let no_close = content.trim_end_matches('#');
                if no_close.ends_with([' ', '\t']) {
                    content = no_close.trim_end();
                }
            } else if !t.is_empty()
                // List items and quotes followed by --- keep their marker;
                // the dashes then draw a rule.
                && prefix(s).0.trim().is_empty()
                && !following.is_empty()
                && (following.bytes().all(|b| b == b'=') || following.bytes().all(|b| b == b'-'))
            {
                level = if following.starts_with('=') { 1 } else { 2 };
                i += 1;
            }
            // A heading keeps its number: "## 1. Setup" is not a list.
            let (prefix, text) = if level > 0 {
                (String::new(), content)
            } else {
                prefix(content)
            };
            let first = self.urls.len();
            let line = self.inline(text);
            spans += line.len();
            if spans > 50000 || self.urls.len() > 512 {
                return Err(());
            }
            self.nodes.push(if level > 0 {
                Node::Heading(level, line)
            } else {
                Node::Text(prefix, line)
            });
            for url in first..self.urls.len() {
                self.nodes.push(Node::Url(url));
            }
        }
        Ok(())
    }
    pub fn inline(&mut self, mut s: &str) -> Line {
        let mut line = Vec::new();
        let mut plain = String::new();
        let mut attempts = 0;
        while let Some(c) = s.chars().next() {
            if c == '\\' && s.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation) {
                plain.push(s.as_bytes()[1] as char);
                s = &s[2..];
                continue;
            }
            let mut found = None;
            if attempts < 256 && matches!(c, '[' | '*' | '_' | '`') {
                attempts += 1;
                if c == '[' {
                    if let Some((name, rest)) = s[1..].split_once("](") {
                        if let Some((url, tail)) = rest.split_once(')') {
                            if !name.contains('[') && !url.is_empty() && !url.contains('(') {
                                let index = self.urls.len() as u16;
                                self.urls.push(url.into());
                                found = Some((name, Style::Link(index), tail));
                            }
                        }
                    }
                } else if c != '_' || !plain.ends_with(char::is_alphanumeric) {
                    for (mark, style) in [
                        ("**", Style::Strong),
                        ("__", Style::Strong),
                        ("`", Style::Inline),
                        ("*", Style::Em),
                        ("_", Style::Em),
                    ] {
                        if let Some((body, tail)) =
                            s.strip_prefix(mark).and_then(|s| s.split_once(mark))
                        {
                            if !body.is_empty()
                                && (style == Style::Inline
                                    || !(body.starts_with(char::is_whitespace)
                                        || body.ends_with(char::is_whitespace)))
                            {
                                found = Some((body, style, tail));
                                break;
                            }
                        }
                    }
                }
            }
            if let Some((body, style, tail)) = found {
                if !plain.is_empty() {
                    line.push(Span(std::mem::take(&mut plain), Style::Plain));
                }
                line.push(Span(body.into(), style));
                s = tail;
            } else {
                plain.push(c);
                s = &s[c.len_utf8()..];
            }
        }
        if !plain.is_empty() {
            line.push(Span(plain, Style::Plain));
        }
        line
    }
}
fn prefix(s: &str) -> (String, &str) {
    let mut t = s.trim_start_matches(' ');
    let mut prefix = " ".repeat((s.len() - t.len()).min(8));
    while let Some(rest) = t.strip_prefix('>') {
        if prefix.len() > 24 {
            break;
        }
        prefix.push_str("│ ");
        t = rest.strip_prefix(' ').unwrap_or(rest);
    }
    if ["- ", "+ ", "* "].iter().any(|p| t.starts_with(p)) {
        t = &t[2..];
        if let Some(rest) = t.strip_prefix("[x] ").or_else(|| t.strip_prefix("[X] ")) {
            prefix.push_str("☑ ");
            t = rest;
        } else if let Some(rest) = t.strip_prefix("[ ] ") {
            prefix.push_str("☐ ");
            t = rest;
        } else {
            prefix.push_str("• ");
        }
    } else {
        let n = t.bytes().take_while(u8::is_ascii_digit).count();
        if (1..=9).contains(&n) && (t[n..].starts_with(". ") || t[n..].starts_with(") ")) {
            prefix.push_str(&t[..n + 2]);
            t = &t[n + 2..];
        }
    }
    (prefix, t)
}
fn cells(s: &str) -> Result<Vec<String>, ()> {
    let s = s.trim();
    let s = s.strip_prefix('|').unwrap_or(s);
    let s = s.strip_suffix('|').unwrap_or(s);
    let row: Vec<_> = s.split('|').take(17).map(|s| s.trim().to_owned()).collect();
    if row.len() > 16 || s.len() > 8192 {
        return Err(());
    }
    Ok(row)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture() {
        let md = include_str!("../../tests/fixtures/response.md");
        let d = Document::new(Content::Markdown(md.into()));
        assert_eq!(d.source.as_deref(), Some(md));
        assert_eq!(
            d.nodes
                .iter()
                .filter(|n| matches!(n, Node::Heading(..)))
                .count(),
            4
        );
        assert_eq!(d.urls, ["https://example.org/guia#validacao"]);
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[1].body, "printf '%s\\n' '## texto literal'\n");
        assert!(d
            .nodes
            .iter()
            .any(|n| matches!(n,Node::Table(rows, _) if rows.len()==3)));
    }
    #[test]
    fn fallback() {
        let s = "~~~\nx\n~~~\n".repeat(65);
        let d = Document::new(Content::Markdown(s.clone()));
        assert!(d.warning.is_some() && d.blocks.is_empty());
        assert_eq!(d.source.unwrap(), s);
    }
}
