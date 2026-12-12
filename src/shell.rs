extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::execute_to_json;
use crate::MAX_JSON_OUT;

/// DB-derived completion metadata. Built from engine JSON outputs.
#[derive(Clone, Debug)]
pub struct Meta {
    pub actions: Vec<String>,
    pub operators: Vec<String>, // ordered for completion preference
    pub tables: Vec<String>,
    pub columns: BTreeMap<String, Vec<String>>, // table -> columns
}

impl Meta {
    pub fn empty() -> Self {
        Self {
            actions: Vec::new(),
            operators: Vec::new(),
            tables: Vec::new(),
            columns: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub candidates: Vec<String>,
    /// Full-line replacement when there is a single unambiguous completion.
    pub replacement: Option<String>,
}

/// Stateful shell line-editing session driven by the same deterministic
/// completion logic as the native TTY shell. JS/WASM adapters should call
/// these methods and render the returned state; no parsing/completion
/// decisions live outside Rust.
#[derive(Clone, Debug)]
pub struct ShellSession {
    pub line: String,
    pub meta: Meta,
}

impl ShellSession {
    pub fn new(meta: Meta) -> Self {
        Self {
            line: String::new(),
            meta,
        }
    }

    pub fn set_line(&mut self, s: &str) {
        self.line.clear();
        self.line.push_str(s);
    }

    pub fn insert_char(&mut self, ch: char) {
        if ch >= ' ' && ch != '\x7f' {
            self.line.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        self.line.pop();
    }

    pub fn clear(&mut self) {
        self.line.clear();
    }

    /// Apply TAB completion. Mutates line when a unique replacement exists.
    pub fn complete(&mut self) -> Completion {
        let comp = complete_line(&self.line, &self.meta);
        if let Some(ref rep) = comp.replacement {
            self.line.clear();
            self.line.push_str(rep);
        }
        comp
    }

    /// Take the current line for submission and clear the buffer.
    pub fn take_line(&mut self) -> String {
        let out = self.line.clone();
        self.line.clear();
        out
    }
}

/// Load completion metadata from a DB by querying the engine itself.
pub fn load_metadata(db: &[u8]) -> Meta {
    let mut meta = Meta {
        actions: alloc::vec![
            "hello".into(),
            "help".into(),
            "select".into(),
            "schema".into(),
            "describe".into(),
            "rels".into(),
            "manual".into(),
            "abi".into(),
            "check".into(),
            "plan".into(),
            "validate".into(),
        ],
        operators: alloc::vec![
            "~~".into(),
            "<>".into(),
            "==".into(),
            "~".into(),
            "<".into(),
            ">".into()
        ],
        tables: Vec::new(),
        columns: BTreeMap::new(),
    };

    // Prefer engine hello for actions/operators, but keep defaults.
    if let Some(json) = run_json(db, "a=hello") {
        let acts = extract_action_names(&json);
        if !acts.is_empty() {
            meta.actions = acts;
        }
        let ops = extract_operators(&json);
        if !ops.is_empty() {
            meta.operators = ops;
        }
    }

    // Tables from schema (DB-derived).
    if let Some(json) = run_json(db, "a=schema") {
        meta.tables = extract_schema_table_names(&json);
    }

    // Columns per table (DB-derived).
    for t in meta.tables.clone() {
        let mut cmd = String::from("t=");
        cmd.push_str(&t);
        cmd.push_str(",a=describe");
        if let Some(json) = run_json(db, &cmd) {
            let cols = extract_describe_column_names(&json);
            if !cols.is_empty() {
                meta.columns.insert(t, cols);
            }
        }
    }

    meta
}

fn run_json(db: &[u8], command: &str) -> Option<String> {
    let mut out = alloc::vec![0u8; MAX_JSON_OUT];
    match execute_to_json(db, command, &mut out) {
        Ok(n) => Some(String::from_utf8_lossy(&out[..n]).into_owned()),
        Err(_) => None,
    }
}

pub fn complete_line(line: &str, meta: &Meta) -> Completion {
    // Determine current token context.
    // We complete the last comma-separated segment.
    let last_comma = line.rfind(',').map(|i| i + 1).unwrap_or(0);
    let prefix = &line[..last_comma];
    let seg = &line[last_comma..];

    // segment forms: "t=...", "a=...", "f=...", "n=...", "o=...", or bare command
    if let Some(val) = seg.strip_prefix("t=") {
        // table or join: val may contain '+'
        if let Some(plus) = val.rfind('+') {
            let left = &val[..=plus]; // includes '+'
            let right = &val[plus + 1..];
            let cands = prefix_matches(right, &meta.tables);
            return completion_from(prefix, "t=", left, &cands, seg);
        } else {
            let cands = prefix_matches(val, &meta.tables);
            return completion_from(prefix, "t=", "", &cands, seg);
        }
    }
    if let Some(val) = seg.strip_prefix("a=") {
        let cands = prefix_matches(val, &meta.actions);
        return completion_from(prefix, "a=", "", &cands, seg);
    }
    if let Some(val) = seg.strip_prefix("f=") {
        return complete_filter(prefix, val, seg, meta);
    }
    if seg.starts_with("n=") || seg.starts_with("o=") {
        return Completion {
            candidates: Vec::new(),
            replacement: None,
        };
    }

    // bare token at start (no '=' in seg) -> suggest actions/keywords/field starts
    if last_comma == 0 && !seg.contains('=') {
        let mut options: Vec<String> = Vec::new();
        for kw in ["hello", "help", "schema", "manual", "quit", "exit"] {
            if kw.starts_with(seg) {
                options.push(kw.to_string());
            }
        }
        for field in ["a=", "t=", "f=", "n=", "o="] {
            if field.starts_with(seg) {
                options.push(field.to_string());
            }
        }
        // also action names as a=...
        for a in &meta.actions {
            let mut cand = String::from("a=");
            cand.push_str(a);
            if cand.starts_with(seg) && !options.contains(&cand) {
                options.push(cand);
            }
        }
        let replacement = unique_replacement("", "", "", &options, seg);
        return Completion {
            candidates: options,
            replacement,
        };
    }

    // unknown segment; suggest field keys
    let mut options: Vec<String> = Vec::new();
    for field in ["a=", "t=", "f=", "n=", "o="] {
        if field.starts_with(seg) {
            options.push(field.to_string());
        }
    }
    let replacement = unique_replacement(prefix, "", "", &options, seg);
    Completion {
        candidates: options,
        replacement,
    }
}
fn complete_filter(prefix: &str, val: &str, _seg: &str, meta: &Meta) -> Completion {
    // val is like "users.name~~ad" or "users.na" or "users." or "use"
    // find table.column boundary
    if let Some(dot) = val.find('.') {
        let table = &val[..dot];
        let rest = &val[dot + 1..]; // column[op value...]
                                    // split rest into column ident and operator+value
        let col_end = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .count();
        let col_part = &rest[..col_end];
        let after_col = &rest[col_end..];
        if after_col.is_empty() {
            // completing column name
            let cols = meta.columns.get(table).cloned().unwrap_or_default();
            let cands = prefix_matches(col_part, &cols);
            let replacement = unique_replacement(
                prefix,
                "f=",
                &format!("{}.", table),
                &cands,
                &format!("f={}.{}", table, col_part),
            );
            Completion {
                candidates: cands,
                replacement,
            }
        } else {
            // operator completion
            let ops = ["~~", "<>", "==", "~", "<", ">"];
            let mut cands: Vec<String> = Vec::new();
            for op in ops {
                if op.starts_with(after_col) {
                    cands.push(op.to_string());
                }
            }
            // replacement includes the operator
            let replacement = if cands.len() == 1 {
                Some(format!("{}f={}.{}{}", prefix, table, col_part, cands[0]))
            } else {
                None
            };
            Completion {
                candidates: cands,
                replacement,
            }
        }
    } else {
        // completing table name before '.'
        let cands = prefix_matches(val, &meta.tables);
        // unique replacement should add '.'
        let _cands_dot: Vec<String> = cands.iter().map(|t| format!("{}.", t)).collect();
        let replacement = if cands.len() == 1 {
            Some(format!("{}f={}.", prefix, cands[0]))
        } else {
            None
        };
        Completion {
            candidates: cands,
            replacement,
        }
    }
}

fn prefix_matches(prefix: &str, options: &[String]) -> Vec<String> {
    options
        .iter()
        .filter(|o| o.starts_with(prefix))
        .cloned()
        .collect()
}

fn completion_from(
    prefix: &str,
    field: &str,
    mid: &str,
    cands: &[String],
    _seg: &str,
) -> Completion {
    let replacement = unique_replacement(prefix, field, mid, cands, "");
    Completion {
        candidates: cands.to_vec(),
        replacement,
    }
}

fn unique_replacement(
    prefix: &str,
    field: &str,
    mid: &str,
    cands: &[String],
    _seg: &str,
) -> Option<String> {
    if cands.len() == 1 {
        Some(format!("{}{}{}{}", prefix, field, mid, cands[0]))
    } else {
        None
    }
}

// -------- minimal JSON scraping (deterministic engine output) --------

pub fn extract_schema_table_names(json: &str) -> Vec<String> {
    // rows look like: ["users","table",2,3,true]
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    // find "rows":[
    let needle = b"\"rows\":[";
    let mut i = if let Some(pos) = find_bytes(bytes, needle) {
        pos + needle.len()
    } else {
        return out;
    };
    while i < bytes.len() {
        if bytes[i] == b'[' {
            // start of row: ["name",...
            if let Some(name) = parse_first_string_in_array(bytes, i) {
                // skip internal? engine already filters, but be safe
                if !name.starts_with("sqlite_") {
                    out.push(name);
                }
                // skip to end of this row
                i = skip_array(bytes, i);
                continue;
            }
        }
        if bytes[i] == b']' {
            break;
        }
        i += 1;
    }
    out
}

pub fn extract_describe_column_names(json: &str) -> Vec<String> {
    // rows look like: [0,"id","INTEGER",false,true,true]
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    let needle = b"\"rows\":[";
    let mut i = match find_bytes(bytes, needle) {
        Some(p) => p + needle.len(),
        None => return out,
    };
    while i < bytes.len() {
        if bytes[i] == b'[' {
            // parse row, get second element (index 1) which is name
            if let Some(name) = parse_nth_string_in_array(bytes, i, 1) {
                out.push(name);
            }
            i = skip_array(bytes, i);
            continue;
        }
        if bytes[i] == b']' {
            break;
        }
        i += 1;
    }
    out
}

pub fn extract_action_names(json: &str) -> Vec<String> {
    // hello json has actions:[{"action":"hello/help",...}, ...] or manual has actions:["select",...]
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    // look for "actions":[
    let needle = b"\"actions\":[";
    let mut i = match find_bytes(bytes, needle) {
        Some(p) => p + needle.len(),
        None => return out,
    };
    while i < bytes.len() {
        if bytes[i] == b']' {
            break;
        }
        if bytes[i] == b'"' {
            if let Some((s, next)) = parse_json_string(bytes, i) {
                // could be "select" style
                // split aliases like "hello/help"
                for part in s.split('/') {
                    let p = part.trim().to_string();
                    if !p.is_empty() && !out.contains(&p) {
                        out.push(p);
                    }
                }
                i = next;
                continue;
            }
        }
        if bytes[i] == b'{' {
            // simpler: scan for "action":"..." inside object
            let end = skip_object(bytes, i);
            let obj = &json[i..end.min(json.len())];
            if let Some(val) = extract_first_string_field(obj, "action") {
                for part in val.split('/') {
                    let p = part.trim().to_string();
                    if !p.is_empty() && !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

pub fn extract_operators(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    let needle = b"\"filter_ops\":[";
    let mut i = match find_bytes(bytes, needle) {
        Some(p) => p + needle.len(),
        None => return out,
    };
    while i < bytes.len() {
        if bytes[i] == b']' {
            break;
        }
        if bytes[i] == b'{' {
            let end = skip_object(bytes, i);
            let obj = &json[i..end.min(json.len())];
            if let Some(val) = extract_first_string_field(obj, "op") {
                if !out.contains(&val) {
                    out.push(val);
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

fn extract_first_string_field(obj: &str, field: &str) -> Option<String> {
    let needle = format!("\"{}\":\"", field);
    let pos = obj.find(&needle)?;
    let start = pos + needle.len();
    let rest = &obj[start..];
    // read until unescaped quote
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                } else {
                    break;
                }
            }
            '"' => return Some(out),
            _ => out.push(c),
        }
    }
    None
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    for i in 0..=hay.len() - needle.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
    }
    None
}

fn parse_json_string(bytes: &[u8], i: usize) -> Option<(String, usize)> {
    if *bytes.get(i)? != b'"' {
        return None;
    }
    let mut j = i + 1;
    let mut out = String::new();
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                j += 1;
                if j >= bytes.len() {
                    break;
                }
                out.push(bytes[j] as char);
                j += 1;
            }
            b'"' => return Some((out, j + 1)),
            c => {
                out.push(c as char);
                j += 1;
            }
        }
    }
    None
}

fn parse_first_string_in_array(bytes: &[u8], i: usize) -> Option<String> {
    parse_nth_string_in_array(bytes, i, 0)
}

fn parse_nth_string_in_array(bytes: &[u8], i: usize, nth: usize) -> Option<String> {
    if *bytes.get(i)? != b'[' {
        return None;
    }
    let mut j = i + 1;
    let mut str_idx = 0usize;
    while j < bytes.len() {
        match bytes[j] {
            b']' => return None,
            b'"' => {
                let (s, next) = parse_json_string(bytes, j)?;
                if str_idx == nth {
                    return Some(s);
                }
                str_idx += 1;
                j = next;
            }
            b'[' => {
                j = skip_array(bytes, j);
            }
            b'{' => {
                j = skip_object(bytes, j);
            }
            _ => {
                j += 1;
            }
        }
    }
    None
}

fn skip_array(bytes: &[u8], i: usize) -> usize {
    if i >= bytes.len() || bytes[i] != b'[' {
        return i + 1;
    }
    let mut depth = 0i32;
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'"' => {
                if let Some((_, next)) = parse_json_string(bytes, j) {
                    j = next;
                    continue;
                } else {
                    return bytes.len();
                }
            }
            b'[' => {
                depth += 1;
                j += 1;
            }
            b']' => {
                depth -= 1;
                j += 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {
                j += 1;
            }
        }
    }
    j
}

fn skip_object(bytes: &[u8], i: usize) -> usize {
    if i >= bytes.len() || bytes[i] != b'{' {
        return i + 1;
    }
    let mut depth = 0i32;
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'"' => {
                if let Some((_, next)) = parse_json_string(bytes, j) {
                    j = next;
                    continue;
                } else {
                    return bytes.len();
                }
            }
            b'{' => {
                depth += 1;
                j += 1;
            }
            b'}' => {
                depth -= 1;
                j += 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {
                j += 1;
            }
        }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_meta() -> Meta {
        let mut columns = BTreeMap::new();
        columns.insert(
            "users".to_string(),
            alloc::vec!["id".into(), "name".into(), "role".into()],
        );
        columns.insert(
            "posts".to_string(),
            alloc::vec!["id".into(), "user_id".into(), "title".into()],
        );
        Meta {
            actions: alloc::vec![
                "select".into(),
                "schema".into(),
                "describe".into(),
                "rels".into(),
                "manual".into(),
                "check".into(),
                "hello".into()
            ],
            operators: alloc::vec![
                "~~".into(),
                "<>".into(),
                "==".into(),
                "~".into(),
                "<".into(),
                ">".into()
            ],
            tables: alloc::vec!["posts".into(), "users".into()],
            columns,
        }
    }

    #[test]
    fn completes_action() {
        let m = sample_meta();
        let c = complete_line("a=sel", &m);
        assert_eq!(c.replacement, Some("a=select".to_string()));
    }

    #[test]
    fn completes_table() {
        let m = sample_meta();
        let c = complete_line("t=us", &m);
        assert_eq!(c.replacement, Some("t=users".to_string()));
    }

    #[test]
    fn completes_join_table() {
        let m = sample_meta();
        let c = complete_line("t=users+po", &m);
        assert_eq!(c.replacement, Some("t=users+posts".to_string()));
    }

    #[test]
    fn completes_filter_column() {
        let m = sample_meta();
        let c = complete_line("t=users,f=users.na", &m);
        assert_eq!(c.replacement, Some("t=users,f=users.name".to_string()));
    }

    #[test]
    fn completes_operator() {
        let m = sample_meta();
        let c = complete_line("t=users,f=users.name~", &m);
        // "~" is prefix of "~~" and also exact "~"; ambiguous
        assert!(c.candidates.contains(&"~".to_string()));
        assert!(c.candidates.contains(&"~~".to_string()));
    }

    #[test]
    fn unique_prefix_table() {
        let m = sample_meta();
        let c = complete_line("t=p", &m);
        assert_eq!(c.replacement, Some("t=posts".to_string()));
    }
}
