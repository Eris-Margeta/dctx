// SPDX-License-Identifier: Apache-2.0
//! Single-frame wire admission, precise failures and capability discovery.

use super::super::{EvidenceSource, FRAME_LIMIT, PacketRequest, Reason, domain::valid_name};
use super::EvidenceSession;
use serde::{Deserialize, Serialize};

/// Exact stdout and result category produced by the engine.
#[derive(Debug)]
pub struct Reply {
    /// Complete frame including LF. Empty only if the refusal would exceed its ceiling.
    pub bytes: Vec<u8>,
    /// Stable error for a blocked or refused operation.
    pub reason: Option<Reason>,
}

#[derive(Serialize)]
struct Failure<'a> {
    v: u32,
    id: Option<&'a str>,
    status: &'static str,
    reason: Reason,
}

impl Reply {
    /// Render a typed refusal, respecting a hard byte ceiling.
    pub fn refusal(id: Option<&str>, reason: Reason, limit: u64) -> Self {
        let status = if reason.exit_code() == 1 {
            "blocked"
        } else {
            "error"
        };
        let mut bytes = serde_json::to_vec(&Failure {
            v: 1,
            id: id.filter(|s| valid_name(s)),
            status,
            reason,
        })
        .unwrap_or_default();
        bytes.push(b'\n');
        if bytes.len() as u64 > limit {
            bytes.clear();
        }
        Self {
            bytes,
            reason: Some(reason),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    v: u32,
    id: String,
    op: String,
}

impl<S: EvidenceSource> EvidenceSession<S> {
    /// Execute a typed request and encode refusals within the caller's byte limit.
    pub fn respond(&mut self, req: &PacketRequest) -> Reply {
        match self.packet(req) {
            Ok(bytes) => Reply {
                bytes,
                reason: None,
            },
            Err(r) => Reply::refusal(Some(&req.id), r, req.limits.wire_bytes),
        }
    }

    /// Parse one packet frame. Reject unknown or duplicate request fields before reading.
    pub fn request(&mut self, input: &[u8]) -> Reply {
        if input.len() <= FRAME_LIMIT
            && let Ok(req) = serde_json::from_slice::<PacketRequest>(input)
        {
            return self.respond(&req);
        }
        Reply::refusal(None, Reason::Invalid, FRAME_LIMIT as u64)
    }
}

/// A synchronous session with a mandatory handshake and explicit close.
pub struct Stream<S> {
    engine: EvidenceSession<S>,
    ready: bool,
    closed: bool,
}

impl<S: EvidenceSource> Stream<S> {
    /// Start an unnegotiated session.
    #[must_use]
    pub fn new(source: S) -> Self {
        Self {
            engine: EvidenceSession::new(source),
            ready: false,
            closed: false,
        }
    }

    /// Start a stream with a configured authority and optional persistent storage.
    #[must_use]
    pub fn from_engine(engine: EvidenceSession<S>) -> Self {
        Self {
            engine,
            ready: false,
            closed: false,
        }
    }

    /// True after an explicit close or an unframeable reply.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Consume one frame, without its final LF.
    pub fn frame(&mut self, line: &[u8]) -> Reply {
        let invalid = || Reply::refusal(None, Reason::Invalid, FRAME_LIMIT as u64);
        if self.closed || line.len() > FRAME_LIMIT {
            return invalid();
        }
        if let Ok(c) = serde_json::from_slice::<Control>(line) {
            if !valid_name(&c.id) || c.v != 1 {
                return invalid();
            }
            let reply = match c.op.as_str() {
                "hello" => {
                    self.ready = true;
                    let claims = if cfg!(feature = "syntax-rust") {
                        vec!["range", "declaration", "relation:contains"]
                    } else {
                        vec!["range"]
                    };
                    serde_json::json!({"v":1,"id":c.id,"status":"ready","operations":["hello","packet","close"],
                        "claims":claims,"delivery":["full"],"frame_bytes":FRAME_LIMIT})
                }
                "close" if self.ready => {
                    self.closed = true;
                    serde_json::json!({"v":1,"id":c.id,"status":"closed"})
                }
                _ => return Reply::refusal(Some(&c.id), Reason::Unsupported, FRAME_LIMIT as u64),
            };
            return Reply {
                bytes: format!("{reply}\n").into_bytes(),
                reason: None,
            };
        }
        if !self.ready {
            return invalid();
        }
        let reply = self.engine.request(line);
        self.closed = reply.bytes.is_empty();
        reply
    }
}
