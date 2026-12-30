//! Integration tests for schema-evolution-safe column preferences.

use nsh_table_core::{ColumnDescriptor, ColumnPin, ColumnPreferences};

fn sample_cols() -> Vec<ColumnDescriptor> {
    vec![
        ColumnDescriptor {
            key: "id".into(),
            default_hidden: false,
            fixed: ColumnPin::Left,
        },
        ColumnDescriptor {
            key: "status".into(),
            default_hidden: false,
            fixed: ColumnPin::None,
        },
        ColumnDescriptor {
            key: "kernel".into(),
            default_hidden: true,
            fixed: ColumnPin::None,
        },
        ColumnDescriptor {
            key: "cpu".into(),
            default_hidden: false,
            fixed: ColumnPin::None,
        },
    ]
}

#[test]
fn reconcile_handles_schema_evolution_and_never_hides_all_columns() {
    let cols = sample_cols();
    let saved = ColumnPreferences {
        order: vec!["cpu".into(), "deleted".into(), "id".into(), "cpu".into()],
        visibility: [
            ("id".into(), false),
            ("status".into(), false),
            ("kernel".into(), false),
            ("cpu".into(), false),
        ]
        .into_iter()
        .collect(),
        widths: [("cpu".into(), 140.0), ("deleted".into(), 90.0)]
            .into_iter()
            .collect(),
    };

    let next = saved.reconcile(&cols);
    assert_eq!(next.order, vec!["id", "cpu", "status", "kernel"]);
    assert_eq!(next.visible_count(), 1);
    assert!(next.is_visible("id"));
    assert_eq!(next.widths.len(), 1);
    assert_eq!(next.widths.get("cpu"), Some(&140.0));
}

#[test]
fn visible_reorder_preserves_hidden_column_anchor() {
    let cols = sample_cols();
    let mut prefs = ColumnPreferences::from_defaults(&cols);
    assert_eq!(prefs.visible_order(), vec!["id", "status", "cpu"]);

    prefs.apply_visible_order(&["id".into(), "cpu".into(), "status".into()], &cols);
    assert_eq!(prefs.order, vec!["id", "cpu", "kernel", "status"]);
    assert!(!prefs.toggle_visibility("nonexistent"));
}

#[test]
fn move_by_respects_pin_zones_and_reset_restores_defaults() {
    let cols = sample_cols();
    let mut prefs = ColumnPreferences::from_defaults(&cols);
    assert!(!prefs.is_customized(&cols));
    assert!(!prefs.move_by(&cols, "id", 1));
    assert!(prefs.move_by(&cols, "cpu", -1));
    assert_eq!(prefs.order, vec!["id", "status", "cpu", "kernel"]);
    assert!(prefs.is_customized(&cols));

    prefs.reset(&cols);
    assert!(!prefs.is_customized(&cols));
    assert_eq!(prefs.order, vec!["id", "status", "kernel", "cpu"]);
}

#[test]
fn extreme_moves_stop_at_the_edge_of_the_pin_zone() {
    let mut columns = sample_cols();
    columns.push(ColumnDescriptor {
        key: "menu".into(),
        default_hidden: false,
        fixed: ColumnPin::Right,
    });
    let mut prefs = ColumnPreferences::from_defaults(&columns);
    assert!(!prefs.move_by(&columns, "cpu", isize::MAX));
    assert!(prefs.move_by(&columns, "kernel", isize::MAX));
    assert_eq!(prefs.order, ["id", "status", "cpu", "kernel", "menu"]);
    assert!(prefs.move_by(&columns, "cpu", isize::MIN));
    assert_eq!(prefs.order, ["id", "cpu", "status", "kernel", "menu"]);
    assert!(!prefs.move_by(&columns, "cpu", isize::MIN));
}

#[test]
fn long_moves_include_hidden_slots_but_never_cross_a_pin_boundary() {
    let mut columns: Vec<_> = (0..64)
        .map(|i| ColumnDescriptor {
            key: format!("k{i}"),
            default_hidden: i % 2 == 0,
            fixed: ColumnPin::None,
        })
        .collect();
    for pinned in [false, true] {
        if pinned {
            columns[0].fixed = ColumnPin::Left;
            columns[63].fixed = ColumnPin::Right;
        }
        let mut prefs = ColumnPreferences::from_defaults(&columns);
        assert!(prefs.move_by(&columns, "k2", 31));
        assert_eq!(prefs.order[33], "k2");
        assert!(prefs.move_by(&columns, "k2", isize::MAX));
        assert_eq!(prefs.order[if pinned { 62 } else { 63 }], "k2");
        assert!(prefs.move_by(&columns, "k2", isize::MIN));
        assert_eq!(prefs.order[usize::from(pinned)], "k2");
        assert!(!prefs.is_visible("k2"));
        assert_eq!(prefs.reconcile(&columns), prefs);
    }
}

