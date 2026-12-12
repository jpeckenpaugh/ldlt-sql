use ldlt_sql::{execute, execute_to_json, parse_command, Error, Value};

fn fixture_db() -> Vec<u8> {
    let path = format!("{}/tests/fixtures/happy_v0.db", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("fixture db should be readable")
}

#[test]
fn selects_all_users_as_deterministic_json() {
    let db = fixture_db();
    let mut out = [0u8; 16 * 1024];
    let n = execute_to_json(&db, "t=users,a=select", &mut out).expect("users query should succeed");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");

    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"users\",",
        "\"action\":\"select\",",
        "\"columns\":[\"id\",\"name\",\"role\"],",
        "\"rows\":[",
        "[1,\"Ada\",\"admin\"],",
        "[2,\"Ben\",\"editor\"],",
        "[3,\"Cia\",\"editor\"],",
        "[4,\"Dev\",\"viewer\"],",
        "[5,\"Eve\",\"viewer\"],",
        "[6,\"Fin\",\"viewer\"],",
        "[7,\"Gia\",\"admin\"],",
        "[8,\"Hal\",\"editor\"]",
        "],",
        "\"row_count\":8",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn selects_all_posts_as_deterministic_json() {
    let db = fixture_db();
    let mut out = [0u8; 16 * 1024];
    let n = execute_to_json(&db, "t=posts,a=select", &mut out).expect("posts query should succeed");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");

    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"posts\",",
        "\"action\":\"select\",",
        "\"columns\":[\"id\",\"user_id\",\"title\"],",
        "\"rows\":[",
        "[1,1,\"Welcome\"],",
        "[2,2,\"Second post\"],",
        "[3,1,\"SQLite notes\"],",
        "[4,3,\"Draft\"],",
        "[5,5,\"Hello world\"],",
        "[6,8,\"Status update\"],",
        "[7,4,\"Final post\"]",
        "],",
        "\"row_count\":7",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn result_structure_matches_rows_and_columns() {
    let db = fixture_db();
    let res = execute(&db, "t=users,a=select").expect("users query should succeed");
    assert_eq!(res.table_str(), "users");
    assert_eq!(res.action_str(), "select");
    assert_eq!(res.col_count, 3);
    assert_eq!(res.row_count, 8);
    assert_eq!(res.columns[0].as_str().unwrap(), "id");
    assert_eq!(res.columns[1].as_str().unwrap(), "name");
    assert_eq!(res.columns[2].as_str().unwrap(), "role");
    assert_eq!(res.rows[0].values[0], Value::Integer(1));
    assert_eq!(res.rows[0].values[1], Value::Text("Ada"));
    assert_eq!(res.rows[0].values[2], Value::Text("admin"));
    assert_eq!(res.rows[7].values[0], Value::Integer(8));
    assert_eq!(res.rows[7].values[1], Value::Text("Hal"));
    assert_eq!(res.rows[7].values[2], Value::Text("editor"));
}

#[test]
fn unknown_table_is_explicit_error() {
    let db = fixture_db();
    let err = execute(&db, "t=missing,a=select").unwrap_err();
    assert_eq!(err, Error::UnknownTable);
}

#[test]
fn unsupported_action_is_explicit_error() {
    let db = fixture_db();
    let err = execute(&db, "t=users,a=delete").unwrap_err();
    assert_eq!(err, Error::UnsupportedAction);
}

#[test]
fn malformed_command_is_explicit_error() {
    let err = parse_command("select * from users").unwrap_err();
    assert_eq!(err, Error::MalformedCommand);
}

#[test]
fn malformed_header_is_explicit_error() {
    let mut bad = fixture_db();
    bad[0] = b'X'; // break magic
    let err = execute(&bad, "t=users,a=select").unwrap_err();
    assert_eq!(err, Error::InvalidMagic);
}

#[test]
fn default_action_selects_users() {
    let db = fixture_db();
    let mut out = [0u8; 16 * 1024];
    let n = execute_to_json(&db, "t=users", &mut out).expect("default action should work");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");

    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"users\",",
        "\"action\":\"select\",",
        "\"columns\":[\"id\",\"name\",\"role\"],",
        "\"rows\":[",
        "[1,\"Ada\",\"admin\"],",
        "[2,\"Ben\",\"editor\"],",
        "[3,\"Cia\",\"editor\"],",
        "[4,\"Dev\",\"viewer\"],",
        "[5,\"Eve\",\"viewer\"],",
        "[6,\"Fin\",\"viewer\"],",
        "[7,\"Gia\",\"admin\"],",
        "[8,\"Hal\",\"editor\"]",
        "],",
        "\"row_count\":8",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn joins_users_and_posts_with_prefixed_columns() {
    let db = fixture_db();
    let mut out = [0u8; 32 * 1024];
    let n = execute_to_json(&db, "t=users+posts", &mut out).expect("join should succeed");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");

    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"users+posts\",",
        "\"action\":\"select\",",
        "\"columns\":[\"users.id\",\"users.name\",\"users.role\",\"posts.id\",\"posts.user_id\",\"posts.title\"],",
        "\"rows\":[",
        "[1,\"Ada\",\"admin\",1,1,\"Welcome\"],",
        "[1,\"Ada\",\"admin\",3,1,\"SQLite notes\"],",
        "[2,\"Ben\",\"editor\",2,2,\"Second post\"],",
        "[3,\"Cia\",\"editor\",4,3,\"Draft\"],",
        "[4,\"Dev\",\"viewer\",7,4,\"Final post\"],",
        "[5,\"Eve\",\"viewer\",5,5,\"Hello world\"],",
        "[8,\"Hal\",\"editor\",6,8,\"Status update\"]",
        "],",
        "\"row_count\":7",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn join_with_fuzzy_name_filter_matches_case_insensitively() {
    let db = fixture_db();
    let mut out = [0u8; 32 * 1024];
    let n = execute_to_json(&db, "t=users+posts,f=users.name~~ada", &mut out)
        .expect("filtered join should succeed");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");

    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"users+posts\",",
        "\"action\":\"select\",",
        "\"columns\":[\"users.id\",\"users.name\",\"users.role\",\"posts.id\",\"posts.user_id\",\"posts.title\"],",
        "\"rows\":[",
        "[1,\"Ada\",\"admin\",1,1,\"Welcome\"],",
        "[1,\"Ada\",\"admin\",3,1,\"SQLite notes\"]",
        "],",
        "\"row_count\":2",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn fuzzy_filter_is_case_insensitive_substring() {
    let db = fixture_db();
    // "E" matches Ben, Dev, Eve (names containing 'e'/'E' case-insensitively)
    let res = execute(&db, "t=users,f=users.name~~E").expect("filter should work");
    assert_eq!(res.row_count, 3);
    assert_eq!(res.rows[0].values[1], Value::Text("Ben"));
    assert_eq!(res.rows[1].values[1], Value::Text("Dev"));
    assert_eq!(res.rows[2].values[1], Value::Text("Eve"));
}

#[test]
fn unknown_filter_column_is_explicit_error() {
    let db = fixture_db();
    let err = execute(&db, "t=users,f=users.nope~~ada").unwrap_err();
    assert_eq!(err, Error::UnknownColumn);
}

#[test]
fn unknown_filter_table_is_explicit_error() {
    let db = fixture_db();
    let err = execute(&db, "t=users,f=posts.name~~ada").unwrap_err();
    assert_eq!(err, Error::UnknownTable);
}

#[test]
fn malformed_filter_is_explicit_error() {
    let err = parse_command("t=users,f=badfilter").unwrap_err();
    assert_eq!(err, Error::MalformedFilter);
}

#[test]
fn join_with_explicit_action_works() {
    let db = fixture_db();
    let mut out = [0u8; 32 * 1024];
    let n = execute_to_json(&db, "t=users+posts,a=select", &mut out).expect("join should succeed");
    let json = std::str::from_utf8(&out[..n]).expect("json utf8");
    assert!(json.contains("\"row_count\":7"));
    assert!(json.contains("\"table\":\"users+posts\""));
}

#[test]
fn fuzzy_filter_on_non_text_column_matches_nothing() {
    let db = fixture_db();
    // users.id is INTEGER, not TEXT => no match for string operators (documented behavior)
    let res = execute(&db, "t=users,f=users.id~~1").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn fuzzy_filter_no_match_returns_empty_rows() {
    let db = fixture_db();
    let res = execute(&db, "t=users+posts,f=users.name~~john").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn exact_string_match_is_case_sensitive_and_whole_value() {
    let db = fixture_db();
    // exact, case sensitive
    let res = execute(&db, "t=users,f=users.name~Ada").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[1], Value::Text("Ada"));

    // case mismatch => no match
    let res = execute(&db, "t=users,f=users.name~ada").expect("query should run");
    assert_eq!(res.row_count, 0);

    // substring is NOT enough for exact match
    let res = execute(&db, "t=users,f=users.name~Ad").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn fuzzy_string_match_is_case_insensitive_substring() {
    let db = fixture_db();
    // case-insensitive substring (old ~ behavior, now ~~)
    let res = execute(&db, "t=users,f=users.name~~ad").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[1], Value::Text("Ada"));

    let res = execute(&db, "t=users,f=users.name~~DA").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[1], Value::Text("Ada"));
}

#[test]
fn eq_operator_matches_integer_and_text() {
    let db = fixture_db();
    let res = execute(&db, "t=users,f=users.id==1").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[0], Value::Integer(1));

    let res = execute(&db, "t=users,f=users.name==Ada").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[1], Value::Text("Ada"));

    // no match
    let res = execute(&db, "t=users,f=users.id==999").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn neq_operator_filters_out_equal_values() {
    let db = fixture_db();
    let res = execute(&db, "t=users,f=users.role<>admin").expect("query should run");
    assert_eq!(res.row_count, 6);
    for row in res.rows.iter().take(res.row_count) {
        assert_ne!(row.values[2], Value::Text("admin"));
    }

    let res = execute(&db, "t=users,f=users.id<>1").expect("query should run");
    assert_eq!(res.row_count, 7);
    assert_eq!(res.rows[0].values[0], Value::Integer(2));
}

#[test]
fn lt_and_gt_compare_numbers() {
    let db = fixture_db();
    let res = execute(&db, "t=users,f=users.id<3").expect("query should run");
    assert_eq!(res.row_count, 2);
    assert_eq!(res.rows[0].values[0], Value::Integer(1));
    assert_eq!(res.rows[1].values[0], Value::Integer(2));

    let res = execute(&db, "t=users,f=users.id>7").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[0], Value::Integer(8));
}

#[test]
fn comparison_operators_work_on_joined_rows() {
    let db = fixture_db();
    // posts.user_id == 1 => Ada's two posts
    let res = execute(&db, "t=users+posts,f=posts.user_id==1").expect("query should run");
    assert_eq!(res.row_count, 2);
    assert_eq!(res.rows[0].values[3], Value::Integer(1)); // posts.id
    assert_eq!(res.rows[1].values[3], Value::Integer(3));

    // greater than on joined integer column
    let res = execute(&db, "t=users+posts,f=posts.id>6").expect("query should run");
    assert_eq!(res.row_count, 1);
    assert_eq!(res.rows[0].values[5], Value::Text("Final post"));
}

#[test]
fn null_equality_semantics_are_explicit() {
    let db = fixture_db();
    // no NULLs in fixture; comparing a non-null value to NULL
    let res = execute(&db, "t=users,f=users.name==NULL").expect("query should run");
    assert_eq!(res.row_count, 0);

    // non-null <> NULL is true for all rows
    let res = execute(&db, "t=users,f=users.name<>NULL").expect("query should run");
    assert_eq!(res.row_count, 8);
}

#[test]
fn ordering_on_null_or_incompatible_types_is_false() {
    let db = fixture_db();
    // NULL ordering comparisons return false
    let res = execute(&db, "t=users,f=users.name<NULL").expect("query should run");
    assert_eq!(res.row_count, 0);
    let res = execute(&db, "t=users,f=users.name>NULL").expect("query should run");
    assert_eq!(res.row_count, 0);

    // incompatible types (text column vs integer literal) => no match for ordering
    let res = execute(&db, "t=users,f=users.name<1").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn exact_string_match_on_non_text_is_false() {
    let db = fixture_db();
    let res = execute(&db, "t=users,f=users.id~1").expect("query should run");
    assert_eq!(res.row_count, 0);
}

#[test]
fn schema_lists_tables() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];
    let n = execute_to_json(&db, "a=schema", &mut out).expect("schema should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"schema\""));
    assert!(json.contains("[\"users\",\"table\",2,3,true]"));
    assert!(json.contains("[\"posts\",\"table\",3,3,true]"));
    assert!(json.contains("\"row_count\":2"));
}

#[test]
fn describe_table_columns() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];
    let n = execute_to_json(&db, "t=users,a=describe", &mut out).expect("describe should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"describe\""));
    assert!(json.contains("[0,\"id\",\"INTEGER\",false,true,true]"));
    assert!(json.contains("[1,\"name\",\"TEXT\",false,false,false]"));
    assert!(json.contains("[2,\"role\",\"TEXT\",false,false,false]"));
    assert!(json.contains("\"row_count\":3"));
}

