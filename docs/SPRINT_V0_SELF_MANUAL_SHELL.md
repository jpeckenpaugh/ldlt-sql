# Sprint: v0.3 self-manual + thin shell

Extends the bootstrap concept one level up: the engine can introduce/explain itself (engine manual), while the DB-specific ABI/manual remains available (`a=manual`).

Zero deps, deterministic, bounded, `no_std`-friendly core. Shell is a thin `std` client.

## A. Engine self-manual / negotiation

- `a=hello` / `a=help` (also bare `help`, `hello`, `?`, or empty command) returns an engine self-manual JSON.
- The manual is produced by the engine itself (internal contract/constants), not external docs.
- Includes: identity/version, protocol/command form, defaults, supported actions, filter ops, phases (`parse|validate|execute`), bounds, examples, and how to discover DB-specific manual (`a=manual`) / schema / check.
- DB-specific `a=manual` / `a=abi` remains unchanged (schema-derived ABI for the opened DB).
- Unknown/empty command is not a dead end:
  - empty/help/hello/? => engine self-manual response
  - invalid command => parse error JSON with `phase` and a `hint` showing what to try next

### Example: hello/self-manual

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "a=hello"
```

Snippet:
```json
{"ok":true,"action":"hello","message":"ldlt-sql: deterministic read-only SQLite state machine. I can introduce myself and describe how to query this DB.","identity":{"name":"ldlt-sql","version":"0.3.0-bootstrap","deterministic":true,"read_only":true,"no_std_core":true,"zero_third_party_deps":true},...,"actions":[{"action":"hello/help",...},{"action":"select",...},{"action":"manual/abi",...},{"action":"check/plan/validate",...}],"phases":["parse","validate","execute"],...}
```

### Example: empty command bootstrap

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db ""
```

Returns the same engine self-manual (`action":"hello"`).

### Example: unknown command (helpful dead-end avoidance)

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "bogus"
```

```json
{"ok":false,"phase":"parse","error":"malformed command (expected t=<table|left+right>[,a=<action>][,f=<table>.<col><op><value>][,n=<limit>][,o=<offset>])","hint":"try: a=hello (engine manual), a=manual (db ABI), a=schema, t=<table>,a=describe"}
```

## B. Thin CLI shell

A very thin interactive shell (`src/bin/shell.rs`, std, no deps) that:
- opens a DB
- shows engine self-intro on start
- reads commands line-by-line
- prints JSON responses
- supports `help`/`?`, `quit`/`exit`

### Run

```sh
make shell DB=tests/fixtures/happy_v0.db
# or
cargo run --quiet --bin shell -- tests/fixtures/happy_v0.db
```

GRAIL example:

```sh
make shell DB=/Users/jarad/git/tmp1/grail-livive-net/build/grail.db
```

Example session:

```text
ldlt-sql shell (db: tests/fixtures/happy_v0.db)
type 'help' for engine manual, 'quit' to exit

{"ok":true,"action":"hello",...}

sql> a=schema
{"ok":true,"table":"_schema","action":"schema","columns":["name","type","rootpage","ncols","sql_present"],"rows":[["users","table",2,3,true],["posts","table",3,3,true]],"row_count":2}

sql> t=users,n=2
{"ok":true,"table":"users","action":"select","columns":["id","name","role"],"rows":[[1,"Ada","admin"],[2,"Ben","editor"]],"row_count":2}

sql> quit
bye
```

## C. Engine-side prefix shorthand (v0.4+)

Docker-style unique prefix resolution is authoritative in the engine (parse/validate/execute/check), not only shell tab completion.

- Rule: exact match first, then unique prefix within that field's namespace.
- Applies to: `a=` actions, `t=` table names and join sides, `f=` table/column segments.
- Operators/values are not guessed.
- Ambiguous prefix => deterministic error with candidates (`"error":"input coercion ambiguity"`).
- No match => clear error.
- Canonical resolved names appear in results/plans.

Examples:

```sh
cargo run --quiet -- tests/fixtures/happy_v0.db "t=u+p"          # -> users+posts
cargo run --quiet -- tests/fixtures/happy_v0.db "a=se"           # -> select
cargo run --quiet -- tests/fixtures/happy_v0.db "a=sc"           # -> schema
cargo run --quiet -- tests/fixtures/happy_v0.db "a=s"            # ambiguity error (select/schema)
```

Make targets:

```sh
make shorthand
make shorthand-grail
```
