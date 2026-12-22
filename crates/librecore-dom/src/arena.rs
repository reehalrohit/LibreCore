// SPDX-License-Identifier: GPL-3.0-only
//! Arena-backed DOM storage with stable, generational node identifiers.

use super::{Attribute, DomError, NodeKind};

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TREE_ID: AtomicU64 = AtomicU64::new(1);

fn next_tree_id() -> u64 {
    let mut current = NEXT_TREE_ID.load(Ordering::Relaxed);
    loop {
        let next = current
            .checked_add(1)
            .expect("DOM tree identifier space exhausted");
        match NEXT_TREE_ID.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return current,
            Err(observed) => current = observed,
        }
    }
}

/// A stable handle to a node in a DomTree.
///
/// Identifiers are opaque and must be used with the tree that created them. Destroying a node
/// invalidates its identifier; later reuse of the same slot receives a different generation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NodeId {
    tree_id: u64,
    slot: u32,
    generation: u32,
}

#[derive(Debug)]
struct ArenaNode {
    kind: NodeKind,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
}

#[derive(Debug)]
struct NodeSlot {
    generation: u32,
    node: Option<ArenaNode>,
}

/// An arena-backed document tree with stable node identifiers and parent relationships.
///
/// This is the new DOM storage foundation. The older owned Node remains available
/// while the HTML parser is migrated in a separate step.
#[derive(Debug)]
pub struct DomTree {
    tree_id: u64,
    slots: Vec<NodeSlot>,
    free_slots: Vec<u32>,
    document: NodeId,
}

impl DomTree {
    /// Creates a tree containing one document root.
    #[must_use]
    pub fn new() -> Self {
        let tree_id = next_tree_id();
        let document = NodeId {
            tree_id,
            slot: 0,
            generation: 1,
        };
        Self {
            tree_id,
            slots: vec![NodeSlot {
                generation: 1,
                node: Some(ArenaNode {
                    kind: NodeKind::Document,
                    parent: None,
                    children: Vec::new(),
                }),
            }],
            free_slots: Vec::new(),
            document,
        }
    }

    /// Returns the identifier of this tree's document root.
    #[must_use]
    pub const fn document_node(&self) -> NodeId {
        self.document
    }

    /// Checks the arena's storage and tree relationships.
    ///
    /// Detached nodes are permitted. Every live child reference must point to a live node in
    /// this tree, parent and child links must agree, containers must be valid, and the document
    /// root must be unique and parentless. The slot free list is checked as part of the audit.
    pub fn validate_invariants(&self) -> Result<(), DomError> {
        if self.document.tree_id != self.tree_id
            || !matches!(self.node(self.document)?.kind, NodeKind::Document)
            || self.node(self.document)?.parent.is_some()
        {
            return Err(DomError::InvariantViolation);
        }

        let mut free_slots = HashSet::with_capacity(self.free_slots.len());
        for slot_index in &self.free_slots {
            if !free_slots.insert(*slot_index) {
                return Err(DomError::InvariantViolation);
            }

            let slot = self
                .slots
                .get(*slot_index as usize)
                .ok_or(DomError::InvariantViolation)?;
            if slot.generation == 0 || slot.generation == u32::MAX || slot.node.is_some() {
                return Err(DomError::InvariantViolation);
            }
        }

        let mut document_count = 0usize;
        let mut seen_as_child = HashSet::new();
        let mut nodes_with_parent = Vec::new();
        for (slot_index, slot) in self.slots.iter().enumerate() {
            if slot.generation == 0 {
                return Err(DomError::InvariantViolation);
            }

            let slot_number =
                u32::try_from(slot_index).map_err(|_| DomError::InvariantViolation)?;
            let Some(node) = slot.node.as_ref() else {
                if slot.generation != u32::MAX && !free_slots.contains(&slot_number) {
                    return Err(DomError::InvariantViolation);
                }
                continue;
            };

            if free_slots.contains(&slot_number) {
                return Err(DomError::InvariantViolation);
            }

            let id = NodeId {
                tree_id: self.tree_id,
                slot: slot_number,
                generation: slot.generation,
            };

            match &node.kind {
                NodeKind::Document => {
                    document_count += 1;
                    if id != self.document || node.parent.is_some() {
                        return Err(DomError::InvariantViolation);
                    }
                    let mut element_position = None;
                    let mut doctype_position = None;
                    for (position, child_id) in node.children.iter().enumerate() {
                        let child = self
                            .node(*child_id)
                            .map_err(|_| DomError::InvariantViolation)?;
                        match &child.kind {
                            NodeKind::Element { .. } => {
                                if element_position.replace(position).is_some() {
                                    return Err(DomError::InvariantViolation);
                                }
                            }
                            NodeKind::DocumentType { .. } => {
                                if doctype_position.replace(position).is_some() {
                                    return Err(DomError::InvariantViolation);
                                }
                            }
                            NodeKind::Comment { .. } => {}
                            _ => return Err(DomError::InvariantViolation),
                        }
                    }
                    if doctype_position
                        .zip(element_position)
                        .is_some_and(|(doctype, element)| doctype > element)
                    {
                        return Err(DomError::InvariantViolation);
                    }
                }
                NodeKind::Element { .. } | NodeKind::DocumentFragment => {}
                NodeKind::Text { .. }
                | NodeKind::Comment { .. }
                | NodeKind::DocumentType { .. } => {
                    if !node.children.is_empty() {
                        return Err(DomError::InvariantViolation);
                    }
                }
            }

            let mut unique_children = HashSet::with_capacity(node.children.len());
            for child_id in &node.children {
                if !unique_children.insert(*child_id) {
                    return Err(DomError::InvariantViolation);
                }

                let child = self
                    .node(*child_id)
                    .map_err(|_| DomError::InvariantViolation)?;
                if matches!(&child.kind, NodeKind::Document | NodeKind::DocumentFragment)
                    || (matches!(&child.kind, NodeKind::DocumentType { .. })
                        && !matches!(&node.kind, NodeKind::Document))
                    || child.parent != Some(id)
                {
                    return Err(DomError::InvariantViolation);
                }
                // A child appearing in two distinct parents is rejected immediately.
                if !seen_as_child.insert(*child_id) {
                    return Err(DomError::InvariantViolation);
                }
            }

            if let Some(parent_id) = node.parent {
                let parent = self
                    .node(parent_id)
                    .map_err(|_| DomError::InvariantViolation)?;
                if !matches!(
                    &parent.kind,
                    NodeKind::Document | NodeKind::Element { .. } | NodeKind::DocumentFragment
                ) {
                    return Err(DomError::InvariantViolation);
                }
                nodes_with_parent.push(id);
            }
        }

        if nodes_with_parent
            .iter()
            .any(|id| !seen_as_child.contains(id))
        {
            return Err(DomError::InvariantViolation);
        }

        if document_count != 1 {
            return Err(DomError::InvariantViolation);
        }

        // A parent cycle would make ancestor traversal and mutation unsafe. Cache completed
        // paths so the full audit remains linear in the number of live nodes.
        let mut completed = HashSet::new();
        for (slot_index, slot) in self.slots.iter().enumerate() {
            if slot.node.is_none() {
                continue;
            }

            let start = NodeId {
                tree_id: self.tree_id,
                slot: u32::try_from(slot_index).map_err(|_| DomError::InvariantViolation)?,
                generation: slot.generation,
            };
            if completed.contains(&start) {
                continue;
            }

            let mut path = Vec::new();
            let mut current_path = HashSet::new();
            let mut current = Some(start);
            while let Some(id) = current {
                if completed.contains(&id) {
                    break;
                }
                if !current_path.insert(id) {
                    return Err(DomError::InvariantViolation);
                }
                path.push(id);
                current = self.node(id)?.parent;
            }
            completed.extend(path);
        }

        Ok(())
    }

    /// Creates a detached element node.
    pub fn create_element(
        &mut self,
        local_name: impl Into<String>,
        attributes: Vec<Attribute>,
    ) -> Result<NodeId, DomError> {
        self.allocate(NodeKind::Element {
            local_name: local_name.into(),
            attributes,
        })
    }

    /// Creates a detached DocumentFragment container.
    pub fn create_document_fragment(&mut self) -> Result<NodeId, DomError> {
        self.allocate(NodeKind::DocumentFragment)
    }

