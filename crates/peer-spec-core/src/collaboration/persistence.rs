//! Installation-local collaboration preference and transaction-scoped trust persistence.
//! No network or credential-store access occurs here. The caller owns admission/revocation
//! transactions and must verify the D9 authority restore fence before using remembered people.
use super::identity::IdentityNamespace;
use super::identity::KeyPin;
use super::lifecycle::CollaborationFailure;
use super::protocol::scalar::WireUuid;
use super::trust::{
    KnownHosts, KnownHostsStore, KnownPeople, KnownPeopleStore, MemberRole, TrustStoreError,
};
use crate::WorkbenchError;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

/// Schema 16 → 17. Called only within the store's upgrade transaction; existing rows stay intact.
pub(crate) fn upgrade_to_17(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE collaboration_capability (
            id INTEGER PRIMARY KEY CHECK(id=1),
            enabled INTEGER NOT NULL CHECK(typeof(enabled)='integer' AND enabled IN(0,1)),
            generation INTEGER NOT NULL CHECK(typeof(generation)='integer' AND generation>=0 AND generation<9007199254740992),
            installation_uuid TEXT NOT NULL CHECK(length(installation_uuid)=36));
         CREATE TABLE known_people (
            key_pin TEXT NOT NULL PRIMARY KEY CHECK(length(key_pin)=64 AND key_pin NOT GLOB '*[^0-9a-f]*'),
            label TEXT NOT NULL CHECK(length(CAST(label AS BLOB)) BETWEEN 1 AND 128 AND length(trim(label))>0),
            first_admitted_ms INTEGER NOT NULL CHECK(typeof(first_admitted_ms)='integer' AND first_admitted_ms>=0),
            last_admitted_ms INTEGER NOT NULL CHECK(typeof(last_admitted_ms)='integer' AND last_admitted_ms>=first_admitted_ms),
            last_role TEXT NOT NULL CHECK(last_role IN('Viewer','Contributor')));
         CREATE TABLE known_hosts (
            key_pin TEXT NOT NULL PRIMARY KEY CHECK(length(key_pin)=64 AND key_pin NOT GLOB '*[^0-9a-f]*'),
            label TEXT NOT NULL CHECK(length(CAST(label AS BLOB)) BETWEEN 1 AND 128 AND length(trim(label))>0),
            last_session_id TEXT NOT NULL CHECK(length(last_session_id)=36));
         CREATE TRIGGER known_people_bound BEFORE INSERT ON known_people
            WHEN NOT EXISTS(SELECT 1 FROM known_people WHERE key_pin=NEW.key_pin)
            AND (SELECT count(*) FROM known_people)>=1000
            BEGIN SELECT RAISE(ABORT,'known_people full'); END;
         CREATE TRIGGER known_hosts_bound BEFORE INSERT ON known_hosts
            WHEN NOT EXISTS(SELECT 1 FROM known_hosts WHERE key_pin=NEW.key_pin)
            AND (SELECT count(*) FROM known_hosts)>=1000
            BEGIN SELECT RAISE(ABORT,'known_hosts full'); END;",
    )?;
    connection.execute(
        "INSERT INTO collaboration_capability VALUES(1,0,0,?1)",
        [uuid::Uuid::new_v4().to_string()],
    )?;
    Ok(())
}

