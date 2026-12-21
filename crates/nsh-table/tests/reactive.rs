//! Exercise real NSH events on a retained table rather than calling event helpers.

use nsh_core::{
    Size,
    platform::{Environment, Idiom, Os},
    prelude::*,
};
use nsh_engine::EngineConfig;
use nsh_table::{
    ColumnFacet, PaginationState, ProcessingMode, ReactiveTable, TableSchema, TableState, col,
};
use nsh_testing::{Headless, windowed_root};

#[derive(Clone, PartialEq)]
struct Item(u32, &'static str, &'static str);

fn schema() -> TableSchema<Item> {
    TableSchema::builder(|item: &Item| format!("record-{}", item.0))
        .column(col::text("name", "Name", |i: &Item| i.1.to_owned()).width(150.0))
        .column(
            col::text("code", "Code", |i: &Item| i.0.to_string())
                .hidden()
                .width(100.0),
        )
        .column(
            col::text("team", "Team", |i: &Item| i.2.to_owned())
                .filter_enum(vec![], |i| i.2.to_owned())
                .width(120.0),
        )
        .build()
}

fn start<C: Component<Props = ()>>() -> Result<Headless, String> {
    let viewport = Size::new(px(640.0), px(420.0));
    let mut app = Headless::start(EngineConfig {
        viewport,
        environment: Environment {
            idiom: Idiom::Desktop,
            os: Os::MacOs,
            window: viewport,
            ..Environment::default()
        },
        ..EngineConfig::new(windowed_root::<C>())
    })
    .map_err(|e| e.to_string())?;
    app.first_render()?;
    Ok(app)
}

#[component]
fn Inventory() -> impl IntoElement {
    let schema = schema();
    let rows = signal(vec![
        Item(8, "Desk 10", "North"),
        Item(9, "Desk 2", "South"),
        Item(1, "Desk 4", "South"),
    ]);
    let state = signal(TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    });
    let opened = signal(String::from("none"));
    let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client)
        .on_activate(move |id| opened.set(id.to_owned()));
    let result = table.view();
    on_key("f1", move |_| {
        state.update(|s| s.filters.set_search("South"))
    });
    on_key("f2", move |_| {
        state.update(|s| s.filters.set_search("missing"))
    });
    on_key("f3", move |_| state.update(|s| s.filters.set_search("")));
    on_key("f4", move |_| rows.update(|items| items[0].1 = "Desk 11"));
    on_key("f5", move |_| {
        state.update(|s| s.pagination = Some(PaginationState::new(2)))
    });
    on_key("f6", move |_| {
        state.update(|s| {
            s.pagination = Some(PaginationState {
                page_size: 2,
                page_index: 1,
            });
        })
    });
    on_key("f7", move |_| result.toggle_all_visible());
    on_key("f8", move |_| {
        state.update(|s| {
            s.columns.toggle_visibility("code");
        })
    });
    on_key("f9", move |_| rows.set(Vec::new()));
    view()
        .flex_1()
        .child(table.into_element().test_id("grid").flex_1())
        .child(text(move || format!("Opened {}", opened.get())))
        .child(text(move || {
            format!(
                "Matches {} {:?}",
                result.filtered_rows(),
                result.empty_kind()
            )
        }))
        .child(text(move || {
            result.with_facets(|facets| {
                let Some(ColumnFacet::Counts(counts)) = facets.get("team") else {
                    return String::new();
                };
                format!("North count {}", counts.get("North").copied().unwrap_or(0))
            })
        }))
        .child(text(move || {
            format!(
                "Picked {} {:?}",
                state.with(|s| s.selection.len()),
                result.select_all_state()
            )
        }))
        .child(text(move || {
            state.with(|s| format!("Order {}", s.columns.order.join("/")))
        }))
        .child(text(move || {
            state.with(|s| {
                format!(
                    "Width {:.0}",
                    s.columns.widths.get("name").copied().unwrap_or(150.0)
                )
            })
        }))
}

fn y(app: &Headless, name: &str) -> f32 {
    app.screen()
        .layout(name)
        .unwrap()
        .unwrap()
        .bounds
        .origin
        .y
        .0
}

