// SPDX-License-Identifier: GPL-3.0-only
//! CSS selector parsing, specificity calculation, and DOM tree matching.
//!
//! Supports type, universal (`*`), class (`.foo`), ID (`#bar`), and attribute (`[attr]`,
//! `[attr=val]`, `[attr~=val]`, `[attr|=val]`, `[attr^=val]`, `[attr$=val]`, `[attr*=val]`)
//! simple selectors, plus descendant, child (`>`), next-sibling (`+`), and subsequent-sibling
//! (`~`) combinators.

use librecore_dom::{DomTree, NodeId, NodeKind};

use crate::tokenizer::{tokenize, CssToken};

/// Specificity tuple `(id_count, class_and_attr_count, type_count)`.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Specificity {
    pub ids: u32,
    pub classes: u32,
    pub types: u32,
}

/// Combinator linking two adjacent compound selectors from left to right.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
    NextSibling,
    SubsequentSibling,
}

/// Comparison operator for attribute selectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AttributeMatcher {
    Exists,
    Equals(String),
    Includes(String),
    DashMatch(String),
    Prefix(String),
    Suffix(String),
    Substring(String),
}

/// A single simple selector.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SimpleSelector {
    Universal,
    Type(String),
    Class(String),
    Id(String),
    Attribute {
        name: String,
        matcher: AttributeMatcher,
        case_insensitive: bool,
    },
}

/// A sequence of simple selectors that must all match the same element.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CompoundSelector {
    pub simple: Vec<SimpleSelector>,
}

/// A complex selector represented as compound selectors joined by combinators.
///
/// `parts[i].0` is the combinator linking `parts[i - 1]` (left/ancestor) to `parts[i]`
/// (right/subject). `parts[0].0` is unused (`None`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selector {
    pub parts: Vec<(Option<Combinator>, CompoundSelector)>,
}

impl Selector {
    /// Computes Selectors Level 4 specificity for this complex selector.
    #[must_use]
    pub fn specificity(&self) -> Specificity {
        let mut spec = Specificity::default();
        for (_, compound) in &self.parts {
            for simple in &compound.simple {
                match simple {
                    SimpleSelector::Id(_) => spec.ids = spec.ids.saturating_add(1),
                    SimpleSelector::Class(_) | SimpleSelector::Attribute { .. } => {
                        spec.classes = spec.classes.saturating_add(1);
                    }
                    SimpleSelector::Type(_) => spec.types = spec.types.saturating_add(1),
                    SimpleSelector::Universal => {}
                }
            }
        }
        spec
    }
}

/// Parses a comma-separated CSS selector list.
#[must_use]
pub fn parse_selector_list(input: &str) -> Vec<Selector> {
    let tokens = tokenize(input);
    parse_selector_list_tokens(&tokens)
}

pub(crate) fn parse_selector_list_tokens(tokens: &[CssToken]) -> Vec<Selector> {
    let mut selectors = Vec::new();
    let mut start = 0usize;

    for (idx, token) in tokens.iter().enumerate() {
        if matches!(token, CssToken::Comma | CssToken::Eof) {
            if let Some(selector) = parse_complex_selector(&tokens[start..idx]) {
                selectors.push(selector);
            }
            start = idx + 1;
        }
    }
    if start < tokens.len() {
        if let Some(selector) = parse_complex_selector(&tokens[start..]) {
            selectors.push(selector);
        }
    }
    selectors
}

