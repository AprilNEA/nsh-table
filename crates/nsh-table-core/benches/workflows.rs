//! Run with `cargo bench -p nsh-table-core --bench workflows`.
//! Fixed inputs and medians for local comparisons, not latency promises.

use std::{hint::black_box, time::Instant};

use nsh_table_core::{
    CellEdit, Expansion, GroupedSnapshot, ProcessingMode, TableSchema, TableState, TreeSnapshot,
    col, commit_edits, evaluate,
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
