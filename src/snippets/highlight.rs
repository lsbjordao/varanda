use super::document::{Line, Span, Style::*};

// Small, line-local lexer. Unknown languages and very long lines stay plain.
pub fn highlight(language: &str, line: &str) -> Line {
    let lang = language.to_ascii_lowercase();
    let comment = match lang.as_str() {
        "bash" | "sh" | "zsh" | "python" | "py" | "r" => "#",
        "rust" | "rs" | "javascript" | "js" | "typescript" | "ts" => "//",
        "sql" => "--",
        "json" => "",
        _ => return vec![Span(line.into(), Code)],
    };
    let mut spans: Line = vec![];
    let mut s = line;
    while !s.is_empty() && line.len() <= 2048 && spans.len() < 128 {
        let first = s.chars().next().unwrap();
        let (len, style) = if !comment.is_empty() && s.starts_with(comment) {
            (s.len(), Comment)
        } else if matches!(first, '"' | '\'' | '`') {
            let mut escaped = false;
            let mut n = s.len();
            for (i, c) in s.char_indices().skip(1) {
                if !escaped && c == first {
                    n = i + 1;
                    break;
                }
                escaped = !escaped && c == '\\';
            }
            (n, Literal)
        } else if first.is_ascii_alphanumeric() || first == '_' {
            let n = s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            let style = match s[..n].to_ascii_lowercase().as_str() {
                "if" | "else" | "elif" | "then" | "fi" | "do" | "done" | "let" | "const"
                | "var" | "for" | "in" | "while" | "fn" | "mut" | "use" | "struct" | "enum"
                | "impl" | "match" | "pub" | "class" | "def" | "function" | "return" | "import"
                | "from" | "true" | "false" | "null" | "none" | "async" | "await" | "export"
                | "echo" | "printf" | "print" | "select" | "where" | "as" | "insert" | "into"
                | "update" | "join" | "order" | "by" | "group" | "on" | "and" | "or" => Keyword,
                _ if first.is_ascii_digit() => Number,
                _ => Code,
            };
            (n, style)
        } else {
            (first.len_utf8(), Code)
        };
        if let Some(previous) = spans.last_mut().filter(|p| p.1 == style) {
            previous.0.push_str(&s[..len]);
        } else {
            spans.push(Span(s[..len].into(), style));
        }
        s = &s[len..];
    }
    if !s.is_empty() {
        spans.push(Span(s.into(), Code));
    }
    spans
}
