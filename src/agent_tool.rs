//! Deterministic `#![no_std]` AI agent tool surface for `ldlt-sql`.
//!
//! Exposes three zero-allocation, buffer-writing entry points designed for
//! untrusted LLM / autonomous agent tool-calling loops:
//! - [`tool_manifest_json`]: OpenAI function-calling / MCP-compatible JSON tool schema.
//! - [`inspect_for_agent`]: Compact schema + foreign-key + safety-bounds grounding snapshot.
//! - [`agent_execute`]: Guarded two-phase execution (write-verb rejection, dry-run validation,
//!   caller row/byte budget enforcement, and structured self-correction error payloads).

use crate::{
    execute_to_json, load_schema, parse_command, Error, JsonWriter, MAX_BTREE_DEPTH,
    MAX_CELL_PAYLOAD, MAX_COLUMNS, MAX_JSON_OUT, MAX_NAME_LEN, MAX_ROWS, MAX_TABLES, MAX_TEXT_LEN,
};

/// Maximum number of foreign-key join hops permitted in a single query.
pub const MAX_JOIN_HOPS: usize = 1;

/// Caller-supplied execution budget for [`agent_execute`].
///
/// Effective limits are always clamped to the engine's hard compile-time caps
/// (`MAX_ROWS` and `MAX_JSON_OUT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentBudget {
    pub max_rows: usize,
    pub max_bytes: usize,
}

impl AgentBudget {
    /// Returns the engine's canonical maximum budget (`MAX_ROWS`, `MAX_JSON_OUT`).
    pub const fn default_bounds() -> Self {
        Self {
            max_rows: MAX_ROWS,
            max_bytes: MAX_JSON_OUT,
        }
    }

    /// Clamps this budget against the engine's hard compile-time caps and output buffer length.
    pub fn effective(&self, out_len: usize) -> (usize, usize) {
        let rows = if self.max_rows == 0 || self.max_rows > MAX_ROWS {
            MAX_ROWS
        } else {
            self.max_rows
        };
        let bytes_cap = if self.max_bytes == 0 || self.max_bytes > MAX_JSON_OUT {
            MAX_JSON_OUT
        } else {
            self.max_bytes
        };
        let bytes = if bytes_cap < out_len {
            bytes_cap
        } else {
            out_len
        };
        (rows, bytes)
    }
}

/// Emits a deterministic JSON tool descriptor compatible with OpenAI function calling
/// and MCP tool schemas.
///
/// Describes the `ldlt_sql_query` tool, its exact bounded command grammar
/// (`t=`, `a=`, `f=`, `n=`, `o=`), and hard safety invariants.
pub fn tool_manifest_json(out: &mut [u8]) -> Result<usize, Error> {
    let mut w = JsonWriter::new(out);
    w.push_str(
        "{\"name\":\"ldlt_sql_query\",\
\"description\":\"Deterministic read-only SQLite 3 query sandbox for bounded table inspection and single-hop foreign-key inner equi-joins. Mutations (INSERT/UPDATE/DELETE/DROP/ALTER) are structurally impossible.\",\
\"read_only\":true,\
\"safety_invariants\":{\
\"read_only\":true,\
\"max_tables\":",
    )?;
    push_usize(&mut w, MAX_TABLES)?;
    w.push_str(",\"max_columns\":")?;
    push_usize(&mut w, MAX_COLUMNS)?;
    w.push_str(",\"max_rows\":")?;
    push_usize(&mut w, MAX_ROWS)?;
    w.push_str(",\"max_json_bytes\":")?;
    push_usize(&mut w, MAX_JSON_OUT)?;
    w.push_str(",\"max_join_hops\":")?;
    push_usize(&mut w, MAX_JOIN_HOPS)?;
    w.push_str(
        "},\
\"input_schema\":{\
\"type\":\"object\",\
\"required\":[\"command\"],\
\"properties\":{\
\"command\":{\
\"type\":\"string\",\
\"description\":\"Bounded ldlt-sql command: [t=<table|left+right>][,a=<select|schema|describe|rels|check|manual|hello>][,f=<table>.<col><op><val>][,n=<limit>][,o=<offset>]. Filter ops: ==, <>, <, >, ~ (exact text), ~~ (case-insensitive substring).\"\
},\
\"max_rows\":{\
\"type\":\"integer\",\
\"minimum\":1,\
\"maximum\":",
    )?;
    push_usize(&mut w, MAX_ROWS)?;
    w.push_str(
        ",\"description\":\"Optional per-call row cap (clamped to engine max_rows).\"\
},\
\"max_bytes\":{\
\"type\":\"integer\",\
\"minimum\":1,\
\"maximum\":",
    )?;
    push_usize(&mut w, MAX_JSON_OUT)?;
    w.push_str(
        ",\"description\":\"Optional per-call JSON output byte budget (clamped to engine max_json_bytes).\"\
}\
}\
},\
\"actions\":[\"select\",\"schema\",\"describe\",\"rels\",\"check\",\"manual\",\"hello\"]\
}",
    )?;
    Ok(w.bytes().len())
}

