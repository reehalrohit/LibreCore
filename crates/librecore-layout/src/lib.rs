// SPDX-License-Identifier: GPL-3.0-only
//! Experimental block and inline layout foundation for LibreCore.
//!
//! Converts a DOM tree and its resolved `StyleMap` into a layout box tree, skips `display: none`
//! subtrees, wraps inline runs inside anonymous block boxes when mixed with block siblings, and
//! computes CSS box-model geometry plus basic line-wrapped text sizing via `TextMeasurer`.
//! This is an early foundation, not a complete CSS layout engine.

use librecore_css::{ComputedStyle, Display, StyleMap};
use librecore_dom::{DomTree, NodeId, NodeKind};

/// Axis-aligned rectangle in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    #[must_use]
    pub fn expanded_by(self, edge: EdgeSizes) -> Self {
        Self {
            x: self.x - edge.left,
            y: self.y - edge.top,
            width: self.width + edge.left + edge.right,
            height: self.height + edge.top + edge.bottom,
        }
    }
}

/// Resolved pixel sizes for margin, padding, or border edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeSizes {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// Full CSS box-model dimensions for a laid-out box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dimensions {
    pub content: Rect,
    pub padding: EdgeSizes,
    pub border: EdgeSizes,
    pub margin: EdgeSizes,
}

impl Dimensions {
    #[must_use]
    pub fn padding_box(&self) -> Rect {
        self.content.expanded_by(self.padding)
    }

    #[must_use]
    pub fn border_box(&self) -> Rect {
        self.padding_box().expanded_by(self.border)
    }

    #[must_use]
    pub fn margin_box(&self) -> Rect {
        self.border_box().expanded_by(self.margin)
    }
}

/// A single styled horizontal run within a wrapped `LineBox`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub rect: Rect,
    pub text: String,
    pub color: librecore_css::Color,
    pub font_size_px: f64,
}

/// Kind of box participating in the layout tree.
#[derive(Clone, Debug, PartialEq)]
pub enum BoxType {
    BlockNode {
        node_id: NodeId,
        style: ComputedStyle,
    },
    InlineNode {
        node_id: NodeId,
        style: ComputedStyle,
    },
    TextNode {
        node_id: NodeId,
        text: String,
        color: librecore_css::Color,
        font_size_px: f64,
    },
    AnonymousBlock,
}

/// A single line fragment produced by basic text line wrapping.
#[derive(Clone, Debug, PartialEq)]
pub struct LineBox {
    pub rect: Rect,
    pub text: String,
    pub runs: Vec<TextRun>,
}

/// A node in the layout box tree.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutBox {
    pub box_type: BoxType,
    pub dimensions: Dimensions,
    pub lines: Vec<LineBox>,
    pub children: Vec<LayoutBox>,
}

/// Abstraction for platform text measurement (real font shaping plugs in during Phase 3).
pub trait TextMeasurer {
    fn measure_width(&self, text: &str, font_size_px: f64) -> f64;
    fn line_height(&self, font_size_px: f64) -> f64;
}

/// Simple deterministic fixed-advance text measurer for layout unit tests.
#[derive(Clone, Copy, Debug)]
pub struct FixedCharMeasurer {
    pub advance_ratio: f64,
    pub line_height_ratio: f64,
}

impl Default for FixedCharMeasurer {
    fn default() -> Self {
        Self {
            advance_ratio: 0.6,
            line_height_ratio: 1.25,
        }
    }
}

impl TextMeasurer for FixedCharMeasurer {
    fn measure_width(&self, text: &str, font_size_px: f64) -> f64 {
        text.chars().count() as f64 * font_size_px * self.advance_ratio
    }

    fn line_height(&self, font_size_px: f64) -> f64 {
        font_size_px * self.line_height_ratio
    }
}

const MAX_LAYOUT_DEPTH: usize = 128;

/// Builds the layout box tree for a document, returning `None` if no renderable root exists.
#[must_use]
pub fn build_layout_tree(tree: &DomTree, styles: &StyleMap) -> Option<LayoutBox> {
    let doc = tree.document_node();
    let root_element = tree
        .children(doc)
        .ok()?
        .iter()
        .copied()
        .find(|id| matches!(tree.node_kind(*id), Ok(NodeKind::Element { .. })))?;
    build_element_box(tree, styles, root_element, 16.0, 0)
}

