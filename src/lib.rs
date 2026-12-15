#![no_std]
#![forbid(unsafe_code)]
//! Deterministic, `#![no_std]`, zero-dependency read-only SQLite 3 query sandbox.
//!
//! Designed for deterministic inspection, WebAssembly runtimes, and untrusted AI agent
//! tool calls where read-only isolation, static memory/output bounds, and byte-for-byte
//! reproducibility are required.
//!
//! Scope:
//! - Reads a clean, checkpointed SQLite 3 database file from a byte slice.
//! - Supports bounded inspection (`a=schema`, `a=describe`, `a=rels`, `a=manual`, `a=hello`),
//!   dry-run validation (`a=check`), single-table selects, and two-table inner equi-joins
//!   on declared foreign keys (`t=<left>+<right>`), with filters (`f=`) and paging (`n=`, `o=`).
//! - Scans table B-trees in rowid order and decodes records into deterministic JSON.
//! - Provides an agent tool surface (`agent_tool`) with tool manifest generation,
//!   schema grounding snapshots, and guarded two-phase execution.
//!
//! Assumptions / limits (explicit):
//! - Database file is provided as a complete in-memory byte slice.
//! - UTF-8 encoding, no WAL/hot-journal mode.
//! - Page reserved space is supported (usable size = page size - reserved).
//! - No overflow payload pages (rows fit in a single B-tree cell payload).
//! - Bounded capacities (tables/columns/rows/value sizes); exceeding them is an explicit error.
//! - Supported storage classes: NULL, INTEGER, REAL, TEXT, BLOB.
//! - BLOB values are rendered in JSON as SQL-style hex strings: `"x'...'"` (lowercase hex).

pub mod agent_tool;
#[cfg(feature = "shell")]
pub mod shell;

pub use agent_tool::{agent_execute, inspect_for_agent, tool_manifest_json, AgentBudget};

pub const MAX_TABLES: usize = 16;
pub const MAX_COLUMNS: usize = 24;
pub const MAX_ROWS: usize = 16;
pub const MAX_NAME_LEN: usize = 64;
pub const MAX_TEXT_LEN: usize = 1024;
pub const MAX_SQL_LEN: usize = 4096;
pub const MAX_CELL_PAYLOAD: usize = 8192;
pub const MAX_RECORD_COLS: usize = 24;
pub const MAX_BTREE_DEPTH: usize = 16;
pub const MAX_JSON_OUT: usize = 256 * 1024;

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const PAGE_HEADER_OFFSET_DB: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidMagic,
    UnsupportedPageSize,
    UnsupportedEncoding,
    UnsupportedReadVersion,
    UnsupportedWriteVersion,
    ReservedSpaceUnsupported,
    FileTooSmall,
    UnexpectedEof,
    MalformedVarint,
    BadPageType(u8),
    BadCell,
    MalformedRecord,
    UnsupportedSerialType(i64),
    OverflowPayload,
    SchemaNotLoaded,
    UnknownTable,
    UnknownColumn,
    AmbiguousTable,
    AmbiguousColumn,
    AmbiguousAction,
    UnsupportedAction,
    MalformedCommand,
    MalformedFilter,
    UnsupportedJoin,
    TooManyTables,
    TooManyColumns,
    TooManyRows,
    NameTooLong,
    TextTooLong,
    SqlTooLong,
    PayloadTooLarge,
    BTreeDepthExceeded,
    BadSchemaSql,
    UnsupportedTableSql,
    IntegerOutOfRange,
    InvalidUtf8,
    OutputTooSmall,
    Internal(&'static str),
}

impl Error {
    pub fn phase(&self) -> &'static str {
        match self {
            Error::MalformedCommand
            | Error::MalformedFilter
            | Error::UnsupportedAction
            | Error::AmbiguousAction => "parse",
            Error::UnknownTable
            | Error::UnknownColumn
            | Error::AmbiguousTable
            | Error::AmbiguousColumn
            | Error::UnsupportedJoin
            | Error::TooManyTables
            | Error::TooManyColumns
            | Error::NameTooLong
            | Error::BadSchemaSql
            | Error::UnsupportedTableSql => "validate",
            _ => "execute",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Error::InvalidMagic => "invalid SQLite magic header",
            Error::UnsupportedPageSize => "unsupported or invalid page size",
            Error::UnsupportedEncoding => "unsupported database encoding (only UTF-8 is supported)",
            Error::UnsupportedReadVersion => "unsupported read version",
            Error::UnsupportedWriteVersion => "unsupported write version (WAL/unsupported mode)",
            Error::ReservedSpaceUnsupported => "databases with reserved page space are unsupported",
            Error::FileTooSmall => "database file is too small",
            Error::UnexpectedEof => "unexpected end of file / out-of-bounds read",
            Error::MalformedVarint => "malformed SQLite varint",
            Error::BadPageType(_) => "unexpected b-tree page type",
            Error::BadCell => "malformed b-tree cell",
            Error::MalformedRecord => "malformed record payload",
            Error::UnsupportedSerialType(_) => "unsupported serial type",
            Error::OverflowPayload => "overflow payload pages are unsupported in v0",
            Error::SchemaNotLoaded => "sqlite_schema has not been loaded",
            Error::UnknownTable => "unknown table",
            Error::UnknownColumn => "unknown column",
            Error::AmbiguousTable => "ambiguous table prefix (input coercion ambiguity)",
            Error::AmbiguousColumn => "ambiguous column prefix (input coercion ambiguity)",
            Error::AmbiguousAction => "ambiguous action prefix (input coercion ambiguity)",
            Error::UnsupportedAction => "unsupported action (supported: select,schema,describe,rels,manual,check,plan,validate)",
            Error::MalformedCommand => "malformed command (expected t=<table|left+right>[,a=<action>][,f=<table>.<col><op><value>][,n=<limit>][,o=<offset>])",
            Error::MalformedFilter => "malformed filter (expected f=<table>.<column><op><value>, ops: ~ ~~ == <> < >)",
            Error::UnsupportedJoin => "unsupported join (only two-table inner equi-join on a unique declared foreign key is supported)",
            Error::TooManyTables => "too many tables (bounded capacity exceeded)",
            Error::TooManyColumns => "too many columns (bounded capacity exceeded)",
            Error::TooManyRows => "too many rows (bounded capacity exceeded)",
            Error::NameTooLong => "name is too long (bounded capacity exceeded)",
            Error::TextTooLong => "text/blob value is too long (bounded capacity exceeded)",
            Error::SqlTooLong => "schema SQL is too long (bounded capacity exceeded)",
            Error::PayloadTooLarge => "record payload is too large (bounded capacity exceeded)",
            Error::BTreeDepthExceeded => "b-tree depth exceeded fixed bound",
            Error::BadSchemaSql => "could not parse table schema SQL",
            Error::UnsupportedTableSql => "unsupported table schema SQL form",
            Error::IntegerOutOfRange => "integer value out of supported range",
            Error::InvalidUtf8 => "text value is not valid UTF-8",
            Error::OutputTooSmall => "output buffer is too small",
            Error::Internal(msg) => msg,
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BadPageType(t) => write!(f, "unexpected b-tree page type: 0x{t:02x}"),
            Error::UnsupportedSerialType(s) => write!(f, "unsupported serial type: {s}"),
            Error::Internal(msg) => f.write_str(msg),
            other => f.write_str(other.as_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Null,
    Integer(i64),
    Real(f64),
    Text(&'a str),
    Blob(&'a [u8]),
}

pub const MAX_DECL_TYPE_LEN: usize = 16;
pub const MAX_FKS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub name: [u8; MAX_NAME_LEN],
    pub len: usize,
    pub decl_type: [u8; MAX_DECL_TYPE_LEN],
    pub decl_type_len: usize,
    pub is_pk: bool,
    pub notnull: bool,
}

impl Column {
    pub const fn empty() -> Self {
        Self {
            name: [0; MAX_NAME_LEN],
            len: 0,
            decl_type: [0; MAX_DECL_TYPE_LEN],
            decl_type_len: 0,
            is_pk: false,
            notnull: false,
        }
    }

    pub fn as_str(&self) -> Result<&str, Error> {
        core::str::from_utf8(&self.name[..self.len]).map_err(|_| Error::InvalidUtf8)
    }

    pub fn decl_type_str(&self) -> &str {
        core::str::from_utf8(&self.decl_type[..self.decl_type_len]).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FkDef {
    pub from_col: [u8; MAX_NAME_LEN],
    pub from_col_len: usize,
    pub to_table: [u8; MAX_NAME_LEN],
    pub to_table_len: usize,
    pub to_col: [u8; MAX_NAME_LEN],
    pub to_col_len: usize,
    pub used: bool,
}

impl FkDef {
    pub const fn empty() -> Self {
        Self {
            from_col: [0; MAX_NAME_LEN],
            from_col_len: 0,
            to_table: [0; MAX_NAME_LEN],
            to_table_len: 0,
            to_col: [0; MAX_NAME_LEN],
            to_col_len: 0,
            used: false,
        }
    }

    pub fn from_col_str(&self) -> &str {
        core::str::from_utf8(&self.from_col[..self.from_col_len]).unwrap_or("")
    }
    pub fn to_table_str(&self) -> &str {
        core::str::from_utf8(&self.to_table[..self.to_table_len]).unwrap_or("")
    }
    pub fn to_col_str(&self) -> &str {
        core::str::from_utf8(&self.to_col[..self.to_col_len]).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TableDef {
    pub name: [u8; MAX_NAME_LEN],
    pub name_len: usize,
    pub root_page: u32,
    pub columns: [Column; MAX_COLUMNS],
    pub col_count: usize,
    pub rowid_alias_col: Option<usize>,
    pub fks: [FkDef; MAX_FKS],
    pub fk_count: usize,
    pub has_sql: bool,
    pub used: bool,
}

impl TableDef {
    pub const fn empty() -> Self {
        Self {
            name: [0; MAX_NAME_LEN],
            name_len: 0,
            root_page: 0,
            columns: [Column::empty(); MAX_COLUMNS],
            col_count: 0,
            rowid_alias_col: None,
            fks: [FkDef::empty(); MAX_FKS],
            fk_count: 0,
            has_sql: false,
            used: false,
        }
    }

    pub fn name_str(&self) -> Result<&str, Error> {
        core::str::from_utf8(&self.name[..self.name_len]).map_err(|_| Error::InvalidUtf8)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Schema {
    pub tables: [TableDef; MAX_TABLES],
    pub table_count: usize,
}

impl Schema {
    pub const fn empty() -> Self {
        Self {
            tables: [TableDef::empty(); MAX_TABLES],
            table_count: 0,
        }
    }

    pub fn find(&self, name: &str) -> Option<&TableDef> {
        self.tables[..self.table_count]
            .iter()
            .find(|t| t.used && t.name_str().ok() == Some(name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOp {
    Eq,       // ==
    Neq,      // <>
    Lt,       // <
    Gt,       // >
    StrEq,    // ~  exact string match (case sensitive)
    StrFuzzy, // ~~ fuzzy string match (ASCII case-insensitive substring)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterValue<'a> {
    Null,
    Integer(i64),
    Real(f64),
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter<'a> {
    pub table: &'a str,
    pub column: &'a str,
    pub op: FilterOp,
    pub value: FilterValue<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Command<'a> {
    pub table: &'a str,
    pub action: &'a str,
    pub filter: Option<Filter<'a>>,
    pub limit: Option<usize>,
    pub offset: usize,
}

fn resolve_action(input: &str) -> Result<&'static str, Error> {
    const ACTIONS: &[&str] = &[
        "select", "schema", "describe", "rels", "manual", "abi", "check", "plan", "validate",
        "hello", "help",
    ];
    // exact match first
    let mut i = 0usize;
    while i < ACTIONS.len() {
        if ACTIONS[i] == input {
            return Ok(ACTIONS[i]);
        }
        i += 1;
    }
    // unique prefix match
    let mut found: Option<&'static str> = None;
    let mut count: usize = 0;
    let mut j = 0usize;
    while j < ACTIONS.len() {
        if ACTIONS[j].starts_with(input) {
            found = Some(ACTIONS[j]);
            count += 1;
        }
        j += 1;
    }
    if count == 1 {
        return Ok(found.unwrap());
    }
    if count > 1 {
        return Err(Error::AmbiguousAction);
    }
    Err(Error::UnsupportedAction)
}

pub fn parse_command(input: &str) -> Result<Command<'_>, Error> {
    let input = input.trim();
    // Expected: [t=<table>[+<table2>],][a=<action>][,f=<table>.<column><op><value>][,n=<limit>][,o=<offset>]
    // a defaults to "select" when omitted (or "schema" only if explicitly set with no table? no: require explicit a=schema).
    let mut table: Option<&str> = None;
    let mut action: Option<&str> = None;
    let mut filter: Option<Filter<'_>> = None;
    let mut limit: Option<usize> = None;
    let mut offset: usize = 0;
    let parts = input.split(',');
    let mut count = 0;
    for part in parts {
        count += 1;
        if count > 8 {
            return Err(Error::MalformedCommand);
        }
        let part = part.trim();
        if let Some(v) = part.strip_prefix("t=") {
            table = Some(v.trim());
        } else if let Some(v) = part.strip_prefix("a=") {
            action = Some(v.trim());
        } else if let Some(v) = part.strip_prefix("f=") {
            filter = Some(parse_filter(v.trim())?);
        } else if let Some(v) = part.strip_prefix("n=") {
            limit = Some(parse_usize(v.trim())?);
        } else if let Some(v) = part.strip_prefix("o=") {
            offset = parse_usize(v.trim())?;
        } else {
            return Err(Error::MalformedCommand);
        }
    }
    let action_raw = action.unwrap_or("select");
    if action_raw.is_empty() {
        return Err(Error::MalformedCommand);
    }
    let action = resolve_action(action_raw)?;
    let table = match table {
        Some(t) if !t.is_empty() => t,
        _ => {
            if action == "schema"
                || action == "manual"
                || action == "abi"
                || action == "hello"
                || action == "help"
            {
                "_schema"
            } else {
                return Err(Error::MalformedCommand);
            }
        }
    };
    Ok(Command {
        table,
        action,
        filter,
        limit,
        offset,
    })
}

fn parse_usize(s: &str) -> Result<usize, Error> {
    if s.is_empty() {
        return Err(Error::MalformedCommand);
    }
    let mut n: usize = 0;
    for &b in s.as_bytes() {
        if !b.is_ascii_digit() {
            return Err(Error::MalformedCommand);
        }
        n = n
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as usize))
            .ok_or(Error::MalformedCommand)?;
    }
    Ok(n)
}

fn parse_filter(input: &str) -> Result<Filter<'_>, Error> {
    // Format: <table>.<column><op><value>
    // Operators (checked in this order): ~~  <>  ==  ~  <  >
    let (table, rest) = input.split_once('.').ok_or(Error::MalformedFilter)?;
    let table = table.trim();
    if table.is_empty() || rest.is_empty() {
        return Err(Error::MalformedFilter);
    }

    // Find operator boundary: column name is the leading identifier chars.
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphanumeric() || c == b'_' {
            i += 1;
        } else {
            break;
        }
    }
    if i == 0 || i >= bytes.len() {
        return Err(Error::MalformedFilter);
    }
    let column = &rest[..i];
    let op_and_value = &rest[i..];

    let (op, raw_value) = if let Some(v) = op_and_value.strip_prefix("~~") {
        (FilterOp::StrFuzzy, v)
    } else if let Some(v) = op_and_value.strip_prefix("<>") {
        (FilterOp::Neq, v)
    } else if let Some(v) = op_and_value.strip_prefix("==") {
        (FilterOp::Eq, v)
    } else if let Some(v) = op_and_value.strip_prefix('~') {
        (FilterOp::StrEq, v)
    } else if let Some(v) = op_and_value.strip_prefix('<') {
        (FilterOp::Lt, v)
    } else if let Some(v) = op_and_value.strip_prefix('>') {
        (FilterOp::Gt, v)
    } else {
        return Err(Error::MalformedFilter);
    };

    let raw_value = raw_value.trim();
    let value = parse_filter_value(raw_value, op)?;
    Ok(Filter {
        table,
        column,
        op,
        value,
    })
}

fn parse_filter_value(raw: &str, op: FilterOp) -> Result<FilterValue<'_>, Error> {
    // For string operators, RHS is always treated as raw TEXT.
    match op {
        FilterOp::StrEq | FilterOp::StrFuzzy => return Ok(FilterValue::Text(raw)),
        _ => {}
    }
    // For value operators: NULL literal, integer, real, else TEXT.
    if raw == "NULL" || raw == "null" {
        return Ok(FilterValue::Null);
    }
    // integer (optional leading '-')
    if is_integer_literal(raw) {
        if let Ok(v) = parse_i64(raw) {
            return Ok(FilterValue::Integer(v));
        }
    }
    // real (simple decimal)
    if is_real_literal(raw) {
        if let Ok(v) = parse_f64_simple(raw) {
            return Ok(FilterValue::Real(v));
        }
    }
    // Fallback: treat as TEXT literal (raw string). This keeps the command simple.
    Ok(FilterValue::Text(raw))
}

fn is_integer_literal(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = 0usize;
    if b[i] == b'-' {
        i += 1;
        if i >= b.len() {
            return false;
        }
    }
    let mut saw = false;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            return false;
        }
        saw = true;
        i += 1;
    }
    saw
}

fn is_real_literal(s: &str) -> bool {
    // Accept simple decimal like 1.0, -2.5, .5, 1.
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = 0usize;
    if b[i] == b'-' {
        i += 1;
        if i >= b.len() {
            return false;
        }
    }
    let mut saw_digit = false;
    let mut saw_dot = false;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            saw_digit = true;
        } else if c == b'.' && !saw_dot {
            saw_dot = true;
        } else {
            return false;
        }
        i += 1;
    }
    saw_digit && saw_dot
}

fn parse_i64(s: &str) -> Result<i64, Error> {
    let b = s.as_bytes();
    if b.is_empty() {
        return Err(Error::MalformedFilter);
    }
    let mut i = 0usize;
    let neg = b[0] == b'-';
    if neg {
        i += 1;
    }
    if i >= b.len() {
        return Err(Error::MalformedFilter);
    }
    let mut acc: i64 = 0;
    while i < b.len() {
        let d = (b[i] - b'0') as i64;
        acc = acc
            .checked_mul(10)
            .and_then(|v| v.checked_add(d))
            .ok_or(Error::MalformedFilter)?;
        i += 1;
    }
    if neg {
        acc = acc.checked_neg().ok_or(Error::MalformedFilter)?;
    }
    Ok(acc)
}

fn parse_f64_simple(s: &str) -> Result<f64, Error> {
    // Simple deterministic decimal parser (no exponent). Sufficient for bounded v0.
    let b = s.as_bytes();
    if b.is_empty() {
        return Err(Error::MalformedFilter);
    }
    let mut i = 0usize;
    let neg = b[0] == b'-';
    if neg {
        i += 1;
    }
    let mut int_part: f64 = 0.0;
    let mut frac_part: f64 = 0.0;
    let mut frac_scale: f64 = 1.0;
    let mut saw_dot = false;
    let mut saw_digit = false;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            saw_digit = true;
            let d = (c - b'0') as f64;
            if !saw_dot {
                int_part = int_part * 10.0 + d;
            } else {
                frac_scale *= 10.0;
                frac_part = frac_part * 10.0 + d;
            }
        } else if c == b'.' && !saw_dot {
            saw_dot = true;
        } else {
            return Err(Error::MalformedFilter);
        }
        i += 1;
    }
    if !saw_digit {
        return Err(Error::MalformedFilter);
    }
    let mut v = int_part + (frac_part / frac_scale);
    if neg {
        v = -v;
    }
    Ok(v)
}

