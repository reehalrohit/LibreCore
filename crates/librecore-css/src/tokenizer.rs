// SPDX-License-Identifier: GPL-3.0-only
//! A bounded, defensive CSS Syntax Level 3 tokenizer.
//!
//! Preprocesses CRLF/CR/FF to LF and replaces null characters with U+FFFD, strips comments, and
//! emits a flat token stream ending with `CssToken::Eof`. Malformed strings, comments, numbers,
//! and escape sequences recover safely without panicking.

/// Distinguishes ID-like `#ident` hashes from unrestricted `#...` hashes (e.g. colors).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HashType {
    Id,
    Unrestricted,
}

/// Numeric payload shared by number, percentage, and dimension tokens.
#[derive(Clone, Debug, PartialEq)]
pub struct NumericValue {
    pub raw: String,
    pub value: f64,
    pub is_integer: bool,
}

/// A CSS Syntax Level 3 token.
#[derive(Clone, Debug, PartialEq)]
pub enum CssToken {
    Ident(String),
    Function(String),
    AtKeyword(String),
    Hash { value: String, hash_type: HashType },
    String(String),
    BadString,
    Url(String),
    BadUrl,
    Delim(char),
    Number(NumericValue),
    Percentage(NumericValue),
    Dimension { numeric: NumericValue, unit: String },
    Whitespace,
    Colon,
    Semicolon,
    Comma,
    OpenSquare,
    CloseSquare,
    OpenParen,
    CloseParen,
    OpenCurly,
    CloseCurly,
    Eof,
}

/// Tokenizes a CSS input string into tokens ending with `CssToken::Eof`.
#[must_use]
pub fn tokenize(input: &str) -> Vec<CssToken> {
    let chars = preprocess(input);
    let mut cursor = 0usize;
    let mut tokens = Vec::new();

    while cursor < chars.len() {
        let ch = chars[cursor];

        // Comments: /* ... */
        if ch == '/' && chars.get(cursor + 1) == Some(&'*') {
            cursor += 2;
            while cursor < chars.len() {
                if chars[cursor] == '*' && chars.get(cursor + 1) == Some(&'/') {
                    cursor += 2;
                    break;
                }
                cursor += 1;
            }
            continue;
        }

        if is_whitespace(ch) {
            while cursor < chars.len() && is_whitespace(chars[cursor]) {
                cursor += 1;
            }
            tokens.push(CssToken::Whitespace);
            continue;
        }

        match ch {
            '"' | '\'' => {
                tokens.push(consume_string(&chars, &mut cursor, ch));
            }
            '#' => {
                cursor += 1;
                if starts_ident_at(&chars, cursor) || is_ident_char_or_escape(&chars, cursor) {
                    let hash_type = if starts_ident_at(&chars, cursor) {
                        HashType::Id
                    } else {
                        HashType::Unrestricted
                    };
                    let value = consume_ident_sequence(&chars, &mut cursor);
                    tokens.push(CssToken::Hash { value, hash_type });
                } else {
                    tokens.push(CssToken::Delim('#'));
                }
            }
            '(' => {
                cursor += 1;
                tokens.push(CssToken::OpenParen);
            }
            ')' => {
                cursor += 1;
                tokens.push(CssToken::CloseParen);
            }
            '[' => {
                cursor += 1;
                tokens.push(CssToken::OpenSquare);
            }
            ']' => {
                cursor += 1;
                tokens.push(CssToken::CloseSquare);
            }
            '{' => {
                cursor += 1;
                tokens.push(CssToken::OpenCurly);
            }
            '}' => {
                cursor += 1;
                tokens.push(CssToken::CloseCurly);
            }
            ':' => {
                cursor += 1;
                tokens.push(CssToken::Colon);
            }
            ';' => {
                cursor += 1;
                tokens.push(CssToken::Semicolon);
            }
            ',' => {
                cursor += 1;
                tokens.push(CssToken::Comma);
            }
            '@' => {
                if starts_ident_at(&chars, cursor + 1) {
                    cursor += 1;
                    tokens.push(CssToken::AtKeyword(consume_ident_sequence(
                        &chars,
                        &mut cursor,
                    )));
                } else {
                    cursor += 1;
                    tokens.push(CssToken::Delim('@'));
                }
            }
            '\\' if is_valid_escape(&chars, cursor) => {
                tokens.push(consume_ident_like(&chars, &mut cursor));
            }
            _ if starts_number_at(&chars, cursor) => {
                tokens.push(consume_numeric(&chars, &mut cursor));
            }
            _ if starts_ident_at(&chars, cursor) => {
                tokens.push(consume_ident_like(&chars, &mut cursor));
            }
            _ => {
                cursor += 1;
                tokens.push(CssToken::Delim(ch));
            }
        }
    }

    tokens.push(CssToken::Eof);
    tokens
}

