use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::process::{self, Command};

use ldlt_sql::shell::{complete_line, load_metadata, Meta};

fn main() {
    let mut args = env::args();
    let _prog = args.next();
    let db_path = match args.next() {
        Some(v) => v,
        None => {
            eprintln!("usage: shell <db-path>");
            eprintln!("example: cargo run --quiet --bin shell -- tests/fixtures/happy_v0.db");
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

    let meta = load_metadata(&db);

    println!("ldlt-sql shell (db: {})", db_path);
    println!("type 'help' for engine manual, 'quit' to exit, TAB for completion");
    println!();

    // Show engine self-intro on start.
    run_and_print(&db, "a=hello");

    if is_tty() {
        repl_raw(&db, &meta);
    } else {
        repl_plain(&db, &meta);
    }
}

fn run_and_print(db: &[u8], command: &str) {
    let mut out = vec![0u8; ldlt_sql::MAX_JSON_OUT];
    match ldlt_sql::execute_to_json(db, command, &mut out) {
        Ok(n) => {
            let s = std::str::from_utf8(&out[..n]).unwrap_or("{\"ok\":false}");
            println!("{}", s);
        }
        Err(e) => {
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

fn is_tty() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn repl_plain(db: &[u8], _meta: &Meta) {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    loop {
        print!("sql> ");
        let _ = stdout.flush();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).is_err() {
            break;
        }
        if line.is_empty() {
            println!();
            break;
        }
        let cmd = line.trim().to_string();
        if cmd.is_empty() {
            continue;
        }
        match cmd.as_str() {
            "quit" | "exit" | ".exit" | ".quit" => {
                println!("bye");
                break;
            }
            "help" | "?" => {
                run_and_print(db, "a=hello");
                continue;
            }
            _ => {}
        }
        run_and_print(db, &cmd);
    }
}

// -------- raw terminal mode (unix, no deps) --------

struct RawMode {
    original: String,
}

impl RawMode {
    fn enter() -> Option<Self> {
        let original = stty_get()?;
        let variants: &[&[&str]] = &[
            &["-echo", "-icanon", "min", "1", "time", "0"],
            &["cbreak", "-echo", "min", "1", "time", "0"],
            &["cbreak", "-echo"],
            &["raw", "-echo"],
            // macOS device flag
            &[
                "-f", "/dev/tty", "-echo", "-icanon", "min", "1", "time", "0",
            ],
            &["-f", "/dev/tty", "cbreak", "-echo"],
            // linux device flag
            &[
                "-F", "/dev/tty", "-echo", "-icanon", "min", "1", "time", "0",
            ],
        ];
        for args in variants {
            let ok = Command::new("stty")
                .args(*args)
                .status()
                .ok()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                return Some(RawMode { original });
            }
        }
        None
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = Command::new("stty").arg(&self.original).status();
    }
}

fn stty_get() -> Option<String> {
    let variants: &[&[&str]] = &[
        &["-g"],
        &["-f", "/dev/tty", "-g"],
        &["-F", "/dev/tty", "-g"],
    ];
    for args in variants {
        if let Ok(out) = Command::new("stty").args(*args).output() {
            if out.status.success() {
                let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn repl_raw(db: &[u8], meta: &Meta) {
    let _raw = match RawMode::enter() {
        Some(r) => r,
        None => {
            eprintln!(
                "(tab completion unavailable: could not enable raw tty mode; using plain mode)"
            );
            repl_plain(db, meta);
            return;
        }
    };

    let mut stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut line = String::new();
    let prompt = "sql> ";

    print_prompt(&mut stdout, prompt, &line);

    let mut buf = [0u8; 1];
    loop {
        let n = match stdin.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        let b = buf[0];
        match b {
            b'\t' => {
                let comp = complete_line(&line, meta);
                if let Some(rep) = comp.replacement {
                    line = rep;
                    redraw(&mut stdout, prompt, &line);
                } else if comp.candidates.len() > 1 {
                    // show options
                    print!("\r\n");
                    print_candidates(&mut stdout, &comp.candidates);
                    redraw(&mut stdout, prompt, &line);
                } else {
                    // no match / no-op
                }
            }
            b'\r' | b'\n' => {
                print!("\r\n");
                let cmd = line.trim().to_string();
                line.clear();
                if cmd.is_empty() {
                    print_prompt(&mut stdout, prompt, &line);
                    continue;
                }
                match cmd.as_str() {
                    "quit" | "exit" | ".exit" | ".quit" => {
                        println!("bye\r");
                        break;
                    }
                    "help" | "?" => {
                        run_and_print_raw(db, "a=hello");
                        print_prompt(&mut stdout, prompt, &line);
                        continue;
                    }
                    _ => {}
                }
                run_and_print_raw(db, &cmd);
                print_prompt(&mut stdout, prompt, &line);
            }
            0x7f | 0x08 => {
                if !line.is_empty() {
                    line.pop();
                    redraw(&mut stdout, prompt, &line);
                }
            }
            0x03 => {
                // Ctrl-C
                print!("^C\r\n");
                line.clear();
                print_prompt(&mut stdout, prompt, &line);
            }
            0x04 => {
                // Ctrl-D
                if line.is_empty() {
                    print!("bye\r\n");
                    break;
                }
            }
            c if (0x20..0x7f).contains(&c) => {
                line.push(c as char);
                // echo char
                let _ = stdout.write_all(&[c]);
                let _ = stdout.flush();
            }
            _ => {}
        }
    }
}

fn print_prompt(stdout: &mut io::Stdout, prompt: &str, line: &str) {
    print!("{}{}", prompt, line);
    let _ = stdout.flush();
}

fn redraw(stdout: &mut io::Stdout, prompt: &str, line: &str) {
    // carriage return + clear line + redraw
    print!("\r\x1b[2K{}{}", prompt, line);
    let _ = stdout.flush();
}

fn print_candidates(stdout: &mut io::Stdout, cands: &[String]) {
    let mut line = String::new();
    for (i, c) in cands.iter().enumerate() {
        if i > 0 {
            line.push_str("  ");
        }
        line.push_str(c);
    }
    print!("{}\r\n", line);
    let _ = stdout.flush();
}

fn run_and_print_raw(db: &[u8], command: &str) {
    // In raw mode we need \r\n line endings.
    let mut out = vec![0u8; ldlt_sql::MAX_JSON_OUT];
    match ldlt_sql::execute_to_json(db, command, &mut out) {
        Ok(n) => {
            let s = std::str::from_utf8(&out[..n]).unwrap_or("{\"ok\":false}");
            print!("{}\r\n", s);
        }
        Err(e) => {
            let phase = e.phase();
            let msg = escape_json_string(&e.to_string());
            let hint = if phase == "parse" {
                "try: a=hello (engine manual), a=manual (db ABI), a=schema, t=<table>,a=describe"
            } else if phase == "validate" {
                "try: a=schema, t=<table>,a=describe, t=<table>,a=rels, or a=check to plan"
            } else {
                "try: a=check to validate, or a=hello for engine manual"
            };
            print!(
                "{{\"ok\":false,\"phase\":\"{}\",\"error\":\"{}\",\"hint\":\"{}\"}}\r\n",
                phase,
                msg,
                escape_json_string(hint)
            );
        }
    }
    let _ = io::stdout().flush();
}