#[derive(Clone, Copy, Debug)]
pub struct DbHeader {
    pub page_size: u32,
    pub usable_size: u32,
    pub page_count: u32,
    pub text_encoding: u32,
}

pub fn read_db_header(db: &[u8]) -> Result<DbHeader, Error> {
    if db.len() < 100 {
        return Err(Error::FileTooSmall);
    }
    if &db[0..16] != SQLITE_MAGIC.as_slice() {
        return Err(Error::InvalidMagic);
    }
    let page_size_raw = read_u16_be(db, 16)? as u32;
    let page_size = match page_size_raw {
        1 => 65536,
        n if n >= 512 && n.is_power_of_two() => n,
        _ => return Err(Error::UnsupportedPageSize),
    };
    let write_version = db[18];
    let read_version = db[19];
    if write_version == 2 || read_version == 2 {
        return Err(Error::UnsupportedWriteVersion);
    }
    if write_version != 1 || read_version != 1 {
        // be strict for v0
        return Err(Error::UnsupportedReadVersion);
    }
    let reserved = db[20] as u32;
    let usable_size = page_size - reserved;
    if usable_size < 480 {
        return Err(Error::UnsupportedPageSize);
    }
    // payload fractions / leaf payload max checks at 21..24 are standard; skip strictness.
    let page_count = read_u32_be(db, 28)?;
    let encoding = read_u32_be(db, 56)?;
    if encoding != 1 {
        return Err(Error::UnsupportedEncoding);
    }
    Ok(DbHeader {
        page_size,
        usable_size,
        page_count,
        text_encoding: encoding,
    })
}

fn read_u16_be(buf: &[u8], off: usize) -> Result<u16, Error> {
    let s = buf.get(off..off + 2).ok_or(Error::UnexpectedEof)?;
    Ok(u16::from_be_bytes([s[0], s[1]]))
}

