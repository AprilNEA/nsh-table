//! Compare callback work, not elapsed time, on the real retained table.

mod common;

use std::{cell::Cell, rc::Rc};

use common::start;
use nsh_base::{DataTable, DataTableApi};
use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};
use nsh_testing::Headless;

const ROWS: u32 = 10_000;
const KEYS: [&str; 4] = ["name", "code", "role", "zone"];
// A 420-point viewport holds fewer than 16 rows. Allow ample overscan and
// multiple binding passes, but never work proportional to all 10,000 rows.
const CALLBACK_BUDGET: usize = 512;
const WORK_BUDGET: u64 = 8_192;

fn grid(column_only: bool) -> impl IntoElement {
    let mut schema = TableSchema::builder(|row: &u32| row.to_string());
    for key in KEYS {
        schema = schema
            .column(col::text(key, key, move |row: &u32| format!("{key} {row}")).width(140.0));
    }
    let schema = schema.build();
    let rows = signal((0..ROWS).collect::<Vec<_>>());
    let table = ReactiveTable::new(
        schema,
        rows.read_only(),
        signal(TableState::default()),
        ProcessingMode::Client,
    );
    let calls = Rc::new(Cell::new([0_usize; 4]));
    let counted = Rc::clone(&calls);
    let render = move |cell: nsh_table::CellInfo<'_>| {
        let index = KEYS.iter().position(|key| *key == cell.key()).unwrap();
        let mut counts = counted.get();
        counts[index] += 1;
        counted.set(counts);
        if cell.key() == "code" {
            Some(text(cell.content().text.clone()))
        } else {
            None
        }
    };
    let table = if column_only {
        table.render_column("code", render)
    } else {
        table.render_cell(render)
    };
    let native = component_ref::<DataTable>();
    for (key, row) in [("f1", 5_000), ("f2", ROWS - 1), ("f3", 0)] {
        on_key(key, move |_| {
            native
                .api::<DataTableApi>()
                .expect("mounted table API")
                .scroll_to_row(row, Some(false));
        });
    }
    let snapshot = signal([0_usize; 4]);
    on_key("f12", move |_| snapshot.set(calls.get()));
    view()
        .flex_1()
        .child(
            table
                .into_element()
                .component_ref(&native)
                .test_id("grid")
                .row_height(px(28.0))
                .header_height(px(28.0))
                .flex_1(),
        )
        .child(text(move || {
            let [name, code, role, zone] = snapshot.get();
            format!("Calls {name} {code} {role} {zone}")
        }))
}

#[component]
fn TableWide() -> impl IntoElement {
    grid(false)
}

#[component]
fn ColumnOnly() -> impl IntoElement {
    grid(true)
}

fn counts(app: &mut Headless) -> Result<[usize; 4], String> {
    app.press_key("f12")?;
    let screen = app.screen();
    let line = screen
        .texts()
        .into_iter()
        .find(|line| line.starts_with("Calls "))
        .ok_or("missing callback snapshot")?;
    let values = line
        .split_whitespace()
        .skip(1)
        .map(|value| value.parse::<usize>().map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    values
        .try_into()
        .map_err(|_| "invalid callback snapshot".into())
}

fn visible(app: &mut Headless, row: u32) -> Result<(), String> {
    for key in KEYS {
        app.wait_for(&format!("text:{key} {row}"))?;
    }
    Ok(())
}

fn measure<C: Component<Props = ()>>(column_only: bool) -> Result<Vec<[usize; 4]>, String> {
    let mut app = start::<C>()?;
    visible(&mut app, 0)?;
    let grid_id = app.screen().id("id:grid")?;
    let mut previous = [0; 4];
    let mut work = nsh_core::WorkCounts::default();
    let mut results = Vec::new();
    for (phase, key, row) in [
        ("mount", None, 0),
        ("middle", Some("f1"), 5_000),
        ("end", Some("f2"), ROWS - 1),
        ("return", Some("f3"), 0),
    ] {
        if let Some(key) = key {
            app.press_key(key)?;
            visible(&mut app, row)?;
            let stale = if row == 0 { ROWS - 1 } else { 0 };
            assert!(!app.shows(&format!("code {stale}")));
        }
        assert_eq!(app.screen().id("id:grid")?, grid_id);
        let current = counts(&mut app)?;
        let delta = std::array::from_fn(|index| current[index] - previous[index]);
        let current_work = app.work_counts()?;
        let cost = current_work.since(work);
        println!(
            "{} {phase}: callbacks={delta:?}, mounts={}, layouts={}, text_measures={}",
            if column_only { "column" } else { "table" },
            cost.mount_items,
            cost.layouts,
            cost.text_measures,
        );
        assert!(delta[1] > 0, "custom cells must bind at {phase}");
        for (index, count) in delta.iter().enumerate() {
            assert!(
                *count <= CALLBACK_BUDGET,
                "unbounded callbacks at {phase}: {delta:?}"
            );
            if column_only && index != 1 {
                assert_eq!(*count, 0, "native columns must bypass the callback");
            } else {
                assert!(*count > 0, "table-wide rendering must visit every column");
            }
        }
        assert!(
            cost.mount_items <= WORK_BUDGET,
            "unbounded mounts at {phase}"
        );
        assert!(cost.layouts <= WORK_BUDGET, "unbounded layouts at {phase}");
        assert!(
            cost.text_measures <= WORK_BUDGET,
            "unbounded text measures at {phase}"
        );
        results.push(delta);
        previous = current;
        work = current_work;
    }
    Ok(results)
}

#[test]
fn column_rendering_bounds_large_table_scroll_work() -> Result<(), String> {
    let wide = measure::<TableWide>(false)?;
    let column = measure::<ColumnOnly>(true)?;
    for (wide, column) in wide.iter().zip(&column) {
        assert!(wide.iter().sum::<usize>() > column.iter().sum::<usize>());
    }
    Ok(())
}
