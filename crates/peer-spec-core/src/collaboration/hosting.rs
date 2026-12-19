//! The host share domain (SPEC-009 revision 2026-10-10, D10–D13): sharing one specification as
//! one hosted session, its access list and options, the hash-chained event log, the command
//! authority and the disclosure of the host's own changes.
//!
//! A Share starts the existing [`HostSession`] with a [`authority::ShareAuthority`], writes the
//! disclosure baseline (Genesis, the complete source manifest and, when chosen, the existing
//! discussions of the specification and its project) and starts a runtime thread
//! ([`runtime`]) that turns the host's later local changes into records. Access is per
//! specification (`share_access`) and survives sessions; pairing and known people are per
//! device (`known_people`).
//!
//! Lifecycle of a share (`shares.state`): `active` while this process hosts it; a share whose
//! process ended (restart, collaboration turned off) is reported `Paused` and never restarts
//! networking by itself — [`Workbench::resume_sharing`] rebinds its stored ports, restores its
//! members and continues the same session and log; Stop sharing appends `SessionEnded`, delivers
//! it for at most [`END_GRACE`] and makes the share `ended`. Sharing an ended specification
//! starts a new session and discards the previous session's log.
//!
//! An Editor's agent edit (`PublishProposal`, D12) becomes a `PeerPublication` proposal of the
//! host's specification: applied at once through the journalled source writer when "Apply agent
//! edits automatically" is on and every base is current, otherwise left for the host's review,
//! whose decision the runtime announces (`SourceRevisionPublished` naming the proposal and agent,
//! or `ProposalRejected`).
//!
//! Lock order: [`Shares::transition`], then the writer, then a session's view. No writer is held
//! while a collaboration component starts or stops.
//!
//! Dependency direction: uses `host`, `discovery`, `identity`, `trust`, `persistence`, the codec,
//! `conversations::shared`, `people`, `files` and the store; nothing in `collaboration` depends
//! on it.
mod authority;
mod disclosure;
mod log;
mod runtime;

pub(crate) use self::disclosure::{local_message_of, wire_id};

use self::authority::{Access, ShareAuthority, ensure_member, wall_clock_ms};
use self::log::SessionView;
use super::activity::{self, Known, RunActivities, Turn};
use super::code_context::{self, CodeWatch, CommitFacts, FailureLog, PresentPerson};
use super::discovery::{
    Advertisement, AdvertisingHandle, DisplayIdentity, InterfacePolicy, JoinModeHint, SessionLabel,
};
use super::enrollment::DisplayName;
use super::host::{
    AdmitError, Arrival, HostConfig, HostError, HostSession, HostTimings, RequestId,
};
use super::identity::{DeviceIdentity, IdentityError, KeyPin};
use super::lifecycle::{CollaborationPhase, CollaborationRegistration};
use super::local_code::{LocalCode, LocalCodeCell};
use super::pairing::JoinMode;
use super::persistence::{SqliteTrustStore, role_from_stored, stored_role};
use super::presence::{PresencePerson, PresenceStatus};
use super::protocol::events::{Actor, KnownEventKind};
use super::protocol::scalar::{Sequence, WireUuid};
use super::share::{GenesisBody, MemberRevokedBody, MemberRoleChangedBody, RepositoryState};
use super::trust::{KnownPeople, KnownPeopleStore, MemberRole};
use crate::execution::recover_lock as lock;
use crate::{Cancellation, ChangeKind, CoreState, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long the end of a session or a removal waits to reach connected members before their
/// connections close.
pub const END_GRACE: Duration = Duration::from_millis(500);

/// Schema 20 → 21: the host's shares, access lists, session members, event logs and command
/// receipts. Only new tables; existing rows are untouched.
///
/// `disclosed_after_ordinal` (beyond the planned columns) records which discussions a share
/// discloses automatically: those with a larger `conversations.ordinal`, so discussions that
/// existed before a share without existing discussions stay private across Resume.
pub(crate) fn upgrade_to_21(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE shares (
            specification_id TEXT PRIMARY KEY REFERENCES specifications(id),
            session TEXT NOT NULL UNIQUE CHECK(length(session)=36),
            epoch TEXT NOT NULL CHECK(length(epoch)=36),
            general_access TEXT NOT NULL CHECK(general_access IN('people','nearby')),
            auto_apply INTEGER NOT NULL CHECK(auto_apply IN(0,1)),
            join_mode TEXT NOT NULL CHECK(join_mode IN('secured','open')),
            enrollment_port INTEGER NOT NULL CHECK(enrollment_port BETWEEN 1 AND 65535),
            data_port INTEGER NOT NULL CHECK(data_port BETWEEN 1 AND 65535),
            started_at_ms INTEGER NOT NULL CHECK(started_at_ms>=0),
            state TEXT NOT NULL CHECK(state IN('active','paused','ended')),
            disclosed_after_ordinal INTEGER NOT NULL CHECK(disclosed_after_ordinal>=0));
         CREATE TABLE share_access (
            specification_id TEXT NOT NULL REFERENCES specifications(id),
            pin TEXT NOT NULL CHECK(length(pin)=64 AND pin NOT GLOB '*[^0-9a-f]*'),
            label TEXT NOT NULL CHECK(length(trim(label))>0 AND length(CAST(label AS BLOB))<=128),
            role TEXT NOT NULL CHECK(role IN('Viewer','Commenter','Editor')),
            PRIMARY KEY(specification_id,pin));
         CREATE TABLE share_members (
            session TEXT NOT NULL CHECK(length(session)=36),
            member TEXT NOT NULL CHECK(length(member)=36),
            pin TEXT NOT NULL CHECK(length(pin)=64 AND pin NOT GLOB '*[^0-9a-f]*'),
            PRIMARY KEY(session,member));
         CREATE TABLE share_events (
            session TEXT NOT NULL CHECK(length(session)=36),
            seq INTEGER NOT NULL CHECK(seq>=0),
            hash TEXT NOT NULL CHECK(length(hash)=64),
            record BLOB NOT NULL,
            PRIMARY KEY(session,seq));
         CREATE TABLE share_receipts (
            session TEXT NOT NULL CHECK(length(session)=36),
            member TEXT NOT NULL CHECK(length(member)=36),
            op TEXT NOT NULL CHECK(length(op)=36),
            input_digest TEXT NOT NULL CHECK(length(input_digest)=64),
            receipt TEXT NOT NULL,
            PRIMARY KEY(session,member,op));",
    )?;
    Ok(())
}

/// Who may ask to join a shared specification (the Share dialog's General access).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum GeneralAccess {
    /// Only people with access, and people with an invite link.
    PeopleWithAccess,
    /// The share is also announced nearby, and anyone nearby can ask to join.
    AnyoneNearby,
}

impl GeneralAccess {
    fn stored(self) -> &'static str {
        match self {
            Self::PeopleWithAccess => "people",
            Self::AnyoneNearby => "nearby",
        }
    }
}

/// The choices of a new Share.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShareOptions {
    pub general_access: GeneralAccess,
    pub join_mode: JoinMode,
    /// Apply agent edits automatically (D12).
    pub auto_apply: bool,
    /// The host's display name shown to people who join.
    pub host_label: String,
    /// Disclose the specification's and its project's existing discussions.
    pub include_existing_discussions: bool,
}

/// Where a share stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ShareState {
    /// This app hosts it now.
    Active,
    /// Shared before this app (or collaboration) stopped; Resume sharing continues it.
    Paused,
    /// Sharing was stopped.
    Ended,
}

/// One person with access, with their connection while the share is active.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SharePerson {
    /// The device key pin, lowercase hex.
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub pin: KeyPin,
    pub label: String,
    pub role: MemberRole,
    pub connected: bool,
}