fn parse_complex_selector(tokens: &[CssToken]) -> Option<Selector> {
    let mut cursor = 0usize;
    skip_ws(tokens, &mut cursor);
    if cursor >= tokens.len() {
        return None;
    }

    let mut parts = Vec::new();
    let first = parse_compound_selector(tokens, &mut cursor)?;
    parts.push((None, first));

    loop {
        let saw_ws = skip_ws(tokens, &mut cursor);
        if cursor >= tokens.len() {
            break;
        }
        let combinator = match &tokens[cursor] {
            CssToken::Delim('>') => {
                cursor += 1;
                skip_ws(tokens, &mut cursor);
                Combinator::Child
            }
            CssToken::Delim('+') => {
                cursor += 1;
                skip_ws(tokens, &mut cursor);
                Combinator::NextSibling
            }
            CssToken::Delim('~') => {
                cursor += 1;
                skip_ws(tokens, &mut cursor);
                Combinator::SubsequentSibling
            }
            _ if saw_ws => Combinator::Descendant,
            _ => return None,
        };
        let next = parse_compound_selector(tokens, &mut cursor)?;
        parts.push((Some(combinator), next));
    }

    Some(Selector { parts })
}

fn parse_compound_selector(tokens: &[CssToken], cursor: &mut usize) -> Option<CompoundSelector> {
    let mut simple = Vec::new();
    while let Some(token) = tokens.get(*cursor) {
        match token {
            CssToken::Delim('*') => {
                *cursor += 1;
                simple.push(SimpleSelector::Universal);
            }
            CssToken::Ident(name) => {
                *cursor += 1;
                simple.push(SimpleSelector::Type(name.to_ascii_lowercase()));
            }
            CssToken::Delim('.') => {
                *cursor += 1;
                if let Some(CssToken::Ident(class_name)) = tokens.get(*cursor) {
                    *cursor += 1;
                    simple.push(SimpleSelector::Class(class_name.clone()));
                } else {
                    return None;
                }
            }
            CssToken::Hash { value, .. } => {
                *cursor += 1;
                simple.push(SimpleSelector::Id(value.clone()));
            }
            CssToken::OpenSquare => {
                *cursor += 1;
                let attr = parse_attribute_selector(tokens, cursor)?;
                simple.push(attr);
            }
            _ => break,
        }
    }

    if simple.is_empty() {
        None
    } else {
        Some(CompoundSelector { simple })
    }
}

fn parse_attribute_selector(tokens: &[CssToken], cursor: &mut usize) -> Option<SimpleSelector> {
    skip_ws(tokens, cursor);
    let Some(CssToken::Ident(name)) = tokens.get(*cursor) else {
        return None;
    };
    let name = name.to_ascii_lowercase();
    *cursor += 1;
    skip_ws(tokens, cursor);

    if matches!(tokens.get(*cursor), Some(CssToken::CloseSquare)) {
        *cursor += 1;
        return Some(SimpleSelector::Attribute {
            name,
            matcher: AttributeMatcher::Exists,
            case_insensitive: false,
        });
    }

    let op = match (tokens.get(*cursor), tokens.get(*cursor + 1)) {
        (Some(CssToken::Delim('=')), _) => {
            *cursor += 1;
            '='
        }
        (Some(CssToken::Delim(c @ ('~' | '|' | '^' | '$' | '*'))), Some(CssToken::Delim('='))) => {
            *cursor += 2;
            *c
        }
        _ => return None,
    };

    skip_ws(tokens, cursor);
    let value = match tokens.get(*cursor) {
        Some(CssToken::Ident(v) | CssToken::String(v)) => {
            *cursor += 1;
            v.clone()
        }
        _ => return None,
    };

    skip_ws(tokens, cursor);
    let mut case_insensitive = false;
    if let Some(CssToken::Ident(flag)) = tokens.get(*cursor) {
        if flag.eq_ignore_ascii_case("i") {
            case_insensitive = true;
            *cursor += 1;
            skip_ws(tokens, cursor);
        } else if flag.eq_ignore_ascii_case("s") {
            *cursor += 1;
            skip_ws(tokens, cursor);
        }
    }

    if !matches!(tokens.get(*cursor), Some(CssToken::CloseSquare)) {
        return None;
    }
    *cursor += 1;

    let matcher = match op {
        '=' => AttributeMatcher::Equals(value),
        '~' => AttributeMatcher::Includes(value),
        '|' => AttributeMatcher::DashMatch(value),
        '^' => AttributeMatcher::Prefix(value),
        '$' => AttributeMatcher::Suffix(value),
        '*' => AttributeMatcher::Substring(value),
        _ => return None,
    };

    Some(SimpleSelector::Attribute {
        name,
        matcher,
        case_insensitive,
    })
}

