//! printerctl — composable network-printer CLI.
//!
//!   printerctl detect                 # 1. find printers on the LAN
//!   printerctl test [IP]              # 2. test the connection
//!   printerctl page  FILE.pdf N       # 3. print one page, wait for it
//!   printerctl pages FILE.pdf A B     # 4. print a range, one at a time
//!
//! Defaults: queue EPSON_L3150_net (or $PRINTERCTL_QUEUE), grayscale,
//! single-sided, 1 copy, port 9100. Each subcommand stands alone and the
//! higher ones compose the lower ones.

mod jobs;
mod scan;

use std::net::Ipv4Addr;
use std::process::exit;
use std::time::Duration;

const DEFAULT_QUEUE: &str = "EPSON_L3150_net";
const DEFAULT_PORT: u16 = 9100;
const DEFAULT_DRAIN_SECS: u64 = 120;

fn usage() -> ! {
    eprintln!(
        "printerctl — detect, test, and print to a network printer\n\
\n\
USAGE:\n\
    printerctl detect [--port N] [--timeout-ms N]\n\
    printerctl test [IP] [--port N] [--timeout-ms N]\n\
    printerctl page  <file.pdf> <page> [print-opts]\n\
    printerctl pages <file.pdf> <first> <last> [print-opts]\n\
\n\
PRINT-OPTS:\n\
    --queue NAME    CUPS queue (default: {DEFAULT_QUEUE}, or $PRINTERCTL_QUEUE)\n\
    --color         color instead of grayscale\n\
    --duplex        two-sided instead of single-sided\n\
    --copies N      copies per page (default: 1)\n\
    --drain-secs N  max wait per page before calling it stuck (default: {DEFAULT_DRAIN_SECS})\n\
\n\
EXAMPLES:\n\
    printerctl detect\n\
    printerctl test 192.168.100.112\n\
    printerctl page  'anc med art cul.pdf' 9\n\
    printerctl pages 'anc med art cul.pdf' 10 12\n"
    );
    exit(2);
}

/// Remove `--name value` from args and return the value, if present.
fn take_opt(args: &mut Vec<String>, name: &str) -> Option<String> {
    let pos = args.iter().position(|a| a == name)?;
    if pos + 1 >= args.len() {
        eprintln!("error: {name} needs a value");
        exit(2);
    }
    let val = args.remove(pos + 1);
    args.remove(pos);
    Some(val)
}

/// Remove a boolean `--flag` from args; return whether it was present.
fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    if let Some(pos) = args.iter().position(|a| a == name) {
        args.remove(pos);
        true
    } else {
        false
    }
}

fn parse_u32(s: &str, what: &str) -> u32 {
    s.parse().unwrap_or_else(|_| {
        eprintln!("error: {what} must be a number, got '{s}'");
        exit(2);
    })
}

fn build_opts(args: &mut Vec<String>) -> jobs::Opts {
    let queue = take_opt(args, "--queue")
        .or_else(|| std::env::var("PRINTERCTL_QUEUE").ok())
        .unwrap_or_else(|| DEFAULT_QUEUE.to_string());
    let color = take_flag(args, "--color");
    let duplex = take_flag(args, "--duplex");
    let copies = take_opt(args, "--copies")
        .map(|s| parse_u32(&s, "--copies"))
        .unwrap_or(1);
    let drain = take_opt(args, "--drain-secs")
        .map(|s| parse_u32(&s, "--drain-secs") as u64)
        .unwrap_or(DEFAULT_DRAIN_SECS);
    jobs::Opts {
        queue,
        gray: !color,
        duplex,
        copies,
        drain_timeout: Duration::from_secs(drain),
    }
}

fn cmd_detect(mut args: Vec<String>) -> i32 {
    let port = take_opt(&mut args, "--port")
        .map(|s| parse_u32(&s, "--port") as u16)
        .unwrap_or(DEFAULT_PORT);
    let timeout = Duration::from_millis(
        take_opt(&mut args, "--timeout-ms")
            .map(|s| parse_u32(&s, "--timeout-ms") as u64)
            .unwrap_or(300),
    );
    let found = scan::detect(port, timeout);
    if found.is_empty() {
        eprintln!("no printer found with port {port} open on this subnet");
        return 1;
    }
    for ip in found {
        println!("{ip}"); // one IP per line — pipe into `test`
    }
    0
}

fn cmd_test(mut args: Vec<String>) -> i32 {
    let port = take_opt(&mut args, "--port")
        .map(|s| parse_u32(&s, "--port") as u16)
        .unwrap_or(DEFAULT_PORT);
    let timeout = Duration::from_millis(
        take_opt(&mut args, "--timeout-ms")
            .map(|s| parse_u32(&s, "--timeout-ms") as u64)
            .unwrap_or(1000),
    );
    // explicit IP, else auto-detect the first one
    let ip: Ipv4Addr = match args.first() {
        Some(s) => s.parse().unwrap_or_else(|_| {
            eprintln!("error: invalid IP '{s}'");
            exit(2);
        }),
        None => match scan::detect(port, Duration::from_millis(300)).first() {
            Some(&ip) => {
                eprintln!("(auto-detected {ip})");
                ip
            }
            None => {
                eprintln!("FAIL: no printer found to test");
                return 1;
            }
        },
    };
    if scan::probe(ip, port, timeout) {
        println!("OK: {ip}:{port} reachable");
        0
    } else {
        println!("FAIL: {ip}:{port} not reachable");
        1
    }
}

fn cmd_page(mut args: Vec<String>) -> i32 {
    let o = build_opts(&mut args);
    if args.len() != 2 {
        eprintln!("usage: printerctl page <file.pdf> <page> [print-opts]");
        return 2;
    }
    let pdf = args[0].clone();
    let n = parse_u32(&args[1], "page");
    if let Err(e) = validate_range(&pdf, n, n) {
        eprintln!("error: {e}");
        return 1;
    }
    match jobs::page(&pdf, n, &o) {
        Ok(()) => {
            println!("printed page {n}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn cmd_pages(mut args: Vec<String>) -> i32 {
    let o = build_opts(&mut args);
    if args.len() != 3 {
        eprintln!("usage: printerctl pages <file.pdf> <first> <last> [print-opts]");
        return 2;
    }
    let pdf = args[0].clone();
    let first = parse_u32(&args[1], "first");
    let last = parse_u32(&args[2], "last");
    if let Err(e) = validate_range(&pdf, first, last) {
        eprintln!("error: {e}");
        return 1;
    }
    match jobs::pages(&pdf, first, last, &o) {
        Ok(()) => {
            println!("done: printed pages {first}-{last}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn validate_range(pdf: &str, first: u32, last: u32) -> Result<(), String> {
    if !std::path::Path::new(pdf).is_file() {
        return Err(format!("PDF not found: {pdf}"));
    }
    if first == 0 || first > last {
        return Err(format!("bad range {first}-{last} (pages start at 1)"));
    }
    let total = jobs::page_count(pdf).map_err(|e| e.to_string())?;
    if last > total {
        return Err(format!("PDF has only {total} pages (asked up to {last})"));
    }
    Ok(())
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let cmd = args.remove(0);
    let code = match cmd.as_str() {
        "detect" => cmd_detect(args),
        "test" => cmd_test(args),
        "page" => cmd_page(args),
        "pages" => cmd_pages(args),
        "-h" | "--help" | "help" => {
            usage();
        }
        other => {
            eprintln!("unknown command: {other}\n");
            usage();
        }
    };
    exit(code);
}