/// A first-time device asking to join.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShareRequest {
    /// The request's number for Admit, Decline and Show code.
    pub request: u64,
    pub label: String,
    /// The device key pin, lowercase hex.
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub pin: KeyPin,
    /// The key fingerprint people compare ([`KeyPin::fingerprint`]).
    pub fingerprint: String,
    /// Arrived with an invite link rather than from the nearby list.
    pub invited: bool,
    /// A Secured share shows the comparison code on both screens before Admit.
    pub needs_code: bool,
    /// The code, once the host took it for display.
    pub comparison_code: Option<String>,
    /// A recorded person with the same name on another device: "Not the device you know as …".
    pub name_conflict: Option<String>,
    /// When the request arrived, in milliseconds since the Unix epoch (wall clock).
    pub arrived_at_ms: u64,
    /// The request expired: the guest was told, Admit and Decline are refused, and it leaves the
    /// list shortly (REQ-111.7).
    pub expired: bool,
}

/// How many people are asking to join one hosted specification ([`Workbench::pending_join_counts`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingJoinCount {
    pub specification_id: String,
    /// At least one.
    pub pending: u32,
}

/// A shared specification as the Share dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShareStatus {
    pub specification_id: String,
    pub state: ShareState,
    pub session: String,
    pub general_access: GeneralAccess,
    pub auto_apply: bool,
    pub join_mode: JoinMode,
    pub people: Vec<SharePerson>,
    pub pending: Vec<ShareRequest>,
    /// The last invite link created in this session.
    pub invite_link: Option<String>,
}

/// Which discussions and files a session discloses.
#[derive(Clone, Debug)]
struct ShareScope {
    specification_id: String,
    project_id: Option<String>,
    disclosed_after_ordinal: i64,
}

/// The installation's device identity and known people, loaded once for every share.
struct Device {
    identity: Arc<DeviceIdentity>,
    known_people: Arc<Mutex<KnownPeople>>,
}

/// The process's hosted shares, owned by the core state and shared by every Workbench handle.
#[derive(Default)]
pub(crate) struct Shares {
    active: Mutex<HashMap<String, Arc<ActiveShare>>>,
    /// Serializes Share, Resume, Stop and access changes.
    transition: Mutex<()>,
    device: Mutex<Option<Arc<Device>>>,
    /// Interface addresses chosen instead of the automatic one (tests use loopback).
    interfaces: Mutex<Option<Vec<IpAddr>>>,
}

impl Shares {
    /// Tells the share of `specification_id`, if one is hosted, that the host decided one of its
    /// proposals, so its runtime checks once for an undisclosed decision on a peer's agent edit.
    /// Called by the review decision path after its commit; reads nothing.
    pub(crate) fn proposal_decided(&self, specification_id: &str) {
        if let Some(share) = lock(&self.active).get(specification_id) {
            share.proposal_decided();
        }
    }

    /// Whether this device hosts any specification now; reads only the map of shares.
    pub(crate) fn any_live(&self) -> bool {
        lock(&self.active).values().any(|share| share.is_live())
    }

    /// Records `run_id`'s turn in every hosted share (`None`: ended), shown only by a share that
    /// discloses its discussion, and puts the host's resulting agent activity in its presence.
    pub(crate) fn run_activity(&self, run_id: &str, turn: Option<Turn>) {
        let shares: Vec<Arc<ActiveShare>> = lock(&self.active).values().cloned().collect();
        for share in shares {
            share.run_activity(run_id, turn);
        }
    }

    /// What the hosted shares know of `run_id`'s turn in `discussion` ([`Known`]).
    pub(crate) fn known(&self, run_id: &str, discussion: WireUuid) -> Known {
        lock(&self.active)
            .values()
            .map(|share| {
                if !share.authority.discloses(discussion) {
                    Known::Hidden
                } else if share.activities.records(run_id, discussion) {
                    Known::Recorded
                } else {
                    Known::Shown
                }
            })
            .max()
            .unwrap_or(Known::Hidden)
    }

    /// Reports the host typing in `discussion` of the hosted `specification_id` (`None`:
    /// stopped); a discussion the session does not disclose reports none. Returns whether this
    /// device hosts the specification now.
    pub(crate) fn set_typing(&self, specification_id: &str, discussion: Option<WireUuid>) -> bool {
        let Some(share) = self.live(specification_id) else {
            return false;
        };
        let discussion = discussion.filter(|discussion| share.authority.discloses(*discussion));
        share.host.set_presence_typing(discussion);
        true
    }

    /// Sends this device's newly recorded outcome of `message_id` (approved, declined, steered)
    /// to the members of every hosted session that discloses the message (`agent-requests`).
    pub(crate) fn agent_outcome_recorded(&self, core: &CoreState, message_id: &str) {
        let Some(message) = disclosure::wire_id(message_id) else {
            return;
        };
        let shares: Vec<Arc<ActiveShare>> = lock(&self.active).values().cloned().collect();
        for share in shares {
            share.authority.announce_notes(core, message);
        }
    }

    /// Whether this device hosts `specification_id` now.
    pub(crate) fn hosts_now(&self, specification_id: &str) -> bool {
        self.live(specification_id).is_some()
    }

    fn live(&self, specification_id: &str) -> Option<Arc<ActiveShare>> {
        let mut active = lock(&self.active);
        match active.get(specification_id) {
            Some(share) if share.is_live() => Some(Arc::clone(share)),
            Some(_) => {
                // Stopped underneath (collaboration turned off): forget the stale handle.
                active.remove(specification_id);
                None
            }
            None => None,
        }
    }

    fn require_live(&self, specification_id: &str) -> Result<Arc<ActiveShare>, WorkbenchError> {
        self.live(specification_id).ok_or_else(|| {
            WorkbenchError::Unavailable(
                "This specification is not being shared right now. Resume sharing first.".into(),
            )
        })
    }

    fn device(&self, workbench: &Workbench) -> Result<Arc<Device>, WorkbenchError> {
        let mut device = lock(&self.device);
        if let Some(device) = device.as_ref() {
            return Ok(Arc::clone(device));
        }
        let identity = DeviceIdentity::load_or_create(workbench.data_directory())
            .map_err(IdentityError::unavailable)?;
        let loaded = Arc::new(Device {
            identity: Arc::new(identity),
            known_people: Arc::new(Mutex::new(load_known_people(workbench)?)),
        });
        *device = Some(Arc::clone(&loaded));
        Ok(loaded)
    }

    /// The listener addresses: the chosen ones, or the address of the default local network.
    fn interfaces(&self) -> Result<Vec<IpAddr>, WorkbenchError> {
        if let Some(chosen) = lock(&self.interfaces).clone() {
            return Ok(chosen);
        }
        local_network_address().map(|address| vec![address])
    }

    /// Uses `identity` and loopback listeners instead of the user key file and the network.
    #[cfg(test)]
    pub(crate) fn use_for_tests(&self, identity: DeviceIdentity) {
        *lock(&self.device) = Some(Arc::new(Device {
            identity: Arc::new(identity),
            known_people: Arc::new(Mutex::new(KnownPeople::new())),
        }));
        *lock(&self.interfaces) = Some(vec![IpAddr::from([127, 0, 0, 1])]);
    }
}