fn skip_ws(tokens: &[CssToken], cursor: &mut usize) -> bool {
    let start = *cursor;
    while matches!(tokens.get(*cursor), Some(CssToken::Whitespace)) {
        *cursor += 1;
    }
    *cursor > start
}

/// Returns true if `selector` matches `node` in `tree`.
#[must_use]
pub fn matches_selector(tree: &DomTree, node: NodeId, selector: &Selector) -> bool {
    let Some(last_index) = selector.parts.len().checked_sub(1) else {
        return false;
    };
    matches_part(tree, node, selector, last_index)
}

fn matches_part(tree: &DomTree, node: NodeId, selector: &Selector, index: usize) -> bool {
    let (combinator, compound) = &selector.parts[index];
    if !matches_compound(tree, node, compound) {
        return false;
    }
    if index == 0 {
        return true;
    }
    let Some(combinator) = combinator else {
        return true;
    };
    match combinator {
        Combinator::Child => tree
            .parent(node)
            .ok()
            .flatten()
            .is_some_and(|parent| matches_part(tree, parent, selector, index - 1)),
        Combinator::Descendant => {
            let mut ancestor = tree.parent(node).ok().flatten();
            while let Some(candidate) = ancestor {
                if matches_part(tree, candidate, selector, index - 1) {
                    return true;
                }
                ancestor = tree.parent(candidate).ok().flatten();
            }
            false
        }
        Combinator::NextSibling => previous_element_sibling(tree, node)
            .is_some_and(|sibling| matches_part(tree, sibling, selector, index - 1)),
        Combinator::SubsequentSibling => {
            let mut current = previous_element_sibling(tree, node);
            while let Some(sibling) = current {
                if matches_part(tree, sibling, selector, index - 1) {
                    return true;
                }
                current = previous_element_sibling(tree, sibling);
            }
            false
        }
    }
}

fn previous_element_sibling(tree: &DomTree, node: NodeId) -> Option<NodeId> {
    let mut prev = tree.previous_sibling(node).ok().flatten();
    while let Some(candidate) = prev {
        if matches!(tree.node_kind(candidate), Ok(NodeKind::Element { .. })) {
            return Some(candidate);
        }
        prev = tree.previous_sibling(candidate).ok().flatten();
    }
    None
}

fn matches_compound(tree: &DomTree, node: NodeId, compound: &CompoundSelector) -> bool {
    let Ok(NodeKind::Element {
        local_name,
        attributes,
    }) = tree.node_kind(node)
    else {
        return false;
    };

    for simple in &compound.simple {
        match simple {
            SimpleSelector::Universal => {}
            SimpleSelector::Type(name) => {
                if !local_name.eq_ignore_ascii_case(name) {
                    return false;
                }
            }
            SimpleSelector::Class(class_name) => {
                let Some(class_attr) = attributes.iter().find(|a| a.name == "class") else {
                    return false;
                };
                if !class_attr
                    .value
                    .split_ascii_whitespace()
                    .any(|token| token == class_name)
                {
                    return false;
                }
            }
            SimpleSelector::Id(id) => {
                let Some(id_attr) = attributes.iter().find(|a| a.name == "id") else {
                    return false;
                };
                if id_attr.value != *id {
                    return false;
                }
            }
            SimpleSelector::Attribute {
                name,
                matcher,
                case_insensitive,
            } => {
                let Some(attr) = attributes.iter().find(|a| a.name == *name) else {
                    return false;
                };
                if !matches_attribute_value(&attr.value, matcher, *case_insensitive) {
                    return false;
                }
            }
        }
    }
    true
}