fn read_u32_be(buf: &[u8], off: usize) -> Result<u32, Error> {
    let s = buf.get(off..off + 4).ok_or(Error::UnexpectedEof)?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i8_be(buf: &[u8], off: usize) -> Result<i8, Error> {
    let b = *buf.get(off).ok_or(Error::UnexpectedEof)?;
    Ok(b as i8)
}

fn read_i16_be(buf: &[u8], off: usize) -> Result<i16, Error> {
    let s = buf.get(off..off + 2).ok_or(Error::UnexpectedEof)?;
    Ok(i16::from_be_bytes([s[0], s[1]]))
}

fn read_i24_be(buf: &[u8], off: usize) -> Result<i32, Error> {
    let s = buf.get(off..off + 3).ok_or(Error::UnexpectedEof)?;
    let v = ((s[0] as i32) << 16) | ((s[1] as i32) << 8) | (s[2] as i32);
    // sign extend 24-bit
    let v = if (v & 0x80_0000) != 0 {
        v | !0xFF_FFFF
    } else {
        v
    };
    Ok(v)
}

fn read_i32_be(buf: &[u8], off: usize) -> Result<i32, Error> {
    let s = buf.get(off..off + 4).ok_or(Error::UnexpectedEof)?;
    Ok(i32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i48_be(buf: &[u8], off: usize) -> Result<i64, Error> {
    let s = buf.get(off..off + 6).ok_or(Error::UnexpectedEof)?;
    let v = ((s[0] as i64) << 40)
        | ((s[1] as i64) << 32)
        | ((s[2] as i64) << 24)
        | ((s[3] as i64) << 16)
        | ((s[4] as i64) << 8)
        | (s[5] as i64);
    let v = if (v & 0x8000_0000_0000) != 0 {
        v | !0xFFFF_FFFF_FFFF
    } else {
        v
    };
    Ok(v)
}

fn read_i64_be(buf: &[u8], off: usize) -> Result<i64, Error> {
    let s = buf.get(off..off + 8).ok_or(Error::UnexpectedEof)?;
    Ok(i64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn read_f64_be(buf: &[u8], off: usize) -> Result<f64, Error> {
    let bits = read_i64_be(buf, off)? as u64;
    Ok(f64::from_bits(bits))
}

/// Decodes a SQLite varint. Returns (value, bytes_consumed).
pub fn read_varint(buf: &[u8], off: usize) -> Result<(u64, usize), Error> {
    let mut value: u64 = 0;
    let mut i = 0usize;
    while i < 8 {
        let b = *buf.get(off + i).ok_or(Error::UnexpectedEof)?;
        value = (value << 7) | ((b & 0x7f) as u64);
        i += 1;
        if (b & 0x80) == 0 {
            return Ok((value, i));
        }
    }
    // 9th byte uses all 8 bits
    let b = *buf.get(off + 8).ok_or(Error::UnexpectedEof)?;
    value = (value << 8) | (b as u64);
    Ok((value, 9))
}

fn read_signed_varint(buf: &[u8], off: usize) -> Result<(i64, usize), Error> {
    let (v, n) = read_varint(buf, off)?;
    Ok((v as i64, n))
}

fn page_offset(header: &DbHeader, page_no: u32) -> Result<usize, Error> {
    if page_no == 0 {
        return Err(Error::BadCell);
    }
    let idx = (page_no - 1) as usize;
    let off = idx
        .checked_mul(header.page_size as usize)
        .ok_or(Error::UnexpectedEof)?;
    Ok(off)
}

fn page_slice<'a>(db: &'a [u8], header: &DbHeader, page_no: u32) -> Result<&'a [u8], Error> {
    let off = page_offset(header, page_no)?;
    let end = off
        .checked_add(header.page_size as usize)
        .ok_or(Error::UnexpectedEof)?;
    db.get(off..end).ok_or(Error::UnexpectedEof)
}

fn btree_page_header_offset(page_no: u32) -> usize {
    if page_no == 1 {
        PAGE_HEADER_OFFSET_DB
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug)]
struct BTreePageHeader {
    page_type: u8,
    cell_count: u16,
    right_most_pointer: u32, // only for interior
    header_len: usize,
}

fn parse_btree_page_header(page: &[u8], page_no: u32) -> Result<BTreePageHeader, Error> {
    let base = btree_page_header_offset(page_no);
    let p = page.get(base..).ok_or(Error::UnexpectedEof)?;
    if p.len() < 8 {
        return Err(Error::UnexpectedEof);
    }
    let page_type = p[0];
    let cell_count = u16::from_be_bytes([p[3], p[4]]);
    let _cell_content_raw = u16::from_be_bytes([p[5], p[6]]) as usize;
    // (0 means 65536) - not needed for scan but parsed for completeness.
    match page_type {
        0x0D => Ok(BTreePageHeader {
            page_type,
            cell_count,
            right_most_pointer: 0,
            header_len: 8,
        }),
        0x05 => {
            if p.len() < 12 {
                return Err(Error::UnexpectedEof);
            }
            let right_most = u32::from_be_bytes([p[8], p[9], p[10], p[11]]);
            Ok(BTreePageHeader {
                page_type,
                cell_count,
                right_most_pointer: right_most,
                header_len: 12,
            })
        }
        0x0A | 0x02 => Err(Error::BadPageType(page_type)),
        other => Err(Error::BadPageType(other)),
    }
}

fn cell_pointer(
    page: &[u8],
    page_no: u32,
    hdr: &BTreePageHeader,
    idx: usize,
) -> Result<usize, Error> {
    if idx >= hdr.cell_count as usize {
        return Err(Error::BadCell);
    }
    let base = btree_page_header_offset(page_no) + hdr.header_len;
    let off = base + idx * 2;
    let ptr = read_u16_be(page, off)? as usize;
    if ptr >= page.len() {
        return Err(Error::BadCell);
    }
    Ok(ptr)
}

#[allow(clippy::too_many_arguments)]
pub fn scan_table_rows<'a>(
    db: &'a [u8],
    header: &DbHeader,
    root_page: u32,
    col_count: usize,
    rowid_alias_col: Option<usize>,
    out: &mut QueryResult<'a>,
    offset: usize,
    limit: usize,
) -> Result<(), Error> {
    if root_page == 0 {
        return Err(Error::BadCell);
    }
    // fixed stack for DFS (in-order traversal)
    let mut stack: [(u32, u16, bool); MAX_BTREE_DEPTH] = [(0, 0, false); MAX_BTREE_DEPTH];
    let mut sp: usize = 0;
    stack[sp] = (root_page, 0, false);
    sp += 1;
    let mut seen: usize = 0;

    while sp > 0 {
        if out.row_count >= limit {
            break;
        }
        let (page_no, cell_idx, right_done) = stack[sp - 1];
        let page = page_slice(db, header, page_no)?;
        let bh = parse_btree_page_header(page, page_no)?;
        match bh.page_type {
            0x0D => {
                // leaf: emit all cells in order
                let mut i = cell_idx as usize;
                while i < bh.cell_count as usize {
                    stack[sp - 1].1 = (i as u16) + 1;
                    let ptr = cell_pointer(page, page_no, &bh, i)?;
                    let row =
                        decode_table_leaf_cell(db, header, page, ptr, col_count, rowid_alias_col)?;
                    if seen >= offset {
                        if out.row_count >= MAX_ROWS {
                            return Err(Error::TooManyRows);
                        }
                        if out.row_count < limit {
                            out.rows[out.row_count] = row;
                            out.row_count += 1;
                        }
                    }
                    seen += 1;
                    i += 1;
                    if out.row_count >= limit {
                        return Ok(());
                    }
                }
                sp -= 1;
            }
            0x05 => {
                let n = bh.cell_count as usize;
                let ci = cell_idx as usize;
                if ci < n {
                    let ptr = cell_pointer(page, page_no, &bh, ci)?;
                    let left_child = read_u32_be(page, ptr)?;
                    stack[sp - 1].1 = (ci as u16) + 1;
                    if sp >= MAX_BTREE_DEPTH {
                        return Err(Error::BTreeDepthExceeded);
                    }
                    stack[sp] = (left_child, 0, false);
                    sp += 1;
                } else if !right_done {
                    stack[sp - 1].2 = true;
                    let right = bh.right_most_pointer;
                    if right == 0 {
                        return Err(Error::BadCell);
                    }
                    if sp >= MAX_BTREE_DEPTH {
                        return Err(Error::BTreeDepthExceeded);
                    }
                    stack[sp] = (right, 0, false);
                    sp += 1;
                } else {
                    sp -= 1;
                }
            }
            _ => return Err(Error::BadPageType(bh.page_type)),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub values: [Value<'a>; MAX_COLUMNS],
    pub len: usize,
}

impl<'a> Row<'a> {
    pub const fn empty() -> Self {
        Self {
            values: [Value::Null; MAX_COLUMNS],
            len: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryResult<'a> {
    pub table: [u8; MAX_NAME_LEN],
    pub table_len: usize,
    pub action: [u8; 16],
    pub action_len: usize,
    pub columns: [Column; MAX_COLUMNS],
    pub col_count: usize,
    pub rows: [Row<'a>; MAX_ROWS],
    pub row_count: usize,
}

impl<'a> QueryResult<'a> {
    pub const fn empty() -> Self {
        Self {
            table: [0; MAX_NAME_LEN],
            table_len: 0,
            action: [0; 16],
            action_len: 0,
            columns: [Column::empty(); MAX_COLUMNS],
            col_count: 0,
            rows: [Row::empty(); MAX_ROWS],
            row_count: 0,
        }
    }

    pub fn table_str(&self) -> &str {
        core::str::from_utf8(&self.table[..self.table_len]).unwrap_or("")
    }

    pub fn action_str(&self) -> &str {
        core::str::from_utf8(&self.action[..self.action_len]).unwrap_or("")
    }
}

fn decode_table_leaf_cell<'a>(
    db: &'a [u8],
    header: &DbHeader,
    page: &'a [u8],
    cell_ptr: usize,
    col_count: usize,
    rowid_alias_col: Option<usize>,
) -> Result<Row<'a>, Error> {
    if cell_ptr >= page.len() {
        return Err(Error::BadCell);
    }
    let (payload_len_u64, n1) = read_varint(page, cell_ptr)?;
    let (rowid, n2) = read_signed_varint(page, cell_ptr + n1)?;
    let payload_len = usize::try_from(payload_len_u64).map_err(|_| Error::PayloadTooLarge)?;
    let header_and_payload_off = cell_ptr + n1 + n2;

    // Check for overflow
    let usable = header.usable_size as usize;
    let max_local = usable.saturating_sub(35);
    let min_local = ((usable.saturating_sub(12)) * 32 / 255).saturating_sub(23);
    let (local_len, has_overflow) = if payload_len <= max_local {
        (payload_len, false)
    } else {
        let mut m = min_local + ((payload_len - min_local) % (usable.saturating_sub(4)));
        if m > max_local {
            m = min_local;
        }
        (m, payload_len > m)
    };
    if has_overflow {
        return Err(Error::OverflowPayload);
    }
    if payload_len > MAX_CELL_PAYLOAD {
        return Err(Error::PayloadTooLarge);
    }

    let local_end = header_and_payload_off
        .checked_add(local_len)
        .ok_or(Error::BadCell)?;
    let payload = page
        .get(header_and_payload_off..local_end)
        .ok_or(Error::BadCell)?;

    decode_record_into_row(db, payload, col_count, rowid_alias_col, rowid)
}

fn decode_record_into_row<'a>(
    _db: &'a [u8],
    payload: &'a [u8],
    expected_cols: usize,
    rowid_alias_col: Option<usize>,
    rowid: i64,
) -> Result<Row<'a>, Error> {
    if payload.is_empty() {
        return Err(Error::MalformedRecord);
    }
    let (header_size_u64, h0) = read_varint(payload, 0)?;
    let header_size = usize::try_from(header_size_u64).map_err(|_| Error::MalformedRecord)?;
    if header_size > payload.len() || header_size < h0 {
        return Err(Error::MalformedRecord);
    }

    // Read serial types
    let mut serials: [i64; MAX_RECORD_COLS] = [0; MAX_RECORD_COLS];
    let mut col_count: usize = 0;
    let mut pos = h0;
    while pos < header_size {
        if col_count >= MAX_RECORD_COLS {
            return Err(Error::TooManyColumns);
        }
        let (stype, n) = read_signed_varint(payload, pos)?;
        serials[col_count] = stype;
        col_count += 1;
        pos += n;
    }
    if pos != header_size {
        return Err(Error::MalformedRecord);
    }
    if col_count > MAX_COLUMNS {
        return Err(Error::TooManyColumns);
    }
    // The record may have fewer columns than table definition (SQLite allows this) or more.
    // Missing declared columns remain NULL.
    let mut row = Row::empty();
    let mut data_pos = header_size;
    let mut i = 0usize;
    while i < col_count {
        let (value, consumed) = decode_serial_value(payload, data_pos, serials[i])?;
        if i < MAX_COLUMNS {
            row.values[i] = value;
        }
        data_pos += consumed;
        i += 1;
    }
    if data_pos != payload.len() {
        return Err(Error::MalformedRecord);
    }
    let final_cols = if expected_cols > col_count {
        expected_cols
    } else {
        col_count
    };
    if final_cols > MAX_COLUMNS {
        return Err(Error::TooManyColumns);
    }
    let keep_cols = if expected_cols == 0 {
        col_count
    } else {
        expected_cols
    };
    if keep_cols > MAX_COLUMNS {
        return Err(Error::TooManyColumns);
    }
    row.len = keep_cols;

    // INTEGER PRIMARY KEY rowid alias: if the record stores NULL for the alias column,
    // expose the rowid value (SQLite semantics).
    if let Some(alias_col) = rowid_alias_col {
        if alias_col < row.len {
            if let Value::Null = row.values[alias_col] {
                row.values[alias_col] = Value::Integer(rowid);
            }
        }
    }
    Ok(row)
}

fn decode_serial_value<'a>(
    payload: &'a [u8],
    pos: usize,
    serial: i64,
) -> Result<(Value<'a>, usize), Error> {
    match serial {
        0 => Ok((Value::Null, 0)),
        1 => {
            let v = read_i8_be(payload, pos)? as i64;
            Ok((Value::Integer(v), 1))
        }
        2 => {
            let v = read_i16_be(payload, pos)? as i64;
            Ok((Value::Integer(v), 2))
        }
        3 => {
            let v = read_i24_be(payload, pos)? as i64;
            Ok((Value::Integer(v), 3))
        }
        4 => {
            let v = read_i32_be(payload, pos)? as i64;
            Ok((Value::Integer(v), 4))
        }
        5 => {
            let v = read_i48_be(payload, pos)?;
            Ok((Value::Integer(v), 6))
        }
        6 => {
            let v = read_i64_be(payload, pos)?;
            Ok((Value::Integer(v), 8))
        }
        7 => {
            let v = read_f64_be(payload, pos)?;
            Ok((Value::Real(v), 8))
        }
        8 => Ok((Value::Integer(0), 0)),
        9 => Ok((Value::Integer(1), 0)),
        10 | 11 => Err(Error::UnsupportedSerialType(serial)),
        n if n >= 12 && n % 2 == 0 => {
            let len = ((n - 12) / 2) as usize;
            let bytes = payload.get(pos..pos + len).ok_or(Error::UnexpectedEof)?;
            if len > MAX_TEXT_LEN {
                return Err(Error::TextTooLong);
            }
            Ok((Value::Blob(bytes), len))
        }
        n if n >= 13 && n % 2 == 1 => {
            let len = ((n - 13) / 2) as usize;
            let bytes = payload.get(pos..pos + len).ok_or(Error::UnexpectedEof)?;
            let s = core::str::from_utf8(bytes).map_err(|_| Error::InvalidUtf8)?;
            if len > MAX_TEXT_LEN {
                return Err(Error::TextTooLong);
            }
            Ok((Value::Text(s), len))
        }
        _ => Err(Error::UnsupportedSerialType(serial)),
    }
}

fn copy_name(dst: &mut [u8; MAX_NAME_LEN], name: &str) -> Result<usize, Error> {
    let bytes = name.as_bytes();
    if bytes.len() > MAX_NAME_LEN {
        return Err(Error::NameTooLong);
    }
    dst[..bytes.len()].copy_from_slice(bytes);
    // zero rest not necessary but nice
    let mut i = bytes.len();
    while i < MAX_NAME_LEN {
        dst[i] = 0;
        i += 1;
    }
    Ok(bytes.len())
}

fn copy_action(dst: &mut [u8; 16], name: &str) -> Result<usize, Error> {
    let bytes = name.as_bytes();
    if bytes.len() > 16 {
        return Err(Error::MalformedCommand);
    }
    dst[..bytes.len()].copy_from_slice(bytes);
    let mut i = bytes.len();
    while i < 16 {
        dst[i] = 0;
        i += 1;
    }
    Ok(bytes.len())
}

pub fn load_schema(db: &[u8]) -> Result<Schema, Error> {
    let header = read_db_header(db)?;
    let mut schema = Schema::empty();
    let mut offset: usize = 0;
    loop {
        let mut tmp = QueryResult::empty();
        scan_table_rows(db, &header, 1, 5, None, &mut tmp, offset, MAX_ROWS)?;
        if tmp.row_count == 0 {
            break;
        }
        let got = tmp.row_count;
        let mut i = 0usize;
        while i < tmp.row_count {
            let row = &tmp.rows[i];
            if row.len < 5 {
                i += 1;
                continue;
            }
            let type_name = match row.values[0] {
                Value::Text(s) => s,
                _ => {
                    i += 1;
                    continue;
                }
            };
            if type_name != "table" {
                i += 1;
                continue;
            }
            let name = match row.values[1] {
                Value::Text(s) => s,
                _ => {
                    i += 1;
                    continue;
                }
            };
            if name.starts_with("sqlite_") {
                i += 1;
                continue;
            }
            let root_page = match row.values[3] {
                Value::Integer(v) if v > 0 && v <= u32::MAX as i64 => v as u32,
                _ => {
                    i += 1;
                    continue;
                }
            };
            let sql = match row.values[4] {
                Value::Text(s) => s,
                _ => {
                    i += 1;
                    continue;
                }
            };

            if schema.table_count >= MAX_TABLES {
                return Err(Error::TooManyTables);
            }
            let mut t = TableDef::empty();
            t.name_len = copy_name(&mut t.name, name)?;
            t.root_page = root_page;
            t.has_sql = !sql.is_empty();
            parse_create_table_columns(sql, &mut t)?;
            t.used = true;
            schema.tables[schema.table_count] = t;
            schema.table_count += 1;
            i += 1;
        }
        offset += got;
        if got < MAX_ROWS {
            break;
        }
    }
    Ok(schema)
}

fn strip_sql_comments(src: &str, out: &mut [u8; MAX_SQL_LEN]) -> Result<usize, Error> {
    let b = src.as_bytes();
    let mut i: usize = 0;
    let mut o: usize = 0;
    while i < b.len() {
        if o >= MAX_SQL_LEN {
            return Err(Error::SqlTooLong);
        }
        // line comment --
        if b[i] == b'-' && i + 1 < b.len() && b[i + 1] == b'-' {
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            // keep newline as space
            if i < b.len() {
                out[o] = b' ';
                o += 1;
                i += 1;
            }
            continue;
        }
        // block comment /* */
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < b.len() {
                i += 2;
            } else {
                i = b.len();
            }
            if o < MAX_SQL_LEN {
                out[o] = b' ';
                o += 1;
            }
            continue;
        }
        // string literal
        if b[i] == b'\'' {
            out[o] = b[i];
            o += 1;
            i += 1;
            while i < b.len() {
                if o >= MAX_SQL_LEN {
                    return Err(Error::SqlTooLong);
                }
                out[o] = b[i];
                o += 1;
                if b[i] == b'\'' {
                    if i + 1 < b.len() && b[i + 1] == b'\'' {
                        i += 1;
                        if o >= MAX_SQL_LEN {
                            return Err(Error::SqlTooLong);
                        }
                        out[o] = b[i];
                        o += 1;
                        i += 1;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // quoted ident
        if b[i] == b'"' {
            out[o] = b[i];
            o += 1;
            i += 1;
            while i < b.len() {
                if o >= MAX_SQL_LEN {
                    return Err(Error::SqlTooLong);
                }
                out[o] = b[i];
                o += 1;
                if b[i] == b'"' {
                    if i + 1 < b.len() && b[i + 1] == b'"' {
                        i += 1;
                        if o >= MAX_SQL_LEN {
                            return Err(Error::SqlTooLong);
                        }
                        out[o] = b[i];
                        o += 1;
                        i += 1;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        out[o] = b[i];
        o += 1;
        i += 1;
    }
    Ok(o)
}

fn parse_create_table_columns(sql: &str, out: &mut TableDef) -> Result<(), Error> {
    if sql.len() > MAX_SQL_LEN {
        return Err(Error::SqlTooLong);
    }
    let mut cleaned = [0u8; MAX_SQL_LEN];
    let cleaned_len = strip_sql_comments(sql, &mut cleaned)?;
    let sql_clean =
        core::str::from_utf8(&cleaned[..cleaned_len]).map_err(|_| Error::BadSchemaSql)?;
    // Find the opening paren for column list
    let bytes = sql_clean.as_bytes();
    let mut open: Option<usize> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            open = Some(i);
            break;
        }
        i += 1;
    }
    let open = open.ok_or(Error::BadSchemaSql)?;
    // Find matching closing paren (last top-level close)
    let mut depth: i32 = 0;
    let mut close: Option<usize> = None;
    let mut j = open;
    while j < bytes.len() {
        match bytes[j] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
                if depth < 0 {
                    return Err(Error::BadSchemaSql);
                }
            }
            b'\'' => {
                // skip string literal
                j += 1;
                while j < bytes.len() {
                    if bytes[j] == b'\'' {
                        // escaped '' ?
                        if j + 1 < bytes.len() && bytes[j + 1] == b'\'' {
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                }
            }
            b'"' => {
                j += 1;
                while j < bytes.len() {
                    if bytes[j] == b'"' {
                        if j + 1 < bytes.len() && bytes[j + 1] == b'"' {
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                }
            }
            _ => {}
        }
        j += 1;
    }
    let close = close.ok_or(Error::BadSchemaSql)?;
    let inner = &sql_clean[open + 1..close];

    // Split by top-level commas
    let mut start = 0usize;
    let mut depth2: i32 = 0;
    let mut k = 0usize;
    let inner_bytes = inner.as_bytes();
    while k <= inner_bytes.len() {
        let at_end = k == inner_bytes.len();
        let is_comma = !at_end && inner_bytes[k] == b',' && depth2 == 0;
        if at_end || is_comma {
            let part = inner[start..k].trim();
            if !part.is_empty() {
                maybe_add_column_def(part, out)?;
            }
            start = k + 1;
            if at_end {
                break;
            }
        } else {
            match inner_bytes[k] {
                b'(' => depth2 += 1,
                b')' => {
                    depth2 -= 1;
                    if depth2 < 0 {
                        return Err(Error::BadSchemaSql);
                    }
                }
                b'\'' => {
                    k += 1;
                    while k < inner_bytes.len() {
                        if inner_bytes[k] == b'\'' {
                            if k + 1 < inner_bytes.len() && inner_bytes[k + 1] == b'\'' {
                                k += 2;
                                continue;
                            }
                            break;
                        }
                        k += 1;
                    }
                }
                b'"' => {
                    k += 1;
                    while k < inner_bytes.len() {
                        if inner_bytes[k] == b'"' {
                            if k + 1 < inner_bytes.len() && inner_bytes[k + 1] == b'"' {
                                k += 2;
                                continue;
                            }
                            break;
                        }
                        k += 1;
                    }
                }
                _ => {}
            }
        }
        k += 1;
    }

    if out.col_count == 0 {
        return Err(Error::BadSchemaSql);
    }
    Ok(())
}

fn copy_name_buf(dst: &mut [u8; MAX_NAME_LEN], name: &str) -> Result<usize, Error> {
    let bytes = name.as_bytes();
    if bytes.len() > MAX_NAME_LEN {
        return Err(Error::NameTooLong);
    }
    dst[..bytes.len()].copy_from_slice(bytes);
    let mut i = bytes.len();
    while i < MAX_NAME_LEN {
        dst[i] = 0;
        i += 1;
    }
    Ok(bytes.len())
}

fn copy_decl_type(dst: &mut [u8; MAX_DECL_TYPE_LEN], name: &str) -> usize {
    let bytes = name.as_bytes();
    let n = if bytes.len() > MAX_DECL_TYPE_LEN {
        MAX_DECL_TYPE_LEN
    } else {
        bytes.len()
    };
    let mut i = 0usize;
    while i < n {
        dst[i] = bytes[i];
        i += 1;
    }
    while i < MAX_DECL_TYPE_LEN {
        dst[i] = 0;
        i += 1;
    }
    n
}

fn maybe_add_column_def(part: &str, out: &mut TableDef) -> Result<(), Error> {
    let trimmed = part.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    // Skip table-level constraints (but capture table-level FOREIGN KEY / PRIMARY KEY)
    let first = first_ident(trimmed).ok_or(Error::BadSchemaSql)?;
    if eq_ignore_ascii_case(first, "FOREIGN") {
        // table-level: FOREIGN KEY (col) REFERENCES table(col)
        parse_table_level_fk(trimmed, out)?;
        return Ok(());
    }
    if eq_ignore_ascii_case(first, "PRIMARY") {
        mark_table_level_pk(trimmed, out);
        return Ok(());
    }
    if is_table_constraint_keyword(first) {
        return Ok(());
    }
    // first is the column name (possibly quoted)
    let name = normalize_ident_token(first);
    if name.is_empty() {
        return Err(Error::BadSchemaSql);
    }
    if out.col_count >= MAX_COLUMNS {
        return Err(Error::TooManyColumns);
    }
    let col_index = out.col_count;
    let col = &mut out.columns[col_index];
    col.len = copy_name(&mut col.name, name)?;
    out.col_count += 1;

    let rest = trimmed[first.len()..].trim();
    // declared type: first ident token if present and not a constraint keyword
    if let Some(tok) = first_ident(rest) {
        let tnorm = normalize_ident_token(tok);
        if !is_column_constraint_keyword(tnorm) {
            col.decl_type_len = copy_decl_type(&mut col.decl_type, tnorm);
        }
    }
    col.is_pk = contains_keyword(rest, "PRIMARY") && contains_keyword(rest, "KEY");
    col.notnull = contains_keyword(rest, "NOT") && contains_keyword(rest, "NULL");

    if is_integer_primary_key_alias(rest) {
        if out.rowid_alias_col.is_none() {
            out.rowid_alias_col = Some(col_index);
        } else {
            out.rowid_alias_col = None;
        }
    }

    // inline REFERENCES table(col)
    parse_inline_fk(name, rest, out)?;
    Ok(())
}

fn is_column_constraint_keyword(tok: &str) -> bool {
    eq_ignore_ascii_case(tok, "PRIMARY")
        || eq_ignore_ascii_case(tok, "NOT")
        || eq_ignore_ascii_case(tok, "NULL")
        || eq_ignore_ascii_case(tok, "UNIQUE")
        || eq_ignore_ascii_case(tok, "CHECK")
        || eq_ignore_ascii_case(tok, "DEFAULT")
        || eq_ignore_ascii_case(tok, "REFERENCES")
        || eq_ignore_ascii_case(tok, "CONSTRAINT")
        || eq_ignore_ascii_case(tok, "COLLATE")
}

fn parse_inline_fk(from_col: &str, rest: &str, out: &mut TableDef) -> Result<(), Error> {
    // Look for REFERENCES
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        // word boundary match for REFERENCES
        if i + 10 <= bytes.len() {
            let before_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let after_ok = i + 10 == bytes.len() || !is_ident_char(bytes[i + 10]);
            if before_ok && after_ok {
                let mut ok = true;
                let kw = b"references";
                let mut k = 0usize;
                while k < 10 {
                    if bytes[i + k].to_ascii_lowercase() != kw[k] {
                        ok = false;
                        break;
                    }
                    k += 1;
                }
                if ok {
                    let tail = rest[i + 10..].trim();
                    return parse_references_target(from_col, tail, out);
                }
            }
        }
        i += 1;
    }
    Ok(())
}

fn mark_table_level_pk(def: &str, out: &mut TableDef) {
    // best-effort: PRIMARY KEY (col1, col2, ...)
    let bytes = def.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] != b'(' {
        i += 1;
    }
    if i >= bytes.len() {
        return;
    }
    i += 1;
    let start = i;
    while i < bytes.len() && bytes[i] != b')' {
        i += 1;
    }
    if i > bytes.len() {
        return;
    }
    let inner = &def[start..i];
    // split by commas
    let mut part_start = 0usize;
    let mut k = 0usize;
    let ib = inner.as_bytes();
    while k <= ib.len() {
        if k == ib.len() || ib[k] == b',' {
            let part = inner[part_start..k].trim();
            if let Some(tok) = first_ident(part) {
                let name = normalize_ident_token(tok);
                let mut c = 0usize;
                while c < out.col_count {
                    if out.columns[c].as_str().ok() == Some(name) {
                        out.columns[c].is_pk = true;
                        break;
                    }
                    c += 1;
                }
            }
            part_start = k + 1;
        }
        k += 1;
    }
}

fn parse_table_level_fk(def: &str, out: &mut TableDef) -> Result<(), Error> {
    // FOREIGN KEY (from_col) REFERENCES to_table(to_col)
    // very small best-effort parser
    let lower = def.as_bytes();
    // find '(' after FOREIGN KEY
    let mut i = 0usize;
    while i < lower.len() && lower[i] != b'(' {
        i += 1;
    }
    if i >= lower.len() {
        return Ok(());
    }
    i += 1;
    let start = i;
    while i < lower.len() && lower[i] != b')' {
        i += 1;
    }
    if i >= lower.len() {
        return Ok(());
    }
    let from_col = def[start..i].trim();
    let from_col = normalize_ident_token(first_ident(from_col).unwrap_or(from_col));
    // find REFERENCES
    let rest = &def[i + 1..];
    let rb = rest.as_bytes();
    let mut j = 0usize;
    while j < rb.len() {
        if j + 10 <= rb.len() {
            let before_ok = j == 0 || !is_ident_char(rb[j - 1]);
            let after_ok = j + 10 == rb.len() || !is_ident_char(rb[j + 10]);
            if before_ok && after_ok {
                let mut ok = true;
                let kw = b"references";
                let mut k = 0usize;
                while k < 10 {
                    if rb[j + k].to_ascii_lowercase() != kw[k] {
                        ok = false;
                        break;
                    }
                    k += 1;
                }
                if ok {
                    let tail = rest[j + 10..].trim();
                    return parse_references_target(from_col, tail, out);
                }
            }
        }
        j += 1;
    }
    Ok(())
}

fn parse_references_target(from_col: &str, tail: &str, out: &mut TableDef) -> Result<(), Error> {
    // tail: table_name(col) [ON DELETE ...]
    let tbl_tok = match first_ident(tail) {
        Some(t) => t,
        None => return Ok(()),
    };
    let tbl_name = normalize_ident_token(tbl_tok);
    let after = tail[tbl_tok.len()..].trim();
    let mut to_col = from_col; // default if not specified
    if after.as_bytes().first() == Some(&b'(') {
        let ab = after.as_bytes();
        let mut i = 1usize;
        let start = i;
        while i < ab.len() && ab[i] != b')' {
            i += 1;
        }
        if i < ab.len() {
            let inner = after[start..i].trim();
            if let Some(tok) = first_ident(inner) {
                to_col = normalize_ident_token(tok);
            }
        }
    }
    if out.fk_count >= MAX_FKS {
        return Ok(()); // bounded: drop extra FKs silently? better explicit but keep simple
    }
    let fk = &mut out.fks[out.fk_count];
    fk.from_col_len = copy_name_buf(&mut fk.from_col, from_col)?;
    fk.to_table_len = copy_name_buf(&mut fk.to_table, tbl_name)?;
    fk.to_col_len = copy_name_buf(&mut fk.to_col, to_col)?;
    fk.used = true;
    out.fk_count += 1;
    Ok(())
}

fn is_integer_primary_key_alias(col_def_rest: &str) -> bool {
    // collect ascii words for simple matching
    // check for "PRIMARY" and "KEY"
    let has_primary = contains_keyword(col_def_rest, "PRIMARY");
    let has_key = contains_keyword(col_def_rest, "KEY");
    if !has_primary || !has_key {
        return false;
    }
    // type is the first token(s) of col_def_rest; look for INT in the type name.
    // e.g. "INTEGER PRIMARY KEY", "INT PRIMARY KEY", "integer"
    // Take the first identifier token as the type name candidate.
    if let Some(tok) = first_ident(col_def_rest) {
        let t = normalize_ident_token(tok);
        if contains_ascii_case_insensitive(t, "INT") {
            return true;
        }
    }
    false
}

fn contains_keyword(haystack: &str, needle: &str) -> bool {
    // word-boundary-ish match for ASCII keywords
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return false;
    }
    let mut i = 0usize;
    while i + nb.len() <= hb.len() {
        // boundary before
        let before_ok = i == 0 || !is_ident_char(hb[i - 1]);
        let after_ok = i + nb.len() == hb.len() || !is_ident_char(hb[i + nb.len()]);
        if before_ok && after_ok {
            let mut ok = true;
            let mut j = 0usize;
            while j < nb.len() {
                if !hb[i + j].eq_ignore_ascii_case(&nb[j]) {
                    ok = false;
                    break;
                }
                j += 1;
            }
            if ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return false;
    }
    let mut i = 0usize;
    while i + nb.len() <= hb.len() {
        let mut ok = true;
        let mut j = 0usize;
        while j < nb.len() {
            if !hb[i + j].eq_ignore_ascii_case(&nb[j]) {
                ok = false;
                break;
            }
            j += 1;
        }
        if ok {
            return true;
        }
        i += 1;
    }
    false
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_table_constraint_keyword(tok: &str) -> bool {
    eq_ignore_ascii_case(tok, "PRIMARY")
        || eq_ignore_ascii_case(tok, "UNIQUE")
        || eq_ignore_ascii_case(tok, "CHECK")
        || eq_ignore_ascii_case(tok, "FOREIGN")
        || eq_ignore_ascii_case(tok, "CONSTRAINT")
}

fn eq_ignore_ascii_case(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    while i < ab.len() {
        if !ab[i].eq_ignore_ascii_case(&bb[i]) {
            return false;
        }
        i += 1;
    }
    true
}

fn first_ident(s: &str) -> Option<&str> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let b = s.as_bytes();
    match b[0] {
        b'"' => {
            let mut i = 1usize;
            while i < b.len() {
                if b[i] == b'"' {
                    if i + 1 < b.len() && b[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    return Some(&s[0..=i]);
                }
                i += 1;
            }
            None
        }
        b'`' => {
            let mut i = 1usize;
            while i < b.len() {
                if b[i] == b'`' {
                    return Some(&s[0..=i]);
                }
                i += 1;
            }
            None
        }
        b'[' => {
            let mut i = 1usize;
            while i < b.len() {
                if b[i] == b']' {
                    return Some(&s[0..=i]);
                }
                i += 1;
            }
            None
        }
        _ => {
            let mut i = 0usize;
            while i < b.len() {
                let c = b[i];
                let ok = c.is_ascii_alphanumeric() || c == b'_';
                if !ok {
                    break;
                }
                i += 1;
            }
            if i == 0 {
                None
            } else {
                Some(&s[0..i])
            }
        }
    }
}

fn normalize_ident_token(tok: &str) -> &str {
    let b = tok.as_bytes();
    if b.len() >= 2 && b[0] == b'"' && b[b.len() - 1] == b'"' {
        return &tok[1..tok.len() - 1];
    }
    if b.len() >= 2 && b[0] == b'`' && b[b.len() - 1] == b'`' {
        return &tok[1..tok.len() - 1];
    }
    if b.len() >= 2 && b[0] == b'[' && b[b.len() - 1] == b']' {
        return &tok[1..tok.len() - 1];
    }
    tok
}

fn scan_single_table<'a>(
    db: &'a [u8],
    header: &DbHeader,
    table: &TableDef,
    offset: usize,
    limit: usize,
) -> Result<QueryResult<'a>, Error> {
    let mut out = QueryResult::empty();
    out.col_count = table.col_count;
    out.columns = table.columns;
    scan_table_rows(
        db,
        header,
        table.root_page,
        table.col_count,
        table.rowid_alias_col,
        &mut out,
        offset,
        limit,
    )?;
    Ok(out)
}

fn col_name_eq(col: &Column, name: &str) -> bool {
    col.as_str().ok() == Some(name)
}

fn find_column_index(table: &TableDef, name: &str) -> Option<usize> {
    let mut i = 0usize;
    while i < table.col_count {
        if col_name_eq(&table.columns[i], name) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn resolve_table<'a>(schema: &'a Schema, input: &str) -> Result<&'a TableDef, Error> {
    // exact match first
    let mut i = 0usize;
    while i < schema.table_count {
        let t = &schema.tables[i];
        if t.used {
            if let Ok(name) = t.name_str() {
                if name == input {
                    return Ok(t);
                }
            }
        }
        i += 1;
    }
    // unique prefix match
    let mut found: Option<&'a TableDef> = None;
    let mut count: usize = 0;
    let mut j = 0usize;
    while j < schema.table_count {
        let t = &schema.tables[j];
        if t.used {
            if let Ok(name) = t.name_str() {
                if name.starts_with(input) {
                    found = Some(t);
                    count += 1;
                }
            }
        }
        j += 1;
    }
    if count == 1 {
        return Ok(found.unwrap());
    }
    if count > 1 {
        return Err(Error::AmbiguousTable);
    }
    Err(Error::UnknownTable)
}

fn resolve_column_index(table: &TableDef, input: &str) -> Result<usize, Error> {
    // exact match first
    let mut i = 0usize;
    while i < table.col_count {
        if col_name_eq(&table.columns[i], input) {
            return Ok(i);
        }
        i += 1;
    }
    // unique prefix match
    let mut found: Option<usize> = None;
    let mut count: usize = 0;
    let mut j = 0usize;
    while j < table.col_count {
        if let Ok(name) = table.columns[j].as_str() {
            if name.starts_with(input) {
                found = Some(j);
                count += 1;
            }
        }
        j += 1;
    }
    if count == 1 {
        return Ok(found.unwrap());
    }
    if count > 1 {
        return Err(Error::AmbiguousColumn);
    }
    Err(Error::UnknownColumn)
}

fn make_join_table_name_buf(
    left: &str,
    right: &str,
    buf: &mut [u8; MAX_NAME_LEN],
) -> Result<usize, Error> {
    let lb = left.as_bytes();
    let rb = right.as_bytes();
    let total = lb.len() + 1 + rb.len();
    if total > MAX_NAME_LEN {
        return Err(Error::NameTooLong);
    }
    let mut i = 0usize;
    while i < lb.len() {
        buf[i] = lb[i];
        i += 1;
    }
    buf[i] = b'+';
    i += 1;
    let mut j = 0usize;
    while j < rb.len() {
        buf[i] = rb[j];
        i += 1;
        j += 1;
    }
    Ok(total)
}

fn make_prefixed_column(table_name: &str, col_name: &str) -> Result<Column, Error> {
    let mut c = Column::empty();
    let mut n: usize = 0;
    let tb = table_name.as_bytes();
    let cb = col_name.as_bytes();
    if tb.len() + 1 + cb.len() > MAX_NAME_LEN {
        return Err(Error::NameTooLong);
    }
    while n < tb.len() {
        c.name[n] = tb[n];
        n += 1;
    }
    c.name[n] = b'.';
    n += 1;
    let mut j = 0usize;
    while j < cb.len() {
        c.name[n] = cb[j];
        n += 1;
        j += 1;
    }
    c.len = n;
    Ok(c)
}

fn value_as_text<'a>(v: &Value<'a>) -> Option<&'a str> {
    match v {
        Value::Text(s) => Some(s),
        _ => None,
    }
}

fn ascii_case_insensitive_contains(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    let mut i = 0usize;
    while i + n.len() <= h.len() {
        let mut ok = true;
        let mut j = 0usize;
        while j < n.len() {
            if !h[i + j].eq_ignore_ascii_case(&n[j]) {
                ok = false;
                break;
            }
            j += 1;
        }
        if ok {
            return true;
        }
        i += 1;
    }
    false
}

fn values_equal(left: &Value<'_>, right: &FilterValue<'_>) -> bool {
    match (left, right) {
        (Value::Null, FilterValue::Null) => true,
        (Value::Null, _) => false,
        (_, FilterValue::Null) => false,
        (Value::Integer(a), FilterValue::Integer(b)) => a == b,
        (Value::Real(a), FilterValue::Real(b)) => a == b,
        (Value::Integer(a), FilterValue::Real(b)) => (*a as f64) == *b,
        (Value::Real(a), FilterValue::Integer(b)) => *a == (*b as f64),
        (Value::Text(a), FilterValue::Text(b)) => a == b,
        _ => false,
    }
}

fn numeric_or_text_cmp(left: &Value<'_>, right: &FilterValue<'_>) -> Option<core::cmp::Ordering> {
    match (left, right) {
        (Value::Integer(a), FilterValue::Integer(b)) => Some(a.cmp(b)),
        (Value::Real(a), FilterValue::Real(b)) => a.partial_cmp(b),
        (Value::Integer(a), FilterValue::Real(b)) => (*a as f64).partial_cmp(b),
        (Value::Real(a), FilterValue::Integer(b)) => a.partial_cmp(&(*b as f64)),
        (Value::Text(a), FilterValue::Text(b)) => Some((*a).cmp(*b)),
        _ => None,
    }
}

fn row_matches_filter(row: &Row<'_>, col_index: usize, filter: &Filter<'_>) -> bool {
    if col_index >= row.len {
        return false;
    }
    let v = &row.values[col_index];
    match filter.op {
        FilterOp::StrEq => match (value_as_text(v), &filter.value) {
            (Some(s), FilterValue::Text(needle)) => s == *needle,
            _ => false,
        },
        FilterOp::StrFuzzy => match (value_as_text(v), &filter.value) {
            (Some(s), FilterValue::Text(needle)) => ascii_case_insensitive_contains(s, needle),
            _ => false,
        },
        FilterOp::Eq => values_equal(v, &filter.value),
        FilterOp::Neq => match (v, &filter.value) {
            (Value::Null, FilterValue::Null) => false,
            (Value::Null, _) => true,
            (_, FilterValue::Null) => true,
            _ => !values_equal(v, &filter.value),
        },
        FilterOp::Lt => matches!(
            numeric_or_text_cmp(v, &filter.value),
            Some(core::cmp::Ordering::Less)
        ),
        FilterOp::Gt => matches!(
            numeric_or_text_cmp(v, &filter.value),
            Some(core::cmp::Ordering::Greater)
        ),
    }
}

fn find_col_idx_in_result(out: &QueryResult<'_>, name: &str) -> Option<usize> {
    let mut i = 0usize;
    while i < out.col_count {
        if col_name_eq(&out.columns[i], name) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn apply_filter_single<'a>(
    out: QueryResult<'a>,
    table: &TableDef,
    filter: &Filter<'_>,
) -> Result<QueryResult<'a>, Error> {
    let table_name = table.name_str()?;
    if !(filter.table == table_name || table_name.starts_with(filter.table)) {
        return Err(Error::UnknownTable);
    }
    let col_idx = resolve_column_index(table, filter.column)?;
    let mut filtered = QueryResult::empty();
    filtered.table = out.table;
    filtered.table_len = out.table_len;
    filtered.action = out.action;
    filtered.action_len = out.action_len;
    filtered.columns = out.columns;
    filtered.col_count = out.col_count;
    let mut r = 0usize;
    while r < out.row_count {
        if row_matches_filter(&out.rows[r], col_idx, filter) {
            if filtered.row_count >= MAX_ROWS {
                return Err(Error::TooManyRows);
            }
            filtered.rows[filtered.row_count] = out.rows[r];
            filtered.row_count += 1;
        }
        r += 1;
    }
    Ok(filtered)
}

fn apply_offset_limit<'a>(
    out: QueryResult<'a>,
    offset: usize,
    limit: usize,
) -> Result<QueryResult<'a>, Error> {
    let mut r = QueryResult::empty();
    r.table = out.table;
    r.table_len = out.table_len;
    r.action = out.action;
    r.action_len = out.action_len;
    r.columns = out.columns;
    r.col_count = out.col_count;
    let mut i = offset;
    while i < out.row_count && r.row_count < limit {
        if r.row_count >= MAX_ROWS {
            return Err(Error::TooManyRows);
        }
        r.rows[r.row_count] = out.rows[i];
        r.row_count += 1;
        i += 1;
    }
    Ok(r)
}

fn find_join_pair(
    schema: &Schema,
    left: &TableDef,
    right: &TableDef,
) -> Result<(usize, usize), Error> {
    // Prefer explicit FK from left to right or right to left.
    // Return (left_col_idx, right_col_idx).
    let mut found: Option<(usize, usize)> = None;
    let mut ambiguous = false;
    // left -> right
    let mut i = 0usize;
    while i < left.fk_count {
        let fk = &left.fks[i];
        if fk.used && fk.to_table_str() == right.name_str()? {
            let lc = find_column_index(left, fk.from_col_str());
            let rc = find_column_index(right, fk.to_col_str());
            if let (Some(lc), Some(rc)) = (lc, rc) {
                if found.is_some() {
                    ambiguous = true;
                } else {
                    found = Some((lc, rc));
                }
            }
        }
        i += 1;
    }
    // right -> left
    let mut j = 0usize;
    while j < right.fk_count {
        let fk = &right.fks[j];
        if fk.used && fk.to_table_str() == left.name_str()? {
            let rc = find_column_index(right, fk.from_col_str());
            let lc = find_column_index(left, fk.to_col_str());
            if let (Some(lc), Some(rc)) = (lc, rc) {
                if let Some(prev) = found {
                    if prev != (lc, rc) {
                        ambiguous = true;
                    }
                } else {
                    found = Some((lc, rc));
                }
            }
        }
        j += 1;
    }
    let _ = schema;
    if ambiguous {
        return Err(Error::UnsupportedJoin);
    }
    found.ok_or(Error::UnsupportedJoin)
}

fn join_match(left_val: Value<'_>, right_val: Value<'_>) -> bool {
    match (left_val, right_val) {
        (Value::Integer(a), Value::Integer(b)) => a == b,
        (Value::Text(a), Value::Text(b)) => a == b,
        (Value::Real(a), Value::Real(b)) => a == b,
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_table_rows_into_join<'a>(
    db: &'a [u8],
    header: &DbHeader,
    table: &TableDef,
    left_row: &Row<'a>,
    left_col_count: usize,
    left_join_col: usize,
    right_join_col: usize,
    out: &mut QueryResult<'a>,
    filter: Option<&Filter<'_>>,
    filter_col_idx: Option<usize>,
    offset: &mut usize,
    limit: usize,
) -> Result<bool, Error> {
    // returns true if limit reached
    let root_page = table.root_page;
    if root_page == 0 {
        return Err(Error::BadCell);
    }
    let mut stack: [(u32, u16, bool); MAX_BTREE_DEPTH] = [(0, 0, false); MAX_BTREE_DEPTH];
    let mut sp: usize = 0;
    stack[sp] = (root_page, 0, false);
    sp += 1;
    while sp > 0 {
        if out.row_count >= limit {
            return Ok(true);
        }
        let (page_no, cell_idx, right_done) = stack[sp - 1];
        let page = page_slice(db, header, page_no)?;
        let bh = parse_btree_page_header(page, page_no)?;
        match bh.page_type {
            0x0D => {
                let mut i = cell_idx as usize;
                while i < bh.cell_count as usize {
                    stack[sp - 1].1 = (i as u16) + 1;
                    let ptr = cell_pointer(page, page_no, &bh, i)?;
                    let right_row = decode_table_leaf_cell(
                        db,
                        header,
                        page,
                        ptr,
                        table.col_count,
                        table.rowid_alias_col,
                    )?;
                    if join_match(
                        left_row.values[left_join_col],
                        right_row.values[right_join_col],
                    ) {
                        // build joined row
                        let mut joined = Row::empty();
                        let mut k = 0usize;
                        let mut cpy = 0usize;
                        while cpy < left_col_count {
                            joined.values[k] = left_row.values[cpy];
                            k += 1;
                            cpy += 1;
                        }
                        let mut cpy2 = 0usize;
                        while cpy2 < table.col_count {
                            joined.values[k] = right_row.values[cpy2];
                            k += 1;
                            cpy2 += 1;
                        }
                        joined.len = k;
                        let passes = match (filter, filter_col_idx) {
                            (Some(f), Some(ci)) => row_matches_filter(&joined, ci, f),
                            _ => true,
                        };
                        if passes {
                            if *offset > 0 {
                                *offset -= 1;
                            } else {
                                if out.row_count >= MAX_ROWS {
                                    return Err(Error::TooManyRows);
                                }
                                out.rows[out.row_count] = joined;
                                out.row_count += 1;
                                if out.row_count >= limit {
                                    return Ok(true);
                                }
                            }
                        }
                    }
                    i += 1;
                }
                sp -= 1;
            }
            0x05 => {
                let n = bh.cell_count as usize;
                let ci = cell_idx as usize;
                if ci < n {
                    let ptr = cell_pointer(page, page_no, &bh, ci)?;
                    let left_child = read_u32_be(page, ptr)?;
                    stack[sp - 1].1 = (ci as u16) + 1;
                    if sp >= MAX_BTREE_DEPTH {
                        return Err(Error::BTreeDepthExceeded);
                    }
                    stack[sp] = (left_child, 0, false);
                    sp += 1;
                } else if !right_done {
                    stack[sp - 1].2 = true;
                    let right_most = bh.right_most_pointer;
                    if right_most == 0 {
                        return Err(Error::BadCell);
                    }
                    if sp >= MAX_BTREE_DEPTH {
                        return Err(Error::BTreeDepthExceeded);
                    }
                    stack[sp] = (right_most, 0, false);
                    sp += 1;
                } else {
                    sp -= 1;
                }
            }
            _ => return Err(Error::BadPageType(bh.page_type)),
        }
    }
    Ok(false)
}

pub fn execute<'a>(db: &'a [u8], command: &str) -> Result<QueryResult<'a>, Error> {
    let cmd = parse_command(command)?;
    let schema = load_schema(db)?;
    let header = read_db_header(db)?;
    let limit = cmd.limit.unwrap_or(MAX_ROWS);
    let offset = cmd.offset;

    // Split table spec on '+' for a simple two-table join.
    let mut plus_parts = cmd.table.split('+');
    let left_name = plus_parts.next().unwrap_or("").trim();
    let right_name_opt = plus_parts.next().map(|s| s.trim());
    let extra = plus_parts.next();
    if left_name.is_empty() {
        return Err(Error::MalformedCommand);
    }
    if extra.is_some() {
        return Err(Error::UnsupportedJoin);
    }

    if let Some(right_name) = right_name_opt {
        if right_name.is_empty() {
            return Err(Error::MalformedCommand);
        }
        let left = resolve_table(&schema, left_name)?;
        let left_name = left.name_str()?;
        let right = resolve_table(&schema, right_name)?;
        let right_name = right.name_str()?;

        // resolve join columns: prefer explicit FK, fallback to legacy users+posts
        let (left_join_col, right_join_col) = if left_name == "users" && right_name == "posts" {
            let l = find_column_index(left, "id").ok_or(Error::UnknownColumn)?;
            let r = find_column_index(right, "user_id").ok_or(Error::UnknownColumn)?;
            (l, r)
        } else {
            find_join_pair(&schema, left, right)?
        };

        let mut out = QueryResult::empty();
        let mut tname_buf = [0u8; MAX_NAME_LEN];
        let tname_len = make_join_table_name_buf(left_name, right_name, &mut tname_buf)?;
        let tname =
            core::str::from_utf8(&tname_buf[..tname_len]).map_err(|_| Error::InvalidUtf8)?;
        out.table_len = copy_name(&mut out.table, tname)?;
        out.action_len = copy_action(&mut out.action, cmd.action)?;

        // Build prefixed columns: left then right
        let mut ci = 0usize;
        let mut li = 0usize;
        while li < left.col_count {
            if ci >= MAX_COLUMNS {
                return Err(Error::TooManyColumns);
            }
            let cname = left.columns[li].as_str()?;
            out.columns[ci] = make_prefixed_column(left_name, cname)?;
            ci += 1;
            li += 1;
        }
        let mut ri = 0usize;
        while ri < right.col_count {
            if ci >= MAX_COLUMNS {
                return Err(Error::TooManyColumns);
            }
            let cname = right.columns[ri].as_str()?;
            out.columns[ci] = make_prefixed_column(right_name, cname)?;
            ci += 1;
            ri += 1;
        }
        out.col_count = ci;

        // validate filter up front (resolve table/column prefixes)
        let mut filter_col_idx: Option<usize> = None;
        if let Some(filter) = cmd.filter {
            let (ftable, ftable_def) = if left_name == filter.table
                || left_name.starts_with(filter.table)
                    && (right_name == filter.table || !right_name.starts_with(filter.table))
            {
                // exact left or prefix-only-left
                if left_name == filter.table
                    || (left_name.starts_with(filter.table)
                        && right_name != filter.table
                        && !right_name.starts_with(filter.table))
                {
                    (left_name, left)
                } else if right_name == filter.table || right_name.starts_with(filter.table) {
                    (right_name, right)
                } else {
                    return Err(Error::UnknownTable);
                }
            } else if right_name == filter.table || right_name.starts_with(filter.table) {
                (right_name, right)
            } else {
                // try to give ambiguous/unknown properly
                let lmatch = left_name.starts_with(filter.table);
                let rmatch = right_name.starts_with(filter.table);
                if lmatch && rmatch {
                    return Err(Error::AmbiguousTable);
                }
                return Err(Error::UnknownTable);
            };
            // check ambiguity (both prefix match but neither exact)
            if ftable == left_name {
                let lmatch = left_name.starts_with(filter.table);
                let rmatch = right_name.starts_with(filter.table);
                if lmatch && rmatch && left_name != filter.table && right_name != filter.table {
                    return Err(Error::AmbiguousTable);
                }
            }
            let fcol_idx = resolve_column_index(ftable_def, filter.column)?;
            let fcol_name = ftable_def.columns[fcol_idx].as_str()?;
            let mut target_name_buf = [0u8; MAX_NAME_LEN];
            let tbytes = ftable.as_bytes();
            let cbytes = fcol_name.as_bytes();
            let total = tbytes.len() + 1 + cbytes.len();
            if total > MAX_NAME_LEN {
                return Err(Error::NameTooLong);
            }
            let mut n = 0usize;
            while n < tbytes.len() {
                target_name_buf[n] = tbytes[n];
                n += 1;
            }
            target_name_buf[n] = b'.';
            n += 1;
            let mut jj = 0usize;
            while jj < cbytes.len() {
                target_name_buf[n] = cbytes[jj];
                n += 1;
                jj += 1;
            }
            let target =
                core::str::from_utf8(&target_name_buf[..total]).map_err(|_| Error::InvalidUtf8)?;
            filter_col_idx =
                Some(find_col_idx_in_result(&out, target).ok_or(Error::UnknownColumn)?);
        }

        // Collect left side (bounded). Then stream right side per left row for deterministic left-then-right order.
        let left_rows = scan_single_table(db, &header, left, 0, MAX_ROWS)?;
        let mut remaining_offset = offset;
        let mut lrow = 0usize;
        while lrow < left_rows.row_count {
            let done = scan_table_rows_into_join(
                db,
                &header,
                right,
                &left_rows.rows[lrow],
                left.col_count,
                left_join_col,
                right_join_col,
                &mut out,
                cmd.filter.as_ref(),
                filter_col_idx,
                &mut remaining_offset,
                limit,
            )?;
            if done {
                break;
            }
            lrow += 1;
        }
        return Ok(out);
    }

    // Single table
    let table = resolve_table(&schema, left_name)?;
    let _left_name = table.name_str()?;
    if let Some(filter) = &cmd.filter {
        // Scan bounded rows then filter then apply offset/limit.
        let scanned = scan_single_table(db, &header, table, 0, MAX_ROWS)?;
        let mut out = scanned;
        out.table_len = copy_name(&mut out.table, table.name_str()?)?;
        out.action_len = copy_action(&mut out.action, cmd.action)?;
        out = apply_filter_single(out, table, filter)?;
        out = apply_offset_limit(out, offset, limit)?;
        return Ok(out);
    }

    let mut out = scan_single_table(db, &header, table, offset, limit)?;
    out.table_len = copy_name(&mut out.table, table.name_str()?)?;
    out.action_len = copy_action(&mut out.action, cmd.action)?;
    Ok(out)
}

pub struct JsonWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> JsonWriter<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    pub(crate) fn push_byte(&mut self, b: u8) -> Result<(), Error> {
        if self.len >= self.buf.len() {
            return Err(Error::OutputTooSmall);
        }
        self.buf[self.len] = b;
        self.len += 1;
        Ok(())
    }

    pub(crate) fn push_str(&mut self, s: &str) -> Result<(), Error> {
        for &b in s.as_bytes() {
            self.push_byte(b)?;
        }
        Ok(())
    }

    pub(crate) fn push_json_string(&mut self, s: &str) -> Result<(), Error> {
        self.push_byte(b'"')?;
        for ch in s.chars() {
            match ch {
                '"' => self.push_str("\\\"")?,
                '\\' => self.push_str("\\\\")?,
                '\n' => self.push_str("\\n")?,
                '\r' => self.push_str("\\r")?,
                '\t' => self.push_str("\\t")?,
                c if c.is_control() => {
                    // \u00XX
                    let v = c as u32;
                    let hex = b"0123456789abcdef";
                    self.push_str("\\u00")?;
                    self.push_byte(hex[((v >> 4) & 0xF) as usize])?;
                    self.push_byte(hex[(v & 0xF) as usize])?;
                }
                c => {
                    // encode utf-8 char
                    let mut tmp = [0u8; 4];
                    let enc = c.encode_utf8(&mut tmp);
                    self.push_str(enc)?;
                }
            }
        }
        self.push_byte(b'"')?;
        Ok(())
    }

    fn push_json_blob_hex(&mut self, bytes: &[u8]) -> Result<(), Error> {
        // SQL-style blob literal as JSON string: "x'...'"
        self.push_byte(b'"')?;
        self.push_str("x'")?;
        let hex = b"0123456789abcdef";
        for &b in bytes {
            self.push_byte(hex[(b >> 4) as usize])?;
            self.push_byte(hex[(b & 0x0f) as usize])?;
        }
        self.push_str("'")?;
        self.push_byte(b'"')?;
        Ok(())
    }

    fn push_i64(&mut self, v: i64) -> Result<(), Error> {
        if v == 0 {
            return self.push_byte(b'0');
        }
        let mut tmp = [0u8; 20];
        let mut i = 0usize;
        let neg = v < 0;
        // handle i64 min
        let mut uv: u64 = if neg {
            // avoid overflow on i64::MIN
            (!(v as u64)).wrapping_add(1)
        } else {
            v as u64
        };
        while uv > 0 {
            tmp[i] = (uv % 10) as u8 + b'0';
            uv /= 10;
            i += 1;
        }
        if neg {
            self.push_byte(b'-')?;
        }
        while i > 0 {
            i -= 1;
            self.push_byte(tmp[i])?;
        }
        Ok(())
    }

    fn push_usize(&mut self, v: usize) -> Result<(), Error> {
        self.push_i64(v as i64)
    }

    fn push_f64(&mut self, v: f64) -> Result<(), Error> {
        // Deterministic, simple formatter for common cases.
        // For the happy path fixture there are no REALs, but we support the type.
        if v.is_nan() {
            return self.push_str("null"); // JSON has no NaN; deterministic fallback
        }
        if v.is_infinite() {
            return self.push_str("null");
        }
        // Use Rust's core fmt via a small shim
        // core::fmt can format f64
        struct F64(f64);
        impl core::fmt::Display for F64 {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                // Use default formatting
                write!(f, "{}", self.0)
            }
        }
        let mut w = FmtBuf { w: self };
        core::fmt::Write::write_fmt(&mut w, format_args!("{}", F64(v)))
            .map_err(|_| Error::OutputTooSmall)
    }
}

