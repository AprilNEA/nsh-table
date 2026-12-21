//! Runnable walkthrough of `nsh-table-core` demonstrating one `TableSchema`
//! driving columns, filter descriptors, cross-filtered facets, natural sorting,
//! domain-ID selection, and detail-sheet projection.

use nsh_table_core::{
    CellContent, ColumnFacet, FilterOption, ProcessingMode, StatusTone, TableSchema, TableState,
    col, evaluate,
};

struct Host {
    id: &'static str,
    hostname: &'static str,
    region: &'static str,
    status: &'static str,
    cpu_pct: Option<f64>,
    kernel: &'static str,
}

fn main() {
    let schema = TableSchema::builder(|h: &Host| h.id.to_owned())
        .column(
            col::mono("hostname", "Host", |h: &Host| h.hostname.to_owned())
                .pin_left()
                .width(180.0),
        )
        .column(
            col::enum_badge(
                "status",
                "Status",
                vec![
                    FilterOption::new("online", "Online"),
                    FilterOption::new("degraded", "Degraded"),
                    FilterOption::new("offline", "Offline"),
                ],
                |h: &Host| h.status.to_owned(),
                |s| match s {
                    "online" => StatusTone::Success,
                    "degraded" => StatusTone::Warning,
                    _ => StatusTone::Danger,
                },
            )
            .width(130.0),
        )
        .column(
            col::text("region", "Region", |h: &Host| h.region.to_owned())
                .filter_enum(
                    vec![
                        FilterOption::same("us-east-1"),
                        FilterOption::same("eu-west-1"),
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
            col::mono("kernel", "Kernel", |h: &Host| h.kernel.to_owned())
                .hidden()
                .detail_label("Linux Kernel"),
        )
        .column(col::custom(
            "summary",
            "Summary",
            "host-summary",
            |h: &Host| CellContent::text(format!("{} ({})", h.hostname, h.region)),
        ))
        .build();

    let hosts = vec![
        Host {
            id: "h-10",
            hostname: "worker-10",
            region: "us-east-1",
            status: "online",
            cpu_pct: Some(24.5),
            kernel: "6.8.12",
        },
        Host {
            id: "h-2",
            hostname: "worker-2",
            region: "us-east-1",
            status: "degraded",
            cpu_pct: Some(88.0),
            kernel: "6.8.12",
        },
        Host {
            id: "h-3",
            hostname: "worker-3",
            region: "eu-west-1",
            status: "online",
            cpu_pct: Some(15.0),
            kernel: "6.8.11",
        },
    ];

    let mut state = TableState {
        columns: schema.default_preferences(),
        ..TableState::default()
    };
    state.sorting.toggle("hostname", false);
    state.filters.toggle_enum("region", "us-east-1");

    let snap = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
    println!(
        "Matched {}/{} rows (filter fields: {})",
        snap.filtered_rows,
        snap.total_rows,
        schema.filter_fields().len()
    );
    for &idx in &snap.visible_indices {
        let host = &hosts[idx];
        println!("  - {} [{}] {:?}", host.hostname, host.status, host.cpu_pct);
    }
    if let Some(ColumnFacet::Counts(counts)) = snap.facets.get("status") {
        println!("Cross-filtered status facets: {counts:?}");
    }
    if let Some(&first) = snap.visible_indices.first() {
        println!("Detail sheet for {}:", hosts[first].hostname);
        for field in schema.detail_fields(&hosts[first]) {
            println!("  {}: {}", field.label, field.value.full_single_line());
        }
    }
}
