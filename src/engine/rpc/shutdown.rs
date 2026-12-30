use super::{Interrupt, Rpc};
use crate::engine::Signal;
use serde_json::json;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

impl Rpc {
    fn interrupt(&mut self, request: Interrupt) {
        let notification = match &request {
            Interrupt::Process => {
                if let Some(link) = &self.link {
                    link.emit(Signal::Unconfirmed);
                }
                return;
            }
            Interrupt::Claude { .. } => {
                json!({"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}})
            }
            Interrupt::Pi => json!({"id":"stop","type":"abort"}),
            Interrupt::Codex(active) => {
                self.id += 1;
                json!({"jsonrpc":"2.0","id":self.id,"method":"turn/interrupt","params":{"threadId":active.thread,"turnId":active.turn}})
            }
            Interrupt::Acp { session, .. } => {
                json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})
            }
        };
        let _ = self.send(notification);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(900) {
            match self.transport.inbox.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(v)) => {
                    let confirmed = match &request {
                        Interrupt::Process => false,
                        Interrupt::Claude { session } => {
                            v["type"] == "result"
                                && v["parent_tool_use_id"].is_null()
                                && session.as_deref().is_none_or(|s| v["session_id"] == s)
                        }
                        Interrupt::Pi => {
                            v["type"] == "agent_settled"
                                || (v["type"] == "agent_end" && v.get("willRetry").is_none())
                        }
                        Interrupt::Acp { prompt, .. } => {
                            v["id"] == *prompt
                                && v.get("method").is_none()
                                && v["result"]["stopReason"].is_string()
                        }
                        Interrupt::Codex(active) => {
                            let p = &v["params"];
                            v["method"] == "turn/completed"
                                && p["turn"]["id"] == active.turn
                                && p["threadId"].as_str().is_none_or(|id| id == active.thread)
                                && matches!(
                                    p["turn"]["status"].as_str(),
                                    Some("completed" | "interrupted" | "failed")
                                )
                        }
                    };
                    if confirmed {
                        return;
                    }
                }
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        // Terminating a local process group is not proof of turn completion.
        if let Some(link) = &self.link {
            link.emit(Signal::Unconfirmed)
        }
    }

    pub fn shutdown(&mut self) {
        if self.closed {
            return;
        }
        if self.cancel.stopped()
            && let Some(abort) = self.interrupt.take()
        {
            self.interrupt(abort)
        }
        self.finish_input();
        let start = Instant::now();
        let mut term = false;
        let mut forced = false;
        loop {
            if !term && (self.cancel.stopped() || start.elapsed() > Duration::from_millis(300)) {
                self.process.terminate(false);
                term = true;
            }
            match self.process.child.try_wait() {
                Ok(Some(_)) => {
                    // Probe helpers belong to this invocation. Normal turns can start
                    // user-requested background programs on Unix.
                    if self.cancel.stopped() || self.link.is_none() {
                        self.process.terminate(true);
                    }
                    break;
                }
                Err(_) if forced => break,
                Err(_) => {
                    self.process.terminate(true);
                    forced = true;
                }
                Ok(None) => {}
            }
            if forced && start.elapsed() > Duration::from_millis(1500) {
                break;
            }
            if !forced && start.elapsed() > Duration::from_millis(900) {
                self.process.terminate(true);
                forced = true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.closed = true;
    }
}

impl Drop for Rpc {
    fn drop(&mut self) {
        self.shutdown()
    }
}