struct FmtBuf<'a, 'b> {
    w: &'a mut JsonWriter<'b>,
}

impl<'a, 'b> core::fmt::Write for FmtBuf<'a, 'b> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.w.push_str(s).map_err(|_| core::fmt::Error)
    }
}

pub fn render_json(result: &QueryResult<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;

    w.push_json_string("ok")?;
    w.push_byte(b':')?;
    w.push_str("true")?;
    w.push_byte(b',')?;

    w.push_json_string("table")?;
    w.push_byte(b':')?;
    w.push_json_string(result.table_str())?;
    w.push_byte(b',')?;

    w.push_json_string("action")?;
    w.push_byte(b':')?;
    w.push_json_string(result.action_str())?;
    w.push_byte(b',')?;

    w.push_json_string("columns")?;
    w.push_byte(b':')?;
    w.push_byte(b'[')?;
    let mut i = 0usize;
    while i < result.col_count {
        if i > 0 {
            w.push_byte(b',')?;
        }
        let name = result.columns[i].as_str()?;
        w.push_json_string(name)?;
        i += 1;
    }
    w.push_byte(b']')?;
    w.push_byte(b',')?;

    w.push_json_string("rows")?;
    w.push_byte(b':')?;
    w.push_byte(b'[')?;
    let mut r = 0usize;
    while r < result.row_count {
        if r > 0 {
            w.push_byte(b',')?;
        }
        w.push_byte(b'[')?;
        let row = &result.rows[r];
        let mut c = 0usize;
        while c < result.col_count {
            if c > 0 {
                w.push_byte(b',')?;
            }
            match row.values[c] {
                Value::Null => w.push_str("null")?,
                Value::Integer(v) => w.push_i64(v)?,
                Value::Real(v) => w.push_f64(v)?,
                Value::Text(s) => w.push_json_string(s)?,
                Value::Blob(b) => w.push_json_blob_hex(b)?,
            }
            c += 1;
        }
        w.push_byte(b']')?;
        r += 1;
    }
    w.push_byte(b']')?;
    w.push_byte(b',')?;

    w.push_json_string("row_count")?;
    w.push_byte(b':')?;
    // row_count as integer
    let mut rc_tmp = [0u8; 20];
    let mut rc = result.row_count;
    if rc == 0 {
        w.push_byte(b'0')?;
    } else {
        let mut n = 0usize;
        while rc > 0 {
            rc_tmp[n] = (rc % 10) as u8 + b'0';
            rc /= 10;
            n += 1;
        }
        while n > 0 {
            n -= 1;
            w.push_byte(rc_tmp[n])?;
        }
    }

    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_engine_manual_json(out: &mut [u8]) -> Result<usize, Error> {
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_str(":true,")?;
    w.push_json_string("action")?;
    w.push_str(":")?;
    w.push_json_string("hello")?;
    w.push_byte(b',')?;
    w.push_json_string("message")?;
    w.push_str(":")?;
    w.push_json_string("ldlt-sql: deterministic read-only SQLite state machine. I can introduce myself and describe how to query this DB.")?;
    w.push_byte(b',')?;

    w.push_json_string("identity")?;
    w.push_str(":{")?;
    w.push_json_string("name")?;
    w.push_str(":")?;
    w.push_json_string("ldlt-sql")?;
    w.push_byte(b',')?;
    w.push_json_string("version")?;
    w.push_str(":")?;
    w.push_json_string(env!("CARGO_PKG_VERSION"))?;
    w.push_byte(b',')?;
    w.push_json_string("deterministic")?;
    w.push_str(":true,")?;
    w.push_json_string("read_only")?;
    w.push_str(":true,")?;
    w.push_json_string("no_std_core")?;
    w.push_str(":true,")?;
    w.push_json_string("zero_third_party_deps")?;
    w.push_str(":true")?;
    w.push_str("},")?;

    w.push_json_string("protocol")?;
    w.push_str(":{")?;
    w.push_json_string("transport")?;
    w.push_str(":")?;
    w.push_json_string("text command -> deterministic JSON response")?;
    w.push_byte(b',')?;
    w.push_json_string("command_form")?;
    w.push_str(":")?;
    w.push_json_string(
        "t=<table|left+right>[,a=<action>][,f=<table>.<col><op><value>][,n=<limit>][,o=<offset>]",
    )?;
    w.push_byte(b',')?;
    w.push_json_string("defaults")?;
    w.push_str(":{")?;
    w.push_json_string("action")?;
    w.push_str(":")?;
    w.push_json_string("select")?;
    w.push_byte(b',')?;
    w.push_json_string("limit")?;
    w.push_str(":")?;
    w.push_usize(MAX_ROWS)?;
    w.push_byte(b',')?;
    w.push_json_string("offset")?;
    w.push_str(":0")?;
    w.push_str("},")?;
    w.push_json_string("notes")?;
    w.push_str(":[")?;
    let notes = [
        "Empty command, 'help', 'hello', or '?' returns this self-manual.",
        "Use a=manual (or a=abi) for the DB-specific ABI/manual derived from the opened database schema.",
        "Use a=check (or a=plan/a=validate) to validate/plan an operation against the DB without scanning rows.",
        "Errors include phase: parse | validate | execute.",
    ];
    for (i, n) in notes.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_json_string(n)?;
    }
    w.push_str("]},")?;

    w.push_json_string("actions")?;
    w.push_str(":[")?;
    let actions = [
        ("hello/help", "Engine self-manual (this response). Aliases: hello, help, ?, empty command."),
        ("select", "Select rows. Default action. Supports t=table or t=left+right join, optional f/n/o."),
        ("schema", "List ordinary tables in opened DB (DB-derived)."),
        ("describe", "Describe table columns (DB-derived). Requires t=<table>."),
        ("rels", "List explicit FK relationships for a table (DB-derived). Requires t=<table>."),
        ("manual/abi", "DB-specific instruction manual/ABI derived from opened DB schema + engine capabilities."),
        ("check/plan/validate", "Validate/plan an operation against DB schema/capabilities without scanning rows."),
    ];
    for (i, (name, desc)) in actions.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_str("{")?;
        w.push_json_string("action")?;
        w.push_str(":")?;
        w.push_json_string(name)?;
        w.push_byte(b',')?;
        w.push_json_string("description")?;
        w.push_str(":")?;
        w.push_json_string(desc)?;
        w.push_str("}")?;
    }
    w.push_str("],")?;

    w.push_json_string("filter_ops")?;
    w.push_str(":[")?;
    let ops = [
        ("~", "exact string match (case-sensitive, TEXT only)"),
        ("~~", "ASCII case-insensitive substring match (TEXT only)"),
        (
            "==",
            "exact value equality (NULL==NULL true; numeric cross-compare; TEXT exact)",
        ),
        ("<>", "not equal (NULL-aware inverse of ==)"),
        (
            "<",
            "less than (numeric or TEXT lexicographic; NULL/incompatible => false)",
        ),
        (
            ">",
            "greater than (numeric or TEXT lexicographic; NULL/incompatible => false)",
        ),
    ];
    for (i, (op, meaning)) in ops.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_str("{")?;
        w.push_json_string("op")?;
        w.push_str(":")?;
        w.push_json_string(op)?;
        w.push_byte(b',')?;
        w.push_json_string("meaning")?;
        w.push_str(":")?;
        w.push_json_string(meaning)?;
        w.push_str("}")?;
    }
    w.push_str("],")?;

    w.push_json_string("phases")?;
    w.push_str(":[")?;
    for (i, p) in ["parse", "validate", "execute"].iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_json_string(p)?;
    }
    w.push_str("],")?;

    w.push_json_string("bounds")?;
    w.push_str(":{")?;
    w.push_json_string("max_tables")?;
    w.push_str(":")?;
    w.push_usize(MAX_TABLES)?;
    w.push_byte(b',')?;
    w.push_json_string("max_columns")?;
    w.push_str(":")?;
    w.push_usize(MAX_COLUMNS)?;
    w.push_byte(b',')?;
    w.push_json_string("max_rows_buffer")?;
    w.push_str(":")?;
    w.push_usize(MAX_ROWS)?;
    w.push_byte(b',')?;
    w.push_json_string("max_name_len")?;
    w.push_str(":")?;
    w.push_usize(MAX_NAME_LEN)?;
    w.push_byte(b',')?;
    w.push_json_string("max_sql_len")?;
    w.push_str(":")?;
    w.push_usize(MAX_SQL_LEN)?;
    w.push_byte(b',')?;
    w.push_json_string("max_cell_payload")?;
    w.push_str(":")?;
    w.push_usize(MAX_CELL_PAYLOAD)?;
    w.push_byte(b',')?;
    w.push_json_string("max_json_out")?;
    w.push_str(":")?;
    w.push_usize(MAX_JSON_OUT)?;
    w.push_str("},")?;

    w.push_json_string("examples")?;
    w.push_str(":[")?;
    let examples = [
        "a=hello",
        "a=manual",
        "a=schema",
        "t=users,a=describe",
        "t=users,a=select,n=3,o=0",
        "t=users+posts,f=users.name~~ad,n=10",
        "t=repo+commit_event,n=2,a=check",
    ];
    for (i, e) in examples.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_json_string(e)?;
    }
    w.push_str("]}")?;
    Ok(w.len)
}

