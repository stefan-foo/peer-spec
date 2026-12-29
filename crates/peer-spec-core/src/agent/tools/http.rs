//! The minimal HTTP/1.1 of PeerSpec's tool server: one request per connection, read with bounded
//! headers and body and bounded time, and one answer with `Connection: close`. Request bodies
//! come with `Content-Length` or chunked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// The longest the request line and headers may be together.
const MAXIMUM_HEAD_BYTES: usize = 16 * 1024;
/// The longest request body, a JSON-RPC message of a tool call: a whole message of an agent, whose
/// characters JSON may escape with six times their bytes, and what surrounds it.
const MAXIMUM_BODY_BYTES: usize =
    6 * crate::conversations::MAXIMUM_AGENT_BODY_BYTES + MAXIMUM_HEAD_BYTES;
/// How long a read or write of a connection may wait.
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a whole request may take to arrive, so a client sending a byte at a time cannot hold one
/// of the connection slots.
const REQUEST_DEADLINE: Duration = Duration::from_secs(30);

/// One request as the server reads it. Header names are lowercase.
pub(super) struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The first value of the header `name` (lowercase).
    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// One answer: a status, headers and a body.
pub(super) struct Response {
    status: u16,
    reason: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Response {
    /// An answer with no body.
    pub(super) fn status(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// A 200 answer holding `value` as `application/json`.
    pub(super) fn json(value: &serde_json::Value) -> Self {
        Self {
            status: 200,
            reason: "OK",
            headers: vec![("Content-Type", "application/json".into())],
            body: value.to_string().into_bytes(),
        }
    }

    /// The answer with one more header.
    pub(super) fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_owned()));
        self
    }
}

/// Reads one request. Errors: the answer to give instead (400, 411, 413, 408).
pub(super) fn read(stream: &mut TcpStream) -> Result<Request, Response> {
    let timeouts = stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(IO_TIMEOUT)));
    if timeouts.is_err() {
        return Err(Response::status(500, "Internal Server Error"));
    }
    read_from(&mut BufReader::new(DeadlineStream {
        stream,
        deadline: Instant::now() + REQUEST_DEADLINE,
    }))
}

/// A stream whose reads stop waiting at a deadline for the whole request.
struct DeadlineStream<'a> {
    stream: &'a mut TcpStream,
    deadline: Instant,
}

impl Read for DeadlineStream<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream
            .set_read_timeout(Some(remaining.min(IO_TIMEOUT)))?;
        self.stream.read(buffer)
    }
}

/// [`read`] from any buffered reader.
pub(super) fn read_from(reader: &mut impl BufRead) -> Result<Request, Response> {
    let bad = || Response::status(400, "Bad Request");
    let mut head = 0;
    let mut line = |reader: &mut dyn BufRead| -> Result<String, Response> {
        let mut bytes = Vec::new();
        Read::take(&mut *reader, (MAXIMUM_HEAD_BYTES - head) as u64 + 1)
            .read_until(b'\n', &mut bytes)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                    Response::status(408, "Request Timeout")
                }
                _ => bad(),
            })?;
        head += bytes.len();
        if head > MAXIMUM_HEAD_BYTES {
            return Err(Response::status(431, "Request Header Fields Too Large"));
        }
        if !bytes.ends_with(b"\n") {
            return Err(bad());
        }
        let text = String::from_utf8(bytes).map_err(|_| bad())?;
        Ok(text.trim_end_matches(['\r', '\n']).to_owned())
    };
    let request_line = line(reader)?;
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    if !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return Err(bad());
    }
    let path = target.split('?').next().unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    loop {
        let header = line(reader)?;
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').ok_or_else(bad)?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let mut request = Request {
        method: method.to_owned(),
        path,
        headers,
        body: Vec::new(),
    };
    let chunked = request
        .header("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    if chunked {
        request.body = read_chunked(reader)?;
    } else if let Some(length) = request.header("content-length") {
        let length: usize = length.parse().map_err(|_| bad())?;
        if length > MAXIMUM_BODY_BYTES {
            return Err(Response::status(413, "Content Too Large"));
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).map_err(|_| bad())?;
        request.body = body;
    } else if request.method == "POST" {
        return Err(Response::status(411, "Length Required"));
    }
    Ok(request)
}

/// A chunked body, at most [`MAXIMUM_BODY_BYTES`].
fn read_chunked(reader: &mut impl BufRead) -> Result<Vec<u8>, Response> {
    let bad = || Response::status(400, "Bad Request");
    let mut body = Vec::new();
    loop {
        let mut size = String::new();
        Read::take(&mut *reader, 64)
            .read_line(&mut size)
            .map_err(|_| bad())?;
        let size = size.trim().split(';').next().unwrap_or_default();
        let size = usize::from_str_radix(size, 16).map_err(|_| bad())?;
        // `body.len()` never exceeds the maximum, so this cannot overflow however large the size is.
        if size > MAXIMUM_BODY_BYTES - body.len() {
            return Err(Response::status(413, "Content Too Large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..]).map_err(|_| bad())?;
        let mut end = [0; 2];
        reader.read_exact(&mut end).map_err(|_| bad())?;
        if end != *b"\r\n" {
            return Err(bad());
        }
        if size == 0 {
            return Ok(body);
        }
    }
}

/// Writes `response` with `Content-Length` and `Connection: close`.
pub(super) fn respond(stream: &mut impl Write, response: &Response) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        response.status,
        response.reason,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)
}

/// Whether `origin` is an `http` or `https` origin of a loopback host (`127.0.0.1`, `localhost`,
/// `[::1]`), with or without a port.
pub(super) fn is_loopback_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let host = match rest.strip_prefix('[') {
        Some(bracketed) => match bracketed.split_once(']') {
            Some((host, port)) if port.is_empty() || is_port(port) => return host == "::1",
            _ => return false,
        },
        None => match rest.split_once(':') {
            Some((host, port)) if is_port(&format!(":{port}")) => host,
            Some(_) => return false,
            None => rest,
        },
    };
    host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")
}

/// Whether `text` is `:` and a port number.
fn is_port(text: &str) -> bool {
    text.strip_prefix(':')
        .is_some_and(|port| !port.is_empty() && port.parse::<u16>().is_ok())
}
