//! Drain all three pipes independently. A blocked writer must never prevent cancellation.
use crate::{
    domain::{InstructionMode, Kind, preview},
    engine::{instructions, redact},
    i18n::spawn,
};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::Child,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

const MAX_LINE: usize = 16 * 1024 * 1024;
const MAX_DIAGNOSTIC: usize = 64 * 1024;
const INPUT_CAPACITY: usize = 32;
// Keep only a small number of parsed documents alive while a user reviews a request.
const OUTPUT_CAPACITY: usize = 2;

pub(super) struct Transport {
    stdin: Option<mpsc::SyncSender<Value>>,
    pub inbox: mpsc::Receiver<Result<Value>>,
    errors: Arc<Mutex<String>>,
    rejected_option: mpsc::Receiver<()>,
}

impl Transport {
    pub fn start(child: &mut Child, kind: Kind, mode: InstructionMode, text_mode: bool) -> Self {
        let mut pipe = child.stdin.take().expect("piped stdin");
        let (tx, rx) = mpsc::sync_channel::<Value>(INPUT_CAPACITY);
        let stdin = Some(tx);
        spawn(move || {
            for value in rx {
                if text_mode {
                    let _ = pipe.write_all(value.as_str().unwrap_or_default().as_bytes());
                    break;
                }
                if serde_json::to_writer(&mut pipe, &value).is_err()
                    || pipe.write_all(b"\n").is_err()
                    || pipe.flush().is_err()
                {
                    break;
                }
            }
        });
        let mut stdout = child.stdout.take().expect("piped stdout");
        let (tx, inbox) = mpsc::sync_channel(OUTPUT_CAPACITY);
        spawn(move || {
            if kind == Kind::Rovo {
                // Rovo uses HTTP for replies and stdout solely for service logs.
                let _ = io::copy(&mut stdout, &mut io::sink());
                return;
            }
            if let Err(error) = read_output(BufReader::new(stdout), text_mode, &tx) {
                let _ = tx.send(Err(error));
            }
        });
        let stderr = child.stderr.take().expect("piped stderr");
        let errors = Arc::new(Mutex::new(String::new()));
        let log = errors.clone();
        let (rejected, rejected_option) = mpsc::sync_channel(1);
        spawn(move || {
            let mut reader = BufReader::new(stderr);
            while let Ok(Some(line)) = bounded_line(&mut reader, MAX_DIAGNOSTIC) {
                let len = payload_len(&line);
                if len > MAX_DIAGNOSTIC {
                    // Drain an oversized diagnostic without retaining it or interpreting a
                    // partial line as a reason to restart an engine.
                    if !line.ends_with(b"\n") && reader.skip_until(b'\n').is_err() {
                        break;
                    }
                    continue;
                }
                let line = String::from_utf8_lossy(&line[..len]);
                if matches!(
                    mode,
                    InstructionMode::AppendFile | InstructionMode::KimiAgent
                ) && instructions::rejected_option(kind, &line)
                {
                    let _ = rejected.try_send(());
                }
                if !line.trim().is_empty() {
                    *log.lock().expect("stderr log") = redact(&preview(&line, 500));
                }
            }
        });
        Self {
            stdin,
            inbox,
            errors,
            rejected_option,
        }
    }

    pub fn error(&self) -> String {
        self.errors.lock().expect("stderr log").clone()
    }

    pub fn finish_input(&mut self) {
        self.stdin.take();
    }

    pub fn send(&self, value: Value) -> Result<()> {
        let stdin = self.stdin.as_ref().context(tr!("Engine closed"))?;
        match stdin.try_send(value) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(_)) => {
                bail!(tr!("The engine is not reading input. Its queue is full."))
            }
            Err(mpsc::TrySendError::Disconnected(_)) => bail!(tr!("Engine input closed")),
        }
    }

    pub fn rejected(&self) -> bool {
        self.rejected_option
            .recv_timeout(Duration::from_millis(100))
            .is_ok()
    }
}

// Retain at most the payload plus a possible CRLF. Do not wait for a newline
// when an engine keeps writing to the same record.
fn bounded_line(reader: &mut impl BufRead, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = reader.take((max + 1) as u64).read_until(b'\n', &mut line)?;
    if n == max + 1 && line.last() == Some(&b'\r') {
        reader.take(1).read_until(b'\n', &mut line)?;
    }
    Ok((n > 0).then_some(line))
}

fn payload_len(bytes: &[u8]) -> usize {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
        .len()
}

fn read_output(
    mut reader: impl BufRead,
    text_mode: bool,
    tx: &mpsc::SyncSender<Result<Value>>,
) -> Result<()> {
    while let Some(bytes) =
        bounded_line(&mut reader, MAX_LINE).context(tr!("Could not read engine output."))?
    {
        let len = payload_len(&bytes);
        if len > MAX_LINE {
            bail!(tr!(
                "An engine output line exceeds 16 MiB. The turn was stopped."
            ));
        }
        let mut line = String::from_utf8(bytes).context(tr!("Could not read engine output."))?;
        line.truncate(len);
        let value = if text_mode {
            Value::String(line)
        } else if let Ok(v) = serde_json::from_str(&line) {
            v
        } else {
            continue;
        };
        if tx.send(Ok(value)).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_bounded_before_parsing_and_accept_crlf_and_eof() {
        let mut input = b"abc\r\n\n1234567890".as_slice();
        let mut read = || {
            bounded_line(&mut input, 3)
                .unwrap()
                .map(|line| payload_len(&line))
        };
        assert_eq!(read(), Some(3));
        assert_eq!(read(), Some(0));
        assert_eq!(read(), Some(4));
        assert_eq!(input, b"567890");
        let (tx, rx) = mpsc::sync_channel(2);
        read_output(b"ignored\n42\r\ntrue".as_slice(), false, &tx).unwrap();
        assert_eq!(rx.recv().unwrap().unwrap(), 42);
        assert_eq!(rx.recv().unwrap().unwrap(), true);
        read_output(b"\r\ntext".as_slice(), true, &tx).unwrap();
        assert_eq!(rx.recv().unwrap().unwrap(), "");
        assert_eq!(rx.recv().unwrap().unwrap(), "text");
    }

    #[test]
    fn a_full_input_queue_returns_an_error_without_blocking_or_overwriting() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut transport = Transport {
            stdin: Some(tx),
            inbox: mpsc::channel().1,
            errors: Default::default(),
            rejected_option: mpsc::channel().1,
        };
        transport.send(1.into()).unwrap();
        assert!(transport.send(2.into()).is_err());
        assert_eq!(rx.try_recv().unwrap(), 1);
        transport.send(3.into()).unwrap();
        transport.finish_input();
        assert_eq!(rx.try_recv().unwrap(), 3);
        assert!(transport.send(4.into()).is_err());
    }
}
