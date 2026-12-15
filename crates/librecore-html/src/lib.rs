// SPDX-License-Identifier: GPL-3.0-only
//! Experimental HTML tokenization and tree-building primitives for LibreCore.
//!
//! The parser is intentionally a small, non-conforming foundation. It connects the limited
//! tokenizer to the minimal DOM tree model; it is not a WHATWG HTML parser.

mod named_entities;
mod parser;
mod tokenizer;

pub use parser::{
    parse, parse_document, parse_to_dom_tree, parse_tokens, parse_tokens_to_document,
    parse_tokens_to_dom_tree, DocumentMode, ParsedDocument,
};
pub use tokenizer::{tokenize, Attribute, Token};
