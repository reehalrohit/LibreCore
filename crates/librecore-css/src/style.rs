// SPDX-License-Identifier: GPL-3.0-only
//! CSS cascade, inheritance, value parsing, and computed style resolution.

use std::collections::HashMap;

use librecore_dom::{DomTree, NodeId, NodeKind};

use crate::selector::{matches_selector, Specificity};
use crate::stylesheet::{parse_inline_style, Declaration, Stylesheet};

/// Mapping from DOM element `NodeId` to its resolved `ComputedStyle`.
pub type StyleMap = HashMap<NodeId, ComputedStyle>;

/// Supported CSS `display` values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Display {
    Block,
    Inline,
    None,
}

/// Supported CSS `text-align` values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// An sRGB color with 8-bit channels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
}

/// Supported CSS length units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LengthUnit {
    Px,
    Em,
    Rem,
    Percent,
}

/// A CSS length value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f64,
    pub unit: LengthUnit,
}

impl Length {
    pub const ZERO: Self = Self {
        value: 0.0,
        unit: LengthUnit::Px,
    };

    /// Resolves this length to pixels using the provided reference values.
    #[must_use]
    pub fn to_px(self, containing_px: f64, font_size_px: f64, root_font_size_px: f64) -> f64 {
        match self.unit {
            LengthUnit::Px => self.value,
            LengthUnit::Em => self.value * font_size_px,
            LengthUnit::Rem => self.value * root_font_size_px,
            LengthUnit::Percent => self.value * containing_px / 100.0,
        }
    }
}

/// Four-sided box edges (`margin`, `padding`, `border-width`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxEdges {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

impl Default for BoxEdges {
    fn default() -> Self {
        Self {
            top: Length::ZERO,
            right: Length::ZERO,
            bottom: Length::ZERO,
            left: Length::ZERO,
        }
    }
}

/// Resolved computed style for a DOM element.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputedStyle {
    pub display: Display,
    pub color: Color,
    pub background_color: Color,
    pub font_size_px: f64,
    pub font_weight: u16,
    pub text_align: TextAlign,
    pub width: Option<Length>,
    pub height: Option<Length>,
    pub margin: BoxEdges,
    pub padding: BoxEdges,
    pub border_width: BoxEdges,
    pub border_color: Color,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            color: Color::BLACK,
            background_color: Color::TRANSPARENT,
            font_size_px: 16.0,
            font_weight: 400,
            text_align: TextAlign::Left,
            width: None,
            height: None,
            margin: BoxEdges::default(),
            padding: BoxEdges::default(),
            border_width: BoxEdges::default(),
            border_color: Color::BLACK,
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct CascadeKey {
    /// Non-important author (0), non-important inline (1), important author (2), important inline (3).
    rank: u8,
    specificity: Specificity,
    order: usize,
}

/// Computes cascaded and inherited styles for every element in `tree`.
#[must_use]
pub fn compute_styles(tree: &DomTree, stylesheets: &[Stylesheet]) -> StyleMap {
    let mut map = StyleMap::new();
    let root = tree.document_node();
    let mut stack: Vec<(NodeId, Option<ComputedStyle>)> = vec![(root, None)];

    while let Some((node, parent_style)) = stack.pop() {
        let next_parent_style = match tree.node_kind(node) {
            Ok(NodeKind::Element {
                local_name,
                attributes,
            }) => {
                let style = resolve_element_style(
                    tree,
                    node,
                    local_name,
                    attributes,
                    stylesheets,
                    parent_style.as_ref(),
                );
                map.insert(node, style.clone());
                Some(style)
            }
            Ok(NodeKind::Document | NodeKind::DocumentFragment) => parent_style,
            _ => continue,
        };

        if let Ok(children) = tree.children(node) {
            for child in children.iter().rev().copied() {
                stack.push((child, next_parent_style.clone()));
            }
        }
    }

    map
}

