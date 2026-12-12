# Happy-path v0 (first build)

This document defines the smallest end-to-end build for `ldlt-sql-livive-net`.

The goal is not SQL coverage. The goal is to prove the core idea: a deterministic, `no_std`, zero-dependency Rust state machine can open a real SQLite 3 file, read table data by brute force, and return a structured result.

## Fixture database

Create a small SQLite 3 database with `sqlite3` (fixture-generation tool only; the engine itself has no SQLite dependency).

Suggested schema and data (2 tables, 3 columns each, 15 rows total):

```sql
CREATE TABLE users (
  id    INTEGER PRIMARY KEY,
  name  TEXT,
  role  TEXT
);

CREATE TABLE posts (
  id      INTEGER PRIMARY KEY,
  user_id INTEGER,
  title   TEXT
);
```

Example rows:

- `users` (8 rows): Ada/admin, Ben/editor, Cia/editor, Dev/viewer, Eve/viewer, Fin/viewer, Gia/admin, Hal/editor
- `posts` (7 rows): 7 short posts owned by user IDs 1-8

Total: 15 rows across 2 tables.

The fixture should be saved as a clean, checkpointed `.db` file (no WAL sidecar).

## Minimal command contract

Instead of parsing full SQL for the first build, use a tiny state-machine-friendly command format:

```text
t=users,a=select
t=posts,a=select
```

Meaning:

- `t` = target table name
- `a` = action (`select` means "select all rows"; if omitted, `a` defaults to `select`, so `t=users` is equivalent)

This is intentionally small and deterministic. It maps directly to an internal plan:

1. Parse command into `(table, action)`.
2. Look up table root page/columns in `sqlite_schema`.
3. Scan the table B-tree in order (brute force).
4. Decode each row into typed values.
5. Emit a JSON result and finish.

Only one table is queried at a time.

## Expected result shape

The engine returns a JSON object representing the query result (deterministic field order/format):

```json
{
  "ok": true,
  "table": "users",
  "action": "select",
  "columns": ["id", "name", "role"],
  "rows": [
    [1, "Ada", "admin"],
    [2, "Ben", "editor"]
  ],
  "row_count": 2
}
```

Notes:

- `columns` is the table's column order.
- Each row is an ordered array of values aligned to `columns`.
- SQLite storage classes map to JSON values: `NULL` -> `null`, `INTEGER` -> number, `REAL` -> number, `TEXT` -> string, `BLOB` -> a deterministic encoding (for v0, prefer fixtures without BLOBs; if present, define an explicit encoding such as hex string).
- The same command against the same file produces the same JSON output.

(An object-per-row shape is also acceptable if chosen consistently; the key requirement is a clear, deterministic JSON representation of the returned table data.)

## Acceptance criteria

The v0 happy path is complete when:

- The fixture `.db` can be created by `sqlite3`.
- The engine reads the file header and `sqlite_schema` successfully.
- `t=users,a=select` returns all 8 user rows with correct column names and values.
- `t=posts,a=select` returns all 7 post rows with correct column names and values.
- Results are emitted as deterministic JSON.
- The core path runs with no third-party dependencies and no nondeterministic behavior.
- Out-of-scope inputs (missing table, unsupported action, malformed file) return explicit errors.

## Why this is the first step

This slices the problem to the essentials:

- proves SQLite file-format reading (header, page reads, B-tree scan, record decode);
- proves a state-machine execution contract;
- avoids SQL-parser complexity;
- gives a concrete golden fixture for tests.

After this passes, the next step can extend the command contract toward a small SQL subset (for example `SELECT * FROM users LIMIT 3`) while keeping the same deterministic engine core.

## Sprint update (v0 + join/filter)

Implemented on top of this happy path (see [`SPRINT_V0_JOIN_FILTER.md`](SPRINT_V0_JOIN_FILTER.md)):

- `t=users` defaults to `a=select`.
- `t=users+posts` performs a deterministic inner equi-join on `users.id = posts.user_id` with prefixed column names.
- `f=<table>.<column><op><value>` filters rows with operators: `~` exact string (case-sensitive), `~~` fuzzy ASCII case-insensitive substring, `==`/`<>` exact value / not-equal, `<`/`>` ordering. (TEXT-only for `~`/`~~`; explicit NULL/type rules for others; unknown table/column is an error).
