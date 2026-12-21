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