fn preprocess(input: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(input.len());
    let mut iter = input.chars().peekable();
    while let Some(ch) = iter.next() {
        match ch {
            '\r' => {
                if iter.peek() == Some(&'\n') {
                    iter.next();
                }
                out.push('\n');
            }
            '\u{000C}' => out.push('\n'),
            '\0' => out.push('\u{FFFD}'),
            other => out.push(other),
        }
    }
    out
}

fn is_whitespace(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n')
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || !ch.is_ascii()
}

fn is_ident_char(ch: char) -> bool {
    is_ident_start(ch) || ch.is_ascii_digit() || ch == '-'
}

fn is_valid_escape(chars: &[char], pos: usize) -> bool {
    chars.get(pos) == Some(&'\\') && !matches!(chars.get(pos + 1), None | Some('\n'))
}

fn is_ident_char_or_escape(chars: &[char], pos: usize) -> bool {
    match chars.get(pos).copied() {
        Some(ch) if is_ident_char(ch) => true,
        Some('\\') => is_valid_escape(chars, pos),
        _ => false,
    }
}

fn starts_ident_at(chars: &[char], pos: usize) -> bool {
    match chars.get(pos).copied() {
        Some('-') => match chars.get(pos + 1).copied() {
            Some(next) if is_ident_start(next) || next == '-' => true,
            Some('\\') => is_valid_escape(chars, pos + 1),
            _ => false,
        },
        Some(ch) if is_ident_start(ch) => true,
        Some('\\') => is_valid_escape(chars, pos),
        _ => false,
    }
}

fn starts_number_at(chars: &[char], pos: usize) -> bool {
    match chars.get(pos).copied() {
        Some('+' | '-') => match chars.get(pos + 1).copied() {
            Some(d) if d.is_ascii_digit() => true,
            Some('.') => chars.get(pos + 2).is_some_and(char::is_ascii_digit),
            _ => false,
        },
        Some('.') => chars.get(pos + 1).is_some_and(char::is_ascii_digit),
        Some(d) => d.is_ascii_digit(),
        None => false,
    }
}

fn consume_escape(chars: &[char], cursor: &mut usize) -> char {
    let Some(first) = chars.get(*cursor).copied() else {
        return '\u{FFFD}';
    };
    if first.is_ascii_hexdigit() {
        let mut value = 0u32;
        let mut count = 0usize;
        while count < 6 {
            let Some(digit) = chars.get(*cursor).and_then(|c| c.to_digit(16)) else {
                break;
            };
            value = value * 16 + digit;
            *cursor += 1;
            count += 1;
        }
        if chars.get(*cursor).is_some_and(|c| is_whitespace(*c)) {
            *cursor += 1;
        }
        if value == 0 || value > 0x10_FFFF {
            return '\u{FFFD}';
        }
        return char::from_u32(value).unwrap_or('\u{FFFD}');
    }
    *cursor += 1;
    first
}

