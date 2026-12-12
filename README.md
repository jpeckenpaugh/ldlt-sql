# ldlt-sql

A deterministic, `no_std`, zero-dependency **read-only SQLite 3 query engine**.

It reads real SQLite database files directly — header, `sqlite_schema`, table
B-trees, and records — and answers a bounded command language as deterministic
JSON. It does not link SQLite, use a third-party parser, allocate for the core
engine, or maintain mutable database state.

## Install

```toml
[dependencies]
ldlt-sql = "0.1"
```

The library name is `ldlt_sql`. The core has no external crate dependencies.

## Quick start

```rust
use ldlt_sql::{execute_to_json, MAX_JSON_OUT};

let db = std::fs::read("tests/fixtures/happy_v0.db").unwrap();
let mut out = [0u8; MAX_JSON_OUT];

let n = execute_to_json(&db, "t=users,f=users.id<3,n=2", &mut out).unwrap();
let json = core::str::from_utf8(&out[..n]).unwrap();
assert!(json.contains("\"ok\":true"));
```

The native CLI reads a file and prints the same JSON:

```sh
cargo run --quiet --bin ldlt-sql -- tests/fixtures/happy_v0.db "t=users,a=select"
```

The interactive shell is behind the `shell` feature:

```sh
cargo run --features shell --bin ldlt-sql-shell -- tests/fixtures/happy_v0.db
```

## Command surface

```text
t=<table>                          select all rows
t=<table>,a=select                 explicit select
t=<table>,a=describe               column descriptions
t=<table>,a=rels                   foreign-key relations
t=<left>+<right>                   bounded FK inner equi-join
f=<table>.<column><op><value>      ~  ~~  ==  <>  <  >
n=<limit>,o=<offset>               bounded paging
a=schema                           schema listing
a=check                            plan/validate without scanning
a=manual                           database-specific ABI
a=hello                            engine manual
```

Examples:

```sh
ldlt-sql app.db "a=schema"
ldlt-sql app.db "t=users,a=describe"
ldlt-sql app.db "t=users+posts,n=3"
ldlt-sql app.db "t=users,f=users.name~~ada"
```

## Properties

- `#![no_std]` core, `#![forbid(unsafe_code)]`
- zero third-party runtime crates
- fixed-capacity schema, row, payload, and output buffers
- explicit `parse → validate → execute` phases
- deterministic errors and stable JSON
- no writes, WAL, journal, transactions, planner, or index use
- one bounded two-table inner equi-join on declared foreign keys

Bounds:

```text
16 tables, 24 columns, 16 rows per result,
64-byte names, 1 KiB text values, 8 KiB cell payloads,
16-level B-tree depth, 256 KiB JSON output
```

## Features

| Feature | Effect |
|---|---|
| `shell` | Enables the alloc-using completion/shell module and the `ldlt-sql-shell` binary |

The core engine does not need `shell` or `alloc`.

## Testing

```sh
cargo test
cargo test --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --target wasm32-unknown-unknown
```

The suite covers the happy path, schema and FK introspection, filters, paging,
joins, command validation, the engine manual, shell completion, and GRAIL
parity.

## Scope

This is a bounded reader, not a general SQLite replacement. It is intended for
small, clean, checkpointed database files and deterministic inspection or
diffing. Unsupported SQL features are reported as explicit errors.

## Lineage

Extracted from `lodalite-sql-livive-net`, the LodaLite SQL appliance. The engine
behavior is unchanged; this crate adds the `ldlt-sql` package identity, feature
boundary, packaging, and CI.

## License

MIT — see [LICENSE](LICENSE).