    /// Creates a detached DocumentType node.
    pub fn create_document_type(
        &mut self,
        name: impl Into<String>,
        public_id: Option<String>,
        system_id: Option<String>,
    ) -> Result<NodeId, DomError> {
        self.allocate(NodeKind::DocumentType {
            name: name.into(),
            public_id,
            system_id,
        })
    }

    /// Creates a detached text node.
    pub fn create_text(&mut self, data: impl Into<String>) -> Result<NodeId, DomError> {
        self.allocate(NodeKind::Text { data: data.into() })
    }

    /// Creates a detached comment node.
    pub fn create_comment(&mut self, data: impl Into<String>) -> Result<NodeId, DomError> {
        self.allocate(NodeKind::Comment { data: data.into() })
    }

    /// Returns a node's kind.
    pub fn node_kind(&self, id: NodeId) -> Result<&NodeKind, DomError> {
        Ok(&self.node(id)?.kind)
    }

    /// Returns the data stored by a Text or Comment node.
    pub fn character_data(&self, id: NodeId) -> Result<&str, DomError> {
        match &self.node(id)?.kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => Ok(data),
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Replaces the data stored by a Text or Comment node.
    pub fn set_character_data(
        &mut self,
        id: NodeId,
        data: impl Into<String>,
    ) -> Result<(), DomError> {
        let data = data.into();
        match &mut self.node_mut(id)?.kind {
            NodeKind::Text { data: current } | NodeKind::Comment { data: current } => {
                *current = data;
                Ok(())
            }
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Appends data to a Text or Comment node.
    pub fn append_character_data(&mut self, id: NodeId, suffix: &str) -> Result<(), DomError> {
        match &mut self.node_mut(id)?.kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => {
                data.push_str(suffix);
                Ok(())
            }
            _ => Err(DomError::NotCharacterData),
        }
    }

    /// Returns an element's local name.
    pub fn local_name(&self, id: NodeId) -> Result<&str, DomError> {
        match &self.node(id)?.kind {
            NodeKind::Element { local_name, .. } => Ok(local_name),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Returns an element's attributes in their stored order.
    pub fn attributes(&self, id: NodeId) -> Result<&[Attribute], DomError> {
        match &self.node(id)?.kind {
            NodeKind::Element { attributes, .. } => Ok(attributes),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Returns an element attribute by its exact stored name.
    pub fn get_attribute(&self, id: NodeId, name: &str) -> Result<Option<&str>, DomError> {
        match &self.node(id)?.kind {
            NodeKind::Element { attributes, .. } => Ok(attributes
                .iter()
                .find(|attribute| attribute.name == name)
                .map(|attribute| attribute.value.as_str())),
            _ => Err(DomError::NotAnElement),
        }
    }

    /// Sets an element attribute, preserving its position when updating an existing name.
    ///
    /// New attributes are appended. Attribute names are matched exactly; callers are responsible
    /// for normalization.
    pub fn set_attribute(
        &mut self,
        id: NodeId,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), DomError> {
        let name = name.into();
        let value = value.into();
        match &mut self.node_mut(id)?.kind {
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
    pub fn remove_attribute(&mut self, id: NodeId, name: &str) -> Result<Option<String>, DomError> {
        match &mut self.node_mut(id)?.kind {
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

    /// Returns a node's parent, or None when it is detached or is the document root.
    pub fn parent(&self, id: NodeId) -> Result<Option<NodeId>, DomError> {
        Ok(self.node(id)?.parent)
    }

    /// Returns a node's children in tree order.
    pub fn children(&self, id: NodeId) -> Result<&[NodeId], DomError> {
        Ok(&self.node(id)?.children)
    }

    /// Returns whether the node is the same as or a descendant of the supplied ancestor.
    ///
    /// Detached subtrees are supported. A corrupt parent cycle is reported as an invariant error.
    pub fn contains(&self, ancestor: NodeId, node: NodeId) -> Result<bool, DomError> {
        self.node(ancestor)?;
        let mut visited = HashSet::new();
        let mut current = Some(node);

        while let Some(id) = current {
            if id == ancestor {
                return Ok(true);
            }
            if !visited.insert(id) {
                return Err(DomError::InvariantViolation);
            }
            current = self.parent(id)?;
        }

        Ok(false)
    }

    /// Returns whether a node is connected to this tree's Document node.
    ///
    /// The Document node is considered connected to itself. Nodes in detached subtrees return
    /// false even when they have parent/child relationships within that detached subtree.
    pub fn is_connected(&self, id: NodeId) -> Result<bool, DomError> {
        let mut visited = HashSet::new();
        let mut current = Some(id);

        while let Some(candidate) = current {
            if candidate == self.document {
                return Ok(true);
            }
            if !visited.insert(candidate) {
                return Err(DomError::InvariantViolation);
            }
            current = self.parent(candidate)?;
        }

        Ok(false)
    }

    /// Returns the previous sibling in the parent's child list, if one exists.
    pub fn previous_sibling(&self, id: NodeId) -> Result<Option<NodeId>, DomError> {
        let Some(parent) = self.parent(id)? else {
            return Ok(None);
        };
        let siblings = self.children(parent)?;
        let index = siblings
            .iter()
            .position(|candidate| *candidate == id)
            .ok_or(DomError::NotAChild)?;
        Ok(index.checked_sub(1).map(|previous| siblings[previous]))
    }

    /// Returns the next sibling in the parent's child list, if one exists.
    pub fn next_sibling(&self, id: NodeId) -> Result<Option<NodeId>, DomError> {
        let Some(parent) = self.parent(id)? else {
            return Ok(None);
        };
        let siblings = self.children(parent)?;
        let index = siblings
            .iter()
            .position(|candidate| *candidate == id)
            .ok_or(DomError::NotAChild)?;
        Ok(siblings.get(index + 1).copied())
    }

    /// Appends a child, moving it from its previous parent when necessary.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), DomError> {
        let index = self.children(parent)?.len();
        self.insert_child(parent, index, child)
    }

    /// Inserts a child before the supplied child index.
    ///
    /// The index is measured before the move. A child already in this tree is detached from its
    /// old parent first. Inserting an ancestor beneath its descendant is rejected.
    pub fn insert_child(
        &mut self,
        parent: NodeId,
        index: usize,
        child: NodeId,
    ) -> Result<(), DomError> {
        let parent_is_document = match &self.node(parent)?.kind {
            NodeKind::Document => true,
            NodeKind::Element { .. } | NodeKind::DocumentFragment => false,
            NodeKind::Text { .. } | NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {
                return Err(DomError::ChildrenNotAllowed);
            }
        };

        let (child_is_fragment, child_is_doctype) = match &self.node(child)?.kind {
            NodeKind::Document => return Err(DomError::HierarchyRequest),
            NodeKind::DocumentFragment => (true, false),
            NodeKind::DocumentType { .. } => (false, true),
            NodeKind::Element { .. } | NodeKind::Text { .. } | NodeKind::Comment { .. } => {
                (false, false)
            }
        };
        if child_is_fragment {
            return self.splice_document_fragment(parent, index, child, None);
        }
        if child_is_doctype && !parent_is_document {
            return Err(DomError::HierarchyRequest);
        }

        let mut ancestor = Some(parent);
        while let Some(candidate) = ancestor {
            if candidate == child {
                return Err(DomError::HierarchyRequest);
            }
            ancestor = self.parent(candidate)?;
        }

        let parent_length = self.children(parent)?.len();
        if index > parent_length {
            return Err(DomError::IndexOutOfBounds);
        }

        let old_parent = self.parent(child)?;
        let mut insertion_index = index;
        let mut old_index_in_parent = None;
        if let Some(old_parent_id) = old_parent {
            let old_children = self.children(old_parent_id)?;
            let old_index = old_children
                .iter()
                .position(|candidate| *candidate == child)
                .ok_or(DomError::NotAChild)?;
            old_index_in_parent = Some(old_index);
            if old_parent_id == parent {
                if old_index == index {
                    return Ok(());
                }
                if old_index < index {
                    insertion_index -= 1;
                }
            }
        }

        self.validate_document_insertion(parent, child, None, index)?;

        if let (Some(old_parent_id), Some(old_index)) = (old_parent, old_index_in_parent) {
            self.node_mut(old_parent_id)?.children.remove(old_index);
        }

        self.node_mut(parent)?
            .children
            .insert(insertion_index, child);
        self.node_mut(child)?.parent = Some(parent);
        Ok(())
    }

    /// Detaches a child and returns its identifier.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> Result<NodeId, DomError> {
        match &self.node(parent)?.kind {
            NodeKind::Document | NodeKind::Element { .. } | NodeKind::DocumentFragment => {}
            NodeKind::Text { .. } | NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {
                return Err(DomError::ChildrenNotAllowed);
            }
        }

        self.node(child)?;
        let parent_node = self.node_mut(parent)?;
        let index = parent_node
            .children
            .iter()
            .position(|candidate| *candidate == child)
            .ok_or(DomError::NotAChild)?;
        parent_node.children.remove(index);
        self.node_mut(child)?.parent = None;
        Ok(child)
    }

    /// Replaces a direct child with another node and returns the detached old child.
    ///
    /// The new child is moved from its existing parent when necessary. Replacing a node with
    /// itself is a no-op. Ancestor insertion and Document-as-child requests are rejected before
    /// the existing child is removed.
    pub fn replace_child(
        &mut self,
        parent: NodeId,
        old_child: NodeId,
        new_child: NodeId,
    ) -> Result<NodeId, DomError> {
        let parent_is_document = match &self.node(parent)?.kind {
            NodeKind::Document => true,
            NodeKind::Element { .. } | NodeKind::DocumentFragment => false,
            NodeKind::Text { .. } | NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {
                return Err(DomError::ChildrenNotAllowed);
            }
        };

        self.node(old_child)?;
        let index = self
            .children(parent)?
            .iter()
            .position(|candidate| *candidate == old_child)
            .ok_or(DomError::NotAChild)?;

        self.node(new_child)?;
        if old_child == new_child {
            return Ok(old_child);
        }
        let (new_is_fragment, new_is_doctype) = match &self.node(new_child)?.kind {
            NodeKind::Document => return Err(DomError::HierarchyRequest),
            NodeKind::DocumentFragment => (true, false),
            NodeKind::DocumentType { .. } => (false, true),
            NodeKind::Element { .. } | NodeKind::Text { .. } | NodeKind::Comment { .. } => {
                (false, false)
            }
        };
        if new_is_fragment {
            self.splice_document_fragment(parent, index, new_child, Some(old_child))?;
            return Ok(old_child);
        }
        if new_is_doctype && !parent_is_document {
            return Err(DomError::HierarchyRequest);
        }

        let mut ancestor = Some(parent);
        while let Some(candidate) = ancestor {
            if candidate == new_child {
                return Err(DomError::HierarchyRequest);
            }
            ancestor = self.parent(candidate)?;
        }

        self.validate_document_insertion(parent, new_child, Some(old_child), index)?;

        self.remove_child(parent, old_child)?;
        self.insert_child(parent, index, new_child)?;
        Ok(old_child)
    }

    fn splice_document_fragment(
        &mut self,
        parent: NodeId,
        insertion_index: usize,
        fragment: NodeId,
        replaced: Option<NodeId>,
    ) -> Result<(), DomError> {
        if parent == fragment {
            return Err(DomError::HierarchyRequest);
        }
        let parent_is_document = match &self.node(parent)?.kind {
            NodeKind::Document => true,
            NodeKind::Element { .. } | NodeKind::DocumentFragment => false,
            _ => return Err(DomError::ChildrenNotAllowed),
        };
        let fragment_children = self.children(fragment)?.to_vec();

        for child in &fragment_children {
            if matches!(
                &self.node(*child)?.kind,
                NodeKind::Document | NodeKind::DocumentType { .. } | NodeKind::DocumentFragment
            ) {
                return Err(DomError::HierarchyRequest);
            }
        }

        for child in &fragment_children {
            let mut ancestor = Some(parent);
            while let Some(candidate) = ancestor {
                if candidate == *child {
                    return Err(DomError::HierarchyRequest);
                }
                ancestor = self.parent(candidate)?;
            }
        }

        if parent_is_document {
            self.validate_document_fragment_insertion(
                parent,
                &fragment_children,
                insertion_index,
                replaced,
            )?;
        } else if insertion_index > self.children(parent)?.len() {
            return Err(DomError::IndexOutOfBounds);
        }

        if let Some(replaced) = replaced {
            self.remove_child(parent, replaced)?;
        }

        for (offset, child) in fragment_children.into_iter().enumerate() {
            self.insert_child(parent, insertion_index + offset, child)?;
        }
        Ok(())
    }

    fn validate_document_fragment_insertion(
        &self,
        parent: NodeId,
        inserted: &[NodeId],
        insertion_index: usize,
        replaced: Option<NodeId>,
    ) -> Result<(), DomError> {
        let children = self.children(parent)?;
        if insertion_index > children.len() {
            return Err(DomError::IndexOutOfBounds);
        }
        let removed_before = usize::from(replaced.is_some_and(|node| {
            children
                .iter()
                .position(|child| *child == node)
                .is_some_and(|position| position < insertion_index)
        }));
        let effective_index = insertion_index
            .checked_sub(removed_before)
            .ok_or(DomError::InvalidDocumentStructure)?;
        let mut projected: Vec<NodeId> = children
            .iter()
            .copied()
            .filter(|child| Some(*child) != replaced)
            .collect();
        if effective_index > projected.len() {
            return Err(DomError::IndexOutOfBounds);
        }
        projected.splice(effective_index..effective_index, inserted.iter().copied());

        let mut element_seen = false;
        let mut doctype_seen = false;
        for child in projected {
            match &self.node(child)?.kind {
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

    fn validate_document_insertion(
        &self,
        parent: NodeId,
        candidate: NodeId,
        replaced: Option<NodeId>,
        insertion_index: usize,
    ) -> Result<(), DomError> {
        if !matches!(&self.node(parent)?.kind, NodeKind::Document) {
            return Ok(());
        }

        let children = self.children(parent)?;
        if insertion_index > children.len() {
            return Err(DomError::IndexOutOfBounds);
        }
        let effective_index = children
            .iter()
            .take(insertion_index)
            .filter(|child| **child != candidate && Some(**child) != replaced)
            .count();

        let remaining: Vec<NodeId> = children
            .iter()
            .copied()
            .filter(|child| *child != candidate && Some(*child) != replaced)
            .collect();
        let element_position = remaining.iter().position(|child| {
            matches!(
                self.node(*child).map(|node| &node.kind),
                Ok(NodeKind::Element { .. })
            )
        });
        let doctype_position = remaining.iter().position(|child| {
            matches!(
                self.node(*child).map(|node| &node.kind),
                Ok(NodeKind::DocumentType { .. })
            )
        });

        match &self.node(candidate)?.kind {
            NodeKind::Comment { .. } => Ok(()),
            NodeKind::DocumentType { .. } => {
                if doctype_position.is_some()
                    || element_position.is_some_and(|position| effective_index > position)
                {
                    Err(DomError::InvalidDocumentStructure)
                } else {
                    Ok(())
                }
            }
            NodeKind::Element { .. } => {
                if element_position.is_some()
                    || doctype_position.is_some_and(|position| effective_index <= position)
                {
                    Err(DomError::InvalidDocumentStructure)
                } else {
                    Ok(())
                }
            }
            NodeKind::DocumentFragment => Err(DomError::InvalidDocumentStructure),
            _ => Err(DomError::InvalidDocumentStructure),
        }
    }

    /// Destroys a detached subtree or removes and destroys an attached subtree.
    ///
    /// Every identifier in the subtree becomes invalid. Reused slots receive a new generation,
    /// preventing stale identifiers from referring to newly allocated nodes.
    pub fn destroy_subtree(&mut self, root: NodeId) -> Result<(), DomError> {
        if matches!(&self.node(root)?.kind, NodeKind::Document) {
            return Err(DomError::DocumentRootCannotBeRemoved);
        }

        let mut pending = vec![root];
        let mut subtree = Vec::new();
        while let Some(id) = pending.pop() {
            let node = self.node(id)?;
            subtree.push(id);
            pending.extend(node.children.iter().copied());
        }

        if let Some(parent) = self.parent(root)? {
            self.remove_child(parent, root)?;
        }

        self.release_nodes(&subtree)
    }

    fn release_nodes(&mut self, ids: &[NodeId]) -> Result<(), DomError> {
        for id in ids.iter().rev() {
            let slot = self
                .slots
                .get_mut(id.slot as usize)
                .ok_or(DomError::InvalidNodeId)?;
            if slot.generation != id.generation || slot.node.is_none() {
                return Err(DomError::InvalidNodeId);
            }
            slot.node = None;
            // u32::MAX is reserved as the retired tombstone generation rejected by
            // validate_invariants when present in free_slots.
            if let Some(next_generation) = slot.generation.checked_add(1) {
                slot.generation = next_generation;
                if next_generation != u32::MAX {
                    self.free_slots.push(id.slot);
                }
            }
        }
        Ok(())
    }

    /// Removes empty descendant Text nodes and merges adjacent Text siblings.
    ///
    /// The first Text node in each adjacent run is retained. Comments and Elements separate
    /// runs; nested Elements, Documents, and DocumentFragments are normalized recursively.
    /// Removed nodes receive invalid handles.
    pub fn normalize(&mut self, root: NodeId) -> Result<(), DomError> {
        let mut pending = vec![root];
        let mut traversal = Vec::new();

        while let Some(id) = pending.pop() {
            let node = self.node(id)?;
            traversal.push(id);
            pending.extend(node.children.iter().copied());
        }

        for parent in traversal.into_iter().rev() {
            let children = std::mem::take(&mut self.node_mut(parent)?.children);
            if children.is_empty() {
                continue;
            }
            let mut kept = Vec::with_capacity(children.len());
            let mut previous_text: Option<NodeId> = None;
            let mut removed = Vec::new();

            for child in children {
                let text_len = match &self.node(child)?.kind {
                    NodeKind::Text { data } => Some(data.len()),
                    NodeKind::Document
                    | NodeKind::DocumentFragment
                    | NodeKind::Element { .. }
                    | NodeKind::Comment { .. }
                    | NodeKind::DocumentType { .. } => None,
                };
                match text_len {
                    Some(0) => {
                        removed.push(child);
                    }
                    Some(_) => {
                        if let Some(previous) = previous_text {
                            let merged = match &mut self.node_mut(child)?.kind {
                                NodeKind::Text { data } => std::mem::take(data),
                                _ => String::new(),
                            };
                            self.append_character_data(previous, &merged)?;
                            removed.push(child);
                        } else {
                            previous_text = Some(child);
                            kept.push(child);
                        }
                    }
                    None => {
                        previous_text = None;
                        kept.push(child);
                    }
                }
            }

            self.node_mut(parent)?.children = kept;
            if !removed.is_empty() {
                self.release_nodes(&removed)?;
            }
        }

        Ok(())
    }

    /// Copies a subtree into the legacy owned-node representation.
    ///
    /// This is a compatibility bridge for callers that still consume `Node` rather than
    /// stable `NodeId` handles. The arena is validated first, and conversion uses an explicit
    /// traversal stack so deeply nested input does not recurse through the Rust call stack.
    pub fn to_owned_node(&self, root: NodeId) -> Result<super::Node, DomError> {
        self.node(root)?;
        self.validate_invariants()?;

        let mut pending = vec![(root, false)];
        let mut built: HashMap<NodeId, super::Node> = HashMap::new();

        while let Some((id, expanded)) = pending.pop() {
            let node = self.node(id)?;
            if expanded {
                let mut children = Vec::with_capacity(node.children.len());
                for child in &node.children {
                    children.push(built.remove(child).ok_or(DomError::InvariantViolation)?);
                }
                built.insert(
                    id,
                    super::Node {
                        kind: node.kind.clone(),
                        children,
                    },
                );
            } else {
                pending.push((id, true));
                for child in node.children.iter().rev() {
                    pending.push((*child, false));
                }
            }
        }

        built.remove(&root).ok_or(DomError::InvariantViolation)
    }

    /// Returns the text content for a node using the supported DOM node kinds.
    ///
    /// Element nodes concatenate descendant text and exclude descendant comments. Text and
    /// Comment nodes return their own data. The Document node returns None.
    pub fn text_content(&self, id: NodeId) -> Result<Option<String>, DomError> {
        match &self.node(id)?.kind {
            NodeKind::Document | NodeKind::DocumentType { .. } => Ok(None),
            NodeKind::Text { data } | NodeKind::Comment { data } => Ok(Some(data.clone())),
            NodeKind::Element { .. } | NodeKind::DocumentFragment => {
                let mut content = String::new();
                let mut pending = self.children(id)?.iter().rev().copied().collect::<Vec<_>>();
                while let Some(descendant) = pending.pop() {
                    let node = self.node(descendant)?;
                    match &node.kind {
                        NodeKind::Text { data } => content.push_str(data),
                        NodeKind::Comment { .. } | NodeKind::DocumentType { .. } => {}
                        NodeKind::Element { .. }
                        | NodeKind::Document
                        | NodeKind::DocumentFragment => {
                            pending.extend(node.children.iter().rev().copied());
                        }
                    }
                }
                Ok(Some(content))
            }
        }
    }

    /// Finds the first descendant element whose exact `id` attribute matches.
    ///
    /// The search includes the supplied root and visits elements in tree order. ID matching is
    /// case-sensitive. Detached subtrees can be searched by passing their root identifier.
    pub fn get_element_by_id(&self, root: NodeId, id: &str) -> Result<Option<NodeId>, DomError> {
        let mut pending = vec![root];
        while let Some(candidate) = pending.pop() {
            let node = self.node(candidate)?;
            if let NodeKind::Element { attributes, .. } = &node.kind {
                if attributes
                    .iter()
                    .find(|attribute| attribute.name == "id")
                    .is_some_and(|attribute| attribute.value == id)
                {
                    return Ok(Some(candidate));
                }
            }
            pending.extend(node.children.iter().rev().copied());
        }
        Ok(None)
    }

    fn allocate(&mut self, kind: NodeKind) -> Result<NodeId, DomError> {
        if let Some(slot_index) = self.free_slots.pop() {
            let slot = self
                .slots
                .get_mut(slot_index as usize)
                .ok_or(DomError::InvariantViolation)?;
            let id = NodeId {
                tree_id: self.tree_id,
                slot: slot_index,
                generation: slot.generation,
            };
            slot.node = Some(ArenaNode {
                kind,
                parent: None,
                children: Vec::new(),
            });
            return Ok(id);
        }

        let slot_index =
            u32::try_from(self.slots.len()).map_err(|_| DomError::NodeIdSpaceExhausted)?;
        let id = NodeId {
            tree_id: self.tree_id,
            slot: slot_index,
            generation: 1,
        };
        self.slots.push(NodeSlot {
            generation: 1,
            node: Some(ArenaNode {
                kind,
                parent: None,
                children: Vec::new(),
            }),
        });
        Ok(id)
    }

    fn node(&self, id: NodeId) -> Result<&ArenaNode, DomError> {
        if id.tree_id != self.tree_id {
            return Err(DomError::InvalidNodeId);
        }
        self.slots
            .get(id.slot as usize)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.node.as_ref())
            .ok_or(DomError::InvalidNodeId)
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut ArenaNode, DomError> {
        if id.tree_id != self.tree_id {
            return Err(DomError::InvalidNodeId);
        }
        self.slots
            .get_mut(id.slot as usize)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.node.as_mut())
            .ok_or(DomError::InvalidNodeId)
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::DomTree;
    use crate::{Attribute, DomError, NodeKind};

    #[test]
    fn arena_document_fragment_splices_children_and_is_left_empty() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("div", vec![])
            .expect("parent allocated");
        tree.append_child(tree.document_node(), parent)
            .expect("parent attached");
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let text = tree.create_text("before").expect("text allocated");
        let span = tree.create_element("span", vec![]).expect("span allocated");
        let comment = tree.create_comment("after").expect("comment allocated");
        tree.append_child(fragment, text)
            .expect("fragment accepts text");
        tree.append_child(fragment, span)
            .expect("fragment accepts elements");
        tree.append_child(fragment, comment)
            .expect("fragment accepts comments");

        tree.append_child(parent, fragment)
            .expect("fragment children are spliced into parent");

        assert_eq!(tree.children(parent), Ok(&[text, span, comment][..]));
        assert!(tree
            .children(fragment)
            .expect("fragment remains live")
            .is_empty());
        assert_eq!(tree.parent(text), Ok(Some(parent)));
        assert_eq!(tree.parent(span), Ok(Some(parent)));
        assert_eq!(tree.parent(comment), Ok(Some(parent)));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_accepts_valid_fragment_contents() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let before = tree.create_comment("before").expect("comment allocated");
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let after = tree.create_comment("after").expect("comment allocated");
        tree.append_child(fragment, before)
            .expect("fragment accepts first comment");
        tree.append_child(fragment, html)
            .expect("fragment accepts document element candidate");
        tree.append_child(fragment, after)
            .expect("fragment accepts final comment");

        tree.append_child(document, fragment)
            .expect("valid fragment contents satisfy Document constraints");

        assert_eq!(tree.children(document), Ok(&[before, html, after][..]));
        assert!(tree
            .children(fragment)
            .expect("fragment remains live")
            .is_empty());
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_rejects_text_from_fragment_without_partial_insertion() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let text = tree.create_text("invalid here").expect("text allocated");
        tree.append_child(fragment, html)
            .expect("fragment accepts element");
        tree.append_child(fragment, text)
            .expect("fragment accepts text");

        assert_eq!(
            tree.append_child(document, fragment),
            Err(DomError::InvalidDocumentStructure)
        );
        assert!(tree
            .children(document)
            .expect("document is valid")
            .is_empty());
        assert_eq!(tree.children(fragment), Ok(&[html, text][..]));
        assert_eq!(tree.parent(html), Ok(Some(fragment)));
        assert_eq!(tree.parent(text), Ok(Some(fragment)));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_fragment_rejects_document_type_and_document_children() {
        let mut tree = DomTree::new();
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let doctype = tree
            .create_document_type("html", None, None)
            .expect("doctype allocated");
        let document = tree.document_node();

        assert_eq!(
            tree.append_child(fragment, doctype),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            tree.append_child(fragment, document),
            Err(DomError::HierarchyRequest)
        );
        assert!(tree
            .children(fragment)
            .expect("fragment is valid")
            .is_empty());
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_rejects_multi_element_fragment_atomically() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let first = tree
            .create_element("html", vec![])
            .expect("first allocated");
        let second = tree
            .create_element("second", vec![])
            .expect("second allocated");
        tree.append_child(fragment, first)
            .expect("first element added to fragment");
        tree.append_child(fragment, second)
            .expect("second element added to fragment");

        assert_eq!(
            tree.append_child(document, fragment),
            Err(DomError::InvalidDocumentStructure)
        );
        assert!(tree
            .children(document)
            .expect("Document is valid")
            .is_empty());
        assert_eq!(tree.children(fragment), Ok(&[first, second][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_replacement_splices_fragment_and_preserves_doctype() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let doctype = tree
            .create_document_type("html", None, None)
            .expect("doctype allocated");
        let old = tree.create_element("old", vec![]).expect("old allocated");
        tree.append_child(document, doctype)
            .expect("doctype attached");
        tree.append_child(document, old).expect("old root attached");
        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let before = tree
            .create_comment("before-root")
            .expect("comment allocated");
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let after = tree
            .create_comment("after-root")
            .expect("comment allocated");
        tree.append_child(fragment, before)
            .expect("first comment added");
        tree.append_child(fragment, html)
            .expect("root added to fragment");
        tree.append_child(fragment, after)
            .expect("last comment added");

        assert_eq!(tree.replace_child(document, old, fragment), Ok(old));
        assert_eq!(
            tree.children(document),
            Ok(&[doctype, before, html, after][..])
        );
        assert!(tree
            .children(fragment)
            .expect("fragment remains live")
            .is_empty());
        assert_eq!(tree.parent(old), Ok(None));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_replace_child_splices_fragment_children_at_the_replaced_position() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("div", vec![])
            .expect("parent allocated");
        tree.append_child(tree.document_node(), parent)
            .expect("parent attached");
        let before = tree.create_text("before").expect("text allocated");
        let old = tree.create_text("old").expect("old text allocated");
        let after = tree.create_text("after").expect("after text allocated");
        for child in [before, old, after] {
            tree.append_child(parent, child).expect("child attached");
        }

        let fragment = tree
            .create_document_fragment()
            .expect("DocumentFragment allocated");
        let bold = tree.create_element("b", vec![]).expect("bold allocated");
        let italic = tree.create_element("i", vec![]).expect("italic allocated");
        tree.append_child(fragment, bold)
            .expect("fragment accepts bold");
        tree.append_child(fragment, italic)
            .expect("fragment accepts italic");

        assert_eq!(tree.replace_child(parent, old, fragment), Ok(old));
        assert_eq!(
            tree.children(parent),
            Ok(&[before, bold, italic, after][..])
        );
        assert!(tree
            .children(fragment)
            .expect("fragment remains live")
            .is_empty());
        assert_eq!(tree.parent(old), Ok(None));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn document_hierarchy_rejects_text_and_multiple_document_elements() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let body = tree.create_element("body", vec![]).expect("body allocated");
        let text = tree.create_text("outside").expect("text allocated");
        let comment = tree.create_comment("allowed").expect("comment allocated");

        assert_eq!(
            tree.append_child(document, text),
            Err(DomError::InvalidDocumentStructure)
        );
        tree.append_child(document, comment)
            .expect("Document accepts comments");
        tree.append_child(document, html)
            .expect("Document accepts one element");
        assert_eq!(
            tree.append_child(document, body),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(tree.children(document), Ok(&[comment, html][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_document_type_is_unique_and_must_precede_document_element() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let doctype = tree
            .create_document_type("html", None, None)
            .expect("doctype allocated");
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let duplicate = tree
            .create_document_type("svg", None, None)
            .expect("second doctype allocated");
        let late_doctype = tree
            .create_document_type("html", None, None)
            .expect("late doctype allocated");

        tree.append_child(document, doctype)
            .expect("Document accepts doctype");
        tree.append_child(document, html)
            .expect("document element follows doctype");
        assert_eq!(
            tree.append_child(document, duplicate),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(
            tree.append_child(document, late_doctype),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(tree.children(document), Ok(&[doctype, html][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
        assert_eq!(
            tree.node_kind(doctype),
            Ok(&NodeKind::DocumentType {
                name: "html".to_owned(),
                public_id: None,
                system_id: None,
            })
        );
        assert_eq!(tree.text_content(doctype), Ok(None));
    }

    #[test]
    fn document_replacement_validates_hierarchy_before_mutating() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let html = tree.create_element("html", vec![]).expect("html allocated");
        let replacement = tree
            .create_element("main", vec![])
            .expect("replacement allocated");
        let text = tree.create_text("invalid").expect("text allocated");

        tree.append_child(document, html).expect("html attached");
        assert_eq!(
            tree.replace_child(document, html, text),
            Err(DomError::InvalidDocumentStructure)
        );
        assert_eq!(tree.children(document), Ok(&[html][..]));
        assert_eq!(tree.parent(html), Ok(Some(document)));
        assert_eq!(tree.parent(text), Ok(None));

        assert_eq!(tree.replace_child(document, html, replacement), Ok(html));
        assert_eq!(tree.children(document), Ok(&[replacement][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn arena_elements_support_attribute_access_and_mutation() {
        let mut tree = DomTree::new();
        let element = tree
            .create_element(
                "input",
                vec![
                    Attribute::new("type", "text"),
                    Attribute::new("name", "query"),
                ],
            )
            .expect("input element is allocated");

        assert_eq!(tree.local_name(element), Ok("input"));
        assert_eq!(tree.get_attribute(element, "type"), Ok(Some("text")));

        tree.set_attribute(element, "type", "search")
            .expect("existing attribute is updated");
        tree.set_attribute(element, "placeholder", "Find")
            .expect("new attribute is inserted");

        assert_eq!(tree.get_attribute(element, "type"), Ok(Some("search")));
        assert_eq!(
            tree.attributes(element),
            Ok(&[
                Attribute::new("type", "search"),
                Attribute::new("name", "query"),
                Attribute::new("placeholder", "Find"),
            ][..])
        );
        assert_eq!(
            tree.remove_attribute(element, "name"),
            Ok(Some("query".to_owned()))
        );
        assert_eq!(tree.remove_attribute(element, "missing"), Ok(None));
        assert_eq!(
            tree.attributes(element),
            Ok(&[
                Attribute::new("type", "search"),
                Attribute::new("placeholder", "Find"),
            ][..])
        );
    }

    #[test]
    fn arena_element_accessors_reject_non_element_nodes() {
        let mut tree = DomTree::new();
        let text = tree.create_text("text").expect("text is allocated");
        let document = tree.document_node();

        assert_eq!(tree.local_name(text), Err(DomError::NotAnElement));
        assert_eq!(tree.attributes(document), Err(DomError::NotAnElement));
        assert_eq!(tree.get_attribute(text, "id"), Err(DomError::NotAnElement));
        assert_eq!(
            tree.set_attribute(text, "id", "value"),
            Err(DomError::NotAnElement)
        );
        assert_eq!(
            tree.remove_attribute(document, "id"),
            Err(DomError::NotAnElement)
        );
    }

    #[test]
    fn arena_character_data_can_be_read_replaced_and_appended() {
        let mut tree = DomTree::new();
        let text = tree.create_text("first").expect("text is allocated");
        let comment = tree.create_comment("note").expect("comment is allocated");

        assert_eq!(tree.character_data(text), Ok("first"));
        tree.append_character_data(text, " second")
            .expect("text data can be appended");
        assert_eq!(tree.character_data(text), Ok("first second"));
        tree.set_character_data(text, "replacement")
            .expect("text data can be replaced");
        assert_eq!(tree.character_data(text), Ok("replacement"));

        tree.append_character_data(comment, " updated")
            .expect("comment data can be appended");
        assert_eq!(tree.character_data(comment), Ok("note updated"));
        tree.set_character_data(comment, "final")
            .expect("comment data can be replaced");
        assert_eq!(tree.character_data(comment), Ok("final"));
    }

    #[test]
    fn arena_character_data_rejects_document_and_element_nodes() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let element = tree
            .create_element("div", vec![])
            .expect("element is allocated");

        assert_eq!(
            tree.character_data(document),
            Err(DomError::NotCharacterData)
        );
        assert_eq!(
            tree.set_character_data(document, "value"),
            Err(DomError::NotCharacterData)
        );
        assert_eq!(
            tree.append_character_data(element, "value"),
            Err(DomError::NotCharacterData)
        );
        assert_eq!(
            tree.character_data(element),
            Err(DomError::NotCharacterData)
        );
    }

    #[test]
    fn arena_normalize_merges_text_and_invalidates_removed_handles() {
        let mut tree = DomTree::new();
        let root = tree
            .create_element("div", vec![])
            .expect("root is allocated");
        let first = tree.create_text("Hello").expect("text is allocated");
        let empty = tree.create_text("").expect("empty text is allocated");
        let second = tree
            .create_text(" world")
            .expect("second text is allocated");
        let comment = tree
            .create_comment("boundary")
            .expect("comment is allocated");
        let empty_after_comment = tree.create_text("").expect("empty text is allocated");
        let after_comment = tree.create_text("!").expect("text is allocated");
        let nested = tree
            .create_element("span", vec![])
            .expect("nested element is allocated");
        let nested_first = tree
            .create_text("nested ")
            .expect("nested text is allocated");
        let nested_second = tree.create_text("text").expect("nested text is allocated");

        tree.append_child(tree.document_node(), root)
            .expect("root is attached");
        for child in [
            first,
            empty,
            second,
            comment,
            empty_after_comment,
            after_comment,
            nested,
        ] {
            tree.append_child(root, child).expect("child is attached");
        }
        tree.append_child(nested, nested_first)
            .expect("nested text is attached");
        tree.append_child(nested, nested_second)
            .expect("nested text is attached");

        tree.normalize(root).expect("subtree normalizes");

        assert_eq!(
            tree.children(root),
            Ok(&[first, comment, after_comment, nested][..])
        );
        assert_eq!(tree.character_data(first), Ok("Hello world"));
        assert_eq!(tree.character_data(after_comment), Ok("!"));
        assert_eq!(tree.children(nested), Ok(&[nested_first][..]));
        assert_eq!(tree.character_data(nested_first), Ok("nested text"));
        for removed in [empty, second, empty_after_comment, nested_second] {
            assert_eq!(tree.node_kind(removed), Err(DomError::InvalidNodeId));
        }
        assert_eq!(
            tree.text_content(root),
            Ok(Some("Hello world!nested text".to_owned()))
        );

        tree.normalize(root).expect("normalization is idempotent");
        assert_eq!(
            tree.children(root),
            Ok(&[first, comment, after_comment, nested][..])
        );
    }

    #[test]
    fn arena_normalize_accepts_text_roots_without_mutating_them() {
        let mut tree = DomTree::new();
        let text = tree.create_text("unchanged").expect("text is allocated");

        tree.normalize(text).expect("text root has no child nodes");

        assert_eq!(tree.character_data(text), Ok("unchanged"));
        assert!(tree.children(text).expect("text is valid").is_empty());
    }

    #[test]
    fn invariant_audit_accepts_attached_and_detached_nodes_after_mutations() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let root = tree
            .create_element("root", vec![])
            .expect("root is allocated");
        tree.append_child(document, root).expect("root is attached");
        let first_parent = tree
            .create_element("first", vec![])
            .expect("first parent is allocated");
        let second_parent = tree
            .create_element("second", vec![])
            .expect("second parent is allocated");
        let child = tree
            .create_element("child", vec![])
            .expect("child is allocated");
        let text_a = tree.create_text("a").expect("text is allocated");
        let text_b = tree.create_text("b").expect("text is allocated");
        let detached = tree
            .create_comment("detached")
            .expect("comment is allocated");

        assert_eq!(tree.validate_invariants(), Ok(()));
        tree.append_child(root, first_parent)
            .expect("first parent is attached");
        tree.append_child(root, second_parent)
            .expect("second parent is attached");
        tree.append_child(first_parent, child)
            .expect("child is attached");
        tree.append_child(child, text_a)
            .expect("first text is attached");
        tree.append_child(child, text_b)
            .expect("second text is attached");
        assert_eq!(tree.validate_invariants(), Ok(()));

        tree.append_child(second_parent, child)
            .expect("child moves to second parent");
        assert_eq!(tree.validate_invariants(), Ok(()));

        tree.insert_child(root, 0, second_parent)
            .expect("same-parent move reorders document children");
        assert_eq!(tree.validate_invariants(), Ok(()));
        assert_eq!(tree.children(root), Ok(&[second_parent, first_parent][..]));

        tree.remove_child(second_parent, child)
            .expect("child is detached");
        assert_eq!(tree.validate_invariants(), Ok(()));

        tree.append_child(second_parent, child)
            .expect("child is reattached");
        tree.normalize(child).expect("child subtree is normalized");
        assert_eq!(tree.validate_invariants(), Ok(()));

        tree.destroy_subtree(first_parent)
            .expect("empty first parent is destroyed");
        assert_eq!(tree.validate_invariants(), Ok(()));
        assert_eq!(tree.parent(detached), Ok(None));
    }

    #[test]
    fn invariant_audit_rejects_duplicate_free_slots() {
        let mut tree = DomTree::new();
        let temporary = tree
            .create_element("temporary", vec![])
            .expect("temporary node is allocated");
        tree.destroy_subtree(temporary)
            .expect("temporary node is destroyed");
        let free_slot = *tree.free_slots.last().expect("destroyed slot is reusable");
        tree.free_slots.push(free_slot);

        assert_eq!(
            tree.validate_invariants(),
            Err(DomError::InvariantViolation)
        );
    }

    #[test]
    fn invariant_audit_rejects_broken_parent_child_links() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let child = tree.create_text("child").expect("child is allocated");
        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        tree.append_child(parent, child).expect("child is attached");

        tree.node_mut(child).expect("child is valid").parent = None;

        assert_eq!(
            tree.validate_invariants(),
            Err(DomError::InvariantViolation)
        );
    }

    #[test]
    fn invariant_audit_rejects_duplicate_child_references() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let child = tree.create_text("child").expect("child is allocated");
        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        tree.append_child(parent, child).expect("child is attached");

        tree.node_mut(parent)
            .expect("parent is valid")
            .children
            .push(child);

        assert_eq!(
            tree.validate_invariants(),
            Err(DomError::InvariantViolation)
        );
    }

    #[test]
    fn invariant_audit_rejects_cycles() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let child = tree
            .create_element("child", vec![])
            .expect("child is allocated");
        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        tree.append_child(parent, child).expect("child is attached");

        tree.remove_child(tree.document_node(), parent)
            .expect("parent is detached from the document");
        tree.node_mut(parent).expect("parent is valid").parent = Some(child);
        tree.node_mut(child)
            .expect("child is valid")
            .children
            .push(parent);

        assert_eq!(
            tree.validate_invariants(),
            Err(DomError::InvariantViolation)
        );
    }

    #[test]
    fn contains_and_is_connected_follow_document_and_detached_subtrees() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let root = tree
            .create_element("main", vec![])
            .expect("root is allocated");
        let child = tree
            .create_element("section", vec![])
            .expect("child is allocated");
        let grandchild = tree.create_text("text").expect("grandchild is allocated");
        let detached_root = tree
            .create_element("detached", vec![])
            .expect("detached root is allocated");
        let detached_child = tree
            .create_comment("detached child")
            .expect("detached child is allocated");

        tree.append_child(document, root).expect("root is attached");
        tree.append_child(root, child).expect("child is attached");
        tree.append_child(child, grandchild)
            .expect("grandchild is attached");
        tree.append_child(detached_root, detached_child)
            .expect("detached child is attached");

        assert_eq!(tree.contains(root, root), Ok(true));
        assert_eq!(tree.contains(root, grandchild), Ok(true));
        assert_eq!(tree.contains(child, root), Ok(false));
        assert_eq!(tree.contains(root, detached_child), Ok(false));

        assert_eq!(tree.is_connected(document), Ok(true));
        assert_eq!(tree.is_connected(root), Ok(true));
        assert_eq!(tree.is_connected(grandchild), Ok(true));
        assert_eq!(tree.is_connected(detached_root), Ok(false));
        assert_eq!(tree.is_connected(detached_child), Ok(false));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn sibling_navigation_respects_tree_order_and_detached_roots() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let first = tree.create_text("first").expect("first is allocated");
        let second = tree.create_text("second").expect("second is allocated");
        let third = tree.create_text("third").expect("third is allocated");
        let detached = tree
            .create_element("detached", vec![])
            .expect("detached node is allocated");

        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        for child in [first, second, third] {
            tree.append_child(parent, child).expect("child is attached");
        }

        assert_eq!(tree.previous_sibling(first), Ok(None));
        assert_eq!(tree.next_sibling(first), Ok(Some(second)));
        assert_eq!(tree.previous_sibling(second), Ok(Some(first)));
        assert_eq!(tree.next_sibling(second), Ok(Some(third)));
        assert_eq!(tree.previous_sibling(third), Ok(Some(second)));
        assert_eq!(tree.next_sibling(third), Ok(None));
        assert_eq!(tree.previous_sibling(detached), Ok(None));
        assert_eq!(tree.next_sibling(detached), Ok(None));
    }

    #[test]
    fn arena_nodes_have_stable_ids_and_parent_relationships() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let root = tree
            .create_element("root", vec![])
            .expect("root is allocated");
        tree.append_child(document, root).expect("root is attached");
        let left = tree
            .create_element("left", vec![])
            .expect("left element is allocated");
        let right = tree
            .create_element("right", vec![])
            .expect("right element is allocated");
        let child = tree.create_text("child").expect("text is allocated");

        tree.append_child(root, left).expect("left is attached");
        tree.append_child(root, right).expect("right is attached");
        tree.append_child(left, child).expect("child is attached");

        assert_eq!(tree.parent(child), Ok(Some(left)));
        assert_eq!(tree.children(left), Ok(&[child][..]));

        tree.append_child(right, child)
            .expect("child moves to the new parent");

        assert_eq!(tree.parent(child), Ok(Some(right)));
        assert!(tree.children(left).expect("left is valid").is_empty());
        assert_eq!(tree.children(right), Ok(&[child][..]));
        assert!(matches!(
            tree.node_kind(child).expect("child identifier remains valid"),
            NodeKind::Text { data } if data == "child"
        ));
    }

    #[test]
    fn get_element_by_id_searches_connected_and_detached_subtrees_in_tree_order() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let root = tree
            .create_element("main", vec![])
            .expect("root is allocated");
        let first = tree
            .create_element("section", vec![Attribute::new("id", "target")])
            .expect("first match is allocated");
        let second = tree
            .create_element("div", vec![Attribute::new("id", "target")])
            .expect("second match is allocated");
        let nested = tree
            .create_element("span", vec![Attribute::new("id", "nested")])
            .expect("nested match is allocated");
        tree.append_child(document, root)
            .expect("root is connected");
        tree.append_child(root, first)
            .expect("first match is connected");
        tree.append_child(root, second)
            .expect("second match is connected");
        tree.append_child(first, nested)
            .expect("nested match is connected");

        assert_eq!(tree.get_element_by_id(document, "target"), Ok(Some(first)));
        assert_eq!(tree.get_element_by_id(document, "nested"), Ok(Some(nested)));
        assert_eq!(tree.get_element_by_id(document, "TARGET"), Ok(None));
        assert_eq!(tree.get_element_by_id(document, "missing"), Ok(None));
        assert_eq!(tree.get_element_by_id(second, "target"), Ok(Some(second)));
        tree.validate_invariants()
            .expect("lookup does not mutate the tree");
    }

    #[test]
    fn node_identifiers_cannot_be_used_with_another_tree() {
        let mut first_tree = DomTree::new();
        let mut second_tree = DomTree::new();
        let first_node = first_tree
            .create_element("first", vec![])
            .expect("first node is allocated");
        let second_node = second_tree
            .create_element("second", vec![])
            .expect("second node is allocated");

        assert_ne!(first_node, second_node);
        assert_eq!(
            first_tree.node_kind(second_node),
            Err(DomError::InvalidNodeId)
        );
        assert_eq!(
            second_tree.node_kind(first_node),
            Err(DomError::InvalidNodeId)
        );
        assert_eq!(
            first_tree.append_child(first_tree.document_node(), second_node),
            Err(DomError::InvalidNodeId)
        );
    }

    #[test]
    fn arena_rejects_cycles_and_non_container_parents_without_mutation() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let child = tree
            .create_element("child", vec![])
            .expect("child is allocated");
        let text = tree.create_text("text").expect("text is allocated");

        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        tree.append_child(parent, child).expect("child is attached");

        assert_eq!(
            tree.append_child(child, parent),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            tree.append_child(text, child),
            Err(DomError::ChildrenNotAllowed)
        );
        assert_eq!(tree.parent(parent), Ok(Some(tree.document_node())));
        assert_eq!(tree.parent(child), Ok(Some(parent)));
        assert!(tree.children(text).expect("text is valid").is_empty());
    }

    #[test]
    fn arena_insert_child_moves_existing_siblings_to_the_requested_position() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let first = tree.create_text("first").expect("first is allocated");
        let second = tree.create_text("second").expect("second is allocated");
        let third = tree.create_text("third").expect("third is allocated");

        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        tree.append_child(parent, first).expect("first is attached");
        tree.append_child(parent, second)
            .expect("second is attached");
        tree.append_child(parent, third).expect("third is attached");
        tree.insert_child(parent, 0, third)
            .expect("third moves to the first position");

        assert_eq!(tree.children(parent), Ok(&[third, first, second][..]));
    }

    #[test]
    fn replace_child_accepts_detached_and_cross_parent_replacements() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let root = tree
            .create_element("root", vec![])
            .expect("root is allocated");
        tree.append_child(document, root).expect("root is attached");
        let first_parent = tree
            .create_element("first", vec![])
            .expect("first parent is allocated");
        let second_parent = tree
            .create_element("second", vec![])
            .expect("second parent is allocated");
        let old_child = tree
            .create_element("old", vec![])
            .expect("old child is allocated");
        let detached = tree
            .create_element("detached", vec![])
            .expect("replacement is allocated");
        let moved = tree
            .create_element("moved", vec![])
            .expect("moved replacement is allocated");

        tree.append_child(root, first_parent)
            .expect("first parent is attached");
        tree.append_child(root, second_parent)
            .expect("second parent is attached");
        tree.append_child(first_parent, old_child)
            .expect("old child is attached");
        tree.append_child(second_parent, moved)
            .expect("moved node is attached");

        assert_eq!(
            tree.replace_child(first_parent, old_child, detached),
            Ok(old_child)
        );
        assert_eq!(tree.parent(old_child), Ok(None));
        assert_eq!(tree.parent(detached), Ok(Some(first_parent)));

        assert_eq!(
            tree.replace_child(first_parent, detached, moved),
            Ok(detached)
        );
        assert_eq!(tree.parent(detached), Ok(None));
        assert_eq!(tree.parent(moved), Ok(Some(first_parent)));
        assert!(tree
            .children(second_parent)
            .expect("second is valid")
            .is_empty());
        assert_eq!(tree.children(first_parent), Ok(&[moved][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn replace_child_handles_same_parent_siblings_and_self_replacement() {
        let mut tree = DomTree::new();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let before = tree.create_text("before").expect("before is allocated");
        let old = tree.create_text("old").expect("old is allocated");
        let replacement = tree
            .create_text("replacement")
            .expect("replacement is allocated");
        let after = tree.create_text("after").expect("after is allocated");

        tree.append_child(tree.document_node(), parent)
            .expect("parent is attached");
        for child in [before, old, replacement, after] {
            tree.append_child(parent, child).expect("child is attached");
        }

        assert_eq!(tree.replace_child(parent, old, replacement), Ok(old));
        assert_eq!(tree.children(parent), Ok(&[before, replacement, after][..]));
        assert_eq!(tree.parent(old), Ok(None));
        assert_eq!(tree.parent(replacement), Ok(Some(parent)));

        assert_eq!(
            tree.replace_child(parent, replacement, replacement),
            Ok(replacement)
        );
        assert_eq!(tree.children(parent), Ok(&[before, replacement, after][..]));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn replace_child_rejects_invalid_requests_without_mutating_the_tree() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let parent = tree
            .create_element("parent", vec![])
            .expect("parent is allocated");
        let child = tree.create_text("child").expect("child is allocated");
        let descendant = tree
            .create_element("descendant", vec![])
            .expect("descendant is allocated");

        tree.append_child(document, parent)
            .expect("parent is attached");
        tree.append_child(parent, child).expect("child is attached");
        tree.append_child(parent, descendant)
            .expect("descendant is attached");

        assert_eq!(
            tree.replace_child(parent, child, document),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            tree.replace_child(parent, descendant, parent),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            tree.replace_child(parent, document, child),
            Err(DomError::NotAChild)
        );
        assert_eq!(tree.children(parent), Ok(&[child, descendant][..]));
        assert_eq!(tree.parent(child), Ok(Some(parent)));
        assert_eq!(tree.parent(descendant), Ok(Some(parent)));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn destroying_a_subtree_invalidates_old_ids_and_reuse_changes_generation() {
        let mut tree = DomTree::new();
        let root = tree
            .create_element("root", vec![])
            .expect("root is allocated");
        let child = tree
            .create_element("child", vec![Attribute::new("id", "child")])
            .expect("child is allocated");
        let text = tree.create_text("data").expect("text is allocated");

        tree.append_child(tree.document_node(), root)
            .expect("root is attached");
        tree.append_child(root, child).expect("child is attached");
        tree.append_child(child, text).expect("text is attached");

        tree.destroy_subtree(root)
            .expect("the complete subtree is destroyed");

        assert_eq!(tree.node_kind(root), Err(DomError::InvalidNodeId));
        assert_eq!(tree.node_kind(child), Err(DomError::InvalidNodeId));
        assert_eq!(tree.node_kind(text), Err(DomError::InvalidNodeId));

        let replacement = tree
            .create_element("replacement", vec![])
            .expect("a released slot can be reused");
        assert_ne!(replacement, root);
        assert!(matches!(
            tree.node_kind(replacement),
            Ok(NodeKind::Element { local_name, .. }) if local_name == "replacement"
        ));
    }

    #[test]
    fn document_root_cannot_be_destroyed_or_used_as_a_child() {
        let mut tree = DomTree::new();
        let document = tree.document_node();
        let element = tree
            .create_element("div", vec![])
            .expect("element is allocated");

        assert_eq!(
            tree.destroy_subtree(document),
            Err(DomError::DocumentRootCannotBeRemoved)
        );
        assert_eq!(
            tree.append_child(element, document),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(tree.node_kind(document), Ok(&NodeKind::Document));
    }

    #[test]
    fn arena_text_content_matches_supported_node_kinds() {
        let mut tree = DomTree::new();
        let root = tree
            .create_element("div", vec![])
            .expect("root is allocated");
        let text = tree.create_text("one").expect("text is allocated");
        let comment = tree
            .create_comment("ignored")
            .expect("comment is allocated");
        let nested = tree
            .create_element("span", vec![])
            .expect("nested element is allocated");
        let tail = tree.create_text("two").expect("tail is allocated");

        tree.append_child(tree.document_node(), root)
            .expect("root is attached");
        tree.append_child(root, text).expect("text is attached");
        tree.append_child(root, comment)
            .expect("comment is attached");
        tree.append_child(root, nested)
            .expect("nested element is attached");
        tree.append_child(nested, tail).expect("tail is attached");

        assert_eq!(tree.text_content(root), Ok(Some("onetwo".to_owned())));
        assert_eq!(tree.text_content(comment), Ok(Some("ignored".to_owned())));
        assert_eq!(tree.text_content(tree.document_node()), Ok(None));
    }

    #[test]
    fn retiring_slot_at_max_generation_preserves_invariants() {
        let mut tree = DomTree::new();
        let node = tree.create_text("temp").expect("node is allocated");
        tree.slots[node.slot as usize].generation = u32::MAX - 1;
        let max_minus_one = crate::NodeId {
            tree_id: node.tree_id,
            slot: node.slot,
            generation: u32::MAX - 1,
        };
        tree.destroy_subtree(max_minus_one)
            .expect("node is destroyed and retired");
        assert!(tree.free_slots.is_empty());
        assert_eq!(tree.validate_invariants(), Ok(()));
    }

    #[test]
    fn to_owned_node_round_trips_nested_tree_and_validates() {
        let mut tree = DomTree::new();
        let doc = tree.document_node();
        let html = tree
            .create_element("html", vec![Attribute::new("lang", "en")])
            .expect("html");
        let text = tree.create_text("hello").expect("text");
        tree.append_child(doc, html).expect("attach html");
        tree.append_child(html, text).expect("attach text");
        let owned = tree.to_owned_node(doc).expect("convert to owned");
        assert_eq!(owned.children().len(), 1);
        assert_eq!(owned.children()[0].text_content(), Some("hello".to_owned()));
    }

    #[test]
    fn arena_get_element_by_id_matches_only_first_id_attribute() {
        let mut tree = DomTree::new();
        let div = tree
            .create_element(
                "div",
                vec![
                    Attribute::new("id", "first"),
                    Attribute::new("id", "second"),
                ],
            )
            .expect("div");
        tree.append_child(tree.document_node(), div)
            .expect("attach");
        assert_eq!(tree.get_element_by_id(div, "first"), Ok(Some(div)));
        assert_eq!(tree.get_element_by_id(div, "second"), Ok(None));
    }

    #[test]
    fn arena_normalize_merges_many_text_nodes_linearly() {
        let mut tree = DomTree::new();
        let root = tree.create_element("div", vec![]).expect("div");
        tree.append_child(tree.document_node(), root)
            .expect("attach root");
        for _ in 0..500 {
            let empty = tree.create_text("").expect("empty text");
            tree.append_child(root, empty).expect("attach empty");
            let piece = tree.create_text("x").expect("text");
            tree.append_child(root, piece).expect("attach piece");
        }
        tree.normalize(root).expect("normalize");
        assert_eq!(tree.children(root).expect("children").len(), 1);
        assert_eq!(tree.text_content(root), Ok(Some("x".repeat(500))));
        assert_eq!(tree.validate_invariants(), Ok(()));
    }
}
