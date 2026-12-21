//! Parent/child projections over an evaluated page or server window.

use std::{collections::HashMap, fmt};

use crate::{TableSnapshot, group::Expansion};

/// Why the supplied rows cannot form a forest.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TreeError {
    /// The snapshot's ID/index pairs are inconsistent or outside the supplied slice.
    InvalidSnapshot,
    /// Stable IDs must be unique within the loaded result.
    DuplicateId(String),
    /// A parent chain leads back to itself, even in a collapsed branch.
    Cycle,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSnapshot => f.write_str("snapshot does not address the supplied rows"),
            Self::DuplicateId(id) => write!(f, "duplicate tree row ID {id:?}"),
            Self::Cycle => f.write_str("cycle in tree parent IDs"),
        }
    }
}

impl std::error::Error for TreeError {}

/// A row in depth-first display order. `depth` starts at zero for roots.
#[derive(Debug)]
#[non_exhaustive]
pub struct TreeRow<'a, T> {
    /// ID from the evaluated snapshot.
    pub id: &'a str,
    /// Borrow of the original business row.
    pub row: &'a T,
    /// Row index in the original input slice.
    pub source_index: usize,
    /// Number of loaded ancestors.
    pub depth: usize,
    /// Whether this row has children in the current snapshot.
    pub has_children: bool,
    /// Whether children are currently shown. Always false for leaves.
    pub expanded: bool,
}

/// A forest built from the **loaded** rows only. Parents missing after filtering,
/// pagination or windowing leave their children at the root. Roots and siblings
/// stay in snapshot order, even when the parent occurs after the child.
///
/// Retain an [`Expansion<String>`] in the app and call [`Self::items`] again to
/// expand or collapse branches without repeating the query or rebuilding the tree.
#[derive(Debug)]
pub struct TreeSnapshot<'a, T> {
    rows: &'a [T],
    snapshot: &'a TableSnapshot,
    roots: Vec<usize>,
    children: Vec<Vec<usize>>,
}

impl<'a, T> TreeSnapshot<'a, T> {
    /// Uses IDs from `snapshot` and a business accessor for the parent ID.
    /// Supply the original slice used by `evaluate`; replacing its contents in
    /// place without recomputing the snapshot cannot be detected by bounds checks.
    pub fn new<K: AsRef<str>>(
        rows: &'a [T],
        snapshot: &'a TableSnapshot,
        mut parent_id: impl FnMut(&'a T) -> Option<K>,
    ) -> Result<Self, TreeError> {
        let ids = &snapshot.visible_ids;
        let indices = &snapshot.visible_indices;
        if ids.len() != indices.len() || indices.iter().any(|&i| i >= rows.len()) {
            return Err(TreeError::InvalidSnapshot);
        }
        let mut by_id = HashMap::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            if by_id.insert(id.as_str(), i).is_some() {
                return Err(TreeError::DuplicateId(id.clone()));
            }
        }
        let mut roots = Vec::new();
        let mut children = vec![Vec::new(); ids.len()];
        for (i, &source) in indices.iter().enumerate() {
            match parent_id(&rows[source]).and_then(|key| by_id.get(key.as_ref())) {
                Some(&parent) => children[parent].push(i),
                None => roots.push(i),
            }
        }
        // Every row has at most one parent. Exactly the components containing
        // a cycle are unreachable from roots. Check iteratively for deep inputs.
        let mut stack = roots.clone();
        let mut reached = 0;
        while let Some(index) = stack.pop() {
            reached += 1;
            stack.extend(children[index].iter().copied());
        }
        if reached != ids.len() {
            return Err(TreeError::Cycle);
        }
        Ok(Self {
            rows,
            snapshot,
            roots,
            children,
        })
    }

    /// Walks the expanded portion only. Collapsing an ancestor retains nested choices.
    pub fn items<'s>(
        &'s self,
        expansion: &'s Expansion<String>,
    ) -> impl Iterator<Item = TreeRow<'a, T>> + 's {
        let mut stack: Vec<_> = self.roots.iter().rev().map(|&i| (i, 0)).collect();
        std::iter::from_fn(move || {
            let (i, depth) = stack.pop()?;
            let id = self.snapshot.visible_ids[i].as_str();
            let source_index = self.snapshot.visible_indices[i];
            let children = &self.children[i];
            let has_children = !children.is_empty();
            let expanded = has_children && expansion.is_expanded(id);
            if expanded {
                stack.extend(children.iter().rev().map(|&child| (child, depth + 1)));
            }
            Some(TreeRow {
                id,
                row: &self.rows[source_index],
                source_index,
                depth,
                has_children,
                expanded,
            })
        })
    }
}
