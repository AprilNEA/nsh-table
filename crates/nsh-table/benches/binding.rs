//! `cargo bench -p nsh-table --bench binding`
//! Measures one-shot NSH data projection, not layout, rendering or frame rate.

use std::{hint::black_box, time::Instant};

use nsh_base::DataTableRows;
use nsh_table::{
    CellContent, ProcessingMode, TableSchema, TableState, bind_data_table, col, evaluate,
};

struct Host {
    id: String,
    region: String,
    status: String,
    notes: String,
}

fn measure(size: usize) {
    let rows: Vec<_> = (0..size)
        .map(|i| Host {
            id: format!("host-{i:08}"),
            region: "US East".into(),
            status: if i % 5 == 0 { "Offline" } else { "Online" }.into(),
            notes: format!("note\n#{i}"),
        })
        .collect();
    let schema = TableSchema::builder(|h: &Host| h.id.clone())
        .column(col::mono("id", "ID", |h: &Host| h.id.clone()))
        .column(col::text("region", "Region", |h: &Host| h.region.clone()))
        .column(col::status("status", "Status", |h: &Host| {
            CellContent::text(h.status.clone()).with_secondary("Agent")
        }))
        .column(col::text("notes", "Notes", |h: &Host| h.notes.clone()).hidden())
        .build();
    let state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    let page = evaluate(&schema, &rows, &state, ProcessingMode::Client);
    let bind = || bind_data_table(&schema, &rows, &state, &page);
    let expected = DataTableRows::new(size)
        .texts("id", (0..size).map(|i| format!("host-{i:08}")))
        .texts("region", std::iter::repeat_n("US East", size))
        .texts(
            "status",
            (0..size).map(|i| {
                if i % 5 == 0 {
                    "Offline · Agent"
                } else {
                    "Online · Agent"
                }
            }),
        )
        .texts("notes", (0..size).map(|i| format!("note #{i}")));
    assert_eq!(bind().data, expected);
    drop(expected);
    let mut samples = [std::time::Duration::ZERO; 11];
    for elapsed in &mut samples {
        let start = Instant::now();
        black_box(bind());
        *elapsed = start.elapsed();
    }
    samples.sort_unstable();
    println!("{size} rows, median of 11 runs:");
    println!(
        "  NSH: four columns, one hidden {:.3} us",
        samples[samples.len() / 2].as_secs_f64() * 1e6
    );
}

fn main() {
    measure(128);
    measure(10_000);
}
