// SPDX-License-Identifier: GPL-3.0-only
//! Experimental display list generation and software framebuffer painting for LibreCore.
//!
//! Converts a laid-out `LayoutBox` tree into flat `DisplayCommand` items and rasterizes
//! solid backgrounds, borders, clipping, scrolling offsets, and placeholder text glyphs into
//! an RGBA8888 software framebuffer for deterministic regression testing. Real font shaping
//! and GPU backends remain future Phase 3 work.

use librecore_css::Color;
use librecore_layout::{BoxType, LayoutBox, Rect};

/// A single drawing operation emitted from a layout tree.
#[derive(Clone, Debug, PartialEq)]
pub enum DisplayCommand {
    SolidColor {
        color: Color,
        rect: Rect,
    },
    Border {
        color: Color,
        rect: Rect,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
    },
    Text {
        text: String,
        color: Color,
        rect: Rect,
        font_size_px: f64,
    },
    PushClip {
        rect: Rect,
    },
    PopClip,
}

/// Ordered sequence of display items ready for painting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayList {
    pub commands: Vec<DisplayCommand>,
}

/// Builds a painter-order display list from a laid-out box tree.
#[must_use]
pub fn build_display_list(root: &LayoutBox) -> DisplayList {
    let mut commands = Vec::new();
    render_box(&mut commands, root, Color::BLACK, 16.0);
    DisplayList { commands }
}

fn render_box(
    commands: &mut Vec<DisplayCommand>,
    layout_box: &LayoutBox,
    inherited_color: Color,
    inherited_font_size: f64,
) {
    let (color, font_size) = match &layout_box.box_type {
        BoxType::BlockNode { style, .. } | BoxType::InlineNode { style, .. } => {
            if style.background_color.a > 0 {
                commands.push(DisplayCommand::SolidColor {
                    color: style.background_color,
                    rect: layout_box.dimensions.border_box(),
                });
            }
            let b = layout_box.dimensions.border;
            if b.top > 0.0 || b.right > 0.0 || b.bottom > 0.0 || b.left > 0.0 {
                commands.push(DisplayCommand::Border {
                    color: style.border_color,
                    rect: layout_box.dimensions.border_box(),
                    top: b.top,
                    right: b.right,
                    bottom: b.bottom,
                    left: b.left,
                });
            }
            (style.color, style.font_size_px)
        }
        BoxType::AnonymousBlock | BoxType::TextNode { .. } => {
            (inherited_color, inherited_font_size)
        }
    };

    for line in &layout_box.lines {
        if line.runs.is_empty() {
            commands.push(DisplayCommand::Text {
                text: line.text.clone(),
                color,
                rect: line.rect,
                font_size_px: font_size,
            });
        } else {
            for run in &line.runs {
                commands.push(DisplayCommand::Text {
                    text: run.text.clone(),
                    color: run.color,
                    rect: run.rect,
                    font_size_px: run.font_size_px,
                });
            }
        }
    }

    for child in &layout_box.children {
        render_box(commands, child, color, font_size);
    }
}

/// Integer pixel clip rectangle in framebuffer coordinates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ClipRect {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl ClipRect {
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1).max(self.x0.max(other.x0)),
            y1: self.y1.min(other.y1).max(self.y0.max(other.y0)),
        }
    }
}

