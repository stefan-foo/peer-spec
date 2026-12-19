//! Application updates (SPEC-013): checking the pinned update feed, downloading and verifying an
//! update, and starting its installer once the quit flow released the data directory.
//!
//! The Tauri updater plugin fetches `latest.json`, compares versions, downloads the artifact and
//! verifies its minisign signature against the key pinned in `tauri.conf.json`, including the
//! version the artifact was signed for (`requireSignedVersion`). Only this module calls it; no
//! window is granted an updater command. The host owns the rest: whether this build may update
//! ([`UpdateSupport`]), the automatic schedule, the state the interface shows ([`UpdateStatus`]),
//! the verified bytes until the person installs them, and, on Windows, starting the installer
//! outside the application job, since the plugin's own start would place it in the kill-on-close
//! job and the application's exit would end it (design §4). The person's automatic-check switch is
//! a core preference (`Workbench::update_checks`).
//!
//! Dependency direction: used by `lib.rs` and `commands::updates`; uses the plugin, the core's
//! preference and application job, `state` for the release and `external_launch` on Linux.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use peer_spec_core::{Cancellation, Lane, execution};
use serde::Serialize;
use serde_json::Value;
use tauri::Url;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app_windows::MAIN;
use crate::state::LaunchedWorkbench;

/// Replaces the pinned feed URL for this process, for testing a feed before it is hosted (D3).
pub(crate) const FEED_OVERRIDE_VARIABLE: &str = "PEER_SPEC_UPDATE_FEED";

/// The event that carries every [`UpdateStatus`] change to the main window.
pub(crate) const STATUS_EVENT: &str = "update-status";

/// How long after launch the first automatic check waits (D8).
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(60);
/// How long a check, successful or failed, counts as recent (D8).
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the schedule wakes to see whether a check is due.
const SCHEDULE_TICK: Duration = Duration::from_secs(60);
/// The bound of one feed request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How often download progress is announced.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Whether this build can update, decided once at launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateSupport {
    /// The build has a feed and was installed by its installer (or the feed override is set).
    Supported {
        /// The scheme, host and port of the feed, for Settings.
        feed_origin: String,
        method: UpdateMethod,
    },
    /// Not installed by an installer: a development build or an unpackaged release (D7).
    DevelopmentBuild,
    /// No feed is pinned in this build (Q1).
    NoFeed,
}

/// How an available update reaches the installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMethod {
    /// PeerSpec installs it and restarts (Windows, macOS).
    Install,
    /// The person downloads and installs the package themselves (Linux `.deb`, D12).
    Download,
}

/// An update the feed announced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AvailableUpdate {
    pub version: String,
    pub notes: Option<String>,
    /// RFC 3339, as the feed published it.
    pub published_at: Option<String>,
    pub download_url: String,
}

/// The step of updating that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStage {
    Check,
    Download,
    Install,
}

/// Where updating is in this session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateState {
    /// No check ran in this session.
    Idle,
    Checking,
    UpToDate,
    Available {
        update: AvailableUpdate,
    },
    Downloading {
        update: AvailableUpdate,
        /// Bytes received so far.
        downloaded: u64,
        /// The download's size, when the server announced it.
        total: Option<u64>,
    },
    /// Downloaded and verified; installing needs the quit flow.
    Ready {
        update: AvailableUpdate,
    },
    /// The data directory is being released or the installer is starting.
    Installing {
        update: AvailableUpdate,
    },
    Failed {
        stage: UpdateStage,
        message: String,
        /// The update found earlier, still available unless the stage was its own install.
        update: Option<AvailableUpdate>,
    },
}

/// What the interface shows about updates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct UpdateStatus {
    pub current_version: String,
    pub support: UpdateSupport,
    pub state: UpdateState,
    /// The saved automatic-check switch, or none while the workbench is not open or its file is
    /// invalid.
    pub automatic_checks: Option<bool>,
    /// When the last check finished, in Unix milliseconds.
    pub last_checked_at: Option<u64>,
    /// The version the person chose Later for in this session (D11).
    pub postponed_version: Option<String>,
    /// Grows with every announced change, so the interface keeps the newest of a command's
    /// result and the events that crossed it.
    pub revision: u64,
}