fn render_manual_json(db: &[u8], _cmd: &Command<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_str(":true,")?;
    w.push_json_string("action")?;
    w.push_str(":")?;
    w.push_json_string("manual")?;
    w.push_byte(b',')?;

    w.push_json_string("engine")?;
    w.push_str(":{")?;
    w.push_json_string("name")?;
    w.push_str(":")?;
    w.push_json_string("ldlt-sql")?;
    w.push_byte(b',')?;
    w.push_json_string("version")?;
    w.push_str(":")?;
    w.push_json_string(env!("CARGO_PKG_VERSION"))?;
    w.push_byte(b',')?;
    w.push_json_string("deterministic")?;
    w.push_str(":true,")?;
    w.push_json_string("read_only")?;
    w.push_str(":true")?;
    w.push_str("},")?;

    w.push_json_string("capabilities")?;
    w.push_str(":{")?;
    w.push_json_string("actions")?;
    w.push_str(":[")?;
    for (i, a) in ["select", "schema", "describe", "rels", "manual", "check"]
        .iter()
        .enumerate()
    {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_json_string(a)?;
    }
    w.push_str("],")?;
    w.push_json_string("filter_ops")?;
    w.push_str(":[")?;
    // op, name, meaning
    let ops = [
        (
            "~",
            "str_eq",
            "exact string match (case-sensitive, TEXT only)",
        ),
        (
            "~~",
            "str_fuzzy",
            "ASCII case-insensitive substring match (TEXT only)",
        ),
        (
            "==",
            "eq",
            "exact value equality (NULL==NULL true; numeric cross-compare; TEXT exact)",
        ),
        ("<>", "neq", "not equal (NULL-aware inverse of ==)"),
        (
            "<",
            "lt",
            "less than (numeric or TEXT lexicographic; NULL/incompatible => false)",
        ),
        (
            ">",
            "gt",
            "greater than (numeric or TEXT lexicographic; NULL/incompatible => false)",
        ),
    ];
    for (i, (op, name, meaning)) in ops.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_str("{")?;
        w.push_json_string("op")?;
        w.push_str(":")?;
        w.push_json_string(op)?;
        w.push_byte(b',')?;
        w.push_json_string("name")?;
        w.push_str(":")?;
        w.push_json_string(name)?;
        w.push_byte(b',')?;
        w.push_json_string("meaning")?;
        w.push_str(":")?;
        w.push_json_string(meaning)?;
        w.push_str("}")?;
    }
    w.push_str("],")?;
    w.push_json_string("command_form")?;
    w.push_str(":")?;
    w.push_json_string(
        "t=<table|left+right>[,a=<action>][,f=<table>.<col><op><value>][,n=<limit>][,o=<offset>]",
    )?;
    w.push_str(",")?;
    w.push_json_string("bounds")?;
    w.push_str(":{")?;
    w.push_json_string("max_tables")?;
    w.push_str(":")?;
    w.push_usize(MAX_TABLES)?;
    w.push_byte(b',')?;
    w.push_json_string("max_columns")?;
    w.push_str(":")?;
    w.push_usize(MAX_COLUMNS)?;
    w.push_byte(b',')?;
    w.push_json_string("max_rows_buffer")?;
    w.push_str(":")?;
    w.push_usize(MAX_ROWS)?;
    w.push_byte(b',')?;
    w.push_json_string("max_name_len")?;
    w.push_str(":")?;
    w.push_usize(MAX_NAME_LEN)?;
    w.push_byte(b',')?;
    w.push_json_string("max_sql_len")?;
    w.push_str(":")?;
    w.push_usize(MAX_SQL_LEN)?;
    w.push_byte(b',')?;
    w.push_json_string("max_cell_payload")?;
    w.push_str(":")?;
    w.push_usize(MAX_CELL_PAYLOAD)?;
    w.push_byte(b',')?;
    w.push_json_string("max_json_out")?;
    w.push_str(":")?;
    w.push_usize(MAX_JSON_OUT)?;
    w.push_str("},")?;
    w.push_json_string("notes")?;
    w.push_str(":[")?;
    let notes = [
        "Read-only. No SQL parser; command contract only.",
        "Join: explicit FK auto-resolution (unambiguous) or legacy users+posts.",
        "Select is bounded/paged via n/o; row buffer is fixed.",
        "Validation phases: parse -> validate(resolve against DB schema/capabilities) -> execute.",
    ];
    for (i, n) in notes.iter().enumerate() {
        if i > 0 {
            w.push_byte(b',')?;
        }
        w.push_json_string(n)?;
    }
    w.push_str("]},")?;

    // tables
    w.push_json_string("tables")?;
    w.push_str(":[")?;
    let mut first_table = true;
    let mut ti: usize = 0;
    while ti < schema.table_count {
        let t = &schema.tables[ti];
        if !t.used {
            ti += 1;
            continue;
        }
        if !first_table {
            w.push_byte(b',')?;
        }
        first_table = false;
        w.push_str("{")?;
        w.push_json_string("name")?;
        w.push_str(":")?;
        w.push_json_string(t.name_str()?)?;
        w.push_byte(b',')?;
        w.push_json_string("rootpage")?;
        w.push_str(":")?;
        w.push_i64(t.root_page as i64)?;
        w.push_byte(b',')?;
        w.push_json_string("ncols")?;
        w.push_str(":")?;
        w.push_usize(t.col_count)?;
        w.push_byte(b',')?;
        w.push_json_string("columns")?;
        w.push_str(":[")?;
        let mut ci: usize = 0;
        while ci < t.col_count {
            if ci > 0 {
                w.push_byte(b',')?;
            }
            let c = &t.columns[ci];
            w.push_str("{")?;
            w.push_json_string("cid")?;
            w.push_str(":")?;
            w.push_usize(ci)?;
            w.push_byte(b',')?;
            w.push_json_string("name")?;
            w.push_str(":")?;
            w.push_json_string(c.as_str()?)?;
            w.push_byte(b',')?;
            w.push_json_string("type")?;
            w.push_str(":")?;
            w.push_json_string(c.decl_type_str())?;
            w.push_byte(b',')?;
            w.push_json_string("notnull")?;
            w.push_str(":")?;
            w.push_str(if c.notnull { "true" } else { "false" })?;
            w.push_byte(b',')?;
            w.push_json_string("pk")?;
            w.push_str(":")?;
            w.push_str(if c.is_pk { "true" } else { "false" })?;
            w.push_byte(b',')?;
            w.push_json_string("rowid_alias")?;
            w.push_str(":")?;
            w.push_str(if t.rowid_alias_col == Some(ci) {
                "true"
            } else {
                "false"
            })?;
            w.push_str("}")?;
            ci += 1;
        }
        w.push_str("],")?;
        w.push_json_string("foreign_keys")?;
        w.push_str(":[")?;
        let mut fi: usize = 0;
        let mut first_fk = true;
        while fi < t.fk_count {
            let fk = &t.fks[fi];
            if fk.used {
                if !first_fk {
                    w.push_byte(b',')?;
                }
                first_fk = false;
                w.push_str("{")?;
                w.push_json_string("from_col")?;
                w.push_str(":")?;
                w.push_json_string(fk.from_col_str())?;
                w.push_byte(b',')?;
                w.push_json_string("to_table")?;
                w.push_str(":")?;
                w.push_json_string(fk.to_table_str())?;
                w.push_byte(b',')?;
                w.push_json_string("to_col")?;
                w.push_str(":")?;
                w.push_json_string(fk.to_col_str())?;
                w.push_str("}")?;
            }
            fi += 1;
        }
        w.push_str("]")?;
        w.push_str("}")?;
        ti += 1;
    }
    w.push_str("]")?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_schema_json(db: &[u8], cmd: &Command<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_byte(b':')?;
    w.push_str("true")?;
    w.push_byte(b',')?;
    w.push_json_string("table")?;
    w.push_byte(b':')?;
    w.push_json_string("_schema")?;
    w.push_byte(b',')?;
    w.push_json_string("action")?;
    w.push_byte(b':')?;
    w.push_json_string("schema")?;
    w.push_byte(b',')?;
    w.push_json_string("columns")?;
    w.push_byte(b':')?;
    w.push_str("[\"name\",\"type\",\"rootpage\",\"ncols\",\"sql_present\"]")?;
    w.push_byte(b',')?;
    w.push_json_string("rows")?;
    w.push_byte(b':')?;
    w.push_byte(b'[')?;
    let mut row_count: usize = 0;
    let mut i: usize = 0;
    let mut first = true;
    while i < schema.table_count {
        let t = &schema.tables[i];
        if t.used {
            if row_count >= cmd.limit.unwrap_or(MAX_ROWS) {
                break;
            }
            // offset
            // We'll apply offset/limit simply
            // but need to count selected
            i += 1;
            continue;
        }
        i += 1;
    }
    // second pass with offset/limit
    let mut seen: usize = 0;
    let limit = cmd.limit.unwrap_or(MAX_TABLES);
    let offset = cmd.offset;
    let mut j: usize = 0;
    while j < schema.table_count {
        let t = &schema.tables[j];
        if !t.used {
            j += 1;
            continue;
        }
        if seen < offset {
            seen += 1;
            j += 1;
            continue;
        }
        if row_count >= limit {
            break;
        }
        if !first {
            w.push_byte(b',')?;
        }
        first = false;
        w.push_byte(b'[')?;
        w.push_json_string(t.name_str()?)?;
        w.push_byte(b',')?;
        w.push_json_string("table")?;
        w.push_byte(b',')?;
        w.push_i64(t.root_page as i64)?;
        w.push_byte(b',')?;
        w.push_i64(t.col_count as i64)?;
        w.push_byte(b',')?;
        w.push_str(if t.has_sql { "true" } else { "false" })?;
        w.push_byte(b']')?;
        row_count += 1;
        seen += 1;
        j += 1;
    }
    w.push_byte(b']')?;
    w.push_byte(b',')?;
    w.push_json_string("row_count")?;
    w.push_byte(b':')?;
    w.push_usize(row_count)?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_describe_json(db: &[u8], cmd: &Command<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    let table = resolve_table(&schema, cmd.table)?;
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_byte(b':')?;
    w.push_str("true")?;
    w.push_byte(b',')?;
    w.push_json_string("table")?;
    w.push_byte(b':')?;
    w.push_json_string(table.name_str()?)?;
    w.push_byte(b',')?;
    w.push_json_string("action")?;
    w.push_byte(b':')?;
    w.push_json_string("describe")?;
    w.push_byte(b',')?;
    w.push_json_string("columns")?;
    w.push_byte(b':')?;
    w.push_str("[\"cid\",\"name\",\"type\",\"notnull\",\"pk\",\"rowid_alias\"]")?;
    w.push_byte(b',')?;
    w.push_json_string("rows")?;
    w.push_byte(b':')?;
    w.push_byte(b'[')?;
    let mut row_count: usize = 0;
    let limit = cmd.limit.unwrap_or(MAX_COLUMNS);
    let offset = cmd.offset;
    let mut seen: usize = 0;
    let mut first = true;
    let mut i: usize = 0;
    while i < table.col_count {
        if seen < offset {
            seen += 1;
            i += 1;
            continue;
        }
        if row_count >= limit {
            break;
        }
        if !first {
            w.push_byte(b',')?;
        }
        first = false;
        let col = &table.columns[i];
        w.push_byte(b'[')?;
        w.push_i64(i as i64)?;
        w.push_byte(b',')?;
        w.push_json_string(col.as_str()?)?;
        w.push_byte(b',')?;
        w.push_json_string(col.decl_type_str())?;
        w.push_byte(b',')?;
        w.push_str(if col.notnull { "true" } else { "false" })?;
        w.push_byte(b',')?;
        w.push_str(if col.is_pk { "true" } else { "false" })?;
        w.push_byte(b',')?;
        w.push_str(if table.rowid_alias_col == Some(i) {
            "true"
        } else {
            "false"
        })?;
        w.push_byte(b']')?;
        row_count += 1;
        seen += 1;
        i += 1;
    }
    w.push_byte(b']')?;
    w.push_byte(b',')?;
    w.push_json_string("row_count")?;
    w.push_byte(b':')?;
    w.push_usize(row_count)?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_rels_json(db: &[u8], cmd: &Command<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    let table = resolve_table(&schema, cmd.table)?;
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_byte(b':')?;
    w.push_str("true")?;
    w.push_byte(b',')?;
    w.push_json_string("table")?;
    w.push_byte(b':')?;
    w.push_json_string(table.name_str()?)?;
    w.push_byte(b',')?;
    w.push_json_string("action")?;
    w.push_byte(b':')?;
    w.push_json_string("rels")?;
    w.push_byte(b',')?;
    w.push_json_string("columns")?;
    w.push_byte(b':')?;
    w.push_str("[\"from_table\",\"from_col\",\"to_table\",\"to_col\",\"source\"]")?;
    w.push_byte(b',')?;
    w.push_json_string("rows")?;
    w.push_byte(b':')?;
    w.push_byte(b'[')?;
    let mut row_count: usize = 0;
    let limit = cmd.limit.unwrap_or(64);
    let offset = cmd.offset;
    let mut seen: usize = 0;
    let mut first = true;
    // outgoing explicit FKs
    let mut i: usize = 0;
    while i < table.fk_count {
        let fk = &table.fks[i];
        if !fk.used {
            i += 1;
            continue;
        }
        if seen < offset {
            seen += 1;
            i += 1;
            continue;
        }
        if row_count >= limit {
            break;
        }
        if !first {
            w.push_byte(b',')?;
        }
        first = false;
        w.push_byte(b'[')?;
        w.push_json_string(table.name_str()?)?;
        w.push_byte(b',')?;
        w.push_json_string(fk.from_col_str())?;
        w.push_byte(b',')?;
        w.push_json_string(fk.to_table_str())?;
        w.push_byte(b',')?;
        w.push_json_string(fk.to_col_str())?;
        w.push_byte(b',')?;
        w.push_json_string("fk")?;
        w.push_byte(b']')?;
        row_count += 1;
        seen += 1;
        i += 1;
    }
    // incoming explicit FKs (other tables referencing this table)
    let mut ti: usize = 0;
    while ti < schema.table_count {
        let other = &schema.tables[ti];
        if !other.used {
            ti += 1;
            continue;
        }
        let mut fi: usize = 0;
        while fi < other.fk_count {
            let fk = &other.fks[fi];
            if fk.used && fk.to_table_str() == table.name_str()? {
                if seen < offset {
                    seen += 1;
                    fi += 1;
                    continue;
                }
                if row_count >= limit {
                    break;
                }
                if !first {
                    w.push_byte(b',')?;
                }
                first = false;
                w.push_byte(b'[')?;
                w.push_json_string(other.name_str()?)?;
                w.push_byte(b',')?;
                w.push_json_string(fk.from_col_str())?;
                w.push_byte(b',')?;
                w.push_json_string(fk.to_table_str())?;
                w.push_byte(b',')?;
                w.push_json_string(fk.to_col_str())?;
                w.push_byte(b',')?;
                w.push_json_string("fk")?;
                w.push_byte(b']')?;
                row_count += 1;
                seen += 1;
            }
            fi += 1;
        }
        if row_count >= limit {
            break;
        }
        ti += 1;
    }
    w.push_byte(b']')?;
    w.push_byte(b',')?;
    w.push_json_string("row_count")?;
    w.push_byte(b':')?;
    w.push_usize(row_count)?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_check_json(db: &[u8], cmd: &Command<'_>, out: &mut [u8]) -> Result<usize, Error> {
    // Phase 2: validate against DB schema/capabilities and produce a plan (no data scan).
    let schema = load_schema(db)?;
    let mut plus_parts = cmd.table.split('+');
    let left_name = plus_parts.next().unwrap_or("").trim();
    let right_name_opt = plus_parts.next().map(|s| s.trim());
    let extra = plus_parts.next();
    if left_name.is_empty() {
        return Err(Error::MalformedCommand);
    }
    if extra.is_some() {
        return Err(Error::UnsupportedJoin);
    }

    let left = resolve_table(&schema, left_name)?;
    let left_name = left.name_str()?;
    let mut right_name_resolved: Option<&str> = None;
    let mut join_left_col: Option<&str> = None;
    let mut join_right_col: Option<&str> = None;
    let mut result_col_count: usize = left.col_count;

    if let Some(right_name) = right_name_opt {
        if right_name.is_empty() {
            return Err(Error::MalformedCommand);
        }
        let right = resolve_table(&schema, right_name)?;
        let right_name = right.name_str()?;
        right_name_resolved = Some(right_name);
        let (lj, rj) = if left_name == "users" && right_name == "posts" {
            let l = find_column_index(left, "id").ok_or(Error::UnknownColumn)?;
            let r = find_column_index(right, "user_id").ok_or(Error::UnknownColumn)?;
            (l, r)
        } else {
            find_join_pair(&schema, left, right)?
        };
        join_left_col = Some(left.columns[lj].as_str()?);
        join_right_col = Some(right.columns[rj].as_str()?);
        result_col_count = left.col_count + right.col_count;
        if result_col_count > MAX_COLUMNS {
            return Err(Error::TooManyColumns);
        }
    }

    // Validate filter (if present)
    let mut filter_ok = false;
    let mut filter_desc: Option<(&str, &str, &str)> = None; // table,col,op
    if let Some(filter) = cmd.filter {
        // resolve table among query tables
        let (target_table, canonical_table_name) = {
            let lmatch = left_name == filter.table || left_name.starts_with(filter.table);
            let rmatch = match right_name_resolved {
                Some(rn) => rn == filter.table || rn.starts_with(filter.table),
                None => false,
            };
            let lexact = left_name == filter.table;
            let rexact = match right_name_resolved {
                Some(rn) => rn == filter.table,
                None => false,
            };
            if lexact || (lmatch && !rmatch) {
                (left, left_name)
            } else if rexact || (rmatch && !lmatch) {
                let rn = right_name_resolved.ok_or(Error::UnknownTable)?;
                (resolve_table(&schema, rn)?, rn)
            } else if lmatch && rmatch {
                return Err(Error::AmbiguousTable);
            } else {
                return Err(Error::UnknownTable);
            }
        };
        let ci = resolve_column_index(target_table, filter.column)?;
        let canonical_col = target_table.columns[ci].as_str()?;
        filter_ok = true;
        let op_name = match filter.op {
            FilterOp::StrEq => "~",
            FilterOp::StrFuzzy => "~~",
            FilterOp::Eq => "==",
            FilterOp::Neq => "<>",
            FilterOp::Lt => "<",
            FilterOp::Gt => ">",
        };
        filter_desc = Some((canonical_table_name, canonical_col, op_name));
    }

    let limit = cmd.limit.unwrap_or(MAX_ROWS);
    let offset = cmd.offset;
    let mut canonical_table_buf = [0u8; MAX_NAME_LEN];
    let canonical_table = if let Some(rn) = right_name_resolved {
        let n = make_join_table_name_buf(left_name, rn, &mut canonical_table_buf)?;
        core::str::from_utf8(&canonical_table_buf[..n]).map_err(|_| Error::InvalidUtf8)?
    } else {
        left_name
    };

    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_str(":true,")?;
    w.push_json_string("action")?;
    w.push_str(":")?;
    w.push_json_string("check")?;
    w.push_byte(b',')?;
    w.push_json_string("valid")?;
    w.push_str(":true,")?;
    w.push_json_string("phases")?;
    w.push_str(":[")?;
    w.push_json_string("parse")?;
    w.push_byte(b',')?;
    w.push_json_string("validate")?;
    w.push_str("],")?;
    w.push_json_string("planned")?;
    w.push_str(":{")?;
    w.push_json_string("operation")?;
    w.push_str(":")?;
    w.push_json_string("select")?;
    w.push_byte(b',')?;
    w.push_json_string("table")?;
    w.push_str(":")?;
    w.push_json_string(canonical_table)?;
    w.push_byte(b',')?;
    w.push_json_string("left")?;
    w.push_str(":")?;
    w.push_json_string(left.name_str()?)?;
    w.push_byte(b',')?;
    w.push_json_string("right")?;
    w.push_str(":")?;
    if let Some(rn) = right_name_resolved {
        w.push_json_string(rn)?;
    } else {
        w.push_str("null")?;
    }
    w.push_byte(b',')?;
    w.push_json_string("join")?;
    w.push_str(":")?;
    if let (Some(lc), Some(rc)) = (join_left_col, join_right_col) {
        w.push_str("{")?;
        w.push_json_string("type")?;
        w.push_str(":")?;
        w.push_json_string("inner_equi_join")?;
        w.push_byte(b',')?;
        w.push_json_string("left_col")?;
        w.push_str(":")?;
        w.push_json_string(lc)?;
        w.push_byte(b',')?;
        w.push_json_string("right_col")?;
        w.push_str(":")?;
        w.push_json_string(rc)?;
        w.push_byte(b',')?;
        w.push_json_string("resolution")?;
        w.push_str(":")?;
        if left_name == "users" && right_name_opt == Some("posts") {
            w.push_json_string("legacy_natural_key")?;
        } else {
            w.push_json_string("explicit_fk")?;
        }
        w.push_str("}")?;
    } else {
        w.push_str("null")?;
    }
    w.push_byte(b',')?;
    w.push_json_string("filter")?;
    w.push_str(":")?;
    if let Some((ft, fc, fo)) = filter_desc {
        w.push_str("{")?;
        w.push_json_string("table")?;
        w.push_str(":")?;
        w.push_json_string(ft)?;
        w.push_byte(b',')?;
        w.push_json_string("column")?;
        w.push_str(":")?;
        w.push_json_string(fc)?;
        w.push_byte(b',')?;
        w.push_json_string("op")?;
        w.push_str(":")?;
        w.push_json_string(fo)?;
        w.push_byte(b',')?;
        w.push_json_string("supported")?;
        w.push_str(":true")?;
        w.push_str("}")?;
    } else {
        w.push_str("null")?;
    }
    w.push_byte(b',')?;
    w.push_json_string("limit")?;
    w.push_str(":")?;
    w.push_usize(limit)?;
    w.push_byte(b',')?;
    w.push_json_string("offset")?;
    w.push_str(":")?;
    w.push_usize(offset)?;
    w.push_byte(b',')?;
    w.push_json_string("result_columns")?;
    w.push_str(":")?;
    w.push_usize(result_col_count)?;
    w.push_byte(b',')?;
    w.push_json_string("supported")?;
    w.push_str(":true")?;
    let _ = filter_ok;
    w.push_str("}")?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn extract_field<'a>(command: &'a str, key: &str) -> Option<&'a str> {
    for part in command.split(',') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix(key) {
            return Some(v.trim());
        }
    }
    None
}

fn render_ambiguous_table_json(db: &[u8], raw_t: &str, out: &mut [u8]) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    // try to find ambiguous side
    let mut prefix = raw_t;
    for part in raw_t.split('+') {
        let part = part.trim();
        if resolve_table(&schema, part).is_err() {
            prefix = part;
            break;
        }
    }
    let mut cands: [&str; 16] = [""; 16];
    let mut n = 0usize;
    let mut i = 0usize;
    while i < schema.table_count {
        let t = &schema.tables[i];
        if t.used {
            if let Ok(name) = t.name_str() {
                if name.starts_with(prefix) && n < cands.len() {
                    cands[n] = name;
                    n += 1;
                }
            }
        }
        i += 1;
    }
    render_ambiguous_error_json(out, "table", prefix, &cands[..n])
}

