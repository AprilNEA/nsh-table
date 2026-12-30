//! Run with `cargo bench -p nsh-table-core --bench workflows`.
//! Fixed inputs and medians for local comparisons, not latency promises.

use std::{hint::black_box, time::Instant};

use nsh_table_core::{
    CellEdit, ColumnFacet, Expansion, GroupedSnapshot, ProcessingMode, TableSchema, TableState,
    TreeSnapshot, col, commit_edits, evaluate,
};

#[derive(Clone)]
struct Row {
    id: String,
    parent: Option<String>,
    load: u32,
}

fn measure<R>(name: &str, mut run: impl FnMut() -> R) {
    black_box(run());
    let mut times = [std::time::Duration::ZERO; 11];
    for elapsed in &mut times {
        let start = Instant::now();
        black_box(run());
        *elapsed = start.elapsed();
    }
    times.sort_unstable();
    println!(
        "  {name:<35} {:>10.1} us",
        times[times.len() / 2].as_secs_f64() * 1e6
    );
}

fn main() {
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(
            col::number(
                "load",
                "Load",
                |r: &Row| Some(f64::from(r.load)),
                |n| n.to_string(),
            )
            .editable_with(|r, value| {
                r.load = value.parse().map_err(|_| "invalid load")?;
                Ok(())
            }),
        )
        .build();
    // Keep the original workflows free of the numeric facet's extra scan.
    let filter_schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(
            col::number(
                "load",
                "Load",
                |r: &Row| Some(f64::from(r.load)),
                |n| n.to_string(),
            )
            .unsortable()
            .filter_number_range(None, |r| Some(f64::from(r.load))),
        )
        .build();
    for size in [10_000_u32, 100_000] {
        let mut rows: Vec<_> = (0..size)
            .map(|i| Row {
                id: i.to_string(),
                parent: i.checked_sub(1).map(|n| (n / 8).to_string()),
                load: (i * 37) % 101,
            })
            .collect();
        let mut state = TableState::default();
        state.sorting.toggle("load", false);
        for i in (0..size).step_by(10) {
            state.selection.set(i.to_string(), true);
        }
        println!("{size} rows, median of 11 runs:");
        measure("client: numeric sort + IDs", || {
            evaluate(&schema, &rows, &state, ProcessingMode::Client)
        });
        // A separate state measures filtering without sorting or pagination.
        let mut filter_state = TableState::default();
        filter_state
            .filters
            .set_number_range("load", Some(40.0), Some(60.0));
        assert!(filter_state.sorting.is_empty());
        assert!(filter_state.pagination.is_none());

        // Check exact membership, source order, IDs, and counts outside timing.
        // This oracle uses integer comparisons, not the engine's filter matcher.
        let expected_indices: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| (40..=60).contains(&row.load).then_some(i))
            .collect();
        assert!(!expected_indices.is_empty() && expected_indices.len() < rows.len());
        let expected_ids: Vec<_> = expected_indices
            .iter()
            .map(|&i| rows[i].id.clone())
            .collect();
        let filtered = evaluate(&filter_schema, &rows, &filter_state, ProcessingMode::Client);
        assert_eq!(filtered.total_rows, rows.len());
        assert_eq!(filtered.filtered_rows, expected_indices.len());
        assert_eq!(filtered.row_count, expected_indices.len());
        assert_eq!(filtered.visible_indices, expected_indices);
        assert_eq!(filtered.visible_ids, expected_ids);
        // A numeric facet excludes its own filter, so bounds cover all input.
        assert_eq!(
            filtered.facets.get("load"),
            Some(&ColumnFacet::NumberBounds {
                min: 0.0,
                max: 100.0,
            })
        );
        measure("client: filter load [40, 60] + IDs", || {
            evaluate(&filter_schema, &rows, &filter_state, ProcessingMode::Client)
        });
        measure("manual: 128 loaded rows", || {
            evaluate(
                &schema,
                &rows[32..160],
                &state,
                ProcessingMode::Manual {
                    total_rows: rows.len(),
                    data_start: 32,
                },
            )
        });
        let snapshot = evaluate(&schema, &rows, &state, ProcessingMode::Client);
        measure("selection: all loaded marks", || {
            snapshot
                .visible_ids
                .iter()
                .map(|id| state.selection.is_selected(id))
                .collect::<Vec<_>>()
        });
        measure("groups: 16 keys + totals", || {
            let groups = GroupedSnapshot::new(&rows, &snapshot, |r| r.load % 16).unwrap();
            groups
                .groups()
                .iter()
                .map(|g| g.fold(0_u64, |n, row| n + u64::from(row.row.load)))
                .collect::<Vec<_>>()
        });
        let expansion = Expansion::default();
        measure("tree: build + traverse", || {
            TreeSnapshot::new(&rows, &snapshot, |r| r.parent.as_deref())
                .unwrap()
                .items(&expansion)
                .map(|row| row.depth)
                .sum::<usize>()
        });
        let edits = [CellEdit::new("42", "load", "17")];
        measure("edit: resolve + commit one row", || {
            commit_edits(&schema, &mut rows, &edits).unwrap();
            rows[42].load
        });
    }
}
