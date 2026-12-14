// SPDX-License-Identifier: GPL-3.0-only
//! Experimental HTML tokenization primitives for LibreCore.
//!
//! This is intentionally a small first milestone, not a standards-complete HTML tokenizer or
//! parser. See the crate documentation and project roadmap before relying on its output.

mod tokenizer;

pub use tokenizer::{tokenize, Attribute, Token};
