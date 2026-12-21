//! Loaded-only hierarchy, stable sibling order, and validation of malformed forests.

use nsh_table_core::{
    Expansion, ProcessingMode, TableSchema, TableSnapshot, TableState, TreeError, TreeSnapshot,
    evaluate,
};

#[derive(Debug)]
struct Node(&'static str, Option<&'static str>);

fn snapshot(nodes: &[Node]) -> TableSnapshot {
    let schema = TableSchema::builder(|n: &Node| n.0.to_owned()).build();
    evaluate(
        &schema,
        nodes,
        &TableState::default(),
        ProcessingMode::Client,
    )
}

#[test]
fn tree_preserves_sibling_order_and_nested_expansion_by_identity() {
    let rows = [
        Node("b", Some("a")),
        Node("d", Some("missing")),
        Node("a", None),
        Node("e", Some("a")),
        Node("c", Some("b")),
    ];
    let snap = snapshot(&rows);
    let tree = TreeSnapshot::new(&rows, &snap, |r| r.1).unwrap();
    let mut expansion = Expansion::default();
    let positions = |e: &Expansion<String>| {
        tree.items(e)
            .map(|n| (n.id, n.depth, n.source_index))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        positions(&expansion),
        [
            ("d", 0, 1),
            ("a", 0, 2),
            ("b", 1, 0),
            ("c", 2, 4),
            ("e", 1, 3)
        ]
    );
    expansion.toggle("b".into());
    expansion.toggle("a".into());
    assert_eq!(positions(&expansion), [("d", 0, 1), ("a", 0, 2)]);
    expansion.toggle("a".into());
    assert_eq!(
        positions(&expansion),
        [("d", 0, 1), ("a", 0, 2), ("b", 1, 0), ("e", 1, 3)]
    );
    let b = tree.items(&expansion).find(|n| n.id == "b").unwrap();
    assert!(b.has_children && !b.expanded);
    assert!(std::ptr::eq(b.row, &rows[0]));
}

#[test]
fn invalid_trees_cannot_silently_drop_rows() {
    let self_loop = [Node("a", Some("a"))];
    assert_eq!(
        TreeSnapshot::new(&self_loop, &snapshot(&self_loop), |r| r.1).unwrap_err(),
        TreeError::Cycle
    );
    let rows = [
        Node("root", None),
        Node("a", Some("b")),
        Node("b", Some("a")),
    ];
    assert_eq!(
        TreeSnapshot::new(&rows, &snapshot(&rows), |r| r.1).unwrap_err(),
        TreeError::Cycle
    );
    let duplicates = [Node("a", None), Node("a", None)];
    assert_eq!(
        TreeSnapshot::new(&duplicates, &snapshot(&duplicates), |r| r.1).unwrap_err(),
        TreeError::DuplicateId("a".into())
    );
    assert_eq!(
        TreeSnapshot::new(&rows[..1], &snapshot(&rows), |r| r.1).unwrap_err(),
        TreeError::InvalidSnapshot
    );
}

#[test]
fn window_excludes_stale_parents_and_can_be_empty() {
    let rows = [Node("child", Some("parent")), Node("parent", None)];
    let schema = TableSchema::builder(|n: &Node| n.0.to_owned()).build();
    for (total_rows, expected) in [(6, vec![("child", 0)]), (5, vec![])] {
        let snap = evaluate(
            &schema,
            &rows,
            &TableState::default(),
            ProcessingMode::Manual {
                total_rows,
                data_start: 5,
            },
        );
        let tree = TreeSnapshot::new(&rows, &snap, |r| r.1).unwrap();
        assert_eq!(
            tree.items(&Expansion::default())
                .map(|n| (n.id, n.depth))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn deep_forest_traversal_does_not_use_the_call_stack() {
    let rows: Vec<usize> = (0..10_000).collect();
    let schema = TableSchema::builder(|n: &usize| n.to_string()).build();
    let snap = evaluate(
        &schema,
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    let tree =
        TreeSnapshot::new(&rows, &snap, |n| n.checked_sub(1).map(|p| p.to_string())).unwrap();
    assert_eq!(
        tree.items(&Expansion::default()).last().unwrap().depth,
        rows.len() - 1
    );
}