fn default_display_for_tag(tag: &str) -> Display {
    match tag {
        "head" | "meta" | "link" | "title" | "style" | "script" | "template" | "base"
        | "basefont" | "bgsound" | "param" | "source" | "track" => Display::None,
        "html" | "body" | "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section"
        | "article" | "aside" | "header" | "footer" | "main" | "nav" | "ul" | "ol" | "li"
        | "dl" | "dt" | "dd" | "blockquote" | "pre" | "form" | "fieldset" | "figure"
        | "figcaption" | "hr" | "table" | "thead" | "tbody" | "tfoot" | "tr" | "caption"
        | "address" => Display::Block,
        _ => Display::Inline,
    }
}

fn resolve_element_style(
    tree: &DomTree,
    node: NodeId,
    local_name: &str,
    attributes: &[librecore_dom::Attribute],
    stylesheets: &[Stylesheet],
    parent: Option<&ComputedStyle>,
) -> ComputedStyle {
    let mut style = ComputedStyle {
        display: default_display_for_tag(local_name),
        ..ComputedStyle::default()
    };

    // Inherit inheritable properties from parent element.
    if let Some(parent_style) = parent {
        style.color = parent_style.color;
        style.font_size_px = parent_style.font_size_px;
        style.font_weight = parent_style.font_weight;
        style.text_align = parent_style.text_align;
    }

    // Minimal user-agent defaults for headings/strong.
    match local_name {
        "h1" => {
            style.font_size_px = 32.0;
            style.font_weight = 700;
        }
        "h2" => {
            style.font_size_px = 24.0;
            style.font_weight = 700;
        }
        "h3" => {
            style.font_size_px = 18.72;
            style.font_weight = 700;
        }
        "strong" | "b" => style.font_weight = 700,
        _ => {}
    }

    // Collect winning declarations per property by CascadeKey.
    let mut winning: HashMap<String, (CascadeKey, String)> = HashMap::new();
    let mut order = 0usize;

    for sheet in stylesheets {
        for rule in &sheet.rules {
            let mut best_spec: Option<Specificity> = None;
            for selector in &rule.selectors {
                if matches_selector(tree, node, selector) {
                    let spec = selector.specificity();
                    best_spec = Some(best_spec.map_or(spec, |cur| cur.max(spec)));
                }
            }
            if let Some(specificity) = best_spec {
                for decl in &rule.declarations {
                    let key = CascadeKey {
                        rank: if decl.important { 2 } else { 0 },
                        specificity,
                        order,
                    };
                    order += 1;
                    insert_winning(&mut winning, decl, key);
                }
            }
        }
    }

    if let Some(inline_attr) = attributes.iter().find(|a| a.name == "style") {
        for decl in parse_inline_style(&inline_attr.value) {
            let key = CascadeKey {
                rank: if decl.important { 3 } else { 1 },
                specificity: Specificity::default(),
                order,
            };
            order += 1;
            insert_winning(&mut winning, &decl, key);
        }
    }

    let parent_font_size = parent.map_or(16.0, |p| p.font_size_px);
    if let Some((_, val)) = winning.get("font-size") {
        if let Some(len) = parse_length(val) {
            style.font_size_px = len.to_px(parent_font_size, parent_font_size, 16.0).max(0.0);
        }
    }

    // Sort by cascade order so shorthand/longhand resolution respects precedence.
    let mut ordered: Vec<(String, CascadeKey, String)> = winning
        .into_iter()
        .map(|(prop, (key, val))| (prop, key, val))
        .collect();
    ordered.sort_by_key(|(_, key, _)| *key);

    for (prop, _, val) in ordered {
        apply_declaration(&mut style, &prop, &val);
    }

    style
}

fn insert_winning(
    winning: &mut HashMap<String, (CascadeKey, String)>,
    decl: &Declaration,
    key: CascadeKey,
) {
    let should_replace = winning
        .get(&decl.property)
        .map_or(true, |(existing, _)| key >= *existing);
    if should_replace {
        winning.insert(decl.property.clone(), (key, decl.value.clone()));
    }
}