/// The updater of this application process: its support, state, schedule and verified download.
/// Managed by Tauri; [`Updates::start`] runs the schedule once the runtime runs and
/// [`Updates::stop`] ends it at exit.
pub(crate) struct Updates {
    support: UpdateSupport,
    current_version: String,
    inner: Mutex<Inner>,
    schedule: Schedule,
}

/// The mutable part of [`Updates`], behind one lock.
struct Inner {
    state: UpdateState,
    /// The plugin's description of the update in `state`, for downloading it.
    pending: Option<Update>,
    /// The verified artifact of the update in `pending` while `state` is ready.
    verified: Option<Vec<u8>>,
    automatic_checks: Option<bool>,
    last_checked_at: Option<u64>,
    /// When the last check finished, for the schedule.
    last_checked: Option<Instant>,
    postponed_version: Option<String>,
    last_progress: Option<Instant>,
    revision: u64,
}

/// The schedule's stop signal.
#[derive(Default)]
struct Schedule {
    stopped: Arc<(Mutex<bool>, Condvar)>,
}

impl Updates {
    pub(crate) fn new(support: UpdateSupport, current_version: String) -> Self {
        Self {
            support,
            current_version,
            inner: Mutex::new(Inner {
                state: UpdateState::Idle,
                pending: None,
                verified: None,
                automatic_checks: None,
                last_checked_at: None,
                last_checked: None,
                postponed_version: None,
                last_progress: None,
                revision: 0,
            }),
            schedule: Schedule::default(),
        }
    }

    /// Starts the automatic schedule (D8) when this build can update. It wakes every
    /// [`SCHEDULE_TICK`] and checks once [`FIRST_CHECK_DELAY`] has passed since launch, the saved
    /// switch is on and no check finished within [`CHECK_INTERVAL`].
    pub(crate) fn start<R: Runtime>(&self, app: &AppHandle<R>) {
        if !matches!(self.support, UpdateSupport::Supported { .. }) {
            return;
        }
        let app = app.clone();
        let stopped = Arc::clone(&self.schedule.stopped);
        let launched_at = Instant::now();
        let thread = std::thread::Builder::new()
            .name("peer-spec-updates".into())
            .spawn(move || {
                loop {
                    let (flag, signal) = &*stopped;
                    let guard = flag.lock().unwrap_or_else(PoisonError::into_inner);
                    let (guard, _) = signal
                        .wait_timeout_while(guard, SCHEDULE_TICK, |stopped| !*stopped)
                        .unwrap_or_else(PoisonError::into_inner);
                    if *guard {
                        return;
                    }
                    drop(guard);
                    let updates = app.state::<Updates>();
                    tauri::async_runtime::block_on(async {
                        if updates.check_is_due(&app, launched_at).await {
                            updates.check(&app).await;
                        }
                    });
                }
            });
        if let Err(error) = thread {
            crate::log::warning(
                "desktop.updates",
                format_args!("could not start automatic update checks: {error}"),
            );
        }
    }

    /// Ends the schedule without waiting for a check in flight; the process exit ends it.
    pub(crate) fn stop(&self) {
        let (flag, signal) = &*self.schedule.stopped;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
        signal.notify_all();
    }

    /// The current status, after reading the saved switch again on the interactive lane.
    pub(crate) async fn status<R: Runtime>(&self, app: &AppHandle<R>) -> UpdateStatus {
        let automatic = read_automatic_checks(app).await;
        self.remember_automatic_checks(app, automatic)
    }

