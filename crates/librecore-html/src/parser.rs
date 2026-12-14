// SPDX-License-Identifier: GPL-3.0-only
//! A deliberately limited token-to-DOM tree builder.

use std::collections::HashSet;

use librecore_dom::{Attribute as DomAttribute, Node, NodeKind};

use crate::tokenizer::{tokenize, Token};

/// Parses an HTML source string into the experimental LibreCore document tree.
///
/// This function combines the limited tokenizer with a basic open-element stack. It supports
/// ordinary nested elements, text, comments, end-tag ancestor recovery, and HTML void elements.
/// It does not implement the WHATWG tree-construction insertion modes, implied elements,
/// foster parenting, adoption-agency algorithm, foreign content, or the full character-reference
/// table. The self-closing flag is ignored for ordinary HTML elements, as required by HTML parsing;
/// only HTML void elements are inserted without remaining open. Foreign-content self-closing
/// behavior is not implemented.
#[must_use]
pub fn parse(input: &str) -> Node {
    let tokens = tokenize(input);
    parse_tokens(&tokens)
}

/// Builds a document tree from tokens produced by the experimental LibreCore tokenizer.
///
/// Processing stops at the first EOF token. A missing EOF token is also accepted, and any
/// remaining open elements are attached to their parents when the token slice ends.
#[must_use]
pub fn parse_tokens(tokens: &[Token]) -> Node {
    let mut document = Node::document();
    let mut open_elements: Vec<Node> = Vec::new();

    for token in tokens {
        match token {
            Token::Doctype { .. } | Token::Eof => {
                if matches!(token, Token::Eof) {
                    break;
                }
            }
            Token::StartTag {
                name,
                attributes,
                self_closing: _,
            } => {
                if closes_paragraph(name) {
                    close_element("p", &mut document, &mut open_elements);
                }
                if name == "li" {
                    close_element("li", &mut document, &mut open_elements);
                }
                if matches!(name.as_str(), "dt" | "dd") {
                    close_open_definition_item(&mut document, &mut open_elements);
                }

                let mut seen_names = HashSet::new();
                let dom_attributes = attributes
                    .iter()
                    .filter(|attribute| seen_names.insert(attribute.name.clone()))
                    .map(|attribute| {
                        DomAttribute::new(
                            attribute.name.clone(),
                            attribute.value.clone().unwrap_or_default(),
                        )
                    })
                    .collect();

                let element = Node::element(name.clone(), dom_attributes);
                if is_void_element(name) {
                    append_node(&mut document, &mut open_elements, element);
                } else {
                    open_elements.push(element);
                }
            }
            Token::EndTag { name } => {
                close_element(name, &mut document, &mut open_elements);
            }
            Token::Comment { data } => {
                append_node(
                    &mut document,
                    &mut open_elements,
                    Node::comment(data.clone()),
                );
            }
            Token::Text { data } => {
                if !data.is_empty() {
                    append_node(&mut document, &mut open_elements, Node::text(data.clone()));
                }
            }
        }
    }

    finish_open_elements(&mut document, &mut open_elements);
    document
}

fn append_node(document: &mut Node, open_elements: &mut [Node], node: Node) {
    if let Some(parent) = open_elements.last_mut() {
        parent
            .append_child(node)
            .expect("open elements are always element nodes");
    } else {
        document
            .append_child(node)
            .expect("the parser document accepts child nodes");
    }
}

fn close_element(name: &str, document: &mut Node, open_elements: &mut Vec<Node>) {
    let matching_position = open_elements.iter().rposition(|node| {
        matches!(
            node.kind(),
            NodeKind::Element { local_name, .. } if local_name == name
        )
    });

    let Some(matching_position) = matching_position else {
        // An end tag without a matching open element is ignored in this limited tree builder.
        return;
    };

    // Close descendants first, attaching each to its still-open parent.
    while open_elements.len() > matching_position + 1 {
        let child = open_elements
            .pop()
            .expect("the stack length was checked before popping");
        open_elements
            .last_mut()
            .expect("the matching ancestor remains on the stack")
            .append_child(child)
            .expect("open elements are always element nodes");
    }

    let closed_element = open_elements
        .pop()
        .expect("the matching element remains on the stack");
    append_node(document, open_elements, closed_element);
}

