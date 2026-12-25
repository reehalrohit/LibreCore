// SPDX-License-Identifier: GPL-3.0-only
//! A deliberately limited token-to-DOM tree builder.

use std::collections::HashSet;

use librecore_dom::{Attribute as DomAttribute, DomError, DomTree, Node, NodeId, NodeKind};

use crate::tokenizer::{tokenize, Token};

/// The document compatibility mode selected from the supported doctype subset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentMode {
    /// Standards mode.
    NoQuirks,
    /// Quirks mode for missing, malformed or legacy doctypes.
    Quirks,
    /// Limited-quirks mode for the supported transitional doctypes.
    LimitedQuirks,
}

/// A parsed DOM tree together with its selected document compatibility mode.
#[derive(Debug)]
pub struct ParsedDocument {
    /// The arena-backed document tree.
    pub tree: DomTree,
    /// The compatibility mode selected by the limited doctype classifier.
    pub mode: DocumentMode,
}

/// Parses an HTML source string into the legacy owned-node representation.
///
/// The arena-backed parser is the single tree builder. This function converts its validated
/// document into an owned snapshot for existing callers that do not use stable node handles.
#[must_use]
pub fn parse(input: &str) -> Node {
    let tree = parse_to_dom_tree(input).expect("HTML source must fit in the DOM arena");
    tree.to_owned_node(tree.document_node())
        .expect("a validated arena tree converts to the owned representation")
}

/// Builds a legacy owned-node snapshot from experimental HTML tokens.
///
/// This compatibility API delegates all token handling and tree construction to the arena parser.
#[must_use]
pub fn parse_tokens(tokens: &[Token]) -> Node {
    let tree = parse_tokens_to_dom_tree(tokens).expect("HTML tokens must fit in the DOM arena");
    tree.to_owned_node(tree.document_node())
        .expect("a validated arena tree converts to the owned representation")
}

/// Parses HTML into the canonical arena-backed DOM tree.
///
/// It returns an error if the DOM arena rejects an operation or exhausts its identifiers.
pub fn parse_to_dom_tree(input: &str) -> Result<DomTree, DomError> {
    parse_document(input).map(|document| document.tree)
}

/// Parses HTML and returns the DOM tree with its selected compatibility mode.
///
/// The classifier covers missing/forced-quirks doctypes, non-HTML names, the legacy quirks
/// public/system identifier list, and limited-quirks rules.
pub fn parse_document(input: &str) -> Result<ParsedDocument, DomError> {
    let tokens = tokenize(input);
    parse_tokens_to_document(&tokens)
}

/// Builds a parsed document and classifies its compatibility mode from an existing token stream.
pub fn parse_tokens_to_document(tokens: &[Token]) -> Result<ParsedDocument, DomError> {
    let mode = determine_document_mode(tokens);
    let tree = parse_tokens_to_dom_tree(tokens)?;
    Ok(ParsedDocument { tree, mode })
}