#[test]
fn native_sort_cycles_and_activation_follow_the_current_rows_without_remount() -> Result<(), String>
{
    let mut app = start::<Inventory>()?;
    let grid = app.screen().id("id:grid")?;
    assert!(y(&app, "Desk 10") < y(&app, "Desk 2"));
    app.press("id:sort:name")?;
    assert!(y(&app, "Desk 2") < y(&app, "Desk 10"));
    app.press("Desk 2")?;
    app.wait_for("Opened record-9")?;
    app.press_key("down")?;
    app.press_key("enter")?;
    app.wait_for("Opened record-1")?;
    app.press("Name")?;
    app.press_key("enter")?;
    assert!(y(&app, "Desk 4") < y(&app, "Desk 2"));
    app.press_key("space")?;
    assert!(y(&app, "Desk 2") < y(&app, "Desk 4"));
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[test]
fn filters_and_same_id_refresh_update_cells_facets_and_empty_state() -> Result<(), String> {
    let mut app = start::<Inventory>()?;
    let grid = app.screen().id("id:grid")?;
    app.press_key("f4")?;
    app.wait_for("Desk 11")?;
    assert!(!app.shows("Desk 10"));
    app.press_key("f1")?;
    app.wait_for("Matches 2 NonEmpty")?;
    app.wait_for("North count 0")?;
    assert!(!app.shows("Desk 11"));
    app.press("Desk 2")?;
    app.wait_for("Opened record-9")?;
    app.press_key("f2")?;
    app.wait_for("Matches 0 FilteredEmpty")?;
    assert!(!app.shows("Desk 2"));
    app.press_key("f3")?;
    app.wait_for("North count 1")?;
    app.wait_for("Desk 11")?;
    app.press_key("f9")?;
    app.wait_for("Matches 0 EmptyDataset")?;
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[test]
fn modifier_selection_and_select_all_are_scoped_to_the_current_page() -> Result<(), String> {
    let mut app = start::<Inventory>()?;
    app.press("id:sort:name")?;
    app.hold_keys("mod", true)?;
    app.press("Desk 2")?;
    app.hold_keys("mod", false)?;
    app.wait_for("Picked 1 Indeterminate")?;
    app.hold_keys("shift", true)?;
    app.press("Desk 4")?;
    app.hold_keys("shift", false)?;
    app.wait_for("Picked 2 Indeterminate")?;
    app.wait_for("Opened none")?;
    app.press_key("f5")?;
    app.wait_for("Picked 2 Checked")?;
    app.press_key("f6")?;
    app.wait_for("Picked 2 Unchecked")?;
    app.press("Desk 10")?;
    app.wait_for("Opened record-8")?;
    app.press_key("f7")?;
    app.wait_for("Picked 3 Checked")?;
    app.press_key("f5")?;
    app.press_key("f7")?;
    app.wait_for("Picked 1 Unchecked")?;
    Ok(())
}

#[test]
fn drag_resize_move_and_visibility_keep_the_native_grid_mounted() -> Result<(), String> {
    let mut app = start::<Inventory>()?;
    let grid = app.screen().id("id:grid")?;
    app.drag(
        "id:resize:name",
        point(px(60.0), px(0.0)),
        Default::default(),
    )?;
    app.wait_for("Width 210")?;
    app.drag("text:Team", point(px(-240.0), px(0.0)), Default::default())?;
    app.wait_for("Order team/code/name")?;
    app.press_key("f8")?;
    app.wait_for("Code")?;
    app.wait_for("Width 210")?;
    app.press_key("f8")?;
    assert!(!app.shows("Code"));
    assert_eq!(app.screen().id("id:grid")?, grid);
    Ok(())
}

#[component]
fn ServerWindow() -> impl IntoElement {
    let state = signal(TableState::default());
    let rows = signal(vec![Item(5, "Desk 8", "North"), Item(6, "Desk 3", "South")]);
    let mode = signal(ProcessingMode::Manual {
        total_rows: 1000,
        data_start: 0,
    });
    let opened = signal(String::from("none"));
    let table = ReactiveTable::new(schema(), rows.read_only(), state, mode)
        .on_activate(move |id| opened.set(id.to_owned()));
    let result = table.view();
    on_key("f1", move |_| {
        batch(|| {
            rows.set(vec![Item(77, "Desk 7", "North")]);
            mode.set(ProcessingMode::Manual {
                total_rows: 500,
                data_start: 3,
            });
        })
    });
    view()
        .flex_1()
        .child(table.into_element().flex_1())
        .child(text(move || {
            format!("Server matches {}", result.filtered_rows())
        }))
        .child(text(move || format!("Opened {}", opened.get())))
        .child(text(move || {
            state.with(|s| format!("Sort keys {}", s.sorting.entries.len()))
        }))
}

#[test]
fn server_sort_is_an_intent_and_window_updates_use_absolute_positions() -> Result<(), String> {
    let mut app = start::<ServerWindow>()?;
    app.press("id:sort:name")?;
    app.wait_for("Sort keys 1")?;
    assert!(y(&app, "Desk 8") < y(&app, "Desk 3"));
    app.press_key("f1")?;
    app.wait_for("Server matches 500")?;
    app.press("Desk 7")?;
    app.wait_for("Opened record-77")?;
    app.press_key("up")?;
    app.press_key("enter")?;
    app.wait_for("Opened record-77")?;
    Ok(())
}

/// Count real accessor calls instead of asserting a machine-specific time limit.
#[component]
fn LargeResult() -> impl IntoElement {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let accesses = Arc::new(AtomicUsize::new(0));
    let ids = Arc::clone(&accesses);
    let cells = Arc::clone(&accesses);
    let schema = TableSchema::builder(move |row: &u32| {
        ids.fetch_add(1, Ordering::Relaxed);
        row.to_string()
    })
    .column(
        col::text("name", "Name", move |row: &u32| {
            cells.fetch_add(1, Ordering::Relaxed);
            format!("Item {row}")
        })
        .width(150.0),
    )
    .build();
    let rows = signal((0..10_000).collect::<Vec<u32>>());
    let state = signal(TableState::default());
    let table = ReactiveTable::new(schema, rows.read_only(), state, ProcessingMode::Client);
    let count = signal(0_usize);
    on_key("f1", move |_| {
        count.set(accesses.swap(0, Ordering::Relaxed))
    });
    view()
        .flex_1()
        .child(table.into_element().flex_1())
        .child(text(move || format!("Accesses {}", count.get())))
        .child(text(move || {
            state.with(|s| {
                format!(
                    "Selected {} resized {}",
                    s.selection.len(),
                    s.columns.widths.len()
                )
            })
        }))
}

#[test]
fn selection_and_resize_do_not_revisit_ten_thousand_rows() -> Result<(), String> {
    let mut app = start::<LargeResult>()?;
    app.wait_for("Item 0")?;
    app.press_key("f1")?;
    assert!(!app.shows("Accesses 0"));
    app.hold_keys("mod", true)?;
    app.press("Item 0")?;
    app.hold_keys("mod", false)?;
    app.drag(
        "id:resize:name",
        point(px(60.0), px(0.0)),
        Default::default(),
    )?;
    app.wait_for("Selected 1 resized 1")?;
    app.press_key("f1")?;
    app.wait_for("Accesses 0")?;
    Ok(())
}
