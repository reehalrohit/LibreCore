// SPDX-License-Identifier: GPL-3.0-only
//! CSS stylesheet and inline-style declaration list parser.
//!
//! Parses qualified style rules (`selector { prop: val !important; }`) and skips unsupported
//! at-rules while balancing `{}` blocks so parsing always recovers cleanly.

use crate::selector::{parse_selector_list_tokens, Selector};
use crate::tokenizer::{tokenize, CssToken};

/// A parsed CSS property declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Declaration {
    pub property: String,
    pub value: String,
    pub important: bool,
}

/// A qualified CSS style rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StyleRule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
}

/// A parsed CSS stylesheet.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stylesheet {
    pub rules: Vec<StyleRule>,
}

/// Parses a CSS stylesheet string into qualified style rules.
#[must_use]
pub fn parse_stylesheet(input: &str) -> Stylesheet {
    let tokens = tokenize(input);
    let mut cursor = 0usize;
    let mut rules = Vec::new();

    while cursor < tokens.len() && !matches!(tokens[cursor], CssToken::Eof) {
        if matches!(tokens[cursor], CssToken::Whitespace | CssToken::Semicolon) {
            cursor += 1;
            continue;
        }
        if matches!(tokens[cursor], CssToken::AtKeyword(_)) {
            skip_at_rule(&tokens, &mut cursor);
            continue;
        }

        let prelude_start = cursor;
        while cursor < tokens.len()
            && !matches!(
                tokens[cursor],
                CssToken::OpenCurly | CssToken::Semicolon | CssToken::Eof
            )
        {
            cursor += 1;
        }
        if matches!(tokens.get(cursor), Some(CssToken::Semicolon)) {
            cursor += 1;
            continue;
        }
        if !matches!(tokens.get(cursor), Some(CssToken::OpenCurly)) {
            break;
        }
        let prelude = &tokens[prelude_start..cursor];
        cursor += 1; // consume '{'
        let block_start = cursor;
        let mut depth = 1usize;
        while cursor < tokens.len() && !matches!(tokens[cursor], CssToken::Eof) {
            match tokens[cursor] {
                CssToken::OpenCurly => depth += 1,
                CssToken::CloseCurly => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            cursor += 1;
        }
        let block = &tokens[block_start..cursor];
        if matches!(tokens.get(cursor), Some(CssToken::CloseCurly)) {
            cursor += 1;
        }

        let selectors = parse_selector_list_tokens(prelude);
        if !selectors.is_empty() {
            let declarations = parse_declarations(block);
            rules.push(StyleRule {
                selectors,
                declarations,
            });
        }
    }

    Stylesheet { rules }
}

/// Parses an element's inline `style` attribute value into declarations.
#[must_use]
pub fn parse_inline_style(input: &str) -> Vec<Declaration> {
    let tokens = tokenize(input);
    let end = tokens
        .iter()
        .position(|t| matches!(t, CssToken::Eof))
        .unwrap_or(tokens.len());
    parse_declarations(&tokens[..end])
}

fn skip_at_rule(tokens: &[CssToken], cursor: &mut usize) {
    let mut depth = 0usize;
    while *cursor < tokens.len() && !matches!(tokens[*cursor], CssToken::Eof) {
        match tokens[*cursor] {
            CssToken::Semicolon if depth == 0 => {
                *cursor += 1;
                return;
            }
            CssToken::OpenCurly => {
                depth += 1;
                *cursor += 1;
            }
            CssToken::CloseCurly => {
                *cursor += 1;
                if depth <= 1 {
                    return;
                }
                depth -= 1;
            }
            _ => *cursor += 1,
        }
    }
}

fn parse_declarations(tokens: &[CssToken]) -> Vec<Declaration> {
    let mut declarations = Vec::new();
    let mut start = 0usize;
    let mut paren_depth = 0usize;

    for (idx, token) in tokens.iter().enumerate() {
        match token {
            CssToken::OpenParen | CssToken::OpenSquare => paren_depth += 1,
            CssToken::CloseParen | CssToken::CloseSquare => {
                paren_depth = paren_depth.saturating_sub(1);
            }
            CssToken::Semicolon if paren_depth == 0 => {
                if let Some(decl) = parse_declaration(&tokens[start..idx]) {
                    declarations.push(decl);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        if let Some(decl) = parse_declaration(&tokens[start..]) {
            declarations.push(decl);
        }
    }
    declarations
}

fn parse_declaration(tokens: &[CssToken]) -> Option<Declaration> {
    let mut cursor = 0usize;
    while matches!(tokens.get(cursor), Some(CssToken::Whitespace)) {
        cursor += 1;
    }
    let Some(CssToken::Ident(property)) = tokens.get(cursor) else {
        return None;
    };
    let property = property.to_ascii_lowercase();
    cursor += 1;
    while matches!(tokens.get(cursor), Some(CssToken::Whitespace)) {
        cursor += 1;
    }
    if !matches!(tokens.get(cursor), Some(CssToken::Colon)) {
        return None;
    }
    cursor += 1;

    let mut value_tokens: Vec<&CssToken> = tokens[cursor..].iter().collect();
    while matches!(value_tokens.first(), Some(CssToken::Whitespace)) {
        value_tokens.remove(0);
    }
    while matches!(value_tokens.last(), Some(CssToken::Whitespace)) {
        value_tokens.pop();
    }

    let important = strip_important(&mut value_tokens);
    let value = render_tokens(&value_tokens);
    if value.is_empty() {
        return None;
    }

    Some(Declaration {
        property,
        value,
        important,
    })
}

fn strip_important(tokens: &mut Vec<&CssToken>) -> bool {
    if tokens.len() < 2 {
        return false;
    }
    let is_important_ident = matches!(
        tokens.last(),
        Some(CssToken::Ident(ident)) if ident.eq_ignore_ascii_case("important")
    );
    if !is_important_ident {
        return false;
    }
    let mut bang_idx = tokens.len() - 2;
    while bang_idx > 0 && matches!(tokens[bang_idx], CssToken::Whitespace) {
        bang_idx -= 1;
    }
    if matches!(tokens[bang_idx], CssToken::Delim('!')) {
        tokens.truncate(bang_idx);
        while matches!(tokens.last(), Some(CssToken::Whitespace)) {
            tokens.pop();
        }
        return true;
    }
    false
}

fn render_tokens(tokens: &[&CssToken]) -> String {
    let mut out = String::new();
    for token in tokens {
        match token {
            CssToken::Ident(s) => out.push_str(s),
            CssToken::Function(s) => {
                out.push_str(s);
                out.push('(');
            }
            CssToken::AtKeyword(s) => {
                out.push('@');
                out.push_str(s);
            }
            CssToken::Hash { value, .. } => {
                out.push('#');
                out.push_str(value);
            }
            CssToken::String(s) => {
                out.push('"');
                out.push_str(s);
                out.push('"');
            }
            CssToken::Url(s) => {
                out.push_str("url(");
                out.push_str(s);
                out.push(')');
            }
            CssToken::Delim(c) => out.push(*c),
            CssToken::Number(n) => out.push_str(&n.raw),
            CssToken::Percentage(n) => {
                out.push_str(&n.raw);
                out.push('%');
            }
            CssToken::Dimension { numeric, unit } => {
                out.push_str(&numeric.raw);
                out.push_str(unit);
            }
            CssToken::Whitespace => out.push(' '),
            CssToken::Colon => out.push(':'),
            CssToken::Semicolon => out.push(';'),
            CssToken::Comma => out.push(','),
            CssToken::OpenSquare => out.push('['),
            CssToken::CloseSquare => out.push(']'),
            CssToken::OpenParen => out.push('('),
            CssToken::CloseParen => out.push(')'),
            CssToken::OpenCurly => out.push('{'),
            CssToken::CloseCurly => out.push('}'),
            CssToken::BadString | CssToken::BadUrl | CssToken::Eof => {}
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules_important_and_skips_at_rules() {
        let css = r#"
            @charset "utf-8";
            @media screen { .ignored { color: red; } }
            h1, .title { color: #336699 !important; font-size: 24px }
            bad-decl-without-colon;
            p { margin: 8px 16px; }
        "#;
        let sheet = parse_stylesheet(css);
        assert_eq!(sheet.rules.len(), 2);
        assert_eq!(sheet.rules[0].selectors.len(), 2);
        assert_eq!(
            sheet.rules[0].declarations,
            vec![
                Declaration {
                    property: "color".to_owned(),
                    value: "#336699".to_owned(),
                    important: true,
                },
                Declaration {
                    property: "font-size".to_owned(),
                    value: "24px".to_owned(),
                    important: false,
                },
            ]
        );
        assert_eq!(sheet.rules[1].declarations[0].value, "8px 16px");
    }

    #[test]
    fn parses_inline_style_declarations() {
        let decls = parse_inline_style("display: block; color: rgb(1, 2, 3) !IMPORTANT");
        assert_eq!(decls.len(), 2);
        assert!(decls[1].important);
        assert_eq!(decls[1].value, "rgb(1, 2, 3)");
    }
}