/// One share this process hosts now.
struct ActiveShare {
    authority: Arc<ShareAuthority>,
    host: HostSession,
    runtime: Mutex<Option<Arc<CollaborationRegistration>>>,
    advertisement: Mutex<Option<AdvertisingHandle>>,
    general_access: Mutex<GeneralAccess>,
    join_mode: JoinMode,
    host_label: String,
    title: String,
    invite: Mutex<Option<String>>,
    codes: Mutex<HashMap<RequestId, String>>,
    /// Refreshes the host's own code context in presence (D16) while the share is active.
    code: Mutex<Option<CodeWatch>>,
    /// How far each guest's HEAD is from the host's, and what the host's repository knows
    /// about each HEAD, read by the code watch (D16).
    commits: CommitFacts,
    /// The host's checkouts of the repository, read by the code watch.
    local: LocalCodeCell,
    /// A proposal of the specification may have been decided since the runtime last checked;
    /// starts set so the runtime checks once for decisions made before this share started.
    decided: AtomicBool,
    /// The host's agent turns in the session's disclosed discussions, by run (SPEC-018 §6).
    activities: RunActivities,
}

impl ActiveShare {
    fn is_live(&self) -> bool {
        lock(&self.runtime)
            .as_ref()
            .is_some_and(|runtime| runtime.with_active(|| ()).is_ok())
    }

    fn general_access(&self) -> GeneralAccess {
        *lock(&self.general_access)
    }

    /// Records a member who joined (known person or admitted) in the session.
    fn record_member(
        &self,
        core: &CoreState,
        member: WireUuid,
        pin: &KeyPin,
        label: &str,
    ) -> Result<(), WorkbenchError> {
        self.authority
            .transact(core, true, |log, _| {
                let stored: Option<String> = log
                    .connection()
                    .query_row(
                        "SELECT a.role FROM shares s JOIN share_access a
                         ON a.specification_id=s.specification_id
                         WHERE s.specification_id=?1 AND s.session=?2 AND s.epoch=?3
                           AND s.state='active' AND a.pin=?4",
                        params![
                            self.authority.scope.specification_id,
                            self.authority.session.to_string(),
                            self.authority.epoch.to_string(),
                            pin.to_string()
                        ],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(role) = stored.as_deref().and_then(role_from_stored) else {
                    return Ok(());
                };
                if !self
                    .host
                    .members()
                    .iter()
                    .any(|live| live.member == member && live.pin == *pin)
                {
                    return Ok(());
                }
                ensure_member(log, member, pin, label, role)
            })
            .map(|_| ())
    }

    fn proposal_decided(&self) {
        self.decided.store(true, Ordering::SeqCst);
    }

    /// Records `run_id`'s turn (`None`: ended or not disclosed) and shows the latest started
    /// turn as the host's agent activity.
    /// Records `run_id`'s turn here, shown only when this share discloses its discussion.
    fn run_activity(&self, run_id: &str, turn: Option<Turn>) {
        let shown = turn.filter(|turn| self.authority.discloses(turn.discussion));
        let activity = self.activities.update(run_id, shown);
        self.host.set_presence_activity(activity);
    }

    /// Seeds the host's agent activity once from the store, under the writer so no run
    /// publication interleaves (SPEC-018 design §6).
    fn seed_activity(&self, core: &CoreState) -> Result<(), WorkbenchError> {
        let state = core.writer()?;
        for (run_id, conversation_id, waiting_for_owner) in
            activity::active_turns(&state.store.connection)?
        {
            let turn = wire_id(&conversation_id).map(|discussion| Turn {
                discussion,
                waiting_for_owner,
            });
            self.run_activity(&run_id, turn);
        }
        Ok(())
    }

    /// Takes the signal of [`Shares::proposal_decided`]: whether a decision may wait.
    fn take_decided(&self) -> bool {
        self.decided.swap(false, Ordering::SeqCst)
    }

    /// Whether the host decided an Editor's agent edit that the session has not announced yet.
    fn awaits_decision(&self, core: &CoreState) -> Result<bool, WorkbenchError> {
        disclosure::awaits_decision(
            &*core.reads()?,
            &self.authority.view(),
            self.authority.session,
        )
    }

    /// Discloses the host's local discussion changes and decisions on Editor agent edits, and
    /// with `files` its file changes.
    fn disclose(&self, core: &CoreState, files: bool) -> Result<(), WorkbenchError> {
        let manifest = if files {
            Some(disclosure::read_manifest(
                core,
                &self.authority.scope.specification_id,
            )?)
        } else {
            None
        };
        let scope = self.authority.scope.clone();
        self.authority
            .transact(core, false, |log, _| {
                disclosure::disclose_decisions(log, manifest.as_deref())?;
                if let Some(manifest) = manifest {
                    // The host cannot tell who changed a file on disk.
                    disclosure::disclose_manifest(log, manifest, Actor::External)?;
                }
                disclosure::disclose_discussions(log, &scope)
            })
            .map(|_| ())
    }

    /// Asks for a fresh read of the host's code context (a file or catalog change).
    fn refresh_code(&self) {
        if let Some(code) = lock(&self.code).as_ref() {
            code.wake();
        }
    }

    /// Stops the code context, the runtime thread, the advertisement and the session, in that
    /// order.
    fn shut_down(self: Arc<Self>) {
        let code = lock(&self.code).take();
        drop(code);
        if let Some(runtime) = lock(&self.runtime).take() {
            runtime.stop();
        }
        if let Some(advertisement) = lock(&self.advertisement).take() {
            // A withdrawal that is not confirmed stays owned by the lifecycle for retry.
            let _stopped = advertisement.stop();
        }
        // Other observers may retain this share. Stop its listeners before returning to the caller.
        let _stopped = self.host.shutdown();
    }
}

/// The stored record of a share.
struct StoredShare {
    session: WireUuid,
    epoch: WireUuid,
    general_access: GeneralAccess,
    auto_apply: bool,
    join_mode: JoinMode,
    enrollment_port: u16,
    data_port: u16,
    state: String,
    disclosed_after_ordinal: i64,
}

impl StoredShare {
    fn load(
        connection: &Connection,
        specification_id: &str,
    ) -> Result<Option<Self>, WorkbenchError> {
        let row = connection
            .query_row(
                "SELECT session,epoch,general_access,auto_apply,join_mode,enrollment_port,
                        data_port,state,disclosed_after_ordinal
                 FROM shares WHERE specification_id=?1",
                [specification_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, u16>(5)?,
                        row.get::<_, u16>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, i64>(8)?,
                    ))
                },
            )
            .optional()?;
        let Some(row) = row else {
            return Ok(None);
        };
        if !matches!(row.7.as_str(), "active" | "paused" | "ended") {
            return Err(damaged());
        }
        Ok(Some(Self {
            session: WireUuid::parse(&row.0).map_err(|_| damaged())?,
            epoch: WireUuid::parse(&row.1).map_err(|_| damaged())?,
            general_access: match row.2.as_str() {
                "people" => GeneralAccess::PeopleWithAccess,
                "nearby" => GeneralAccess::AnyoneNearby,
                _ => return Err(damaged()),
            },
            auto_apply: match row.3 {
                0 => false,
                1 => true,
                _ => return Err(damaged()),
            },
            join_mode: match row.4.as_str() {
                "open" => JoinMode::Open,
                "secured" => JoinMode::Secured,
                _ => return Err(damaged()),
            },
            enrollment_port: row.5,
            data_port: row.6,
            state: row.7,
            disclosed_after_ordinal: row.8,
        }))
    }

    fn ended(&self) -> bool {
        self.state == "ended"
    }
}

impl Workbench {
    /// Shares a specification as a new hosted session (D10): starts the listeners, writes the
    /// disclosure baseline and, for [`GeneralAccess::AnyoneNearby`], announces it nearby.
    /// Refused while it is already shared or paused (resume it instead), and with `Unavailable`
    /// while the Collaboration capability is off. Run on the control lane: it reads the
    /// specification's files and binds sockets.
    pub fn share_specification(
        &self,
        specification_id: &str,
        options: ShareOptions,
    ) -> Result<ShareStatus, WorkbenchError> {
        self.require_collaboration()?;
        let interfaces = self.core.shares.interfaces()?;
        self.start_share(specification_id, options, interfaces)
    }

