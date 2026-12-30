//! Query and layout repair on wide schemas, without evaluating any rows.

use nsh_table_core::{
    FilterValue, PaginationState, SavedView, SortEntry, TableQuery, TableSchema, TableState, col,
};

fn schema(count: usize) -> TableSchema<u8> {
    TableSchema::builder(|_: &u8| panic!("restoring a query must not access rows"))
        .columns((0..count).map(|i| {
            let column = col::text(format!("c{i}"), "Field", |_: &u8| unreachable!()).filter_text();
            match i {
                0 => column.unsortable(),
                1 => column.hidden(),
                _ => column,
            }
        }))
        .build()
}

#[test]
fn wide_queries_repair_in_input_order_and_only_keep_valid_settings() {
    // Same query on a dense schema and on a much wider one. Several keys
    // participate in both sorting and filtering; the last key is a late hit.
    for count in [80, 512] {
        let schema = schema(count);
        let mut original = TableQuery::default();
        original.filters.set_search("  host  ");
        for i in (1..=48).rev() {
            original
                .sorting
                .entries
                .push(SortEntry::desc(format!("c{i}")));
            original.filters.set_text(format!("c{i}"), "  value  ");
        }
        let last = format!("c{}", count - 1);
        original.sorting.entries.push(SortEntry::asc(&last));
        original
            .filters
            .columns
            .insert(last.clone(), FilterValue::Text(" ".into()));
        let mut saved = original.clone();
        saved.sorting.entries.extend([
            SortEntry::asc("missing"),
            SortEntry::desc("c0"),
            SortEntry::asc("c1"),
        ]);
        saved.filters.set_number_range("c50", Some(0.0), None);
        saved
            .filters
            .set_enum("deleted", (0..256).map(|i| format!("obsolete-{i}")));
        saved.pagination = Some(PaginationState {
            page_index: usize::MAX,
            page_size: 0,
        });
        let input = saved.clone();
        let result = saved.restore(&schema);
        assert_eq!(saved, input);
        original.pagination = Some(PaginationState {
            page_index: usize::MAX,
            page_size: 1,
        });
        assert_eq!(result.query, original);
        assert_eq!(
            result
                .issues
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            [
                "sorting.entries[49] (missing)",
                "sorting.entries[50] (c0)",
                "sorting.entries[51] (c1)",
                "filters.columns[\"c50\"]",
                "filters.columns[\"deleted\"]",
                "pagination.page_size",
            ]
        );
        assert!(result.issues[2].message.contains("duplicate"));
        assert!(result.query.restore(&schema).issues.is_empty());
    }
}

#[test]
fn unchanged_order_still_reports_independent_visibility_and_width_repairs() {
    let schema = schema(96);
    let mut saved = SavedView::from_state(&TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    });
    saved.columns.visibility.remove("c2");
    saved.columns.visibility.insert("old".into(), false);
    saved.columns.set_width("c3", 120.0);
    saved.columns.widths.insert("c4".into(), f32::INFINITY);
    saved.columns.set_width("old", 40.0);
    let mut target = TableState::default();
    target.selection.toggle("off-page");
    target.selection.set("anchor", false);
    let selection = target.selection.clone();
    let result = saved.restore_into(&schema, &mut target);
    assert_eq!(
        result
            .issues
            .iter()
            .map(|i| i.path.as_str())
            .collect::<Vec<_>>(),
        [
            "columns.visibility[\"old\"]",
            "columns.visibility[\"c2\"]",
            "columns.widths[\"c4\"]",
            "columns.widths[\"old\"]",
        ]
    );
    assert_eq!(result.view.columns.order, saved.columns.order);
    assert_eq!(target.columns.widths.len(), 1);
    assert_eq!(target.columns.widths["c3"], 120.0);
    assert_eq!(target.selection, selection);
    assert_eq!(SavedView::from_state(&target), result.view);
    assert!(result.view.restore(&schema).issues.is_empty());
}
