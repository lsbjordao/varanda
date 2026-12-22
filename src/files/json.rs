//! A JSON parser that keeps what matters to a reader: key order, repeated
//! keys and numbers exactly as written. Comments and trailing commas are
//! accepted and reported.
use serde::de::IgnoredAny;
use std::ops::Range;

const MAX_DEPTH: usize = 256;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Object,
    Array,
    String,
    Number,
    Word,
}

pub struct Node {
    pub kind: Kind,
    pub key: Option<String>,
    pub parent: u32,
    pub children: Vec<u32>,
    range: Range<usize>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Key(String),
    Index(usize),
}

pub struct Doc {
    source: String,
    pub nodes: Vec<Node>,
    /// Uses comments or trailing commas, which strict parsers reject.
    pub relaxed: bool,
}

struct Parser<'a> {
    source: &'a str,
    at: usize,
    nodes: Vec<Node>,
    relaxed: bool,
}

type Check<T> = Result<T, &'static str>;

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) -> Check<()> {
        loop {
            let rest = &self.source[self.at..];
            if matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.at += 1;
            } else if rest.starts_with("//") {
                self.relaxed = true;
                self.at += rest.find('\n').unwrap_or(rest.len());
            } else if let Some(comment) = rest.strip_prefix("/*") {
                self.relaxed = true;
                self.at += comment.find("*/").ok_or("unterminated comment")? + 4;
            } else {
                return Ok(());
            }
        }
    }

    fn string(&mut self) -> Check<Range<usize>> {
        let start = self.at;
        self.at += 1;
        loop {
            match self.peek().ok_or("unterminated string")? {
                b'"' => {
                    self.at += 1;
                    return Ok(start..self.at);
                }
                b'\\' => {
                    let next = self.source.as_bytes().get(self.at + 1);
                    if !next.is_some_and(|c| b"\"\\/bfnrtu".contains(c)) {
                        return Err("invalid escape in a string");
                    }
                    if next == Some(&b'u') {
                        let hex = self.source.as_bytes().get(self.at + 2..self.at + 6);
                        if !hex.is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
                            return Err("invalid escape in a string");
                        }
                    }
                    self.at += 2;
                }
                0..=0x1f => return Err("line break or control character in a string"),
                _ => self.at += 1,
            }
        }
    }

    fn value(&mut self, parent: u32, key: Option<String>, depth: usize) -> Check<u32> {
        if depth > MAX_DEPTH {
            return Err("nested too deeply");
        }
        self.space()?;
        let start = self.at;
        let id = u32::try_from(self.nodes.len()).map_err(|_| "too many values")?;
        self.nodes.push(Node {
            kind: Kind::Word,
            key,
            parent,
            children: vec![],
            range: start..start,
        });
        let kind = match self.peek().ok_or("unexpected end of file")? {
            b'"' => {
                self.string()?;
                Kind::String
            }
            open @ (b'{' | b'[') => {
                self.at += 1;
                let object = open == b'{';
                let close = if object { b'}' } else { b']' };
                loop {
                    self.space()?;
                    let empty = self.nodes[id as usize].children.is_empty();
                    if self.peek() == Some(close) {
                        self.relaxed |= !empty;
                        break;
                    }
                    let key = if object {
                        if self.peek() != Some(b'"') {
                            return Err("expected a quoted key");
                        }
                        let range = self.string()?;
                        let key = decode(&self.source[range]);
                        self.space()?;
                        if self.peek() != Some(b':') {
                            return Err("expected “:” after a key");
                        }
                        self.at += 1;
                        Some(key)
                    } else {
                        None
                    };
                    let child = self.value(id, key, depth + 1)?;
                    self.nodes[id as usize].children.push(child);
                    self.space()?;
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(c) if c == close => break,
                        _ => return Err("expected a comma or a closing bracket"),
                    }
                }
                self.at += 1;
                if object {
                    Kind::Object
                } else {
                    Kind::Array
                }
            }
            _ => {
                let rest = &self.source[start..];
                let len = rest
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || b"+-.".contains(b))
                    .count();
                self.at += len;
                match &rest[..len] {
                    "true" | "false" | "null" => Kind::Word,
                    n if serde_json::from_str::<IgnoredAny>(n).is_ok() => Kind::Number,
                    _ => {
                        self.at = start;
                        return Err("unexpected value");
                    }
                }
            }
        };
        let node = &mut self.nodes[id as usize];
        node.kind = kind;
        node.range = start..self.at;
        Ok(id)
    }

    fn document(&mut self, lines: bool) -> Check<()> {
        if !lines {
            self.value(0, None, 0)?;
            self.space()?;
            return match self.peek() {
                None => Ok(()),
                Some(_) => Err("unexpected text after the end"),
            };
        }
        // One value per line reads as one list.
        self.nodes.push(Node {
            kind: Kind::Array,
            key: None,
            parent: 0,
            children: vec![],
            range: 0..self.source.len(),
        });
        loop {
            self.space()?;
            if self.peek().is_none() {
                return Ok(());
            }
            let child = self.value(0, None, 1)?;
            self.nodes[0].children.push(child);
        }
    }
}