fn matches_attribute_value(
    actual: &str,
    matcher: &AttributeMatcher,
    case_insensitive: bool,
) -> bool {
    let eq = |a: &str, b: &str| {
        if case_insensitive {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    match matcher {
        AttributeMatcher::Exists => true,
        AttributeMatcher::Equals(expected) => eq(actual, expected),
        AttributeMatcher::Includes(expected) => {
            !expected.is_empty()
                && actual
                    .split_ascii_whitespace()
                    .any(|item| eq(item, expected))
        }
        AttributeMatcher::DashMatch(expected) => {
            eq(actual, expected)
                || actual
                    .strip_prefix(expected.as_str())
                    .is_some_and(|rest| rest.starts_with('-'))
                || (case_insensitive
                    && actual.len() > expected.len()
                    && actual.is_char_boundary(expected.len())
                    && actual[..expected.len()].eq_ignore_ascii_case(expected)
                    && actual[expected.len()..].starts_with('-'))
        }
        AttributeMatcher::Prefix(expected) => {
            if expected.is_empty() {
                return false;
            }
            if case_insensitive {
                actual.len() >= expected.len()
                    && actual.is_char_boundary(expected.len())
                    && actual[..expected.len()].eq_ignore_ascii_case(expected)
            } else {
                actual.starts_with(expected.as_str())
            }
        }
        AttributeMatcher::Suffix(expected) => {
            if expected.is_empty() {
                return false;
            }
            if case_insensitive {
                actual
                    .len()
                    .checked_sub(expected.len())
                    .is_some_and(|start| {
                        actual.is_char_boundary(start)
                            && actual[start..].eq_ignore_ascii_case(expected)
                    })
            } else {
                actual.ends_with(expected.as_str())
            }
        }
        AttributeMatcher::Substring(expected) => {
            if expected.is_empty() {
                return false;
            }
            if case_insensitive {
                actual
                    .to_ascii_lowercase()
                    .contains(&expected.to_ascii_lowercase())
            } else {
                actual.contains(expected.as_str())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use librecore_dom::{Attribute, DomTree};

    use super::*;

    #[test]
    fn computes_specificity_correctly() {
        let s = &parse_selector_list("div#main .card[data-x='1'] > span")[0];
        assert_eq!(
            s.specificity(),
            Specificity {
                ids: 1,
                classes: 2,
                types: 2,
            }
        );
        let univ = &parse_selector_list("*")[0];
        assert_eq!(univ.specificity(), Specificity::default());
    }

    #[test]
    fn matches_combinators_and_attribute_selectors() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let body = tree.create_element("body", vec![]).unwrap();
        let div = tree
            .create_element(
                "div",
                vec![
                    Attribute::new("id", "main"),
                    Attribute::new("class", "wrap active"),
                ],
            )
            .unwrap();
        let p = tree
            .create_element(
                "p",
                vec![
                    Attribute::new("lang", "en-US"),
                    Attribute::new("href", "https://example.org/doc"),
                ],
            )
            .unwrap();
        let span = tree
            .create_element("span", vec![Attribute::new("class", "note")])
            .unwrap();
        tree.append_child(doc, body).unwrap();
        tree.append_child(body, div).unwrap();
        tree.append_child(div, p).unwrap();
        tree.append_child(div, span).unwrap();

        for (query, target, expected) in [
            ("body div#main > p", p, true),
            ("body > p", p, false),
            ("p + span.note", span, true),
            ("p ~ span", span, true),
            ("div.active p[lang|='en']", p, true),
            ("p[href^='https://'][href$='.org/doc']", p, true),
            ("p[href*='EXAMPLE' i]", p, true),
            ("p[href*='EXAMPLE']", p, false),
        ] {
            let selector = &parse_selector_list(query)[0];
            assert_eq!(
                matches_selector(&tree, target, selector),
                expected,
                "{query}"
            );
        }
    }
}
