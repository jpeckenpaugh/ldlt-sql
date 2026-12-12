use std::env;
use std::fs;
use std::process;

fn main() {
    let mut args = env::args();
    let _prog = args.next();
    let db_path = match args.next() {
        Some(v) => v,
        None => {
            eprintln!("usage: ldlt-sql <db-path> <command>");
            eprintln!("example: ldlt-sql tests/fixtures/happy_v0.db \"t=users,a=select\"");
            process::exit(2);
        }
    };
    let command = match args.next() {
        Some(v) => v,
        None => {
            eprintln!("missing command (example: \"t=users,a=select\")");
            process::exit(2);
        }
    };
    if args.next().is_some() {
        eprintln!("too many arguments");
        process::exit(2);
    }

    let db = match fs::read(&db_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: failed to read db '{}': {}", db_path, e);
            process::exit(1);
        }
    };

    let mut out = vec![0u8; ldlt_sql::MAX_JSON_OUT];
    match ldlt_sql::execute_to_json(&db, &command, &mut out) {
        Ok(n) => {
            let s = std::str::from_utf8(&out[..n]).unwrap_or("{\"ok\":false}");
            println!("{}", s);
        }
        Err(e) => {
            // Deterministic, simple error JSON with phase + bootstrap hint
            eprintln!("error: {}", e);
            let phase = e.phase();
            let msg = escape_json_string(&e.to_string());
            let hint = if phase == "parse" {
                "try: a=hello (engine manual), a=manual (db ABI), a=schema, t=<table>,a=describe"
            } else if phase == "validate" {
                "try: a=schema, t=<table>,a=describe, t=<table>,a=rels, or a=check to plan"
            } else {
                "try: a=check to validate, or a=hello for engine manual"
            };
            println!(
                "{{\"ok\":false,\"phase\":\"{}\",\"error\":\"{}\",\"hint\":\"{}\"}}",
                phase,
                msg,
                escape_json_string(hint)
            );
            process::exit(1);
        }
    }
}

fn escape_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}
