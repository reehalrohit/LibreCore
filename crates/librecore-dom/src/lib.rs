// SPDX-License-Identifier: GPL-3.0-only
//! Minimal document tree primitives for the LibreCore engine.
//!
//! This crate is an early foundation, not a complete implementation of the DOM standard.
//! It deliberately provides a limited set of Document, DocumentFragment, DocumentType, Element, Text and Comment nodes.

use std::error::Error;
use std::fmt;

mod arena;
pub use arena::{DomTree, NodeId};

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
    /// A detached container whose children are spliced into a destination during insertion.
    DocumentFragment,
    /// A DocumentType node with its name and optional public/system identifiers.
    DocumentType {
        /// The doctype name.
        name: String,
        /// The public identifier, when present.
        public_id: Option<String>,
        /// The system identifier, when present.
        system_id: Option<String>,
    },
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
    /// The operation requires an element node.
    NotAnElement,
    /// The operation requires a Text or Comment node.
    NotCharacterData,
    /// A node identifier is stale or does not exist in this tree.
    InvalidNodeId,
    /// The requested parent-child relationship would create an invalid tree.
    HierarchyRequest,
    /// A Document may contain only comments and at most one document element.
    InvalidDocumentStructure,
    /// The specified node is not a child of the given parent.
    NotAChild,
    /// The document root cannot be removed from its tree.
    DocumentRootCannotBeRemoved,
    /// The tree has exhausted its 32-bit node slot identifier space.
    NodeIdSpaceExhausted,
    /// The arena's internal parent, child, slot, or free-list invariants are inconsistent.
    InvariantViolation,
}

impl fmt::Display for DomError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChildrenNotAllowed => {
                formatter.write_str("this node kind cannot contain children")
            }
            Self::IndexOutOfBounds => formatter.write_str("child index is out of bounds"),
            Self::NotAnElement => formatter.write_str("this operation requires an element node"),
            Self::NotCharacterData => {
                formatter.write_str("this operation requires a text or comment node")
            }
            Self::InvalidNodeId => formatter.write_str("the node identifier is stale or invalid"),
            Self::HierarchyRequest => {
                formatter.write_str("the requested node hierarchy is invalid")
            }
            Self::InvalidDocumentStructure => {
                formatter.write_str("the requested children violate Document hierarchy constraints")
            }
            Self::NotAChild => {
                formatter.write_str("the specified node is not a child of this parent")
            }
            Self::DocumentRootCannotBeRemoved => {
                formatter.write_str("the document root cannot be removed")
            }
            Self::NodeIdSpaceExhausted => {
                formatter.write_str("the DOM node identifier space is exhausted")
            }
            Self::InvariantViolation => {
                formatter.write_str("the DOM arena invariant validation failed")
            }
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

impl Drop for Node {
    fn drop(&mut self) {
        if self.children.is_empty() {
            return;
        }
        let mut stack = std::mem::take(&mut self.children);
        while let Some(mut node) = stack.pop() {
            stack.append(&mut node.children);
        }
    }
}

fn append_descendant_text(node: &Node, output: &mut String) {
    let mut stack: Vec<&Node> = node.children.iter().rev().collect();
    while let Some(current) = stack.pop() {
        match &current.kind {
            NodeKind::Text { data } => output.push_str(data),
            NodeKind::Element { .. } | NodeKind::Document | NodeKind::DocumentFragment => {
                stack.extend(current.children.iter().rev());
            }
            NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {}
        }
    }
}

fn validate_owned_document_sequence(
    children: &[Node],
    inserted: &[Node],
    insertion_index: usize,
    replaced_index: Option<usize>,
) -> Result<(), DomError> {
    if insertion_index > children.len() {
        return Err(DomError::IndexOutOfBounds);
    }

    let removed_before =
        usize::from(replaced_index.is_some_and(|replaced| replaced < insertion_index));
    let effective_index = insertion_index
        .checked_sub(removed_before)
        .ok_or(DomError::InvalidDocumentStructure)?;
    let mut projected: Vec<&Node> = children
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != replaced_index)
        .map(|(_, node)| node)
        .collect();
    if effective_index > projected.len() {
        return Err(DomError::IndexOutOfBounds);
    }
    projected.splice(effective_index..effective_index, inserted.iter());

    let mut element_seen = false;
    let mut doctype_seen = false;
    for node in projected {
        match &node.kind {
            NodeKind::Comment { .. } => {}
            NodeKind::DocumentType { .. } if !doctype_seen && !element_seen => {
                doctype_seen = true;
            }
            NodeKind::Element { .. } if !element_seen => {
                element_seen = true;
            }
            _ => return Err(DomError::InvalidDocumentStructure),
        }
    }

    Ok(())
}