/// Builds and lays out the document against a viewport width in CSS pixels.
#[must_use]
pub fn layout_document(
    tree: &DomTree,
    styles: &StyleMap,
    viewport_width: f64,
    measurer: &dyn TextMeasurer,
) -> Option<LayoutBox> {
    let mut root = build_layout_tree(tree, styles)?;
    let containing = Dimensions {
        content: Rect {
            x: 0.0,
            y: 0.0,
            width: viewport_width.max(0.0),
            height: 0.0,
        },
        ..Dimensions::default()
    };
    let root_font_size = match &root.box_type {
        BoxType::BlockNode { style, .. } | BoxType::InlineNode { style, .. } => style.font_size_px,
        _ => 16.0,
    };
    root.layout_block(containing, root_font_size, measurer);
    Some(root)
}

fn build_element_box(
    tree: &DomTree,
    styles: &StyleMap,
    node_id: NodeId,
    parent_font_size: f64,
    depth: usize,
) -> Option<LayoutBox> {
    let style = styles.get(&node_id)?.clone();
    let box_type = match style.display {
        Display::None => return None,
        Display::Block => BoxType::BlockNode {
            node_id,
            style: style.clone(),
        },
        Display::Inline => BoxType::InlineNode {
            node_id,
            style: style.clone(),
        },
    };

    let mut raw_children = Vec::new();
    if depth >= MAX_LAYOUT_DEPTH {
        // Flatten excessively deep subtrees iteratively so layout, painting, and drop cannot
        // overflow the call stack while preserving visible text content.
        let mut stack = vec![node_id];
        while let Some(current) = stack.pop() {
            if let Ok(children) = tree.children(current) {
                for child in children.iter().rev().copied() {
                    match tree.node_kind(child) {
                        Ok(NodeKind::Element { .. }) => {
                            if styles
                                .get(&child)
                                .is_some_and(|s| s.display != Display::None)
                            {
                                stack.push(child);
                            }
                        }
                        Ok(NodeKind::Text { data }) if !data.trim().is_empty() => {
                            raw_children.push(LayoutBox {
                                box_type: BoxType::TextNode {
                                    node_id: child,
                                    text: data.clone(),
                                    color: style.color,
                                    font_size_px: style.font_size_px,
                                },
                                dimensions: Dimensions::default(),
                                lines: Vec::new(),
                                children: Vec::new(),
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
    } else if let Ok(children) = tree.children(node_id) {
        for child in children.iter().copied() {
            match tree.node_kind(child) {
                Ok(NodeKind::Element { .. }) => {
                    if let Some(child_box) =
                        build_element_box(tree, styles, child, style.font_size_px, depth + 1)
                    {
                        raw_children.push(child_box);
                    }
                }
                Ok(NodeKind::Text { data }) if !data.trim().is_empty() => {
                    raw_children.push(LayoutBox {
                        box_type: BoxType::TextNode {
                            node_id: child,
                            text: data.clone(),
                            color: style.color,
                            font_size_px: style.font_size_px,
                        },
                        dimensions: Dimensions::default(),
                        lines: Vec::new(),
                        children: Vec::new(),
                    });
                }
                _ => {}
            }
        }
    }

    let _ = parent_font_size;
    let is_block = matches!(box_type, BoxType::BlockNode { .. });
    let children = if is_block {
        wrap_mixed_inline_runs(raw_children)
    } else {
        raw_children
    };

    Some(LayoutBox {
        box_type,
        dimensions: Dimensions::default(),
        lines: Vec::new(),
        children,
    })
}

fn wrap_mixed_inline_runs(raw_children: Vec<LayoutBox>) -> Vec<LayoutBox> {
    let has_block = raw_children
        .iter()
        .any(|child| matches!(child.box_type, BoxType::BlockNode { .. }));
    if !has_block {
        return raw_children;
    }

    let mut out = Vec::with_capacity(raw_children.len());
    for child in raw_children {
        if matches!(child.box_type, BoxType::BlockNode { .. }) {
            out.push(child);
        } else {
            if !matches!(
                out.last().map(|b| &b.box_type),
                Some(BoxType::AnonymousBlock)
            ) {
                out.push(LayoutBox {
                    box_type: BoxType::AnonymousBlock,
                    dimensions: Dimensions::default(),
                    lines: Vec::new(),
                    children: Vec::new(),
                });
            }
            if let Some(anon) = out.last_mut() {
                anon.children.push(child);
            }
        }
    }
    out
}

impl LayoutBox {
    fn layout_block(
        &mut self,
        containing: Dimensions,
        root_font_size: f64,
        measurer: &dyn TextMeasurer,
    ) {
        let (style, font_size) = match &self.box_type {
            BoxType::BlockNode { style, .. } => (Some(style.clone()), style.font_size_px),
            _ => (None, root_font_size),
        };

        let cw = containing.content.width;
        let (padding, border, margin, explicit_width, explicit_height) = if let Some(s) = &style {
            (
                resolve_edges(s.padding, cw, font_size, root_font_size),
                resolve_edges(s.border_width, cw, font_size, root_font_size),
                resolve_edges(s.margin, cw, font_size, root_font_size),
                s.width
                    .map(|l| l.to_px(cw, font_size, root_font_size).max(0.0)),
                s.height.map(|l| {
                    l.to_px(containing.content.height, font_size, root_font_size)
                        .max(0.0)
                }),
            )
        } else {
            (
                EdgeSizes::default(),
                EdgeSizes::default(),
                EdgeSizes::default(),
                None,
                None,
            )
        };

        let horizontal_extras =
            padding.left + padding.right + border.left + border.right + margin.left + margin.right;
        let content_width = explicit_width.unwrap_or_else(|| (cw - horizontal_extras).max(0.0));

        self.dimensions.padding = padding;
        self.dimensions.border = border;
        self.dimensions.margin = margin;
        self.dimensions.content.width = content_width;
        self.dimensions.content.x = containing.content.x + margin.left + border.left + padding.left;
        self.dimensions.content.y = containing.content.y
            + containing.content.height
            + margin.top
            + border.top
            + padding.top;
        self.dimensions.content.height = 0.0;

        let has_block_children = self.children.iter().any(|c| {
            matches!(
                c.box_type,
                BoxType::BlockNode { .. } | BoxType::AnonymousBlock
            )
        });

        if has_block_children {
            let mut cursor_y = 0.0;
            for child in &mut self.children {
                let mut child_containing = self.dimensions;
                child_containing.content.height = cursor_y;
                child.layout_block(child_containing, root_font_size, measurer);
                cursor_y += child.dimensions.margin_box().height;
            }
            self.dimensions.content.height = cursor_y;
        } else {
            let mut styled_words = Vec::new();
            collect_inline_runs(&self.children, &mut styled_words);
            if !styled_words.is_empty() {
                let mut lines = wrap_runs(
                    &styled_words,
                    self.dimensions.content.x,
                    self.dimensions.content.y,
                    content_width,
                    measurer,
                );
                let align = style
                    .as_ref()
                    .map_or(librecore_css::TextAlign::Left, |s| s.text_align);
                if align != librecore_css::TextAlign::Left {
                    for line in &mut lines {
                        let free = (content_width - line.rect.width).max(0.0);
                        let delta = match align {
                            librecore_css::TextAlign::Left => 0.0,
                            librecore_css::TextAlign::Center => free * 0.5,
                            librecore_css::TextAlign::Right => free,
                        };
                        line.rect.x += delta;
                        for run in &mut line.runs {
                            run.rect.x += delta;
                        }
                    }
                }
                let total_height: f64 = lines.iter().map(|line| line.rect.height).sum();
                self.lines = lines;
                self.dimensions.content.height = total_height;
            }
        }

        if let Some(h) = explicit_height {
            self.dimensions.content.height = h;
        }
    }
}

fn resolve_edges(
    edges: librecore_css::BoxEdges,
    containing_width: f64,
    font_size_px: f64,
    root_font_size_px: f64,
) -> EdgeSizes {
    EdgeSizes {
        top: edges
            .top
            .to_px(containing_width, font_size_px, root_font_size_px),
        right: edges
            .right
            .to_px(containing_width, font_size_px, root_font_size_px),
        bottom: edges
            .bottom
            .to_px(containing_width, font_size_px, root_font_size_px),
        left: edges
            .left
            .to_px(containing_width, font_size_px, root_font_size_px),
    }
}

struct StyledWord<'a> {
    word: &'a str,
    color: librecore_css::Color,
    font_size_px: f64,
}

fn collect_inline_runs<'a>(children: &'a [LayoutBox], out: &mut Vec<StyledWord<'a>>) {
    for child in children {
        match &child.box_type {
            BoxType::TextNode {
                text,
                color,
                font_size_px,
                ..
            } => {
                for word in text.split_ascii_whitespace() {
                    out.push(StyledWord {
                        word,
                        color: *color,
                        font_size_px: *font_size_px,
                    });
                }
            }
            BoxType::InlineNode { .. } => {
                collect_inline_runs(&child.children, out);
            }
            _ => {}
        }
    }
}

fn wrap_runs(
    words: &[StyledWord<'_>],
    start_x: f64,
    start_y: f64,
    max_width: f64,
    measurer: &dyn TextMeasurer,
) -> Vec<LineBox> {
    let mut lines = Vec::new();
    let mut current_words: Vec<&StyledWord<'_>> = Vec::new();
    let mut current_width = 0.0f64;
    let mut y = start_y;

    let flush_line =
        |line_words: &mut Vec<&StyledWord<'_>>, y: &mut f64, lines: &mut Vec<LineBox>| {
            if line_words.is_empty() {
                return;
            }
            let line_height = line_words
                .iter()
                .map(|w| measurer.line_height(w.font_size_px))
                .fold(0.0f64, f64::max);
            let mut full_text = String::new();
            let mut runs: Vec<TextRun> = Vec::new();
            let mut cursor_x = start_x;

            for (idx, w) in line_words.iter().enumerate() {
                if idx > 0 {
                    full_text.push(' ');
                }
                full_text.push_str(w.word);

                let can_merge = runs.last().is_some_and(|r| {
                    r.color == w.color && (r.font_size_px - w.font_size_px).abs() < 1e-6
                });
                if can_merge {
                    if let Some(last) = runs.last_mut() {
                        let space_w = measurer.measure_width(" ", w.font_size_px);
                        let word_w = measurer.measure_width(w.word, w.font_size_px);
                        last.text.push(' ');
                        last.text.push_str(w.word);
                        last.rect.width += space_w + word_w;
                        cursor_x += space_w + word_w;
                    }
                } else {
                    let leading_space = if idx > 0 {
                        measurer.measure_width(" ", w.font_size_px)
                    } else {
                        0.0
                    };
                    cursor_x += leading_space;
                    let word_w = measurer.measure_width(w.word, w.font_size_px);
                    runs.push(TextRun {
                        rect: Rect {
                            x: cursor_x,
                            y: *y,
                            width: word_w,
                            height: line_height,
                        },
                        text: w.word.to_owned(),
                        color: w.color,
                        font_size_px: w.font_size_px,
                    });
                    cursor_x += word_w;
                }
            }

            lines.push(LineBox {
                rect: Rect {
                    x: start_x,
                    y: *y,
                    width: cursor_x - start_x,
                    height: line_height,
                },
                text: full_text,
                runs,
            });
            *y += line_height;
            line_words.clear();
        };

    for w in words {
        let word_w = measurer.measure_width(w.word, w.font_size_px);
        let space_w = if current_words.is_empty() {
            0.0
        } else {
            measurer.measure_width(" ", w.font_size_px)
        };
        if !current_words.is_empty() && current_width + space_w + word_w > max_width {
            flush_line(&mut current_words, &mut y, &mut lines);
            current_width = word_w;
            current_words.push(w);
        } else {
            current_width += space_w + word_w;
            current_words.push(w);
        }
    }
    flush_line(&mut current_words, &mut y, &mut lines);
    lines
}

#[cfg(test)]
mod tests {
    use librecore_css::{compute_styles, parse_stylesheet};
    use librecore_dom::{Attribute, DomTree};

    use super::*;

    #[test]
    fn lays_out_stacked_blocks_skips_display_none_and_wraps_text() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree.create_element("html", vec![]).unwrap();
        let head = tree.create_element("head", vec![]).unwrap();
        let body = tree.create_element("body", vec![]).unwrap();
        let hidden = tree
            .create_element("div", vec![Attribute::new("class", "hide")])
            .unwrap();
        let p = tree.create_element("p", vec![]).unwrap();
        let text = tree
            .create_text("hello world from librecore layout")
            .unwrap();

        tree.append_child(doc, html).unwrap();
        tree.append_child(html, head).unwrap();
        tree.append_child(html, body).unwrap();
        tree.append_child(body, hidden).unwrap();
        tree.append_child(body, p).unwrap();
        tree.append_child(p, text).unwrap();

        let sheet = parse_stylesheet(
            r#"
            .hide { display: none; }
            p { margin: 10px; padding: 5px; font-size: 16px; }
            "#,
        );
        let styles = compute_styles(&tree, &[sheet]);
        let laid_out = layout_document(&tree, &styles, 150.0, &FixedCharMeasurer::default())
            .expect("layout root exists");

        // head and .hide are excluded; only body remains inside html.
        assert_eq!(laid_out.children.len(), 1);
        let body_box = &laid_out.children[0];
        assert_eq!(body_box.children.len(), 1);
        let p_box = &body_box.children[0];
        assert_eq!(p_box.dimensions.content.x, 15.0);
        assert_eq!(p_box.dimensions.content.y, 15.0);
        assert_eq!(p_box.dimensions.content.width, 120.0);
        assert!(
            p_box.lines.len() >= 2,
            "expected wrapped lines: {:?}",
            p_box.lines
        );
        assert_eq!(
            body_box.dimensions.content.height,
            p_box.dimensions.margin_box().height
        );
    }

    #[test]
    fn wraps_mixed_inline_and_block_siblings_in_anonymous_block() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree.create_element("html", vec![]).unwrap();
        let body = tree.create_element("body", vec![]).unwrap();
        let lead = tree.create_text("lead").unwrap();
        let block = tree.create_element("div", vec![]).unwrap();
        let inner = tree.create_text("block").unwrap();

        tree.append_child(doc, html).unwrap();
        tree.append_child(html, body).unwrap();
        tree.append_child(body, lead).unwrap();
        tree.append_child(body, block).unwrap();
        tree.append_child(block, inner).unwrap();

        let styles = compute_styles(&tree, &[]);
        let laid_out = layout_document(&tree, &styles, 400.0, &FixedCharMeasurer::default())
            .expect("layout root exists");
        let body_box = &laid_out.children[0];
        assert_eq!(body_box.children.len(), 2);
        assert_eq!(body_box.children[0].box_type, BoxType::AnonymousBlock);
        assert!(matches!(
            body_box.children[1].box_type,
            BoxType::BlockNode { .. }
        ));
    }

    #[test]
    fn aligns_lines_according_to_text_align() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree.create_element("html", vec![]).unwrap();
        let body = tree.create_element("body", vec![]).unwrap();
        let centered = tree
            .create_element("p", vec![Attribute::new("class", "c")])
            .unwrap();
        let t1 = tree.create_text("hi").unwrap();
        let right = tree
            .create_element("p", vec![Attribute::new("class", "r")])
            .unwrap();
        let t2 = tree.create_text("hi").unwrap();

        tree.append_child(doc, html).unwrap();
        tree.append_child(html, body).unwrap();
        tree.append_child(body, centered).unwrap();
        tree.append_child(centered, t1).unwrap();
        tree.append_child(body, right).unwrap();
        tree.append_child(right, t2).unwrap();

        let sheet = parse_stylesheet(".c { text-align: center; } .r { text-align: right; }");
        let styles = compute_styles(&tree, &[sheet]);
        let laid_out = layout_document(&tree, &styles, 100.0, &FixedCharMeasurer::default())
            .expect("layout root exists");
        let body_box = &laid_out.children[0];
        let c_line = &body_box.children[0].lines[0];
        let r_line = &body_box.children[1].lines[0];
        assert!((c_line.rect.x - (100.0 - c_line.rect.width) * 0.5).abs() < 1e-6);
        assert!((r_line.rect.x - (100.0 - r_line.rect.width)).abs() < 1e-6);
    }
}