/// Produces a compact, deterministic JSON grounding snapshot for an LLM agent.
///
/// Includes all tables, columns (name, declared type, primary key, not-null),
/// declared foreign-key edges, and active engine bounds so an agent can construct
/// valid queries on its first turn without trial-and-error.
pub fn inspect_for_agent(db: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    let mut w = JsonWriter::new(out);

    w.push_str("{\"ok\":true,\"read_only\":true,\"bounds\":{\"max_tables\":")?;
    push_usize(&mut w, MAX_TABLES)?;
    w.push_str(",\"max_columns\":")?;
    push_usize(&mut w, MAX_COLUMNS)?;
    w.push_str(",\"max_rows\":")?;
    push_usize(&mut w, MAX_ROWS)?;
    w.push_str(",\"max_name_bytes\":")?;
    push_usize(&mut w, MAX_NAME_LEN)?;
    w.push_str(",\"max_text_bytes\":")?;
    push_usize(&mut w, MAX_TEXT_LEN)?;
    w.push_str(",\"max_cell_payload_bytes\":")?;
    push_usize(&mut w, MAX_CELL_PAYLOAD)?;
    w.push_str(",\"max_btree_depth\":")?;
    push_usize(&mut w, MAX_BTREE_DEPTH)?;
    w.push_str(",\"max_json_bytes\":")?;
    push_usize(&mut w, MAX_JSON_OUT)?;
    w.push_str(",\"max_join_hops\":")?;
    push_usize(&mut w, MAX_JOIN_HOPS)?;
    w.push_str("},\"tables\":[")?;

    let mut first_table = true;
    let mut t_idx = 0usize;
    while t_idx < schema.table_count {
        let t = &schema.tables[t_idx];
        if t.used {
            if !first_table {
                w.push_byte(b',')?;
            }
            first_table = false;
            w.push_str("{\"name\":")?;
            w.push_json_string(t.name_str()?)?;
            w.push_str(",\"columns\":[")?;
            let mut c_idx = 0usize;
            while c_idx < t.col_count {
                if c_idx > 0 {
                    w.push_byte(b',')?;
                }
                let col = &t.columns[c_idx];
                w.push_str("{\"name\":")?;
                w.push_json_string(col.as_str()?)?;
                w.push_str(",\"type\":")?;
                w.push_json_string(col.decl_type_str())?;
                w.push_str(",\"pk\":")?;
                w.push_str(if col.is_pk { "true" } else { "false" })?;
                w.push_str(",\"notnull\":")?;
                w.push_str(if col.notnull { "true" } else { "false" })?;
                w.push_byte(b'}')?;
                c_idx += 1;
            }
            w.push_str("]}")?;
        }
        t_idx += 1;
    }

    w.push_str("],\"foreign_keys\":[")?;
    let mut first_fk = true;
    let mut t_idx = 0usize;
    while t_idx < schema.table_count {
        let t = &schema.tables[t_idx];
        if t.used {
            let t_name = t.name_str()?;
            let mut f_idx = 0usize;
            while f_idx < t.fk_count {
                let fk = &t.fks[f_idx];
                if fk.used {
                    if !first_fk {
                        w.push_byte(b',')?;
                    }
                    first_fk = false;
                    w.push_str("{\"from_table\":")?;
                    w.push_json_string(t_name)?;
                    w.push_str(",\"from_col\":")?;
                    w.push_json_string(fk.from_col_str())?;
                    w.push_str(",\"to_table\":")?;
                    w.push_json_string(fk.to_table_str())?;
                    w.push_str(",\"to_col\":")?;
                    w.push_json_string(fk.to_col_str())?;
                    w.push_byte(b'}')?;
                }
                f_idx += 1;
            }
        }
        t_idx += 1;
    }

    w.push_str("]}")?;
    Ok(w.bytes().len())
}

