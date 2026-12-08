//! sigmaos-pppoe — PPPoE access concentrator/client toolkit.
//!
//! PPPoE discovery (PADI/PADO) via pppoe-discovery(8), session bring-up
//! via pppoe-start/pppoe-stop/pppoe-connect when present, and a pure-Rust
//! PPPoE header codec (RFC 2516) for packet inspection.

#![forbid(unsafe_code)]

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

// ---------------- PPPoE wire codec (RFC 2516) ----------------

pub const ETH_PPPOE_DISCOVERY: u16 = 0x8863;
pub const ETH_PPPOE_SESSION: u16 = 0x8864;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Padi = 0x09,
    Pado = 0x07,
    Paodi = 0x0A,
    Paod = 0x0C,
    Padg = 0x25,
    Pads = 0x29,
    Padt = 0x19,
    PadiOther = 0xFF,
}
impl Code {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0x09 => Code::Padi,
            0x07 => Code::Pado,
            0x0A => Code::Paodi,
            0x0C => Code::Paod,
            0x25 => Code::Padg,
            0x29 => Code::Pads,
            0x19 => Code::Padt,
            _ => Code::PadiOther,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Code::Padi => "PADI",
            Code::Pado => "PADO",
            Code::Paodi => "PADR",
            Code::Paod => "PADS",
            Code::Padg => "PADG",
            Code::Pads => "PADT",
            Code::Padt => "PADT",
            Code::PadiOther => "UNKNOWN",
        }
    }
}

/// PPPoE header: ver/type(1), code(1), session(2), length(2) = 6 bytes.
#[derive(Debug, Clone)]
pub struct Header {
    pub code: Code,
    pub session_id: u16,
    pub length: u16,
}

pub fn parse_header(pkt: &[u8]) -> Option<Header> {
    if pkt.len() < 6 {
        return None;
    }
    let ver_type = pkt[0];
    if ver_type >> 4 != 1 {
        return None; // version must be 1
    }
    Some(Header {
        code: Code::from_u8(pkt[1]),
        session_id: u16::from_be_bytes([pkt[2], pkt[3]]),
        length: u16::from_be_bytes([pkt[4], pkt[5]]),
    })
}

/// Build a PPPoE discovery packet (PADI/PADR) with tags.
/// tags: list of (type, value) raw bytes.
pub fn build_discovery(
    code: Code,
    host_mac: [u8; 6],
    acc_mac: [u8; 6],
    tags: &[(u16, Vec<u8>)],
) -> Vec<u8> {
    let mut payload = Vec::new();
    // Host-Uniq tag (type 1) = 4-byte magic + 4-byte seq
    payload.extend_from_slice(&1u16.to_be_bytes());
    payload.extend_from_slice(&4u16.to_be_bytes());
    payload.extend_from_slice(&[0x12, 0x34, 0x56, 0x78]);
    // Host-Name tag optional omitted
    for (t, v) in tags {
        payload.extend_from_slice(&t.to_be_bytes());
        payload.extend_from_slice(&(v.len() as u16).to_be_bytes());
        payload.extend_from_slice(v);
    }
    let mut pkt = Vec::with_capacity(6 + payload.len());
    pkt.push(0x11); // ver 1, type discovery
    pkt.push(code as u8);
    pkt.extend_from_slice(&0u16.to_be_bytes()); // session 0 for discovery
    pkt.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&payload);
    // Ethernet header: dst=acc_mac(broadcast-ish), src=host_mac, ethertype
    let mut frame = Vec::with_capacity(14 + pkt.len());
    frame.extend_from_slice(&acc_mac);
    frame.extend_from_slice(&host_mac);
    frame.extend_from_slice(&ETH_PPPOE_DISCOVERY.to_be_bytes());
    frame.extend_from_slice(&pkt);
    frame
}

// ---------------- backends ----------------

/// Locate pppoe-discovery.
pub fn find_discovery() -> Option<String> {
    for c in [
        "pppoe-discovery",
        "/usr/sbin/pppoe-discovery",
        "/sbin/pppoe-discovery",
    ] {
        if PathBuf::from(c).exists() {
            return Some(c.to_string());
        }
    }
    None
}

/// Locate pppoe session helpers.
pub fn find_session_tool(name: &str) -> Option<String> {
    for base in ["/usr/sbin", "/sbin", "/usr/bin", "/bin"] {
        let p = format!("{base}/{name}");
        if PathBuf::from(&p).exists() {
            return Some(p);
        }
    }
    None
}

/// Run pppoe-discovery on an interface.
pub fn discover(iface: &str, timeout_secs: u32) -> std::io::Result<ExitStatus> {
    let tool = find_discovery().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "pppoe-discovery not found")
    })?;
    Command::new(tool)
        .args(["-I", iface, "-t", &timeout_secs.to_string()])
        .status()
}

/// Parse `pppoe-discovery` text output into Access Concentrator entries.
#[derive(Debug, Clone)]
pub struct Ac {
    pub mac: String,
    pub ip: Option<Ipv4Addr>,
    pub service: String,
    pub host_uniq: String,
}

pub fn parse_discovery_output(text: &str) -> Vec<Ac> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        // typical: "AC MAC:xx:xx:xx:xx:xx IP:1.2.3.4 Service:NAME HostUniq:..."
        if !l.to_ascii_lowercase().contains("mac") {
            continue;
        }
        let mut mac = String::new();
        let mut ip = None;
        let mut service = String::new();
        for tok in l.split_whitespace() {
            if let Some(v) = tok.strip_prefix("MAC:") {
                mac = v.to_string();
            } else if let Some(v) = tok.strip_prefix("IP:") {
                ip = v.parse().ok();
            } else if let Some(v) = tok.strip_prefix("Service:") {
                service = v.to_string();
            }
        }
        if !mac.is_empty() {
            out.push(Ac {
                mac,
                ip,
                service,
                host_uniq: String::new(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_parse() {
        let pkt = [0x11, 0x09, 0x00, 0x00, 0x00, 0x04, 1, 2, 3, 4];
        let h = parse_header(&pkt).unwrap();
        assert_eq!(h.code, Code::Padi);
        assert_eq!(h.length, 4);
    }

    #[test]
    fn bad_version_rejected() {
        let pkt = [0x21, 0x09, 0, 0, 0, 0];
        assert!(parse_header(&pkt).is_none());
    }

    #[test]
    fn discovery_build_shape() {
        let frame = build_discovery(Code::Padi, [1; 6], [0xFF; 6], &[(0x0101, b"ACME".to_vec())]);
        assert_eq!(frame[12], 0x88);
        assert_eq!(frame[13], 0x63);
        let h = parse_header(&frame[14..]).unwrap();
        assert_eq!(h.code, Code::Padi);
    }

    #[test]
    fn parse_ac_output() {
        let t = "AC MAC:aa:bb:cc:dd:ee:ff IP:10.0.0.1 Service:HOME\nother line\n";
        let acs = parse_discovery_output(t);
        assert_eq!(acs.len(), 1);
        assert_eq!(acs[0].mac, "aa:bb:cc:dd:ee:ff");
        assert_eq!(acs[0].service, "HOME");
    }
}
