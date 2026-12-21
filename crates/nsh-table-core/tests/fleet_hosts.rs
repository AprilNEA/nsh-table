//! End-to-end integration tests modeling a Fleet Hosts console table.

use nsh_table_core::*;

#[derive(Clone, Debug)]
struct Host {
    id: &'static str,
    hostname: &'static str,
    region: &'static str,
    status: &'static str,
    status_detail: &'static str,
    cpu_pct: Option<f64>,
    sandboxes: u32,
    kernel: &'static str,
    last_seen_epoch: Option<i64>,
    notes: &'static str,
}

fn hosts_schema() -> TableSchema<Host> {
    TableSchema::builder(|h: &Host| h.id.to_owned())
        .column(
            col::mono("hostname", "Host", |h: &Host| h.hostname.to_owned())
                .description("Unique hostname of the fleet worker node")
                .pin_left()
                .width(180.0),
        )
        .column(
            col::status("status", "Status", |h: &Host| {
                let tone = match h.status {
                    "online" => StatusTone::Success,
                    "degraded" => StatusTone::Warning,
                    _ => StatusTone::Danger,
                };
                CellContent::badge(h.status, tone).with_secondary(h.status_detail)
            })
            .filter_enum(
                vec![
                    FilterOption::new("online", "Online"),
                    FilterOption::new("degraded", "Degraded"),
                    FilterOption::new("offline", "Offline"),
                ],
                |h| h.status.to_owned(),
            )
            .width(170.0),
        )
        .column(
            col::text("region", "Region", |h: &Host| h.region.to_owned())
                .filter_enum(
                    vec![
                        FilterOption::same("us-east-1"),
                        FilterOption::same("eu-west-1"),
                        FilterOption::same("ap-sg-1"),
                    ],
                    |h| h.region.to_owned(),
                )
                .width(110.0),
        )
        .column(
            col::number("cpu", "CPU", |h: &Host| h.cpu_pct, |v| format!("{v:.1}%"))
                .filter_number_range(Some("%".into()), |h| h.cpu_pct)
                .width(96.0),
        )
        .column(
            col::number(
                "sandboxes",
                "Sandboxes",
                |h: &Host| Some(f64::from(h.sandboxes)),
                |v| format!("{v:.0}"),
            )
            .width(104.0),
        )
        .column(
            col::mono("kernel", "Kernel", |h: &Host| h.kernel.to_owned())
                .hidden()
                .detail_label("Linux Kernel")
                .width(140.0),
        )
        .column(
            col::timestamp(
                "last_seen",
                "Last Seen",
                |h: &Host| h.last_seen_epoch,
                |ts| format!("ts:{ts}"),
            )
            .width(130.0),
        )
        .column(
            col::text("notes", "Notes", |h: &Host| h.notes.to_owned())
                .grow(1.0)
                .width(200.0),
        )
        .build()
}

fn sample_hosts() -> Vec<Host> {
    vec![
        Host {
            id: "h-10",
            hostname: "worker-10",
            region: "us-east-1",
            status: "online",
            status_detail: "ready",
            cpu_pct: Some(24.5),
            sandboxes: 12,
            kernel: "6.8.12",
            last_seen_epoch: Some(1_700_000_300),
            notes: "primary pool\nline two",
        },
        Host {
            id: "h-2",
            hostname: "worker-2",
            region: "us-east-1",
            status: "degraded",
            status_detail: "high disk io",
            cpu_pct: Some(88.0),
            sandboxes: 31,
            kernel: "6.8.12",
            last_seen_epoch: Some(1_700_000_200),
            notes: "investigating nvme latency",
        },
        Host {
            id: "h-3",
            hostname: "worker-3",
            region: "eu-west-1",
            status: "online",
            status_detail: "ready",
            cpu_pct: Some(15.0),
            sandboxes: 8,
            kernel: "6.8.11",
            last_seen_epoch: Some(1_700_000_400),
            notes: "eu edge pool",
        },
        Host {
            id: "h-4",
            hostname: "worker-4",
            region: "ap-sg-1",
            status: "offline",
            status_detail: "heartbeat timeout",
            cpu_pct: None,
            sandboxes: 0,
            kernel: "6.6.40",
            last_seen_epoch: Some(1_700_000_050),
            notes: "drain scheduled",
        },
    ]
}

