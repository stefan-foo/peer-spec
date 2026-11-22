//! The HTTP side of one OpenCode server: JSON requests and the server-sent event stream, over
//! `ureq` to the server's own `http://127.0.0.1:<port>` origin only, with the server's Basic
//! credentials on every request.
//!
//! Requests are bounded ([`REQUEST_TIMEOUT`]; [`STOP_TIMEOUT`] for the replies and interrupts of a
//! stopping turn, so a hung server cannot hold Stop for long); proxies from the environment are
//! never used. The event stream has no overall deadline: [`EventStream`]'s reader thread forwards each event and
//! each heartbeat comment, and the turn treats [`SILENCE_LIMIT`] without either as a failed
//! stream. Provider error bodies are never shown: a refusal names only the endpoint and the
//! error's schema tag or HTTP status. The credentials are never logged or put in a URL.
use crate::WorkbenchError;
use crate::agent::unavailable;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

/// Longest wait for one JSON request, connection to body.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest wait for one request sent while a turn stops ([`Http::stop_request`]).
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest wait to connect the event stream.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The server sends a heartbeat every 15 seconds; three missed ones end the stream.
pub(super) const SILENCE_LIMIT: Duration = Duration::from_secs(45);
/// The largest event (a full message text is at most 6 MiB, escaped once more in JSON).
const EVENT_LIMIT: usize = 32 * 1024 * 1024;
/// The largest JSON response body.
const BODY_LIMIT: u64 = 16 * 1024 * 1024;

/// A request method this client sends.
#[derive(Clone, Copy, Debug)]
pub(super) enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// One answered request: the status and the decoded body (`Null` when it had none).
#[derive(Debug)]
pub(super) struct Reply {
    pub status: u16,
    pub body: Value,
}

