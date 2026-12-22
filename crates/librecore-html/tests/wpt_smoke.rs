// SPDX-License-Identifier: GPL-3.0-only
//! Initial, deliberately small WPT-derived smoke integration.
//!
//! Inputs are selected from the tree-construction fixture at:
//! https://github.com/web-platform-tests/wpt/blob/8adb609c3585f9bc439c437d771f60ba8ed5cde7/html/syntax/parsing/resources/tests1.dat
//!
//! This checks tokenizer output, selected DOM relationships, and expected-document
//! comparisons across the selected upstream cases. It is an initial smoke harness, not the complete
//! html5lib/WPT fixture runner.

use librecore_dom::{DomTree, NodeId, NodeKind};
use librecore_html::{parse_document, parse_to_dom_tree, tokenize, DocumentMode, Token};

#[test]
fn wpt_fixture_text_only_input_tokenizes_and_builds_a_valid_document() {
    assert_eq!(
        tokenize("Test"),
        vec![
            Token::Text {
                data: "Test".to_owned()
            },
            Token::Eof
        ]
    );

    let tree = parse_to_dom_tree("Test").expect("WPT fixture input parses");
    tree.validate_invariants()
        .expect("parser output maintains DOM invariants");
    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    assert_eq!(tree.local_name(html), Ok("html"));
    let children = tree.children(html).expect("html element is valid");
    assert_eq!(tree.local_name(children[0]), Ok("head"));
    assert_eq!(tree.local_name(children[1]), Ok("body"));
    let body_children = tree.children(children[1]).expect("body element is valid");
    assert_eq!(body_children.len(), 1);
    assert_eq!(
        tree.node_kind(body_children[0]),
        Ok(&NodeKind::Text {
            data: "Test".to_owned()
        })
    );
}

#[test]
fn wpt_fixture_repeated_paragraph_input_keeps_tokens_in_source_order() {
    assert_eq!(
        tokenize("<p>One<p>Two"),
        vec![
            Token::StartTag {
                name: "p".to_owned(),
                attributes: vec![],
                self_closing: false
            },
            Token::Text {
                data: "One".to_owned()
            },
            Token::StartTag {
                name: "p".to_owned(),
                attributes: vec![],
                self_closing: false
            },
            Token::Text {
                data: "Two".to_owned()
            },
            Token::Eof
        ]
    );

    let tree = parse_to_dom_tree("<p>One<p>Two").expect("WPT fixture input parses");
    tree.validate_invariants()
        .expect("parser output maintains DOM invariants");
    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    let body = tree.children(html).expect("html element is valid")[1];
    let paragraphs = tree.children(body).expect("body element is valid");
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(tree.local_name(paragraphs[0]), Ok("p"));
    assert_eq!(tree.local_name(paragraphs[1]), Ok("p"));
    assert_eq!(tree.text_content(paragraphs[0]), Ok(Some("One".to_owned())));
    assert_eq!(tree.text_content(paragraphs[1]), Ok(Some("Two".to_owned())));
}

#[test]
fn wpt_fixture_line_break_input_emits_void_element_tokens() {
    assert_eq!(
        tokenize("Line1<br>Line2<br>Line3<br>Line4"),
        vec![
            Token::Text {
                data: "Line1".to_owned()
            },
            Token::StartTag {
                name: "br".to_owned(),
                attributes: vec![],
                self_closing: false
            },
            Token::Text {
                data: "Line2".to_owned()
            },
            Token::StartTag {
                name: "br".to_owned(),
                attributes: vec![],
                self_closing: false
            },
            Token::Text {
                data: "Line3".to_owned()
            },
            Token::StartTag {
                name: "br".to_owned(),
                attributes: vec![],
                self_closing: false
            },
            Token::Text {
                data: "Line4".to_owned()
            },
            Token::Eof
        ]
    );

    let tree =
        parse_to_dom_tree("Line1<br>Line2<br>Line3<br>Line4").expect("WPT fixture input parses");
    tree.validate_invariants()
        .expect("parser output maintains DOM invariants");
    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    let body = tree.children(html).expect("html element is valid")[1];
    let children = tree.children(body).expect("body element is valid");
    let expected = [
        NodeKind::Text {
            data: "Line1".to_owned(),
        },
        NodeKind::Element {
            local_name: "br".to_owned(),
            attributes: vec![],
        },
        NodeKind::Text {
            data: "Line2".to_owned(),
        },
        NodeKind::Element {
            local_name: "br".to_owned(),
            attributes: vec![],
        },
        NodeKind::Text {
            data: "Line3".to_owned(),
        },
        NodeKind::Element {
            local_name: "br".to_owned(),
            attributes: vec![],
        },
        NodeKind::Text {
            data: "Line4".to_owned(),
        },
    ];
    assert_eq!(children.len(), expected.len());
    for (actual, expected) in children.iter().zip(expected.iter()) {
        assert_eq!(tree.node_kind(*actual), Ok(expected));
    }
}

