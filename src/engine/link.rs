//! Workers use the current turn's credentials to send events and wait for tool results or
//! approval.
use super::redact;
use crate::domain::{Activity, ActivityKind, Status, Ticket, TurnPhase};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Default)]
pub struct Cancel {
    stop: Arc<AtomicBool>,
    wrap_up: Arc<AtomicBool>,
}
impl Cancel {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release)
    }

    pub(crate) fn request_wrap_up(&self) {
        self.wrap_up.store(true, Ordering::Release)
    }

    pub(super) fn wrapping_up(&self) -> bool {
        self.wrap_up.load(Ordering::Acquire)
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// The first usage report enqueues a slot. Further reports replace its contents
/// until the runtime consumes it. Each slot belongs to exactly one ticket.
#[derive(Clone, Default)]
pub struct Usage(Arc<Mutex<Option<Activity>>>);

impl Usage {
    pub(crate) fn take(self) -> Activity {
        self.0
            .lock()
            .expect("usage slot")
            .take()
            .expect("one signal per occupied slot")
    }
}

pub enum Signal {
    Finished(Result<String, String>),
    Connected(crate::domain::Engine),
    Session(String),
    Instructions(crate::domain::InstructionMode),
    SessionLost,
    Phase(TurnPhase),
    Work(Activity),
    Usage(Usage),
    Tool(Value, mpsc::Sender<Result<Value, String>>),
    Approval {
        title: String,
        detail: String,
        reply: mpsc::Sender<bool>,
    },
    Unconfirmed,
}

#[derive(Clone)]
pub struct Link {
    pub ticket: Ticket,
    pub data_dir: std::path::PathBuf,
    tx: mpsc::SyncSender<(Ticket, Signal)>,
    usage: Usage,
    pub cancel: Cancel,
}

impl Link {
    pub fn new(
        ticket: Ticket,
        data_dir: std::path::PathBuf,
        tx: mpsc::SyncSender<(Ticket, Signal)>,
        cancel: Cancel,
    ) -> Self {
        Self {
            ticket,
            data_dir,
            tx,
            cancel,
            usage: Usage::default(),
        }
    }

    pub(super) fn usage(&self, title: String, detail: String) {
        let next = Activity {
            kind: ActivityKind::RunInfo,
            key: "usage".into(),
            title,
            detail,
            status: Status::Info,
        };
        let first = self
            .usage
            .0
            .lock()
            .expect("usage slot")
            .replace(next)
            .is_none();
        if first {
            self.emit(Signal::Usage(self.usage.clone()));
        }
    }

    pub fn emit(&self, s: Signal) {
        if self.cancel.stopped()
            && matches!(s, Signal::Work(_) | Signal::Usage(_) | Signal::Phase(_))
        {
            return;
        }
        let _ = self.tx.send((self.ticket, s));
    }

    pub fn note(&self, title: impl Into<String>, detail: impl Into<String>, status: Status) {
        self.emit(Signal::Work(Activity::new(title, detail, status)))
    }

    pub(super) fn run_info(&self, title: impl Into<String>, detail: impl Into<String>) {
        self.emit(Signal::Work(Activity {
            kind: ActivityKind::RunInfo,
            ..Activity::new(title, detail, Status::Info)
        }));
    }

    pub(super) fn progress(&self, text: &str) {
        if !text.trim().is_empty() {
            self.emit(Signal::Work(Activity {
                kind: ActivityKind::Progress,
                ..Activity::new(tr!("Progress update"), redact(text), Status::Info)
            }));
        }
    }

    // Plan notifications are snapshots at a specific point in the conversation.
    pub(super) fn plan(&self, explanation: Option<&str>, entries: &Value, field: &str) {
        let mut lines = Vec::new();
        if let Some(note) = explanation.filter(|s| !s.trim().is_empty()) {
            lines.push(note.to_owned());
        }
        for entry in entries.as_array().into_iter().flatten() {
            if let Some(text) = entry[field].as_str().filter(|s| !s.trim().is_empty()) {
                lines.push(match entry["status"].as_str() {
                    Some("completed") => tr!("Done · {}", text),
                    Some("inProgress" | "in_progress") => tr!("In progress · {}", text),
                    Some("pending") => tr!("Pending · {}", text),
                    _ => text.to_owned(),
                });
            }
        }
        if !lines.is_empty() {
            self.emit(Signal::Work(Activity {
                kind: ActivityKind::Plan,
                ..Activity::new(tr!("Work plan"), redact(&lines.join("\n")), Status::Info)
            }));
        }
    }

    pub fn ask_once(&self, title: String, detail: String) -> bool {
        if self.cancel.stopped() || detail.trim().is_empty() {
            return false;
        }
        // The user needs to see the complete action before authorizing it.
        // Never ask for approval based on partial or masked content.
        if redact(&detail) != detail {
            self.note(
                tr!("Additional permission denied"),
                tr!(
                    "The request contains sensitive information or is too long to display in full."
                ),
                Status::Failed,
            );
            return false;
        }
        let (reply, rx) = mpsc::channel();
        self.emit(Signal::Approval {
            title,
            detail,
            reply,
        });
        while !self.cancel.stopped() {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(allowed) => return allowed && !self.cancel.stopped(),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        false
    }

    pub fn invoke(&self, tool: &str, mut args: Value) -> Result<Value, String> {
        let action = tool
            .strip_prefix("together_")
            .ok_or(tr!("Unknown collaboration action"))?;
        let obj = args
            .as_object_mut()
            .ok_or(tr!("Expected an object for arguments"))?;
        obj.retain(|_, v| !v.is_null());
        obj.insert("action".into(), json!(action));
        let (tx, rx) = mpsc::channel();
        self.emit(Signal::Tool(args, tx));
        while !self.cancel.stopped() {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(r) => {
                    return r.map(|v| {
                        let mut result = if action == "discover" {
                            json!({"agents":v})
                        } else {
                            v
                        };
                        if self.cancel.wrapping_up() && result.is_object() {
                            result["wrap_up"] = crate::domain::finish_notice().into();
                        }
                        result
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        Err(tr!("Run stopped").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{AgentId, TaskId};

    #[test]
    fn usage_reports_share_one_slot_per_turn_and_preserve_control_order() {
        let (tx, rx) = mpsc::sync_channel(4);
        let ticket = Ticket {
            task: TaskId(1),
            actor: AgentId(1),
            serial: 1,
        };
        let a = Link::new(ticket, Default::default(), tx.clone(), Cancel::default());
        let b = Link::new(
            Ticket {
                serial: 2,
                ..ticket
            },
            Default::default(),
            tx,
            Cancel::default(),
        );
        a.usage("first".into(), "".into());
        b.usage("another turn".into(), "".into());
        a.emit(Signal::Session("session".into()));
        for n in 1..=10_000 {
            a.usage(n.to_string(), "".into());
        }
        a.emit(Signal::Finished(Ok("done".into())));
        for (serial, title) in [(1, "10000"), (2, "another turn")] {
            let (ticket, Signal::Usage(slot)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(ticket.serial, serial);
            assert_eq!(slot.take().title, title);
        }
        assert!(matches!(rx.try_recv(), Ok((_, Signal::Session(_)))));
        assert!(matches!(rx.try_recv(), Ok((_, Signal::Finished(_)))));
        b.usage("next".into(), "".into());
        let (_, Signal::Usage(slot)) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(slot.take().title, "next");
        assert!(rx.try_recv().is_err());
    }
}