fn apply_declaration(style: &mut ComputedStyle, property: &str, value: &str) {
    let v = value.trim();
    match property {
        "display" => {
            style.display = match v.to_ascii_lowercase().as_str() {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "none" => Display::None,
                _ => style.display,
            };
        }
        "color" => {
            if let Some(color) = parse_color(v) {
                style.color = color;
            }
        }
        "background-color" | "background" => {
            if let Some(color) = parse_color(v) {
                style.background_color = color;
            }
        }
        "font-weight" => match v.to_ascii_lowercase().as_str() {
            "normal" => style.font_weight = 400,
            "bold" => style.font_weight = 700,
            other => {
                if let Ok(weight) = other.parse::<u16>() {
                    style.font_weight = weight.clamp(100, 900);
                }
            }
        },
        "text-align" => {
            style.text_align = match v.to_ascii_lowercase().as_str() {
                "left" => TextAlign::Left,
                "center" => TextAlign::Center,
                "right" => TextAlign::Right,
                _ => style.text_align,
            };
        }
        "width" => {
            style.width = if v.eq_ignore_ascii_case("auto") {
                None
            } else {
                parse_length(v).or(style.width)
            };
        }
        "height" => {
            style.height = if v.eq_ignore_ascii_case("auto") {
                None
            } else {
                parse_length(v).or(style.height)
            };
        }
        "margin" => {
            if let Some(edges) = parse_box_edges(v) {
                style.margin = edges;
            }
        }
        "margin-top" => {
            if let Some(len) = parse_length(v) {
                style.margin.top = len;
            }
        }
        "margin-right" => {
            if let Some(len) = parse_length(v) {
                style.margin.right = len;
            }
        }
        "margin-bottom" => {
            if let Some(len) = parse_length(v) {
                style.margin.bottom = len;
            }
        }
        "margin-left" => {
            if let Some(len) = parse_length(v) {
                style.margin.left = len;
            }
        }
        "padding" => {
            if let Some(edges) = parse_box_edges(v) {
                style.padding = edges;
            }
        }
        "padding-top" => {
            if let Some(len) = parse_length(v) {
                style.padding.top = len;
            }
        }
        "padding-right" => {
            if let Some(len) = parse_length(v) {
                style.padding.right = len;
            }
        }
        "padding-bottom" => {
            if let Some(len) = parse_length(v) {
                style.padding.bottom = len;
            }
        }
        "padding-left" => {
            if let Some(len) = parse_length(v) {
                style.padding.left = len;
            }
        }
        "border-width" => {
            if let Some(edges) = parse_box_edges(v) {
                style.border_width = edges;
            }
        }
        "border-top-width" => {
            if let Some(len) = parse_length(v) {
                style.border_width.top = len;
            }
        }
        "border-right-width" => {
            if let Some(len) = parse_length(v) {
                style.border_width.right = len;
            }
        }
        "border-bottom-width" => {
            if let Some(len) = parse_length(v) {
                style.border_width.bottom = len;
            }
        }
        "border-left-width" => {
            if let Some(len) = parse_length(v) {
                style.border_width.left = len;
            }
        }
        "border-color" => {
            if let Some(color) = parse_color(v) {
                style.border_color = color;
            }
        }
        "border" => {
            for part in v.split_ascii_whitespace() {
                if let Some(len) = parse_length(part) {
                    style.border_width = BoxEdges {
                        top: len,
                        right: len,
                        bottom: len,
                        left: len,
                    };
                } else if let Some(color) = parse_color(part) {
                    style.border_color = color;
                }
            }
        }
        _ => {}
    }
}

fn parse_box_edges(value: &str) -> Option<BoxEdges> {
    let parts: Vec<Length> = value
        .split_ascii_whitespace()
        .filter_map(parse_length)
        .collect();
    match parts.as_slice() {
        [a] => Some(BoxEdges {
            top: *a,
            right: *a,
            bottom: *a,
            left: *a,
        }),
        [v, h] => Some(BoxEdges {
            top: *v,
            right: *h,
            bottom: *v,
            left: *h,
        }),
        [t, h, b] => Some(BoxEdges {
            top: *t,
            right: *h,
            bottom: *b,
            left: *h,
        }),
        [t, r, b, l] => Some(BoxEdges {
            top: *t,
            right: *r,
            bottom: *b,
            left: *l,
        }),
        _ => None,
    }
}

