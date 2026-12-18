use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Block {
    pub language: String,
    pub body: String,
}

pub fn unsafe_char(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[derive(Clone, Copy)]
enum Container {
    Quote,
    List(usize),
}

fn spaces(s: &str) -> usize {
    s.bytes().take_while(|&b| b == b' ').count()
}

fn quote(s: &str) -> Option<&str> {
    let s = s.get(spaces(s).min(3)..)?.strip_prefix('>')?;
    Some(s.strip_prefix([' ', '\t']).unwrap_or(s))
}

fn item(s: &str) -> Option<usize> {
    let indent = spaces(s);
    let t = &s[indent..];
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let marker = t.as_bytes().get(digits)?;
    match (digits, marker) {
        (0, b'-' | b'+' | b'*') | (1..=9, b'.' | b')') => {}
        _ => return None,
    }
    let n = indent + digits + 1;
    let padding = spaces(&s[n..]);
    (indent <= 3 && padding > 0).then_some(n + if padding > 4 { 1 } else { padding })
}

fn inside(s: &str, c: Container) -> Option<&str> {
    match c {
        Container::Quote => quote(s),
        Container::List(n) if spaces(s) >= n => Some(&s[n..]),
        Container::List(_) if s.trim_matches([' ', '\t']).is_empty() => Some(""),
        _ => None,
    }
}

struct Fence {
    mark: u8,
    count: usize,
    indent: usize,
    start: usize,
    block: Block,
}

impl Fence {
    fn open(s: &str, start: usize) -> Option<Self> {
        let indent = spaces(s);
        let s = &s[indent..];
        let mark = *s.as_bytes().first()?;
        if indent > 3 || !matches!(mark, b'`' | b'~') {
            return None;
        }
        let count = s.bytes().take_while(|&b| b == mark).count();
        let info = &s[count..];
        if count < 3 || (mark == b'`' && info.contains('`')) {
            return None;
        }
        let language = info
            .split_whitespace()
            .next()
            .filter(|l| {
                l.len() <= 32
                    && l.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_+.#-".contains(&b))
            })
            .unwrap_or("text")
            .to_owned();
        Some(Self {
            mark,
            count,
            indent,
            start,
            block: Block {
                language,
                body: String::new(),
            },
        })
    }

    fn closes(&self, s: &str) -> bool {
        let indent = spaces(s);
        let rest = s[indent..].trim_end_matches([' ', '\t']);
        indent <= 3 && rest.len() >= self.count && rest.bytes().all(|b| b == self.mark)
    }
}

// Fenced subset of Markdown. Carry the surrounding list/quote across lines.
// A container boundary or EOF can discard a fence, never complete one.
pub fn blocks(markdown: &str) -> Result<Vec<Block>, ()> {
    scan(markdown).map(|v| v.0)
}
pub type Fences = (Vec<Block>, Vec<std::ops::Range<usize>>);
pub fn scan(markdown: &str) -> Result<Fences, ()> {
    let mut ranges = Vec::new();
    let mut result = Vec::new();
    let mut context = Vec::new();
    let mut fence: Option<Fence> = None;
    let mut bytes = 0;
    for (index, mut line) in markdown.lines().enumerate() {
        for (i, &container) in context.iter().enumerate() {
            if let Some(inner) = inside(line, container) {
                line = inner;
            } else {
                context.truncate(i);
                fence = None;
                break;
            }
        }
        if let Some(f) = &mut fence {
            if f.closes(line) {
                if result.len() == 64 {
                    return Err(());
                }
                ranges.push(f.start..index + 1);
                result.push(fence.take().unwrap().block);
            } else {
                let body = &line[spaces(line).min(f.indent)..];
                bytes += body.len() + 1;
                if bytes > 1024 * 1024 {
                    return Err(());
                }
                f.block.body.push_str(body);
                f.block.body.push('\n');
            }
            continue;
        }
        loop {
            if let Some(inner) = quote(line) {
                line = inner;
                context.push(Container::Quote);
            } else if let Some(n) = item(line) {
                line = &line[n..];
                context.push(Container::List(n));
            } else {
                break;
            }
            if context.len() > 64 {
                return Err(());
            }
        }
        fence = Fence::open(line, index);
    }
    Ok((result, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn containers_and_newlines() {
        let v = blocks("inline `a`\n> 1. ````rust more\r\n>    \t🪴  \r\n>    ```\r\n>    \r\n>    `````\r\n- list\n  ~~~\n    $ echo\n  ~~~\n```bad\nx").unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].language, "rust");
        assert_eq!(v[0].body, "\t🪴  \n```\n\n");
        assert_eq!(v[1].body, "  $ echo\n");
    }
    #[test]
    fn explicit_close() {
        for md in [
            "```\nx",
            "~~~\nx\n```",
            "> ~~~\n> a\n~~~",
            "    ```\nx\n    ```",
            "```\na\n``` trailing",
        ] {
            assert!(blocks(md).unwrap().is_empty());
        }
        assert_eq!(blocks(" ~~~py\n   a\n ~~~").unwrap()[0].body, "  a\n");
    }
    #[test]
    fn limits_and_controls() {
        assert!(blocks(&"~~~\n~~~\n".repeat(65)).is_err());
        assert!(blocks(&format!("~~~\n{}\n~~~", "x".repeat(1 << 20))).is_err());
        assert!("\x1b]52;\0\u{202e}".chars().any(unsafe_char));
        assert!(!"a\t\n🪴".chars().any(unsafe_char));
    }
}
