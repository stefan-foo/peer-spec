//! The persistent application log and the redaction every diagnostic text passes through
//! (SPEC-008 REQ-058.6, DR-35).
//!
//! The core owns one size-bounded log file, `<data directory>/logs/peer-spec.log`, and one
//! previous file `peer-spec.log.1`: when an entry would take the current file past
//! [`ROTATE_AT`], the previous file is removed and the current one becomes the previous one, so
//! the log never holds more than about two rotation sizes. Entries are single lines
//! (`<UTC time> <level> <component> <message>`) that carry codes, identifiers, counts and error
//! kinds, never specification, discussion, prompt or provider message text.
//!
//! Every entry is redacted before it is echoed or queued ([`Redactor`]): the user's home folder becomes `~`
//! and anything that looks like a credential becomes `[redacted]`. The diagnostics export
//! redacts again, so a log file edited or copied from elsewhere never leaks into a bundle.
//!
//! Warnings the core and the desktop host cannot return to a caller go through
//! [`record_application_event`], which never does file IO on the caller's thread (the desktop
//! host calls it from its UI thread): the entry is queued, in order, for one writer thread per
//! open workbench ([`LogWriter`]). The process has one current log (the latest workbench opened);
//! an event recorded before any workbench is open waits in a short bounded buffer and is queued
//! when one opens. Neither buffer grows without bound: an event that does not fit is dropped and
//! counted, and the count is written as one entry (`diagnostics.log`) when the writer next runs
//! or the log is attached. Each entry is also echoed to standard error for development builds. A
//! write failure is reported on standard error only, because a log cannot report its own failure.
//!
//! The workbench holds an [`Attachment`] for as long as it holds its data directory; dropping it
//! drains the queue and stops the writer before the directory is released. Re-attaching the
//! directory that is already attached shares its writer, so rotations cannot interleave.
//!
//! The file is opened for each entry and never kept open, so it cannot keep the data directory
//! from being renamed (Start fresh archives it on Windows). Dependency direction: uses
//! `platform` and the data-directory UTC calendar; used by every module that reports a runtime
//! warning and by [`crate::diagnostics`].
use crate::execution::recover_lock;
use crate::platform::{self, AccessMode, FileCreation};
use crate::storage::data_directory::utc_fields;
use std::fmt;
use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The data-directory folder of the log.
pub(crate) const LOG_DIRECTORY: &str = "logs";
/// The current log file.
pub(crate) const LOG_FILE: &str = "peer-spec.log";
/// The file the previous rotation left.
pub(crate) const PREVIOUS_LOG_FILE: &str = "peer-spec.log.1";
/// The size at which the current file rotates.
const ROTATE_AT: u64 = 1024 * 1024;
/// The longest message of one entry, in characters; a longer one is cut.
const MESSAGE_LIMIT: usize = 1024;
/// The longest component name of one entry, in characters.
const COMPONENT_LIMIT: usize = 48;
/// Events kept for a workbench that is not open yet. Standard error has the rest.
const PENDING_LIMIT: usize = 64;
/// Entries queued for the writer thread; beyond it an event is dropped and counted.
const QUEUE_LIMIT: usize = 256;
/// The longest a flush waits for the writer.
const FLUSH_WAIT: Duration = Duration::from_secs(5);
/// The component of the log's own entries.
const LOG_COMPONENT: &str = "diagnostics.log";
/// The text a removed credential or path value is replaced with.
const REDACTED: &str = "[redacted]";

/// How serious an application log entry is. Only runtime warnings and errors are logged, so the
/// log stays actionable and quiet on hot paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    /// Something unexpected that the application recovered from or continued past.
    Warning,
    /// Something that failed and that the user may notice.
    Error,
}

