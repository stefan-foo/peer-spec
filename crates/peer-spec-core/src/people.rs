//! The people who author discussion messages (SPEC-009 revision 2026-10-10, "Authorship").
//!
//! A message's person is its human author, or for an agent message the person whose agent wrote
//! it (D13). The actor kind (`local-human` or `<provider>:<model>`, [`crate::conversations::Actor`])
//! stays separate: it says *what* wrote a message, the person says *who*.
//!
//! This is a top-level module rather than part of `conversations` because a person is the
//! device-independent identity that discussions, shared-specification membership (the host's
//! share domain and the guest's replica both map a member's key pin to a person) and later the
//! attribution of applied agent edits name. It depends only on the store and on the key pin type
//! of `collaboration::identity`; `conversations` and `collaboration` depend on it.
//!
//! The `people` table holds exactly one `self` row, the person using this device, and one row per
//! remote person, keyed by the device key pin. The `self` row stores no name: the core has no
//! user or device name of its own, so its `label` is the empty string (a store check enforces
//! "empty exactly for `self`"), interfaces present it as "You", and a shared specification carries
//! the host's chosen display identity on the wire. A remote person's label is the name their
//! device presented at admission and is updated when they are admitted again.
use crate::WorkbenchError;
use crate::collaboration::identity::KeyPin;
use rusqlite::{Connection, OptionalExtension, params};

/// The stored identity of the person using this device.
pub(crate) const SELF_PERSON_ID: &str = "self";
/// Longest remote label in bytes, the bound `known_people.label` also keeps.
const LABEL_MAX_BYTES: usize = 128;

/// Schema 19 → 20 (SPEC-009 revision 2026-10-10, item 4–5): the `people` table with its `self`
/// row, the author person of every message and message version (existing rows become `self`'s,
/// which they are: every earlier message was written on this device by its user or their agent),
/// and the replication state of messages (existing rows are `committed`).
///
/// SQLite refuses to add a column with a `REFERENCES` clause and a non-NULL default while foreign
/// keys are on, so this step is registered as one that needs them off; the store's upgrade then
/// checks every reference and the database's integrity before it commits.
pub(crate) fn upgrade_to_20(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE people (
            id TEXT PRIMARY KEY,
            pin TEXT UNIQUE CHECK(pin IS NULL OR (length(pin)=64 AND pin NOT GLOB '*[^0-9a-f]*')),
            label TEXT NOT NULL,
            is_self INTEGER NOT NULL CHECK(is_self IN (0,1)),
            CHECK((is_self=1) = (id='self')),
            CHECK((is_self=1) = (pin IS NULL)),
            CHECK(CASE is_self WHEN 1 THEN label=''
                  ELSE length(trim(label))>0 AND length(CAST(label AS BLOB))<=128 END)
         );
         INSERT INTO people(id,pin,label,is_self) VALUES('self',NULL,'',1);
         ALTER TABLE messages ADD COLUMN person_id TEXT NOT NULL DEFAULT 'self' REFERENCES people(id);
         ALTER TABLE message_versions ADD COLUMN person_id TEXT NOT NULL DEFAULT 'self' REFERENCES people(id);
         ALTER TABLE messages ADD COLUMN sync TEXT NOT NULL DEFAULT 'committed'
             CHECK(sync IN ('committed','pending','rejected'));",
    )?;
    Ok(())
}

/// The stored identity of one person (`people.id`): `self`, or a generated UUID for a remote
/// person. Obtained only from the store, so a value names an existing row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PersonId(String);

impl PersonId {
    /// The person using this device.
    pub(crate) fn own() -> Self {
        Self(SELF_PERSON_ID.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is the person using this device.
    pub fn is_self(&self) -> bool {
        self.0 == SELF_PERSON_ID
    }
}

/// A stored `person_id` names a `people` row (foreign key).
impl rusqlite::types::FromSql for PersonId {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        value.as_str().map(|id| Self(id.to_owned()))
    }
}

/// A message's person as interfaces show it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PersonRef {
    pub id: String,
    /// The remote person's name. Empty exactly when `is_self`: the device's own person has no
    /// stored name and is presented as "You".
    pub label: String,
    pub is_self: bool,
    /// The remote person's device key pin (lowercase hex), the identity that is the same on
    /// every device (REQ-113.2 colours a person by it). `None` exactly when `is_self`: this
    /// device's own pin is `Workbench::own_key_pin`.
    pub pin: Option<String>,
}