/// Pure-Rust RGBA8888 software framebuffer with clipping and scroll offset support.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    /// Packed RGBA bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    /// Creates a new framebuffer filled with `background`.
    #[must_use]
    pub fn new(width: usize, height: usize, background: Color) -> Self {
        let count = width.saturating_mul(height);
        let mut pixels = Vec::with_capacity(count.saturating_mul(4));
        for _ in 0..count {
            pixels.extend_from_slice(&[background.r, background.g, background.b, background.a]);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Reads the RGBA pixel at `(x, y)`, returning `None` if out of bounds.
    #[must_use]
    pub fn pixel(&self, x: usize, y: usize) -> Option<Color> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y * self.width + x) * 4;
        Some(Color {
            r: self.pixels[idx],
            g: self.pixels[idx + 1],
            b: self.pixels[idx + 2],
            a: self.pixels[idx + 3],
        })
    }

    /// Paints a display list with the specified vertical/horizontal scroll offset.
    pub fn paint(&mut self, display_list: &DisplayList, scroll_x: f64, scroll_y: f64) {
        let full_clip = ClipRect {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        };
        let mut clips = vec![full_clip];

        for command in &display_list.commands {
            let clip = *clips.last().unwrap_or(&full_clip);
            match command {
                DisplayCommand::SolidColor { color, rect } => {
                    self.fill_rect(*rect, *color, scroll_x, scroll_y, clip);
                }
                DisplayCommand::Border {
                    color,
                    rect,
                    top,
                    right,
                    bottom,
                    left,
                } => {
                    if *top > 0.0 {
                        self.fill_rect(
                            Rect {
                                height: *top,
                                ..*rect
                            },
                            *color,
                            scroll_x,
                            scroll_y,
                            clip,
                        );
                    }
                    if *bottom > 0.0 {
                        self.fill_rect(
                            Rect {
                                y: rect.y + rect.height - *bottom,
                                height: *bottom,
                                ..*rect
                            },
                            *color,
                            scroll_x,
                            scroll_y,
                            clip,
                        );
                    }
                    if *left > 0.0 {
                        self.fill_rect(
                            Rect {
                                width: *left,
                                ..*rect
                            },
                            *color,
                            scroll_x,
                            scroll_y,
                            clip,
                        );
                    }
                    if *right > 0.0 {
                        self.fill_rect(
                            Rect {
                                x: rect.x + rect.width - *right,
                                width: *right,
                                ..*rect
                            },
                            *color,
                            scroll_x,
                            scroll_y,
                            clip,
                        );
                    }
                }
                DisplayCommand::Text {
                    color,
                    rect,
                    text,
                    font_size_px,
                } => {
                    // Placeholder monospace glyph boxes until font rasterization is added.
                    let char_w = (font_size_px * 0.6).max(1.0);
                    let glyph_h = (rect.height * 0.7).max(1.0);
                    let glyph_y = rect.y + (rect.height - glyph_h) * 0.5;
                    for (idx, ch) in text.chars().enumerate() {
                        if ch.is_whitespace() {
                            continue;
                        }
                        let glyph_rect = Rect {
                            x: rect.x + idx as f64 * char_w,
                            y: glyph_y,
                            width: (char_w * 0.75).max(1.0),
                            height: glyph_h,
                        };
                        self.fill_rect(glyph_rect, *color, scroll_x, scroll_y, clip);
                    }
                }
                DisplayCommand::PushClip { rect } => {
                    let next = self.rect_to_clip(*rect, scroll_x, scroll_y);
                    clips.push(clip.intersect(next));
                }
                DisplayCommand::PopClip => {
                    if clips.len() > 1 {
                        clips.pop();
                    }
                }
            }
        }
    }

    fn rect_to_clip(&self, rect: Rect, scroll_x: f64, scroll_y: f64) -> ClipRect {
        let x0 = (rect.x - scroll_x).floor().clamp(0.0, self.width as f64) as usize;
        let y0 = (rect.y - scroll_y).floor().clamp(0.0, self.height as f64) as usize;
        let x1 = (rect.x + rect.width - scroll_x)
            .ceil()
            .clamp(0.0, self.width as f64) as usize;
        let y1 = (rect.y + rect.height - scroll_y)
            .ceil()
            .clamp(0.0, self.height as f64) as usize;
        ClipRect {
            x0,
            y0,
            x1: x1.max(x0),
            y1: y1.max(y0),
        }
    }

    fn fill_rect(
        &mut self,
        rect: Rect,
        color: Color,
        scroll_x: f64,
        scroll_y: f64,
        clip: ClipRect,
    ) {
        if color.a == 0 {
            return;
        }
        let bounds = self.rect_to_clip(rect, scroll_x, scroll_y).intersect(clip);
        for y in bounds.y0..bounds.y1 {
            for x in bounds.x0..bounds.x1 {
                let idx = (y * self.width + x) * 4;
                if color.a == 255 {
                    self.pixels[idx] = color.r;
                    self.pixels[idx + 1] = color.g;
                    self.pixels[idx + 2] = color.b;
                    self.pixels[idx + 3] = 255;
                } else {
                    let src_a = f32::from(color.a) / 255.0;
                    let inv_a = 1.0 - src_a;
                    self.pixels[idx] = (f32::from(color.r) * src_a
                        + f32::from(self.pixels[idx]) * inv_a)
                        .round() as u8;
                    self.pixels[idx + 1] = (f32::from(color.g) * src_a
                        + f32::from(self.pixels[idx + 1]) * inv_a)
                        .round() as u8;
                    self.pixels[idx + 2] = (f32::from(color.b) * src_a
                        + f32::from(self.pixels[idx + 2]) * inv_a)
                        .round() as u8;
                    self.pixels[idx + 3] = 255;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use librecore_css::{compute_styles, parse_stylesheet};
    use librecore_dom::{Attribute, DomTree};
    use librecore_layout::{layout_document, FixedCharMeasurer};

    use super::*;

    #[test]
    fn paints_background_border_and_respects_scroll_and_clip() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree.create_element("html", vec![]).unwrap();
        let body = tree.create_element("body", vec![]).unwrap();
        let card = tree
            .create_element("div", vec![Attribute::new("id", "card")])
            .unwrap();
        tree.append_child(doc, html).unwrap();
        tree.append_child(html, body).unwrap();
        tree.append_child(body, card).unwrap();

        let sheet = parse_stylesheet(
            "#card { width: 40px; height: 20px; background-color: #ff0000; border-width: 2px; border-color: #0000ff; }",
        );
        let styles = compute_styles(&tree, &[sheet]);
        let layout = layout_document(&tree, &styles, 100.0, &FixedCharMeasurer::default()).unwrap();
        let display_list = build_display_list(&layout);

        let mut fb = Framebuffer::new(80, 60, Color::WHITE);
        fb.paint(&display_list, 0.0, 0.0);
        // Border pixel at top-left edge (0, 0) is blue; interior pixel (10, 10) is red.
        assert_eq!(
            fb.pixel(0, 0),
            Some(Color {
                r: 0,
                g: 0,
                b: 255,
                a: 255
            })
        );
        assert_eq!(
            fb.pixel(10, 10),
            Some(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255
            })
        );
        assert_eq!(fb.pixel(60, 50), Some(Color::WHITE));

        // Vertical scroll shifts the box upward off the viewport.
        let mut scrolled = Framebuffer::new(80, 60, Color::WHITE);
        scrolled.paint(&display_list, 0.0, 40.0);
        assert_eq!(scrolled.pixel(10, 10), Some(Color::WHITE));

        // Clip region restricts fills strictly inside its bounds.
        let clipped_list = DisplayList {
            commands: vec![
                DisplayCommand::PushClip {
                    rect: Rect {
                        x: 5.0,
                        y: 5.0,
                        width: 10.0,
                        height: 10.0,
                    },
                },
                DisplayCommand::SolidColor {
                    color: Color {
                        r: 0,
                        g: 128,
                        b: 0,
                        a: 255,
                    },
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 50.0,
                        height: 50.0,
                    },
                },
                DisplayCommand::PopClip,
            ],
        };
        let mut clipped = Framebuffer::new(50, 50, Color::WHITE);
        clipped.paint(&clipped_list, 0.0, 0.0);
        assert_eq!(clipped.pixel(2, 2), Some(Color::WHITE));
        assert_eq!(
            clipped.pixel(8, 8),
            Some(Color {
                r: 0,
                g: 128,
                b: 0,
                a: 255
            })
        );
    }

    #[test]
    fn paints_distinct_inline_run_colors() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree.create_element("html", vec![]).unwrap();
        let body = tree.create_element("body", vec![]).unwrap();
        let p = tree.create_element("p", vec![]).unwrap();
        let black_text = tree.create_text("hi").unwrap();
        let span = tree
            .create_element("span", vec![Attribute::new("style", "color: #ff0000")])
            .unwrap();
        let red_text = tree.create_text("yo").unwrap();
        tree.append_child(doc, html).unwrap();
        tree.append_child(html, body).unwrap();
        tree.append_child(body, p).unwrap();
        tree.append_child(p, black_text).unwrap();
        tree.append_child(p, span).unwrap();
        tree.append_child(span, red_text).unwrap();

        let styles = compute_styles(&tree, &[]);
        let layout = layout_document(&tree, &styles, 200.0, &FixedCharMeasurer::default()).unwrap();
        let display_list = build_display_list(&layout);

        let mut fb = Framebuffer::new(120, 40, Color::WHITE);
        fb.paint(&display_list, 0.0, 0.0);
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let has_black = (0..120).any(|x| (0..40).any(|y| fb.pixel(x, y) == Some(Color::BLACK)));
        let has_red = (0..120).any(|x| (0..40).any(|y| fb.pixel(x, y) == Some(red)));
        assert!(
            has_black && has_red,
            "expected both black and red inline glyphs"
        );
    }
}