    /// Keeps the saved switch the core read or wrote, and announces it.
    pub(crate) fn remember_automatic_checks<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        automatic: Option<bool>,
    ) -> UpdateStatus {
        self.lock().automatic_checks = automatic;
        self.announce(app)
    }

    /// Checks the feed once, whatever the saved switch says (Check now, REQ-262.2). Does nothing
    /// in a build that cannot update, or while a download, a verified update or an install is
    /// held; a check already running is not repeated.
    pub(crate) async fn check<R: Runtime>(&self, app: &AppHandle<R>) -> UpdateStatus {
        {
            let mut inner = self.lock();
            let busy = matches!(
                inner.state,
                UpdateState::Checking
                    | UpdateState::Downloading { .. }
                    | UpdateState::Ready { .. }
                    | UpdateState::Installing { .. }
            );
            if !matches!(self.support, UpdateSupport::Supported { .. }) || busy {
                return self.snapshot(&inner);
            }
            inner.state = UpdateState::Checking;
        }
        self.announce(app);
        let found = check_feed(app).await;
        {
            let mut inner = self.lock();
            inner.last_checked = Some(Instant::now());
            inner.last_checked_at = Some(unix_millis());
            match found {
                Ok(Some(update)) => {
                    inner.state = UpdateState::Available {
                        update: available(&update),
                    };
                    inner.pending = Some(update);
                }
                Ok(None) => {
                    inner.state = UpdateState::UpToDate;
                    inner.pending = None;
                }
                Err(message) => {
                    crate::log::warning(
                        "desktop.updates",
                        format_args!("the update check failed: {message}"),
                    );
                    inner.state = UpdateState::Failed {
                        stage: UpdateStage::Check,
                        message,
                        update: inner.pending.as_ref().map(available),
                    };
                }
            }
        }
        self.announce(app)
    }

    /// Downloads and verifies the update found by the last check (REQ-263.1), announcing
    /// progress. Resolves when it is ready or failed; a download already running or done is not
    /// repeated, and none starts while a check runs. Downloading undoes Later for the version.
    pub(crate) async fn download<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<UpdateStatus, String> {
        let update = {
            let mut inner = self.lock();
            match inner.state {
                UpdateState::Downloading { .. }
                | UpdateState::Ready { .. }
                | UpdateState::Installing { .. } => return Ok(self.snapshot(&inner)),
                UpdateState::Available { .. }
                | UpdateState::Failed {
                    update: Some(_), ..
                } => {}
                UpdateState::Idle
                | UpdateState::Checking
                | UpdateState::UpToDate
                | UpdateState::Failed { update: None, .. } => {
                    return Err("No update is available to download.".to_owned());
                }
            }
            let update = inner
                .pending
                .clone()
                .ok_or_else(|| "No update is available to download.".to_owned())?;
            inner.postponed_version = None;
            inner.state = UpdateState::Downloading {
                update: available(&update),
                downloaded: 0,
                total: None,
            };
            inner.last_progress = Some(Instant::now());
            update
        };
        self.announce(app);
        let downloaded = update
            .download(
                |chunk, total| {
                    let due = {
                        let mut inner = self.lock();
                        if let UpdateState::Downloading {
                            downloaded,
                            total: known,
                            ..
                        } = &mut inner.state
                        {
                            *downloaded += chunk as u64;
                            *known = total;
                        }
                        let due = inner
                            .last_progress
                            .is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL);
                        if due {
                            inner.last_progress = Some(Instant::now());
                        }
                        due
                    };
                    if due {
                        self.announce(app);
                    }
                },
                || {},
            )
            .await;
        {
            let mut inner = self.lock();
            match downloaded {
                Ok(bytes) => {
                    inner.state = UpdateState::Ready {
                        update: available(&update),
                    };
                    inner.verified = Some(bytes);
                }
                Err(error) => {
                    let message = error.to_string();
                    crate::log::warning(
                        "desktop.updates",
                        format_args!("the update download failed: {message}"),
                    );
                    inner.state = UpdateState::Failed {
                        stage: UpdateStage::Download,
                        message,
                        update: Some(available(&update)),
                    };
                }
            }
        }
        Ok(self.announce(app))
    }

    /// Later (D11): hides the title-bar notice of the announced version for this session.
    pub(crate) fn postpone<R: Runtime>(&self, app: &AppHandle<R>) -> UpdateStatus {
        {
            let mut inner = self.lock();
            if let Some(version) = announced(&inner.state).map(|update| update.version.clone()) {
                inner.postponed_version = Some(version);
            }
        }
        self.announce(app)
    }

    /// Takes the downloaded update and its verified bytes for installing, marking it as
    /// installing. Errors when none is ready.
    pub(crate) fn begin_install<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<(Update, Vec<u8>), String> {
        let taken = {
            let mut guard = self.lock();
            let inner = &mut *guard;
            // The bytes are taken only once the state is ready, so a refused install keeps them.
            let (UpdateState::Ready { update: announced }, Some(update)) =
                (&inner.state, inner.pending.clone())
            else {
                return Err("No downloaded update is ready to install.".to_owned());
            };
            let announced = announced.clone();
            let Some(bytes) = inner.verified.take() else {
                return Err("No downloaded update is ready to install.".to_owned());
            };
            inner.state = UpdateState::Installing { update: announced };
            (update, bytes)
        };
        self.announce(app);
        Ok(taken)
    }

    /// Returns the update being installed to `ready` with its verified `bytes` (its installer
    /// could not be prepared or the data directory could not be released) or, with a `failure`,
    /// to failed (the installer could not start after the release; `bytes` are dropped).
    pub(crate) fn end_install<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        bytes: Vec<u8>,
        failure: Option<String>,
    ) {
        {
            let mut inner = self.lock();
            let UpdateState::Installing { update } = &inner.state else {
                crate::log::warning(
                    "desktop.updates",
                    format_args!("an install ended while none was running"),
                );
                return;
            };
            let announced = update.clone();
            match failure {
                None => {
                    inner.state = UpdateState::Ready { update: announced };
                    inner.verified = Some(bytes);
                }
                Some(message) => {
                    inner.state = UpdateState::Failed {
                        stage: UpdateStage::Install,
                        message,
                        update: Some(announced),
                    };
                }
            }
        }
        self.announce(app);
    }

    /// The download link of the announced update (Linux, D12).
    pub(crate) fn download_url(&self) -> Option<String> {
        announced(&self.lock().state).map(|update| update.download_url.clone())
    }

    async fn check_is_due<R: Runtime>(&self, app: &AppHandle<R>, launched_at: Instant) -> bool {
        if launched_at.elapsed() < FIRST_CHECK_DELAY {
            return false;
        }
        let (recent, known) = {
            let inner = self.lock();
            let recent = inner
                .last_checked
                .is_some_and(|last| last.elapsed() < CHECK_INTERVAL);
            (recent, inner.automatic_checks)
        };
        if recent {
            return false;
        }
        // The switch is kept current by every read and save; while it is still unknown, the
        // saved one is read once a check is due.
        let automatic = match known {
            Some(automatic) => Some(automatic),
            None => {
                let automatic = read_automatic_checks(app).await;
                self.lock().automatic_checks = automatic;
                automatic
            }
        };
        automatic == Some(true)
    }

    fn snapshot(&self, inner: &Inner) -> UpdateStatus {
        UpdateStatus {
            current_version: self.current_version.clone(),
            support: self.support.clone(),
            state: inner.state.clone(),
            automatic_checks: inner.automatic_checks,
            last_checked_at: inner.last_checked_at,
            postponed_version: inner.postponed_version.clone(),
            revision: inner.revision,
        }
    }

    /// Emits the status under a new revision to the main window and returns it.
    fn announce<R: Runtime>(&self, app: &AppHandle<R>) -> UpdateStatus {
        let status = {
            let mut inner = self.lock();
            inner.revision += 1;
            self.snapshot(&inner)
        };
        if let Err(error) = app.emit_to(MAIN, STATUS_EVENT, status.clone()) {
            crate::log::warning(
                "desktop.updates",
                format_args!("could not announce the update status: {error}"),
            );
        }
        status
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Every write leaves `Inner` consistent before a call that could panic.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The update a state carries, if any.
fn announced(state: &UpdateState) -> Option<&AvailableUpdate> {
    match state {
        UpdateState::Available { update }
        | UpdateState::Downloading { update, .. }
        | UpdateState::Ready { update }
        | UpdateState::Installing { update } => Some(update),
        UpdateState::Failed { update, .. } => update.as_ref(),
        UpdateState::Idle | UpdateState::Checking | UpdateState::UpToDate => None,
    }
}

fn available(update: &Update) -> AvailableUpdate {
    AvailableUpdate {
        version: update.version.clone(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        published_at: update
            .raw_json
            .get("pub_date")
            .and_then(Value::as_str)
            .map(str::to_owned),
        download_url: update.download_url.to_string(),
    }
}

/// The saved switch, read on the interactive lane, or none while the workbench is not open; an
/// unreadable file is logged.
async fn read_automatic_checks<R: Runtime>(app: &AppHandle<R>) -> Option<bool> {
    let workbench = app.state::<LaunchedWorkbench>().workbench().ok()?;
    let read = execution::submit(Lane::Interactive, Cancellation::new(), move |_| {
        workbench.update_checks()
    })
    .await;
    match read {
        Ok(preference) => Some(preference.automatic),
        Err(error) => {
            crate::log::warning(
                "desktop.updates",
                format_args!("the automatic update check setting cannot be read: {error}"),
            );
            None
        }
    }
}

async fn check_feed<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Update>, String> {
    let updater = app
        .updater_builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|error| error.to_string())?;
    updater.check().await.map_err(|error| error.to_string())
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// The feed override of [`FEED_OVERRIDE_VARIABLE`], checked: HTTPS anywhere, or plain HTTP on
/// the loopback address only (D3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FeedOverride {
    url: Url,
}

impl FeedOverride {
    /// Parses `value`; the error says why it is refused.
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        let url = Url::parse(value).map_err(|error| format!("{value} is not a URL: {error}"))?;
        match url.scheme() {
            "https" => Ok(Self { url }),
            "http" if is_loopback(&url) => Ok(Self { url }),
            "http" => Err(format!(
                "{value} uses plain HTTP outside this computer; only HTTPS or a loopback address is allowed"
            )),
            other => Err(format!(
                "{value} uses {other}; only HTTPS or loopback HTTP is allowed"
            )),
        }
    }

    fn insecure_transport(&self) -> bool {
        self.url.scheme() == "http"
    }
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// Applies [`FEED_OVERRIDE_VARIABLE`] to the updater plugin's configuration in `plugins` (the
/// `plugins` table of the Tauri configuration) and returns the support of this build. Called once
/// before the context is built; an invalid override is logged and ignored.
pub(crate) fn configure(plugins: &mut std::collections::HashMap<String, Value>) -> UpdateSupport {
    let value = std::env::var(FEED_OVERRIDE_VARIABLE).ok();
    configure_with(plugins, value.as_deref(), installed_by_installer())
}

/// [`configure`] with the override's `value` and whether the build is `installed`.
fn configure_with(
    plugins: &mut std::collections::HashMap<String, Value>,
    value: Option<&str>,
    installed: bool,
) -> UpdateSupport {
    let feed_override = value
        .filter(|value| !value.trim().is_empty())
        .and_then(|value| {
            FeedOverride::parse(value.trim())
                .inspect_err(|reason| {
                    crate::log::warning(
                        "desktop.updates",
                        format_args!("{FEED_OVERRIDE_VARIABLE} is ignored: {reason}"),
                    );
                })
                .ok()
        });
    let updater = plugins
        .entry("updater".to_owned())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if let (Some(feed), Value::Object(config)) = (&feed_override, updater) {
        config.insert(
            "endpoints".into(),
            Value::Array(vec![Value::String(feed.url.to_string())]),
        );
        if feed.insecure_transport() {
            config.insert(
                "dangerousInsecureTransportProtocol".into(),
                Value::Bool(true),
            );
        }
    }
    let first_endpoint = plugins
        .get("updater")
        .and_then(|updater| updater.get("endpoints"))
        .and_then(Value::as_array)
        .and_then(|endpoints| endpoints.first())
        .and_then(Value::as_str)
        .and_then(|endpoint| Url::parse(endpoint).ok());
    support(first_endpoint.as_ref(), feed_override.is_some(), installed)
}

/// Whether the bundler marked this executable with its package type (D7). Debug builds count as
/// development builds even inside a bundle (`run-desktop.sh` builds one).
fn installed_by_installer() -> bool {
    !cfg!(debug_assertions) && tauri::utils::platform::bundle_type().is_some()
}

/// The support of a build with `feed` pinned (after the override), the override set or not, and
/// installed by its installer or not.
fn support(feed: Option<&Url>, overridden: bool, installed: bool) -> UpdateSupport {
    if !installed && !overridden {
        return UpdateSupport::DevelopmentBuild;
    }
    let Some(feed) = feed else {
        return UpdateSupport::NoFeed;
    };
    UpdateSupport::Supported {
        feed_origin: feed.origin().ascii_serialization(),
        method: if cfg!(target_os = "linux") {
            UpdateMethod::Download
        } else {
            UpdateMethod::Install
        },
    }
}

/// An update whose install can start once the data directory is released, holding the verified
/// bytes so that a release that fails can return them ([`PreparedInstall::into_bytes`]). On
/// Windows the verified installer is already written, so a full disk refuses the install while
/// storage is still open.
pub(crate) struct PreparedInstall {
    #[cfg(target_os = "windows")]
    installer: std::path::PathBuf,
    #[cfg(target_os = "macos")]
    update: Update,
    bytes: Vec<u8>,
}

impl PreparedInstall {
    /// The verified bytes, to return the update to ready.
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// An installer that could not be prepared, with the verified bytes handed back.
pub(crate) struct PrepareFailure {
    pub(crate) message: String,
    pub(crate) bytes: Vec<u8>,
}

/// Writes the verified installer to a new folder under the temporary directory (Windows).
#[cfg(target_os = "windows")]
pub(crate) fn prepare_install(
    update: &Update,
    bytes: Vec<u8>,
) -> Result<PreparedInstall, PrepareFailure> {
    let folder = std::env::temp_dir().join("peer-spec-updates").join(format!(
        "{}-{}",
        std::process::id(),
        unix_millis()
    ));
    let installer = folder.join(format!("PeerSpec_{}_x64-setup.exe", update.version));
    if let Err(error) =
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&installer, &bytes))
    {
        return Err(PrepareFailure {
            message: format!("the installer could not be written: {error}"),
            bytes,
        });
    }
    Ok(PreparedInstall { installer, bytes })
}