fn validate_owned_fragment_children(children: &[Node]) -> Result<(), DomError> {
    if children.iter().any(|child| {
        matches!(
            child.kind,
            NodeKind::Document | NodeKind::DocumentType { .. } | NodeKind::DocumentFragment
        )
    }) {
        return Err(DomError::HierarchyRequest);
    }
    Ok(())
}

impl Node {
    /// Creates an empty document node.
    #[must_use]
    pub fn document() -> Self {
        Self::new(NodeKind::Document)
    }

    /// Creates an empty DocumentFragment container.
    #[must_use]
    pub fn document_fragment() -> Self {
        Self::new(NodeKind::DocumentFragment)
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

    /// Creates a DocumentType node.
    #[must_use]
    pub fn document_type(
        name: impl Into<String>,
        public_id: Option<String>,
        system_id: Option<String>,
    ) -> Self {
        Self::new(NodeKind::DocumentType {
            name: name.into(),
            public_id,
            system_id,
        })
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

    /// Returns an element's local name.
    ///
    /// Element names are stored in normalized form by the HTML tokenizer. This accessor does
    /// not perform case folding for nodes created directly through the DOM API.
    pub fn local_name(&self) -> Result<&str, DomError> {
        match &self.kind {
            NodeKind::Element { local_name, .. } => Ok(local_name),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Returns an element's attributes in their stored order.
    pub fn attributes(&self) -> Result<&[Attribute], DomError> {
        match &self.kind {
            NodeKind::Element { attributes, .. } => Ok(attributes),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Returns the data stored by a Text or Comment node.
    pub fn character_data(&self) -> Result<&str, DomError> {
        match &self.kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => Ok(data),
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Replaces the data stored by a Text or Comment node.
    pub fn set_character_data(&mut self, data: impl Into<String>) -> Result<(), DomError> {
        let data = data.into();
        match &mut self.kind {
            NodeKind::Text { data: current } | NodeKind::Comment { data: current } => {
                *current = data;
                Ok(())
            }
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Appends data to a Text or Comment node.
    pub fn append_character_data(&mut self, suffix: &str) -> Result<(), DomError> {
        match &mut self.kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => {
                data.push_str(suffix);
                Ok(())
            }
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Removes empty descendant Text nodes and merges adjacent Text siblings.
    ///
    /// The first Text node in each adjacent run is retained. Comments and Elements separate
    /// runs; nested Elements, Documents, and DocumentFragments are normalized recursively.
    /// Text, Comment, and DocumentType roots are unchanged.
    pub fn normalize(&mut self) {
        // Text nodes never have children, so normalizing a parent's child list before pushing
        // remaining children onto the traversal stack yields the exact same tree as post-order.
        let mut stack: Vec<&mut Node> = vec![self];
        while let Some(current) = stack.pop() {
            if !current.children.is_empty() {
                let mut normalized: Vec<Node> = Vec::with_capacity(current.children.len());
                for child in current.children.drain(..) {
                    if matches!(&child.kind, NodeKind::Text { data } if data.is_empty()) {
                        continue;
                    }

                    if let Some(previous) = normalized.last_mut() {
                        if let (
                            NodeKind::Text {
                                data: previous_data,
                            },
                            NodeKind::Text { data },
                        ) = (&mut previous.kind, &child.kind)
                        {
                            previous_data.push_str(data);
                            continue;
                        }
                    }

                    normalized.push(child);
                }
                current.children = normalized;
                stack.extend(current.children.iter_mut().rev());
            }
        }
    }

    /// Returns this node's text content.
    ///
    /// Element and DocumentFragment nodes concatenate descendant text nodes in tree order,
    /// excluding comments. Text and comment nodes return their own data. Document and
    /// DocumentType nodes return `None`.
    pub fn text_content(&self) -> Option<String> {
        match &self.kind {
            NodeKind::Document | NodeKind::DocumentType { .. } => None,
            NodeKind::Text { data } | NodeKind::Comment { data } => Some(data.clone()),
            NodeKind::Element { .. } | NodeKind::DocumentFragment => {
                let mut content = String::new();
                append_descendant_text(self, &mut content);
                Some(content)
            }
        }
    }

    /// Finds the first descendant element whose exact `id` attribute matches.
    ///
    /// The search includes this node and visits elements in tree order. ID matching is
    /// case-sensitive, as required by the DOM API.
    #[must_use]
    pub fn get_element_by_id(&self, id: &str) -> Option<&Node> {
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            if let NodeKind::Element { attributes, .. } = &node.kind {
                if attributes
                    .iter()
                    .find(|attribute| attribute.name == "id")
                    .is_some_and(|attribute| attribute.value == id)
                {
                    return Some(node);
                }
            }
            pending.extend(node.children.iter().rev());
        }
        None
    }

    /// Returns an element attribute by name.
    ///
    /// Attribute names are matched exactly; callers are responsible for normalization.
    pub fn get_attribute(&self, name: &str) -> Result<Option<&str>, DomError> {
        match &self.kind {
            NodeKind::Element { attributes, .. } => Ok(attributes
                .iter()
                .find(|attribute| attribute.name == name)
                .map(|attribute| attribute.value.as_str())),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Sets an element attribute, replacing its value without changing its position.
    ///
    /// If the attribute does not exist, it is appended to the end of the attribute list.
    pub fn set_attribute(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), DomError> {
        let name = name.into();
        let value = value.into();
        match &mut self.kind {
            NodeKind::Element { attributes, .. } => {
                if let Some(attribute) = attributes.iter_mut().find(|item| item.name == name) {
                    attribute.value = value;
                } else {
                    attributes.push(Attribute::new(name, value));
                }
                Ok(())
            }
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Removes an element attribute and returns its previous value when present.
    pub fn remove_attribute(&mut self, name: &str) -> Result<Option<String>, DomError> {
        match &mut self.kind {
            NodeKind::Element { attributes, .. } => {
                if let Some(index) = attributes.iter().position(|item| item.name == name) {
                    Ok(Some(attributes.remove(index).value))
                } else {
                    Ok(None)
                }
            }
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Appends a child to a Document, DocumentFragment or Element node.
    ///
    /// Enforces the Document child sequence rules and DocumentFragment splice semantics.
    pub fn append_child(&mut self, child: Node) -> Result<(), DomError> {
        self.insert_child(self.children.len(), child)
    }

    /// Inserts a child before the given index. DocumentFragment children are spliced in order.
    pub fn insert_child(&mut self, index: usize, child: Node) -> Result<(), DomError> {
        let is_container = matches!(
            self.kind,
            NodeKind::Document | NodeKind::Element { .. } | NodeKind::DocumentFragment
        );
        if !is_container {
            return Err(DomError::ChildrenNotAllowed);
        }
        if index > self.children.len() {
            return Err(DomError::IndexOutOfBounds);
        }

        let mut child = child;
        let inserted = if matches!(child.kind, NodeKind::DocumentFragment) {
            std::mem::take(&mut child.children)
        } else {
            vec![child]
        };

        match self.kind {
            NodeKind::Document => {
                validate_owned_document_sequence(&self.children, &inserted, index, None)?;
            }
            NodeKind::Element { .. } | NodeKind::DocumentFragment => {
                validate_owned_fragment_children(&inserted)?;
            }
            _ => return Err(DomError::ChildrenNotAllowed),
        }
        self.children.splice(index..index, inserted);
        Ok(())
    }

    /// Replaces the child at the given index and returns the detached previous child.
    ///
    /// Document replacements are validated before mutation: only comments, at most one
    /// DocumentType before the document element, and at most one element are permitted.
    /// Element parents reject Document and DocumentType nodes.
    pub fn replace_child(&mut self, index: usize, child: Node) -> Result<Node, DomError> {
        let is_container = matches!(
            self.kind,
            NodeKind::Document | NodeKind::Element { .. } | NodeKind::DocumentFragment
        );
        if !is_container {
            return Err(DomError::ChildrenNotAllowed);
        }
        if index >= self.children.len() {
            return Err(DomError::IndexOutOfBounds);
        }

        let mut child = child;
        let inserted = if matches!(child.kind, NodeKind::DocumentFragment) {
            std::mem::take(&mut child.children)
        } else {
            vec![child]
        };
        match self.kind {
            NodeKind::Document => {
                validate_owned_document_sequence(&self.children, &inserted, index, Some(index))?;
            }
            NodeKind::Element { .. } | NodeKind::DocumentFragment => {
                validate_owned_fragment_children(&inserted)?;
            }
            _ => return Err(DomError::ChildrenNotAllowed),
        }

        let replaced = self.children.remove(index);
        self.children.splice(index..index, inserted);
        Ok(replaced)
    }

    /// Removes and returns the child at the given index.
    pub fn remove_child(&mut self, index: usize) -> Result<Node, DomError> {
        match self.kind {
            NodeKind::Document | NodeKind::Element { .. } | NodeKind::DocumentFragment => {
                if index >= self.children.len() {
                    return Err(DomError::IndexOutOfBounds);
                }
                Ok(self.children.remove(index))
            }
            NodeKind::Text { .. } | NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {
                Err(DomError::ChildrenNotAllowed)
            }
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
    fn owned_document_fragment_splices_children_and_becomes_empty() {
        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::text("before"))
            .expect("fragment accepts text");
        fragment
            .append_child(Node::element("span", vec![]))
            .expect("fragment accepts elements");
        fragment
            .append_child(Node::comment("after"))
            .expect("fragment accepts comments");

        let mut parent = Node::element("div", vec![]);
        parent
            .append_child(fragment)
            .expect("DocumentFragment children are spliced into the parent");

        assert_eq!(parent.children().len(), 3);
        assert!(matches!(
            parent.children()[0].kind(),
            NodeKind::Text { data } if data == "before"
        ));
        assert!(matches!(
            parent.children()[1].kind(),
            NodeKind::Element { local_name, .. } if local_name == "span"
        ));
        assert!(matches!(
            parent.children()[2].kind(),
            NodeKind::Comment { data } if data == "after"
        ));
    }

    #[test]
    fn owned_document_accepts_fragment_with_comment_and_single_element() {
        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::comment("before"))
            .expect("fragment accepts comment");
        fragment
            .append_child(Node::element("html", vec![]))
            .expect("fragment accepts element");
        fragment
            .append_child(Node::comment("after"))
            .expect("fragment accepts second comment");

        let mut document = Node::document();
        document
            .append_child(fragment)
            .expect("valid fragment contents satisfy Document constraints");

        assert_eq!(document.children().len(), 3);
        assert!(matches!(
            document.children()[0].kind(),
            NodeKind::Comment { .. }
        ));
        assert!(
            matches!(document.children()[1].kind(), NodeKind::Element { local_name, .. } if local_name == "html")
        );
        assert!(matches!(
            document.children()[2].kind(),
            NodeKind::Comment { .. }
        ));
    }

    #[test]
    fn owned_document_rejects_fragment_with_text_without_partial_insertion() {
        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::element("html", vec![]))
            .expect("fragment accepts element");
        fragment
            .append_child(Node::text("invalid at Document level"))
            .expect("fragment accepts text");

        let mut document = Node::document();
        assert_eq!(
            document.append_child(fragment),
            Err(DomError::InvalidDocumentStructure)
        );
        assert!(document.children().is_empty());
    }

    #[test]
    fn owned_document_fragment_cannot_hold_document_type_or_nested_document() {
        let mut fragment = Node::document_fragment();
        assert_eq!(
            fragment.append_child(Node::document_type("html", None, None)),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            fragment.append_child(Node::document()),
            Err(DomError::HierarchyRequest)
        );
        assert!(fragment.children().is_empty());
    }

    #[test]
    fn owned_document_rejects_multi_element_fragment_atomically() {
        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::element("html", vec![]))
            .expect("first element added to fragment");
        fragment
            .append_child(Node::element("second", vec![]))
            .expect("second element added to fragment");

        let mut document = Node::document();
        assert_eq!(
            document.append_child(fragment),
            Err(DomError::InvalidDocumentStructure)
        );
        assert!(document.children().is_empty());
    }

    #[test]
    fn owned_document_replacement_splices_valid_fragment_without_losing_doctype() {
        let mut document = Node::document();
        document
            .append_child(Node::document_type("html", None, None))
            .expect("doctype added");
        document
            .append_child(Node::element("old", vec![]))
            .expect("old document element added");
        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::comment("before-root"))
            .expect("fragment comment added");
        fragment
            .append_child(Node::element("html", vec![]))
            .expect("new document element added");
        fragment
            .append_child(Node::comment("after-root"))
            .expect("final fragment comment added");

        let replaced = document
            .replace_child(1, fragment)
            .expect("fragment replaces the document element");
        assert!(
            matches!(replaced.kind(), NodeKind::Element { local_name, .. } if local_name == "old")
        );
        assert_eq!(document.children().len(), 4);
        assert!(matches!(
            document.children()[0].kind(),
            NodeKind::DocumentType { .. }
        ));
        assert!(
            matches!(document.children()[1].kind(), NodeKind::Comment { data } if data == "before-root")
        );
        assert!(
            matches!(document.children()[2].kind(), NodeKind::Element { local_name, .. } if local_name == "html")
        );
        assert!(
            matches!(document.children()[3].kind(), NodeKind::Comment { data } if data == "after-root")
        );
    }

    #[test]
    fn owned_replace_child_splices_fragment_children_at_the_replaced_position() {
        let mut parent = Node::element("div", vec![]);
        parent
            .append_child(Node::text("before"))
            .expect("first child is added");
        parent
            .append_child(Node::text("old"))
            .expect("old child is added");
        parent
            .append_child(Node::text("after"))
            .expect("last child is added");

        let mut fragment = Node::document_fragment();
        fragment
            .append_child(Node::element("b", vec![]))
            .expect("fragment accepts first child");
        fragment
            .append_child(Node::element("i", vec![]))
            .expect("fragment accepts second child");

        let replaced = parent
            .replace_child(1, fragment)
            .expect("fragment replaces the old child");
        assert!(matches!(replaced.kind(), NodeKind::Text { data } if data == "old"));
        assert_eq!(parent.children().len(), 4);
        assert!(matches!(parent.children()[0].kind(), NodeKind::Text { data } if data == "before"));
        assert!(
            matches!(parent.children()[1].kind(), NodeKind::Element { local_name, .. } if local_name == "b")
        );
        assert!(
            matches!(parent.children()[2].kind(), NodeKind::Element { local_name, .. } if local_name == "i")
        );
        assert!(matches!(parent.children()[3].kind(), NodeKind::Text { data } if data == "after"));
    }

    #[test]
    fn document_accepts_one_element_and_comments_but_not_text() {
        let mut document = Node::document();
        let mut html = Node::element("html", vec![Attribute::new("lang", "en")]);
        html.append_child(Node::text("hello"))
            .expect("element accepts children");
        document
            .append_child(Node::comment("before"))
            .expect("document accepts comments");
        document
            .append_child(html)
            .expect("document accepts its document element");

        assert_eq!(document.children().len(), 2);
        assert_eq!(document.children()[1].children().len(), 1);
        assert_eq!(
            document.append_child(Node::text("outside")),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(
            document.append_child(Node::element("body", vec![])),
            Err(DomError::InvalidDocumentStructure)
        );
        assert!(matches!(document.kind(), NodeKind::Document));
    }

    #[test]
    fn owned_document_type_must_be_unique_and_precede_the_document_element() {
        let mut document = Node::document();
        let doctype = Node::document_type("html", None, None);
        document
            .append_child(doctype.clone())
            .expect("Document accepts a doctype");
        document
            .append_child(Node::element("html", vec![]))
            .expect("document element follows the doctype");

        assert!(matches!(
            document.children()[0].kind(),
            NodeKind::DocumentType { name, .. } if name == "html"
        ));
        assert_eq!(
            document.insert_child(2, Node::document_type("svg", None, None)),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(
            document.insert_child(0, Node::element("body", vec![])),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(document.children().len(), 2);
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
    fn owned_child_replacement_is_validated_and_returns_old_child() {
        let mut document = Node::document();
        document
            .append_child(Node::element("html", vec![]))
            .expect("document element is attached");

        assert_eq!(
            document.replace_child(0, Node::text("invalid")),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(document.children(), &[Node::element("html", vec![])]);

        let old = document
            .replace_child(0, Node::element("main", vec![]))
            .expect("document element can be replaced");
        assert_eq!(old, Node::element("html", vec![]));
        assert_eq!(document.children(), &[Node::element("main", vec![])]);
    }

    #[test]
    fn element_attributes_can_be_read_set_and_removed() {
        let mut element = Node::element(
            "input",
            vec![
                Attribute::new("type", "text"),
                Attribute::new("name", "query"),
            ],
        );

        assert_eq!(element.get_attribute("type"), Ok(Some("text")));
        element
            .set_attribute("type", "search")
            .expect("existing attribute can be updated");
        element
            .set_attribute("placeholder", "Search")
            .expect("new attribute can be added");

        assert_eq!(element.get_attribute("type"), Ok(Some("search")));
        assert_eq!(element.get_attribute("placeholder"), Ok(Some("Search")));
        assert_eq!(
            element.remove_attribute("name"),
            Ok(Some("query".to_owned()))
        );
        assert_eq!(element.remove_attribute("missing"), Ok(None));

        let NodeKind::Element { attributes, .. } = element.kind() else {
            panic!("expected element node");
        };
        assert_eq!(
            attributes
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            vec!["type", "placeholder"]
        );
    }

    #[test]
    fn element_metadata_can_be_read_without_matching_node_internals() {
        let element = Node::element(
            "section",
            vec![
                Attribute::new("id", "content"),
                Attribute::new("role", "main"),
            ],
        );

        assert_eq!(element.local_name(), Ok("section"));
        assert_eq!(
            element.attributes(),
            Ok(&[
                Attribute::new("id", "content"),
                Attribute::new("role", "main")
            ][..])
        );
    }

    #[test]
    fn element_metadata_accessors_reject_non_elements() {
        let document = Node::document();
        assert_eq!(document.local_name(), Err(DomError::NotAnElement));
        assert_eq!(document.attributes(), Err(DomError::NotAnElement));
    }

    #[test]
    fn element_text_content_concatenates_descendant_text_in_tree_order() {
        let mut element = Node::element("div", vec![]);
        element
            .append_child(Node::text("Hello "))
            .expect("element accepts text");
        let mut nested = Node::element("span", vec![]);
        nested
            .append_child(Node::text("from"))
            .expect("element accepts text");
        nested
            .append_child(Node::comment("ignored"))
            .expect("element accepts comments");
        nested
            .append_child(Node::text(" LibreCore"))
            .expect("element accepts text");
        element
            .append_child(nested)
            .expect("element accepts nested elements");
        element
            .append_child(Node::comment("also ignored"))
            .expect("element accepts comments");
        element
            .append_child(Node::text("!"))
            .expect("element accepts text");

        assert_eq!(
            element.text_content(),
            Some("Hello from LibreCore!".to_owned())
        );
    }

    #[test]
    fn get_element_by_id_searches_in_tree_order_and_matches_case_sensitively() {
        let mut document = Node::document();
        let mut first = Node::element("section", vec![Attribute::new("id", "target")]);
        let second = Node::element("div", vec![Attribute::new("id", "target")]);
        first
            .append_child(Node::element("span", vec![Attribute::new("id", "nested")]))
            .expect("section accepts nested element");
        document
            .append_child(first)
            .expect("document accepts first element");
        assert_eq!(
            document
                .get_element_by_id("target")
                .and_then(|node| node.local_name().ok()),
            Some("section")
        );
        assert_eq!(
            document
                .get_element_by_id("nested")
                .and_then(|node| node.local_name().ok()),
            Some("span")
        );
        assert_eq!(document.get_element_by_id("TARGET"), None);
        assert_eq!(document.get_element_by_id("missing"), None);
        assert_eq!(
            second
                .get_element_by_id("target")
                .and_then(|node| node.local_name().ok()),
            Some("div")
        );
    }

    #[test]
    fn text_content_handles_text_comment_empty_element_and_document_nodes() {
        let text = Node::text("plain text");
        let comment = Node::comment("comment data");
        let empty_element = Node::element("div", vec![]);
        let document = Node::document();

        assert_eq!(text.text_content(), Some("plain text".to_owned()));
        assert_eq!(comment.text_content(), Some("comment data".to_owned()));
        assert_eq!(empty_element.text_content(), Some(String::new()));
        assert_eq!(document.text_content(), None);
    }

    #[test]
    fn text_and_comment_character_data_can_be_read_replaced_and_appended() {
        let mut text = Node::text("first");
        let mut comment = Node::comment("note");

        assert_eq!(text.character_data(), Ok("first"));
        text.append_character_data(" second")
            .expect("text data can be appended");
        assert_eq!(text.character_data(), Ok("first second"));
        text.set_character_data("replacement")
            .expect("text data can be replaced");
        assert_eq!(text.character_data(), Ok("replacement"));

        comment
            .append_character_data(" updated")
            .expect("comment data can be appended");
        assert_eq!(comment.character_data(), Ok("note updated"));
        comment
            .set_character_data("final")
            .expect("comment data can be replaced");
        assert_eq!(comment.character_data(), Ok("final"));
    }

    #[test]
    fn character_data_operations_reject_document_and_element_nodes() {
        let mut document = Node::document();
        let mut element = Node::element("div", vec![]);

        assert_eq!(document.character_data(), Err(DomError::NotCharacterData));
        assert_eq!(
            document.set_character_data("value"),
            Err(DomError::NotCharacterData)
        );
        assert_eq!(
            element.append_character_data("value"),
            Err(DomError::NotCharacterData)
        );
        assert_eq!(element.character_data(), Err(DomError::NotCharacterData));
    }

    #[test]
    fn normalize_removes_empty_text_and_merges_adjacent_text_recursively() {
        let mut root = Node::element("div", vec![]);
        root.append_child(Node::text("Hello"))
            .expect("root accepts text");
        root.append_child(Node::text(""))
            .expect("root accepts empty text");
        root.append_child(Node::text(" world"))
            .expect("root accepts text");
        root.append_child(Node::comment("boundary"))
            .expect("root accepts comments");
        root.append_child(Node::text(""))
            .expect("root accepts empty text");
        root.append_child(Node::text("!"))
            .expect("root accepts text");

        let mut nested = Node::element("span", vec![]);
        nested
            .append_child(Node::text("nested "))
            .expect("nested element accepts text");
        nested
            .append_child(Node::text("text"))
            .expect("nested element accepts text");
        root.append_child(nested)
            .expect("root accepts nested element");

        root.normalize();

        assert_eq!(root.children().len(), 4);
        assert_eq!(
            root.children()[0].kind(),
            &NodeKind::Text {
                data: "Hello world".to_owned()
            }
        );
        assert_eq!(
            root.children()[1].kind(),
            &NodeKind::Comment {
                data: "boundary".to_owned()
            }
        );
        assert_eq!(
            root.children()[2].kind(),
            &NodeKind::Text {
                data: "!".to_owned()
            }
        );
        assert_eq!(
            root.children()[3].text_content(),
            Some("nested text".to_owned())
        );
        root.normalize();
        assert_eq!(root.children().len(), 4);
    }

    #[test]
    fn attribute_operations_reject_non_element_nodes() {
        let mut document = Node::document();
        assert_eq!(document.get_attribute("lang"), Err(DomError::NotAnElement));
        assert_eq!(
            document.set_attribute("lang", "en"),
            Err(DomError::NotAnElement)
        );
        assert_eq!(
            document.remove_attribute("lang"),
            Err(DomError::NotAnElement)
        );
    }

    #[test]
    fn text_nodes_cannot_contain_children() {
        let mut text = Node::text("hello");
        assert_eq!(
            text.append_child(Node::comment("not allowed")),
            Err(DomError::ChildrenNotAllowed)
        );
        assert_eq!(
            text.replace_child(0, Node::comment("not allowed")),
            Err(DomError::ChildrenNotAllowed)
        );
    }

    #[test]
    fn owned_get_element_by_id_matches_only_first_id_attribute() {
        let div = Node::element(
            "div",
            vec![
                Attribute::new("id", "first"),
                Attribute::new("id", "second"),
            ],
        );
        assert!(div.get_element_by_id("first").is_some());
        assert!(div.get_element_by_id("second").is_none());
    }

    #[test]
    fn deeply_nested_owned_tree_handles_text_normalize_and_drop_iteratively() {
        let mut node = Node::text("leaf");
        for _ in 0..20_000 {
            let mut wrapper = Node::element("div", vec![]);
            wrapper.append_child(node).expect("attach");
            node = wrapper;
        }
        assert_eq!(node.text_content(), Some("leaf".to_owned()));
        node.normalize();
        drop(node);
    }
}
