//! Fleet column migration, locale-independent preferences, and legacy state compatibility.

use nsh_table_core::{CellContent, SavedView, StatusTone, TableSchema, TableState, col};

#[derive(Default)]
struct Host {
    id: String,
    agent_status: String,
    agent_version: String,
    mdm_status: String,
}

// Mirror the Fleet Hosts column layout, using the new agent_version persistence key.
fn fleet_schema(chinese: bool, with_version: bool) -> TableSchema<Host> {
    let mut builder = TableSchema::builder(|host: &Host| host.id.clone());
    for (key, english, chinese_title, width, hidden) in [
        ("host", "Host", "主机", 148.0, false),
        ("nodeName", "Node name", "节点名称", 160.0, true),
        ("kind", "Binding", "绑定", 112.0, false),
        (
            "agent",
            "Agent status",
            "Agent 状态",
            if chinese { 112.0 } else { 192.0 },
            false,
        ),
        ("agent_version", "Agent version", "Agent 版本", 152.0, true),
        (
            "mdm",
            "MDM status",
            "MDM 状态",
            if chinese { 104.0 } else { 132.0 },
            false,
        ),
        ("mdmGeneration", "MDM generation", "MDM 代次", 168.0, true),
        ("hardware", "Hardware", "硬件", 120.0, false),
        ("os", "OS", "操作系统", 108.0, false),
        ("osVersion", "OS version", "系统版本", 144.0, true),
        ("buildVersion", "Build version", "构建版本", 144.0, true),
        ("architecture", "Architecture", "架构", 144.0, true),
        (
            "lastActivity",
            "Last activity",
            "最近活动",
            if chinese { 224.0 } else { 248.0 },
            false,
        ),
    ] {
        if key == "agent_version" && !with_version {
            continue;
        }
        let title = if chinese { chinese_title } else { english };
        let column = match key {
            "agent" => col::status(key, title, |host: &Host| {
                CellContent::badge(&host.agent_status, StatusTone::Success)
            }),
            "mdm" => col::status(key, title, |host: &Host| {
                CellContent::badge(&host.mdm_status, StatusTone::Success)
            }),
            "agent_version" => col::mono(key, title, |host: &Host| host.agent_version.clone()),
            _ => col::mono(key, title, |host: &Host| host.id.clone()),
        };
        // Fleet leaves the node name width unspecified.
        let column = if key == "nodeName" {
            column
        } else {
            column.width(width)
        };
        builder = builder.column(if hidden { column.hidden() } else { column });
    }
    builder.build()
}

fn legacy_view() -> SavedView {
    let old = fleet_schema(false, false);
    let mut state = TableState {
        columns: old.default_preferences(),
        ..TableState::default()
    };
    state.columns.order = [
        "nodeName",
        "removed",
        "agent",
        "host",
        "agent",
        "kind",
        "mdm",
        "mdmGeneration",
        "hardware",
        "os",
        "osVersion",
        "buildVersion",
        "architecture",
        "lastActivity",
    ]
    .map(String::from)
    .to_vec();
    state.columns.set_visible("nodeName", true);
    state.columns.set_visible("agent", false);
    state.columns.set_visible("mdm", false);
    state.columns.visibility.insert("removed".into(), true);
    // Persisted data can bypass set_width's validation.
    state.columns.widths = [
        ("host".into(), 215.0),
        ("agent".into(), 233.0),
        ("nodeName".into(), 181.0),
        ("removed".into(), 88.0),
        ("mdm".into(), 0.0),
        ("hardware".into(), -1.0),
        ("os".into(), f32::NAN),
        ("lastActivity".into(), f32::INFINITY),
    ]
    .into();
    SavedView::from_state(&state)
}

#[test]
fn split_agent_column_restores_legacy_layout_without_losing_preferences() {
    let schema = fleet_schema(false, true);
    let saved = legacy_view();
    let mut state = TableState::default();
    state.selection.toggle("off-page-host");
    let selection = state.selection.clone();
    let restored = saved.restore_into(&schema, &mut state);

    assert_eq!(state.selection, selection);
    assert_eq!(state.columns, restored.view.columns);
    assert_eq!(state.query(), saved.query);
    assert_eq!(
        state.columns.order,
        [
            "nodeName",
            "agent",
            "host",
            "kind",
            "mdm",
            "mdmGeneration",
            "hardware",
            "os",
            "osVersion",
            "buildVersion",
            "architecture",
            "lastActivity",
            "agent_version",
        ]
    );
    for (key, visible) in &saved.columns.visibility {
        if key != "removed" {
            assert_eq!(state.columns.visibility.get(key), Some(visible), "{key}");
        }
    }
    assert_eq!(state.columns.visibility.len(), 13);
    assert!(!state.columns.is_visible("agent_version"));
    assert!(!state.columns.visibility.contains_key("removed"));
    assert_eq!(
        state.columns.widths,
        [
            ("host".into(), 215.0),
            ("agent".into(), 233.0),
            ("nodeName".into(), 181.0)
        ]
        .into()
    );
    let columns = schema.resolved_columns(&state.columns);
    for key in ["mdm", "hardware", "os", "lastActivity", "agent_version"] {
        let column = columns.iter().find(|column| column.key == key).unwrap();
        assert_eq!(column.width, schema.column(key).unwrap().width, "{key}");
    }
    let host = Host {
        agent_status: "Connected".into(),
        agent_version: "0.1.0".into(),
        ..Host::default()
    };
    assert_eq!(
        schema.column("agent").unwrap().cell_of(&host).text,
        "Connected"
    );
    assert_eq!(
        schema.column("agent_version").unwrap().cell_of(&host).text,
        "0.1.0"
    );
    assert!(!restored.issues.is_empty());
    assert!(restored.view.restore(&schema).issues.is_empty());
    // Restoration leaves the caller's old record available for diagnostics.
    assert_eq!(saved.columns.order.len(), 14);
    assert!(saved.columns.widths["os"].is_nan());
}