    fn start_share(
        &self,
        specification_id: &str,
        options: ShareOptions,
        interfaces: Vec<IpAddr>,
    ) -> Result<ShareStatus, WorkbenchError> {
        let shares = &self.core.shares;
        let transition = lock(&shares.transition);
        if shares.live(specification_id).is_some() {
            return Err(WorkbenchError::Conflict(
                "This specification is already shared.".into(),
            ));
        }
        let stored = StoredShare::load(&*self.core.reads()?, specification_id)?;
        if stored.as_ref().is_some_and(|stored| !stored.ended()) {
            return Err(WorkbenchError::Conflict(
                "Sharing this specification is paused. Resume sharing to continue.".into(),
            ));
        }
        let host_label = options.host_label.trim().to_owned();
        let host_name = DisplayName::new(host_label.clone()).map_err(|_| {
            WorkbenchError::InvalidInput("Choose a name of at most 128 bytes to share.".into())
        })?;
        if host_label.is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Choose a name to share with.".into(),
            ));
        }
        let catalog = self.core.catalog();
        let row = crate::specification(&catalog, specification_id)?;
        let project_label = match &row.project_id {
            Some(project_id) => crate::project(&catalog, project_id)?.label,
            None => String::new(),
        };
        let folder = std::path::Path::new(&row.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let manifest = disclosure::read_manifest(&self.core, specification_id)?;
        let repository_identity = self.share_repository_identity(specification_id)?;
        let device = shares.device(self)?;
        let (session, epoch) = (
            WireUuid(uuid::Uuid::new_v4()),
            WireUuid(uuid::Uuid::new_v4()),
        );
        let (access, floor) = {
            let reads = self.core.reads()?;
            let floor: i64 = if options.include_existing_discussions {
                0
            } else {
                reads.query_row(
                    "SELECT COALESCE(MAX(ordinal),0) FROM conversations",
                    [],
                    |row| row.get(0),
                )?
            };
            (load_access(&reads, specification_id)?, floor)
        };
        let scope = ShareScope {
            specification_id: specification_id.to_owned(),
            project_id: row.project_id.clone(),
            disclosed_after_ordinal: floor,
        };
        let authority = Arc::new(ShareAuthority::new(
            &self.core,
            device.identity.pin(),
            scope.clone(),
            session,
            epoch,
            SessionView::default(),
            access,
            options.auto_apply,
        ));
        let host = self.start_host(
            &device,
            &authority,
            session,
            epoch,
            options.join_mode,
            host_name,
            interfaces,
            (0, 0),
        )?;
        let ports = (
            host.enrollment_addresses()[0].port(),
            host.data_addresses()[0].port(),
        );
        let share = Arc::new(ActiveShare {
            authority: Arc::clone(&authority),
            host,
            runtime: Mutex::new(None),
            advertisement: Mutex::new(None),
            general_access: Mutex::new(options.general_access),
            join_mode: options.join_mode,
            host_label: host_label.clone(),
            title: row.title.clone(),
            invite: Mutex::new(None),
            codes: Mutex::new(HashMap::new()),
            code: Mutex::new(None),
            commits: CommitFacts::default(),
            local: LocalCodeCell::default(),
            decided: AtomicBool::new(true),
            activities: RunActivities::default(),
        });
        let previous = stored.map(|stored| stored.session);
        let baseline = authority.transact(&self.core, false, |log, _| {
            let connection = log.connection();
            if let Some(previous) = previous {
                for table in ["share_events", "share_members", "share_receipts"] {
                    connection.execute(
                        &format!("DELETE FROM {table} WHERE session=?1"),
                        [previous.to_string()],
                    )?;
                }
            }
            connection.execute(
                "INSERT INTO shares(specification_id,session,epoch,general_access,auto_apply,
                    join_mode,enrollment_port,data_port,started_at_ms,state,disclosed_after_ordinal)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'active',?10)
                 ON CONFLICT(specification_id) DO UPDATE SET session=excluded.session,
                    epoch=excluded.epoch,general_access=excluded.general_access,
                    auto_apply=excluded.auto_apply,join_mode=excluded.join_mode,
                    enrollment_port=excluded.enrollment_port,data_port=excluded.data_port,
                    started_at_ms=excluded.started_at_ms,state='active',
                    disclosed_after_ordinal=excluded.disclosed_after_ordinal",
                params![
                    specification_id,
                    session.to_string(),
                    epoch.to_string(),
                    options.general_access.stored(),
                    options.auto_apply,
                    options.join_mode.as_str(),
                    ports.0,
                    ports.1,
                    log.recorded_at_ms() as i64,
                    floor
                ],
            )?;
            log.push(
                KnownEventKind::Genesis,
                Actor::Host,
                &GenesisBody {
                    specification_title: row.title.clone(),
                    specification_folder: folder,
                    project_label,
                    host_pin: device.identity.pin().to_string(),
                    host_label: host_label.clone(),
                    repository_identity,
                },
            )?;
            disclosure::disclose_manifest(log, manifest, Actor::Host)?;
            disclosure::disclose_discussions(log, &scope)
        });
        if let Err(error) = baseline {
            share.shut_down();
            return Err(error);
        }
        self.activate(share, specification_id)?;
        drop(transition);
        self.published_status(specification_id)
    }

    /// Continues a paused share (D14 keeps networking off until the person resumes): rebinds its
    /// stored ports, restores its members with their current access, so guests reattach without
    /// pairing again, and discloses what changed while it was paused.
    pub fn resume_sharing(&self, specification_id: &str) -> Result<ShareStatus, WorkbenchError> {
        self.require_collaboration()?;
        let interfaces = self.core.shares.interfaces()?;
        self.resume_share(specification_id, interfaces)
    }

    fn resume_share(
        &self,
        specification_id: &str,
        interfaces: Vec<IpAddr>,
    ) -> Result<ShareStatus, WorkbenchError> {
        let shares = &self.core.shares;
        let transition = lock(&shares.transition);
        if shares.live(specification_id).is_some() {
            drop(transition);
            return self.published_status(specification_id);
        }
        let reads = self.core.reads()?;
        let stored = StoredShare::load(&reads, specification_id)?.ok_or_else(not_shared)?;
        if stored.ended() {
            return Err(WorkbenchError::Conflict(
                "Sharing of this specification was stopped. Share it again.".into(),
            ));
        }
        let view = SessionView::load(&reads, stored.session)?;
        let access = load_access(&reads, specification_id)?;
        let members: Vec<(String, String)> = reads
            .prepare("SELECT member,pin FROM share_members WHERE session=?1")?
            .query_map([stored.session.to_string()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        drop(reads);
        let host_label = view.host_label.clone().ok_or_else(damaged)?;
        let row = crate::specification(&self.core.catalog(), specification_id)?;
        let device = shares.device(self)?;
        let scope = ShareScope {
            specification_id: specification_id.to_owned(),
            project_id: row.project_id.clone(),
            disclosed_after_ordinal: stored.disclosed_after_ordinal,
        };
        let authority = Arc::new(ShareAuthority::new(
            &self.core,
            device.identity.pin(),
            scope,
            stored.session,
            stored.epoch,
            view,
            access.clone(),
            stored.auto_apply,
        ));
        let host_name = DisplayName::new(host_label.clone()).map_err(|_| damaged())?;
        let host = self.start_host(
            &device,
            &authority,
            stored.session,
            stored.epoch,
            stored.join_mode,
            host_name,
            interfaces,
            (stored.enrollment_port, stored.data_port),
        )?;
        let session_members = authority.view().members;
        for (member, pin) in members {
            let (Ok(member), Ok(pin)) = (WireUuid::parse(&member), KeyPin::parse(&pin)) else {
                continue;
            };
            // Only members still recorded in the session and still with access come back.
            if let (Some(access), true) =
                (access.get(&pin), session_members.get(&member) == Some(&pin))
            {
                host.restore_member(member, pin, &access.label, access.role);
            }
        }
        let share = Arc::new(ActiveShare {
            authority: Arc::clone(&authority),
            host,
            runtime: Mutex::new(None),
            advertisement: Mutex::new(None),
            general_access: Mutex::new(stored.general_access),
            join_mode: stored.join_mode,
            host_label,
            title: row.title.clone(),
            invite: Mutex::new(None),
            codes: Mutex::new(HashMap::new()),
            code: Mutex::new(None),
            commits: CommitFacts::default(),
            local: LocalCodeCell::default(),
            decided: AtomicBool::new(true),
            activities: RunActivities::default(),
        });
        let resumed = authority.transact(&self.core, false, |log, _| {
            log.connection().execute(
                "UPDATE shares SET state='active' WHERE specification_id=?1",
                [specification_id],
            )?;
            Ok::<_, WorkbenchError>(())
        });
        if let Err(error) = resumed {
            share.shut_down();
            return Err(error);
        }
        let disclosed = share.disclose(&self.core, true);
        if let Err(error) = disclosed {
            share.shut_down();
            return Err(error);
        }
        self.activate(share, specification_id)?;
        drop(transition);
        self.published_status(specification_id)
    }

    /// Starts the runtime thread and the nearby announcement of a share whose session and
    /// baseline are ready, and registers it. On failure everything started is stopped.
    fn activate(
        &self,
        share: Arc<ActiveShare>,
        specification_id: &str,
    ) -> Result<(), WorkbenchError> {
        let runtime = match runtime::start(self, &share) {
            Ok(runtime) => runtime,
            Err(error) => {
                share.shut_down();
                return Err(host_error(error));
            }
        };
        *lock(&share.runtime) = Some(runtime);
        match self.watch_host_code(&share, specification_id) {
            Ok(code) => *lock(&share.code) = Some(code),
            Err(error) => {
                share.shut_down();
                return Err(error);
            }
        }
        if share.general_access() == GeneralAccess::AnyoneNearby {
            match self.advertise(&share) {
                Ok(handle) => *lock(&share.advertisement) = Some(handle),
                Err(error) => {
                    share.shut_down();
                    return Err(error);
                }
            }
        }
        let version = share.host.presence_version();
        lock(&self.core.shares.active).insert(specification_id.to_owned(), Arc::clone(&share));
        // After the insert, so a run published meanwhile is either seen here or applied after.
        if let Err(error) = share.seed_activity(&self.core) {
            crate::diagnostics_log::warning(
                "share",
                format_args!("The agent activity could not be read: {error}"),
            );
        }
        let version = version.max(share.host.presence_version());
        // The session's presence is readable from now on.
        self.core.changes().publish(ChangeKind::PresenceChanged {
            specification_id: specification_id.to_owned(),
            version,
        });
        Ok(())
    }

    /// The repository identity Genesis shares (D16): `None` outside Git, before the first commit,
    /// or when Git cannot be used (logged; the share then carries no code context).
    fn share_repository_identity(
        &self,
        specification_id: &str,
    ) -> Result<Option<String>, WorkbenchError> {
        let (folder, _) =
            code_context::specification_code_folder(&self.core.catalog(), specification_id)?;
        match crate::repository::repository_identity(
            self.core.directory(),
            &folder,
            &Cancellation::new(),
        ) {
            Ok(found) => Ok(found.map(|(_, identity)| identity)),
            Err(error) => {
                crate::diagnostics_log::warning(
                    "share",
                    format_args!("The repository identity could not be read: {error}"),
                );
                Ok(None)
            }
        }
    }

    /// Starts the thread that keeps the host's code context in the share's presence (D16) and
    /// counts each present guest's HEAD against it in the host's repository, and reads the
    /// host's checkouts of the repository ([`LocalCode`]), announcing `ShareChanged` when a
    /// distance is newly counted or those checkouts changed. A read that fails is reported as no
    /// code context and logged once per distinct failure; a count that fails is logged the same
    /// way.
    fn watch_host_code(
        &self,
        share: &Arc<ActiveShare>,
        specification_id: &str,
    ) -> Result<CodeWatch, WorkbenchError> {
        let core = Arc::downgrade(&self.core);
        let weak = Arc::downgrade(share);
        let specification_id = specification_id.to_owned();
        let mut failure = FailureLog::new("share", "The code context could not be read");
        let mut local_failure = FailureLog::new("share", "The checkouts could not be read");
        let mut count_failure = FailureLog::new("share", "The commits could not be compared");
        CodeWatch::start(move |cancellation| {
            let (Some(core), Some(share)) = (core.upgrade(), weak.upgrade()) else {
                return;
            };
            let read = code_context::local_checkout_state(&core, &specification_id, cancellation);
            let checkout = match failure.check(read, cancellation) {
                Some(state) => state,
                None if cancellation.is_cancelled() => return,
                None => None,
            };
            let state = checkout.as_ref().map(RepositoryState::from);
            share.host.set_presence_repository(state.clone());
            let read = code_context::host_local_code(
                &core,
                &specification_id,
                checkout.as_ref(),
                cancellation,
            );
            match local_failure.check(read, cancellation) {
                Some(local) => {
                    if share.local.set(local) {
                        code_context::announce_code_changed(&core, &specification_id);
                    }
                }
                None if cancellation.is_cancelled() => return,
                None => {}
            }
            let presence = share.host.presence();
            let counted =
                code_context::specification_code_folder(&core.catalog(), &specification_id)
                    .and_then(|(folder, _)| {
                        share.commits.count(
                            core.directory(),
                            Some(&folder),
                            state.as_ref(),
                            presence.iter().map(|entry| entry.repository.as_ref()),
                            cancellation,
                        )
                    });
            if count_failure.check(counted, cancellation) == Some(true) {
                code_context::announce_code_changed(&core, &specification_id);
            }
        })
    }

    /// The present people of an active share with their code context, host first (D16), and the
    /// host's checkouts as the code watch last read them; `None` when this device does not host
    /// the specification now. A HEAD whose distance from the host's is not counted yet wakes the
    /// code watch, which counts it and announces `ShareChanged`.
    pub(crate) fn host_code_context(
        &self,
        specification_id: &str,
    ) -> Result<Option<(Vec<PresentPerson>, LocalCode)>, WorkbenchError> {
        let Some(share) = self.core.shares.live(specification_id) else {
            return Ok(None);
        };
        let members = share.host.members();
        let mut people: Vec<PresentPerson> = share
            .host
            .presence()
            .into_iter()
            .map(|entry| {
                let (label, pin) = match entry.member {
                    None => (share.host_label.clone(), None),
                    Some(member) => members
                        .iter()
                        .find(|summary| summary.member == member)
                        .map(|summary| (summary.label.clone(), Some(summary.pin)))
                        .unwrap_or_default(),
                };
                PresentPerson {
                    label,
                    pin,
                    is_self: entry.member.is_none(),
                    is_host: entry.member.is_none(),
                    repository: entry.repository,
                    distance: None,
                    head_facts: None,
                }
            })
            .collect();
        if share.commits.attach(&mut people) {
            share.refresh_code();
        }
        Ok(Some((people, share.local.get())))
    }

    /// The presence of the share of `specification_id` while this device hosts it now, from
    /// memory; the host's entry is this device's person ([`Workbench::presence_status`]).
    pub(crate) fn host_presence(&self, specification_id: &str) -> Option<PresenceStatus> {
        let share = self.core.shares.live(specification_id)?;
        let (version, entries) = share.host.presence_snapshot();
        Some(PresenceStatus {
            version,
            people: entries
                .into_iter()
                .map(|(pin, entry)| PresencePerson {
                    pin,
                    is_self: entry.member.is_none(),
                    is_host: entry.member.is_none(),
                    open_file: entry.file,
                    repository: entry.repository.map(Into::into),
                    activity: entry.activity.map(Into::into),
                    typing: entry.typing.map(Into::into),
                })
                .collect(),
        })
    }

    /// The number of pending join requests of each specification this device hosts now, for
    /// specifications with at least one, from the sessions in memory (REQ-111.8). Requests
    /// change with `ShareChanged`.
    pub fn pending_join_counts(&self) -> Vec<PendingJoinCount> {
        let active: Vec<(String, Arc<ActiveShare>)> = lock(&self.core.shares.active)
            .iter()
            .map(|(specification_id, share)| (specification_id.clone(), Arc::clone(share)))
            .collect();
        let mut counts: Vec<PendingJoinCount> = active
            .into_iter()
            .filter(|(_, share)| share.is_live())
            .filter_map(|(specification_id, share)| {
                // At most `MAX_PENDING_REQUESTS` (5) are pending, so the count fits.
                let pending = share.host.pending().len() as u32;
                (pending > 0).then_some(PendingJoinCount {
                    specification_id,
                    pending,
                })
            })
            .collect();
        counts.sort_by(|a, b| a.specification_id.cmp(&b.specification_id));
        counts
    }

    #[allow(clippy::too_many_arguments)]
    fn start_host(
        &self,
        device: &Device,
        authority: &Arc<ShareAuthority>,
        session: WireUuid,
        epoch: WireUuid,
        mode: JoinMode,
        host_name: DisplayName,
        interfaces: Vec<IpAddr>,
        (enrollment_port, data_port): (u16, u16),
    ) -> Result<HostSession, WorkbenchError> {
        let host = HostSession::start(
            self,
            &device.identity,
            Arc::clone(&device.known_people),
            authority.clone(),
            HostConfig {
                session,
                epoch,
                mode,
                host_name,
                interfaces,
                enrollment_port,
                data_port,
                timings: HostTimings::default(),
            },
        )
        .map_err(host_error)?;
        authority.set_notifier(host.commit_notifier());
        Ok(host)
    }

    fn advertise(&self, share: &ActiveShare) -> Result<AdvertisingHandle, WorkbenchError> {
        let invalid = |_| WorkbenchError::InvalidInput("The share cannot be announced.".into());
        let port = share
            .host
            .enrollment_addresses()
            .first()
            .and_then(|address| NonZeroU16::new(address.port()))
            .ok_or_else(|| WorkbenchError::Unavailable("The share has no listener.".into()))?;
        Advertisement::new(
            SessionLabel::sanitize(&share.title).map_err(invalid)?,
            share.authority.session,
            DisplayIdentity::sanitize(&share.host_label).map_err(invalid)?,
            match share.join_mode {
                JoinMode::Secured => JoinModeHint::Secured,
                JoinMode::Open => JoinModeHint::Open,
            },
            port,
        )
        .start(self, &InterfacePolicy::automatic())
        .map_err(|error| WorkbenchError::Unavailable(error.to_string()))
    }

    /// The share of a specification, or `None` if it was never shared.
    pub fn share_status(
        &self,
        specification_id: &str,
    ) -> Result<Option<ShareStatus>, WorkbenchError> {
        let reads = self.core.reads()?;
        let Some(stored) = StoredShare::load(&reads, specification_id)? else {
            return Ok(None);
        };
        let access: Vec<(KeyPin, Access)> = {
            let mut entries: Vec<_> = load_access(&reads, specification_id)?.into_iter().collect();
            entries.sort_by(|a, b| a.1.label.cmp(&b.1.label).then(a.0.cmp(&b.0)));
            entries
        };
        let live = self.core.shares.live(specification_id);
        let state = match (&live, stored.ended()) {
            (_, true) => ShareState::Ended,
            (Some(_), false) => ShareState::Active,
            (None, false) => ShareState::Paused,
        };
        let mut status = ShareStatus {
            specification_id: specification_id.to_owned(),
            state,
            session: stored.session.to_string(),
            general_access: stored.general_access,
            auto_apply: stored.auto_apply,
            join_mode: stored.join_mode,
            people: access
                .into_iter()
                .map(|(pin, access)| SharePerson {
                    pin,
                    label: access.label,
                    role: access.role,
                    connected: false,
                })
                .collect(),
            pending: Vec::new(),
            invite_link: None,
        };
        let Some(share) = live.filter(|_| state == ShareState::Active) else {
            return Ok(Some(status));
        };
        let members = share.host.members();
        for person in &mut status.people {
            if let Some(member) = members.iter().find(|member| member.pin == person.pin) {
                person.connected = member.connected;
            }
        }
        let codes = lock(&share.codes).clone();
        for pending in share.host.listed() {
            let name_conflict: Option<String> = reads
                .query_row(
                    "SELECT label FROM people WHERE is_self=0 AND pin<>?1 AND lower(label)=lower(?2)
                     LIMIT 1",
                    params![pending.pin.to_string(), pending.label],
                    |row| row.get(0),
                )
                .optional()?;
            status.pending.push(ShareRequest {
                request: pending.id.number(),
                fingerprint: pending.pin.fingerprint(),
                pin: pending.pin,
                label: pending.label,
                invited: pending.arrival == Arrival::Invitation,
                needs_code: pending.needs_code,
                comparison_code: codes.get(&pending.id).cloned(),
                name_conflict,
                arrived_at_ms: pending.arrived_at_ms,
                expired: pending.expired,
            });
        }
        status.invite_link = lock(&share.invite).clone();
        Ok(Some(status))
    }

    /// Changes General access and Apply agent edits automatically (`None` keeps a choice). An
    /// active share starts or withdraws its nearby announcement at once.
    pub fn set_share_options(
        &self,
        specification_id: &str,
        general_access: Option<GeneralAccess>,
        auto_apply: Option<bool>,
    ) -> Result<ShareStatus, WorkbenchError> {
        let shares = &self.core.shares;
        let transition = lock(&shares.transition);
        let stored = StoredShare::load(&*self.core.reads()?, specification_id)?
            .filter(|stored| !stored.ended())
            .ok_or_else(not_shared)?;
        let general_access = general_access.unwrap_or(stored.general_access);
        let auto_apply = auto_apply.unwrap_or(stored.auto_apply);
        let live = shares.live(specification_id);
        if let Some(share) = &live {
            if general_access == GeneralAccess::AnyoneNearby && lock(&share.advertisement).is_none()
            {
                *lock(&share.advertisement) = Some(self.advertise(share)?);
            }
            if general_access == GeneralAccess::PeopleWithAccess
                && let Some(advertisement) = lock(&share.advertisement).take()
            {
                advertisement
                    .stop()
                    .map_err(|error| WorkbenchError::Unavailable(error.to_string()))?;
            }
            *lock(&share.general_access) = general_access;
            share.authority.set_auto_apply(auto_apply);
        }
        {
            let state = self.writer()?;
            state.store.connection.execute(
                "UPDATE shares SET general_access=?2,auto_apply=?3 WHERE specification_id=?1",
                params![specification_id, general_access.stored(), auto_apply],
            )?;
        }
        drop(transition);
        self.published_status(specification_id)
    }

    /// Gives a known person `role` in this specification, changes it, or with `None` removes
    /// their access. A member of the active session receives `MemberRoleChanged`, or
    /// `MemberRevoked` (delivered for at most [`END_GRACE`]) before their connections close.
    pub fn set_share_access(
        &self,
        specification_id: &str,
        pin: &str,
        role: Option<MemberRole>,
    ) -> Result<ShareStatus, WorkbenchError> {
        let pin = KeyPin::parse(pin)
            .map_err(|_| WorkbenchError::InvalidInput("Unknown device key.".into()))?;
        let shares = &self.core.shares;
        let transition = lock(&shares.transition);
        let reads = self.core.reads()?;
        StoredShare::load(&reads, specification_id)?.ok_or_else(not_shared)?;
        let current = load_access(&reads, specification_id)?.remove(&pin);
        let label = match &current {
            Some(access) => access.label.clone(),
            None => known_label(&reads, &pin)?.ok_or_else(|| {
                WorkbenchError::NotFound("Pair with this person before giving access.".into())
            })?,
        };
        drop(reads);
        let live = shares.live(specification_id);
        let write = |connection: &Connection| -> Result<(), WorkbenchError> {
            match role {
                Some(role) => connection.execute(
                    "INSERT INTO share_access(specification_id,pin,label,role) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(specification_id,pin) DO UPDATE SET role=excluded.role",
                    params![specification_id, pin.to_string(), label, stored_role(role)],
                )?,
                None => connection.execute(
                    "DELETE FROM share_access WHERE specification_id=?1 AND pin=?2",
                    params![specification_id, pin.to_string()],
                )?,
            };
            Ok(())
        };
        match &live {
            Some(share) => {
                let publications = share.authority.block_publications();
                // Fence a removal or downgrade before the access transaction so data paths
                // cannot begin a new object transfer in the commit-to-cache interval. Grants
                // wait until the commit; exposing them earlier could disclose the baseline.
                let reduced = role.is_none()
                    || current
                        .as_ref()
                        .is_some_and(|access| role.is_some_and(|next| next < access.role));
                if reduced {
                    share.authority.set_access(
                        pin,
                        role.map(|role| Access {
                            label: label.clone(),
                            role,
                        }),
                    );
                }
                let result = share.authority.transact_then(
                    &self.core,
                    true,
                    |log, _| {
                        write(log.connection())?;
                        let recorded = log.view().member_of(&pin);
                        let (fence, graceful) = match (role, recorded) {
                            (Some(role), Some(member))
                                if current.as_ref().map(|access| access.role) != Some(role) =>
                            {
                                log.push(
                                    KnownEventKind::MemberRoleChanged,
                                    Actor::Host,
                                    &MemberRoleChangedBody {
                                        member,
                                        role: role.as_str().to_owned(),
                                    },
                                )?;
                                (None, None)
                            }
                            (None, Some(member)) => {
                                let through = log.push(
                                    KnownEventKind::MemberRevoked,
                                    Actor::Host,
                                    &MemberRevokedBody { member },
                                )?;
                                let fence = share.host.fence_delivery(&pin, through);
                                let graceful = fence
                                    .as_ref()
                                    .and_then(|fence| (fence.member() == member).then_some(member));
                                (fence, graceful)
                            }
                            (None, None) => {
                                // A known person can join before the runtime records its
                                // MemberAdmitted event. There is no matching revocation record
                                // for that live member, so close its group at commit.
                                let through = log.view().last_sequence().ok_or_else(damaged)?;
                                (share.host.fence_delivery(&pin, through), None)
                            }
                            _ => (None, None),
                        };
                        Ok::<_, WorkbenchError>((fence, graceful))
                    },
                    |(fence, graceful)| {
                        let fenced = fence.as_ref().map(|fence| fence.member());
                        if let Some(fence) = fence {
                            fence.commit();
                        }
                        if role.is_none()
                            && graceful.is_none()
                            && let Some(member) = fenced
                        {
                            share.host.revoke(member, false);
                        }
                        graceful
                    },
                );
                let (graceful, last) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        if reduced {
                            // An error after the transaction's commit can leave the requested
                            // role durable. Read the writer state before relaxing the fence;
                            // if it cannot be verified, keep this member denied in memory.
                            let durable = self
                                .writer()
                                .and_then(|state| {
                                    load_access(&state.store.connection, specification_id)
                                })
                                .ok()
                                .and_then(|mut access| access.remove(&pin));
                            if shares
                                .live(specification_id)
                                .as_ref()
                                .is_some_and(|active| Arc::ptr_eq(active, share))
                            {
                                share.authority.set_access(pin, durable.clone());
                                if durable.is_none() {
                                    for active in share
                                        .host
                                        .members()
                                        .into_iter()
                                        .filter(|active| active.pin == pin)
                                    {
                                        share.host.revoke(active.member, false);
                                    }
                                }
                            }
                        }
                        return Err(error);
                    }
                };
                if !reduced {
                    share
                        .authority
                        .set_access(pin, role.map(|role| Access { label, role }));
                }
                drop(publications);
                if role.is_none()
                    && let (Some(member), Some(last)) = (graceful, last)
                {
                    share.host.await_delivery(last, Some(member), END_GRACE);
                    share.host.revoke(member, false);
                }
            }
            None => {
                let state = self.writer()?;
                write(&state.store.connection)?;
                state.publish(ChangeKind::ShareChanged {
                    specification_id: specification_id.to_owned(),
                })?;
            }
        }
        drop(transition);
        self.published_status(specification_id)
    }

    /// Admits a first-time device with `role`: it gets access to this specification, becomes a
    /// known person of this device and a member of the session.
    pub fn admit_share_request(
        &self,
        specification_id: &str,
        request: u64,
        role: MemberRole,
    ) -> Result<ShareStatus, WorkbenchError> {
        let shares = &self.core.shares;
        // Serialize share transitions. The host also keeps the pending request locked through
        // the durable commit, so its success reply and membership cannot race ahead of storage.
        let transition = lock(&shares.transition);
        let share = shares.require_live(specification_id)?;
        let request = RequestId::from_number(request);
        let pending = share
            .host
            .pending()
            .into_iter()
            .find(|pending| pending.id == request)
            .ok_or_else(|| admit_error(AdmitError::NotPending))?;
        share.authority.transact_then(
            &self.core,
            true,
            |log, _| {
                let admission = share
                    .host
                    .prepare_admission(request, role)
                    .map_err(admit_error)?;
                log.connection().execute(
                    "INSERT INTO share_access(specification_id,pin,label,role) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(specification_id,pin) DO UPDATE SET label=excluded.label,
                        role=excluded.role",
                    params![
                        specification_id,
                        pending.pin.to_string(),
                        pending.label,
                        stored_role(role)
                    ],
                )?;
                crate::people::upsert_remote(log.connection(), &pending.pin, &pending.label)?;
                SqliteTrustStore::new(log.transaction())
                    .remember_person(pending.pin, &pending.label, role, wall_clock_ms())
                    .map_err(|error| WorkbenchError::Storage(error.to_string()))?;
                ensure_member(log, admission.member(), &pending.pin, &pending.label, role)?;
                Ok::<_, WorkbenchError>(admission)
            },
            |admission| {
                share.authority.set_access(
                    pending.pin,
                    Some(Access {
                        label: pending.label.clone(),
                        role,
                    }),
                );
                admission.commit();
            },
        )?;
        drop(transition);
        self.published_status(specification_id)
    }

    /// Declines a pending request; nothing about the device is remembered.
    pub fn decline_share_request(
        &self,
        specification_id: &str,
        request: u64,
    ) -> Result<ShareStatus, WorkbenchError> {
        let share = self.core.shares.require_live(specification_id)?;
        share
            .host
            .decline(RequestId::from_number(request))
            .map_err(admit_error)?;
        self.publish_share_changed(specification_id);
        self.published_status(specification_id)
    }

    /// The comparison code of a pending request in a Secured share, for display; taking it
    /// records that the host shows it.
    pub fn show_share_code(
        &self,
        specification_id: &str,
        request: u64,
    ) -> Result<String, WorkbenchError> {
        let share = self.core.shares.require_live(specification_id)?;
        let request = RequestId::from_number(request);
        let code = share
            .host
            .show_code(request)
            .map_err(admit_error)?
            .to_string();
        lock(&share.codes).insert(request, code.clone());
        self.publish_share_changed(specification_id);
        Ok(code)
    }

    /// Creates an invite link to the active share, valid for 10 minutes and for one device.
    pub fn create_share_invitation(
        &self,
        specification_id: &str,
    ) -> Result<String, WorkbenchError> {
        let share = self.core.shares.require_live(specification_id)?;
        let link = share
            .host
            .invite(wall_clock_ms())
            .map_err(host_error)?
            .encode();
        *lock(&share.invite) = Some(link.clone());
        self.publish_share_changed(specification_id);
        Ok(link)
    }

    /// Sets the file the host has open (`None`: none), shown to everyone in the share.
    pub fn set_host_open_file(
        &self,
        specification_id: &str,
        relative_path: Option<String>,
    ) -> Result<(), WorkbenchError> {
        let share = self.core.shares.require_live(specification_id)?;
        share.host.set_presence(relative_path);
        Ok(())
    }

    /// Stops sharing: appends `SessionEnded`, delivers it to connected members for at most
    /// [`END_GRACE`], closes every connection and records the share as ended. A paused share
    /// is ended without networking.
    pub fn stop_sharing(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        let shares = &self.core.shares;
        let transition = lock(&shares.transition);
        let live = shares.live(specification_id);
        let end = self.record_share_end(specification_id, live.as_deref());
        let changed = live.is_some() || matches!(&end, Ok(Some(_)));
        if let Some(share) = live {
            lock(&shares.active).remove(specification_id);
            if let Ok(Some(last)) = &end {
                share.host.await_delivery(*last, None, END_GRACE);
            }
            // Even if storage is unavailable or already ended, Stop closes the live host.
            share.shut_down();
        }
        drop(transition);
        if changed {
            self.publish_share_changed(specification_id);
        }
        end.map(|_| ())
    }

    /// Records the terminal event once. A repeated Stop can still have live listeners to close.
    fn record_share_end(
        &self,
        specification_id: &str,
        live: Option<&ActiveShare>,
    ) -> Result<Option<Sequence>, WorkbenchError> {
        let reads = self.core.reads()?;
        let stored = StoredShare::load(&reads, specification_id)?.ok_or_else(not_shared)?;
        if stored.ended() {
            return Ok(None);
        }
        let authority = match live {
            Some(share) => Arc::clone(&share.authority),
            None => Arc::new(ShareAuthority::new(
                &self.core,
                self.core.shares.device(self)?.identity.pin(),
                ShareScope {
                    specification_id: specification_id.to_owned(),
                    project_id: None,
                    disclosed_after_ordinal: stored.disclosed_after_ordinal,
                },
                stored.session,
                stored.epoch,
                SessionView::load(&reads, stored.session)?,
                HashMap::new(),
                stored.auto_apply,
            )),
        };
        drop(reads);
        // A peer publication holds this guard through its source operation. End the session
        // only after it finishes, then release the guard before Stop joins host workers.
        let _publications = live.map(|share| share.authority.block_publications());
        let (_, last) = authority.transact(&self.core, true, |log, _| {
            log.push_object(
                KnownEventKind::SessionEnded,
                Actor::Host,
                Default::default(),
            )?;
            log.connection().execute(
                "UPDATE shares SET state='ended' WHERE specification_id=?1",
                [specification_id],
            )?;
            Ok::<_, WorkbenchError>(())
        })?;
        Ok(last)
    }

    fn require_collaboration(&self) -> Result<(), WorkbenchError> {
        match self.collaboration_state()?.phase {
            CollaborationPhase::EnabledIdle | CollaborationPhase::Active => Ok(()),
            _ => Err(WorkbenchError::Unavailable(
                "Turn on Collaboration in Settings to share specifications.".into(),
            )),
        }
    }

    fn publish_share_changed(&self, specification_id: &str) {
        self.core.changes().publish(ChangeKind::ShareChanged {
            specification_id: specification_id.to_owned(),
        });
    }

    fn published_status(&self, specification_id: &str) -> Result<ShareStatus, WorkbenchError> {
        self.share_status(specification_id)?.ok_or_else(not_shared)
    }
}