/// The text a quoted string stands for.
fn decode(quoted: &str) -> String {
    let inner = &quoted[1..quoted.len() - 1];
    if !inner.contains('\\') {
        return inner.into();
    }
    // Lone surrogates are legal JSON without a Rust equivalent.
    serde_json::from_str(quoted).unwrap_or_else(|_| inner.into())
}

pub fn parse(source: String, lines: bool) -> Result<Doc, String> {
    let mut parser = Parser {
        source: &source,
        at: 0,
        nodes: vec![],
        relaxed: false,
    };
    if let Err(reason) = parser.document(lines) {
        let at = parser.at.min(source.len());
        let line = source.as_bytes()[..at]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1;
        return Err(format!("Invalid JSON at line {line}: {reason}"));
    }
    let (nodes, relaxed) = (parser.nodes, parser.relaxed);
    Ok(Doc {
        source,
        nodes,
        relaxed,
    })
}

impl Doc {
    /// The value as written in the file.
    pub fn raw(&self, id: u32) -> &str {
        &self.source[self.nodes[id as usize].range.clone()]
    }

    /// Strings without quotes and escapes; anything else as written.
    pub fn plain(&self, id: u32) -> String {
        let raw = self.raw(id);
        match self.nodes[id as usize].kind {
            Kind::String => decode(raw),
            _ => raw.into(),
        }
    }

    pub fn position(&self, id: u32) -> usize {
        let parent = &self.nodes[self.nodes[id as usize].parent as usize];
        // Children are numbered as they are read, so they are in order.
        parent.children.binary_search(&id).unwrap_or(0)
    }

    pub fn steps(&self, mut id: u32) -> Vec<Step> {
        let mut steps = vec![];
        while id != 0 {
            let node = &self.nodes[id as usize];
            steps.push(match &node.key {
                Some(key) => Step::Key(key.clone()),
                None => Step::Index(self.position(id)),
            });
            id = node.parent;
        }
        steps.reverse();
        steps
    }

    pub fn resolve(&self, steps: &[Step]) -> Option<u32> {
        steps.iter().try_fold(0, |id: u32, step| {
            let children = &self.nodes[id as usize].children;
            match step {
                Step::Index(i) => children.get(*i).copied(),
                Step::Key(key) => children
                    .iter()
                    .copied()
                    .find(|c| self.nodes[*c as usize].key.as_ref() == Some(key)),
            }
        })
    }

    /// A path that works in jq.
    pub fn path(&self, id: u32) -> String {
        let mut out = String::new();
        for step in self.steps(id) {
            match step {
                Step::Index(i) => {
                    if out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(&format!("[{i}]"));
                }
                Step::Key(key) => {
                    let word = !key.starts_with(|c: char| c.is_ascii_digit())
                        && !key.is_empty()
                        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                    if word {
                        out.push('.');
                        out.push_str(&key);
                    } else {
                        if out.is_empty() {
                            out.push('.');
                        }
                        let quoted = serde_json::to_string(&key).unwrap_or_default();
                        out.push_str(&format!("[{quoted}]"));
                    }
                }
            }
        }
        if out.is_empty() {
            out.push('.');
        }
        out
    }

