# ldlt-sql

A deterministic, `#![no_std]`, zero-dependency **read-only SQLite 3 query sandbox for AI Agents and WebAssembly runtimes**.

`ldlt-sql` reads real SQLite 3 database files directly from a byte slice—header, `sqlite_schema`, table B-trees, and records—and executes a bounded command language with guaranteed read-only isolation, static memory/output bounds, and byte-for-byte reproducible JSON responses. It does not link SQLite, use third-party runtime crates, allocate in the core engine, or allow mutable database state.

## Architecture & Evidence Map

| File | Role |
|---|---|
| [src/agent_tool.rs](src/agent_tool.rs) | AI agent tool manifest (`tool_manifest_json`), schema/FK grounding snapshot (`inspect_for_agent`), and guarded two-phase execution (`agent_execute`) |
| [src/lib.rs](src/lib.rs) | `#![no_std]`, `#![forbid(unsafe_code)]` SQLite 3 B-tree/record reader, bounded command parser, validator, executor, and deterministic JSON renderer |
| [src/main.rs](src/main.rs) | Native CLI binary (`ldlt-sql`) |
| [tests/agent_tool_contract.rs](tests/agent_tool_contract.rs) | Multi-turn AI agent discovery, schema grounding, self-correction, byte-budget, and `config/bounds.toml` parity tests |
| [tests/grail.rs](tests/grail.rs) | Real-world multi-table GRAIL fixture parity tests (schema, filters, paging, generic FK joins, cap enforcement) |
| [config/bounds.toml](config/bounds.toml) | Canonical compile-time safety bounds manifest (verified by tests against `src/lib.rs`) |
| [Dockerfile](Dockerfile) | Reproducible offline container build (`cargo test --all-features --offline` + `wasm32-unknown-unknown`) |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | CI pipeline running `fmt`, `clippy`, unit/integration tests, WASM build, and `cargo package` verification |

## Why Bounded Execution Matters for AI Agents

Autonomous LLM agents querying databases via tool calls face three recurring failure modes that `ldlt-sql` eliminates structurally:

1. **Prompt-injected data mutation:** Because `ldlt-sql` is a read-only B-tree page reader with no write path, WAL, or transaction layer, `INSERT`/`UPDATE`/`DELETE`/`DROP`/`ALTER` attempts are structurally impossible and rejected deterministically with `ERR_WRITE_FORBIDDEN`.
2. **Context-window blowup & OOM:** Fixed compile-time bounds ([config/bounds.toml](config/bounds.toml)) cap tables (`16`), columns (`24`), rows per result (`16`), cell payloads (`8 KiB`), B-tree depth (`16`), and JSON output (`256 KiB`), plus per-call `AgentBudget { max_rows, max_bytes }`.
3. **Cartesian join denial-of-service:** Joins are intentionally restricted to a single hop (`max_join_hops = 1`) over a unique declared foreign key (`t=<left>+<right>`), preventing $O(N^k)$ cartesian blowups in autonomous agent loops while returning structured remediation hints (`ERR_UNBOUNDED_JOIN`) for self-correction.

## Install

```toml
[dependencies]
ldlt-sql = "0.1"
```

The library name is `ldlt_sql`. The core has zero external crate dependencies.

## Quick start

### AI Agent Tooling API (`#![no_std]`)

```rust
use ldlt_sql::{agent_execute, inspect_for_agent, tool_manifest_json, AgentBudget, MAX_JSON_OUT};

let db = std::fs::read("tests/fixtures/grail.db").unwrap();
let mut out = [0u8; MAX_JSON_OUT];

// 1. Emit OpenAI / MCP-compatible tool schema
let n = tool_manifest_json(&mut out).unwrap();
assert!(core::str::from_utf8(&out[..n]).unwrap().contains("\"ldlt_sql_query\""));

// 2. Ground the agent with tables, columns, foreign keys, and active bounds
let n = inspect_for_agent(&db, &mut out).unwrap();
assert!(core::str::from_utf8(&out[..n]).unwrap().contains("\"foreign_keys\""));

// 3. Execute untrusted agent tool calls with dry-run check and row/byte budgets
let budget = AgentBudget { max_rows: 5, max_bytes: 32 * 1024 };
let n = agent_execute(&db, "t=repo+anchor,n=3", budget, &mut out).unwrap();
assert!(core::str::from_utf8(&out[..n]).unwrap().contains("\"ok\":true"));
```

### Core Engine & CLI

```rust
use ldlt_sql::{execute_to_json, MAX_JSON_OUT};

let db = std::fs::read("tests/fixtures/happy_v0.db").unwrap();
let mut out = [0u8; MAX_JSON_OUT];

let n = execute_to_json(&db, "t=users,f=users.id<3,n=2", &mut out).unwrap();
let json = core::str::from_utf8(&out[..n]).unwrap();
assert!(json.contains("\"ok\":true"));
```

```sh
cargo run --quiet --bin ldlt-sql -- tests/fixtures/happy_v0.db "t=users,a=select"
```

The optional interactive shell is behind the `shell` feature:

```sh
cargo run --features shell --bin ldlt-sql-shell -- tests/fixtures/happy_v0.db
```

## Command surface

```text
t=<table>                          select all rows
t=<table>,a=select                 explicit select
t=<table>,a=describe               column descriptions
t=<table>,a=rels                   foreign-key relations
t=<left>+<right>                   bounded single-hop FK inner equi-join
f=<table>.<column><op><value>      ~  ~~  ==  <>  <  >
n=<limit>,o=<offset>               bounded paging
a=schema                           schema listing
a=check                            dry-run plan/validate without scanning
a=manual                           database-specific ABI
a=hello                            engine manual
```

## Properties

- `#![no_std]` core, `#![forbid(unsafe_code)]`, zero third-party runtime crates
- Fixed-capacity schema, row, payload, and output buffers (see [config/bounds.toml](config/bounds.toml))
- Explicit `parse → validate → execute` phases with structured error codes and remediation hints
- Deterministic, byte-for-byte reproducible JSON output
- Targets native Rust and `wasm32-unknown-unknown`

## Testing & Reproducibility

```sh
cargo test
cargo test --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --target wasm32-unknown-unknown
```

Offline container verification:

```sh
docker build -t ldlt-sql .
```

## Lineage

Extracted from `lodalite-sql-livive-net`, the LodaLite SQL appliance.

## License

MIT — see [LICENSE](LICENSE).