fn render_ambiguous_column_json(
    db: &[u8],
    command: &str,
    raw_f: &str,
    out: &mut [u8],
) -> Result<usize, Error> {
    let schema = load_schema(db)?;
    // parse f=table.column<op>...
    let prefix_col;
    let mut cands: [&str; 32] = [""; 32];
    let mut n = 0usize;
    if let Some((tpart, rest)) = raw_f.split_once('.') {
        // resolve table (best effort)
        let tname = tpart.trim();
        if let Ok(table) = resolve_table(&schema, tname) {
            // extract column prefix (leading ident chars)
            let bytes = rest.as_bytes();
            let mut k = 0usize;
            while k < bytes.len() && (bytes[k].is_ascii_alphanumeric() || bytes[k] == b'_') {
                k += 1;
            }
            prefix_col = &rest[..k];
            let mut i = 0usize;
            while i < table.col_count {
                if let Ok(name) = table.columns[i].as_str() {
                    if name.starts_with(prefix_col) && n < cands.len() {
                        cands[n] = name;
                        n += 1;
                    }
                }
                i += 1;
            }
            return render_ambiguous_error_json(out, "column", prefix_col, &cands[..n]);
        } else {
            // maybe table ambiguous; fall back
            return render_ambiguous_table_json(
                db,
                extract_field(command, "t=").unwrap_or(tname),
                out,
            );
        }
    } else {
        prefix_col = raw_f;
    }
    render_ambiguous_error_json(out, "column", prefix_col, &cands[..n])
}

