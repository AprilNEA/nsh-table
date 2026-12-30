//! Layout reconciliation and saved-view restoration without evaluating rows.

use nsh_table_core::{SavedView, SortEntry, TableSchema, TableState, col};

use super::measure;

pub(super) fn run() {
    for count in [13, 256, 1_024] {
        let mut builder = TableSchema::builder(|row: &u32| row.to_string());
        for i in 0..count {
            let key = format!("k{i}");
            let column = col::text(&key, &key, |row: &u32| row.to_string());
            builder = builder.column(match i % 8 {
                0 => column.pin_left(),
                1 => column.pin_right(),
                2 | 3 => column.hidden(),
                _ => column,
            });
        }
        let schema = builder.build();
        let mut saved = schema.default_preferences();
        saved.order.reverse();
        saved.order.truncate(count - 2);
        saved.order.extend(["obsolete".into(), "k3".into()]);
        saved.set_width("k3", 156.0);
        let repaired = schema.reconcile_preferences(&saved);
        assert_eq!(repaired.order.len(), count);
        assert_eq!(
            schema.visible_columns(&saved).len(),
            repaired.visible_count()
        );
        assert_eq!(
            schema.ordered_columns(&saved),
            schema.ordered_columns(&repaired)
        );
        println!("Layout: {count} columns");
        measure("reconcile preferences", || {
            schema.reconcile_preferences(&saved)
        });
        measure("ordered column specs", || schema.ordered_columns(&saved));
        measure("borrow visible columns", || schema.visible_columns(&saved));
        let mut chooser = repaired.clone();
        assert!(chooser.is_visible("k0"));
        measure("hide and restore one column", || {
            let hidden = chooser.set_visible("k0", false);
            let shown = chooser.set_visible("k0", true);
            (hidden, shown)
        });
        assert_eq!(chooser, repaired);
        measure_restore(count);
    }
}

fn measure_restore(count: usize) {
    let schema = TableSchema::builder(|row: &u32| row.to_string())
        .columns((0..count).map(|i| {
            col::text(format!("column-{i}"), "Field", |row: &u32| row.to_string()).filter_text()
        }))
        .build();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    for column in schema.columns() {
        state.sorting.entries.push(SortEntry::asc(&column.key));
        state.filters.set_text(&column.key, "host");
    }
    let saved = SavedView::from_state(&state);
    assert!(saved.restore(&schema).issues.is_empty());
    println!("Restore: {count} columns");
    measure("dense query", || saved.query.restore(&schema));
    measure("saved view + apply", || {
        saved.restore_into(&schema, &mut state)
    });
    if count == 13 {
        let mut obsolete = TableState::default();
        obsolete
            .filters
            .set_enum("deleted", (0..2_048).map(|i| format!("{i:0128}")));
        let query = obsolete.query();
        assert_eq!(query.restore(&schema).issues.len(), 1);
        measure("drop stale 256 KiB enum filter", || query.restore(&schema));
    }
}