#[test]
fn single_schema_generates_columns_filters_facets_and_detail_sheet() {
    let schema = hosts_schema();
    let hosts = sample_hosts();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };

    let cols = schema.resolved_columns(&state.columns);
    assert_eq!(cols.len(), 8);
    assert!(cols.iter().find(|c| c.key == "kernel").unwrap().hidden);
    assert!(
        cols.iter()
            .find(|c| c.key == "status")
            .unwrap()
            .needs_custom_cell
    );
    assert!(
        !cols
            .iter()
            .find(|c| c.key == "hostname")
            .unwrap()
            .needs_custom_cell
    );

    let filter_keys: Vec<_> = schema.filter_fields().into_iter().map(|f| f.key).collect();
    assert_eq!(filter_keys, vec!["status", "region", "cpu", "last_seen"]);

    let detail = schema.detail_fields(&hosts[0]);
    let kernel_field = detail.iter().find(|f| f.key == "kernel").unwrap();
    assert_eq!(kernel_field.label, "Linux Kernel");
    assert_eq!(kernel_field.value.text, "6.8.12");
    let notes_field = detail.iter().find(|f| f.key == "notes").unwrap();
    assert_eq!(
        notes_field.value.full_single_line(),
        "primary pool line two"
    );

    state.filters.toggle_enum("region", "us-east-1");
    state.filters.toggle_enum("status", "online");
    let snap = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
    assert_eq!(snap.visible_ids, vec!["h-10"]);
    assert_eq!(snap.filtered_rows, 1);
    assert_eq!(snap.total_rows, 4);
    assert_eq!(snap.empty_kind, EmptyKind::NonEmpty);

    let ColumnFacet::Counts(status_counts) = snap.facets.get("status").unwrap() else {
        panic!("expected enum facet counts for status");
    };
    assert_eq!(status_counts.get("online"), Some(&1));
    assert_eq!(status_counts.get("degraded"), Some(&1));
    assert_eq!(status_counts.get("offline"), Some(&0));

    let ColumnFacet::Counts(region_counts) = snap.facets.get("region").unwrap() else {
        panic!("expected enum facet counts for region");
    };
    assert_eq!(region_counts.get("us-east-1"), Some(&1));
    assert_eq!(region_counts.get("eu-west-1"), Some(&1));
    assert_eq!(region_counts.get("ap-sg-1"), Some(&0));
}

#[test]
fn natural_sorting_ordered_columns_and_stable_id_selection() {
    let schema = hosts_schema();
    let hosts = sample_hosts();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };

    assert!(state.columns.move_by(&schema.descriptors(), "cpu", -2));
    let ordered_keys: Vec<_> = schema
        .ordered_columns(&state.columns)
        .into_iter()
        .map(|c| c.key)
        .collect();
    assert_eq!(ordered_keys[0], "hostname");
    assert_eq!(ordered_keys[1], "cpu");

    state.sorting.toggle("hostname", false);
    let snap = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
    assert_eq!(snap.visible_ids, vec!["h-2", "h-3", "h-4", "h-10"]);

    state.selection.toggle("h-2");
    state.selection.select_range(&snap.visible_ids, "h-4");
    assert_eq!(state.selection.len(), 3);

    state.sorting.toggle("cpu", false);
    let snap2 = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
    assert_eq!(snap2.visible_ids, vec!["h-3", "h-10", "h-2", "h-4"]);
    assert!(state.selection.is_selected("h-2"));
    assert!(state.selection.is_selected("h-3"));
    assert!(state.selection.is_selected("h-4"));
    assert!(!state.selection.is_selected("h-10"));
    assert_eq!(snap2.select_all_state, CheckState::Indeterminate);

    state.filters.set_search("nonexistent-host");
    let snap3 = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
    assert_eq!(snap3.empty_kind, EmptyKind::FilteredEmpty);
    assert!(snap3.visible_ids.is_empty());
}

#[test]
fn manual_server_mode_passes_page_through_without_reordering() {
    let schema = hosts_schema();
    let page = sample_hosts();
    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    state.sorting.toggle("hostname", false);

    let snap = evaluate(
        &schema,
        &page,
        &state,
        ProcessingMode::Manual {
            total_rows: 1_000_000,
            data_start: 240,
        },
    );
    assert_eq!(snap.visible_ids, vec!["h-10", "h-2", "h-3", "h-4"]);
    assert_eq!(snap.total_rows, 1_000_000);
    assert_eq!(snap.data_start, 240);
    assert!(snap.facets.is_empty());
}