impl Reply {
    pub(super) fn succeeded(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The body of a successful reply; otherwise a refusal naming `what` and the error's schema
    /// tag (OpenCode's `_tag`, such as `ConflictError`) or the status. The error's message is
    /// never shown: it can quote source, paths or credentials.
    pub(super) fn into_success(self, what: &str) -> Result<Value, WorkbenchError> {
        if self.succeeded() {
            return Ok(self.body);
        }
        let reason = self
            .body
            .get("_tag")
            .and_then(Value::as_str)
            .filter(|tag| {
                tag.len() <= 64 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
            })
            .map_or_else(|| format!("HTTP {}", self.status), str::to_owned);
        Err(unavailable(&format!("OpenCode refused {what} ({reason}).")))
    }
}

/// The client of one server: its origin and its `Authorization` header value.
pub(super) struct Http {
    origin: String,
    authorization: String,
    requests: ureq::Agent,
    /// [`Self::requests`] with [`STOP_TIMEOUT`].
    stop_requests: ureq::Agent,
    stream: ureq::Agent,
}

impl Http {
    /// A client of the server at `origin` (`http://127.0.0.1:<port>`) with the Basic
    /// credentials `username`:`password`. Any other origin is refused.
    pub(super) fn new(
        origin: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, WorkbenchError> {
        if !loopback_origin(origin) {
            return Err(unavailable(
                "OpenCode reported a server address that is not on this computer.",
            ));
        }
        let credentials =
            crate::agent::providers::base64::encode(format!("{username}:{password}").as_bytes());
        let base = || {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .proxy(None)
                .max_redirects(0)
                .user_agent(concat!("Peer Spec/", env!("CARGO_PKG_VERSION")))
        };
        Ok(Self {
            origin: origin.trim_end_matches('/').to_owned(),
            authorization: format!("Basic {credentials}"),
            requests: base().timeout_global(Some(REQUEST_TIMEOUT)).build().into(),
            stop_requests: base().timeout_global(Some(STOP_TIMEOUT)).build().into(),
            stream: base()
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .timeout_recv_response(Some(CONNECT_TIMEOUT))
                .build()
                .into(),
        })
    }

    /// Sends one request to `path` (which starts with `/`) with `query` pairs and an optional
    /// JSON body. Fails only when the server could not be reached or its body is not JSON.
    pub(super) fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Reply, WorkbenchError> {
        self.send(&self.requests, method, path, query, body)
    }

    /// [`Self::request`] bounded by [`STOP_TIMEOUT`]: the refusals and interrupts of a stopping
    /// turn, which must not wait on a hung server.
    pub(super) fn stop_request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Reply, WorkbenchError> {
        self.send(&self.stop_requests, method, path, query, body)
    }

    fn send(
        &self,
        agent: &ureq::Agent,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Reply, WorkbenchError> {
        let url = format!("{}{path}", self.origin);
        let result = match (method, body) {
            (Method::Get, _) => self.with(agent.get(&url), query).call(),
            (Method::Delete, _) => self.with(agent.delete(&url), query).call(),
            (Method::Post, Some(body)) => self.with(agent.post(&url), query).send_json(body),
            (Method::Post, None) => self.with(agent.post(&url), query).send_empty(),
            (Method::Put, Some(body)) => self.with(agent.put(&url), query).send_json(body),
            (Method::Put, None) => self.with(agent.put(&url), query).send_empty(),
            (Method::Patch, Some(body)) => self.with(agent.patch(&url), query).send_json(body),
            (Method::Patch, None) => self.with(agent.patch(&url), query).send_empty(),
        };
        Self::decode(result)
    }

    fn decode(
        result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Reply, WorkbenchError> {
        let mut response = result.map_err(|_| unreachable_server())?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_string()
            .map_err(|_| unreachable_server())?;
        let body = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text)
                .map_err(|_| unavailable("OpenCode sent a response that is not JSON."))?
        };
        Ok(Reply { status, body })
    }

    /// Reads a catalog endpoint within the caller's remaining activation budget.
    pub(super) fn get_with_timeout(
        &self,
        path: &str,
        what: &str,
        timeout: Duration,
    ) -> Result<Value, WorkbenchError> {
        self.get_reply_with_timeout(path, timeout)?
            .into_success(what)
    }

    /// Reads an idempotent GET with the caller's connection-to-body deadline, preserving its status.
    pub(super) fn get_reply_with_timeout(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<Reply, WorkbenchError> {
        let url = format!("{}{path}", self.origin);
        let request = self
            .with(self.requests.get(url), &[])
            .config()
            .timeout_global(Some(timeout))
            .build();
        Self::decode(request.call())
    }

    pub(super) fn post(
        &self,
        path: &str,
        body: &Value,
        what: &str,
    ) -> Result<Value, WorkbenchError> {
        self.request(Method::Post, path, &[], Some(body))?
            .into_success(what)
    }

    fn with<B>(
        &self,
        request: ureq::RequestBuilder<B>,
        query: &[(&str, &str)],
    ) -> ureq::RequestBuilder<B> {
        let mut request = request
            .header("Authorization", &self.authorization)
            .header("Accept", "application/json");
        for (key, value) in query {
            request = request.query(*key, *value);
        }
        request
    }

    /// Opens the event stream (`GET /api/event`): every event of the server, for every session.
    /// The stream is live only; events before it connected are not replayed, so a turn opens it
    /// before it sends anything and waits for [`StreamItem::Connected`].
    pub(super) fn events(&self) -> Result<EventStream, WorkbenchError> {
        let response = self
            .stream
            .get(format!("{}/api/event", self.origin))
            .header("Authorization", &self.authorization)
            .header("Accept", "text/event-stream")
            .call()
            .map_err(|_| unreachable_server())?;
        if response.status().as_u16() != 200 {
            return Err(unavailable(&format!(
                "OpenCode refused its event stream (HTTP {}).",
                response.status().as_u16()
            )));
        }
        let reader = response.into_body().into_reader();
        let (sender, receiver) = mpsc::sync_channel(1024);
        std::thread::Builder::new()
            .name("peer-opencode-events".into())
            .spawn(move || forward(reader, &sender))?;
        Ok(EventStream { receiver })
    }
}

fn unreachable_server() -> WorkbenchError {
    unavailable("OpenCode's server did not answer.")
}

/// Whether `origin` is exactly `http://127.0.0.1:<port>`.
fn loopback_origin(origin: &str) -> bool {
    origin
        .strip_prefix("http://127.0.0.1:")
        .map(|port| port.trim_end_matches('/'))
        .is_some_and(|port| port.parse::<u16>().is_ok_and(|port| port > 0))
}

/// What the event stream delivers.
#[derive(Debug)]
pub(super) enum StreamItem {
    /// The server's first event: the subscription is live.
    Connected,
    /// Any other event: its whole JSON object (`id`, `type`, `data`, optional `location`).
    Event(Value),
    /// A heartbeat comment; only proof that the stream is alive.
    Heartbeat,
}

/// The receiving end of one event stream. Its reader thread ends when the server closes the
/// connection, when an event is malformed or too large, or at the first item after this end is
/// dropped (at the latest the next heartbeat, 15 seconds).
pub(super) struct EventStream {
    pub receiver: Receiver<Result<StreamItem, String>>,
}

fn forward(reader: impl Read, sender: &SyncSender<Result<StreamItem, String>>) {
    let mut reader = BufReader::new(reader);
    let mut framer = Framer::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let limit = (EVENT_LIMIT + 1) as u64;
        match (&mut reader).take(limit).read_until(b'\n', &mut line) {
            Ok(0) => {
                let _ = sender.send(Err("OpenCode closed its event stream.".into()));
                return;
            }
            Ok(_) => {}
            Err(_) => {
                let _ = sender.send(Err("OpenCode's event stream failed.".into()));
                return;
            }
        }
        let item = std::str::from_utf8(&line)
            .map_err(|_| "OpenCode sent an event that is not text.".to_owned())
            .and_then(|text| framer.push(text));
        let item = match item {
            Ok(Some(item)) => item,
            Ok(None) => continue,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        };
        if sender.send(Ok(item)).is_err() {
            return;
        }
    }
}

/// Server-sent event framing: `data:` lines accumulate until a blank line ends the event;
/// comment lines (`:`) are heartbeats; `id:`, `event:` and `retry:` fields are not used.
#[derive(Default)]
pub(super) struct Framer {
    data: Option<String>,
}

impl Framer {
    /// Takes one line (with or without its line ending) and returns the item it completes.
    pub(super) fn push(&mut self, line: &str) -> Result<Option<StreamItem>, String> {
        let line = line.trim_end_matches(['\n', '\r']);
        if line.is_empty() {
            let Some(data) = self.data.take() else {
                return Ok(None);
            };
            let event: Value = serde_json::from_str(&data)
                .map_err(|_| "OpenCode sent an event that is not JSON.".to_owned())?;
            if !event.is_object() || !event["type"].is_string() {
                return Err("OpenCode sent an event without a type.".into());
            }
            return Ok(Some(if event["type"] == "server.connected" {
                StreamItem::Connected
            } else {
                StreamItem::Event(event)
            }));
        }
        if line.starts_with(':') {
            return Ok(Some(StreamItem::Heartbeat));
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        if field == "data" {
            let value = value.strip_prefix(' ').unwrap_or(value);
            let data = self.data.get_or_insert_with(String::new);
            if !data.is_empty() {
                data.push('\n');
            }
            if data.len() + value.len() > EVENT_LIMIT {
                return Err("OpenCode sent an event larger than 32 MiB.".into());
            }
            data.push_str(value);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(text: &str) -> Vec<Result<Option<StreamItem>, String>> {
        let mut framer = Framer::default();
        text.split_inclusive('\n')
            .map(|line| framer.push(line))
            .collect()
    }

    #[test]
    fn framing_joins_data_lines_ends_events_at_blank_lines_and_reports_heartbeats() {
        let mut framer = Framer::default();
        assert!(matches!(
            framer.push(": heartbeat\n"),
            Ok(Some(StreamItem::Heartbeat))
        ));
        assert!(matches!(framer.push("\n"), Ok(None)));
        assert!(matches!(
            framer.push("data: {\"id\":\"evt_1\",\"type\":\"server.connected\",\"data\":{}}\r\n"),
            Ok(None)
        ));
        assert!(matches!(
            framer.push("\r\n"),
            Ok(Some(StreamItem::Connected))
        ));
        // A multi-line data field is one JSON text; `id:` and `event:` are ignored.
        for line in [
            "id: 7\n",
            "event: message\n",
            "data: {\"type\":\"session.text.delta\",\n",
            "data: \"data\":{\"delta\":\"a\"}}\n",
        ] {
            assert!(matches!(framer.push(line), Ok(None)));
        }
        let Ok(Some(StreamItem::Event(event))) = framer.push("\n") else {
            panic!("event expected")
        };
        assert_eq!(event["type"], "session.text.delta");
        assert_eq!(event["data"]["delta"], "a");
    }

    #[test]
    fn framing_refuses_malformed_events() {
        assert!(items("data: not json\n\n")[1].is_err());
        assert!(items("data: {\"data\":{}}\n\n")[1].is_err());
        assert!(items("data: [1]\n\n")[1].is_err());
    }

    #[test]
    fn only_the_loopback_origin_is_accepted() {
        assert!(loopback_origin("http://127.0.0.1:4096"));
        assert!(loopback_origin("http://127.0.0.1:4096/"));
        for origin in [
            "http://localhost:4096",
            "https://127.0.0.1:4096",
            "http://127.0.0.1:0",
            "http://127.0.0.1:4096@example.com",
            "http://127.0.0.10:80",
            "http://127.0.0.1:",
        ] {
            assert!(!loopback_origin(origin), "{origin}");
        }
        assert!(Http::new("http://example.com:80", "opencode", "secret").is_err());
    }

    #[test]
    fn refusals_name_the_error_tag_never_its_message() {
        let reply = Reply {
            status: 409,
            body: serde_json::json!({"_tag":"ConflictError","message":"secret source text"}),
        };
        let error = reply.into_success("the message").unwrap_err().to_string();
        assert!(
            error.contains("ConflictError") && !error.contains("secret"),
            "{error}"
        );
        let reply = Reply {
            status: 500,
            body: serde_json::json!({"_tag":"<script>"}),
        };
        assert!(
            reply
                .into_success("it")
                .unwrap_err()
                .to_string()
                .contains("HTTP 500")
        );
    }
}