#[test]
fn rels_reports_explicit_fks() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];
    let n = execute_to_json(&db, "t=users,a=rels", &mut out).expect("rels should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    // fixture has no explicit FK constraints
    assert!(json.contains("\"action\":\"rels\""));
    assert!(json.contains("\"row_count\":0"));
}

#[test]
fn select_supports_limit_and_offset() {
    let db = fixture_db();
    let mut out = [0u8; 16 * 1024];
    let n = execute_to_json(&db, "t=users,n=2,o=1", &mut out).expect("paged select should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    let expected = concat!(
        "{",
        "\"ok\":true,",
        "\"table\":\"users\",",
        "\"action\":\"select\",",
        "\"columns\":[\"id\",\"name\",\"role\"],",
        "\"rows\":[",
        "[2,\"Ben\",\"editor\"],",
        "[3,\"Cia\",\"editor\"]",
        "],",
        "\"row_count\":2",
        "}"
    );
    assert_eq!(json, expected);
}

#[test]
fn grail_smoke_when_available() {
    let path = std::env::var("GRAIL_DB")
        .unwrap_or_else(|_| "/Users/jarad/git/tmp1/grail-livive-net/build/grail.db".to_string());
    let path = path.as_str();
    let db = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return, // not accessible in this environment
    };
    let mut out = [0u8; 256 * 1024];

    let n = execute_to_json(&db, "a=schema", &mut out).expect("grail schema");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"repo\""));
    assert!(json.contains("\"commit_event\""));

    let n = execute_to_json(&db, "t=repo,a=describe", &mut out).expect("grail describe repo");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"describe\""));
    assert!(json.contains("\"name\""));

    let n = execute_to_json(&db, "t=repo,a=select,n=3", &mut out).expect("grail select");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"row_count\":3"));

    let n = execute_to_json(&db, "t=repo,a=rels", &mut out).expect("grail rels");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"commit_event\""));
    assert!(json.contains("\"repo_id\""));

    let n = execute_to_json(&db, "t=repo+commit_event,n=2", &mut out).expect("grail join");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"row_count\":2"));
    assert!(json.contains("\"repo.id\""));
    assert!(json.contains("\"commit_event.repo_id\""));
}