fn consume_ident_sequence(chars: &[char], cursor: &mut usize) -> String {
    let mut out = String::new();
    while let Some(ch) = chars.get(*cursor).copied() {
        if is_ident_char(ch) {
            out.push(ch);
            *cursor += 1;
        } else if is_valid_escape(chars, *cursor) {
            *cursor += 1;
            out.push(consume_escape(chars, cursor));
        } else {
            break;
        }
    }
    out
}

fn consume_string(chars: &[char], cursor: &mut usize, ending: char) -> CssToken {
    *cursor += 1;
    let mut value = String::new();
    while let Some(ch) = chars.get(*cursor).copied() {
        if ch == ending {
            *cursor += 1;
            return CssToken::String(value);
        }
        if ch == '\n' {
            return CssToken::BadString;
        }
        if ch == '\\' {
            *cursor += 1;
            match chars.get(*cursor).copied() {
                None => return CssToken::String(value),
                Some('\n') => *cursor += 1,
                Some(_) => value.push(consume_escape(chars, cursor)),
            }
            continue;
        }
        value.push(ch);
        *cursor += 1;
    }
    CssToken::String(value)
}

fn consume_numeric(chars: &[char], cursor: &mut usize) -> CssToken {
    let mut raw = String::new();
    let mut is_integer = true;

    if matches!(chars.get(*cursor), Some('+' | '-')) {
        raw.push(chars[*cursor]);
        *cursor += 1;
    }
    while let Some(ch) = chars.get(*cursor).copied().filter(char::is_ascii_digit) {
        raw.push(ch);
        *cursor += 1;
    }
    if chars.get(*cursor) == Some(&'.') && chars.get(*cursor + 1).is_some_and(char::is_ascii_digit)
    {
        is_integer = false;
        raw.push('.');
        *cursor += 1;
        while let Some(ch) = chars.get(*cursor).copied().filter(char::is_ascii_digit) {
            raw.push(ch);
            *cursor += 1;
        }
    }
    if matches!(chars.get(*cursor), Some('e' | 'E')) {
        let sign_offset = usize::from(matches!(chars.get(*cursor + 1), Some('+' | '-')));
        if chars
            .get(*cursor + 1 + sign_offset)
            .is_some_and(char::is_ascii_digit)
        {
            is_integer = false;
            raw.push(chars[*cursor]);
            *cursor += 1;
            if sign_offset == 1 {
                raw.push(chars[*cursor]);
                *cursor += 1;
            }
            while let Some(ch) = chars.get(*cursor).copied().filter(char::is_ascii_digit) {
                raw.push(ch);
                *cursor += 1;
            }
        }
    }

    let value = raw.parse::<f64>().unwrap_or(0.0);
    let numeric = NumericValue {
        raw,
        value,
        is_integer,
    };

    if starts_ident_at(chars, *cursor) {
        let unit = consume_ident_sequence(chars, cursor);
        CssToken::Dimension { numeric, unit }
    } else if chars.get(*cursor) == Some(&'%') {
        *cursor += 1;
        CssToken::Percentage(numeric)
    } else {
        CssToken::Number(numeric)
    }
}

fn consume_ident_like(chars: &[char], cursor: &mut usize) -> CssToken {
    let ident = consume_ident_sequence(chars, cursor);
    if chars.get(*cursor) == Some(&'(') {
        *cursor += 1;
        if ident.eq_ignore_ascii_case("url") {
            let mut lookahead = *cursor;
            while chars.get(lookahead).is_some_and(|c| is_whitespace(*c)) {
                lookahead += 1;
            }
            if matches!(chars.get(lookahead), Some('"' | '\'')) {
                return CssToken::Function(ident);
            }
            return consume_url(chars, cursor);
        }
        return CssToken::Function(ident);
    }
    CssToken::Ident(ident)
}

