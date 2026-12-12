use ldlt_sql::{execute_to_json, Error};

fn grail_db() -> Vec<u8> {
    let path = format!("{}/tests/fixtures/grail.db", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("grail fixture db should be readable")
}

fn run_json(cmd: &str) -> String {
    let db = grail_db();
    let mut out = [0u8; 256 * 1024];
    let n = execute_to_json(&db, cmd, &mut out).expect("command should succeed");
    std::str::from_utf8(&out[..n])
        .expect("json utf8")
        .to_string()
}

#[test]
fn grail_schema_lists_tables() {
    let got = run_json("a=schema");
    let expected = "{\"ok\":true,\"table\":\"_schema\",\"action\":\"schema\",\"columns\":[\"name\",\"type\",\"rootpage\",\"ncols\",\"sql_present\"],\"rows\":[[\"meta\",\"table\",2,2,true],[\"crawl_run\",\"table\",4,6,true],[\"repo\",\"table\",5,12,true],[\"commit_event\",\"table\",8,12,true],[\"burst\",\"table\",11,10,true],[\"anchor\",\"table\",13,11,true],[\"anchor_metric\",\"table\",16,20,true],[\"anchor_language\",\"table\",17,5,true],[\"crawl_item\",\"table\",21,8,true],[\"edge\",\"table\",23,10,true],[\"edge_span\",\"table\",27,12,true],[\"category\",\"table\",32,5,true],[\"tag\",\"table\",35,4,true],[\"repo_category\",\"table\",38,5,true],[\"repo_tag_span\",\"table\",42,9,true]],\"row_count\":15}";
    assert_eq!(got, expected);
}

#[test]
fn grail_category_select_all() {
    let got = run_json("t=category");
    let expected = "{\"ok\":true,\"table\":\"category\",\"action\":\"select\",\"columns\":[\"id\",\"slug\",\"label\",\"description\",\"sort_order\"],\"rows\":[[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1],[2,\"ai-ml\",\"AI & Machine Learning\",\"Models, training and inference pipelines, RAG, agents, RL environments, and MLOps.\",2],[3,\"dev-tools\",\"Developer Tools\",\"Developer utilities, parsers, data tooling, registries, crawlers, and workflow infrastructure.\",3],[4,\"language-learning\",\"Language & Learning\",\"Language tutors, conversation readers, translation assets, and vocabulary tools.\",4],[5,\"vision-kinematics\",\"Vision & Kinematics\",\"Computer vision, OCR, sign-language data, skeletal rigs, and robotics/kinematics.\",5],[6,\"web-apps\",\"Web Apps\",\"Focused internal, business, productivity, and prototype web applications.\",6],[7,\"education\",\"Education & Explainers\",\"Lessons, interactive teaching labs, technical publications, and long-form explainers.\",7],[8,\"infrastructure\",\"Infrastructure & Experiments\",\"Low-level runtimes, deterministic state machines, WASM/hypervisor work, emulators, and hardware simulations.\",8]],\"row_count\":8}";
    assert_eq!(got, expected);
}

#[test]
fn grail_meta_select_all() {
    let got = run_json("t=meta");
    let expected = "{\"ok\":true,\"table\":\"meta\",\"action\":\"select\",\"columns\":[\"key\",\"value\"],\"rows\":[[\"horizon_ts\",\"1796601599\"],[\"schema_version\",\"1\"],[\"tool_version\",\"0.4.0\"]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_first_page_n3() {
    let got = run_json("t=repo,n=3");
    let expected = "{\"ok\":true,\"table\":\"repo\",\"action\":\"select\",\"columns\":[\"id\",\"host\",\"owner\",\"name\",\"url\",\"clone_url\",\"is_fork\",\"fork_parent_url\",\"created_ts\",\"first_seen_ts\",\"archived\",\"deleted\"],\"rows\":[[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0],[2,\"github.com\",\"jpeckenpaugh\",\"gemini_bootstrap\",\"github.com/jpeckenpaugh/gemini_bootstrap\",\"https://github.com/jpeckenpaugh/gemini_bootstrap.git\",0,null,1759694191,1796626582,0,0],[3,\"github.com\",\"jpeckenpaugh\",\"seekdepth-game\",\"github.com/jpeckenpaugh/seekdepth-game\",\"https://github.com/jpeckenpaugh/seekdepth-game.git\",0,null,1766390171,1796626582,0,0]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_second_page_n3_o3() {
    let got = run_json("t=repo,n=3,o=3");
    let expected = "{\"ok\":true,\"table\":\"repo\",\"action\":\"select\",\"columns\":[\"id\",\"host\",\"owner\",\"name\",\"url\",\"clone_url\",\"is_fork\",\"fork_parent_url\",\"created_ts\",\"first_seen_ts\",\"archived\",\"deleted\"],\"rows\":[[4,\"github.com\",\"jpeckenpaugh\",\"ai_chat_distil_01\",\"github.com/jpeckenpaugh/ai_chat_distil_01\",\"https://github.com/jpeckenpaugh/ai_chat_distil_01.git\",0,null,1768019735,1796626583,0,0],[5,\"github.com\",\"jpeckenpaugh\",\"lokarta\",\"github.com/jpeckenpaugh/lokarta\",\"https://github.com/jpeckenpaugh/lokarta.git\",0,null,1769388008,1796626586,0,0],[6,\"github.com\",\"jpeckenpaugh\",\"jpeckenpaugh.github.io\",\"github.com/jpeckenpaugh/jpeckenpaugh.github.io\",\"https://github.com/jpeckenpaugh/jpeckenpaugh.github.io.git\",0,null,1769727529,1796626589,0,0]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_describe() {
    let got = run_json("t=repo,a=describe");
    let expected = "{\"ok\":true,\"table\":\"repo\",\"action\":\"describe\",\"columns\":[\"cid\",\"name\",\"type\",\"notnull\",\"pk\",\"rowid_alias\"],\"rows\":[[0,\"id\",\"INTEGER\",false,true,true],[1,\"host\",\"TEXT\",true,false,false],[2,\"owner\",\"TEXT\",true,false,false],[3,\"name\",\"TEXT\",true,false,false],[4,\"url\",\"TEXT\",true,false,false],[5,\"clone_url\",\"TEXT\",true,false,false],[6,\"is_fork\",\"INTEGER\",true,false,false],[7,\"fork_parent_url\",\"TEXT\",false,false,false],[8,\"created_ts\",\"INTEGER\",false,false,false],[9,\"first_seen_ts\",\"INTEGER\",true,false,false],[10,\"archived\",\"INTEGER\",true,false,false],[11,\"deleted\",\"INTEGER\",true,false,false]],\"row_count\":12}";
    assert_eq!(got, expected);
}

#[test]
fn grail_commit_event_rels() {
    let got = run_json("t=commit_event,a=rels");
    let expected = "{\"ok\":true,\"table\":\"commit_event\",\"action\":\"rels\",\"columns\":[\"from_table\",\"from_col\",\"to_table\",\"to_col\",\"source\"],\"rows\":[[\"commit_event\",\"repo_id\",\"repo\",\"id\",\"fk\"]],\"row_count\":1}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_commit_event_join_n3() {
    let got = run_json("t=repo+commit_event,n=3");
    let expected = "{\"ok\":true,\"table\":\"repo+commit_event\",\"action\":\"select\",\"columns\":[\"repo.id\",\"repo.host\",\"repo.owner\",\"repo.name\",\"repo.url\",\"repo.clone_url\",\"repo.is_fork\",\"repo.fork_parent_url\",\"repo.created_ts\",\"repo.first_seen_ts\",\"repo.archived\",\"repo.deleted\",\"commit_event.repo_id\",\"commit_event.sha\",\"commit_event.author_ts\",\"commit_event.committer_ts\",\"commit_event.parent_count\",\"commit_event.is_merge\",\"commit_event.is_bot\",\"commit_event.message\",\"commit_event.additions\",\"commit_event.deletions\",\"commit_event.files_changed\",\"commit_event.tree_sha\"],\"rows\":[[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,\"1998f50063aa685efe40007a82d1cf3b10270958\",1759125571,1759125571,0,0,0,\"Initial commit\",428,0,9,\"d0509bd06ffd5df0183a3610aa4feade2122f963\"],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,\"2dcad1a5d1bfb84c4e4d33fa23d48541f0e97e6f\",1759126368,1759126368,1,0,0,\"todo\",136,1,2,\"ca062c65662cb249ce66ce7a2bc42e5bb47d3faf\"],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,\"611d4610af4f07c381208435792155332916b9b4\",1759126651,1759126651,1,0,0,\"Set up bias module scaffolding\",62,7,7,\"a9a6ad5b9927fcd19182cf73c20ca6c7981f28e4\"]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_anchor_join_n3() {
    let got = run_json("t=repo+anchor,n=3");
    let expected = "{\"ok\":true,\"table\":\"repo+anchor\",\"action\":\"select\",\"columns\":[\"repo.id\",\"repo.host\",\"repo.owner\",\"repo.name\",\"repo.url\",\"repo.clone_url\",\"repo.is_fork\",\"repo.fork_parent_url\",\"repo.created_ts\",\"repo.first_seen_ts\",\"repo.archived\",\"repo.deleted\",\"anchor.id\",\"anchor.repo_id\",\"anchor.resolution_s\",\"anchor.burst_id\",\"anchor.sha\",\"anchor.tree_sha\",\"anchor.state_ts\",\"anchor.period_start_ts\",\"anchor.period_end_ts\",\"anchor.observed_at\",\"anchor.is_genesis\"],\"rows\":[[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,1,3600,1,\"f1c6ac492146fa15ea185a9d9c677323ba26ad22\",\"947372b4d10f5aa16adb8309d47cd0cb33519d73\",1759131919,1759125571,1759137912,1796626583,1],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,2,1,3600,7,\"32c04e11218f815115429b4e0fa6d0e7124eb008\",\"2b7d64cfeb76649cc2e0cac01553dc8ab225dc7c\",1759137912,1759137912,1759151279,1796626583,0],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,3,1,3600,8,\"5e00c15dd589a3ec1a61266beb348f719be87d12\",\"986dcafba9976c3e23f2763e45323c65eb0a4b30\",1759151279,1759151279,1792044279,1796626583,0]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_burst_join_n3() {
    let got = run_json("t=repo+burst,n=3");
    let expected = "{\"ok\":true,\"table\":\"repo+burst\",\"action\":\"select\",\"columns\":[\"repo.id\",\"repo.host\",\"repo.owner\",\"repo.name\",\"repo.url\",\"repo.clone_url\",\"repo.is_fork\",\"repo.fork_parent_url\",\"repo.created_ts\",\"repo.first_seen_ts\",\"repo.archived\",\"repo.deleted\",\"burst.id\",\"burst.repo_id\",\"burst.resolution_s\",\"burst.started_ts\",\"burst.ended_ts\",\"burst.commit_count\",\"burst.additions\",\"burst.deletions\",\"burst.first_sha\",\"burst.last_sha\"],\"rows\":[[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,1,3600,1759125571,1759131919,22,963,111,\"1998f50063aa685efe40007a82d1cf3b10270958\",\"f1c6ac492146fa15ea185a9d9c677323ba26ad22\"],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,2,1,86400,1759125571,1759151279,27,1516,141,\"1998f50063aa685efe40007a82d1cf3b10270958\",\"5e00c15dd589a3ec1a61266beb348f719be87d12\"],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,3,1,172800,1759125571,1759151279,27,1516,141,\"1998f50063aa685efe40007a82d1cf3b10270958\",\"5e00c15dd589a3ec1a61266beb348f719be87d12\"]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_category_repo_category_join_n5() {
    let got = run_json("t=category+repo_category,n=5");
    let expected = "{\"ok\":true,\"table\":\"category+repo_category\",\"action\":\"select\",\"columns\":[\"category.id\",\"category.slug\",\"category.label\",\"category.description\",\"category.sort_order\",\"repo_category.repo_id\",\"repo_category.category_id\",\"repo_category.is_primary\",\"repo_category.source\",\"repo_category.confidence\"],\"rows\":[[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1,9,1,1,\"manual\",1],[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1,41,1,1,\"manual\",1],[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1,62,1,0,\"manual\",1],[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1,42,1,1,\"manual\",1],[1,\"games\",\"Games\",\"Playable games, puzzles, game engines, and game-design sandboxes.\",1,71,1,1,\"manual\",1]],\"row_count\":5}";
    assert_eq!(got, expected);
}

#[test]
fn grail_tag_repo_tag_span_join_n3() {
    let got = run_json("t=tag+repo_tag_span,n=3");
    let expected = "{\"ok\":true,\"table\":\"tag+repo_tag_span\",\"action\":\"select\",\"columns\":[\"tag.id\",\"tag.slug\",\"tag.label\",\"tag.facet\",\"repo_tag_span.id\",\"repo_tag_span.repo_id\",\"repo_tag_span.tag_id\",\"repo_tag_span.first_seen_ts\",\"repo_tag_span.last_seen_ts\",\"repo_tag_span.occurrences\",\"repo_tag_span.is_open\",\"repo_tag_span.source\",\"repo_tag_span.confidence\"],\"rows\":[[1,\"article\",\"Article\",\"artifact\",1,9,1,1776497299,1792322262,2,1,\"rule\",1],[1,\"article\",\"Article\",\"artifact\",33,8,1,1772506247,1792323454,2,1,\"rule\",1],[1,\"article\",\"Article\",\"artifact\",39,70,1,1793590595,1793590595,1,1,\"rule\",1]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_anchor_anchor_language_join_n3() {
    let got = run_json("t=anchor+anchor_language,n=3");
    let expected = "{\"ok\":true,\"table\":\"anchor+anchor_language\",\"action\":\"select\",\"columns\":[\"anchor.id\",\"anchor.repo_id\",\"anchor.resolution_s\",\"anchor.burst_id\",\"anchor.sha\",\"anchor.tree_sha\",\"anchor.state_ts\",\"anchor.period_start_ts\",\"anchor.period_end_ts\",\"anchor.observed_at\",\"anchor.is_genesis\",\"anchor_language.anchor_id\",\"anchor_language.language\",\"anchor_language.files\",\"anchor_language.loc\",\"anchor_language.bytes\"],\"rows\":[[1,1,3600,1,\"f1c6ac492146fa15ea185a9d9c677323ba26ad22\",\"947372b4d10f5aa16adb8309d47cd0cb33519d73\",1759131919,1759125571,1759137912,1796626583,1,1,\"Python\",8,358,10875],[1,1,3600,1,\"f1c6ac492146fa15ea185a9d9c677323ba26ad22\",\"947372b4d10f5aa16adb8309d47cd0cb33519d73\",1759131919,1759125571,1759137912,1796626583,1,1,\"Markdown\",4,240,11286],[1,1,3600,1,\"f1c6ac492146fa15ea185a9d9c677323ba26ad22\",\"947372b4d10f5aa16adb8309d47cd0cb33519d73\",1759131919,1759125571,1759137912,1796626583,1,1,\"Other\",2,230,5794]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_repo_category_join_n3() {
    let got = run_json("t=repo+repo_category,n=3");
    let expected = "{\"ok\":true,\"table\":\"repo+repo_category\",\"action\":\"select\",\"columns\":[\"repo.id\",\"repo.host\",\"repo.owner\",\"repo.name\",\"repo.url\",\"repo.clone_url\",\"repo.is_fork\",\"repo.fork_parent_url\",\"repo.created_ts\",\"repo.first_seen_ts\",\"repo.archived\",\"repo.deleted\",\"repo_category.repo_id\",\"repo_category.category_id\",\"repo_category.is_primary\",\"repo_category.source\",\"repo_category.confidence\"],\"rows\":[[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,3,1,\"manual\",1],[1,\"github.com\",\"jpeckenpaugh\",\"nexttext\",\"github.com/jpeckenpaugh/nexttext\",\"https://github.com/jpeckenpaugh/nexttext.git\",0,null,1759125571,1796626582,0,0,1,2,0,\"manual\",1],[2,\"github.com\",\"jpeckenpaugh\",\"gemini_bootstrap\",\"github.com/jpeckenpaugh/gemini_bootstrap\",\"https://github.com/jpeckenpaugh/gemini_bootstrap.git\",0,null,1759694191,1796626582,0,0,2,3,1,\"manual\",1]],\"row_count\":3}";
    assert_eq!(got, expected);
}

#[test]
fn grail_repo_edge_join_is_ambiguous_or_unsupported() {
    // edge has multiple FKs to repo (src_repo_id, dst_repo_id) => ambiguous for engine.
    let db = grail_db();
    let mut out = [0u8; 256 * 1024];
    let err = execute_to_json(&db, "t=repo+edge,n=1", &mut out).unwrap_err();
    assert_eq!(err, Error::UnsupportedJoin);
}

#[test]
fn grail_anchor_anchor_metric_join_exceeds_column_cap() {
    // anchor (11 cols) + anchor_metric (20 cols) = 31 > MAX_COLUMNS (24).
    let db = grail_db();
    let mut out = [0u8; 256 * 1024];
    let err = execute_to_json(&db, "t=anchor+anchor_metric,n=1", &mut out).unwrap_err();
    assert_eq!(err, Error::TooManyColumns);
}

#[test]
fn grail_repo_filter_by_name() {
    let got = run_json("t=repo,f=repo.name==nexttext");
    assert!(got.contains("\"ok\":true"));
    assert!(got.contains("\"row_count\":1"));
    assert!(got.contains("\"nexttext\""));
}

#[test]
fn grail_category_filter_by_slug() {
    let got = run_json("t=category,f=category.slug==games");
    assert!(got.contains("\"ok\":true"));
    assert!(got.contains("\"row_count\":1"));
    assert!(got.contains("\"games\""));
}

#[test]
fn grail_edge_select_n2() {
    // Direct select (no join): edge has multiple FKs to repo, so repo+edge join is ambiguous.
    let got = run_json("t=edge,n=2");
    let expected = "{\"ok\":true,\"table\":\"edge\",\"action\":\"select\",\"columns\":[\"id\",\"src_repo_id\",\"src_anchor_id\",\"src_sha\",\"dst_repo_id\",\"dst_url\",\"edge_type\",\"evidence_path\",\"confidence\",\"observed_at\"],\"rows\":[[1,33,622,\"28923311a065142f32d3e5e45a962db6c84d6c63\",32,\"github.com/jpeckenpaugh/c3pa-sentence-label-parser\",\"submodule\",\".gitmodules\",1,1790043897],[2,33,623,\"2e243c1dba172687adc3a5258c2350f21cacad43\",32,\"github.com/jpeckenpaugh/c3pa-sentence-label-parser\",\"submodule\",\".gitmodules\",1,1792455899]],\"row_count\":2}";
    assert_eq!(got, expected);
}

#[test]
fn grail_edge_span_select_n2() {
    // Direct select (no join): edge_span also has multiple FKs to repo.
    let got = run_json("t=edge_span,n=2");
    let expected = "{\"ok\":true,\"table\":\"edge_span\",\"action\":\"select\",\"columns\":[\"id\",\"src_repo_id\",\"dst_repo_id\",\"dst_url\",\"edge_type\",\"evidence_path\",\"first_anchor_id\",\"last_anchor_id\",\"first_seen_ts\",\"last_seen_ts\",\"occurrences\",\"is_open\"],\"rows\":[[1,6,5,\"github.com/jpeckenpaugh/lokarta\",\"link\",\"docs/index.html\",173,173,1770123255,1770123255,1,0],[2,10,41,\"github.com/jpeckenpaugh/aom\",\"link\",\"next.md\",250,250,1796235989,1796235989,1,1]],\"row_count\":2}";
    assert_eq!(got, expected);
}
