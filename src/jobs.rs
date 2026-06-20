//! Step 3 & 4: extract a page with qpdf and send it to a CUPS queue, then wait
//! for it to actually drain before returning. `pages` simply composes `page`.

use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Per-job print options. Defaults elsewhere: grayscale on, single-sided, 1 copy.
pub struct Opts {
    pub queue: String,
    pub gray: bool,
    pub duplex: bool,
    pub copies: u32,
    /// How long to wait for one page to leave the queue before declaring it stuck.
    pub drain_timeout: Duration,
}

fn err<S: Into<String>>(msg: S) -> Error {
    Error::new(ErrorKind::Other, msg.into())
}

/// Total pages in the PDF (via `qpdf --show-npages`).
pub fn page_count(pdf: &str) -> io::Result<u32> {
    let out = Command::new("qpdf").arg("--show-npages").arg(pdf).output()?;
    if !out.status.success() {
        return Err(err(format!(
            "qpdf failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .map_err(|_| err("could not parse page count from qpdf"))
}

/// Extract a single page into `dest` as a one-page PDF.
fn extract_page(pdf: &str, page: u32, dest: &Path) -> io::Result<()> {
    let status = Command::new("qpdf")
        .arg("--empty")
        .arg("--pages")
        .arg(pdf)
        .arg(page.to_string())
        .arg("--")
        .arg(dest)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(err(format!("qpdf could not extract page {page}")))
    }
}

/// Hand a file to the print queue via `lp`.
fn send(file: &Path, title: &str, o: &Opts) -> io::Result<()> {
    let mut c = Command::new("lp");
    c.arg("-d")
        .arg(&o.queue)
        .arg("-n")
        .arg(o.copies.to_string())
        .arg("-t")
        .arg(title)
        .arg("-o")
        .arg(if o.duplex {
            "sides=two-sided-long-edge"
        } else {
            "sides=one-sided"
        });
    if o.gray {
        c.arg("-o").arg("ColorModel=Gray");
    }
    c.arg(file);
    let out = c.output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(err(format!(
            "lp failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// True while the queue has any pending job.
fn queue_busy(queue: &str) -> bool {
    match Command::new("lpstat").arg("-o").arg(queue).output() {
        Ok(o) => !o.stdout.iter().all(|b| b.is_ascii_whitespace()),
        Err(_) => false,
    }
}

/// Block until the queue empties or we hit the drain timeout.
fn wait_drain(queue: &str, timeout: Duration) -> io::Result<()> {
    let start = Instant::now();
    while queue_busy(queue) {
        if start.elapsed() >= timeout {
            return Err(err(format!(
                "queue '{queue}' still busy after {}s — printer may be stuck (try: cancel -a {queue})",
                timeout.as_secs()
            )));
        }
        sleep(Duration::from_secs(2));
    }
    Ok(())
}

/// Step 3: print exactly one page and wait for it to finish.
pub fn page(pdf: &str, page_no: u32, o: &Opts) -> io::Result<()> {
    let mut dest: PathBuf = std::env::temp_dir();
    dest.push(format!("printerctl-{}-p{}.pdf", std::process::id(), page_no));

    extract_page(pdf, page_no, &dest)?;
    let send_res = send(&dest, &format!("page-{page_no}"), o);
    let drain_res = match &send_res {
        Ok(()) => wait_drain(&o.queue, o.drain_timeout),
        Err(_) => Ok(()),
    };
    let _ = std::fs::remove_file(&dest);
    send_res?;
    drain_res
}

/// Step 4: print an inclusive range, one page at a time. Stops on the first
/// page that gets stuck so jobs never pile up.
pub fn pages(pdf: &str, first: u32, last: u32, o: &Opts) -> io::Result<()> {
    for p in first..=last {
        println!("==> page {p} ...");
        page(pdf, p, o)?;
        println!("    page {p} printed.");
    }
    Ok(())
}