/// Parses a CSS length value (`0`, `16px`, `1.5em`, `2rem`, `50%`).
#[must_use]
pub fn parse_length(input: &str) -> Option<Length> {
    let trimmed = input.trim();
    if trimmed == "0" {
        return Some(Length::ZERO);
    }
    if let Some(num) = trimmed.strip_suffix("px") {
        return num.parse::<f64>().ok().map(|value| Length {
            value,
            unit: LengthUnit::Px,
        });
    }
    if let Some(num) = trimmed.strip_suffix("rem") {
        return num.parse::<f64>().ok().map(|value| Length {
            value,
            unit: LengthUnit::Rem,
        });
    }
    if let Some(num) = trimmed.strip_suffix("em") {
        return num.parse::<f64>().ok().map(|value| Length {
            value,
            unit: LengthUnit::Em,
        });
    }
    if let Some(num) = trimmed.strip_suffix('%') {
        return num.parse::<f64>().ok().map(|value| Length {
            value,
            unit: LengthUnit::Percent,
        });
    }
    None
}

/// Parses a CSS color (`#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, `rgba(...)`, or basic named colors).
#[must_use]
pub fn parse_color(input: &str) -> Option<Color> {
    let trimmed = input.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgb(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if let [r, g, b] = parts.as_slice() {
            return Some(Color {
                r: *r,
                g: *g,
                b: *b,
                a: 255,
            });
        }
        return None;
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let raw_parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if let [r_s, g_s, b_s, a_s] = raw_parts.as_slice() {
            let r = r_s.parse::<u8>().ok()?;
            let g = g_s.parse::<u8>().ok()?;
            let b = b_s.parse::<u8>().ok()?;
            let a_f = a_s.parse::<f64>().ok()?;
            if !a_f.is_finite() {
                return None;
            }
            let a = (a_f.clamp(0.0, 1.0) * 255.0).round() as u8;
            return Some(Color { r, g, b, a });
        }
        return None;
    }

    match trimmed.to_ascii_lowercase().as_str() {
        "black" => Some(Color::BLACK),
        "white" => Some(Color::WHITE),
        "transparent" => Some(Color::TRANSPARENT),
        "red" => Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }),
        "green" => Some(Color {
            r: 0,
            g: 128,
            b: 0,
            a: 255,
        }),
        "blue" => Some(Color {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        }),
        "gray" | "grey" => Some(Color {
            r: 128,
            g: 128,
            b: 128,
            a: 255,
        }),
        "silver" => Some(Color {
            r: 192,
            g: 192,
            b: 192,
            a: 255,
        }),
        "navy" => Some(Color {
            r: 0,
            g: 0,
            b: 128,
            a: 255,
        }),
        "teal" => Some(Color {
            r: 0,
            g: 128,
            b: 128,
            a: 255,
        }),
        "orange" => Some(Color {
            r: 255,
            g: 165,
            b: 0,
            a: 255,
        }),
        "yellow" => Some(Color {
            r: 255,
            g: 255,
            b: 0,
            a: 255,
        }),
        "purple" => Some(Color {
            r: 128,
            g: 0,
            b: 128,
            a: 255,
        }),
        "cyan" | "aqua" => Some(Color {
            r: 0,
            g: 255,
            b: 255,
            a: 255,
        }),
        "magenta" | "fuchsia" => Some(Color {
            r: 255,
            g: 0,
            b: 255,
            a: 255,
        }),
        _ => None,
    }
}

