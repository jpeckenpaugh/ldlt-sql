# Sprint: v0.3 bootstrap sanity-check + DB instruction manual (ABI)

Implements the bootstrap concept:

> For the inputed operation, verify it is valid. Against this database, verify it is a supported operation, run operation and return result.

Zero deps, deterministic, bounded, `no_std`-friendly core.

## Validation pipeline (explicit)

1. **parse** — command shape/syntax/action/filter parsing (`MalformedCommand`, `MalformedFilter`, `UnsupportedAction`).
2. **validate** — resolve against opened DB schema/capabilities (table/column existence, join resolution, filter support, bounds) (`UnknownTable`, `UnknownColumn`, `UnsupportedJoin`, ...).
3. **execute** — scan/read/emit (file/B-tree/record errors, row/payload limits, etc.).

Error JSON now includes `phase` (additive): `{"ok":false,"phase":"validate","error":"unknown column"}`.

## Commands

### `a=manual` (alias `a=abi`) — DB-specific instruction manual
Emits deterministic machine-readable JSON derived from the loaded schema + engine capabilities:
- engine info (name/version/deterministic/read_only)
- capabilities (supported actions, filter ops + meanings, command form, bounds, notes)
- tables (name/rootpage/ncols/columns incl. cid/name/type/notnull/pk/rowid_alias, explicit foreign_keys)

No data-row scan; reads schema.

### `a=check` (aliases `a=plan`, `a=validate`) — validate/plan an operation
Validates an input select/join operation against the DB and returns a resolved plan (no data-row scan):
- confirms parse + validate phases passed
- resolves left/right tables, join key + resolution (`legacy_natural_key` for `users+posts`, `explicit_fk` for FK-resolved joins)
- resolves filter column/op support
- reports limit/offset/result_columns/supported

Use the same fields as a select: `t=...[,f=...][,n=...][,o=...],a=check`.

## Manual commands (fixture)

```sh
# DB-specific manual / ABI
cargo run --quiet -- tests/fixtures/happy_v0.db "a=manual"

# Validate + plan a join/filter operation (no scan)
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users+posts,f=users.name~~ad,a=check"

# Invalid operation (validate phase error)
cargo run --quiet -- tests/fixtures/happy_v0.db "t=users,f=users.nope==1,a=check"
# => {"ok":false,"phase":"validate","error":"unknown column"}
```

## Manual commands (GRAIL DB)

```sh
# DB-specific manual / ABI for grail
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "a=manual"

# Validate/plan a generic FK join (resolves repo.id = commit_event.repo_id via explicit FK)
cargo run --quiet -- /Users/jarad/git/tmp1/grail-livive-net/build/grail.db "t=repo+commit_event,n=2,a=check"
```

Expected check snippet (grail):
```json
{"ok":true,"action":"check","valid":true,"phases":["parse","validate"],"planned":{"operation":"select","table":"repo+commit_event","left":"repo","right":"commit_event","join":{"type":"inner_equi_join","left_col":"id","right_col":"repo_id","resolution":"explicit_fk"},"filter":null,"limit":2,"offset":0,"result_columns":24,"supported":true}}
```

## Tests

- `make test` (runs all tests; grail smoke tests auto-skip if grail DB is not present)
- `make test-grail` (runs grail smoke tests)

## Limitations

- `check` plans select/join operations (the main query path); schema/describe/rels/manual are already self-describing commands.
- Manual is derived from best-effort schema parsing (same limits as describe/rels).
- No full SQL parser; this is a bounded command-contract ABI.