    /// The next key or plain value holding `query`, wrapping around.
    pub fn find(&self, query: &str, from: u32, forward: bool, inclusive: bool) -> Option<u32> {
        let query = query.to_lowercase();
        let n = self.nodes.len();
        let first = usize::from(!inclusive);
        (first..n + first)
            .map(|k| {
                let from = from as usize;
                if forward {
                    (from + k) % n
                } else {
                    (from + 2 * n - k) % n
                }
            })
            .find(|&i| {
                let node = &self.nodes[i];
                let has = |s: &str| s.to_lowercase().contains(&query);
                node.key.as_deref().is_some_and(has)
                    || match node.kind {
                        Kind::Object | Kind::Array => false,
                        Kind::String => has(&decode(self.raw(i as u32))),
                        _ => has(self.raw(i as u32)),
                    }
            })
            .map(|i| i as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(s: &str) -> Doc {
        parse(s.into(), false).unwrap()
    }

    #[test]
    fn keeps_order_repeats_and_exact_numbers() {
        let d = doc(r#"{"z": 1.10, "a": 12345678901234567890123, "z": "olá\n\u00e9"}"#);
        let keys: Vec<_> = d.nodes[1..].iter().map(|n| n.key.as_deref()).collect();
        assert_eq!(keys, [Some("z"), Some("a"), Some("z")]);
        assert_eq!((d.raw(1), d.raw(2)), ("1.10", "12345678901234567890123"));
        assert_eq!(d.plain(3), "olá\né");
        assert!(!d.relaxed);
    }

    #[test]
    fn paths_resolve_and_suit_jq() {
        let d = doc(r#"{"a b": [10, {"c": true}], "x": {"1": 0}}"#);
        let id = d.nodes.iter().position(|n| n.key.as_deref() == Some("c"));
        let id = id.unwrap() as u32;
        assert_eq!(d.path(id), r#".["a b"][1].c"#);
        assert_eq!(d.resolve(&d.steps(id)), Some(id));
        assert_eq!((d.path(0), doc("[1]").path(1)), (".".into(), ".[0]".into()));
        assert!(d.path(d.nodes.len() as u32 - 1).ends_with(r#".x["1"]"#));
    }

    #[test]
    fn relaxed_files_and_lines() {
        let d = doc("{ // note\n \"a\": [1, 2,], /* x */ }");
        assert!(d.relaxed && d.nodes[0].children.len() == 1);
        let d = parse("{\"a\":1}\n\n{\"a\":2}\n".into(), true).unwrap();
        assert_eq!(d.nodes[0].children.len(), 2);
    }

    #[test]
    fn errors_name_the_line() {
        for (s, line, reason) in [
            ("", 1, "end of file"),
            ("{\n\"a\": 1\n\"b\": 2}", 3, "comma"),
            ("[1,\n01]", 2, "unexpected value"),
            ("[NaN]", 1, "unexpected value"),
            ("{a: 1}", 1, "quoted key"),
            ("\"a\nb\"", 1, "line break"),
            ("\"\\é\"", 1, "escape"),
            ("\"\\uZZZZ\"", 1, "escape"),
            ("[1,\n\"\\u12\"]", 2, "escape"),
            ("\"abc", 1, "unterminated"),
            ("{} é", 1, "after the end"),
            ("/*/ 1", 1, "unterminated comment"),
            ("[é]", 1, "unexpected value"),
        ] {
            let e = parse(s.into(), false).err().unwrap();
            assert!(
                e.contains(&format!("line {line}:")) && e.contains(reason),
                "{s:?}: {e}"
            );
        }
        assert!(parse("[".repeat(100_000), false).is_err());
    }

    #[test]
    fn finds_keys_and_values_both_ways() {
        let d = doc(r#"{"Name": "x", "b": ["name", 42]}"#);
        assert_eq!(d.find("name", 0, true, true), Some(1));
        assert_eq!(d.find("name", 1, true, false), Some(3));
        assert_eq!(d.find("name", 3, true, false), Some(1));
        assert_eq!(d.find("name", 1, false, false), Some(3));
        assert_eq!(d.find("42", 0, true, true), Some(4));
        assert_eq!(d.find("zzz", 0, true, true), None);
    }
}
