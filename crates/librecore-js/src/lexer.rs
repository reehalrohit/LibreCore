// SPDX-License-Identifier: GPL-3.0-only
//! Minimal JavaScript lexer for the LibreJS foundation.

/// A token emitted by the LibreJS lexer.
#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Ident(String),
    Number(f64),
    String(String),
    True,
    False,
    Null,
    Undefined,
    Let,
    Const,
    Var,
    Function,
    Return,
    If,
    Else,
    While,
    For,
    Break,
    Continue,
    Typeof,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semicolon,
    Colon,
    Dot,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Eq,
    EqEq,
    StrictEq,
    NotEq,
    StrictNotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,
    Eof,
}

/// Tokenizes a JavaScript source string into tokens ending with `Token::Eof`.
pub fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut cursor = 0usize;
    let mut tokens = Vec::new();

    while cursor < chars.len() {
        let ch = chars[cursor];
        if ch.is_whitespace() {
            cursor += 1;
            continue;
        }
        // Single-line comment
        if ch == '/' && chars.get(cursor + 1) == Some(&'/') {
            cursor += 2;
            while cursor < chars.len() && chars[cursor] != '\n' {
                cursor += 1;
            }
            continue;
        }
        // Block comment
        if ch == '/' && chars.get(cursor + 1) == Some(&'*') {
            cursor += 2;
            let mut closed = false;
            while cursor < chars.len() {
                if chars[cursor] == '*' && chars.get(cursor + 1) == Some(&'/') {
                    cursor += 2;
                    closed = true;
                    break;
                }
                cursor += 1;
            }
            if !closed {
                return Err("unterminated block comment".to_owned());
            }
            continue;
        }

        if ch == '"' || ch == '\'' {
            let quote = ch;
            cursor += 1;
            let mut s = String::new();
            let mut closed = false;
            while cursor < chars.len() {
                let c = chars[cursor];
                cursor += 1;
                if c == quote {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    let Some(escaped) = chars.get(cursor).copied() else {
                        return Err("unterminated escape sequence in string".to_owned());
                    };
                    cursor += 1;
                    match escaped {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '\'' => s.push('\''),
                        '"' => s.push('"'),
                        other => s.push(other),
                    }
                } else {
                    s.push(c);
                }
            }
            if !closed {
                return Err("unterminated string literal".to_owned());
            }
            tokens.push(Token::String(s));
            continue;
        }

        if ch.is_ascii_digit() {
            let start = cursor;
            while cursor < chars.len() && chars[cursor].is_ascii_digit() {
                cursor += 1;
            }
            if chars.get(cursor) == Some(&'.')
                && chars.get(cursor + 1).is_some_and(char::is_ascii_digit)
            {
                cursor += 1;
                while cursor < chars.len() && chars[cursor].is_ascii_digit() {
                    cursor += 1;
                }
            }
            let raw: String = chars[start..cursor].iter().collect();
            let value = raw
                .parse::<f64>()
                .map_err(|_| format!("invalid number literal: {raw}"))?;
            tokens.push(Token::Number(value));
            continue;
        }

        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let start = cursor;
            while cursor < chars.len()
                && (chars[cursor].is_ascii_alphanumeric()
                    || chars[cursor] == '_'
                    || chars[cursor] == '$')
            {
                cursor += 1;
            }
            let word: String = chars[start..cursor].iter().collect();
            let token = match word.as_str() {
                "true" => Token::True,
                "false" => Token::False,
                "null" => Token::Null,
                "undefined" => Token::Undefined,
                "let" => Token::Let,
                "const" => Token::Const,
                "var" => Token::Var,
                "function" => Token::Function,
                "return" => Token::Return,
                "if" => Token::If,
                "else" => Token::Else,
                "while" => Token::While,
                "for" => Token::For,
                "break" => Token::Break,
                "continue" => Token::Continue,
                "typeof" => Token::Typeof,
                _ => Token::Ident(word),
            };
            tokens.push(token);
            continue;
        }

        let next = chars.get(cursor + 1).copied();
        let next2 = chars.get(cursor + 2).copied();
        let token = match (ch, next, next2) {
            ('=', Some('='), Some('=')) => {
                cursor += 3;
                Token::StrictEq
            }
            ('!', Some('='), Some('=')) => {
                cursor += 3;
                Token::StrictNotEq
            }
            ('=', Some('='), _) => {
                cursor += 2;
                Token::EqEq
            }
            ('!', Some('='), _) => {
                cursor += 2;
                Token::NotEq
            }
            ('<', Some('='), _) => {
                cursor += 2;
                Token::LtEq
            }
            ('>', Some('='), _) => {
                cursor += 2;
                Token::GtEq
            }
            ('&', Some('&'), _) => {
                cursor += 2;
                Token::AndAnd
            }
            ('|', Some('|'), _) => {
                cursor += 2;
                Token::OrOr
            }
            ('(', _, _) => {
                cursor += 1;
                Token::LParen
            }
            (')', _, _) => {
                cursor += 1;
                Token::RParen
            }
            ('{', _, _) => {
                cursor += 1;
                Token::LBrace
            }
            ('}', _, _) => {
                cursor += 1;
                Token::RBrace
            }
            ('[', _, _) => {
                cursor += 1;
                Token::LBracket
            }
            (']', _, _) => {
                cursor += 1;
                Token::RBracket
            }
            (',', _, _) => {
                cursor += 1;
                Token::Comma
            }
            (';', _, _) => {
                cursor += 1;
                Token::Semicolon
            }
            (':', _, _) => {
                cursor += 1;
                Token::Colon
            }
            ('.', _, _) => {
                cursor += 1;
                Token::Dot
            }
            ('+', _, _) => {
                cursor += 1;
                Token::Plus
            }
            ('-', _, _) => {
                cursor += 1;
                Token::Minus
            }
            ('*', _, _) => {
                cursor += 1;
                Token::Star
            }
            ('/', _, _) => {
                cursor += 1;
                Token::Slash
            }
            ('%', _, _) => {
                cursor += 1;
                Token::Percent
            }
            ('!', _, _) => {
                cursor += 1;
                Token::Bang
            }
            ('=', _, _) => {
                cursor += 1;
                Token::Eq
            }
            ('<', _, _) => {
                cursor += 1;
                Token::Lt
            }
            ('>', _, _) => {
                cursor += 1;
                Token::Gt
            }
            _ => return Err(format!("unexpected character: {ch:?}")),
        };
        tokens.push(token);
    }

    tokens.push(Token::Eof);
    Ok(tokens)
}
