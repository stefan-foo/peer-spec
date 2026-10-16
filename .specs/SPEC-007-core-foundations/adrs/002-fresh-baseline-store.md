# ADR-002 — Fresh baseline store without migration

Status: **Accepted, 2026-10-05.** Proposed 2026-10-04. The user decided that the new core does not need to be backward compatible with existing local databases. Accepted and implemented as the schema 11 baseline (approved 2026-10-05); schema changes since then are transactional upgrades again.

## Context

SPEC-004 originally planned a transactional schema 8 → 9 migration with a pre-upgrade backup and an object-store move into sharded folders during the migration. The independent review found that design unsound in three ways:

- The object move is filesystem work outside the SQLite transaction, with no layout marker and no lookup for a half-moved store (REV-11).
- The native app would be stranded between the two apps' upgrades (REV-15).
- Deleting the backup at the next start is too short a retention window (REV-25).

At `8f4b50b` the core refused older development schemas (`storage.rs:63-73`). Peer Spec has no pilot customers yet. AGENTS.md requires a transactional upgrade for schema changes.

**Update, 2026-10-05.** Upstream commits `ec906b1`–`a8f2823` changed that: the core now upgrades schemas 7, 8 and 9 to schema 10 in one transaction, and schema 10 stores editing queues, worker contexts and integration receipts. Schema numbers 9 and 10 are therefore in use. This ADR keeps its decision, with the baseline renumbered 11, until the user confirms F2 again (SPEC-007 Q2).

## Decision

- The SPEC-007 core creates a **baseline store**: schema 11 (the next number no build has written; it includes the schema 10 editing tables) and object layout 1 (`objects/LAYOUT`), created fresh. There is no migration code, no upgrade transaction and no pre-upgrade backup.
- A store from before the baseline is refused unmodified. **Start fresh**, after confirmation, renames the directory, without replacing anything, to a dated archive name beside it and creates a new baseline store. The app never opens, changes or deletes the archive.
- A store from a newer version is refused unmodified without deletion advice.
- Objects are sharded and digests use the explicit v2 encoding from the start, so there is no dual-layout lookup and no v1 digest path.
- This is a one-time exception to the AGENTS.md schema rule. Once the baseline reaches pilot users, later schema changes need a transactional upgrade again unless the user decides otherwise.

## Alternatives

- **Migrate schema 8 with a journaled object move and a layout marker:** this is correct but adds a resumable move, dual-layout lookup and backup retention for data the user does not need.
- **Delete older state automatically:** this is simpler but destroys user data without an explicit action, which the engineering rules forbid.

## Consequences

Users lose access to existing discussions, runs, proposal history, editing queues and worker contexts in the new app. Their specification files are unaffected. Old state remains on disk as an archive. Shipped native builds that meet the baseline store refuse it: builds before `ec906b1` advise deleting the data directory, and later upstream builds ask for a compatible build. Release notes must tell users not to run older builds after updating. The transactional 7/8/9 → 10 upgrade code is not carried into the baseline core. AGENTS.md gains a short note about this exception when the change is implemented.