#[test]
fn borrowed_columns_and_owned_preferences_agree_after_repairs() {
    use nsh_table_core::{TableSchema, col};
    let schema = TableSchema::builder(|row: &u32| row.to_string())
        .column(col::text("main", "Main", |_: &u32| String::new()).width(125.0))
        .column(col::text("end", "End", |_: &u32| String::new()).pin_right())
        .column(col::text("id", "ID", |_: &u32| String::new()).pin_left())
        .column(col::text("new", "New", |_: &u32| String::new()).hidden())
        .build();
    let prefs = ColumnPreferences {
        order: ["end", "old", "main", "id", "main"]
            .map(String::from)
            .into(),
        visibility: ["main", "end", "id"]
            .map(|key| (key.to_owned(), false))
            .into(),
        widths: [
            ("main".into(), f32::NAN),
            ("end".into(), 175.0),
            ("old".into(), 120.0),
        ]
        .into(),
    };
    let repaired = prefs.reconcile(&schema.descriptors());
    assert_eq!(schema.reconcile_preferences(&prefs), repaired);
    assert_eq!(repaired.order, ["id", "main", "new", "end"]);
    // The first default-visible definition wins, not the first pinned key.
    assert_eq!(repaired.visible_order(), ["main"]);
    let visible = schema.visible_columns(&prefs);
    assert_eq!(visible.len(), 1);
    assert!(std::ptr::eq(visible[0], &schema.columns()[0]));
    let ordered = schema.ordered_columns(&prefs);
    assert_eq!(ordered, schema.ordered_columns(&repaired));
    assert_eq!(ordered[1].width, Some(125.0));
    assert_eq!(ordered[3].width, Some(175.0));
    assert!(schema.resolved_columns(&prefs)[0].width.unwrap().is_nan());
}

#[test]
fn duplicate_descriptors_keep_the_first_pin_and_last_visibility_default() {
    let mut cols = sample_cols();
    cols.push(ColumnDescriptor {
        key: "id".into(),
        default_hidden: true,
        fixed: ColumnPin::Right,
    });
    let defaults = ColumnPreferences::from_defaults(&cols);
    assert_eq!(defaults.order, ["id", "id", "status", "kernel", "cpu"]);
    let repaired = defaults.reconcile(&cols);
    assert_eq!(repaired.order, ["id", "status", "kernel", "cpu"]);
    assert!(!repaired.is_visible("id"));
}

#[test]
fn repeated_keys_do_not_allow_hiding_the_last_visible_column() {
    let mut columns = sample_cols();
    columns.push(columns[0].clone());
    let mut prefs = ColumnPreferences::from_defaults(&columns);
    assert!(prefs.set_visible("status", false));
    assert!(prefs.toggle_visibility("cpu"));
    assert_eq!(prefs.visible_order(), ["id", "id"]);
    let before = prefs.clone();
    assert!(!prefs.toggle_visibility("id"));
    assert!(!prefs.set_visible("id", false));
    assert_eq!(prefs, before);

    // A later distinct key still permits hiding all occurrences together.
    assert!(prefs.set_visible("kernel", true));
    assert!(prefs.toggle_visibility("id"));
    assert_eq!(prefs.visible_order(), ["kernel"]);
    assert!(!prefs.set_visible("kernel", false));
}

#[test]
fn visibility_edits_keep_partial_orders_and_exact_keys() {
    let mut prefs = ColumnPreferences {
        order: ["é", "e\u{301}"].map(str::to_owned).into(),
        visibility: [("é".into(), true), ("extra".into(), true)].into(),
        ..Default::default()
    };
    // Missing visibility values default to visible, but cannot be edited.
    assert!(!prefs.toggle_visibility("e\u{301}"));
    assert!(prefs.set_visible("é", false));
    assert_eq!(prefs.visible_order(), ["e\u{301}"]);
    assert!(!prefs.toggle_visibility("extra"));
    assert!(prefs.set_visible("é", true));
    assert!(!prefs.set_visible("é", true));
    assert!(prefs.set_visible("extra", false));
    assert_eq!(prefs.visible_count(), 2);
}