impl LogLevel {
    fn label(self) -> &'static str {
        match self {
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// The log of one data directory. Holds no open file; writes are serialized by an internal lock.
pub(crate) struct ApplicationLog {
    directory: PathBuf,
    redactor: &'static Redactor,
    rotate_at: u64,
    write: Mutex<()>,
}

/// One log file's redacted text, for the diagnostics bundle.
pub(crate) struct LogFileText {
    pub file_name: &'static str,
    pub text: String,
}

impl ApplicationLog {
    /// The log under `data_directory`, which must already exist.
    pub(crate) fn new(data_directory: &Path) -> Self {
        Self::with_limit(data_directory, ROTATE_AT)
    }

    pub(crate) fn with_limit(data_directory: &Path, rotate_at: u64) -> Self {
        Self {
            directory: data_directory.join(LOG_DIRECTORY),
            redactor: Redactor::current_user(),
            rotate_at,
            write: Mutex::new(()),
        }
    }

    /// Appends one redacted, single-line entry, rotating first when the file would pass its limit.
    /// Creates the `logs` folder (never the data directory) and the owner-only file on first use.
    #[cfg(test)]
    pub(crate) fn record(&self, level: LogLevel, component: &str, message: &str) -> io::Result<()> {
        self.write_entry(&Entry::new(level, component, message))
    }

    /// Appends the entry with the timestamp and redacted text captured when it was recorded.
    fn write_entry(&self, entry: &Entry) -> io::Result<()> {
        let line = format!(
            "{} {} {} {}\n",
            utc_timestamp(entry.at),
            entry.level.label(),
            entry.component,
            entry.message
        );
        let _write = recover_lock(&self.write);
        match platform::create_directory_with(
            &mut DirBuilder::new(),
            AccessMode::OWNER_ONLY_DIRECTORY,
        )
        .create(&self.directory)
        {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        let current = self.directory.join(LOG_FILE);
        let size = match std::fs::metadata(&current) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error),
        };
        if size > 0 && size + line.len() as u64 > self.rotate_at {
            let previous = self.directory.join(PREVIOUS_LOG_FILE);
            match std::fs::remove_file(&previous) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            std::fs::rename(&current, &previous)?;
        }
        if !current.try_exists()? {
            platform::create_file(&current, FileCreation::New, AccessMode::OWNER_READ_WRITE)?;
        }
        OpenOptions::new()
            .append(true)
            .open(&current)?
            .write_all(line.as_bytes())
    }

    /// The previous and the current file, oldest first, redacted again. A file that does not
    /// exist is left out; a file that cannot be read is an error.
    pub(crate) fn files(&self) -> io::Result<Vec<LogFileText>> {
        let mut files = Vec::new();
        for file_name in [PREVIOUS_LOG_FILE, LOG_FILE] {
            let Some(bytes) = read_bounded(&self.directory.join(file_name), self.rotate_at * 2)?
            else {
                continue;
            };
            files.push(LogFileText {
                file_name,
                text: self.redactor.text(&String::from_utf8_lossy(&bytes)),
            });
        }
        Ok(files)
    }

    pub(crate) fn redactor(&self) -> &Redactor {
        self.redactor
    }
}

/// Reads at most `limit` bytes of `path`, or `None` when it does not exist.
pub(crate) fn read_bounded(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn sanitize_component(component: &str) -> String {
    let name: String = component
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(COMPONENT_LIMIT)
        .collect();
    if name.is_empty() {
        "unknown".into()
    } else {
        name
    }
}

/// UTC time as `2026-10-06T10:08:03Z`.
pub(crate) fn utc_timestamp(now: SystemTime) -> String {
    let (year, month, day, hour, minute, second) = utc_fields(epoch_seconds(now));
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// UTC time as `20261006T100803Z`, for file names.
pub(crate) fn utc_file_stamp(now: SystemTime) -> String {
    let (year, month, day, hour, minute, second) = utc_fields(epoch_seconds(now));
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

/// Whole seconds since the Unix epoch. A clock before 1970 reads as the epoch itself: a log entry
/// or file name must not fail because of the clock.
fn epoch_seconds(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Removes the user's home folder and credentials from text. Best effort by construction: it
/// recognizes the common credential shapes, and the log's real protection is that entries carry
/// codes and identifiers rather than content.
pub(crate) struct Redactor {
    /// Spellings of the home folder, longest first.
    home: Vec<String>,
}

impl Redactor {
    /// A redactor for the signed-in user's home folder, when the OS names one.
    pub(crate) fn current_user() -> &'static Self {
        static REDACTOR: LazyLock<Redactor> =
            LazyLock::new(|| Redactor::new(platform::user_folders().home.as_deref()));
        &REDACTOR
    }

    pub(crate) fn new(home: Option<&Path>) -> Self {
        let mut spellings = Vec::new();
        if let Some(home) = home {
            let text = home
                .to_string_lossy()
                .trim_end_matches(['/', '\\'])
                .to_owned();
            // A one-character "home" (the root) would erase every path separator.
            if text.chars().count() > 1 {
                let slashed = text.replace('\\', "/");
                // The third spelling is the home folder inside JSON text; the last two are it
                // inside a `file://` URL.
                for spelling in [
                    slashed.clone(),
                    text.replace('/', "\\"),
                    text.replace('/', "\\").replace('\\', "\\\\"),
                    text.clone(),
                    percent_encode(&slashed, false),
                    percent_encode(&slashed, true),
                ] {
                    if !spellings.contains(&spelling) {
                        spellings.push(spelling);
                    }
                }
            }
        }
        spellings.sort_by_key(|spelling| std::cmp::Reverse(spelling.len()));
        Self { home: spellings }
    }

    /// `text` with the home folder as `~` and credentials removed. Applying it twice changes
    /// nothing more.
    pub(crate) fn text(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for home in &self.home {
            text = replace_path_prefix(&text, home);
        }
        remove_credentials(&redact_url_userinfo(&text))
    }

    /// One log entry's message: redacted, on one line and bounded.
    fn entry_text(&self, message: &str) -> String {
        let single_line: String = message
            .chars()
            .filter_map(|c| match c {
                '\r' | '\n' | '\t' => Some(' '),
                c if c.is_control() => None,
                c => Some(c),
            })
            .collect();
        let single_line = self.text(&single_line);
        if single_line.chars().count() <= MESSAGE_LIMIT {
            return single_line;
        }
        let mut cut: String = single_line.chars().take(MESSAGE_LIMIT).collect();
        cut.push('…');
        cut
    }

    /// Redacts every string in `value`, keys and structure kept.
    pub(crate) fn value(&self, value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(text) => *text = self.text(text),
            serde_json::Value::Array(items) => items.iter_mut().for_each(|item| self.value(item)),
            serde_json::Value::Object(map) => {
                for (name, item) in map {
                    if let serde_json::Value::String(text) = item
                        && is_secret_name(name)
                    {
                        *text = REDACTED.to_owned();
                    } else {
                        self.value(item);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `text` with every byte outside letters, digits and `-_.~/` percent-encoded (and `:` too when
/// `encode_colon`), as a `file://` URL spells a path.
fn percent_encode(text: &str, encode_colon: bool) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/')
            || (byte == b':' && !encode_colon);
        if plain {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Replaces each occurrence of `home` (compared without regard to ASCII case, as the Windows
/// and default macOS filesystems do) that ends at a path boundary with `~`.
fn replace_path_prefix(text: &str, home: &str) -> String {
    let (text_bytes, home_bytes) = (text.as_bytes(), home.as_bytes());
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;
    while index + home_bytes.len() <= text_bytes.len() {
        let end = index + home_bytes.len();
        // `index` and `end` are character boundaries: the matched bytes equal the bytes of a
        // `str` apart from ASCII case.
        if text_bytes[index..end].eq_ignore_ascii_case(home_bytes) && !continues_name(&text[end..])
        {
            out.push_str(&text[copied..index]);
            out.push('~');
            index = end;
            copied = index;
        } else {
            index += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Whether `rest` continues the file or folder name that a path prefix just before it ended in
/// (`C:\Users\ann` followed by `nette`, `-2`, `.smith` or `%20Smith`). A `.` that ends a
/// sentence does not.
fn continues_name(rest: &str) -> bool {
    let name_character = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    let mut characters = rest.chars();
    match characters.next() {
        Some(c) if name_character(c) => true,
        Some('.') => characters.next().is_some_and(name_character),
        Some('%') => {
            characters.next().is_some_and(|c| c.is_ascii_hexdigit())
                && characters.next().is_some_and(|c| c.is_ascii_hexdigit())
        }
        _ => false,
    }
}

/// Replaces the user information of URLs (`scheme://user:password@host`), where credentials
/// commonly sit, with the redaction marker.
fn redact_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find("://") {
        let (before, after) = rest.split_at(found + 3);
        out.push_str(before);
        let authority_end = after
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>')
            })
            .unwrap_or(after.len());
        let authority = &after[..authority_end];
        match authority.rfind('@') {
            Some(at) if &authority[..at] != REDACTED => {
                out.push_str(REDACTED);
                out.push_str(&authority[at..]);
            }
            _ => out.push_str(authority),
        }
        rest = &after[authority_end..];
    }
    out.push_str(rest);
    out
}

fn is_token_character(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=' | '.' | '~' | '%')
}

/// Names that mark the value after them as a credential.
fn is_secret_name(name: &str) -> bool {
    let name: String = name
        .chars()
        .filter(|c| !matches!(c, '_' | '-'))
        .flat_map(char::to_lowercase)
        .collect();
    if matches!(
        name.as_str(),
        "tokencount"
            | "tokencounts"
            | "inputtokens"
            | "outputtokens"
            | "totaltokens"
            | "reasoningtokens"
            | "cachedtokens"
            | "maxtokens"
            | "maxoutputtokens"
    ) {
        return false;
    }
    [
        "apikey",
        "token",
        "secret",
        "password",
        "passwd",
        "authorization",
        "credential",
        "privatekey",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

/// What the next token is, given the token before it.
enum Expect {
    Nothing,
    /// After a name such as `api_key`, a value follows when `:` or `=` comes next.
    ValueAfterName,
    /// After `Bearer` or `Basic`, the credential follows after blanks.
    ValueAfterScheme,
    /// The next token is the value.
    Value,
}

/// Replaces credentials in `text`: values after secret names (`token=…`, `"password": "…"`),
/// `Bearer`/`Basic` credentials and tokens of well-known shapes.
fn remove_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut expect = Expect::Nothing;
    while !rest.is_empty() {
        let separator_end = rest.find(is_token_character).unwrap_or(rest.len());
        let (separator, after) = rest.split_at(separator_end);
        out.push_str(separator);
        expect = match expect {
            Expect::ValueAfterName
                if separator.contains([':', '=']) && separator.chars().all(is_value_lead) =>
            {
                Expect::Value
            }
            Expect::ValueAfterScheme
                if !separator.is_empty() && separator.chars().all(char::is_whitespace) =>
            {
                Expect::Value
            }
            Expect::Value if separator.chars().all(is_value_lead) => Expect::Value,
            _ => Expect::Nothing,
        };
        if after.is_empty() {
            break;
        }
        let token_end = after
            .find(|c| !is_token_character(c))
            .unwrap_or(after.len());
        let (token, next) = after.split_at(token_end);
        rest = next;
        let name = token.split_once('=').map_or(token, |(name, _)| name);
        let secret_name = is_secret_name(name);
        if secret_name && let Some((prefix, suffix)) = quoted_assignment(after, name) {
            out.push_str(prefix);
            out.push_str(REDACTED);
            rest = suffix;
            expect = Expect::Nothing;
            continue;
        }
        let scheme = token.eq_ignore_ascii_case("bearer") || token.eq_ignore_ascii_case("basic");
        if matches!(expect, Expect::Value) && !scheme {
            out.push_str(REDACTED);
            expect = Expect::Nothing;
            continue;
        }
        if let Some((name, value)) = token.split_once('=')
            && secret_name
        {
            out.push_str(name);
            out.push('=');
            if value.is_empty() {
                expect = Expect::Value;
            } else {
                out.push_str(REDACTED);
            }
            continue;
        }
        if looks_like_credential(token) {
            out.push_str(REDACTED);
            continue;
        }
        out.push_str(token);
        expect = if scheme {
            Expect::ValueAfterScheme
        } else if secret_name {
            Expect::ValueAfterName
        } else {
            Expect::Nothing
        };
    }
    out
}

/// For a quoted assignment, splits at the value's contents, retaining both quotes and the
/// following fields. A truncated quoted value consumes the rest of the diagnostic text.
fn quoted_assignment<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let tail = &text[name.len()..];
    let tail = tail.strip_prefix(['"', '\'']).unwrap_or(tail).trim_start();
    let value = tail.strip_prefix([':', '='])?.trim_start();
    let quote = value.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let contents = &value[quote.len_utf8()..];
    let mut characters = contents.char_indices();
    while let Some((index, character)) = characters.next() {
        if character == '\\' {
            characters.next();
        } else if character == quote {
            return Some((&text[..text.len() - contents.len()], &contents[index..]));
        }
    }
    Some((&text[..text.len() - contents.len()], ""))
}

/// The characters between a secret name and its value: `:`, `=`, quotes and blanks.
fn is_value_lead(c: char) -> bool {
    c.is_whitespace() || matches!(c, ':' | '=' | '"' | '\'')
}

/// Tokens of the shapes credentials commonly have: well-known prefixes, JSON web tokens and long
/// unbroken mixed letter-and-digit strings. UUIDs and paths are shorter or contain separators,
/// so identifiers and file names in entries stay readable.
fn looks_like_credential(token: &str) -> bool {
    let prefixed =
        |prefix: &str, minimum: usize| token.starts_with(prefix) && token.len() >= minimum;
    if prefixed("sk-", 20)
        || prefixed("ghp_", 20)
        || prefixed("gho_", 20)
        || prefixed("ghu_", 20)
        || prefixed("ghs_", 20)
        || prefixed("ghr_", 20)
        || prefixed("github_pat_", 30)
        || prefixed("AIza", 35)
    {
        return true;
    }
    if token.len() == 20
        && token.starts_with("AKIA")
        && token
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return true;
    }
    if token.starts_with("xox")
        && token
            .as_bytes()
            .get(3)
            .is_some_and(|c| b"baprs".contains(c))
        && token.as_bytes().get(4) == Some(&b'-')
    {
        return true;
    }
    if token.starts_with("eyJ") && token.matches('.').count() == 2 {
        return true;
    }
    token.len() >= 40
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '='))
        && token.chars().any(|c| c.is_ascii_digit())
        && token.chars().any(|c| c.is_ascii_alphabetic())
}

/// One event that happened and is waiting to be written, stamped when it happened.
struct Entry {
    at: SystemTime,
    level: LogLevel,
    component: String,
    message: String,
}

impl Entry {
    fn new(level: LogLevel, component: &str, message: &str) -> Self {
        Self {
            at: SystemTime::now(),
            level,
            component: sanitize_component(component),
            message: Redactor::current_user().entry_text(message),
        }
    }

    /// The log's own report of events it could not keep.
    fn dropped(count: u64, reason: &str) -> Self {
        Self::new(
            LogLevel::Warning,
            LOG_COMPONENT,
            &format!("{count} application event(s) were dropped {reason}."),
        )
    }
}

/// What the writer thread receives, in order.
enum Message {
    Entry(Entry),
    /// Acknowledged once every earlier message was written.
    Flush(SyncSender<()>),
}

/// The log of one data directory and the thread that writes it.
///
/// State ownership: the thread is the only writer of the log files, so rotations cannot
/// interleave. [`LogWriter::submit`] never blocks and does no file IO; when the queue is full the
/// event is dropped and counted, and the thread writes the count as one entry. Dropping the
/// writer drains the queue and joins the thread.
struct LogWriter {
    data_directory: PathBuf,
    log: Arc<ApplicationLog>,
    /// `None` after a failed thread start and while dropping.
    queue: Option<SyncSender<Message>>,
    dropped: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl LogWriter {
    fn start(data_directory: &Path) -> Self {
        let log = Arc::new(ApplicationLog::new(data_directory));
        let dropped = Arc::new(AtomicU64::new(0));
        let (queue, receiver) = sync_channel(QUEUE_LIMIT);
        let spawned = std::thread::Builder::new()
            .name("peer-spec-log".into())
            .spawn({
                let (log, dropped) = (Arc::clone(&log), Arc::clone(&dropped));
                move || write_queued(&log, &receiver, &dropped)
            });
        let (queue, thread) = match spawned {
            Ok(thread) => (Some(queue), Some(thread)),
            Err(error) => {
                eprintln!("Peer Spec: the application log writer could not start: {error}");
                (None, None)
            }
        };
        Self {
            data_directory: data_directory.to_owned(),
            log,
            queue,
            dropped,
            thread,
        }
    }

    fn submit(&self, entry: Entry) {
        let Some(queue) = &self.queue else {
            return;
        };
        match queue.try_send(Message::Entry(entry)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
            // The writer thread ended; the event is on standard error.
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Waits, for at most [`FLUSH_WAIT`], until everything submitted before is written.
    fn flush(&self) {
        let Some(queue) = &self.queue else {
            return;
        };
        let (acknowledge, acknowledged) = sync_channel(1);
        if queue.send(Message::Flush(acknowledge)).is_ok() {
            let _ = acknowledged.recv_timeout(FLUSH_WAIT);
        }
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        self.queue = None;
        if let Some(thread) = self.thread.take() {
            // A panic of the thread was already reported by the panic hook.
            let _ = thread.join();
        }
    }
}

/// The writer thread: writes messages in order until every sender is gone.
fn write_queued(log: &ApplicationLog, receiver: &Receiver<Message>, dropped: &AtomicU64) {
    for message in receiver {
        let acknowledge = match message {
            Message::Entry(entry) => {
                write(log, &entry);
                None
            }
            Message::Flush(acknowledge) => Some(acknowledge),
        };
        let count = dropped.swap(0, Ordering::Relaxed);
        if count > 0 {
            write(
                log,
                &Entry::dropped(count, "because the log writer was behind"),
            );
        }
        if let Some(acknowledge) = acknowledge {
            let _ = acknowledge.send(());
        }
    }
}

fn write(log: &ApplicationLog, entry: &Entry) {
    if let Err(error) = log.write_entry(entry) {
        eprintln!("Peer Spec: the application log could not be written: {error}");
    }
}

/// Where events go: a bounded buffer until a workbench opens, then its writer.
enum SinkState {
    Pending {
        events: Vec<Entry>,
        dropped: u64,
    },
    Attached {
        writer: Arc<LogWriter>,
        holders: usize,
    },
}

impl SinkState {
    const fn pending() -> Self {
        Self::Pending {
            events: Vec::new(),
            dropped: 0,
        }
    }
}

/// The process's current log. Production code has one, [`SINK`]; tests make their own.
struct EventSink {
    state: Mutex<SinkState>,
}

impl EventSink {
    const fn new() -> Self {
        Self {
            state: Mutex::new(SinkState::pending()),
        }
    }

    fn submit(&self, entry: Entry) {
        match &mut *recover_lock(&self.state) {
            SinkState::Pending { events, dropped } => {
                if events.len() < PENDING_LIMIT {
                    events.push(entry);
                } else {
                    *dropped += 1;
                }
            }
            SinkState::Attached { writer, .. } => writer.submit(entry),
        }
    }

    /// Makes the log under `data_directory` current and queues the events that waited for it,
    /// then one entry that counts those the buffer could not hold. Attaching the directory that
    /// is already current shares its writer.
    fn attach(&'static self, data_directory: &Path) -> Attachment {
        let mut state = recover_lock(&self.state);
        if let SinkState::Attached { writer, holders } = &mut *state
            && writer.data_directory == data_directory
        {
            *holders += 1;
            return Attachment {
                sink: self,
                writer: Arc::clone(writer),
            };
        }
        let writer = Arc::new(LogWriter::start(data_directory));
        let previous = std::mem::replace(
            &mut *state,
            SinkState::Attached {
                writer: Arc::clone(&writer),
                holders: 1,
            },
        );
        if let SinkState::Pending { events, dropped } = previous {
            for entry in events {
                writer.submit(entry);
            }
            if dropped > 0 {
                writer.submit(Entry::dropped(dropped, "before the log was attached"));
            }
        }
        Attachment { sink: self, writer }
    }
}

static SINK: EventSink = EventSink::new();

/// A workbench's hold on the process's current log, for as long as it holds its data directory.
/// Dropping the last hold detaches the log, drains its queue and stops its writer; events after
/// that wait for the next workbench.
pub(crate) struct Attachment {
    sink: &'static EventSink,
    writer: Arc<LogWriter>,
}

impl Attachment {
    /// The log of the attached directory, for reading and for the bundle's redaction.
    pub(crate) fn log(&self) -> &ApplicationLog {
        &self.writer.log
    }

    /// Waits until every event recorded before is in the file, so a bundle holds them.
    pub(crate) fn flush(&self) {
        self.writer.flush();
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        let detached = {
            let mut state = recover_lock(&self.sink.state);
            let last = match &mut *state {
                SinkState::Attached { writer, holders } if Arc::ptr_eq(writer, &self.writer) => {
                    *holders -= 1;
                    *holders == 0
                }
                // Another directory became current meanwhile.
                _ => false,
            };
            last.then(|| std::mem::replace(&mut *state, SinkState::pending()))
        };
        // Outside the lock; the writer itself stops when this hold's own reference is released.
        drop(detached);
    }
}

/// Makes the log under `data_directory` the process's current log and queues the events that
/// waited for it. Called when a workbench opens; the workbench keeps the result.
pub(crate) fn attach(data_directory: &Path) -> Attachment {
    SINK.attach(data_directory)
}

/// Records one runtime event in the application log and on standard error.
///
/// Callers pass codes, identifiers, counts and error kinds, never specification, discussion,
/// prompt or provider message text. The desktop host reports its own warnings and errors here, so
/// the application has one log. Does no file IO and never blocks: the entry is queued for the
/// log's writer thread, so it is safe on a UI thread.
pub fn record_application_event(level: LogLevel, component: &str, message: &str) {
    let entry = Entry::new(level, component, message);
    eprintln!("Peer Spec ({}): {}", entry.component, entry.message);
    SINK.submit(entry);
}

/// A runtime warning from the core.
pub(crate) fn warning(component: &str, message: impl fmt::Display) {
    record_application_event(LogLevel::Warning, component, &message.to_string());
}

#[cfg(test)]
#[path = "diagnostics_log_tests.rs"]
mod tests;
