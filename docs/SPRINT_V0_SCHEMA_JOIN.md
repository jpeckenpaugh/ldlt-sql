# Sprint: v0.2 schema introspection + paging + generic FK join

Bounded, deterministic, zero-dependency, brute-force additions on top of v0.1. Core remains `no_std`-friendly (thin `std` CLI).

## Commands

- `a=schema` — list ordinary tables from `sqlite_schema`.
  - columns: `name,type,rootpage,ncols,sql_present`
- `t=<table>,a=describe` — describe one table's columns (best-effort from CREATE TABLE SQL).
  - columns: `cid,name,type,notnull,pk,rowid_alias`
- `t=<table>,a=rels` — explicit FK relationships for a table (outgoing + incoming).
  - columns: `from_table,from_col,to_table,to_col,source` (`source` is `fk`)
- `t=<table>,a=select[,n=<limit>][,o=<offset>]` — bounded select with pagination.
- `t=<left>+<right>[,a=select][,n=<limit>][,o=<offset>][,f=...]` — generic inner equi-join.

Existing commands/behavior remain supported (`t=users`, filters, `users+posts`).

## Join resolution

- `users+posts` keeps the explicit legacy key (`users.id = posts.user_id`).
- Other joins auto-resolve an unambiguous explicit FK relationship from parsed CREATE TABLE SQL (inline `REFERENCES` / table-level `FOREIGN KEY`, best-effort).
- If no FK relationship or ambiguous relationship exists, returns an explicit error (`unsupported join`).

## Bounds / limits

Raised (fixed) caps to handle grail-like schemas, while keeping bounded memory:
- `MAX_TABLES=16`, `MAX_COLUMNS=24`, `MAX_ROWS=16` (row buffer), `MAX_SQL_LEN=4096`, `MAX_CELL_PAYLOAD=8192`, `MAX_JSON_OUT=256KB`, `MAX_NAME_LEN=64`.

Notes:
- Select results are buffered (max `MAX_ROWS` per result). Use `n`/`o` to page large tables.
- Join collects the left side into the bounded row buffer (max `MAX_ROWS` rows) and streams the right side by B-tree rescan (brute force). Large-left joins are limited by `MAX_ROWS`.
- Combined join columns must fit within `MAX_COLUMNS`.
- Schema/describe/rels render JSON directly (not row-buffer limited the same way); defaults are sized for schema/columns.

## GRAIL smoke (validated)

Tested against `/Users/jarad/git/tmp1/grail-livive-net/build/grail.db` (2.0MB, 15 tables):

- `a=schema` — lists all 15 tables including `repo` ✅
- `t=repo,a=describe` — shows 12 columns with types/PK info ✅
- `t=repo,a=select,n=3` — returns 3 rows (paged) ✅
- `t=repo,a=rels` — shows incoming FK links (e.g. `commit_event.repo_id -> repo.id`) ✅
- `t=repo+commit_event,n=2` — generic FK join works (prefixed columns) ✅

Not working / limited on grail (current bounds/scope):
- `t=anchor+anchor_metric,...` join fails with `too many columns` (11 + 20 = 31 > `MAX_COLUMNS=24`).
- Full scans of large tables (e.g. `commit_event` 2684 rows) require paging via `n`/`o`; unpaged select is bounded by `MAX_ROWS`.
- Joins where left side exceeds `MAX_ROWS` (16) are bounded.
- Schema parsing is best-effort (comments/simple CREATE TABLE forms handled; complex SQL forms may not parse fully).

## Manual commands

```sh
# schema
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "a=schema"

# describe
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "t=repo,a=describe"

# paged select
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "t=repo,a=select,n=3"

# relations (incoming/outgoing FKs)
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "t=repo,a=rels"

# generic FK join (bounded)
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "t=repo+commit_event,n=2"
```

## Repeatable GRAIL test

```sh
cd /Users/jarad/git/lodolite-livive-net/ldlt-sql-livive-net
make test-grail
# or: GRAIL_DB=/path/to/grail.db make test-grail
```

This runs the `grail_smoke_when_available` integration test against the GRAIL DB (fails if the DB is missing).