#[test]
fn manual_emits_db_abi() {
    let db = fixture_db();
    let mut out = [0u8; 128 * 1024];
    let n = execute_to_json(&db, "a=manual", &mut out).expect("manual should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"manual\""));
    assert!(json.contains("\"engine\""));
    assert!(json.contains("\"capabilities\""));
    assert!(json.contains("\"tables\""));
    assert!(json.contains("\"users\""));
    assert!(json.contains("\"posts\""));
    assert!(json.contains("\"filter_ops\""));
    assert!(json.contains("\"str_fuzzy\""));
}

#[test]
fn check_validates_and_plans_without_scan() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];
    let n = execute_to_json(&db, "t=users+posts,f=users.name~~ad,a=check", &mut out)
        .expect("check should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"check\""));
    assert!(json.contains("\"valid\":true"));
    assert!(json.contains("\"phases\":[\"parse\",\"validate\"]"));
    assert!(json.contains("\"left\":\"users\""));
    assert!(json.contains("\"right\":\"posts\""));
    assert!(json.contains("\"left_col\":\"id\""));
    assert!(json.contains("\"right_col\":\"user_id\""));
    assert!(json.contains("\"op\":\"~~\""));
}

#[test]
fn check_rejects_unknown_column() {
    let db = fixture_db();
    let err = execute(&db, "t=users,f=users.nope==1,a=check").unwrap_err();
    assert_eq!(err, Error::UnknownColumn);
}