fn finish_open_elements(document: &mut Node, open_elements: &mut Vec<Node>) {
    while let Some(node) = open_elements.pop() {
        append_node(document, open_elements, node);
    }
}

fn close_open_definition_item(document: &mut Node, open_elements: &mut Vec<Node>) {
    let name = open_elements
        .iter()
        .rev()
        .find_map(|node| match node.kind() {
            NodeKind::Element { local_name, .. } if matches!(local_name.as_str(), "dt" | "dd") => {
                Some(local_name.clone())
            }
            _ => None,
        });

    if let Some(name) = name {
        close_element(&name, document, open_elements);
    }
}

fn closes_paragraph(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "pre"
            | "search"
            | "section"
            | "table"
            | "ul"
    )
}

fn is_void_element(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

#[cfg(test)]
mod tests {
    use librecore_dom::{Node, NodeKind};

    use super::parse;

    fn element_name(node: &Node) -> Option<&str> {
        match node.kind() {
            NodeKind::Element { local_name, .. } => Some(local_name),
            _ => None,
        }
    }

    #[test]
    fn builds_nested_elements_and_preserves_text_and_attributes() {
        let document = parse(
            "<!doctype html><html lang='en'><body><p id='intro'>Hello <em>world</em>!</p></body></html>",
        );

        assert_eq!(document.children().len(), 1);
        let html = &document.children()[0];
        assert_eq!(element_name(html), Some("html"));

        let NodeKind::Element { attributes, .. } = html.kind() else {
            panic!("expected html element");
        };
        assert_eq!(attributes[0].name, "lang");
        assert_eq!(attributes[0].value, "en");

        let body = &html.children()[0];
        assert_eq!(element_name(body), Some("body"));
        let paragraph = &body.children()[0];
        assert_eq!(element_name(paragraph), Some("p"));
        assert_eq!(paragraph.children().len(), 3);
        assert_eq!(
            paragraph.children()[0].kind(),
            &NodeKind::Text {
                data: "Hello ".to_owned()
            }
        );
        assert_eq!(element_name(&paragraph.children()[1]), Some("em"));
        assert_eq!(
            paragraph.children()[2].kind(),
            &NodeKind::Text {
                data: "!".to_owned()
            }
        );
    }

    #[test]
    fn closing_an_ancestor_closes_its_open_descendants() {
        let document = parse("<div><span>inside</div><p>after</p>");

        assert_eq!(document.children().len(), 2);
        let div = &document.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "inside".to_owned()
            }
        );
        assert_eq!(element_name(&document.children()[1]), Some("p"));
    }

    #[test]
    fn void_and_self_closing_elements_do_not_remain_on_the_stack() {
        let document = parse("<p>one<br>two<img src=x /></p>");

        let paragraph = &document.children()[0];
        assert_eq!(element_name(paragraph), Some("p"));
        assert_eq!(paragraph.children().len(), 4);
        assert_eq!(element_name(&paragraph.children()[1]), Some("br"));
        assert!(paragraph.children()[1].children().is_empty());
        assert_eq!(
            paragraph.children()[2].kind(),
            &NodeKind::Text {
                data: "two".to_owned()
            }
        );
        assert_eq!(element_name(&paragraph.children()[3]), Some("img"));
    }

    #[test]
    fn ignores_self_closing_syntax_on_non_void_html_elements() {
        let document = parse("<div/><span>inside</span></div><p>after</p>");

        assert_eq!(document.children().len(), 2);
        let div = &document.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(div.children().len(), 1);
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "inside".to_owned()
            }
        );
        assert_eq!(element_name(&document.children()[1]), Some("p"));
    }

    #[test]
    fn self_closing_flag_does_not_change_void_element_handling() {
        let document = parse("<div><br/><img src='x'/><span>after</span></div>");

        let div = &document.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(div.children().len(), 3);
        assert_eq!(element_name(&div.children()[0]), Some("br"));
        assert_eq!(element_name(&div.children()[1]), Some("img"));
        assert_eq!(element_name(&div.children()[2]), Some("span"));
    }

    #[test]
    fn block_start_tags_close_an_open_paragraph() {
        let document = parse("<p>first<div>inside</div><p>second</p>");

        assert_eq!(document.children().len(), 3);
        assert_eq!(element_name(&document.children()[0]), Some("p"));
        assert_eq!(
            document.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "first".to_owned()
            }
        );
        assert_eq!(element_name(&document.children()[1]), Some("div"));
        assert_eq!(element_name(&document.children()[2]), Some("p"));
    }

    #[test]
    fn heading_start_tag_closes_an_open_paragraph() {
        let document = parse("<p>intro<h2>heading</h2>");

        assert_eq!(document.children().len(), 2);
        assert_eq!(element_name(&document.children()[0]), Some("p"));
        assert_eq!(element_name(&document.children()[1]), Some("h2"));
    }

    #[test]
    fn a_new_list_item_closes_the_previous_open_list_item() {
        let document = parse("<ul><li>first<li>second</ul>");

        assert_eq!(document.children().len(), 1);
        let list = &document.children()[0];
        assert_eq!(element_name(list), Some("ul"));
        assert_eq!(list.children().len(), 2);
        assert_eq!(element_name(&list.children()[0]), Some("li"));
        assert_eq!(element_name(&list.children()[1]), Some("li"));
        assert_eq!(
            list.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "first".to_owned()
            }
        );
        assert_eq!(
            list.children()[1].children()[0].kind(),
            &NodeKind::Text {
                data: "second".to_owned()
            }
        );
    }

    #[test]
    fn new_definition_terms_and_descriptions_close_the_previous_item() {
        let document = parse("<dl><dt>term<dd>definition<dt>next</dl>");

        assert_eq!(document.children().len(), 1);
        let definition_list = &document.children()[0];
        assert_eq!(element_name(definition_list), Some("dl"));
        assert_eq!(definition_list.children().len(), 3);
        assert_eq!(element_name(&definition_list.children()[0]), Some("dt"));
        assert_eq!(element_name(&definition_list.children()[1]), Some("dd"));
        assert_eq!(element_name(&definition_list.children()[2]), Some("dt"));
    }

    #[test]
    fn definition_item_closure_preserves_nested_descendants() {
        let document = parse("<dl><dt><strong>term<dd>definition</dl>");
        let definition_list = &document.children()[0];

        assert_eq!(definition_list.children().len(), 2);
        assert_eq!(element_name(&definition_list.children()[0]), Some("dt"));
        assert_eq!(
            element_name(&definition_list.children()[0].children()[0]),
            Some("strong")
        );
        assert_eq!(element_name(&definition_list.children()[1]), Some("dd"));
    }

    #[test]
    fn list_item_closure_does_not_close_an_unrelated_element() {
        let document = parse("<ul><li><strong>first<li>second</ul>");
        let list = &document.children()[0];

        assert_eq!(list.children().len(), 2);
        assert_eq!(
            element_name(&list.children()[0].children()[0]),
            Some("strong")
        );
        assert_eq!(element_name(&list.children()[1]), Some("li"));
    }

    #[test]
    fn retains_comments_and_ignores_doctype_in_the_minimal_dom() {
        let document = parse("<!--top--><div><!--nested-->text</div>");

        assert_eq!(document.children().len(), 2);
        assert_eq!(
            document.children()[0].kind(),
            &NodeKind::Comment {
                data: "top".to_owned()
            }
        );
        let div = &document.children()[1];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(
            div.children()[0].kind(),
            &NodeKind::Comment {
                data: "nested".to_owned()
            }
        );
    }

    #[test]
    fn keeps_the_first_duplicate_attribute() {
        let document = parse("<input disabled='first' disabled='second'>");
        let NodeKind::Element { attributes, .. } = document.children()[0].kind() else {
            panic!("expected input element");
        };

        assert_eq!(attributes.len(), 1);
        assert_eq!(attributes[0].name, "disabled");
        assert_eq!(attributes[0].value, "first");
    }

    #[test]
    fn ignores_unmatched_end_tags_and_closes_open_elements_at_eof() {
        let document = parse("</missing><div><span>text");

        assert_eq!(document.children().len(), 1);
        let div = &document.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "text".to_owned()
            }
        );
    }
}