fn parse_hex_color(hex: &str) -> Option<Color> {
    let bytes = hex.as_bytes();
    let digit = |b: u8| -> Option<u8> { (b as char).to_digit(16).map(|d| d as u8) };
    let pair = |a: u8, b: u8| -> Option<u8> { Some((digit(a)? << 4) | digit(b)?) };
    match bytes {
        [r, g, b] => Some(Color {
            r: pair(*r, *r)?,
            g: pair(*g, *g)?,
            b: pair(*b, *b)?,
            a: 255,
        }),
        [r1, r2, g1, g2, b1, b2] => Some(Color {
            r: pair(*r1, *r2)?,
            g: pair(*g1, *g2)?,
            b: pair(*b1, *b2)?,
            a: 255,
        }),
        [r1, r2, g1, g2, b1, b2, a1, a2] => Some(Color {
            r: pair(*r1, *r2)?,
            g: pair(*g1, *g2)?,
            b: pair(*b1, *b2)?,
            a: pair(*a1, *a2)?,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use librecore_dom::{Attribute, DomTree};

    use crate::stylesheet::parse_stylesheet;

    use super::*;

    #[test]
    fn resolves_cascade_specificity_important_inline_and_inheritance() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let div = tree
            .create_element("div", vec![Attribute::new("id", "box")])
            .unwrap();
        let p = tree
            .create_element(
                "p",
                vec![
                    Attribute::new("class", "lead"),
                    Attribute::new("style", "color: green; margin: 4px 8px"),
                ],
            )
            .unwrap();
        let span = tree.create_element("span", vec![]).unwrap();
        tree.append_child(doc, div).unwrap();
        tree.append_child(div, p).unwrap();
        tree.append_child(p, span).unwrap();

        let sheet = parse_stylesheet(
            r#"
            #box { color: blue; font-size: 20px; }
            p.lead { color: red !important; padding: 10px; }
            p { color: black; padding: 2px; }
            "#,
        );
        let styles = compute_styles(&tree, &[sheet]);
        let div_style = styles.get(&div).unwrap();
        assert_eq!(div_style.display, Display::Block);
        assert_eq!(div_style.font_size_px, 20.0);

        let p_style = styles.get(&p).unwrap();
        // !important author beats non-important inline
        assert_eq!(
            p_style.color,
            Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255
            }
        );
        assert_eq!(
            p_style.margin.left,
            Length {
                value: 8.0,
                unit: LengthUnit::Px
            }
        );
        assert_eq!(
            p_style.padding.top,
            Length {
                value: 10.0,
                unit: LengthUnit::Px
            }
        );

        let span_style = styles.get(&span).unwrap();
        assert_eq!(span_style.display, Display::Inline);
        assert_eq!(span_style.color, p_style.color);
        assert_eq!(span_style.font_size_px, 20.0);
    }

    #[test]
    fn parses_hex_and_rgb_colors_and_lengths() {
        assert_eq!(
            parse_color("#0f8"),
            Some(Color {
                r: 0x00,
                g: 0xff,
                b: 0x88,
                a: 255
            })
        );
        assert_eq!(
            parse_color("rgb(12, 34, 56)"),
            Some(Color {
                r: 12,
                g: 34,
                b: 56,
                a: 255
            })
        );
        assert_eq!(
            parse_color("rgba(10, 20, 30, 0.5)"),
            Some(Color {
                r: 10,
                g: 20,
                b: 30,
                a: 128
            })
        );
        assert_eq!(
            parse_color("orange"),
            Some(Color {
                r: 255,
                g: 165,
                b: 0,
                a: 255
            })
        );
        let sheet = parse_stylesheet("div { border: 3px solid teal; border-left-width: 1px; }");
        let mut tree = DomTree::new();
        let div = tree.create_element("div", vec![]).unwrap();
        tree.append_child(tree.document_node(), div).unwrap();
        let styles = compute_styles(&tree, &[sheet]);
        let div_style = styles.get(&div).unwrap();
        assert_eq!(div_style.border_width.top.value, 3.0);
        assert_eq!(div_style.border_width.left.value, 1.0);
        assert_eq!(
            div_style.border_color,
            Color {
                r: 0,
                g: 128,
                b: 128,
                a: 255
            }
        );
        assert_eq!(
            parse_length("1.5em").unwrap().to_px(400.0, 20.0, 16.0),
            30.0
        );
        assert_eq!(parse_length("50%").unwrap().to_px(400.0, 20.0, 16.0), 200.0);
    }
}
