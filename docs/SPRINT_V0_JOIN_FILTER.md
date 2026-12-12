# Sprint: v0 default action + join + filters

This sprint extends the v0 happy path (`docs/HAPPY_PATH.md`) with a small, bounded command surface. All behavior remains deterministic, zero-dependency, and brute-force. The core engine stays `no_std`-friendly; the CLI is a thin `std` wrapper.

Fixture (unchanged): `tests/fixtures/happy_v0.db` (2 tables, 3 columns each, 15 rows total).

## 1) Default action

- `a=select` is the default when `a` is omitted.
- `t=users` is equivalent to `t=users,a=select`.

Example:

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users"
```

Expected JSON (same as v0):

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[1,"Ada","admin"],[2,"Ben","editor"],[3,"Cia","editor"],[4,"Dev","viewer"],[5,"Eve","viewer"],[6,"Fin","viewer"],[7,"Gia","admin"],[8,"Hal","editor"]],"row_count":8}
```

## 2) Simple join (`users+posts`)

- Command form: `t=users+posts` (or `t=users+posts,a=select`).
- Supported join (bounded): exactly `users+posts`.
- Join key (fixture natural key): `users.id = posts.user_id`.
- Join type: inner equi-join.
- Execution: brute-force nested-loop scan. Deterministic order is left table rows in B-tree/rowid order, then matching right table rows in B-tree/rowid order.
- Result columns are prefixed to avoid ambiguity:
  - `users.id, users.name, users.role, posts.id, posts.user_id, posts.title`
- `table` in the JSON result is the full table spec: `users+posts`.

Example:

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users+posts"
```

Expected JSON:

```json
{"ok":true,"table":"users+posts","action":"select","columns":["users.id","users.name","users.role","posts.id","posts.user_id","posts.title"],"rows":[[1,"Ada","admin",1,1,"Welcome"],[1,"Ada","admin",3,1,"SQLite notes"],[2,"Ben","editor",2,2,"Second post"],[3,"Cia","editor",4,3,"Draft"],[4,"Dev","viewer",7,4,"Final post"],[5,"Eve","viewer",5,5,"Hello world"],[8,"Hal","editor",6,8,"Status update"]],"row_count":7}
```

Notes:
- 7 joined rows (one per post; every post's `user_id` matches a user in the fixture).
- Users with no posts (Fin/Gia) do not appear because this is an inner join.

## 3) Filters

Filter form: `f=<table>.<column><op><value>`

Supported operators (parsed in this precedence order: `~~`, `<>`, `==`, `~`, `<`, `>`):

| Op | Meaning | Semantics |
|---|---|---|
| `~` | exact string match | Case-sensitive. Matches only when the column is TEXT and equals the value exactly. NULL/non-TEXT => no match. |
| `~~` | fuzzy string match | Case-insensitive ASCII substring match (ASCII bytes lowercased; non-ASCII bytes compared as-is). Matches only when the column is TEXT and contains the needle. NULL/non-TEXT => no match. |
| `==` | exact value | Equality. `NULL == NULL` is true. `NULL` vs non-NULL is false. INTEGER/REAL compare numerically (INTEGER/REAL cross-compare allowed). TEXT compares as exact case-sensitive string. Incompatible types => false. |
| `<>` | not equal | Negation of `==` with NULL rules: `NULL <> NULL` is false; `NULL <> non-NULL` is true; otherwise `!(left == right)`. |
| `<` | less than | Numeric comparison for INTEGER/REAL (cross-compare allowed). TEXT compares lexicographically (Rust/Unicode scalar byte order, deterministic). NULL or incompatible types => false. |
| `>` | greater than | Same type rules as `<`. NULL or incompatible types => false. |

Value parsing for `== <> < >`:
- `NULL` / `null` => NULL literal
- integer literal (optional `-`) => INTEGER
- simple decimal literal (contains `.`) => REAL
- otherwise => TEXT literal (raw string)

For `~` and `~~`, the RHS is treated as a raw TEXT string.

Filter applies to the (possibly joined) result rows. Unknown filter table/column is an explicit error. Malformed filter is an explicit error.

### Examples

Fuzzy match (`~~`, case-insensitive substring):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users+posts,f=users.name~~ada"
```

```json
{"ok":true,"table":"users+posts","action":"select","columns":["users.id","users.name","users.role","posts.id","posts.user_id","posts.title"],"rows":[[1,"Ada","admin",1,1,"Welcome"],[1,"Ada","admin",3,1,"SQLite notes"]],"row_count":2}
```

Exact string match (`~`, case-sensitive; `ada` does NOT match `Ada`):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.name~Ada"
```

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[1,"Ada","admin"]],"row_count":1}
```

Exact value (`==`):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.id==1"
```

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[1,"Ada","admin"]],"row_count":1}
```

Not equal (`<>`):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.role<>admin"
```

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[2,"Ben","editor"],[3,"Cia","editor"],[4,"Dev","viewer"],[5,"Eve","viewer"],[6,"Fin","viewer"],[8,"Hal","editor"]],"row_count":6}
```

Less than (`<`):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.id<3"
```

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[1,"Ada","admin"],[2,"Ben","editor"]],"row_count":2}
```

Greater than (`>`):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.id>7"
```

```json
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[8,"Hal","editor"]],"row_count":1}
```

Non-matching filter returns empty rows (not an error):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users+posts,f=users.name~~john"
```

```json
{"ok":true,"table":"users+posts","action":"select","columns":["users.id","users.name","users.role","posts.id","posts.user_id","posts.title"],"rows":[],"row_count":0}
```

Bad filter examples (explicit errors):

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.nope~~ada"   # unknown column
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=posts.name~~ada"   # unknown table for this query
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=badfilter"          # malformed filter
```

## Limitations / assumptions

- Join support is intentionally bounded to the single fixture join: `t=users+posts` on `users.id = posts.user_id`.
- Only one combined query/join at a time, and at most one filter.
- `a` supports only `select` (and defaults to `select`).
- `~` is exact case-sensitive TEXT match; `~~` is ASCII case-insensitive substring TEXT match (deterministic). No Unicode case folding.
- `==`/`<>` use the explicit type/null rules above (no SQL three-valued NULL logic beyond the documented rules; no broad implicit coercion except INTEGER/REAL numeric comparison).
- `<`/`>` compare numeric-with-numeric or TEXT-with-TEXT; NULL or incompatible types yield no match (deterministic rule, not an error).
- Filter requires the qualified `table.column` form.
- Fixed bounds remain (`MAX_ROWS=64`, `MAX_COLUMNS=8`, etc.); overflow is an explicit error.
- No third-party dependencies.