#[test]
fn grail_manual_and_check_smoke_when_available() {
    let path = "/Users/jarad/git/tmp1/grail-livive-net/build/grail.db";
    let db = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return,
    };
    let mut out = [0u8; 512 * 1024];

    let n = execute_to_json(&db, "a=manual", &mut out).expect("grail manual");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"repo\""));
    assert!(json.contains("\"commit_event\""));
    assert!(json.contains("\"foreign_keys\""));

    let n = execute_to_json(&db, "t=repo+commit_event,n=2,a=check", &mut out).expect("grail check");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"valid\":true"));
    assert!(json.contains("\"explicit_fk\""));
    assert!(json.contains("\"left_col\":\"id\""));
    assert!(json.contains("\"right_col\":\"repo_id\""));
}

#[test]
fn engine_hello_self_manual() {
    let db = fixture_db();
    let mut out = [0u8; 128 * 1024];
    let n = execute_to_json(&db, "a=hello", &mut out).expect("hello should work");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"hello\""));
    assert!(json.contains("\"identity\""));
    assert!(json.contains("\"protocol\""));
    assert!(json.contains("\"command_form\""));
    assert!(json.contains("\"phases\":[\"parse\",\"validate\",\"execute\"]"));
    assert!(json.contains("\"examples\""));
    assert!(json.contains("a=manual"));
}