fn consume_url(chars: &[char], cursor: &mut usize) -> CssToken {
    while chars.get(*cursor).is_some_and(|c| is_whitespace(*c)) {
        *cursor += 1;
    }
    let mut value = String::new();
    while let Some(ch) = chars.get(*cursor).copied() {
        if ch == ')' {
            *cursor += 1;
            return CssToken::Url(value);
        }
        if is_whitespace(ch) {
            while chars.get(*cursor).is_some_and(|c| is_whitespace(*c)) {
                *cursor += 1;
            }
            if chars.get(*cursor) == Some(&')') {
                *cursor += 1;
                return CssToken::Url(value);
            }
            if *cursor >= chars.len() {
                return CssToken::Url(value);
            }
            consume_bad_url_remnants(chars, cursor);
            return CssToken::BadUrl;
        }
        if matches!(ch, '"' | '\'' | '(') || ch.is_control() {
            consume_bad_url_remnants(chars, cursor);
            return CssToken::BadUrl;
        }
        if ch == '\\' {
            if is_valid_escape(chars, *cursor) {
                *cursor += 1;
                value.push(consume_escape(chars, cursor));
            } else {
                consume_bad_url_remnants(chars, cursor);
                return CssToken::BadUrl;
            }
            continue;
        }
        value.push(ch);
        *cursor += 1;
    }
    CssToken::Url(value)
}

fn consume_bad_url_remnants(chars: &[char], cursor: &mut usize) {
    while let Some(ch) = chars.get(*cursor).copied() {
        *cursor += 1;
        if ch == ')' {
            return;
        }
        if ch == '\\' && is_valid_escape(chars, *cursor - 1) {
            let _ = consume_escape(chars, cursor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_rule_with_comments_dimensions_and_colors() {
        let tokens = tokenize("/* comment */ h1.title { font-size: 16px; color: #ff00aa; }");
        assert_eq!(
            tokens,
            vec![
                CssToken::Whitespace,
                CssToken::Ident("h1".to_owned()),
                CssToken::Delim('.'),
                CssToken::Ident("title".to_owned()),
                CssToken::Whitespace,
                CssToken::OpenCurly,
                CssToken::Whitespace,
                CssToken::Ident("font-size".to_owned()),
                CssToken::Colon,
                CssToken::Whitespace,
                CssToken::Dimension {
                    numeric: NumericValue {
                        raw: "16".to_owned(),
                        value: 16.0,
                        is_integer: true,
                    },
                    unit: "px".to_owned(),
                },
                CssToken::Semicolon,
                CssToken::Whitespace,
                CssToken::Ident("color".to_owned()),
                CssToken::Colon,
                CssToken::Whitespace,
                CssToken::Hash {
                    value: "ff00aa".to_owned(),
                    hash_type: HashType::Id,
                },
                CssToken::Semicolon,
                CssToken::Whitespace,
                CssToken::CloseCurly,
                CssToken::Eof,
            ]
        );
    }

    #[test]
    fn handles_unquoted_and_quoted_urls_and_escapes() {
        assert_eq!(
            tokenize("url( https://example.com/a.png )"),
            vec![
                CssToken::Url("https://example.com/a.png".to_owned()),
                CssToken::Eof,
            ]
        );
        assert_eq!(
            tokenize("url(\"a.png\")"),
            vec![
                CssToken::Function("url".to_owned()),
                CssToken::String("a.png".to_owned()),
                CssToken::CloseParen,
                CssToken::Eof,
            ]
        );
        assert_eq!(
            tokenize("foo\\31 bar"),
            vec![CssToken::Ident("foo1bar".to_owned()), CssToken::Eof]
        );
    }

    #[test]
    fn malformed_inputs_always_terminate_at_eof() {
        for input in [
            "/* unterminated",
            "\"unterminated",
            "\"bad\nstring\"",
            "url(bad (url))",
            "@",
            "#",
            "1.2e+3%",
            "\\",
        ] {
            let tokens = tokenize(input);
            assert_eq!(tokens.last(), Some(&CssToken::Eof), "input: {input:?}");
        }
    }
}
