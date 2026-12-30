//! Serves the command layer over HTTP so the UI can be tested in a normal browser:
//! `PICU_DB=/tmp/copy.db cargo run --example serve`, then `pnpm dev`. Development only.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use picu_core::lectures::Lectures;
use picu_core::{App, Store};
use serde_json::{Value, json};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::var("PICU_DB")?);
    let mut app = App::new(Store::open(&path)?);
    // The Kuliah page is on if its database lies next to the other one.
    let lectures = path.with_file_name("lectures.db");
    if lectures.exists() {
        app.set_lectures(Some(Lectures::open(&lectures)?));
    }
    let listener = TcpListener::bind("127.0.0.1:1421")?;
    println!("http://127.0.0.1:1421");
    for stream in listener.incoming() {
        let stream = stream?;
        let mut reader = BufReader::new(&stream);
        let (mut line, mut length, mut is_json) = (String::new(), 0, false);
        while reader.read_line(&mut line)? > 2 {
            let header = line.to_ascii_lowercase();
            if let Some(value) = header.strip_prefix("content-length:") {
                length = value.trim().parse()?;
            }
            // A JSON content type forces other websites through a CORS preflight, which fails here.
            is_json |= header.starts_with("content-type: application/json");
            line.clear();
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let result = match serde_json::from_slice(&body) {
            Ok(command) if is_json => app.run(command).map_err(|e| e.to_string()),
            Ok(_) => Err("expected application/json".into()),
            Err(e) => Err(e.to_string()),
        };
        let (code, value) = result.map_or_else(|e| (400, json!(e)), |v: Value| (200, v));
        let text = value.to_string();
        write!(
            &stream,
            "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        )?;
    }
    Ok(())
}