#[test]
fn wpt_fixture_doctype_token_is_retained_by_tokenizer() {
    assert_eq!(
        tokenize("<!DOCTYPE html>"),
        vec![
            Token::Doctype {
                name: "html".to_owned(),
                public_id: None,
                system_id: None,
                force_quirks: false,
            },
            Token::Eof
        ]
    );

    let tree =
        parse_to_dom_tree("<!DOCTYPE html><p>document</p>").expect("doctype fixture input parses");
    let children = tree
        .children(tree.document_node())
        .expect("Document is valid");
    assert_eq!(children.len(), 2);
    assert!(matches!(
        tree.node_kind(children[0]),
        Ok(NodeKind::DocumentType { name, .. }) if name == "html"
    ));
    assert_eq!(tree.local_name(children[1]), Ok("html"));
    tree.validate_invariants()
        .expect("doctype appears before the document element");
}

#[test]
fn doctype_identifiers_survive_dom_construction() {
    let tree = parse_to_dom_tree(
        "<!DOCTYPE html PUBLIC \"-//Example//DTD HTML 4.01//EN\" \"https://example.test/html4.dtd\"><p>text</p>",
    )
    .expect("doctype with public and system identifiers parses");
    let document_children = tree
        .children(tree.document_node())
        .expect("Document is valid");

    assert!(matches!(
        tree.node_kind(document_children[0]),
        Ok(NodeKind::DocumentType {
            name,
            public_id: Some(public_id),
            system_id: Some(system_id),
        }) if name == "html"
            && public_id == "-//Example//DTD HTML 4.01//EN"
            && system_id == "https://example.test/html4.dtd"
    ));
    tree.validate_invariants()
        .expect("doctype identifiers do not affect tree invariants");
}

#[test]
fn late_title_and_style_elements_remain_children_of_head() {
    let tree = parse_to_dom_tree(
        "<head></head><title>late title</title><style>body { color: red }</style><p>body text</p>",
    )
    .expect("head-only elements after </head> parse");
    tree.validate_invariants()
        .expect("late head content preserves DOM invariants");

    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    let html_children = tree.children(html).expect("html is valid");
    let head = html_children[0];
    let body = html_children[1];
    let head_children = tree.children(head).expect("head is valid");
    assert_eq!(head_children.len(), 2);
    assert_eq!(tree.local_name(head_children[0]), Ok("title"));
    assert_eq!(
        tree.text_content(head_children[0]),
        Ok(Some("late title".to_owned()))
    );
    assert_eq!(tree.local_name(head_children[1]), Ok("style"));
    assert_eq!(
        tree.text_content(head_children[1]),
        Ok(Some("body { color: red }".to_owned()))
    );

    let body_children = tree.children(body).expect("body is valid");
    assert_eq!(body_children.len(), 1);
    assert_eq!(tree.local_name(body_children[0]), Ok("p"));
    assert_eq!(
        tree.text_content(body_children[0]),
        Ok(Some("body text".to_owned()))
    );
}

#[test]
fn wpt_fixture_parser_output_has_exactly_one_document_element() {
    let tree = parse_to_dom_tree("<html><p>text</p></html>").expect("WPT fixture input parses");
    let document_children = tree
        .children(tree.document_node())
        .expect("Document is valid");
    assert_eq!(document_children.len(), 1);
    assert!(matches!(
        tree.node_kind(document_children[0]),
        Ok(NodeKind::Element { local_name, .. }) if local_name == "html"
    ));
    tree.validate_invariants()
        .expect("parser output maintains DOM invariants");
}

#[test]
fn wpt_fixture_script_and_title_remain_in_head_after_unrelated_end_tag() {
    let input = "<script><div></script></div><title><p></title><p><p>";
    let tree = parse_to_dom_tree(input).expect("WPT fixture input parses");
    tree.validate_invariants()
        .expect("parser output maintains DOM invariants");

    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    let html_children = tree.children(html).expect("html element is valid");
    let head = html_children[0];
    let body = html_children[1];
    let head_children = tree.children(head).expect("head element is valid");
    assert_eq!(head_children.len(), 2);
    assert_eq!(tree.local_name(head_children[0]), Ok("script"));
    assert_eq!(
        tree.text_content(head_children[0]),
        Ok(Some("<div>".to_owned()))
    );
    assert_eq!(tree.local_name(head_children[1]), Ok("title"));
    assert_eq!(
        tree.text_content(head_children[1]),
        Ok(Some("<p>".to_owned()))
    );

    let body_children = tree.children(body).expect("body element is valid");
    assert_eq!(body_children.len(), 2);
    assert_eq!(tree.local_name(body_children[0]), Ok("p"));
    assert_eq!(tree.local_name(body_children[1]), Ok("p"));
}