fn render_ambiguous_error_json(
    out: &mut [u8],
    kind: &str,
    prefix: &str,
    candidates: &[&str],
) -> Result<usize, Error> {
    let mut w = JsonWriter::new(out);
    w.push_byte(b'{')?;
    w.push_json_string("ok")?;
    w.push_str(":false,")?;
    w.push_json_string("phase")?;
    w.push_str(":")?;
    w.push_json_string(if kind == "action" {
        "parse"
    } else {
        "validate"
    })?;
    w.push_byte(b',')?;
    w.push_json_string("error")?;
    w.push_str(":")?;
    w.push_json_string("input coercion ambiguity")?;
    w.push_byte(b',')?;
    w.push_json_string("kind")?;
    w.push_str(":")?;
    w.push_json_string(kind)?;
    w.push_byte(b',')?;
    w.push_json_string("prefix")?;
    w.push_str(":")?;
    w.push_json_string(prefix)?;
    w.push_byte(b',')?;
    w.push_json_string("candidates")?;
    w.push_str(":[")?;
    let mut first = true;
    for c in candidates {
        if !first {
            w.push_byte(b',')?;
        }
        first = false;
        w.push_json_string(c)?;
    }
    w.push_str("],")?;
    w.push_json_string("hint")?;
    w.push_str(":")?;
    w.push_json_string("use a more specific prefix or exact name")?;
    w.push_byte(b'}')?;
    Ok(w.len)
}

