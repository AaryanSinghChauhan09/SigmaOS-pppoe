//! pppoe — PPPoE discovery and session CLI.

use std::env;
use std::process::{Command, ExitCode, Stdio};

fn usage() -> ! {
    eprintln!("usage: pppoe discover IFACE [TIMEOUT]   PPPoE access concentrator scan\n       pppoe which                    backend paths\n       pppoe start IFACE USER PASS     pppoe-connect session (if installed)");
    std::process::exit(2);
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    match args[0].as_str() {
        "discover" | "scan" => {
            let iface = args.get(1).map(|s| s.as_str()).unwrap_or("eth0");
            let timeout = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(5);
            // run discovery capturing output so we can list ACs
            let tool = ["/usr/sbin/pppoe-discovery", "/sbin/pppoe-discovery"]
                .iter()
                .find(|p| std::path::Path::new(p).exists())
                .map(|s| s.to_string());
            let Some(tool) = tool else {
                eprintln!("pppoe: pppoe-discovery not installed");
                return ExitCode::FAILURE;
            };
            match Command::new(tool)
                .args(["-I", iface, "-t", &timeout.to_string()])
                .output()
            {
                Ok(o) => {
                    let text = String::from_utf8_lossy(&o.stdout);
                    let acs = sigmaos_pppoe::parse_discovery_output(&text);
                    if acs.is_empty() {
                        print!("{text}");
                    } else {
                        for ac in &acs {
                            println!(
                                "AC {} service={} ip={}",
                                ac.mac,
                                ac.service,
                                ac.ip.map(|i| i.to_string()).unwrap_or_else(|| "-".into())
                            );
                        }
                    }
                    ExitCode::from(if o.status.success() { 0 } else { 1 })
                }
                Err(e) => {
                    eprintln!("pppoe: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "which" => {
            for t in [
                "pppoe-discovery",
                "pppoe-start",
                "pppoe-stop",
                "pppoe-connect",
            ] {
                let found = ["/usr/sbin", "/sbin"]
                    .iter()
                    .any(|d| std::path::Path::new(&format!("{d}/{t}")).exists());
                println!("{t}: {}", if found { "found" } else { "MISSING" });
            }
            ExitCode::SUCCESS
        }
        "start" | "connect" => {
            let iface = args.get(1).map(|s| s.as_str()).unwrap_or("eth0");
            let user = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let pass = args.get(3).map(|s| s.as_str()).unwrap_or("");
            // try pppoe-connect then pppd with pppoe plugin
            for tool in ["pppoe-connect", "pppoe-start"] {
                let path = ["/usr/sbin", "/sbin"]
                    .iter()
                    .map(|d| format!("{d}/{tool}"))
                    .find(|p| std::path::Path::new(p).exists());
                if let Some(p) = path {
                    let st = Command::new(p)
                        .args([iface])
                        .env("USER", user)
                        .env("PPPOE_USER", user)
                        .env("PPPOE_PASS", pass)
                        .stdin(Stdio::null())
                        .status();
                    match st {
                        Ok(s) => return ExitCode::from(if s.success() { 0 } else { 1 }),
                        Err(e) => {
                            eprintln!("pppoe: {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
            }
            eprintln!("pppoe: no session tool (pppoe-connect/pppoe-start) installed");
            ExitCode::FAILURE
        }
        "stop" => {
            for tool in ["pppoe-stop"] {
                let path = ["/usr/sbin", "/sbin"]
                    .iter()
                    .map(|d| format!("{d}/{tool}"))
                    .find(|p| std::path::Path::new(p).exists());
                if let Some(p) = path {
                    return match Command::new(p).status() {
                        Ok(s) => ExitCode::from(if s.success() { 0 } else { 1 }),
                        Err(e) => {
                            eprintln!("pppoe: {e}");
                            ExitCode::FAILURE
                        }
                    };
                }
            }
            eprintln!("pppoe: pppoe-stop not installed");
            ExitCode::FAILURE
        }
        "-h" | "--help" | "help" => usage(),
        other => {
            eprintln!("pppoe: unknown command '{other}'");
            usage();
        }
    }
}
