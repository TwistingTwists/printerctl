//! Step 1 & 2: detect printers on the LAN and test reachability.
//! Pure std — no external crates. A host with the raw-print port (9100) open
//! is treated as a printer, the same path the phone/Wi-Fi uses.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Find this machine's primary IPv4 by opening a UDP socket toward a public
/// address. No packets are actually sent; the OS just picks the outbound iface.
pub fn local_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    }
}

/// Step 2: is `ip:port` reachable within `timeout`?
pub fn probe(ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
    TcpStream::connect_timeout(&SocketAddr::new(IpAddr::V4(ip), port), timeout).is_ok()
}

/// Step 1: scan the local /24 for hosts with `port` open. Returns sorted IPs.
pub fn detect(port: u16, timeout: Duration) -> Vec<Ipv4Addr> {
    let local = match local_ipv4() {
        Some(ip) => ip,
        None => return Vec::new(),
    };
    let o = local.octets();
    let (tx, rx) = mpsc::channel();
    let mut handles = Vec::with_capacity(254);
    for last in 1..=254u8 {
        let ip = Ipv4Addr::new(o[0], o[1], o[2], last);
        if ip == local {
            continue; // skip ourselves
        }
        let tx = tx.clone();
        handles.push(thread::spawn(move || {
            if probe(ip, port, timeout) {
                let _ = tx.send(ip);
            }
        }));
    }
    drop(tx); // so rx ends once every worker's clone is gone
    let mut found: Vec<Ipv4Addr> = rx.iter().collect();
    for h in handles {
        let _ = h.join();
    }
    found.sort();
    found
}