fn render_ambiguous_action_json(command: &str, out: &mut [u8]) -> Result<usize, Error> {
    let raw = extract_field(command, "a=").unwrap_or("select");
    let mut cands: [&str; 16] = [""; 16];
    let n = action_candidates(raw, &mut cands);
    render_ambiguous_error_json(out, "action", raw, &cands[..n])
}

fn action_candidates(input: &str, out: &mut [&str; 16]) -> usize {
    const ACTIONS: &[&str] = &[
        "select", "schema", "describe", "rels", "manual", "abi", "check", "plan", "validate",
        "hello", "help",
    ];
    let mut n = 0usize;
    let mut i = 0usize;
    while i < ACTIONS.len() {
        if ACTIONS[i].starts_with(input) && n < out.len() {
            out[n] = ACTIONS[i];
            n += 1;
        }
        i += 1;
    }
    n
}

/// Convenience: execute a command and render deterministic JSON into `out`.
pub fn execute_to_json(db: &[u8], command: &str, out: &mut [u8]) -> Result<usize, Error> {
    let trimmed = command.trim();
    if trimmed.is_empty()
        || trimmed == "help"
        || trimmed == "hello"
        || trimmed == "?"
        || trimmed == "a=hello"
        || trimmed == "a=help"
    {
        return render_engine_manual_json(out);
    }
    // friendly bare-word aliases
    let normalized = match trimmed {
        "manual" | "abi" => "a=manual",
        "schema" => "a=schema",
        _ => command,
    };
    let cmd = match parse_command(normalized) {
        Ok(c) => c,
        Err(Error::AmbiguousAction) => return render_ambiguous_action_json(normalized, out),
        Err(e) => return Err(e),
    };
    let res = (|| -> Result<usize, Error> {
        match cmd.action {
            "hello" | "help" => return render_engine_manual_json(out),
            "schema" => return render_schema_json(db, &cmd, out),
            "describe" => return render_describe_json(db, &cmd, out),
            "rels" => return render_rels_json(db, &cmd, out),
            "manual" | "abi" => return render_manual_json(db, &cmd, out),
            "check" | "plan" | "validate" => return render_check_json(db, &cmd, out),
            _ => {}
        }
        let result = execute(db, normalized)?;
        render_json(&result, out)
    })();
    match res {
        Ok(n) => Ok(n),
        Err(Error::AmbiguousTable) => {
            let raw = extract_field(normalized, "t=").unwrap_or("");
            render_ambiguous_table_json(db, raw, out)
        }
        Err(Error::AmbiguousColumn) => {
            let raw = extract_field(normalized, "f=").unwrap_or("");
            render_ambiguous_column_json(db, normalized, raw, out)
        }
        Err(e) => Err(e),
    }
}