#[test]
fn locale_switch_keeps_layout_and_reset_uses_current_thirteen_column_defaults() {
    let english = fleet_schema(false, true);
    let chinese = fleet_schema(true, true);
    assert_ne!(
        english.column("agent").unwrap().title,
        chinese.column("agent").unwrap().title
    );
    assert_ne!(
        english.column("agent").unwrap().width,
        chinese.column("agent").unwrap().width
    );
    assert_eq!(english.default_preferences(), chinese.default_preferences());

    let mut state = TableState::default();
    legacy_view().restore_into(&english, &mut state);
    let before = state.clone();
    let saved = SavedView::from_state(&state);
    for schema in [&chinese, &english] {
        assert!(saved.restore_into(schema, &mut state).issues.is_empty());
        assert_eq!(state, before);
    }

    assert!(state.columns.set_visible("agent_version", true));
    assert!(state.columns.is_customized(&chinese.descriptors()));
    state.columns.reset(&chinese.descriptors());
    assert_eq!(state.columns, chinese.default_preferences());
    assert_eq!(state.columns.order.len(), 13);
    assert_eq!(
        state.columns.visible_order(),
        [
            "host",
            "kind",
            "agent",
            "mdm",
            "hardware",
            "os",
            "lastActivity"
        ]
    );
    assert_eq!(state.columns.visible_count(), 7);
    assert!(!state.columns.is_visible("agent_version"));
    assert!(state.columns.widths.is_empty());
    assert!(!state.columns.is_customized(&english.descriptors()));
}

#[cfg(feature = "serde")]
#[test]
fn legacy_010_table_state_roundtrips_and_extracts_a_selection_free_view() {
    // The 0.1.0 wire format has five top-level fields, not a nested query.
    const LEGACY: &str = r#"{
        "columns": {
            "order": ["agent", "host", "nodeName"],
            "visibility": {"agent": false, "host": true, "nodeName": true},
            "widths": {"host": 215.0}
        },
        "sorting": {"entries": [{"key": "agent", "direction": "Asc"}]},
        "filters": {"search": "worker", "columns": {}},
        "selection": {"selected": ["legacy-off-page", "legacy-anchor"], "anchor": "legacy-anchor"},
        "pagination": {"page_index": 2, "page_size": 25}
    }"#;
    let state: TableState = serde_json::from_str(LEGACY).unwrap();
    assert_eq!(state.selection.len(), 2);
    assert!(state.selection.is_selected("legacy-off-page"));
    let encoded = serde_json::to_value(&state).unwrap();
    let mut expected: serde_json::Value = serde_json::from_str(LEGACY).unwrap();
    // Selection IDs serialize in deterministic sorted order.
    expected["selection"]["selected"] = serde_json::json!(["legacy-anchor", "legacy-off-page"]);
    assert_eq!(encoded, expected);
    assert_eq!(
        serde_json::from_value::<TableState>(encoded).unwrap(),
        state
    );

    let view = SavedView::from_state(&state);
    assert_eq!(view.columns, state.columns);
    assert_eq!(view.query, state.query());
    let encoded_view = serde_json::to_value(&view).unwrap();
    assert_eq!(encoded_view.as_object().unwrap().len(), 2);
    assert!(encoded_view.get("selection").is_none());
    let text = serde_json::to_string(&view).unwrap();
    assert!(!text.contains("legacy-off-page"));
    assert!(!text.contains("legacy-anchor"));
    assert!(!text.contains("\"anchor\""));
    let decoded: SavedView = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded, view);
    let mut target = TableState::default();
    decoded.restore_into(&fleet_schema(false, true), &mut target);
    assert!(target.selection.is_empty());
    assert_eq!(target.query(), state.query());
    assert_eq!(target.columns.widths["host"], 215.0);
    assert!(!target.columns.is_visible("agent"));
    assert!(!target.columns.is_visible("agent_version"));
    assert_eq!(target.columns.order.len(), 13);
}
