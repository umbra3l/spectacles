use std::net::{IpAddr, UdpSocket};
use std::path::PathBuf;
use std::process::ExitCode;

use spectacles_sync::{Config, DEFAULT_PORT, start};

fn main() -> ExitCode {
    let mut config = Config::new("spectacles-sync.db");
    config.port = DEFAULT_PORT;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                let Some(value) = args.next() else {
                    return usage("--host needs a value");
                };
                config.host = value;
            }
            "--port" => {
                let Some(value) = args.next() else {
                    return usage("--port needs a value");
                };
                match value.parse::<u16>() {
                    Ok(port) => config.port = port,
                    Err(_) => return usage("--port must be a number from 0 to 65535"),
                }
            }
            "--db" => {
                let Some(value) = args.next() else {
                    return usage("--db needs a path");
                };
                config.db_path = PathBuf::from(value);
            }
            "--lan" => config.host = "0.0.0.0".to_string(),
            "--help" | "-h" => return help(),
            other => return usage(&format!("unknown argument: {other}")),
        }
    }
    let running = match start(config) {
        Ok(running) => running,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Spectacles sync server listening on http://{}",
        running.addr
    );
    if running.addr.ip().is_unspecified() {
        if let Some(ip) = primary_lan_ip() {
            println!("LAN clients: http://{ip}:{}", running.addr.port());
        } else {
            println!(
                "LAN clients: use http://<this-machine-lan-ip>:{}",
                running.addr.port()
            );
        }
    } else {
        println!("LAN clients: restart with --lan (or --host 0.0.0.0) to accept other devices");
    }
    println!("Data: SQLite database next to the path passed to --db (default spectacles-sync.db)");
    loop {
        std::thread::park();
    }
}

/// Best-effort primary outbound IPv4 (no packets are sent; the UDP connect only picks a route).
fn primary_lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

fn usage(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    eprintln!("run with --help for usage");
    ExitCode::FAILURE
}

fn help() -> ExitCode {
    println!(
        "spectacles-sync {}\n\n\
         Usage: spectacles-sync [--host ADDR] [--port PORT] [--db PATH] [--lan]\n\n\
         Options:\n\
           --host ADDR   Address to bind (default 127.0.0.1)\n\
           --port PORT   Port to bind (default {DEFAULT_PORT})\n\
           --db PATH     SQLite database file (default spectacles-sync.db)\n\
           --lan         Shorthand for --host 0.0.0.0 (accept LAN devices)\n\
           --help        Show this help",
        env!("CARGO_PKG_VERSION"),
    );
    ExitCode::SUCCESS
}
