//! Saved layouts with pinned, hidden and newly added columns.

use nsh_table_core::{TableSchema, col};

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
    }
}
