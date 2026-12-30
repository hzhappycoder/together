//! ACP engines start this binary as a stdio MCP server. The private local
//! endpoint exists only for this run. No HTTP listener or shared workspace file.
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix as transport;
#[cfg(windows)]
use windows as transport;

use super::{Cancel, Link, collaboration::tools};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_REQUEST: u64 = 16 * 1024 * 1024;

pub struct Bridge {
    dir: tempfile::TempDir,
    stop: Cancel,
    connected: Arc<AtomicBool>,
    pub spec: Value,
}

impl Bridge {
    pub fn directory(&self) -> &Path {
        self.dir.path()
    }

    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn new(link: Link) -> Result<Self> {
        let (mut listener, dir, path) = transport::Listener::bind()?;
        let stop = Cancel::default();
        let ending = stop.clone();
        let connected = Arc::new(AtomicBool::new(false));
        let ready = connected.clone();
        let spec = json!({"name":"together","command":env::current_exe()?,"args":["--mcp",path,crate::i18n::code()],"env":[]});
        crate::i18n::spawn(move || {
            while !ending.stopped() && !link.cancel.stopped() {
                let result = listener.serve(|line| {
                    if !line.ends_with('\n') || ending.stopped() || link.cancel.stopped() {
                        return None;
                    }
                    let p = serde_json::from_str::<Value>(line).ok()?;
                    ready.store(true, Ordering::Release);
                    if p["method"] == "tools/list" {
                        return Some("ok".into());
                    }
                    let result =
                        link.invoke(p["name"].as_str().unwrap_or(""), p["arguments"].clone());
                    let error = result.is_err();
                    let text = result.map(|v| v.to_string()).unwrap_or_else(|e| e);
                    Some(
                        json!({"content":[{"type":"text","text":text}],"isError":error})
                            .to_string(),
                    )
                });
                if result.is_err() {
                    thread::sleep(Duration::from_millis(15));
                }
            }
        });
        Ok(Self {
            dir,
            stop,
            connected,
            spec,
        })
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}

pub fn serve_stdio(path: &Path) -> Result<()> {
    for line in std::io::stdin().lock().lines() {
        let v: Value = serde_json::from_str(&line?)?;
        let Some(id) = v.get("id") else { continue };
        let p = &v["params"];
        let result = match v["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion":p["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"together","version":env!("CARGO_PKG_VERSION")}})
            }
            "tools/list" => {
                let mut sock = transport::connect(path)?;
                writeln!(sock, "{}", json!({"method":"tools/list"}))?;
                BufReader::new(sock).read_line(&mut String::new())?;
                json!({"tools":tools()})
            }
            "tools/call" => {
                let mut sock = transport::connect(path)?;
                writeln!(sock, "{p}")?;
                let mut reply = String::new();
                BufReader::new(sock).read_line(&mut reply)?;
                serde_json::from_str(&reply)?
            }
            "ping" => json!({}),
            _ => {
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":tr!("Unknown method")}})
                );
                continue;
            }
        };
        println!("{}", json!({"jsonrpc":"2.0","id":id,"result":result}));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_endpoints_exchange_unicode_and_close_independently() {
        let (mut first, _a, path) = transport::Listener::bind().unwrap();
        let (second, _b, other) = transport::Listener::bind().unwrap();
        assert_ne!(path, other);
        drop(second);
        assert!(transport::connect(&other).is_err());
        let server = crate::i18n::spawn(move || {
            for _ in 0..2 {
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                loop {
                    if first
                        .serve(|line| {
                            assert_eq!(line, "协作\n");
                            Some("response 答复".to_owned())
                        })
                        .is_ok()
                    {
                        break;
                    }
                    assert!(std::time::Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
            }
        });
        for _ in 0..2 {
            let mut client = transport::connect(&path).unwrap();
            writeln!(client, "协作").unwrap();
            let mut reply = String::new();
            BufReader::new(client).read_line(&mut reply).unwrap();
            assert_eq!(reply, "response 答复\n");
        }
        server.join().unwrap();
        assert!(transport::connect(&path).is_err());
    }
}