/// Keeps the verified bundle for the plugin's install (macOS, not validated, D12).
#[cfg(target_os = "macos")]
pub(crate) fn prepare_install(
    update: &Update,
    bytes: Vec<u8>,
) -> Result<PreparedInstall, PrepareFailure> {
    Ok(PreparedInstall {
        update: update.clone(),
        bytes,
    })
}

/// Linux packages are not installed by PeerSpec (D12): the download link applies instead.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) fn prepare_install(
    _update: &Update,
    bytes: Vec<u8>,
) -> Result<PreparedInstall, PrepareFailure> {
    Err(PrepareFailure {
        message: "PeerSpec cannot install packages on this system; download the update instead."
            .into(),
        bytes,
    })
}

/// Starts the prepared installer after the release and exits the application (Windows): outside
/// the application job, in passive mode with relaunch, given this launch's arguments to relaunch
/// with. The installer is per user (`installMode: currentUser`), so it starts without
/// elevation; a per-machine installer would need `ShellExecute` with `runas` instead.
#[cfg(target_os = "windows")]
pub(crate) fn start_install<R: Runtime>(
    app: &AppHandle<R>,
    prepared: &PreparedInstall,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    let mut command = std::process::Command::new(&prepared.installer);
    for argument in installer_arguments(std::env::args_os().skip(1)) {
        command.raw_arg(argument);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    peer_spec_core::launch_outside_application_job(&mut command);
    command.spawn().map_err(|error| error.to_string())?;
    app.exit(0);
    Ok(())
}

/// Replaces the application bundle (the plugin verifies the bytes again) and restarts.
#[cfg(target_os = "macos")]
pub(crate) fn start_install<R: Runtime>(
    app: &AppHandle<R>,
    prepared: &PreparedInstall,
) -> Result<(), String> {
    prepared
        .update
        .install(&prepared.bytes)
        .map_err(|error| error.to_string())?;
    app.restart();
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) fn start_install<R: Runtime>(
    _app: &AppHandle<R>,
    _prepared: &PreparedInstall,
) -> Result<(), String> {
    Err("PeerSpec cannot install packages on this system; download the update instead.".into())
}

/// The NSIS arguments of an update: passive mode, update mode, relaunch, then `/ARGS` and the
/// relaunch arguments escaped as the updater plugin escapes them.
#[cfg(target_os = "windows")]
fn installer_arguments(
    relaunch: impl IntoIterator<Item = std::ffi::OsString>,
) -> Vec<std::ffi::OsString> {
    let mut arguments: Vec<std::ffi::OsString> = ["/P", "/UPDATE", "/R"]
        .map(Into::into)
        .into_iter()
        .collect();
    let relaunch: Vec<_> = relaunch.into_iter().map(escape_nsis_argument).collect();
    if !relaunch.is_empty() {
        arguments.push("/ARGS".into());
        arguments.extend(relaunch);
    }
    arguments
}

/// Quotes one relaunch argument for the NSIS installer's `/ARGS`: like the standard Windows
/// quoting, and also when it contains `/`, so NSIS does not read it as an option of its own.
/// Copied from `tauri-plugin-updater` (`escape_nsis_current_exe_arg`, MIT or Apache-2.0).
#[cfg(target_os = "windows")]
fn escape_nsis_argument(argument: impl AsRef<std::ffi::OsStr>) -> std::ffi::OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let argument = argument.as_ref();
    let mut escaped: Vec<u16> = Vec::new();
    let quote = argument.is_empty()
        || argument
            .as_encoded_bytes()
            .iter()
            .any(|byte| matches!(byte, b' ' | b'\t' | b'/'));
    if quote {
        escaped.push(u16::from(b'"'));
    }
    let mut backslashes = 0usize;
    for unit in argument.encode_wide() {
        if unit == u16::from(b'\\') {
            backslashes += 1;
        } else {
            if unit == u16::from(b'"') {
                // n backslashes before a quote become 2n + 1.
                escaped.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes + 1));
            }
            backslashes = 0;
        }
        escaped.push(unit);
    }
    if quote {
        // n backslashes before the closing quote become 2n.
        escaped.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
        escaped.push(u16::from(b'"'));
    }
    std::ffi::OsString::from_wide(&escaped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D3: an override is HTTPS anywhere or HTTP on the loopback address only.
    #[test]
    fn a_feed_override_is_https_or_loopback_http() {
        for accepted in [
            "https://updates.example.com/latest.json",
            "http://127.0.0.1:8787/latest.json",
            "http://localhost:8787/latest.json",
            "http://[::1]:8787/latest.json",
        ] {
            assert!(FeedOverride::parse(accepted).is_ok(), "{accepted}");
        }
        for refused in [
            "http://updates.example.com/latest.json",
            "http://192.168.1.4/latest.json",
            "file:///C:/feed/latest.json",
            "not a url",
        ] {
            assert!(FeedOverride::parse(refused).is_err(), "{refused}");
        }
        assert!(
            FeedOverride::parse("http://127.0.0.1:1/x")
                .unwrap()
                .insecure_transport()
        );
        assert!(
            !FeedOverride::parse("https://example.com/x")
                .unwrap()
                .insecure_transport()
        );
    }

    /// D7: a development build never checks unless overridden, and a build without a feed says
    /// so.
    #[test]
    fn support_needs_an_installed_build_or_the_override_and_a_feed() {
        let feed = Url::parse("https://updates.example.com/peer-spec/latest.json").unwrap();
        assert_eq!(
            support(Some(&feed), false, false),
            UpdateSupport::DevelopmentBuild
        );
        assert_eq!(support(None, false, false), UpdateSupport::DevelopmentBuild);
        assert_eq!(support(None, false, true), UpdateSupport::NoFeed);
        let UpdateSupport::Supported { feed_origin, .. } = support(Some(&feed), false, true) else {
            panic!("an installed build with a feed can update");
        };
        assert_eq!(feed_origin, "https://updates.example.com");
        assert!(matches!(
            support(Some(&feed), true, false),
            UpdateSupport::Supported { .. }
        ));
    }

    /// The override replaces the pinned endpoints, allows plain HTTP only for loopback, and an
    /// invalid one leaves the pinned configuration as it was.
    #[test]
    fn the_override_replaces_the_pinned_endpoints() {
        let pinned = || {
            let mut plugins = std::collections::HashMap::new();
            plugins.insert(
                "updater".into(),
                serde_json::json!({ "pubkey": "key", "endpoints": [] }),
            );
            plugins
        };
        let mut plugins = pinned();
        assert_eq!(
            configure_with(&mut plugins, None, true),
            UpdateSupport::NoFeed
        );
        assert_eq!(plugins, pinned());

        let mut plugins = pinned();
        let support = configure_with(
            &mut plugins,
            Some("http://127.0.0.1:8787/latest.json"),
            false,
        );
        assert!(matches!(support, UpdateSupport::Supported { .. }));
        assert_eq!(
            plugins["updater"]["endpoints"],
            serde_json::json!(["http://127.0.0.1:8787/latest.json"])
        );
        assert_eq!(
            plugins["updater"]["dangerousInsecureTransportProtocol"],
            true
        );
        assert_eq!(plugins["updater"]["pubkey"], "key");

        let mut plugins = pinned();
        let support = configure_with(&mut plugins, Some("http://example.com/latest.json"), false);
        assert_eq!(support, UpdateSupport::DevelopmentBuild);
        assert_eq!(plugins, pinned());
    }

    /// The status reaches the interface in the core's tagged snake_case format (D28).
    #[test]
    fn the_status_wire_format_is_tagged_snake_case() {
        let status = UpdateStatus {
            current_version: "0.1.0".into(),
            support: UpdateSupport::Supported {
                feed_origin: "https://example.com".into(),
                method: UpdateMethod::Install,
            },
            state: UpdateState::Downloading {
                update: AvailableUpdate {
                    version: "0.2.0".into(),
                    notes: None,
                    published_at: None,
                    download_url: "https://example.com/a.exe".into(),
                },
                downloaded: 10,
                total: Some(20),
            },
            automatic_checks: Some(true),
            last_checked_at: None,
            postponed_version: None,
            revision: 7,
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["revision"], 7);
        assert_eq!(json["support"]["kind"], "supported");
        assert_eq!(json["support"]["method"], "install");
        assert_eq!(json["state"]["kind"], "downloading");
        assert_eq!(json["state"]["update"]["version"], "0.2.0");
        assert_eq!(json["state"]["total"], 20);
    }

    /// The relaunch arguments reach the installer quoted for NSIS, so a launch with a data
    /// directory relaunches with the same one.
    #[cfg(target_os = "windows")]
    #[test]
    fn installer_arguments_relaunch_with_the_launch_arguments() {
        let plain = installer_arguments(Vec::new());
        assert_eq!(plain, ["/P", "/UPDATE", "/R"].map(std::ffi::OsString::from));
        let arguments =
            installer_arguments(["--data-directory", r"C:\Users\a b\data"].map(Into::into));
        assert_eq!(
            arguments,
            [
                "/P",
                "/UPDATE",
                "/R",
                "/ARGS",
                "--data-directory",
                r#""C:\Users\a b\data""#
            ]
            .map(std::ffi::OsString::from)
        );
        assert_eq!(escape_nsis_argument("a/b"), r#""a/b""#);
        assert_eq!(escape_nsis_argument(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(escape_nsis_argument(r"ends\ "), r#""ends\ ""#);
        assert_eq!(escape_nsis_argument(r"dir\"), r"dir\");
        assert_eq!(escape_nsis_argument(r"a b\"), r#""a b\\""#);
        assert_eq!(escape_nsis_argument(""), r#""""#);
    }
}
