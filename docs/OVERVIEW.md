# ldlt-sql Overview & Roadmap

Deterministic, `no_std` Rust state machine for read-only queries against SQLite 3 database files.

## Concept

SQLite is widely used, but embedding or inspecting `.sqlite`/`.db` files usually means pulling in a full database engine. `ldlt-sql` explores a smaller alternative: a read-only query engine that treats SQLite file reading and query execution as an explicit, deterministic state machine with fixed bounds and zero third-party runtime dependencies.

## Goals

- **Read-only:** query existing SQLite 3 database files; no writes, schema changes, or transactions.
- **Deterministic:** explicit state transitions, stable error behavior, and reproducible results.
- **`no_std` core:** core engine compiles without `std` (a thin `std` CLI wraps it for file I/O and args).
- **Zero dependencies:** no third-party runtime crates.
- **Brute-force execution:** table scans instead of index/planner complexity.
- **Fixed bounds:** explicit limits for page size, tables, columns, row/payload size, and parser/executor capacity.

## Non-goals (initially)

- Writing databases (`INSERT`, `UPDATE`, `DELETE`, `CREATE`, `VACUUM`, etc.)
- WAL/journal recovery or concurrent database access
- Index use/creation or a cost-based query planner
- Full SQL coverage (subqueries, CTEs, window functions, virtual tables)
- Extension modules (JSON1, FTS, RTree, user-defined functions)
- Unbounded memory use

## Sprint Milestones

- **Happy-path v0:** [`docs/HAPPY_PATH.md`](HAPPY_PATH.md) — 2 tables, 3 columns each, 15 rows total, `t=users,a=select` -> deterministic JSON.
- **v0.1:** [`docs/SPRINT_V0_JOIN_FILTER.md`](SPRINT_V0_JOIN_FILTER.md) — default `select` action, `users+posts` join, and `f=<table>.<column><op><value>` filters (`~`, `~~`, `==`, `<>`, `<`, `>`).
- **v0.2:** [`docs/SPRINT_V0_SCHEMA_JOIN.md`](SPRINT_V0_SCHEMA_JOIN.md) — schema introspection (`a=schema`, `a=describe`, `a=rels`), bounded paging (`n=`, `o=`), generic FK join.
- **v0.3:** [`docs/SPRINT_V0_BOOTSTRAP_MANUAL.md`](SPRINT_V0_BOOTSTRAP_MANUAL.md) — `parse -> validate -> execute` pipeline, `a=check`, `a=manual`.
- **v0.4:** [`docs/SPRINT_V0_SELF_MANUAL_SHELL.md`](SPRINT_V0_SELF_MANUAL_SHELL.md) — engine self-manual (`a=hello`), thin interactive shell, docker-style prefix shorthand.