#[test]
fn wpt_fixture_implicit_table_sections_build_nested_cells() {
    let tree =
        parse_to_dom_tree("<b><table><td><i></table>").expect("WPT malformed table fixture parses");
    tree.validate_invariants()
        .expect("table recovery preserves DOM invariants");

    let document = tree.document_node();
    let html = tree.children(document).expect("Document is valid")[0];
    let body = tree.children(html).expect("html is valid")[1];
    let body_children = tree.children(body).expect("body is valid");
    assert_eq!(body_children.len(), 1);
    assert_eq!(tree.local_name(body_children[0]), Ok("b"));

    let bold_children = tree.children(body_children[0]).expect("b is valid");
    assert_eq!(bold_children.len(), 1);
    assert_eq!(tree.local_name(bold_children[0]), Ok("table"));
    let table_children = tree.children(bold_children[0]).expect("table is valid");
    assert_eq!(tree.local_name(table_children[0]), Ok("tbody"));
    let section_children = tree.children(table_children[0]).expect("tbody is valid");
    assert_eq!(tree.local_name(section_children[0]), Ok("tr"));
    let row_children = tree.children(section_children[0]).expect("tr is valid");
    assert_eq!(tree.local_name(row_children[0]), Ok("td"));
    let cell_children = tree.children(row_children[0]).expect("td is valid");
    assert_eq!(tree.local_name(cell_children[0]), Ok("i"));
}

#[test]
fn wpt_fixture_paragraph_end_tag_after_hr_reconstructs_a_paragraph() {
    let tree = parse_to_dom_tree("<p><hr></p>").expect("WPT paragraph recovery fixture parses");
    tree.validate_invariants()
        .expect("reconstructed paragraph preserves DOM invariants");

    let html = tree
        .children(tree.document_node())
        .expect("Document is valid")[0];
    let body = tree.children(html).expect("html is valid")[1];
    let children = tree.children(body).expect("body is valid");
    assert_eq!(children.len(), 3);
    assert_eq!(tree.local_name(children[0]), Ok("p"));
    assert_eq!(tree.local_name(children[1]), Ok("hr"));
    assert_eq!(tree.local_name(children[2]), Ok("p"));
    assert!(tree
        .children(children[0])
        .expect("first p is valid")
        .is_empty());
    assert!(tree
        .children(children[2])
        .expect("second p is valid")
        .is_empty());
}

#[test]
fn wpt_doctype_without_whitespace_before_name_is_parsed_as_doctype() {
    let parsed =
        parse_document("<!DOCTYPEhtml>Hello").expect("WPT missing-whitespace doctype case parses");
    assert_eq!(parsed.mode, DocumentMode::NoQuirks);
    parsed
        .tree
        .validate_invariants()
        .expect("WPT doctype tree preserves DOM invariants");

    let document_children = parsed
        .tree
        .children(parsed.tree.document_node())
        .expect("document is valid");
    assert!(matches!(
        parsed.tree.node_kind(document_children[0]),
        Ok(NodeKind::DocumentType { name, .. }) if name == "html"
    ));
    let html = document_children[1];
    let body = parsed.tree.children(html).expect("html is valid")[1];
    assert_eq!(parsed.tree.text_content(body), Ok(Some("Hello".to_owned())));
}

#[test]
fn incomplete_tag_tokens_at_eof_do_not_create_or_close_dom_elements() {
    let incomplete_start = parse_to_dom_tree("<p").expect("incomplete start tag parses safely");
    incomplete_start
        .validate_invariants()
        .expect("incomplete start tag leaves a valid document");
    let html = incomplete_start
        .children(incomplete_start.document_node())
        .expect("document is valid")[0];
    let body = incomplete_start.children(html).expect("html is valid")[1];
    assert!(incomplete_start
        .children(body)
        .expect("body is valid")
        .is_empty());

    let incomplete_end = parse_to_dom_tree("<p>content</p title='unfinished")
        .expect("incomplete end tag parses safely");
    incomplete_end
        .validate_invariants()
        .expect("incomplete end tag leaves a valid document");
    let html = incomplete_end
        .children(incomplete_end.document_node())
        .expect("document is valid")[0];
    let body = incomplete_end.children(html).expect("html is valid")[1];
    let paragraphs = incomplete_end.children(body).expect("body is valid");
    assert_eq!(paragraphs.len(), 1);
    assert_eq!(incomplete_end.local_name(paragraphs[0]), Ok("p"));
    assert_eq!(
        incomplete_end.text_content(paragraphs[0]),
        Ok(Some("content".to_owned()))
    );
}

