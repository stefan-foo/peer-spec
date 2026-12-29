//! Interfaces select error presentation by code (REQ-047.4); codes must never change.
use peer_spec_core::{
    GitFailureKind, OwnChangeRefusal, StoreRefusal, TurnFailureKind, WorkbenchError,
};

#[test]
fn every_error_variant_has_its_stable_code() {
    let text = || String::from("detail");
    let cases = [
        (WorkbenchError::InvalidInput(text()), "invalid_input"),
        (WorkbenchError::Unavailable(text()), "unavailable"),
        (WorkbenchError::Conflict(text()), "conflict"),
        (WorkbenchError::Limit(text()), "limit"),
        (WorkbenchError::Storage(text()), "storage"),
        (WorkbenchError::Io(text()), "io"),
        (WorkbenchError::InvalidEncoding(text()), "invalid_encoding"),
        (
            WorkbenchError::RecoveryRequired(text()),
            "recovery_required",
        ),
        (WorkbenchError::NotFound(text()), "not_found"),
        (
            WorkbenchError::StoreRefused(StoreRefusal::NeedsFreshStart { path: text() }),
            "store_refused",
        ),
        (WorkbenchError::NotAdmitted(text()), "not_admitted"),
        (WorkbenchError::AutomaticRuns(vec![text()]), "unavailable"),
        (WorkbenchError::Cancelled(text()), "cancelled"),
        (WorkbenchError::OutcomeUnknown(text()), "outcome_unknown"),
        (
            WorkbenchError::ModeChangePending(text()),
            "mode_change_pending",
        ),
        (WorkbenchError::AgentCapacity(text()), "agent_capacity"),
        (WorkbenchError::Closed(text()), "closed"),
        (
            WorkbenchError::ProjectNotTrusted(text()),
            "project_not_trusted",
        ),
        (
            WorkbenchError::ProviderSetupRequired(text()),
            "provider_setup_required",
        ),
        (
            WorkbenchError::SharedDiscussionRequired(text()),
            "shared_discussion_required",
        ),
        (WorkbenchError::ContextRefused(text()), "context_refused"),
        (
            WorkbenchError::MixedSpecifications(text()),
            "mixed_specifications",
        ),
        (
            WorkbenchError::TurnFailed {
                kind: TurnFailureKind::ProviderSetup,
                detail: text(),
            },
            "turn_provider_setup",
        ),
        (
            WorkbenchError::TurnFailed {
                kind: TurnFailureKind::Transient,
                detail: text(),
            },
            "turn_transient",
        ),
        (
            WorkbenchError::TurnFailed {
                kind: TurnFailureKind::NoOutput,
                detail: text(),
            },
            "turn_no_output",
        ),
    ];
    for (error, code) in cases {
        assert_eq!(error.code(), code, "{error:?}");
    }
    let git = [
        (GitFailureKind::Network, "git_network"),
        (GitFailureKind::Authentication, "git_authentication"),
        (GitFailureKind::Conflict, "git_conflict"),
        (GitFailureKind::Interrupted, "git_interrupted"),
        (GitFailureKind::Other, "git_failed"),
    ];
    let own_changes = [
        (OwnChangeRefusal::DocumentChanged, "document_changed"),
        (OwnChangeRefusal::ResultShown, "result_shown"),
        (
            OwnChangeRefusal::OutsideSpecification,
            "outside_specification",
        ),
        (OwnChangeRefusal::ChangedSince, "changed_since"),
        (OwnChangeRefusal::NoLongerInHistory, "no_longer_in_history"),
        (OwnChangeRefusal::VersionMissing, "version_missing"),
        (OwnChangeRefusal::NotForGuests, "not_for_guests"),
        (OwnChangeRefusal::StandIn, "stand_in"),
        (OwnChangeRefusal::HoldsMoreThanText, "holds_more_than_text"),
        (OwnChangeRefusal::TokenOutside, "token_outside"),
        (OwnChangeRefusal::CanvasChanged, "canvas_changed"),
        (OwnChangeRefusal::ProposalPending, "proposal_pending"),
    ];
    for (refusal, code) in own_changes {
        let error = WorkbenchError::OwnChangeRefused {
            refusal,
            detail: text(),
        };
        assert_eq!(error.code(), code);
        assert_eq!(refusal.code(), code);
    }
    for (kind, code) in git {
        let error = WorkbenchError::GitFailed {
            kind,
            detail: text(),
        };
        assert_eq!(error.code(), code);
        assert_eq!(kind.code(), code);
    }
}

#[test]
fn the_code_does_not_depend_on_the_message() {
    assert_eq!(
        WorkbenchError::Conflict("Git refused the operation.".into()).code(),
        WorkbenchError::Conflict(String::new()).code()
    );
    assert_eq!(
        WorkbenchError::Unavailable("The operation was cancelled.".into()).code(),
        "unavailable"
    );
}