impl PersonRef {
    /// The stored identity of this person, which the store produced.
    pub(crate) fn person_id(&self) -> PersonId {
        PersonId(self.id.clone())
    }
}

/// The person using this device.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "read by the share domain (SPEC-009 WP-B)")
)]
pub(crate) fn self_person(connection: &Connection) -> Result<PersonRef, WorkbenchError> {
    person(connection, &PersonId::own())
}

/// Records a remote person by device key pin, or updates the label of the one already recorded
/// (a person admitted again may present a new name). Returns the person's stable identity. The
/// label must be non-blank and at most 128 bytes.
pub(crate) fn upsert_remote(
    connection: &Connection,
    pin: &KeyPin,
    label: &str,
) -> Result<PersonId, WorkbenchError> {
    if label.trim().is_empty() || label.len() > LABEL_MAX_BYTES {
        return Err(WorkbenchError::InvalidInput(
            "A person's name must be non-blank and at most 128 bytes.".into(),
        ));
    }
    let pin = pin.to_string();
    if let Some(id) = by_pin_text(connection, &pin)? {
        connection.execute(
            "UPDATE people SET label=?2 WHERE id=?1 AND label<>?2",
            params![id.0, label],
        )?;
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO people(id,pin,label,is_self) VALUES(?1,?2,?3,0)",
        params![id, pin, label],
    )?;
    Ok(PersonId(id))
}

/// The remote person recorded for a device key pin, if any.
pub(crate) fn by_pin(
    connection: &Connection,
    pin: &KeyPin,
) -> Result<Option<PersonId>, WorkbenchError> {
    by_pin_text(connection, &pin.to_string())
}

fn by_pin_text(connection: &Connection, pin: &str) -> Result<Option<PersonId>, WorkbenchError> {
    Ok(connection
        .query_row("SELECT id FROM people WHERE pin=?1", [pin], |row| {
            row.get(0)
        })
        .optional()?
        .map(PersonId))
}

/// The recorded person `id`; an unknown identity is refused with `NotFound`.
pub(crate) fn person(connection: &Connection, id: &PersonId) -> Result<PersonRef, WorkbenchError> {
    connection
        .query_row(
            "SELECT id,label,is_self,pin FROM people WHERE id=?1",
            [&id.0],
            |row| person_ref(row, 0),
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("The person is not recorded.".into()))
}

/// The recorded person with an identity an interface holds (`PersonRef::id`); an unknown
/// identity is refused with `NotFound`.
pub(crate) fn person_by_id(connection: &Connection, id: &str) -> Result<PersonRef, WorkbenchError> {
    person(connection, &PersonId(id.to_owned()))
}

/// Maps the columns `id, label, is_self, pin` of `people` starting at `first`.
pub(crate) fn person_ref(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<PersonRef> {
    Ok(PersonRef {
        id: row.get(first)?,
        label: row.get(first + 1)?,
        is_self: row.get(first + 2)?,
        pin: row.get(first + 3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn remote_people_are_keyed_by_pin_and_relabelled_on_readmission() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let state = app.writer().unwrap();
        let connection = &state.store.connection;
        let own = self_person(connection).unwrap();
        assert_eq!(
            own,
            PersonRef {
                id: "self".into(),
                label: String::new(),
                is_self: true,
                pin: None,
            }
        );
        let pin = KeyPin::from([7; 32]);
        assert_eq!(by_pin(connection, &pin).unwrap(), None);
        let first = upsert_remote(connection, &pin, "Ana").unwrap();
        assert!(!first.is_self());
        let again = upsert_remote(connection, &pin, "Ana M.").unwrap();
        assert_eq!(first, again);
        assert_eq!(by_pin(connection, &pin).unwrap(), Some(first.clone()));
        assert_eq!(person(connection, &first).unwrap().label, "Ana M.");
        assert_eq!(
            person(connection, &first).unwrap().pin,
            Some(pin.to_string())
        );
        assert!(matches!(
            upsert_remote(connection, &KeyPin::from([8; 32]), "  "),
            Err(WorkbenchError::InvalidInput(_))
        ));
        // The store refuses a second self row and a named self.
        assert!(
            connection
                .execute("INSERT INTO people VALUES('other',NULL,'',1)", [])
                .is_err()
        );
        assert!(
            connection
                .execute("UPDATE people SET label='Me' WHERE id='self'", [])
                .is_err()
        );
    }
}
