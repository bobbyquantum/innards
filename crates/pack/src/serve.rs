//! A server for one folder and for this computer only.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Component, Path};
use std::{fs, thread};

use anyhow::{Context, Result};

pub fn serve(dir: &Path, port: u16) -> Result<()> {
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).with_context(|| format!("port {port} is taken"))?;
    println!("http://localhost:{port}  (ctrl+c ends it)");
    for visitor in door.incoming().flatten() {
        let dir = dir.to_path_buf();
        thread::spawn(move || answer(&visitor, &dir));
    }
    Ok(())
}

fn answer(mut to: &TcpStream, dir: &Path) -> Result<()> {
    let mut lines = BufReader::new(to).lines();
    let first = lines.next().context("nothing was asked")??;
    // The rest has to be read before the answer.
    lines.map_while(Result::ok).find(|l| l.is_empty());
    let path = first.split(' ').nth(1).unwrap_or("/");
    let path = path.split('?').next().unwrap_or(path).trim_start_matches('/');
    let path = Path::new(if path.is_empty() { "index.html" } else { path });
    let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    let (status, data) = match fs::read(dir.join(path)) {
        Ok(d) if inside => ("200 OK", d),
        _ => ("404 Not Found", b"There is nothing here.".to_vec()),
    };
    let kind = match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("webmanifest") => "application/manifest+json",
        _ => "text/plain; charset=utf-8",
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        data.len()
    );
    to.write_all(head.as_bytes())?;
    Ok(to.write_all(&data)?)
}
