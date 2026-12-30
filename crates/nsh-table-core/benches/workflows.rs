//! Local medians on fixed inputs: `cargo bench -p nsh-table-core --bench workflows`.

#[path = "workflows/layout.rs"]
mod layout;

use nsh_table_core::{
    CellEdit, ColumnFacet, Expansion, GroupedSnapshot, PaginationState, ProcessingMode,
    RowSelectionState, SortEntry, TableSchema, TableState, TreeSnapshot, col, commit_edits,
    evaluate,
};
use std::{hint::black_box, time::Instant};

#[derive(Clone)]
struct Row {
    id: String,
    parent: Option<String>,
    load: u32,
}

fn measure<R>(name: &str, mut run: impl FnMut() -> R) {
    let warmup = Instant::now();
    black_box(run());
    // Amortize clock resolution for small pages. Report time per evaluation.
    let batch = (250_000 / warmup.elapsed().as_nanos().max(1)).clamp(1, 1_000) as u32;
    let mut times = [std::time::Duration::ZERO; 11];
    for elapsed in &mut times {
        let start = Instant::now();
        for _ in 0..batch {
            black_box(run());
        }
        *elapsed = start.elapsed() / batch;
    }
    times.sort_unstable();
    println!(
        "  {name:<35} {:>10.3} us",
        times[times.len() / 2].as_secs_f64() * 1e6
    );
}

fn measure_page(
    name: &str,
    schema: &TableSchema<Row>,
    rows: &[Row],
    mut state: TableState,
    ordered: &[usize],
) {
    let page_size = 25;
    let page_index = ordered.len() / 2 / page_size;
    state.pagination = Some(PaginationState {
        page_index,
        page_size,
    });
    let page = evaluate(schema, rows, &state, ProcessingMode::Client);
    let start = page_index * page_size;
    assert_eq!(page.filtered_rows, ordered.len());
    assert_eq!(page.visible_indices, &ordered[start..start + page_size]);
    assert_eq!(page.visible_ids.len(), page_size);
    for (id, &i) in page.visible_ids.iter().zip(&page.visible_indices) {
        assert_eq!(id, &rows[i].id);
    }
    measure(name, || {
        evaluate(schema, rows, &state, ProcessingMode::Client)
    });
}

fn measure_facets(rows: &[Row]) {
    let mut schema = TableSchema::builder(|r: &Row| r.id.clone());
    let mut state = TableState::default();
    for i in 0..8 {
        let key = format!("load{i}");
        let value = move |r: &Row| Some(f64::from((r.load + i * 13) % 101));
        schema = schema.column(
            col::number(&key, "Load", value, |v| v.to_string()).filter_number_range(None, value),
        );
        state.filters.set_number_range(key, Some(7.0), None);
    }
    let schema = schema.build();
    let eligible = |load: u32, except: Option<u32>| {
        (0..8).all(|i| Some(i) == except || (load + i * 13) % 101 >= 7)
    };
    let expected: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| eligible(row.load, None).then_some(i))
        .collect();
    let full = evaluate(&schema, rows, &state, ProcessingMode::Client);
    assert_eq!(full.visible_indices, expected);
    // All 101 input values occur. Exclude exactly the column being summarized.
    for i in 0..8 {
        let values = (0..101)
            .filter(|&n| eligible(n, Some(i)))
            .map(|n| (n + i * 13) % 101);
        assert_eq!(
            full.facets[&format!("load{i}")],
            ColumnFacet::NumberBounds {
                min: f64::from(values.clone().min().unwrap()),
                max: f64::from(values.max().unwrap()),
            }
        );
    }
    measure_page(
        "client: 8 filters + facets, page 25",
        &schema,
        rows,
        state,
        &expected,
    );
}

fn measure_search(size: usize) {
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .column(col::text("host", "Host", |r: &Row| r.id.clone()).filter_text())
        .build();
    // Each tenth row matches by construction. No engine matcher in the oracle.
    let expected: Vec<_> = (0..size).step_by(10).collect();
    let mut rows: Vec<_> = (0..size)
        .map(|i| Row {
            id: format!(
                "host-{i:08}.us-EAST-1.{}",
                if i % 10 == 0 { "Prod" } else { "dev" }
            ),
            parent: None,
            load: 0,
        })
        .collect();
    let mut state = TableState::default();
    state.filters.set_search("pRoD");
    measure_page(
        "client: ASCII suffix, page 25",
        &schema,
        &rows,
        state.clone(),
        &expected,
    );
    for (i, row) in rows.iter_mut().enumerate() {
        let site = if i % 10 == 0 { "École" } else { "Réseau" };
        row.id = format!("{site}: {}", row.id);
    }
    state.filters.set_search(" ÉCOLE ");
    state.filters.set_text("host", "PROD");
    measure_page(
        "client: Unicode + filter, page 25",
        &schema,
        &rows,
        state,
        &expected,
    );
}