/// Schema 18 → 19 (revision 2026-10-10, D11): `known_people.last_role` takes Viewer, Commenter
/// and Editor; a remembered Contributor becomes an Editor. Rebuilds `known_people` with its bound
/// trigger inside the store's upgrade transaction; every row is kept.
pub(crate) fn upgrade_to_19(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE known_people_19 (
            key_pin TEXT NOT NULL PRIMARY KEY CHECK(length(key_pin)=64 AND key_pin NOT GLOB '*[^0-9a-f]*'),
            label TEXT NOT NULL CHECK(length(CAST(label AS BLOB)) BETWEEN 1 AND 128 AND length(trim(label))>0),
            first_admitted_ms INTEGER NOT NULL CHECK(typeof(first_admitted_ms)='integer' AND first_admitted_ms>=0),
            last_admitted_ms INTEGER NOT NULL CHECK(typeof(last_admitted_ms)='integer' AND last_admitted_ms>=first_admitted_ms),
            last_role TEXT NOT NULL CHECK(last_role IN('Viewer','Commenter','Editor')));
         INSERT INTO known_people_19
            SELECT key_pin,label,first_admitted_ms,last_admitted_ms,
                   CASE last_role WHEN 'Contributor' THEN 'Editor' ELSE last_role END
            FROM known_people;
         DROP TABLE known_people;
         ALTER TABLE known_people_19 RENAME TO known_people;
         CREATE TRIGGER known_people_bound BEFORE INSERT ON known_people
            WHEN NOT EXISTS(SELECT 1 FROM known_people WHERE key_pin=NEW.key_pin)
            AND (SELECT count(*) FROM known_people)>=1000
            BEGIN SELECT RAISE(ABORT,'known_people full'); END;",
    )?;
    Ok(())
}

/// The stored name of a role (`known_people.last_role`, `share_access.role`).
pub(super) fn stored_role(role: MemberRole) -> &'static str {
    match role {
        MemberRole::Viewer => "Viewer",
        MemberRole::Commenter => "Commenter",
        MemberRole::Editor => "Editor",
    }
}

/// The role with the stored name `name` ([`stored_role`]).
pub(super) fn role_from_stored(name: &str) -> Option<MemberRole> {
    match name {
        "Viewer" => Some(MemberRole::Viewer),
        "Commenter" => Some(MemberRole::Commenter),
        "Editor" => Some(MemberRole::Editor),
        _ => None,
    }
}

/// Checked persisted choice. Missing/corrupt records never become a default preference.
pub(crate) struct StoredCapability {
    pub enabled: bool,
    pub generation: u64,
    pub namespace: IdentityNamespace,
}

pub(crate) fn read_capability(
    connection: &Connection,
) -> Result<StoredCapability, CollaborationFailure> {
    let row = connection
        .query_row(
            "SELECT enabled,generation,installation_uuid FROM collaboration_capability WHERE id=1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|_| CollaborationFailure::InvalidStoredState)?
        .ok_or(CollaborationFailure::MissingStoredState)?;
    let installation =
        WireUuid::parse(&row.2).map_err(|_| CollaborationFailure::InvalidStoredState)?;
    if !matches!(row.0, 0 | 1) || !(0..9_007_199_254_740_992).contains(&row.1) {
        return Err(CollaborationFailure::InvalidStoredState);
    }
    Ok(StoredCapability {
        enabled: row.0 == 1,
        generation: row.1 as u64,
        namespace: IdentityNamespace::for_installation(installation),
    })
}

pub(crate) fn write_capability(
    connection: &Connection,
    enabled: bool,
) -> Result<u64, CollaborationFailure> {
    let tx = connection
        .unchecked_transaction()
        .map_err(|_| CollaborationFailure::PreferenceWrite)?;
    let stored = read_capability(&tx)?;
    let generation = stored
        .generation
        .checked_add(1)
        .filter(|v| *v < 9_007_199_254_740_992)
        .ok_or(CollaborationFailure::GenerationExhausted)?;
    tx.execute(
        "UPDATE collaboration_capability SET enabled=?1,generation=?2 WHERE id=1",
        params![enabled, generation as i64],
    )
    .map_err(|_| CollaborationFailure::PreferenceWrite)?;
    tx.commit()
        .map_err(|_| CollaborationFailure::PreferenceWrite)?;
    Ok(generation)
}

/// SQLite trust adapter borrowing the caller's Admit/Forget/revocation transaction. It cannot
/// commit or open a transaction on its own. P2 must include the security change and fence digest
/// in this same transaction; a snapshot alone grants no authority continuity.
pub struct SqliteTrustStore<'a> {
    transaction: &'a Transaction<'a>,
}