fn read_wpt_tree_cases(source: &str) -> Vec<(String, String)> {
    #[derive(Clone, Copy)]
    enum Section {
        Ignore,
        Data,
        Document,
    }

    let mut cases = Vec::new();
    let mut section = Section::Ignore;
    let mut input: Option<String> = None;
    let mut expected: Option<String> = None;

    let finish_case = |cases: &mut Vec<(String, String)>,
                       input: &mut Option<String>,
                       expected: &mut Option<String>| {
        if let (Some(input), Some(expected)) = (input.take(), expected.take()) {
            cases.push((input, expected));
        }
    };

    for line in source.lines() {
        match line {
            "#data" => {
                finish_case(&mut cases, &mut input, &mut expected);
                input = Some(String::new());
                expected = None;
                section = Section::Data;
            }
            "#document" => {
                expected = Some(String::new());
                section = Section::Document;
            }
            "#errors" | "#new-errors" | "#document-fragment" | "#script-on" | "#script-off" => {
                section = Section::Ignore;
            }
            value => match section {
                Section::Data => {
                    if let Some(input) = input.as_mut() {
                        if !input.is_empty() {
                            input.push('\n');
                        }
                        input.push_str(value);
                    }
                }
                Section::Document => {
                    if value.is_empty() {
                        continue;
                    }
                    let entry = value
                        .strip_prefix("| ")
                        .unwrap_or_else(|| panic!("malformed WPT #document line: {value:?}"));
                    if let Some(expected) = expected.as_mut() {
                        if !expected.is_empty() {
                            expected.push('\n');
                        }
                        expected.push_str(entry);
                    }
                }
                Section::Ignore => {}
            },
        }
    }

    finish_case(&mut cases, &mut input, &mut expected);
    cases
}

fn serialize_document(tree: &DomTree) -> String {
    let mut output = String::new();
    for child in tree
        .children(tree.document_node())
        .expect("Document node is valid")
    {
        serialize_wpt_node(tree, *child, 0, &mut output);
    }
    output
}

fn serialize_wpt_node(tree: &DomTree, id: NodeId, depth: usize, output: &mut String) {
    let indentation = "  ".repeat(depth);
    match tree
        .node_kind(id)
        .expect("WPT fixture node identifier is valid")
    {
        NodeKind::DocumentType {
            name,
            public_id,
            system_id,
        } => {
            if public_id.is_some() || system_id.is_some() {
                output.push_str(&format!(
                    "{indentation}<!DOCTYPE {name} \"{}\" \"{}\">\n",
                    public_id.as_deref().unwrap_or(""),
                    system_id.as_deref().unwrap_or("")
                ));
            } else {
                output.push_str(&format!("{indentation}<!DOCTYPE {name}>\n"));
            }
        }
        NodeKind::Element {
            local_name,
            attributes,
        } => {
            output.push_str(&format!("{indentation}<{local_name}>\n"));
            let mut sorted: Vec<_> = attributes.iter().collect();
            sorted.sort_by(|left, right| left.name.cmp(&right.name));
            for attribute in sorted {
                output.push_str(&format!(
                    "{}{}=\"{}\"\n",
                    "  ".repeat(depth + 1),
                    attribute.name,
                    attribute.value
                ));
            }
            for child in tree.children(id).expect("element children are valid") {
                serialize_wpt_node(tree, *child, depth + 1, output);
            }
        }
        NodeKind::Text { data } => {
            output.push_str(&format!("{indentation}\"{data}\"\n"));
        }
        NodeKind::Comment { data } => {
            output.push_str(&format!("{indentation}<!-- {data} -->\n"));
        }
        NodeKind::DocumentFragment => {
            for child in tree
                .children(id)
                .expect("DocumentFragment children are valid")
            {
                serialize_wpt_node(tree, *child, depth, output);
            }
        }
        NodeKind::Document => {}
    }
}

#[test]
fn pinned_wpt_tree_construction_subset_matches_expected_document_trees() {
    let fixtures = include_str!("fixtures/tree-construction-subset.dat");
    let cases = read_wpt_tree_cases(fixtures);
    assert_eq!(
        cases.len(),
        43,
        "all unique selected upstream cases are discovered"
    );

    for (input, expected) in cases {
        let tree = parse_to_dom_tree(&input)
            .unwrap_or_else(|error| panic!("WPT fixture {input:?} failed to parse: {error}"));
        tree.validate_invariants()
            .unwrap_or_else(|error| panic!("WPT fixture {input:?} broke DOM invariants: {error}"));
        assert_eq!(
            serialize_document(&tree).trim_end_matches('\n'),
            expected,
            "tree mismatch for WPT input {input:?}"
        );
    }
}