/// The access list of a specification.
fn load_access(
    connection: &Connection,
    specification_id: &str,
) -> Result<HashMap<KeyPin, Access>, WorkbenchError> {
    let mut statement =
        connection.prepare("SELECT pin,label,role FROM share_access WHERE specification_id=?1")?;
    let rows = statement.query_map([specification_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut access = HashMap::new();
    for row in rows {
        let (pin, label, role) = row?;
        let pin = KeyPin::parse(&pin).map_err(|_| damaged())?;
        let role = role_from_stored(&role).ok_or_else(damaged)?;
        access.insert(pin, Access { label, role });
    }
    Ok(access)
}

/// The name of a paired device: its known-person label, else its recorded person's.
pub(crate) fn known_label(
    connection: &Connection,
    pin: &KeyPin,
) -> Result<Option<String>, WorkbenchError> {
    let pin = pin.to_string();
    let known: Option<String> = connection
        .query_row(
            "SELECT label FROM known_people WHERE key_pin=?1",
            [&pin],
            |row| row.get(0),
        )
        .optional()?;
    if known.is_some() {
        return Ok(known);
    }
    Ok(connection
        .query_row("SELECT label FROM people WHERE pin=?1", [&pin], |row| {
            row.get(0)
        })
        .optional()?)
}

/// The installation's known people, read in a transaction that changes nothing.
fn load_known_people(workbench: &Workbench) -> Result<KnownPeople, WorkbenchError> {
    let state = workbench.writer()?;
    let transaction = state.store.connection.unchecked_transaction()?;
    let people = SqliteTrustStore::new(&transaction)
        .people()
        .map_err(|error| WorkbenchError::Storage(error.to_string()))?;
    drop(transaction);
    Ok(people)
}

/// The address of the default route's local network: a private or link-local address of the
/// interface the operating system would use for local multicast. Sends nothing.
pub(crate) fn local_network_address() -> Result<IpAddr, WorkbenchError> {
    let unavailable =
        || WorkbenchError::Unavailable("No local network is available for sharing.".into());
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).map_err(|_| unavailable())?;
    socket
        .connect(("224.0.0.251", 5353))
        .map_err(|_| unavailable())?;
    let address = socket.local_addr().map_err(|_| unavailable())?.ip();
    match address {
        IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => Ok(address),
        _ => Err(unavailable()),
    }
}

fn host_error(error: HostError) -> WorkbenchError {
    match error {
        HostError::Capability(_) => WorkbenchError::Unavailable(
            "Turn on Collaboration in Settings to share specifications.".into(),
        ),
        error => WorkbenchError::Unavailable(error.to_string()),
    }
}

fn admit_error(error: AdmitError) -> WorkbenchError {
    match error {
        AdmitError::Ended => WorkbenchError::Unavailable(error.to_string()),
        error => WorkbenchError::Conflict(error.to_string()),
    }
}

fn not_shared() -> WorkbenchError {
    WorkbenchError::NotFound("This specification is not shared.".into())
}

fn damaged() -> WorkbenchError {
    WorkbenchError::RecoveryRequired("A shared specification's record is damaged.".into())
}

#[cfg(test)]
mod tests;