/// Guarded two-phase execution entry point for untrusted AI agent tool calls.
///
/// 1. Rejects write/mutation attempts (`INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`,
///    `CREATE`, `REPLACE`, `PRAGMA`, `ATTACH`, `VACUUM`) with `ERR_WRITE_FORBIDDEN`.
/// 2. Enforces the caller's `budget.max_rows` (clamped to `MAX_ROWS`) and `budget.max_bytes`
///    (clamped to `MAX_JSON_OUT`).
/// 3. Validates the query via `a=check` before scanning table data pages.
/// 4. Returns deterministic JSON—either the query result (`"ok":true`) or a structured
///    error payload (`"ok":false,"code":...,"phase":...,"message":...,"hint":...`)
///    enabling deterministic LLM self-correction.
pub fn agent_execute(
    db: &[u8],
    command: &str,
    budget: AgentBudget,
    out: &mut [u8],
) -> Result<usize, Error> {
    let (effective_max_rows, effective_max_bytes) = budget.effective(out.len());
    let bounded_out = &mut out[..effective_max_bytes];

    let trimmed = command.trim();
    if is_write_attempt(trimmed) {
        return write_agent_error(
            bounded_out,
            "ERR_WRITE_FORBIDDEN",
            "parse",
            "write or DDL operations are forbidden in read-only sandbox",
            "Use read-only actions: select, schema, describe, rels, check, manual, or hello.",
        );
    }

    // Parse and enforce caller row budget before touching database pages.
    let normalized = match trimmed {
        "" | "help" | "hello" | "?" => "a=hello",
        "manual" | "abi" => "a=manual",
        "schema" => "a=schema",
        _ => trimmed,
    };

    let cmd = match parse_command(normalized) {
        Ok(c) => c,
        Err(e) => return write_mapped_error(bounded_out, &e),
    };

    if let Some(limit) = cmd.limit {
        if limit > effective_max_rows {
            return write_agent_error(
                bounded_out,
                "ERR_ROW_CAP_EXCEEDED",
                "validate",
                "requested row limit exceeds active agent row budget",
                "Reduce n=<limit> to at most the active max_rows cap and paginate with o=<offset>.",
            );
        }
    }

    // Reject multi-hop joins (>1 '+' in table spec) explicitly as ERR_UNBOUNDED_JOIN.
    if count_char(cmd.table, b'+') > MAX_JOIN_HOPS {
        return write_agent_error(
            bounded_out,
            "ERR_UNBOUNDED_JOIN",
            "validate",
            "multi-hop joins are forbidden (max_join_hops=1)",
            "Join at most two tables with a unique declared foreign key: t=<left>+<right>.",
        );
    }

    // Phase 1: Dry-run validation for select commands before scanning data pages.
    if cmd.action == "select" {
        let mut check_cmd_buf = [0u8; 512];
        if let Some(check_cmd) = build_check_command(normalized, &mut check_cmd_buf) {
            let mut scratch = [0u8; 4096];
            if let Err(e) = execute_to_json(db, check_cmd, &mut scratch) {
                return write_mapped_error(bounded_out, &e);
            }
        }
    }

    // Phase 2: Bounded execution into the caller's byte budget.
    match execute_to_json(db, normalized, bounded_out) {
        Ok(n) => Ok(n),
        Err(Error::OutputTooSmall) => write_agent_error(
            bounded_out,
            "ERR_OUTPUT_BUDGET_EXCEEDED",
            "execute",
            "query output exceeded active byte budget",
            "Add a smaller n=<limit> or a selective filter f=<table>.<column><op><value>.",
        ),
        Err(e) => write_mapped_error(bounded_out, &e),
    }
}

fn count_char(s: &str, needle: u8) -> usize {
    let mut n = 0usize;
    for &b in s.as_bytes() {
        if b == needle {
            n += 1;
        }
    }
    n
}

fn is_write_attempt(input: &str) -> bool {
    const WRITE_VERBS: &[&str] = &[
        "insert", "update", "delete", "drop", "alter", "create", "replace", "pragma", "attach",
        "detach", "vacuum",
    ];

    // Check leading SQL keyword (e.g. "DELETE FROM users" or "DROP TABLE users")
    let first_word = input
        .split(|c: char| c.is_ascii_whitespace() || c == '(' || c == ';')
        .next()
        .unwrap_or("");
    if matches_any_ascii_ci(first_word, WRITE_VERBS) {
        return true;
    }

    // Check explicit a=<write_verb>
    for part in input.split(',') {
        let part = part.trim();
        if let Some(action) = part.strip_prefix("a=") {
            if matches_any_ascii_ci(action.trim(), WRITE_VERBS) {
                return true;
            }
        }
    }

    false
}