fn measure_repeated_prefix() {
    let schema = TableSchema::builder(|i: &usize| i.to_string())
        .column(col::text("text", "Text", |i: &usize| {
            let mut value = "aA".repeat(1_024);
            value.push(if i.is_multiple_of(4) { 'B' } else { 'C' });
            value
        }))
        .build();
    let rows: Vec<_> = (0..1_024).collect();
    let mut state = TableState::default();
    state.filters.set_search(format!("{}b", "a".repeat(63)));
    let run = || evaluate(&schema, &rows, &state, ProcessingMode::Client);
    assert_eq!(
        run().visible_indices,
        (0..1_024).step_by(4).collect::<Vec<_>>()
    );
    println!("1024 rows, median of 11 runs:");
    measure("client: repeated prefix, 64 bytes", run);
}

fn measure_selection(ids: &[String]) {
    let select = || {
        let mut selection = RowSelectionState::new();
        selection.toggle_all_visible(ids);
        selection
    };
    let mut full = select();
    assert_eq!(full.len(), ids.len());
    measure("selection: select all from empty", select);

    let last = ids.last().unwrap();
    measure("selection: uncheck last + fill", || {
        full.set(last, false);
        full.toggle_all_visible(ids);
        full.len()
    });
    assert_eq!(full.len(), ids.len());

    let mut sparse = RowSelectionState::new();
    sparse.toggle_all_visible(&ids[ids.len() - 64..]);
    let before = sparse.clone();
    measure("selection: retain 64 IDs", || {
        sparse.retain_existing(ids);
        sparse.len()
    });
    assert_eq!(sparse, before);
}

fn measure_batch_edits() {
    let key = |i: u32| format!("c{i:03}");
    let schema = TableSchema::builder(|r: &Row| r.id.clone())
        .columns((0..256).map(|i| {
            col::text(key(i), "Load", |r: &Row| r.load.to_string()).editable_with(
                move |row, value| {
                    row.load = i + value.parse::<u32>().map_err(|_| "invalid load")?;
                    Ok(())
                },
            )
        }))
        .build();
    let mut rows: Vec<_> = (0..128)
        .map(|i| Row {
            id: i.to_string(),
            parent: None,
            load: 0,
        })
        .collect();
    let grid: Vec<_> = (0..512)
        .map(|i| CellEdit::new((i / 256).to_string(), key(i % 256), i.to_string()))
        .collect();
    let repeated = vec![CellEdit::new("127", key(255), "42"); 512];
    println!("128 rows, 256 columns, median of 11 runs:");
    measure("edit: paste 2 x 256 cells", || {
        commit_edits(&schema, &mut rows, &grid).unwrap();
        (rows[0].load, rows[1].load)
    });
    assert_eq!((rows[0].load, rows[1].load), (255 + 255, 255 + 511));
    measure("edit: repeat one cell 512 times", || {
        commit_edits(&schema, &mut rows, &repeated).unwrap();
        rows[127].load
    });
    assert_eq!(rows[127].load, 255 + 42);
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
        .column(col::text("id", "ID", |r: &Row| r.id.clone()))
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
        let mut ordered: Vec<_> = (0..rows.len()).collect();
        measure_page(
            "client: plain page of 25",
            &schema,
            &rows,
            TableState::default(),
            &ordered,
        );
        measure_page(
            "client: filtered page of 25",
            &filter_schema,
            &rows,
            filter_state,
            &expected_indices,
        );
        measure_search(rows.len());
        measure_facets(&rows);
        ordered.sort_by_key(|&i| rows[i].load);
        measure_page(
            "client: sorted page of 25",
            &schema,
            &rows,
            state.clone(),
            &ordered,
        );
        // The text IDs are decimal source indices. Compare integers in the
        // oracle, independently of the natural comparison used by the column.
        let mut multi = state.clone();
        multi.sorting.entries.push(SortEntry::desc("id"));
        ordered.sort_by_key(|&i| (rows[i].load, std::cmp::Reverse(i)));
        measure_page(
            "client: load + ID desc, page 25",
            &schema,
            &rows,
            multi,
            &ordered,
        );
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
        measure_selection(&snapshot.visible_ids);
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
    measure_repeated_prefix();
    measure_batch_edits();
    layout::run();
}