impl<'a> SqliteTrustStore<'a> {
    /// Borrows the owning security transaction; this adapter cannot commit independently.
    pub fn new(transaction: &'a Transaction<'a>) -> Self {
        Self { transaction }
    }
}

impl KnownPeopleStore for SqliteTrustStore<'_> {
    fn people(&self) -> Result<KnownPeople, TrustStoreError> {
        let mut statement = self.transaction.prepare("SELECT key_pin,label,first_admitted_ms,last_admitted_ms,last_role FROM known_people ORDER BY key_pin")?;
        let rows = statement.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut people = KnownPeople::new();
        for row in rows {
            let (pin, label, first, last, role) = row?;
            let first = u64::try_from(first).map_err(|_| TrustStoreError::InvalidStoredState)?;
            let last = u64::try_from(last).map_err(|_| TrustStoreError::InvalidStoredState)?;
            let pin = KeyPin::parse(&pin).map_err(|_| TrustStoreError::InvalidStoredState)?;
            let role = role_from_stored(&role).ok_or(TrustStoreError::InvalidStoredState)?;
            if last < first {
                return Err(TrustStoreError::InvalidStoredState);
            }
            people.remember(pin, &label, role, first)?;
            people.remember(pin, &label, role, last)?;
        }
        Ok(people)
    }
    fn remember_person(
        &self,
        pin: KeyPin,
        label: &str,
        role: MemberRole,
        now_ms: u64,
    ) -> Result<(), TrustStoreError> {
        super::trust::check_label(label)?;
        let mut people = self.people()?;
        if people
            .get(&pin)
            .is_some_and(|p| now_ms < p.last_admitted_ms)
            || now_ms > i64::MAX as u64
        {
            return Err(TrustStoreError::InvalidAdmissionTime);
        }
        people.remember(pin, label, role, now_ms)?;
        self.transaction.execute("INSERT INTO known_people VALUES(?1,?2,?3,?3,?4)
            ON CONFLICT(key_pin) DO UPDATE SET label=excluded.label,last_admitted_ms=excluded.last_admitted_ms,last_role=excluded.last_role",
            params![pin.to_string(),label,now_ms as i64,stored_role(role)])?;
        Ok(())
    }
    fn forget_person(&self, pin: &KeyPin) -> Result<bool, TrustStoreError> {
        Ok(self.transaction.execute(
            "DELETE FROM known_people WHERE key_pin=?1",
            [pin.to_string()],
        )? > 0)
    }
}

impl KnownHostsStore for SqliteTrustStore<'_> {
    fn hosts(&self) -> Result<KnownHosts, TrustStoreError> {
        let mut statement = self
            .transaction
            .prepare("SELECT key_pin,label,last_session_id FROM known_hosts ORDER BY key_pin")?;
        let rows = statement.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut hosts = KnownHosts::new();
        for row in rows {
            let (pin, label, session) = row?;
            hosts.remember(
                KeyPin::parse(&pin).map_err(|_| TrustStoreError::InvalidStoredState)?,
                &label,
                WireUuid::parse(&session).map_err(|_| TrustStoreError::InvalidStoredState)?,
            )?;
        }
        Ok(hosts)
    }
    fn remember_host(
        &self,
        pin: KeyPin,
        label: &str,
        session: WireUuid,
    ) -> Result<(), TrustStoreError> {
        let mut hosts = self.hosts()?;
        hosts.remember(pin, label, session)?;
        self.transaction.execute("INSERT INTO known_hosts VALUES(?1,?2,?3)
            ON CONFLICT(key_pin) DO UPDATE SET label=excluded.label,last_session_id=excluded.last_session_id", params![pin.to_string(),label,session.to_string()])?;
        Ok(())
    }
    fn forget_host(&self, pin: &KeyPin) -> Result<bool, TrustStoreError> {
        Ok(self.transaction.execute(
            "DELETE FROM known_hosts WHERE key_pin=?1",
            [pin.to_string()],
        )? > 0)
    }
}

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod tests;
