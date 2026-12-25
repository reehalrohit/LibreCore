// SPDX-License-Identifier: GPL-3.0-only
//! Experimental CSS tokenization, parsing, selector matching and cascade primitives for LibreCore.
//!
//! This crate is an early, zero-dependency foundation targeting a documented subset of CSS Syntax
//! Level 3, Selectors Level 4, and CSS Cascading. It is not yet a complete CSS implementation.

pub mod selector;
pub mod style;
pub mod stylesheet;
pub mod tokenizer;

pub use selector::{
    matches_selector, parse_selector_list, AttributeMatcher, Combinator, CompoundSelector,
    Selector, SimpleSelector, Specificity,
};
pub use style::{
    compute_styles, parse_color, parse_length, BoxEdges, Color, ComputedStyle, Display, Length,
    LengthUnit, StyleMap, TextAlign,
};
pub use stylesheet::{parse_inline_style, parse_stylesheet, Declaration, StyleRule, Stylesheet};
pub use tokenizer::{tokenize, CssToken, HashType, NumericValue};
