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
    first_root: usize,
    links: Vec<Links>,
}

// All real indices address the snapshot's Vec<String> and are strictly smaller.
const END: usize = usize::MAX;

#[derive(Debug)]
struct Links {
    child: usize,
    sibling: usize,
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
        // Call the accessor in snapshot order. Temporarily store each parent
        // in the sibling slot, then prepend in reverse to preserve sibling order.
        let mut links = Vec::with_capacity(ids.len());
        let mut parents_before = true;
        let mut parents_after = true;
        for (i, &source) in indices.iter().enumerate() {
            let parent = parent_id(&rows[source]).and_then(|key| by_id.get(key.as_ref()).copied());
            if let Some(p) = parent {
                parents_before &= p < i;
                parents_after &= p > i;
            }
            links.push(Links {
                child: END,
                sibling: parent.unwrap_or(END),
            });
        }
        drop(by_id);
        let mut first_root = END;
        for i in (0..links.len()).rev() {
            let parent = links[i].sibling;
            let head = if parent == END {
                &mut first_root
            } else {
                &mut links[parent].child
            };
            links[i].sibling = std::mem::replace(head, i);
        }
        let tree = Self {
            rows,
            snapshot,
            first_root,
            links,
        };
        // Strictly increasing or decreasing parent chains cannot cycle. Otherwise
        // every component containing a cycle is unreachable from the roots.
        if !parents_before && !parents_after && tree.walk(|_| true).count() != ids.len() {
            return Err(TreeError::Cycle);
        }
        Ok(tree)
    }

    // Only save a continuation when descending past a later sibling. A flat
    // forest, a single chain or a wide star needs no stack allocation at all.
    fn walk<'s>(
        &'s self,
        mut expand: impl FnMut(usize) -> bool + 's,
    ) -> impl Iterator<Item = (usize, usize, bool)> + 's {
        let mut later = Vec::new();
        let mut next = (self.first_root, 0);
        std::iter::from_fn(move || {
            let (i, depth) = next;
            let link = self.links.get(i)?;
            let expanded = link.child != END && expand(i);
            next = if expanded {
                if link.sibling != END {
                    later.push((link.sibling, depth));
                }
                (link.child, depth + 1)
            } else if link.sibling != END {
                (link.sibling, depth)
            } else {
                later.pop().unwrap_or((END, 0))
            };
            Some((i, depth, expanded))
        })
    }

    /// Walks the expanded portion only. Collapsing an ancestor retains nested choices.
    pub fn items<'s>(
        &'s self,
        expansion: &'s Expansion<String>,
    ) -> impl Iterator<Item = TreeRow<'a, T>> + 's {
        self.walk(|i| expansion.is_expanded(self.snapshot.visible_ids[i].as_str()))
            .map(move |(i, depth, expanded)| {
                let id = self.snapshot.visible_ids[i].as_str();
                let source_index = self.snapshot.visible_indices[i];
                let has_children = self.links[i].child != END;
                TreeRow {
                    id,
                    row: &self.rows[source_index],
                    source_index,
                    depth,
                    has_children,
                    expanded,
                }
            })
    }
}