fn matches_any_ascii_ci(word: &str, list: &[&str]) -> bool {
    if word.is_empty() {
        return false;
    }
    let mut i = 0usize;
    while i < list.len() {
        if word.eq_ignore_ascii_case(list[i]) {
            return true;
        }
        i += 1;
    }
    false
}

fn build_check_command<'a>(normalized: &str, buf: &'a mut [u8]) -> Option<&'a str> {
    let mut len = 0usize;
    let mut wrote_any = false;
    for part in normalized.split(',') {
        let part = part.trim();
        if part.starts_with("a=") {
            continue;
        }
        if wrote_any {
            if len >= buf.len() {
                return None;
            }
            buf[len] = b',';
            len += 1;
        }
        let bytes = part.as_bytes();
        if len + bytes.len() > buf.len() {
            return None;
        }
        buf[len..len + bytes.len()].copy_from_slice(bytes);
        len += bytes.len();
        wrote_any = true;
    }
    let suffix = if wrote_any { ",a=check" } else { "a=check" };
    let sb = suffix.as_bytes();
    if len + sb.len() > buf.len() {
        return None;
    }
    buf[len..len + sb.len()].copy_from_slice(sb);
    len += sb.len();
    core::str::from_utf8(&buf[..len]).ok()
}

fn write_mapped_error(out: &mut [u8], err: &Error) -> Result<usize, Error> {
    let (code, hint) = match err {
        Error::UnknownTable => (
            "ERR_UNKNOWN_TABLE",
            "Call inspect_for_agent or a=schema to list available table names.",
        ),
        Error::UnknownColumn => (
            "ERR_UNKNOWN_COLUMN",
            "Call t=<table>,a=describe to list valid column names.",
        ),
        Error::UnsupportedJoin => (
            "ERR_UNBOUNDED_JOIN",
            "Join only two tables connected by a unique declared foreign key (check t=<table>,a=rels).",
        ),
        Error::TooManyRows => (
            "ERR_ROW_CAP_EXCEEDED",
            "Add n=<limit> (<= max_rows) and paginate with o=<offset>.",
        ),
        Error::TooManyColumns => (
            "ERR_COLUMN_CAP_EXCEEDED",
            "Query one table at a time when a joined pair exceeds max_columns.",
        ),
        Error::UnsupportedAction => (
            "ERR_UNSUPPORTED_ACTION",
            "Supported actions: select, schema, describe, rels, check, manual, hello.",
        ),
        Error::MalformedCommand => (
            "ERR_MALFORMED_COMMAND",
            "Use format: t=<table|left+right>[,a=<action>][,f=<table>.<col><op><val>][,n=<limit>][,o=<offset>].",
        ),
        Error::MalformedFilter => (
            "ERR_MALFORMED_FILTER",
            "Use format: f=<table>.<column><op><value> with ops ==, <>, <, >, ~, ~~.",
        ),
        Error::OutputTooSmall => (
            "ERR_OUTPUT_BUDGET_EXCEEDED",
            "Reduce n=<limit> or add a filter to fit within max_bytes.",
        ),
        _ => (
            "ERR_ENGINE",
            "Verify the SQLite 3 image is clean, checkpointed, UTF-8, and within engine bounds.",
        ),
    };
    write_agent_error(out, code, err.phase(), err.as_str(), hint)
}

fn write_agent_error(
    out: &mut [u8],
    code: &str,
    phase: &str,
    message: &str,
    hint: &str,
) -> Result<usize, Error> {
    let mut w = JsonWriter::new(out);
    w.push_str("{\"ok\":false,\"code\":")?;
    w.push_json_string(code)?;
    w.push_str(",\"phase\":")?;
    w.push_json_string(phase)?;
    w.push_str(",\"message\":")?;
    w.push_json_string(message)?;
    w.push_str(",\"hint\":")?;
    w.push_json_string(hint)?;
    w.push_byte(b'}')?;
    Ok(w.bytes().len())
}

fn push_usize(w: &mut JsonWriter<'_>, mut v: usize) -> Result<(), Error> {
    if v == 0 {
        return w.push_byte(b'0');
    }
    let mut tmp = [0u8; 20];
    let mut i = 0usize;
    while v > 0 {
        tmp[i] = b'0' + (v % 10) as u8;
        v /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        w.push_byte(tmp[i])?;
    }
    Ok(())
}
