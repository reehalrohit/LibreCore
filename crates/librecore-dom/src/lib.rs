// SPDX-License-Identifier: GPL-3.0-only
//! Minimal document tree primitives for the LibreCore engine.
//!
//! This crate is an early foundation, not a complete implementation of the DOM standard.
//! It deliberately provides only document, element, text and comment nodes.

use std::error::Error;
use std::fmt;

/// An attribute stored on an element node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attribute {
    /// The attribute's normalized name.
    pub name: String,
    /// The attribute's value.
    pub value: String,
}

impl Attribute {
    /// Creates an attribute from its name and value.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// The kind of a node in the experimental LibreCore tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NodeKind {
    /// The document root.
    Document,
    /// An element with a local name and attributes.
    Element {
        /// The element's normalized local name.
        local_name: String,
        /// Attributes in source order.
        attributes: Vec<Attribute>,
    },
    /// A text node.
    Text {
        /// Text data.
        data: String,
    },
    /// A comment node.
    Comment {
        /// Comment data.
        data: String,
    },
}

/// An error returned when an operation is not valid for this minimal tree model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomError {
    /// Text and comment nodes cannot contain child nodes.
    ChildrenNotAllowed,
    /// The requested child index is outside the valid range.
    IndexOutOfBounds,
}

impl fmt::Display for DomError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChildrenNotAllowed => {
                formatter.write_str("this node kind cannot contain children")
            }
            Self::IndexOutOfBounds => formatter.write_str("child index is out of bounds"),
        }
    }
}

impl Error for DomError {}

/// A node in the experimental document tree.
///
/// The initial implementation uses owned child nodes. Stable node identities, parent pointers,
/// mutation observers, namespaces and the full DOM API are intentionally deferred.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Node {
    kind: NodeKind,
    children: Vec<Node>,
}

impl Node {
    /// Creates an empty document node.
    #[must_use]
    pub fn document() -> Self {
        Self::new(NodeKind::Document)
    }

    /// Creates an element node.
    #[must_use]
    pub fn element(local_name: impl Into<String>, attributes: Vec<Attribute>) -> Self {
        Self::new(NodeKind::Element {
            local_name: local_name.into(),
            attributes,
        })
    }

    /// Creates a text node.
    #[must_use]
    pub fn text(data: impl Into<String>) -> Self {
        Self::new(NodeKind::Text { data: data.into() })
    }

    /// Creates a comment node.
    #[must_use]
    pub fn comment(data: impl Into<String>) -> Self {
        Self::new(NodeKind::Comment { data: data.into() })
    }

    /// Returns this node's kind.
    #[must_use]
    pub const fn kind(&self) -> &NodeKind {
        &self.kind
    }

    /// Returns this node's children in tree order.
    #[must_use]
    pub fn children(&self) -> &[Node] {
        &self.children
    }

    /// Appends a child to a document or element node.
    ///
    /// This implements only the basic container rule. Full DOM hierarchy constraints and HTML
    /// tree-construction rules will be implemented in later stages.
    pub fn append_child(&mut self, child: Node) -> Result<(), DomError> {
        self.insert_child(self.children.len(), child)
    }

    /// Inserts a child before the given index. The index may equal the child count.
    pub fn insert_child(&mut self, index: usize, child: Node) -> Result<(), DomError> {
        match self.kind {
            NodeKind::Document | NodeKind::Element { .. } => {
                if index > self.children.len() {
                    return Err(DomError::IndexOutOfBounds);
                }
                self.children.insert(index, child);
                Ok(())
            }
            NodeKind::Text { .. } | NodeKind::Comment { .. } => Err(DomError::ChildrenNotAllowed),
        }
    }

    /// Removes and returns the child at the given index.
    pub fn remove_child(&mut self, index: usize) -> Result<Node, DomError> {
        match self.kind {
            NodeKind::Document | NodeKind::Element { .. } => {
                if index >= self.children.len() {
                    return Err(DomError::IndexOutOfBounds);
                }
                Ok(self.children.remove(index))
            }
            NodeKind::Text { .. } | NodeKind::Comment { .. } => Err(DomError::ChildrenNotAllowed),
        }
    }

    fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            children: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Attribute, DomError, Node, NodeKind};

    #[test]
    fn document_can_contain_elements_and_text() {
        let mut document = Node::document();
        let mut html = Node::element("html", vec![Attribute::new("lang", "en")]);
        html.append_child(Node::text("hello"))
            .expect("element accepts children");
        document
            .append_child(html)
            .expect("document accepts children");

        assert_eq!(document.children().len(), 1);
        assert_eq!(document.children()[0].children().len(), 1);
        assert!(matches!(document.kind(), NodeKind::Document));
    }

    #[test]
    fn children_can_be_inserted_and_removed_by_index() {
        let mut parent = Node::element("div", vec![]);
        parent
            .append_child(Node::text("first"))
            .expect("append works");
        parent
            .insert_child(0, Node::text("zero"))
            .expect("insert works");
        parent
            .insert_child(2, Node::text("last"))
            .expect("insert at end works");

        assert_eq!(parent.children().len(), 3);
        assert_eq!(parent.remove_child(1), Ok(Node::text("first")));
        assert_eq!(parent.children(), &[Node::text("zero"), Node::text("last")]);
    }

    #[test]
    fn invalid_child_indices_are_rejected_without_mutation() {
        let mut parent = Node::document();
        assert_eq!(
            parent.insert_child(1, Node::text("x")),
            Err(DomError::IndexOutOfBounds)
        );
        assert_eq!(parent.remove_child(0), Err(DomError::IndexOutOfBounds));
        assert!(parent.children().is_empty());
    }

    #[test]
    fn text_nodes_cannot_contain_children() {
        let mut text = Node::text("hello");
        assert_eq!(
            text.append_child(Node::comment("not allowed")),
            Err(DomError::ChildrenNotAllowed)
        );
    }
}