#[test]
fn empty_command_returns_engine_manual_bootstrap() {
    let db = fixture_db();
    let mut out = [0u8; 128 * 1024];
    let n = execute_to_json(&db, "", &mut out).expect("empty should bootstrap");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"hello\""));
    assert!(json.contains("\"ldlt-sql\""));

    let n = execute_to_json(&db, "help", &mut out).expect("help should bootstrap");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"hello\""));
}

#[test]
fn unknown_command_is_parse_error_with_hint_in_cli() {
    // lib returns parse error; CLI/shell adds hint. Here we verify it is a clear parse error.
    let db = fixture_db();
    let err = execute(&db, "bogus").unwrap_err();
    assert_eq!(err, Error::MalformedCommand);
    assert_eq!(err.phase(), "parse");
}

#[test]
fn action_prefix_resolves_unique_and_rejects_ambiguous() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];

    // a=se -> select (unique)
    let n = execute_to_json(&db, "t=users,a=se", &mut out).expect("a=se should resolve");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"select\""));
    assert!(json.contains("\"row_count\":8"));

    // a=sc -> schema (unique)
    let n = execute_to_json(&db, "a=sc", &mut out).expect("a=sc should resolve");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"action\":\"schema\""));

    // a=s -> ambiguous (select/schema)
    let n = execute_to_json(&db, "t=users,a=s", &mut out).expect("should return ambiguity json");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"ok\":false"));
    assert!(json.contains("input coercion ambiguity"));
    assert!(json.contains("\"kind\":\"action\""));
    assert!(json.contains("\"select\""));
    assert!(json.contains("\"schema\""));
}

#[test]
fn table_and_join_prefixes_resolve() {
    let db = fixture_db();
    let mut out = [0u8; 64 * 1024];

    // t=u -> users
    let n = execute_to_json(&db, "t=u,a=se", &mut out).expect("t=u should resolve");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"table\":\"users\""));

    // t=u+p -> users+posts
    let n = execute_to_json(&db, "t=u+p", &mut out).expect("join prefix should resolve");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"table\":\"users+posts\""));
    assert!(json.contains("\"row_count\":7"));

    // filter table+column prefix
    let n =
        execute_to_json(&db, "t=u+p,f=u.na~~ad", &mut out).expect("filter prefix should resolve");
    let json = std::str::from_utf8(&out[..n]).unwrap();
    assert!(json.contains("\"row_count\":2"));
}
