use ldlt_sql::{
    agent_execute, agent_tool::MAX_JOIN_HOPS, inspect_for_agent, tool_manifest_json, AgentBudget,
    MAX_BTREE_DEPTH, MAX_CELL_PAYLOAD, MAX_COLUMNS, MAX_JSON_OUT, MAX_NAME_LEN, MAX_ROWS,
    MAX_SQL_LEN, MAX_TABLES, MAX_TEXT_LEN,
};

fn grail_db() -> Vec<u8> {
    let path = format!("{}/tests/fixtures/grail.db", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("grail fixture db should be readable")
}

#[test]
fn discovery_turn_emits_valid_tool_manifest() {
    let mut out = [0u8; 8192];
    let n = tool_manifest_json(&mut out).expect("tool_manifest_json should succeed");
    let json = core::str::from_utf8(&out[..n]).expect("valid utf-8");

    assert!(json.starts_with('{') && json.ends_with('}'));
    assert!(json.contains("\"name\":\"ldlt_sql_query\""));
    assert!(json.contains("\"read_only\":true"));
    assert!(json.contains("\"max_tables\":16"));
    assert!(json.contains("\"max_columns\":24"));
    assert!(json.contains("\"max_rows\":16"));
    assert!(json.contains("\"max_json_bytes\":262144"));
    assert!(json.contains("\"max_join_hops\":1"));
    assert!(json.contains("\"required\":[\"command\"]"));
}

#[test]
fn grounding_turn_discovers_grail_schema_and_foreign_keys() {
    let db = grail_db();
    let mut out = [0u8; MAX_JSON_OUT];
    let n = inspect_for_agent(&db, &mut out).expect("inspect_for_agent should succeed");
    let json = core::str::from_utf8(&out[..n]).expect("valid utf-8");

    assert!(json.contains("\"ok\":true"));
    assert!(json.contains("\"read_only\":true"));
    assert!(json.contains("\"name\":\"repo\""));
    assert!(json.contains("\"name\":\"anchor\""));
    assert!(json.contains("\"name\":\"commit_event\""));
    assert!(json.contains(
        "{\"from_table\":\"commit_event\",\"from_col\":\"repo_id\",\"to_table\":\"repo\",\"to_col\":\"id\"}"
    ));
    assert!(json.contains(
        "{\"from_table\":\"anchor\",\"from_col\":\"repo_id\",\"to_table\":\"repo\",\"to_col\":\"id\"}"
    ));
}

#[test]
fn self_correction_turn_rejects_unsafe_queries_then_executes_bounded_fk_join() {
    let db = grail_db();
    let mut out = [0u8; MAX_JSON_OUT];
    let budget = AgentBudget {
        max_rows: 5,
        max_bytes: 32 * 1024,
    };

    // 1. Write attempt (raw SQL) -> ERR_WRITE_FORBIDDEN
    let n = agent_execute(&db, "DELETE FROM repo", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"ok\":false"));
    assert!(json.contains("\"code\":\"ERR_WRITE_FORBIDDEN\""));
    assert!(json.contains("\"hint\":"));

    // 2. Write attempt (action verb) -> ERR_WRITE_FORBIDDEN
    let n = agent_execute(&db, "t=repo,a=drop", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"code\":\"ERR_WRITE_FORBIDDEN\""));

    // 3. Unknown table -> ERR_UNKNOWN_TABLE
    let n = agent_execute(&db, "t=nonexistent_table,n=2", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"code\":\"ERR_UNKNOWN_TABLE\""));

    // 4. Oversized row request -> ERR_ROW_CAP_EXCEEDED
    let n = agent_execute(&db, "t=repo,n=10", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"code\":\"ERR_ROW_CAP_EXCEEDED\""));

    // 5. Multi-hop join -> ERR_UNBOUNDED_JOIN
    let n = agent_execute(&db, "t=repo+anchor+anchor_language,n=2", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"code\":\"ERR_UNBOUNDED_JOIN\""));

    // 6. Ambiguous FK join (edge has two FKs to repo) -> ERR_UNBOUNDED_JOIN
    let n = agent_execute(&db, "t=repo+edge,n=1", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"code\":\"ERR_UNBOUNDED_JOIN\""));

    // 7. Dry-run validate corrected FK join (a=check)
    let n = agent_execute(&db, "t=repo+anchor,a=check,n=3", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"ok\":true"));

    // 8. Execute corrected bounded FK join
    let n = agent_execute(&db, "t=repo+anchor,n=3", budget, &mut out).unwrap();
    let json = core::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"ok\":true"));
    assert!(json.contains("\"table\":\"repo+anchor\""));
    assert!(json.contains("\"row_count\":3"));
    assert!(n <= budget.max_bytes);
}

#[test]
fn determinism_and_byte_budget_enforcement() {
    let db = grail_db();
    let budget = AgentBudget {
        max_rows: 3,
        max_bytes: 8192,
    };

    let mut out1 = [0u8; MAX_JSON_OUT];
    let mut out2 = [0u8; MAX_JSON_OUT];
    let n1 = agent_execute(&db, "t=repo+commit_event,n=3", budget, &mut out1).unwrap();
    let n2 = agent_execute(&db, "t=repo+commit_event,n=3", budget, &mut out2).unwrap();

    assert_eq!(n1, n2);
    assert_eq!(&out1[..n1], &out2[..n2]);
    assert!(n1 <= budget.max_bytes);

    // Tight byte budget that cannot fit the full query result returns structured error
    let tight = AgentBudget {
        max_rows: 3,
        max_bytes: 256,
    };
    let n_err = agent_execute(&db, "t=repo+commit_event,n=3", tight, &mut out1).unwrap();
    let json = core::str::from_utf8(&out1[..n_err]).unwrap();
    assert!(n_err <= tight.max_bytes);
    assert!(json.contains("\"ok\":false"));
    assert!(json.contains("\"code\":\"ERR_OUTPUT_BUDGET_EXCEEDED\""));
}

#[test]
fn bounds_toml_matches_engine_constants() {
    let path = format!("{}/config/bounds.toml", env!("CARGO_MANIFEST_DIR"));
    let toml = std::fs::read_to_string(&path).expect("config/bounds.toml should be readable");

    let expected = [
        ("read_only", "true".to_string()),
        ("no_std", "true".to_string()),
        ("forbid_unsafe", "true".to_string()),
        ("max_join_hops", MAX_JOIN_HOPS.to_string()),
        ("max_tables", MAX_TABLES.to_string()),
        ("max_columns", MAX_COLUMNS.to_string()),
        ("max_rows", MAX_ROWS.to_string()),
        ("max_name_bytes", MAX_NAME_LEN.to_string()),
        ("max_text_bytes", MAX_TEXT_LEN.to_string()),
        ("max_sql_bytes", MAX_SQL_LEN.to_string()),
        ("max_cell_payload_bytes", MAX_CELL_PAYLOAD.to_string()),
        ("max_btree_depth", MAX_BTREE_DEPTH.to_string()),
        ("max_json_bytes", MAX_JSON_OUT.to_string()),
    ];

    for (key, val) in expected {
        let needle = format!("{key} = {val}");
        assert!(
            toml.lines().any(|line| line.trim() == needle),
            "config/bounds.toml missing exact entry `{needle}`"
        );
    }
}