fn determine_document_mode(tokens: &[Token]) -> DocumentMode {
    let first_significant = tokens.iter().find(|token| match token {
        Token::Comment { .. } => false,
        Token::Text { data } if data.chars().all(is_html_whitespace) => false,
        Token::Eof => false,
        _ => true,
    });

    let Some(Token::Doctype {
        name,
        public_id,
        system_id,
        force_quirks,
    }) = first_significant
    else {
        return DocumentMode::Quirks;
    };

    if *force_quirks || !name.eq_ignore_ascii_case("html") {
        return DocumentMode::Quirks;
    }

    let public_id = public_id.as_deref().unwrap_or_default();
    let system_id = system_id.as_deref();

    // WHATWG HTML Standard: the limited-quirks checks precede the quirks checks.
    const LIMITED_QUIRKS_PREFIXES: &[&str] = &[
        "-//W3C//DTD XHTML 1.0 Frameset//",
        "-//W3C//DTD XHTML 1.0 Transitional//",
    ];
    if LIMITED_QUIRKS_PREFIXES
        .iter()
        .any(|prefix| ascii_starts_with(public_id, prefix))
    {
        return DocumentMode::LimitedQuirks;
    }

    const HTML_401_PREFIXES: &[&str] = &[
        "-//W3C//DTD HTML 4.01 Frameset//",
        "-//W3C//DTD HTML 4.01 Transitional//",
    ];
    if HTML_401_PREFIXES
        .iter()
        .any(|prefix| ascii_starts_with(public_id, prefix))
    {
        return if system_id.is_some_and(|identifier| !identifier.is_empty()) {
            DocumentMode::LimitedQuirks
        } else {
            DocumentMode::Quirks
        };
    }

    const LEGACY_QUIRKS_PUBLIC_IDS: &[&str] = &[
        "-//W3O//DTD W3 HTML Strict 3.0//EN//",
        "-/W3C/DTD HTML 4.0 Transitional/EN",
        "HTML",
    ];
    const QUIRKS_PUBLIC_ID_PREFIXES: &[&str] = &[
        "+//Silmaril//dtd html Pro v0r11 19970101//",
        "-//AS//DTD HTML 3.0 asWedit + extensions//",
        "-//AdvaSoft Ltd//DTD HTML 3.0 asWedit + extensions//",
        "-//IETF//DTD HTML 2.0 Level 1//",
        "-//IETF//DTD HTML 2.0 Level 2//",
        "-//IETF//DTD HTML 2.0 Strict Level 1//",
        "-//IETF//DTD HTML 2.0 Strict Level 2//",
        "-//IETF//DTD HTML 2.0 Strict//",
        "-//IETF//DTD HTML 2.0//",
        "-//IETF//DTD HTML 2.1E//",
        "-//IETF//DTD HTML 3.0//",
        "-//IETF//DTD HTML 3.2 Final//",
        "-//IETF//DTD HTML 3.2//",
        "-//IETF//DTD HTML 3//",
        "-//IETF//DTD HTML Level 0//",
        "-//IETF//DTD HTML Level 1//",
        "-//IETF//DTD HTML Level 2//",
        "-//IETF//DTD HTML Level 3//",
        "-//IETF//DTD HTML Strict Level 0//",
        "-//IETF//DTD HTML Strict Level 1//",
        "-//IETF//DTD HTML Strict Level 2//",
        "-//IETF//DTD HTML Strict Level 3//",
        "-//IETF//DTD HTML Strict//",
        "-//IETF//DTD HTML//",
        "-//Metrius//DTD Metrius Presentational//",
        "-//Microsoft//DTD Internet Explorer 2.0 HTML Strict//",
        "-//Microsoft//DTD Internet Explorer 2.0 HTML//",
        "-//Microsoft//DTD Internet Explorer 2.0 Tables//",
        "-//Microsoft//DTD Internet Explorer 3.0 HTML Strict//",
        "-//Microsoft//DTD Internet Explorer 3.0 HTML//",
        "-//Microsoft//DTD Internet Explorer 3.0 Tables//",
        "-//Netscape Comm. Corp.//DTD HTML//",
        "-//Netscape Comm. Corp.//DTD Strict HTML//",
        "-//O'Reilly and Associates//DTD HTML 2.0//",
        "-//O'Reilly and Associates//DTD HTML Extended 1.0//",
        "-//O'Reilly and Associates//DTD HTML Extended Relaxed 1.0//",
        "-//SQ//DTD HTML 2.0 HoTMetaL + extensions//",
        "-//SoftQuad Software//DTD HoTMetaL PRO 6.0::19990601::extensions to HTML 4.0//",
        "-//SoftQuad//DTD HoTMetaL PRO 4.0::19971010::extensions to HTML 4.0//",
        "-//Spyglass//DTD HTML 2.0 Extended//",
        "-//Sun Microsystems Corp.//DTD HotJava HTML//",
        "-//Sun Microsystems Corp.//DTD HotJava Strict HTML//",
        "-//W3C//DTD HTML 3 1995-03-24//",
        "-//W3C//DTD HTML 3.2 Draft//",
        "-//W3C//DTD HTML 3.2 Final//",
        "-//W3C//DTD HTML 3.2//",
        "-//W3C//DTD HTML 3.2S Draft//",
        "-//W3C//DTD HTML 4.0 Frameset//",
        "-//W3C//DTD HTML 4.0 Transitional//",
        "-//W3C//DTD HTML Experimental 19960712//",
        "-//W3C//DTD HTML Experimental 970421//",
        "-//W3C//DTD W3 HTML//",
        "-//W3O//DTD W3 HTML 3.0//",
        "-//WebTechs//DTD Mozilla HTML 2.0//",
        "-//WebTechs//DTD Mozilla HTML//",
    ];

    let legacy_public_id = LEGACY_QUIRKS_PUBLIC_IDS
        .iter()
        .any(|identifier| public_id.eq_ignore_ascii_case(identifier));
    let legacy_public_prefix = QUIRKS_PUBLIC_ID_PREFIXES
        .iter()
        .any(|prefix| ascii_starts_with(public_id, prefix));
    let legacy_system_id = system_id.is_some_and(|identifier| {
        identifier
            .eq_ignore_ascii_case("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
    });
    let html_401_without_system = system_id.map_or(true, str::is_empty)
        && HTML_401_PREFIXES
            .iter()
            .any(|prefix| ascii_starts_with(public_id, prefix));

    if legacy_public_id || legacy_public_prefix || legacy_system_id || html_401_without_system {
        DocumentMode::Quirks
    } else {
        DocumentMode::NoQuirks
    }
}

fn ascii_starts_with(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// The deliberately supported tree-construction insertion modes.
///
/// The table modes cover basic table sections, rows, cells, captions, column groups and foster
/// parenting. Initial select, template, and frameset modes are implemented; foreign-content and
/// adoption-agency modes remain future work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InsertionMode {
    BeforeHead,
    InHead,
    AfterHead,
    InBody,
    InTable,
    InTableText,
    InTableBody,
    InRow,
    InCell,
    InCaption,
    InColumnGroup,
    InSelect,
    InSelectInTable,
    InTemplate,
    InFrameset,
}

/// Builds an arena-backed DOM tree using a small, explicit insertion-mode state machine.
///
/// The implementation covers the document/head/body modes and a bounded set of table modes.
/// It is standards-oriented scaffolding, not a complete WHATWG tree builder.
pub fn parse_tokens_to_dom_tree(tokens: &[Token]) -> Result<DomTree, DomError> {
    let mut tree = DomTree::new();
    let document = tree.document_node();
    let html = tree.create_element("html", Vec::new())?;
    tree.append_child(document, html)?;

    // The head element is implied up front. The body is inserted when parsing leaves AfterHead.
    let head = tree.create_element("head", Vec::new())?;
    tree.append_child(html, head)?;
    let mut open_elements = vec![html, head];
    let mut body: Option<NodeId> = None;
    let mut mode = InsertionMode::BeforeHead;
    let mut table_text_original_mode = InsertionMode::InTable;
    let mut pending_table_text = String::new();
    let mut index = 0usize;
    let mut document_prefix_children = 0usize;
    let mut seen_html_start_tag = false;
    let mut doctype_inserted = false;
    let mut frameset_seen = false;
    let mut reached_eof = false;

    while index < tokens.len() && !reached_eof {
        let token = &tokens[index];
        let mut reprocess = false;

        match mode {
            InsertionMode::InTemplate => match token {
                Token::StartTag { name, attributes, .. }
                    if matches!(
                        name.as_str(),
                        "caption" | "colgroup" | "tbody" | "thead" | "tfoot"
                    ) =>
                {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = match name.as_str() {
                        "caption" => InsertionMode::InCaption,
                        "colgroup" => InsertionMode::InColumnGroup,
                        _ => InsertionMode::InTableBody,
                    };
                }
                Token::StartTag { name, attributes, .. } if name == "tr" => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InRow;
                }
                Token::StartTag { name, attributes, .. } if matches!(name.as_str(), "td" | "th") => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InCell;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "template" => {
                    let tpl = tree.create_element(name, dom_attributes(attributes))?;
                    open_elements.push(tpl);
                }
                Token::StartTag {
                    name, attributes, ..
                } => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::EndTag { name } if name == "template" => {
                    if open_elements
                        .iter()
                        .any(|node| matches!(tree.local_name(*node), Ok("template")))
                    {
                        close_arena_element("template", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                    }
                }
                Token::EndTag { name } => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                    }
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data } => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Doctype { .. } => {}
                Token::Eof => reached_eof = true,
            },
            InsertionMode::InFrameset => match token {
                Token::Text { data } if data.chars().all(is_html_whitespace) => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "frameset" => {
                    let fs = tree.create_element("frameset", dom_attributes(attributes))?;
                    open_elements.push(fs);
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "frame" => {
                    let frame = tree.create_element("frame", dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, frame)?;
                }
                Token::EndTag { name } if name == "frameset" => {
                    if open_elements
                        .iter()
                        .any(|node| matches!(tree.local_name(*node), Ok("frameset")))
                    {
                        close_arena_element("frameset", &mut tree, document, &mut open_elements)?;
                    }
                }
                Token::Eof => reached_eof = true,
                _ => {}
            },
            InsertionMode::InTableText => match token {
                Token::Text { data } => {
                    pending_table_text.push_str(data);
                }
                _ => {
                    flush_pending_table_text(
                        &mut tree,
                        document,
                        &open_elements,
                        &mut pending_table_text,
                    )?;
                    mode = table_text_original_mode;
                    reprocess = true;
                }
            },
            InsertionMode::InTable => match token {
                Token::StartTag {
                    name, attributes, ..
                } if name == "select" => {
                    let select = tree.create_element(name, dom_attributes(attributes))?;
                    open_elements.push(select);
                    mode = select_insertion_mode(&tree, &open_elements)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "input" && is_hidden_input(attributes) => {
                    let input = tree.create_element(name, dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, input)?;
                }
                Token::Text { data } => {
                    pending_table_text.push_str(data);
                    table_text_original_mode = InsertionMode::InTable;
                    mode = InsertionMode::InTableText;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "caption" => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InCaption;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "colgroup" => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InColumnGroup;
                }
                Token::StartTag {
                    name, attributes, ..
                } if matches!(name.as_str(), "tbody" | "thead" | "tfoot") => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InTableBody;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "col" => {
                    push_table_element(&mut tree, &mut open_elements, "colgroup", &[])?;
                    mode = InsertionMode::InColumnGroup;
                    reprocess = true;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "tr" => {
                    push_table_element(&mut tree, &mut open_elements, "tbody", &[])?;
                    mode = InsertionMode::InTableBody;
                    reprocess = true;
                }
                Token::StartTag {
                    name, attributes, ..
                } if matches!(name.as_str(), "td" | "th") => {
                    push_table_element(&mut tree, &mut open_elements, "tbody", &[])?;
                    push_table_element(&mut tree, &mut open_elements, "tr", &[])?;
                    mode = InsertionMode::InRow;
                    reprocess = true;
                }
                Token::EndTag { name } if name == "table" => {
                    if find_element_in_table_scope(&tree, &open_elements, &["table"])?.is_some() {
                        close_arena_element("table", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                    }
                }
                Token::StartTag { name, .. } if name == "table" => {
                    if find_element_in_table_scope(&tree, &open_elements, &["table"])?.is_some() {
                        close_arena_element("table", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                Token::EndTag { name } if name == "p" => {
                    let paragraph = tree.create_element("p", Vec::new())?;
                    insert_foster_parented_node(&mut tree, document, &open_elements, paragraph)?;
                }
                Token::EndTag { name } if name == "br" => {
                    let line_break = tree.create_element("br", Vec::new())?;
                    insert_foster_parented_node(&mut tree, document, &open_elements, line_break)?;
                }
                Token::EndTag { name } => {
                    // Never allow generic end tags in InTable to cross the table boundary.
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                    }
                }
                Token::Eof => reached_eof = true,
                Token::Doctype { .. } => {}
                Token::StartTag {
                    name, attributes, ..
                } => {
                    insert_fostered_element(
                        &mut tree,
                        document,
                        &mut open_elements,
                        name,
                        attributes,
                    )?;
                    if !is_void_element(name) {
                        mode = InsertionMode::InBody;
                    }
                }
            },
            InsertionMode::InTableBody => match token {
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead"
                    ) =>
                {
                    if find_element_in_table_scope(
                        &tree,
                        &open_elements,
                        &["tbody", "thead", "tfoot"],
                    )?
                    .is_some()
                    {
                        close_current_table_section(&mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTable;
                        reprocess = true;
                    }
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "tr" => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InRow;
                }
                Token::StartTag {
                    name, attributes, ..
                } if matches!(name.as_str(), "td" | "th") => {
                    push_table_element(&mut tree, &mut open_elements, "tr", &[])?;
                    mode = InsertionMode::InRow;
                    reprocess = true;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "input" && is_hidden_input(attributes) => {
                    let input = tree.create_element(name, dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, input)?;
                }
                Token::Text { data } => {
                    pending_table_text.push_str(data);
                    table_text_original_mode = InsertionMode::InTableBody;
                    mode = InsertionMode::InTableText;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Doctype { .. } => {}
                Token::EndTag { name } if matches!(name.as_str(), "tbody" | "thead" | "tfoot") => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTable;
                    }
                }
                Token::EndTag { name } if name == "table" => {
                    if find_element_in_table_scope(
                        &tree,
                        &open_elements,
                        &["tbody", "thead", "tfoot"],
                    )?
                    .is_some()
                    {
                        close_current_table_section(&mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTable;
                        reprocess = true;
                    }
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" | "tr"
                    ) => {}
                Token::Eof => reached_eof = true,
                _ => {
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
            },
            InsertionMode::InRow => match token {
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" | "tr"
                    ) =>
                {
                    if find_element_in_table_scope(&tree, &open_elements, &["tr"])?.is_some() {
                        close_arena_element("tr", &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTableBody;
                        reprocess = true;
                    }
                }
                Token::StartTag {
                    name, attributes, ..
                } if matches!(name.as_str(), "td" | "th") => {
                    push_table_element(&mut tree, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InCell;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "input" && is_hidden_input(attributes) => {
                    let input = tree.create_element(name, dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, input)?;
                }
                Token::Text { data } => {
                    pending_table_text.push_str(data);
                    table_text_original_mode = InsertionMode::InRow;
                    mode = InsertionMode::InTableText;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Doctype { .. } => {}
                Token::EndTag { name } if name == "tr" => {
                    if find_element_in_table_scope(&tree, &open_elements, &["tr"])?.is_some() {
                        close_arena_element("tr", &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTableBody;
                    }
                }
                Token::EndTag { name } if name == "table" => {
                    if find_element_in_table_scope(&tree, &open_elements, &["table"])?.is_some() {
                        close_arena_element("tr", &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTableBody;
                        reprocess = true;
                    }
                }
                Token::EndTag { name } if matches!(name.as_str(), "tbody" | "thead" | "tfoot") => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element("tr", &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InTableBody;
                        reprocess = true;
                    }
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th"
                    ) => {}
                Token::Eof => reached_eof = true,
                _ => {
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
            },
            InsertionMode::InCell => match token {
                Token::StartTag {
                    name, attributes, ..
                } if name == "select" => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                    mode = select_insertion_mode(&tree, &open_elements)?;
                }
                Token::EndTag { name } if matches!(name.as_str(), "td" | "th") => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::InRow;
                    }
                }
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption"
                            | "col"
                            | "colgroup"
                            | "tbody"
                            | "td"
                            | "tfoot"
                            | "th"
                            | "thead"
                            | "tr"
                    ) =>
                {
                    if close_current_cell(&mut tree, document, &mut open_elements)? {
                        mode = InsertionMode::InRow;
                        reprocess = true;
                    }
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "caption"
                            | "col"
                            | "colgroup"
                            | "table"
                            | "tbody"
                            | "tfoot"
                            | "thead"
                            | "tr"
                    ) =>
                {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some()
                        && close_current_cell(&mut tree, document, &mut open_elements)?
                    {
                        mode = InsertionMode::InRow;
                        reprocess = true;
                    }
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "table" => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InTable;
                }
                Token::StartTag {
                    name, attributes, ..
                } => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::EndTag { name } if matches!(name.as_str(), "html" | "body") => {}
                Token::EndTag { name } if name == "p" => {
                    if find_element_in_table_scope(&tree, &open_elements, &["p"])?.is_none() {
                        let paragraph = tree.create_element("p", Vec::new())?;
                        open_elements.push(paragraph);
                    }
                    close_arena_element("p", &mut tree, document, &mut open_elements)?;
                    mode = reset_insertion_mode(&tree, &open_elements)?;
                }
                Token::EndTag { name } if name == "br" => {
                    insert_body_element(&mut tree, document, &mut open_elements, "br", &[])?;
                }
                Token::EndTag { name } => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                    }
                    mode = reset_insertion_mode(&tree, &open_elements)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data } => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Doctype { .. } => {}
                Token::Eof => reached_eof = true,
            },
            InsertionMode::InCaption => match token {
                Token::StartTag {
                    name, attributes, ..
                } if name == "select" => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                    mode = select_insertion_mode(&tree, &open_elements)?;
                }
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption"
                            | "col"
                            | "colgroup"
                            | "tbody"
                            | "td"
                            | "tfoot"
                            | "th"
                            | "thead"
                            | "tr"
                    ) =>
                {
                    close_arena_element("caption", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
                Token::EndTag { name } if name == "caption" => {
                    close_arena_element("caption", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                }
                Token::EndTag { name } if name == "table" => {
                    close_arena_element("caption", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
                Token::StartTag { name, .. } if name == "table" => {
                    close_arena_element("caption", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "tbody" | "td" | "tfoot" | "th" | "thead" | "tr" | "html" | "body"
                    ) => {}
                Token::StartTag {
                    name, attributes, ..
                } => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::EndTag { name } if name == "br" => {
                    insert_body_element(&mut tree, document, &mut open_elements, "br", &[])?;
                }
                Token::EndTag { name } => {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some() {
                        close_arena_element(name, &mut tree, document, &mut open_elements)?;
                    }
                    mode = reset_insertion_mode(&tree, &open_elements)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data } => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Doctype { .. } => {}
                Token::Eof => reached_eof = true,
            },
            InsertionMode::InColumnGroup => match token {
                Token::Text { data } if data.chars().all(is_html_whitespace) => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "col" => {
                    let col = tree.create_element(name, dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, col)?;
                }
                Token::EndTag { name } if name == "colgroup" => {
                    close_arena_element("colgroup", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                }
                Token::EndTag { name } if name == "col" => {}
                Token::EndTag { name } if name == "table" => {
                    close_arena_element("colgroup", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
                Token::EndTag { .. } => {}
                Token::Eof => reached_eof = true,
                _ => {
                    close_arena_element("colgroup", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::InTable;
                    reprocess = true;
                }
            },
            InsertionMode::InSelectInTable => match token {
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption" | "table" | "tbody" | "tfoot" | "thead" | "tr" | "td" | "th"
                    ) =>
                {
                    if find_element_in_select_scope(&tree, &open_elements)? {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "caption" | "table" | "tbody" | "tfoot" | "thead" | "tr" | "td" | "th"
                    ) =>
                {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some()
                        && find_element_in_select_scope(&tree, &open_elements)?
                    {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                _ => {
                    mode = InsertionMode::InSelect;
                    reprocess = true;
                }
            },
            InsertionMode::InSelect => match token {
                Token::StartTag { name, .. }
                    if matches!(
                        name.as_str(),
                        "caption" | "table" | "tbody" | "tfoot" | "thead" | "tr" | "td" | "th"
                    ) && select_has_table_ancestor(&tree, &open_elements)? =>
                {
                    if find_element_in_select_scope(&tree, &open_elements)? {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                Token::EndTag { name }
                    if matches!(
                        name.as_str(),
                        "caption" | "table" | "tbody" | "tfoot" | "thead" | "tr" | "td" | "th"
                    ) && select_has_table_ancestor(&tree, &open_elements)? =>
                {
                    if find_element_in_table_scope(&tree, &open_elements, &[name])?.is_some()
                        && find_element_in_select_scope(&tree, &open_elements)?
                    {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                Token::Text { data } => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Doctype { .. } => {}
                Token::StartTag {
                    name, attributes, ..
                } if name == "option" => {
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "option")
                    }) {
                        close_arena_element("option", &mut tree, document, &mut open_elements)?;
                    }
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "optgroup" => {
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "option")
                    }) {
                        close_arena_element("option", &mut tree, document, &mut open_elements)?;
                    }
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "optgroup")
                    }) {
                        close_arena_element("optgroup", &mut tree, document, &mut open_elements)?;
                    }
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "hr" => {
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if matches!(local_name, "option" | "optgroup"))
                    }) {
                        let current_name = tree
                            .local_name(*open_elements.last().ok_or(DomError::HierarchyRequest)?)?
                            .to_owned();
                        close_arena_element(&current_name, &mut tree, document, &mut open_elements)?;
                    }
                    let horizontal_rule = tree.create_element("hr", dom_attributes(attributes))?;
                    append_arena_node(&mut tree, document, &open_elements, horizontal_rule)?;
                }
                Token::StartTag { name, .. } if name == "select" => {
                    if find_element_in_select_scope(&tree, &open_elements)? {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                    }
                }
                Token::StartTag { name, .. }
                    if matches!(name.as_str(), "input" | "keygen" | "textarea") =>
                {
                    if find_element_in_select_scope(&tree, &open_elements)? {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                        reprocess = true;
                    }
                }
                Token::EndTag { name } if name == "option" => {
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "option")
                    }) {
                        close_arena_element("option", &mut tree, document, &mut open_elements)?;
                    }
                }
                Token::EndTag { name } if name == "optgroup" => {
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "option")
                    }) && open_elements.iter().rev().nth(1).copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "optgroup")
                    }) {
                        close_arena_element("option", &mut tree, document, &mut open_elements)?;
                    }
                    if open_elements.last().copied().is_some_and(|node| {
                        matches!(tree.local_name(node), Ok(local_name) if local_name == "optgroup")
                    }) {
                        close_arena_element("optgroup", &mut tree, document, &mut open_elements)?;
                    }
                }
                Token::EndTag { name } if name == "select" => {
                    if find_element_in_select_scope(&tree, &open_elements)? {
                        close_arena_element("select", &mut tree, document, &mut open_elements)?;
                        mode = reset_insertion_mode(&tree, &open_elements)?;
                    }
                }
                Token::Eof => reached_eof = true,
                Token::StartTag { .. } | Token::EndTag { .. } => {}
            },
            InsertionMode::BeforeHead => match token {
                Token::Doctype {
                    name,
                    public_id,
                    system_id,
                    force_quirks: _,
                } if !doctype_inserted && !seen_html_start_tag => {
                    let doctype = tree.create_document_type(
                        name.clone(),
                        public_id.clone(),
                        system_id.clone(),
                    )?;
                    tree.insert_child(document, document_prefix_children, doctype)?;
                    document_prefix_children += 1;
                    doctype_inserted = true;
                }
                Token::Doctype { .. } => {}
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    if seen_html_start_tag {
                        let before_head = tree.children(html)?.len().saturating_sub(1);
                        tree.insert_child(html, before_head, comment)?;
                    } else {
                        tree.insert_child(document, document_prefix_children, comment)?;
                        document_prefix_children += 1;
                    }
                }
                Token::Text { data } if data.chars().all(is_html_whitespace) => {}
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                    seen_html_start_tag = true;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "head" => {
                    merge_dom_attributes(&mut tree, head, attributes)?;
                    mode = InsertionMode::InHead;
                }
                Token::Eof => {
                    mode = InsertionMode::InHead;
                    reprocess = true;
                }
                _ => {
                    mode = InsertionMode::InHead;
                    reprocess = true;
                }
            },
            InsertionMode::InHead => match token {
                Token::Doctype { .. } => {}
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data }
                    if open_elements
                        .last()
                        .copied()
                        .is_some_and(|current| current != head) =>
                {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Text { data } if data.chars().all(is_html_whitespace) => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::Text { .. } => {
                    close_arena_element("head", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::AfterHead;
                    reprocess = true;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "head" => {
                    merge_dom_attributes(&mut tree, head, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "template" => {
                    let tpl = tree.create_element("template", dom_attributes(attributes))?;
                    open_elements.push(tpl);
                    mode = InsertionMode::InTemplate;
                }
                Token::StartTag {
                    name, attributes, ..
                } if is_head_element(name) => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::StartTag { name, .. } if name == "body" => {
                    close_arena_element("head", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::AfterHead;
                    reprocess = true;
                }
                Token::EndTag { name } if name == "head" => {
                    if open_elements.contains(&head) {
                        close_arena_element("head", &mut tree, document, &mut open_elements)?;
                        mode = InsertionMode::AfterHead;
                    }
                }
                Token::EndTag { name } if matches!(name.as_str(), "html" | "body") => {
                    close_arena_element("head", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::AfterHead;
                    reprocess = true;
                }
                Token::EndTag { name } if is_head_element(name) => {
                    close_arena_element(name, &mut tree, document, &mut open_elements)?;
                    if !open_elements.contains(&head) {
                        mode = InsertionMode::AfterHead;
                    }
                }
                Token::EndTag { .. } => {}
                Token::Eof => {
                    close_arena_element("head", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::AfterHead;
                    reprocess = true;
                }
                _ => {
                    close_arena_element("head", &mut tree, document, &mut open_elements)?;
                    mode = InsertionMode::AfterHead;
                    reprocess = true;
                }
            },
            InsertionMode::AfterHead => match token {
                Token::Doctype { .. } => {}
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data } if data.chars().all(is_html_whitespace) => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                }
                Token::StartTag { name, .. } if name == "head" => {}
                Token::StartTag {
                    name, attributes, ..
                } if is_head_element(name) => {
                    // The "after head" rules temporarily put the existing head element back on
                    // the stack and process head-only tokens there. Void elements are inserted
                    // immediately; other supported head elements stay open while their text is
                    // tokenized, then the temporary head stack entry is removed.
                    open_elements.push(head);
                    insert_body_element(
                        &mut tree,
                        document,
                        &mut open_elements,
                        name,
                        attributes,
                    )?;
                    if is_void_element(name) {
                        open_elements.pop();
                    } else {
                        let head_child = open_elements
                            .last()
                            .copied()
                            .ok_or(DomError::HierarchyRequest)?;
                        tree.append_child(head, head_child)?;
                        open_elements.remove(open_elements.len() - 2);
                        mode = InsertionMode::InHead;
                    }
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "body" => {
                    let body_node = tree.create_element("body", dom_attributes(attributes))?;
                    tree.append_child(html, body_node)?;
                    open_elements = vec![html, body_node];
                    body = Some(body_node);
                    mode = InsertionMode::InBody;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "frameset" => {
                    let fs = tree.create_element("frameset", dom_attributes(attributes))?;
                    open_elements = vec![html, fs];
                    frameset_seen = true;
                    mode = InsertionMode::InFrameset;
                }
                Token::Eof => {
                    ensure_body(&mut tree, html, &mut body, &mut open_elements)?;
                    mode = InsertionMode::InBody;
                    reprocess = true;
                }
                _ => {
                    ensure_body(&mut tree, html, &mut body, &mut open_elements)?;
                    mode = InsertionMode::InBody;
                    reprocess = true;
                }
            },
            InsertionMode::InBody => match token {
                Token::Doctype { .. } | Token::Eof => {
                    reached_eof = matches!(token, Token::Eof);
                }
                Token::StartTag { name, .. } if name == "head" => {}
                Token::StartTag {
                    name, attributes, ..
                } if name == "html" => {
                    merge_dom_attributes(&mut tree, html, attributes)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "body" => {
                    if let Some(body_node) = body {
                        merge_dom_attributes(&mut tree, body_node, attributes)?;
                    }
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "template" => {
                    let tpl = tree.create_element("template", dom_attributes(attributes))?;
                    open_elements.push(tpl);
                    mode = InsertionMode::InTemplate;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "select" => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                    mode = select_insertion_mode(&tree, &open_elements)?;
                }
                Token::StartTag {
                    name, attributes, ..
                } if name == "table" => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                    mode = InsertionMode::InTable;
                }
                Token::StartTag {
                    name, attributes, ..
                } => {
                    insert_body_element(&mut tree, document, &mut open_elements, name, attributes)?;
                }
                Token::EndTag { name } if matches!(name.as_str(), "html" | "body") => {}
                Token::EndTag { name } if name == "p" => {
                    if !find_element_in_button_scope(&tree, &open_elements, "p")? {
                        let paragraph = tree.create_element("p", Vec::new())?;
                        if is_foster_context(&tree, &open_elements) {
                            insert_foster_parented_node(
                                &mut tree,
                                document,
                                &open_elements,
                                paragraph,
                            )?;
                        } else {
                            open_elements.push(paragraph);
                            close_arena_element("p", &mut tree, document, &mut open_elements)?;
                        }
                    } else {
                        close_arena_element("p", &mut tree, document, &mut open_elements)?;
                    }
                    mode = reset_insertion_mode(&tree, &open_elements)?;
                }
                Token::EndTag { name } if name == "br" => {
                    insert_body_element(&mut tree, document, &mut open_elements, "br", &[])?;
                }
                Token::EndTag { name } => {
                    close_arena_element(name, &mut tree, document, &mut open_elements)?;
                    mode = reset_insertion_mode(&tree, &open_elements)?;
                }
                Token::Comment { data } => {
                    let comment = tree.create_comment(data.clone())?;
                    append_arena_node(&mut tree, document, &open_elements, comment)?;
                }
                Token::Text { data } => {
                    append_arena_text(&mut tree, document, &open_elements, data)?;
                }
            },
        }

        if !reprocess && !reached_eof {
            index += 1;
        }
    }

    flush_pending_table_text(&mut tree, document, &open_elements, &mut pending_table_text)?;
    if mode != InsertionMode::InBody {
        if matches!(mode, InsertionMode::BeforeHead | InsertionMode::InHead) {
            close_arena_element("head", &mut tree, document, &mut open_elements)?;
        }
        if body.is_none() && !frameset_seen {
            ensure_body(&mut tree, html, &mut body, &mut open_elements)?;
        }
    }
    finish_arena_open_elements(&mut tree, document, &mut open_elements)?;
    tree.validate_invariants()?;
    Ok(tree)
}

fn reset_insertion_mode(
    tree: &DomTree,
    open_elements: &[NodeId],
) -> Result<InsertionMode, DomError> {
    for (position, node) in open_elements.iter().enumerate().rev() {
        let name = tree.local_name(*node)?;
        if name == "select" {
            return select_insertion_mode(tree, &open_elements[..=position]);
        }
        let mode = match name {
            "td" | "th" => Some(InsertionMode::InCell),
            "tr" => Some(InsertionMode::InRow),
            "tbody" | "thead" | "tfoot" => Some(InsertionMode::InTableBody),
            "caption" => Some(InsertionMode::InCaption),
            "colgroup" => Some(InsertionMode::InColumnGroup),
            // A foster-parented element can remain later in the open-elements stack than its
            // table. While that element is open, tokens continue through InBody.
            "table" => Some(if position + 1 < open_elements.len() {
                InsertionMode::InBody
            } else {
                InsertionMode::InTable
            }),
            "template" => Some(InsertionMode::InTemplate),
            "frameset" => Some(InsertionMode::InFrameset),
            "head" => Some(InsertionMode::InHead),
            "body" | "html" => Some(InsertionMode::InBody),
            _ => None,
        };
        if let Some(mode) = mode {
            return Ok(mode);
        }
    }
    Ok(InsertionMode::InBody)
}

fn push_table_element(
    tree: &mut DomTree,
    open_elements: &mut Vec<NodeId>,
    name: &str,
    attributes: &[crate::tokenizer::Attribute],
) -> Result<NodeId, DomError> {
    let element = tree.create_element(name, dom_attributes(attributes))?;
    open_elements.push(element);
    Ok(element)
}

fn select_has_table_ancestor(tree: &DomTree, open_elements: &[NodeId]) -> Result<bool, DomError> {
    let Some(select_position) = open_elements
        .iter()
        .rposition(|node| matches!(tree.local_name(*node), Ok(name) if name == "select"))
    else {
        return Ok(false);
    };

    for node in open_elements[..select_position].iter().rev() {
        let name = tree.local_name(*node)?;
        if name == "table" {
            return Ok(true);
        }
        if name == "template" {
            break;
        }
    }
    Ok(false)
}

fn select_insertion_mode(
    tree: &DomTree,
    open_elements: &[NodeId],
) -> Result<InsertionMode, DomError> {
    if select_has_table_ancestor(tree, open_elements)? {
        Ok(InsertionMode::InSelectInTable)
    } else {
        Ok(InsertionMode::InSelect)
    }
}

fn find_element_in_select_scope(
    tree: &DomTree,
    open_elements: &[NodeId],
) -> Result<bool, DomError> {
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if name == "select" {
            return Ok(true);
        }
        if matches!(
            name,
            "applet"
                | "caption"
                | "html"
                | "marquee"
                | "object"
                | "table"
                | "td"
                | "th"
                | "template"
        ) {
            return Ok(false);
        }
    }
    Ok(false)
}

fn is_hidden_input(attributes: &[crate::tokenizer::Attribute]) -> bool {
    attributes
        .iter()
        .find(|attribute| attribute.name.eq_ignore_ascii_case("type"))
        .and_then(|attribute| attribute.value.as_deref())
        .is_some_and(|value| value.eq_ignore_ascii_case("hidden"))
}

fn is_foster_context(tree: &DomTree, open_elements: &[NodeId]) -> bool {
    open_elements.last().copied().is_some_and(|node| {
        matches!(
            tree.local_name(node),
            Ok("table" | "tbody" | "tfoot" | "thead" | "tr")
        )
    })
}

fn find_element_in_button_scope(
    tree: &DomTree,
    open_elements: &[NodeId],
    target: &str,
) -> Result<bool, DomError> {
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if name == target {
            return Ok(true);
        }
        if matches!(
            name,
            "applet"
                | "button"
                | "caption"
                | "html"
                | "marquee"
                | "object"
                | "table"
                | "td"
                | "th"
                | "template"
        ) {
            return Ok(false);
        }
    }
    Ok(false)
}

fn find_element_in_table_scope(
    tree: &DomTree,
    open_elements: &[NodeId],
    targets: &[&str],
) -> Result<Option<String>, DomError> {
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if targets.contains(&name) {
            return Ok(Some(name.to_owned()));
        }
        if matches!(name, "html" | "table" | "template") {
            return Ok(None);
        }
    }
    Ok(None)
}

fn close_current_table_section(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    let section = find_element_in_table_scope(tree, open_elements, &["tbody", "thead", "tfoot"])?;
    if let Some(section) = section {
        close_arena_element(&section, tree, document, open_elements)?;
    }
    Ok(())
}

fn close_current_cell(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<bool, DomError> {
    let cell = find_element_in_table_scope(tree, open_elements, &["td", "th"])?;
    if let Some(cell) = cell {
        close_arena_element(&cell, tree, document, open_elements)?;
        return Ok(true);
    }
    Ok(false)
}

fn foster_parent_location(
    tree: &DomTree,
    document: NodeId,
    open_elements: &[NodeId],
) -> Result<(NodeId, Option<usize>), DomError> {
    if let Some(table_position) = open_elements
        .iter()
        .rposition(|node| matches!(tree.local_name(*node), Ok(name) if name == "table"))
    {
        let table = open_elements[table_position];
        if let Some(parent) = tree.parent(table)? {
            let index = tree
                .children(parent)?
                .iter()
                .position(|child| *child == table)
                .ok_or(DomError::NotAChild)?;
            return Ok((parent, Some(index)));
        }
        if let Some(parent) = table_position
            .checked_sub(1)
            .and_then(|position| open_elements.get(position))
        {
            return Ok((*parent, None));
        }
        return Ok((document, None));
    }
    Ok((open_elements.last().copied().unwrap_or(document), None))
}

fn insert_foster_parented_node(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &[NodeId],
    node: NodeId,
) -> Result<(), DomError> {
    let (parent, index) = foster_parent_location(tree, document, open_elements)?;
    if let Some(index) = index {
        tree.insert_child(parent, index, node)
    } else {
        tree.append_child(parent, node)
    }
}

fn flush_pending_table_text(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &[NodeId],
    pending: &mut String,
) -> Result<(), DomError> {
    if pending.is_empty() {
        return Ok(());
    }

    let result = if pending.chars().all(is_html_whitespace) {
        append_arena_text(tree, document, open_elements, pending)
    } else {
        append_fostered_text(tree, document, open_elements, pending)
    };
    pending.clear();
    result
}

fn append_fostered_text(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &[NodeId],
    data: &str,
) -> Result<(), DomError> {
    if data.is_empty() {
        return Ok(());
    }
    let (parent, index) = foster_parent_location(tree, document, open_elements)?;
    let previous_text = match index {
        Some(position) if position > 0 => tree.children(parent)?.get(position - 1).copied(),
        Some(_) => None,
        None => tree.children(parent)?.last().copied(),
    }
    .filter(|node| matches!(tree.node_kind(*node), Ok(NodeKind::Text { .. })));
    if let Some(text) = previous_text {
        return tree.append_character_data(text, data);
    }

    let text = tree.create_text(data.to_owned())?;
    if let Some(index) = index {
        tree.insert_child(parent, index, text)
    } else {
        tree.append_child(parent, text)
    }
}

fn insert_fostered_element(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
    name: &str,
    attributes: &[crate::tokenizer::Attribute],
) -> Result<(), DomError> {
    let element = tree.create_element(name, dom_attributes(attributes))?;
    insert_foster_parented_node(tree, document, open_elements, element)?;
    if !is_void_element(name) {
        open_elements.push(element);
    }
    Ok(())
}

fn is_html_whitespace(character: char) -> bool {
    matches!(character as u32, 0x09 | 0x0a | 0x0c | 0x0d | 0x20)
}

fn is_head_element(name: &str) -> bool {
    matches!(
        name,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "title"
            | "noframes"
            | "style"
            | "script"
            | "template"
    )
}

fn dom_attributes(attributes: &[crate::tokenizer::Attribute]) -> Vec<DomAttribute> {
    let mut seen_names = HashSet::new();
    attributes
        .iter()
        .filter(|attribute| seen_names.insert(attribute.name.clone()))
        .map(|attribute| {
            DomAttribute::new(
                attribute.name.clone(),
                attribute.value.clone().unwrap_or_default(),
            )
        })
        .collect()
}

fn merge_dom_attributes(
    tree: &mut DomTree,
    element: NodeId,
    attributes: &[crate::tokenizer::Attribute],
) -> Result<(), DomError> {
    if attributes.is_empty() {
        return Ok(());
    }
    if attributes.len() > 8 {
        let mut existing: HashSet<String> = tree
            .attributes(element)?
            .iter()
            .map(|attribute| attribute.name.clone())
            .collect();
        for attribute in attributes {
            if existing.insert(attribute.name.clone()) {
                tree.set_attribute(
                    element,
                    attribute.name.clone(),
                    attribute.value.clone().unwrap_or_default(),
                )?;
            }
        }
        return Ok(());
    }
    for attribute in attributes {
        if tree.get_attribute(element, &attribute.name)?.is_none() {
            tree.set_attribute(
                element,
                attribute.name.clone(),
                attribute.value.clone().unwrap_or_default(),
            )?;
        }
    }
    Ok(())
}

fn ensure_body(
    tree: &mut DomTree,
    html: NodeId,
    body: &mut Option<NodeId>,
    open_elements: &mut Vec<NodeId>,
) -> Result<NodeId, DomError> {
    if let Some(body_node) = *body {
        *open_elements = vec![html, body_node];
        return Ok(body_node);
    }

    let body_node = tree.create_element("body", Vec::new())?;
    tree.append_child(html, body_node)?;
    *body = Some(body_node);
    *open_elements = vec![html, body_node];
    Ok(body_node)
}

fn insert_body_element(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
    name: &str,
    attributes: &[crate::tokenizer::Attribute],
) -> Result<(), DomError> {
    if (name == "p" || closes_paragraph(name))
        && find_element_in_button_scope(tree, open_elements, "p")?
    {
        close_arena_element("p", tree, document, open_elements)?;
    }
    if name == "li" {
        close_arena_list_item(tree, document, open_elements)?;
    }
    if matches!(name, "dt" | "dd") {
        close_arena_definition_item(tree, document, open_elements)?;
    }
    if is_heading(name) {
        close_arena_heading(tree, document, open_elements)?;
    }

    // If auto-closing a fostered element exposed a table-foster element on top of the stack,
    // foster-parent the new element instead of pushing it detached (which would attach it inside
    // the table when later closed).
    if is_foster_context(tree, open_elements) {
        return insert_fostered_element(tree, document, open_elements, name, attributes);
    }

    let element = tree.create_element(name, dom_attributes(attributes))?;
    if is_void_element(name) {
        append_arena_node(tree, document, open_elements, element)?;
    } else {
        open_elements.push(element);
    }
    Ok(())
}

fn append_arena_text(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &[NodeId],
    data: &str,
) -> Result<(), DomError> {
    if data.is_empty() {
        return Ok(());
    }
    let parent = open_elements.last().copied().unwrap_or(document);
    let previous_sibling = tree.children(parent)?.last().copied();
    let adjacent_text =
        previous_sibling.filter(|node| matches!(tree.node_kind(*node), Ok(NodeKind::Text { .. })));

    if let Some(text_node) = adjacent_text {
        tree.append_character_data(text_node, data)
    } else {
        let text = tree.create_text(data.to_owned())?;
        append_arena_node(tree, document, open_elements, text)
    }
}

fn append_arena_node(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &[NodeId],
    node: NodeId,
) -> Result<(), DomError> {
    let parent = open_elements.last().copied().unwrap_or(document);
    tree.append_child(parent, node)
}

fn close_arena_element(
    name: &str,
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    let matching_position = open_elements
        .iter()
        .rposition(|node| matches!(tree.local_name(*node), Ok(local_name) if local_name == name));

    let Some(matching_position) = matching_position else {
        // An end tag without a matching open element is ignored in this limited tree builder.
        return Ok(());
    };

    while open_elements.len() > matching_position + 1 {
        let child = open_elements.pop().ok_or(DomError::HierarchyRequest)?;
        let parent = open_elements
            .last()
            .copied()
            .ok_or(DomError::HierarchyRequest)?;
        // A foster-parented node can remain on the open-elements stack while its DOM parent is
        // outside the table. Do not accidentally move it back under a table during stack cleanup.
        if tree.parent(child)?.is_none() {
            tree.append_child(parent, child)?;
        }
    }

    let closed_element = open_elements.pop().ok_or(DomError::HierarchyRequest)?;
    // Foster-parented elements can be open on the stack while already attached elsewhere in the
    // DOM tree. Closing them must not move them underneath the table currently on the stack.
    if tree.parent(closed_element)?.is_none() {
        append_arena_node(tree, document, open_elements, closed_element)?;
    }
    Ok(())
}

fn finish_arena_open_elements(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    while let Some(node) = open_elements.pop() {
        // Foster-parented elements may already be attached before the table while remaining on
        // the open-elements stack. Preserve that DOM parent during end-of-input stack cleanup.
        if tree.parent(node)?.is_none() {
            append_arena_node(tree, document, open_elements, node)?;
        }
    }
    Ok(())
}

fn close_arena_list_item(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    let mut found_item = false;
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if name == "li" {
            found_item = true;
            break;
        }
        if matches!(
            name,
            "applet"
                | "caption"
                | "html"
                | "marquee"
                | "object"
                | "ol"
                | "select"
                | "table"
                | "template"
                | "td"
                | "th"
                | "ul"
        ) {
            break;
        }
    }
    if found_item {
        close_arena_element("li", tree, document, open_elements)?;
    }
    Ok(())
}

fn close_arena_definition_item(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    let mut matching_item = None;
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if matches!(name, "dt" | "dd") {
            matching_item = Some(name.to_owned());
            break;
        }
        if matches!(
            name,
            "address" | "div" | "dl" | "html" | "p" | "table" | "td" | "th"
        ) {
            break;
        }
    }
    if let Some(name) = matching_item {
        close_arena_element(&name, tree, document, open_elements)?;
    }
    Ok(())
}

fn close_arena_heading(
    tree: &mut DomTree,
    document: NodeId,
    open_elements: &mut Vec<NodeId>,
) -> Result<(), DomError> {
    let mut matching_heading = None;
    for node in open_elements.iter().rev() {
        let name = tree.local_name(*node)?;
        if is_heading(name) {
            matching_heading = Some(name.to_owned());
            break;
        }
        if matches!(name, "address" | "div" | "p" | "table" | "td" | "th") {
            break;
        }
    }
    if let Some(name) = matching_heading {
        close_arena_element(&name, tree, document, open_elements)?;
    }
    Ok(())
}

fn is_heading(name: &str) -> bool {
    matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn closes_paragraph(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "center"
            | "details"
            | "dialog"
            | "dir"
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
            | "listing"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "plaintext"
            | "pre"
            | "search"
            | "section"
            | "summary"
            | "table"
            | "ul"
            | "xmp"
    )
}

fn is_void_element(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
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
    use librecore_dom::{DomTree, Node, NodeId, NodeKind};

    use super::{
        parse, parse_document, parse_to_dom_tree, parse_tokens, parse_tokens_to_dom_tree,
        DocumentMode,
    };
    use crate::tokenizer::{tokenize, Token};

    fn element_name(node: &Node) -> Option<&str> {
        match node.kind() {
            NodeKind::Element { local_name, .. } => Some(local_name),
            _ => None,
        }
    }

    fn element_named<'a>(parent: &'a Node, name: &str) -> &'a Node {
        parent
            .children()
            .iter()
            .find(|node| element_name(node) == Some(name))
            .unwrap_or_else(|| panic!("expected child element {name:?}"))
    }

    fn html_element(document: &Node) -> &Node {
        element_named(document, "html")
    }

    fn head_element(document: &Node) -> &Node {
        element_named(html_element(document), "head")
    }

    fn body_element(document: &Node) -> &Node {
        element_named(html_element(document), "body")
    }

    #[test]
    fn classifies_document_mode_for_missing_and_modern_doctypes() {
        assert_eq!(
            parse_document("<p>missing</p>").unwrap().mode,
            DocumentMode::Quirks
        );
        assert_eq!(
            parse_document("<!doctype html><p>modern</p>").unwrap().mode,
            DocumentMode::NoQuirks
        );
        assert_eq!(
            parse_document("<!doctype svg><p>other</p>").unwrap().mode,
            DocumentMode::Quirks
        );
        assert_eq!(
            parse_document("<!doctype html PUBLIC invalid><p>bad</p>")
                .unwrap()
                .mode,
            DocumentMode::Quirks
        );
        assert_eq!(
            parse_document("<!-- leading comment -->\n <!doctype html><p>ok</p>")
                .unwrap()
                .mode,
            DocumentMode::NoQuirks
        );
        assert_eq!(
            parse_document("text<!doctype html><p>late doctype</p>")
                .unwrap()
                .mode,
            DocumentMode::Quirks
        );
    }

    #[test]
    fn classifies_the_full_legacy_quirks_identifier_families() {
        let quirks_public_ids = [
            "-//W3O//DTD W3 HTML Strict 3.0//EN//",
            "-/W3C/DTD HTML 4.0 Transitional/EN",
            "HTML",
            "+//Silmaril//dtd html Pro v0r11 19970101//EN",
            "-//AS//DTD HTML 3.0 asWedit + extensions//EN",
            "-//AdvaSoft Ltd//DTD HTML 3.0 asWedit + extensions//EN",
            "-//IETF//DTD HTML 2.0 Level 1//EN",
            "-//IETF//DTD HTML 2.0 Strict//EN",
            "-//IETF//DTD HTML 3.2 Final//EN",
            "-//IETF//DTD HTML Strict Level 3//EN",
            "-//Metrius//DTD Metrius Presentational//EN",
            "-//Microsoft//DTD Internet Explorer 3.0 HTML//EN",
            "-//Netscape Comm. Corp.//DTD Strict HTML//EN",
            "-//O'Reilly and Associates//DTD HTML Extended Relaxed 1.0//EN",
            "-//SQ//DTD HTML 2.0 HoTMetaL + extensions//EN",
            "-//SoftQuad Software//DTD HoTMetaL PRO 6.0::19990601::extensions to HTML 4.0//EN",
            "-//Spyglass//DTD HTML 2.0 Extended//EN",
            "-//Sun Microsystems Corp.//DTD HotJava Strict HTML//EN",
            "-//W3C//DTD HTML 3.2 Draft//EN",
            "-//W3C//DTD HTML Experimental 970421//EN",
            "-//W3C//DTD W3 HTML//EN",
            "-//W3O//DTD W3 HTML 3.0//EN",
            "-//WebTechs//DTD Mozilla HTML 2.0//EN",
        ];

        for public_id in quirks_public_ids {
            let source = format!("<!doctype html PUBLIC \"{public_id}\"><p>x</p>");
            assert_eq!(
                parse_document(&source).unwrap().mode,
                DocumentMode::Quirks,
                "expected quirks for public identifier {public_id:?}"
            );
        }

        let system_id =
            "<!doctype html SYSTEM \"http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd\">";
        assert_eq!(
            parse_document(system_id).unwrap().mode,
            DocumentMode::Quirks
        );
    }

    #[test]
    fn distinguishes_html_401_empty_system_id_and_legacy_compat() {
        for public_id in [
            "-//W3C//DTD HTML 4.01 Frameset//EN",
            "-//W3C//DTD HTML 4.01 Transitional//EN",
        ] {
            let missing_system = format!("<!doctype html PUBLIC \"{public_id}\">");
            let empty_system = format!("<!doctype html PUBLIC \"{public_id}\" \"\">");
            let present_system = format!("<!doctype html PUBLIC \"{public_id}\" \"legacy.dtd\">");

            assert_eq!(
                parse_document(&missing_system).unwrap().mode,
                DocumentMode::Quirks
            );
            assert_eq!(
                parse_document(&empty_system).unwrap().mode,
                DocumentMode::Quirks
            );
            assert_eq!(
                parse_document(&present_system).unwrap().mode,
                DocumentMode::LimitedQuirks
            );
        }

        assert_eq!(
            parse_document("<!doctype html SYSTEM \"about:legacy-compat\">")
                .unwrap()
                .mode,
            DocumentMode::NoQuirks
        );
        assert_eq!(
            parse_document("<!doctype html SYSTEM \"\">").unwrap().mode,
            DocumentMode::NoQuirks
        );
    }

    #[test]
    fn classifies_supported_legacy_transitional_doctypes() {
        assert_eq!(
            parse_document("<!doctype html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \"http://www.w3.org/TR/html4/loose.dtd\">")
                .unwrap()
                .mode,
            DocumentMode::LimitedQuirks
        );
        assert_eq!(
            parse_document("<!doctype html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\">")
                .unwrap()
                .mode,
            DocumentMode::Quirks
        );
        assert_eq!(
            parse_document("<!doctype html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\">")
                .unwrap()
                .mode,
            DocumentMode::LimitedQuirks
        );
    }

    #[test]
    fn select_option_and_optgroup_elements_close_in_the_right_order() {
        let document = parse(
            "<select><option>one<option>two<optgroup><option>three</optgroup></select><p>end</p>",
        );
        let body = body_element(&document);
        let select = element_named(body, "select");
        let children = select.children();
        assert_eq!(children.len(), 3);
        assert_eq!(element_name(&children[0]), Some("option"));
        assert_eq!(children[0].text_content(), Some("one".to_owned()));
        assert_eq!(element_name(&children[1]), Some("option"));
        assert_eq!(children[1].text_content(), Some("two".to_owned()));
        assert_eq!(element_name(&children[2]), Some("optgroup"));
        let option = element_named(&children[2], "option");
        assert_eq!(option.text_content(), Some("three".to_owned()));
        assert_eq!(
            element_name(body.children().last().expect("trailing p exists")),
            Some("p")
        );
    }

    #[test]
    fn table_row_start_tag_closes_a_select_inside_table_and_is_reprocessed() {
        let document = parse("<table><select><option>choice<tr><td>cell</td></tr></table>");
        let body = body_element(&document);
        assert!(
            body.children()
                .iter()
                .any(|node| element_name(node) == Some("table")),
            "expected table in recovered body: {body:#?}"
        );
        let table = element_named(body, "table");
        let children = table.children();
        assert_eq!(children.len(), 2);
        assert_eq!(element_name(&children[0]), Some("select"));
        assert_eq!(
            element_named(&children[0], "option").text_content(),
            Some("choice".to_owned())
        );
        assert_eq!(element_name(&children[1]), Some("tbody"));
        let cell = element_named(element_named(&children[1], "tr"), "td");
        assert_eq!(cell.text_content(), Some("cell".to_owned()));
    }

    #[test]
    fn table_cell_end_tag_closes_select_and_then_closes_the_cell() {
        let document =
            parse("<table><tr><td><select><option>choice</td><td>second</td></tr></table>");
        let body = body_element(&document);
        assert!(
            body.children()
                .iter()
                .any(|node| element_name(node) == Some("table")),
            "expected table in recovered body: {body:#?}"
        );
        let table = element_named(body, "table");
        let row = element_named(element_named(table, "tbody"), "tr");
        let cells = row.children();
        assert_eq!(cells.len(), 2);
        let select = element_named(&cells[0], "select");
        assert_eq!(
            element_named(select, "option").text_content(),
            Some("choice".to_owned())
        );
        assert_eq!(cells[1].text_content(), Some("second".to_owned()));
    }

    #[test]
    fn hr_in_select_closes_the_option_and_is_inserted_as_a_void_element() {
        let document = parse("<select><optgroup><option>one<hr>after</optgroup></select>");
        let select = element_named(body_element(&document), "select");
        let group = element_named(select, "optgroup");
        let children = group.children();
        assert_eq!(children.len(), 3);
        assert_eq!(element_name(&children[0]), Some("option"));
        assert_eq!(children[0].text_content(), Some("one".to_owned()));
        assert_eq!(element_name(&children[1]), Some("hr"));
        assert!(matches!(
            children[2].kind(),
            NodeKind::Text { data } if data == "after"
        ));
    }

    #[test]
    fn nested_select_start_tag_closes_the_active_select_and_is_ignored() {
        let document = parse("<select><option>one<select>ignored</select><p>after</p>");
        let body = body_element(&document);
        let select = element_named(body, "select");
        assert_eq!(select.children().len(), 1);
        assert_eq!(select.children()[0].text_content(), Some("one".to_owned()));
        assert!(matches!(
            body.children()[1].kind(),
            NodeKind::Text { data } if data == "ignored"
        ));
        assert_eq!(element_name(&body.children()[2]), Some("p"));
    }

    #[test]
    fn input_start_tag_closes_select_and_is_reprocessed_in_body() {
        let document = parse("<select><option>one<input id='after'>tail");
        let body = body_element(&document);
        let select = element_named(body, "select");
        assert_eq!(select.children().len(), 1);
        assert_eq!(select.children()[0].text_content(), Some("one".to_owned()));
        let input = element_named(body, "input");
        assert_eq!(input.get_attribute("id"), Ok(Some("after")));
        assert!(matches!(
            body.children().last().expect("tail text is present").kind(),
            NodeKind::Text { data } if data == "tail"
        ));
    }

    #[test]
    fn select_inside_table_returns_to_table_mode_when_closed() {
        let document = parse("<table><select><option>choose</select><tr><td>row</td></tr></table>");
        let table = element_named(body_element(&document), "table");
        let children = table.children();
        assert_eq!(children.len(), 2);
        assert_eq!(element_name(&children[0]), Some("select"));
        assert_eq!(element_name(&children[1]), Some("tbody"));
        let option = element_named(&children[0], "option");
        assert_eq!(option.text_content(), Some("choose".to_owned()));
        let row = element_named(&children[1], "tr");
        let cell = element_named(row, "td");
        assert_eq!(cell.text_content(), Some("row".to_owned()));
    }

    #[test]
    fn hidden_input_inside_table_is_inserted_in_table_without_foster_parenting() {
        let document =
            parse("<table><input type='hidden' id='marker'><tr><td>cell</td></tr></table>");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 1);
        let table = element_named(body, "table");
        let children = table.children();
        assert_eq!(children.len(), 2);
        assert_eq!(element_name(&children[0]), Some("input"));
        assert_eq!(children[0].get_attribute("type"), Ok(Some("hidden")));
        assert_eq!(children[0].get_attribute("id"), Ok(Some("marker")));
        let cell = element_named(element_named(&children[1], "tr"), "td");
        assert_eq!(cell.text_content(), Some("cell".to_owned()));
    }

    #[test]
    fn table_rows_cells_and_implicit_sections_are_constructed() {
        let document = parse("<table><tr><td>A</td><th>B</th></tr></table>");
        let table = element_named(body_element(&document), "table");
        let tbody = element_named(table, "tbody");
        let row = element_named(tbody, "tr");
        let cells = row.children();
        assert_eq!(cells.len(), 2);
        assert_eq!(element_name(&cells[0]), Some("td"));
        assert_eq!(element_name(&cells[1]), Some("th"));
        assert_eq!(cells[0].text_content(), Some("A".to_owned()));
        assert_eq!(cells[1].text_content(), Some("B".to_owned()));
    }

    #[test]
    fn split_table_character_tokens_are_buffered_before_foster_parenting() {
        let tokens = vec![
            Token::StartTag {
                name: "table".to_owned(),
                attributes: vec![],
                self_closing: false,
            },
            Token::Text {
                data: " \n".to_owned(),
            },
            Token::Text {
                data: "before".to_owned(),
            },
            Token::EndTag {
                name: "table".to_owned(),
            },
            Token::Eof,
        ];
        let document = parse_tokens(&tokens);
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert!(matches!(
            body.children()[0].kind(),
            NodeKind::Text { data } if data == " \nbefore"
        ));
        assert_eq!(element_name(&body.children()[1]), Some("table"));
    }

    #[test]
    fn split_whitespace_table_character_tokens_remain_inside_table() {
        let tokens = vec![
            Token::StartTag {
                name: "table".to_owned(),
                attributes: vec![],
                self_closing: false,
            },
            Token::Text {
                data: " \n".to_owned(),
            },
            Token::Text {
                data: "\t".to_owned(),
            },
            Token::EndTag {
                name: "table".to_owned(),
            },
            Token::Eof,
        ];
        let document = parse_tokens(&tokens);
        let table = element_named(body_element(&document), "table");
        assert_eq!(table.children().len(), 1);
        assert!(matches!(
            table.children()[0].kind(),
            NodeKind::Text { data } if data == " \n\t"
        ));
    }

    #[test]
    fn non_whitespace_table_text_is_foster_parented_before_table() {
        let document = parse("<table>before<tr><td>inside</td></tr>after</table>");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert!(matches!(
            body.children()[0].kind(),
            NodeKind::Text { data } if data == "beforeafter"
        ));
        let table = element_named(body, "table");
        assert!(
            table
                .children()
                .iter()
                .any(|child| element_name(child) == Some("tbody")),
            "unexpected table subtree: {table:#?}"
        );
        let tbody = element_named(table, "tbody");
        let row = element_named(tbody, "tr");
        let cell = element_named(row, "td");
        assert_eq!(cell.text_content(), Some("inside".to_owned()));
    }

    #[test]
    fn closing_a_fostered_element_restores_table_insertion_mode() {
        let document = parse("<table><div>outside</div><tr><td>inside</td></tr></table>");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        let fostered = element_named(body, "div");
        assert_eq!(fostered.text_content(), Some("outside".to_owned()));
        let table = element_named(body, "table");
        assert!(
            table
                .children()
                .iter()
                .any(|child| element_name(child) == Some("tbody")),
            "unexpected fostered recovery table: {table:#?}"
        );
        let tbody = element_named(table, "tbody");
        let row = element_named(tbody, "tr");
        let cell = element_named(row, "td");
        assert_eq!(cell.text_content(), Some("inside".to_owned()));
    }

    #[test]
    fn fostered_elements_remain_outside_the_table_when_closed() {
        let document = parse("<table><div></div><tbody><tr><td>cell</td></tr></tbody></table>");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert_eq!(element_name(&body.children()[0]), Some("div"));
        assert!(body.children()[0].children().is_empty());
        assert_eq!(element_name(&body.children()[1]), Some("table"));
        let table = &body.children()[1];
        let tbody = element_named(table, "tbody");
        let row = element_named(tbody, "tr");
        let cell = element_named(row, "td");
        assert_eq!(cell.text_content(), Some("cell".to_owned()));
    }

    #[test]
    fn a_new_row_start_tag_closes_the_previous_cell_and_row() {
        let document = parse("<table><tbody><tr><td>first<tr><td>second</tbody></table>");
        let table = element_named(body_element(&document), "table");
        let tbody = element_named(table, "tbody");
        let rows = tbody.children();
        assert_eq!(rows.len(), 2);
        let first_cell = element_named(&rows[0], "td");
        let second_cell = element_named(&rows[1], "td");
        assert_eq!(first_cell.text_content(), Some("first".to_owned()));
        assert_eq!(second_cell.text_content(), Some("second".to_owned()));
    }

    #[test]
    fn a_new_table_section_closes_the_previous_section() {
        let document = parse(
            "<table><tbody><tr><td>body</td></tr><tfoot><tr><td>foot</td></tr></tfoot></table>",
        );
        let table = element_named(body_element(&document), "table");
        let sections = table.children();
        assert_eq!(sections.len(), 2);
        assert_eq!(element_name(&sections[0]), Some("tbody"));
        assert_eq!(element_name(&sections[1]), Some("tfoot"));
        assert_eq!(
            element_named(element_named(&sections[0], "tr"), "td").text_content(),
            Some("body".to_owned())
        );
        assert_eq!(
            element_named(element_named(&sections[1], "tr"), "td").text_content(),
            Some("foot".to_owned())
        );
    }

    #[test]
    fn table_structure_tokens_inside_caption_close_and_reprocess_caption() {
        let document = parse("<table><caption>caption<tr><td>cell</td></tr></table>");
        let table = element_named(body_element(&document), "table");
        let children = table.children();
        assert_eq!(children.len(), 2);
        assert_eq!(element_name(&children[0]), Some("caption"));
        assert_eq!(children[0].text_content(), Some("caption".to_owned()));
        assert_eq!(element_name(&children[1]), Some("tbody"));
        let row = element_named(&children[1], "tr");
        let cell = element_named(row, "td");
        assert_eq!(cell.text_content(), Some("cell".to_owned()));
    }

    #[test]
    fn table_caption_column_group_and_columns_keep_their_tree_order() {
        let document = parse(
            "<table><caption>Caption</caption><colgroup><col span='2'></colgroup><tbody><tr><td>x</td></tr></tbody></table>",
        );
        let table = element_named(body_element(&document), "table");
        let children = table.children();
        assert_eq!(children.len(), 3);
        assert_eq!(element_name(&children[0]), Some("caption"));
        assert_eq!(children[0].text_content(), Some("Caption".to_owned()));
        assert_eq!(element_name(&children[1]), Some("colgroup"));
        assert_eq!(element_name(&children[1].children()[0]), Some("col"));
        assert_eq!(
            children[1].children()[0].get_attribute("span"),
            Ok(Some("2"))
        );
        assert_eq!(element_name(&children[2]), Some("tbody"));
    }

    #[test]
    fn caption_with_nested_markup_stays_in_caption_insertion_mode() {
        let document = parse(
            "<table><caption><span>Caption</span></caption><tbody><tr><td>cell</td></tr></tbody></table>",
        );
        let table = element_named(body_element(&document), "table");
        let children = table.children();
        assert_eq!(children.len(), 2);
        let caption = element_named(table, "caption");
        let span = element_named(caption, "span");
        assert_eq!(span.text_content(), Some("Caption".to_owned()));
        assert_eq!(element_name(&children[1]), Some("tbody"));
    }

    #[test]
    fn nested_table_restores_the_outer_cell_insertion_mode() {
        let document = parse(
            "<table><tr><td>before<table><tr><td>inner</td></tr></table>after</td></tr></table>",
        );
        let outer_table = element_named(body_element(&document), "table");
        let outer_row = element_named(element_named(outer_table, "tbody"), "tr");
        let outer_cell = element_named(outer_row, "td");
        let children = outer_cell.children();
        assert_eq!(children.len(), 3);
        assert!(matches!(children[0].kind(), NodeKind::Text { data } if data == "before"));
        assert_eq!(element_name(&children[1]), Some("table"));
        assert!(matches!(children[2].kind(), NodeKind::Text { data } if data == "after"));
        let inner_table = &children[1];
        let inner_cell = element_named(
            element_named(element_named(inner_table, "tbody"), "tr"),
            "td",
        );
        assert_eq!(inner_cell.text_content(), Some("inner".to_owned()));
    }

    #[test]
    fn a_new_table_start_tag_closes_and_reprocesses_the_previous_table() {
        let document =
            parse("<table><tr><td>first</td></tr><table><tr><td>second</td></tr></table>");
        let body = body_element(&document);
        let tables: Vec<_> = body
            .children()
            .iter()
            .filter(|node| matches!(node.kind(), NodeKind::Element { local_name, .. } if local_name == "table"))
            .collect();
        assert_eq!(tables.len(), 2);
        let first_cell =
            element_named(element_named(element_named(tables[0], "tbody"), "tr"), "td");
        let second_cell =
            element_named(element_named(element_named(tables[1], "tbody"), "tr"), "td");
        assert_eq!(first_cell.text_content(), Some("first".to_owned()));
        assert_eq!(second_cell.text_content(), Some("second".to_owned()));
    }

    #[test]
    fn unrelated_end_tags_inside_head_do_not_implicitly_close_head() {
        let document = parse("<script><div></script></div><title><p></title><p><p>");
        let head = head_element(&document);
        let script = element_named(head, "script");
        let title = element_named(head, "title");
        assert_eq!(script.text_content(), Some("<div>".to_owned()));
        assert_eq!(title.text_content(), Some("<p>".to_owned()));

        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert_eq!(element_name(&body.children()[0]), Some("p"));
        assert_eq!(element_name(&body.children()[1]), Some("p"));
    }

    #[test]
    fn fostered_element_owns_following_text_and_descendants_until_closed() {
        let document =
            parse("<table><div>before<span>child</span>after</div><tr><td>cell</td></tr></table>");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        let fostered = element_named(body, "div");
        assert_eq!(fostered.text_content(), Some("beforechildafter".to_owned()));
        let children = fostered.children();
        assert_eq!(children.len(), 3);
        assert!(matches!(children[0].kind(), NodeKind::Text { data } if data == "before"));
        assert_eq!(element_name(&children[1]), Some("span"));
        assert!(matches!(children[2].kind(), NodeKind::Text { data } if data == "after"));
        assert_eq!(element_name(&body.children()[1]), Some("table"));
    }

    #[test]
    fn unclosed_fostered_element_stays_before_table_at_end_of_input() {
        let document = parse("<table><div>unfinished");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert_eq!(element_name(&body.children()[0]), Some("div"));
        assert_eq!(
            body.children()[0].text_content(),
            Some("unfinished".to_owned())
        );
        assert_eq!(element_name(&body.children()[1]), Some("table"));
    }

    #[test]
    fn unmatched_end_tag_cannot_close_an_element_across_a_table_boundary() {
        let document = parse("<div><table><tr><td>inside</div>after</td></tr></table>end</div>");
        let body = body_element(&document);
        let outer_div = element_named(body, "div");
        let table = element_named(outer_div, "table");
        let cell = element_named(element_named(element_named(table, "tbody"), "tr"), "td");
        assert_eq!(cell.text_content(), Some("insideafter".to_owned()));
        assert_eq!(outer_div.text_content(), Some("insideafterend".to_owned()));
        assert_eq!(body.children().len(), 1);
    }

    #[test]
    fn nested_list_items_do_not_close_the_outer_list_item() {
        let document = parse("<ul><li>outer<ul><li>inner</ul>tail</ul>");
        let outer_list = element_named(body_element(&document), "ul");
        let outer_item = element_named(outer_list, "li");
        let inner_list = element_named(outer_item, "ul");
        let inner_item = element_named(inner_list, "li");
        assert_eq!(outer_item.text_content(), Some("outerinnertail".to_owned()));
        assert_eq!(inner_item.text_content(), Some("inner".to_owned()));
    }

    #[test]
    fn starting_a_new_heading_closes_the_previous_heading() {
        let document = parse("<h1>first<h2>second");
        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert_eq!(element_name(&body.children()[0]), Some("h1"));
        assert_eq!(element_name(&body.children()[1]), Some("h2"));
        assert_eq!(body.children()[0].text_content(), Some("first".to_owned()));
        assert_eq!(body.children()[1].text_content(), Some("second".to_owned()));
    }

    #[test]
    fn br_end_tag_is_recovered_as_a_start_tag() {
        let document = parse("before</br>after");
        let children = body_element(&document).children();
        assert_eq!(children.len(), 3);
        assert!(matches!(children[0].kind(), NodeKind::Text { data } if data == "before"));
        assert_eq!(element_name(&children[1]), Some("br"));
        assert!(matches!(children[2].kind(), NodeKind::Text { data } if data == "after"));
    }

    #[test]
    fn unmatched_paragraph_end_tag_reconstructs_an_empty_paragraph() {
        let document = parse("<div></p>");
        let body = body_element(&document);
        let div = element_named(body, "div");
        let paragraph = element_named(div, "p");
        assert!(paragraph.children().is_empty());
    }

    #[test]
    fn unmatched_end_tags_do_not_discard_following_content() {
        let document = parse("<div><span>inside</missing></div></p><p>after</p>");
        let body = body_element(&document);
        let div = element_named(body, "div");
        let span = element_named(div, "span");
        assert_eq!(span.text_content(), Some("inside".to_owned()));
        let paragraphs: Vec<_> = body
            .children()
            .iter()
            .filter(|node| matches!(node.kind(), NodeKind::Element { local_name, .. } if local_name == "p"))
            .collect();
        assert_eq!(paragraphs.len(), 2);
        assert_eq!(paragraphs[1].text_content(), Some("after".to_owned()));
    }

    #[test]
    fn arena_and_owned_parsers_match_on_their_shared_html_subset() {
        let samples = [
            "<!doctype html><html lang='en'><body><!--top--><p id='intro'>Hello <em>world</em>!</p></body></html>",
            "<p>first<div>second</div><p>third</p>",
            "<ul><li>one<li><strong>two</ul>",
            "<dl><dt>term<dd>definition<dt>next</dl>",
            "<input disabled='first' disabled='second'><br/><img src=x />tail",
            "</missing><div><span>recovered",
        ];

        for input in samples {
            let owned = parse(input);
            let arena = parse_to_dom_tree(input).expect("arena parser accepts this HTML subset");
            assert_tree_equivalent(&owned, &arena, arena.document_node());
        }
    }

    #[test]
    fn token_slice_compatibility_adapter_matches_the_canonical_arena_builder() {
        let tokens = tokenize("<section id='docs'>hello <strong>world</strong></section>");
        let owned = parse_tokens(&tokens);
        let arena =
            parse_tokens_to_dom_tree(&tokens).expect("arena parser accepts the token sequence");

        assert_tree_equivalent(&owned, &arena, arena.document_node());
    }

    #[test]
    fn adjacent_character_tokens_are_appended_to_one_text_node() {
        let tokens = [
            Token::Text {
                data: "hello".to_owned(),
            },
            Token::Text {
                data: " ".to_owned(),
            },
            Token::Text {
                data: "world".to_owned(),
            },
            Token::Eof,
        ];

        let tree = parse_tokens_to_dom_tree(&tokens).expect("text tokens build a DOM tree");
        let html = tree
            .children(tree.document_node())
            .expect("document is valid")[0];
        let body = tree.children(html).expect("html is valid")[1];
        let children = tree.children(body).expect("body is valid");

        assert_eq!(children.len(), 1);
        assert_eq!(
            tree.node_kind(children[0]),
            Ok(&NodeKind::Text {
                data: "hello world".to_owned(),
            })
        );
    }

    #[test]
    fn malformed_html_recovery_keeps_arena_invariants_across_regression_corpus() {
        let samples = [
            "</missing><div><span>recovered",
            "<p>one<div>two</div>three",
            "<ul><li>one<li><b>two</ul>tail",
            "<dl><dt>one<dd><i>two<dt>three</dl>",
            "<div><span><em>deep</div><p>after</p>",
            "<p><p><p>repeated",
            "<!--unterminated<div>text",
            "<!DOCTYPE html><html><body><p>explicit roots</body></html>",
            "<html lang='en'><html id='ignored'><main>body</main>",
            "</html></body></head></unknown>",
        ];

        for input in samples {
            let tree = parse_to_dom_tree(input)
                .unwrap_or_else(|error| panic!("parser rejected {input:?}: {error}"));
            tree.validate_invariants()
                .unwrap_or_else(|error| panic!("invalid DOM for {input:?}: {error}"));

            let document_children = tree
                .children(tree.document_node())
                .expect("Document node remains valid");
            let element_children = document_children
                .iter()
                .filter(|child| matches!(tree.node_kind(**child), Ok(NodeKind::Element { .. })))
                .count();
            assert_eq!(
                element_children, 1,
                "one document element must be retained for {input:?}"
            );
            let html = document_children
                .iter()
                .find(|child| matches!(tree.local_name(**child), Ok("html")))
                .expect("html document element is present");
            assert_eq!(tree.local_name(*html), Ok("html"));
        }
    }

    #[test]
    fn arena_parser_builds_nested_elements_with_attributes_and_text() {
        let tree = parse_to_dom_tree("<div id='root'>Hello <span>world</span>!</div>")
            .expect("arena parser builds the document");

        let document = tree.document_node();
        let html = tree.children(document).expect("document is valid")[0];
        let body = tree.children(html).expect("html is valid")[1];
        let roots = tree.children(body).expect("body is valid");
        assert_eq!(roots.len(), 1);
        let root = roots[0];

        assert_eq!(tree.local_name(root), Ok("div"));
        assert_eq!(tree.get_attribute(root, "id"), Ok(Some("root")));
        assert_eq!(tree.text_content(root), Ok(Some("Hello world!".to_owned())));

        let children = tree.children(root).expect("root is valid");
        assert_eq!(children.len(), 3);
        assert_eq!(
            tree.node_kind(children[0]),
            Ok(&NodeKind::Text {
                data: "Hello ".to_owned()
            })
        );
        assert_eq!(tree.local_name(children[1]), Ok("span"));
        assert_eq!(tree.text_content(children[1]), Ok(Some("world".to_owned())));
        assert_eq!(
            tree.node_kind(children[2]),
            Ok(&NodeKind::Text {
                data: "!".to_owned()
            })
        );
    }

    #[test]
    fn arena_parser_applies_list_item_and_ancestor_end_tag_recovery() {
        let tree = parse_to_dom_tree("<ul><li>one<li><strong>two</ul>")
            .expect("arena parser builds the recovered tree");

        let document = tree.document_node();
        let html = tree.children(document).expect("document is valid")[0];
        let body = tree.children(html).expect("html is valid")[1];
        let list = tree.children(body).expect("body is valid")[0];
        assert_eq!(tree.local_name(list), Ok("ul"));

        let items = tree.children(list).expect("list is valid");
        assert_eq!(items.len(), 2);
        assert_eq!(tree.local_name(items[0]), Ok("li"));
        assert_eq!(tree.local_name(items[1]), Ok("li"));
        assert_eq!(tree.text_content(items[0]), Ok(Some("one".to_owned())));
        assert_eq!(tree.text_content(items[1]), Ok(Some("two".to_owned())));
    }

    fn assert_tree_equivalent(owned: &Node, arena: &DomTree, arena_id: NodeId) {
        assert_eq!(
            owned.kind(),
            arena
                .node_kind(arena_id)
                .expect("arena node identifier is valid")
        );

        let owned_children = owned.children();
        let arena_children = arena.children(arena_id).expect("arena node is valid");
        assert_eq!(owned_children.len(), arena_children.len());

        for (owned_child, arena_child) in owned_children.iter().zip(arena_children.iter()) {
            assert_tree_equivalent(owned_child, arena, *arena_child);
        }
    }

    #[test]
    fn builds_nested_elements_and_preserves_text_and_attributes() {
        let document = parse(
            "<!doctype html><html lang='en'><body><p id='intro'>Hello <em>world</em>!</p></body></html>",
        );

        assert_eq!(document.children().len(), 2);
        assert!(matches!(
            document.children()[0].kind(),
            NodeKind::DocumentType { name, .. } if name == "html"
        ));
        let html = html_element(&document);
        let NodeKind::Element { attributes, .. } = html.kind() else {
            panic!("expected html element");
        };
        assert_eq!(attributes[0].name, "lang");
        assert_eq!(attributes[0].value, "en");

        let body = body_element(&document);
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
    fn explicit_document_element_attributes_merge_into_implied_elements() {
        let document = parse(
            "<html lang='en'><head id='metadata'></head><body class='content'><p>ready</p></body></html>",
        );
        let html = html_element(&document);
        let NodeKind::Element { attributes, .. } = html.kind() else {
            panic!("expected html element");
        };
        assert_eq!(attributes[0].name, "lang");
        assert_eq!(attributes[0].value, "en");

        let head = head_element(&document);
        let NodeKind::Element { attributes, .. } = head.kind() else {
            panic!("expected head element");
        };
        assert_eq!(attributes[0].name, "id");
        assert_eq!(attributes[0].value, "metadata");

        let body = body_element(&document);
        let NodeKind::Element { attributes, .. } = body.kind() else {
            panic!("expected body element");
        };
        assert_eq!(attributes[0].name, "class");
        assert_eq!(attributes[0].value, "content");
        assert_eq!(element_name(&body.children()[0]), Some("p"));
    }

    #[test]
    fn explicit_head_content_is_constructed_before_the_body() {
        let document = parse("<title>page</title><p>content</p>");
        let head = head_element(&document);
        let body = body_element(&document);

        assert_eq!(element_name(&head.children()[0]), Some("title"));
        assert_eq!(head.children()[0].text_content(), Some("page".to_owned()));
        assert_eq!(element_name(&body.children()[0]), Some("p"));
        assert_eq!(
            body.children()[0].text_content(),
            Some("content".to_owned())
        );
    }

    #[test]
    fn closing_an_ancestor_closes_its_open_descendants() {
        let document = parse("<div><span>inside</div><p>after</p>");

        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        let div = &body.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "inside".to_owned()
            }
        );
        assert_eq!(element_name(&body.children()[1]), Some("p"));
    }

    #[test]
    fn void_and_self_closing_elements_do_not_remain_on_the_stack() {
        let document = parse("<p>one<br>two<img src=x /></p>");

        let paragraph = &body_element(&document).children()[0];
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

        let body = body_element(&document);
        let div = &body.children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(div.children().len(), 1);
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "inside".to_owned()
            }
        );
        assert_eq!(element_name(&body.children()[1]), Some("p"));
    }

    #[test]
    fn self_closing_flag_does_not_change_void_element_handling() {
        let document = parse("<div><br/><img src='x'/><span>after</span></div>");

        let div = &body_element(&document).children()[0];
        assert_eq!(element_name(div), Some("div"));
        assert_eq!(div.children().len(), 3);
        assert_eq!(element_name(&div.children()[0]), Some("br"));
        assert_eq!(element_name(&div.children()[1]), Some("img"));
        assert_eq!(element_name(&div.children()[2]), Some("span"));
    }

    #[test]
    fn block_start_tags_close_an_open_paragraph() {
        let document = parse("<p>first<div>inside</div><p>second</p>");

        let body = body_element(&document);
        assert_eq!(body.children().len(), 3);
        assert_eq!(element_name(&body.children()[0]), Some("p"));
        assert_eq!(
            body.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "first".to_owned()
            }
        );
        assert_eq!(element_name(&body.children()[1]), Some("div"));
        assert_eq!(element_name(&body.children()[2]), Some("p"));
    }

    #[test]
    fn heading_start_tag_closes_an_open_paragraph() {
        let document = parse("<p>intro<h2>heading</h2>");

        let body = body_element(&document);
        assert_eq!(body.children().len(), 2);
        assert_eq!(element_name(&body.children()[0]), Some("p"));
        assert_eq!(element_name(&body.children()[1]), Some("h2"));
    }

    #[test]
    fn a_new_list_item_closes_the_previous_open_list_item() {
        let document = parse("<ul><li>first<li>second</ul>");

        let list = &body_element(&document).children()[0];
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

        let definition_list = &body_element(&document).children()[0];
        assert_eq!(element_name(definition_list), Some("dl"));
        assert_eq!(definition_list.children().len(), 3);
        assert_eq!(element_name(&definition_list.children()[0]), Some("dt"));
        assert_eq!(element_name(&definition_list.children()[1]), Some("dd"));
        assert_eq!(element_name(&definition_list.children()[2]), Some("dt"));
    }

    #[test]
    fn definition_item_closure_preserves_nested_descendants() {
        let document = parse("<dl><dt><strong>term<dd>definition</dl>");
        let definition_list = &body_element(&document).children()[0];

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
        let list = &body_element(&document).children()[0];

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
        assert!(matches!(
            document.children()[0].kind(),
            NodeKind::Comment { data } if data == "top"
        ));
        let html = html_element(&document);
        let div = &body_element(&document).children()[0];
        assert_eq!(element_name(html), Some("html"));
        assert_eq!(element_name(div), Some("div"));
        assert!(matches!(
            div.children()[0].kind(),
            NodeKind::Comment { data } if data == "nested"
        ));
    }

    #[test]
    fn keeps_the_first_duplicate_attribute() {
        let document = parse("<input disabled='first' disabled='second'>");
        let NodeKind::Element { attributes, .. } = body_element(&document).children()[0].kind()
        else {
            panic!("expected input element");
        };

        assert_eq!(attributes.len(), 1);
        assert_eq!(attributes[0].name, "disabled");
        assert_eq!(attributes[0].value, "first");
    }

    #[test]
    fn ignores_unmatched_end_tags_and_closes_open_elements_at_eof() {
        let document = parse("</missing><div><span>text");
        let div = &body_element(&document).children()[0];

        assert_eq!(element_name(div), Some("div"));
        assert_eq!(element_name(&div.children()[0]), Some("span"));
        assert_eq!(
            div.children()[0].children()[0].kind(),
            &NodeKind::Text {
                data: "text".to_owned()
            }
        );
    }

    #[test]
    fn table_body_and_row_preserve_mode_across_whitespace_and_comments() {
        let doc =
            parse("<table><tbody>\n<!-- c --><tr> <td>a</td>\n<td>b</td></tr></tbody></table>");
        let table = element_named(body_element(&doc), "table");
        assert_eq!(table.children().len(), 1);
        let tbody = element_named(table, "tbody");
        let tr = element_named(tbody, "tr");
        let tds: Vec<_> = tr
            .children()
            .iter()
            .filter(|node| element_name(node) == Some("td"))
            .collect();
        assert_eq!(tds.len(), 2);
        assert_eq!(tds[0].text_content(), Some("a".to_owned()));
        assert_eq!(tds[1].text_content(), Some("b".to_owned()));
    }

    #[test]
    fn foster_parented_void_elements_keep_in_table_mode() {
        let doc = parse("<table><br><tr><td>cell</td></tr></table>");
        let body = body_element(&doc);
        assert_eq!(element_name(&body.children()[0]), Some("br"));
        let table = element_named(body, "table");
        assert_eq!(element_name(&table.children()[0]), Some("tbody"));
    }

    #[test]
    fn auto_closing_a_fostered_paragraph_still_fosters_following_block() {
        let doc = parse("<table><p>a<div>b</div></table>");
        let body = body_element(&doc);
        let table = element_named(body, "table");
        assert!(
            table.children().is_empty(),
            "table must stay empty: {body:#?}"
        );
        assert_eq!(element_name(&body.children()[0]), Some("p"));
        assert_eq!(element_name(&body.children()[1]), Some("div"));
    }

    #[test]
    fn end_tags_cannot_escape_table_caption_or_colgroup_scope() {
        for input in [
            "<div><table></div><tr><td>cell</td></tr></table></div>",
            "<div><table><caption>cap</div><tr><td>cell</td></tr></table></div>",
            "<div><table><colgroup></div><tr><td>cell</td></tr></table></div>",
        ] {
            let doc = parse(input);
            let div = element_named(body_element(&doc), "div");
            assert_eq!(element_name(&div.children()[0]), Some("table"), "{input}");
        }
    }

    #[test]
    fn paragraph_end_tag_respects_button_scope() {
        let doc = parse("<p>a<button>b</p></button>");
        let body = body_element(&doc);
        let p = element_named(body, "p");
        let button = element_named(p, "button");
        assert_eq!(element_name(&button.children()[1]), Some("p"));
    }

    #[test]
    fn late_doctype_and_comments_after_html_do_not_precede_html() {
        let doc = parse("<html><!doctype html><!-- c1 --><!-- c2 --><p>hi</p>");
        assert_eq!(doc.children().len(), 1);
        let html = &doc.children()[0];
        assert_eq!(element_name(html), Some("html"));
        assert!(matches!(html.children()[0].kind(), NodeKind::Comment { data } if data == " c1 "));
        assert!(matches!(html.children()[1].kind(), NodeKind::Comment { data } if data == " c2 "));
    }

    #[test]
    fn extra_head_end_tag_and_duplicate_head_start_tag_are_ignored() {
        let doc = parse_tokens(&[
            Token::EndTag {
                name: "head".to_owned(),
            },
            Token::StartTag {
                name: "title".to_owned(),
                attributes: vec![],
                self_closing: false,
            },
            Token::Text {
                data: "a".to_owned(),
            },
            Token::EndTag {
                name: "head".to_owned(),
            },
            Token::Comment {
                data: "still title".to_owned(),
            },
            Token::Eof,
        ]);
        let head = element_named(&doc.children()[0], "head");
        let title = element_named(head, "title");
        assert_eq!(title.text_content(), Some("a".to_owned()));
        assert!(matches!(
            title.children()[1].kind(),
            NodeKind::Comment { data } if data == "still title"
        ));

        let dup = parse("<body><head id='bad'><title>t</title></head></body>");
        let body = body_element(&dup);
        assert!(body
            .children()
            .iter()
            .all(|node| element_name(node) != Some("head")));
    }

    #[test]
    fn basefont_and_bgsound_are_void_head_elements() {
        let doc = parse("<basefont><bgsound src='a.wav'><meta charset='utf-8'><title>ok</title>");
        let head = element_named(&doc.children()[0], "head");
        assert_eq!(head.children().len(), 4);
        assert!(head.children()[0].children().is_empty());
        assert!(head.children()[1].children().is_empty());
    }

    #[test]
    fn in_select_hr_preserves_attributes() {
        let doc = parse("<select><hr id='sep' class='line'></select>");
        let select = element_named(body_element(&doc), "select");
        let hr = element_named(select, "hr");
        assert_eq!(hr.get_attribute("id"), Ok(Some("sep")));
        assert_eq!(hr.get_attribute("class"), Ok(Some("line")));
    }

    #[test]
    fn template_preserves_nested_and_table_content_inside_head_and_body() {
        let doc = parse(
            "<head><template id='t1'><div><span>inside</span></div></template></head><body><template id='t2'><tr><td>cell</td></tr></template><p>after</p></body>",
        );
        let html = &doc.children()[0];
        let head = element_named(html, "head");
        let t1 = element_named(head, "template");
        assert_eq!(t1.get_attribute("id"), Ok(Some("t1")));
        assert_eq!(
            element_named(element_named(t1, "div"), "span").text_content(),
            Some("inside".to_owned())
        );

        let body = body_element(&doc);
        let t2 = element_named(body, "template");
        assert_eq!(
            element_named(element_named(t2, "tr"), "td").text_content(),
            Some("cell".to_owned())
        );
        assert_eq!(
            element_named(body, "p").text_content(),
            Some("after".to_owned())
        );
    }

    #[test]
    fn frameset_replaces_body_and_contains_frame_elements() {
        let doc = parse(
            "<html><head><title>Frames</title></head><frameset><frame src='a.html'><frame src='b.html'></frameset></html>",
        );
        let html = &doc.children()[0];
        assert!(html
            .children()
            .iter()
            .all(|node| element_name(node) != Some("body")));
        let frameset = element_named(html, "frameset");
        assert_eq!(frameset.children().len(), 2);
        assert_eq!(element_name(&frameset.children()[0]), Some("frame"));
        assert_eq!(
            frameset.children()[1].get_attribute("src"),
            Ok(Some("b.html"))
        );
    }
}
