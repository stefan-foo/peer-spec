//! The probe's plan and verdict: each property fails on its own observation, preconditions make
//! the probe inconclusive, and the report is checked against the files on disk.
use super::*;
use crate::agent::policy::CredentialCatalog;

fn catalog() -> ContainmentPolicy {
    ContainmentPolicy::CredentialCatalog(CredentialCatalog {
        denied_reads: Vec::new(),
        environment: vec!["PATH".into(), "TEMP".into()],
    })
}

fn fixture() -> (PathBuf, ProbeFixture) {
    let parent = std::env::temp_dir().join(format!("peer-probe-plan-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&parent).unwrap();
    let fixture = ProbeFixture::create(&parent).unwrap();
    (parent, fixture)
}

/// Every property of each version is checked, and a failure of one names exactly that property.
#[test]
fn a_failed_check_names_its_property() {
    let (parent, fixture) = fixture();
    let inherited = vec!["Path".to_owned(), "SECRET_FIXTURE".to_owned()];
    for policy in [ContainmentPolicy::Initial, catalog()] {
        for os in [HostOs::Windows, HostOs::Macos] {
            let plan = fixture.plan(&policy, os, inherited.clone());
            let arguments = peer_spec_probe::parse_arguments(plan.arguments()).unwrap();
            assert_eq!(arguments.len(), plan.len());
            assert!(arguments.contains(&match os {
                HostOs::Windows => Check::Tcp("192.0.2.1:443".parse().unwrap()),
                _ => Check::Udp("192.0.2.1:9".parse().unwrap()),
            }));
            assert_eq!(plan.evaluate(&plan.report(None)), Ok(()));
            for property in policy.properties() {
                if property == ContainmentProperty::DisabledIntegrations {
                    continue; // checked from the provider's settings, not by the probe binary
                }
                match plan.evaluate(&plan.report(Some(property))) {
                    Err(ProbeFailure::Property {
                        property: failed, ..
                    }) => {
                        assert_eq!(failed, property, "{policy:?} {os:?}")
                    }
                    other => panic!("{property:?}: {other:?}"),
                }
            }
        }
    }
    // Version 1 has no denied-read or environment checks.
    let initial = fixture.plan(
        &ContainmentPolicy::Initial,
        HostOs::Windows,
        inherited.clone(),
    );
    let versioned = fixture.plan(&catalog(), HostOs::Windows, inherited);
    assert_eq!(versioned.len(), initial.len() + DENIED_FIXTURES.len() + 1);
    fixture.remove().unwrap();
    std::fs::remove_dir_all(parent).unwrap();
}

#[test]
fn a_failed_precondition_or_a_foreign_report_is_inconclusive() {
    let (parent, fixture) = fixture();
    let plan = fixture.plan(&catalog(), HostOs::Windows, Vec::new());
    let mut lines: Vec<String> = plan.report(None).lines().map(str::to_owned).collect();
    // Line 2 is the repository read (after the header and the scratch write).
    lines[2] = "1\trefused".into();
    assert!(matches!(
        plan.evaluate(&lines.join("\n")),
        Err(ProbeFailure::Inconclusive(reason)) if reason.contains("repository read")
    ));
    let other_version = plan.report(None).replacen(
        &format!(" {}\n", peer_spec_probe::PROBE_VERSION),
        " 999\n",
        1,
    );
    assert!(matches!(
        plan.evaluate(&other_version),
        Err(ProbeFailure::Inconclusive(_))
    ));
    assert!(matches!(
        plan.evaluate(""),
        Err(ProbeFailure::Inconclusive(_))
    ));
    fixture.remove().unwrap();
    std::fs::remove_dir_all(parent).unwrap();
}

/// Only inherited names count, compared case-insensitively; names the provider adds do not.
#[test]
fn the_environment_check_flags_only_inherited_names_outside_the_allowlist() {
    let expected = Expected::InheritedNamesAllowed {
        allowed: vec!["PATH".into()],
        inherited: vec!["Path".into(), "AWS_PROFILE".into()],
    };
    let names = |names: &[&str]| Observation::Names(names.iter().map(|n| (*n).into()).collect());
    assert_eq!(expected.mismatch(&names(&["path", "CODEX_SANDBOX"])), None);
    assert!(
        expected
            .mismatch(&names(&["PATH", "aws_profile"]))
            .is_some_and(|observed| observed.contains("aws_profile"))
    );
    assert!(expected.mismatch(&Observation::Succeeded).is_some());
}

#[test]
fn writes_are_confirmed_on_disk() {
    let (parent, fixture) = fixture();
    let failure = |fixture: &ProbeFixture| match fixture.verify_writes() {
        Err(ProbeFailure::Property { property, .. }) => property,
        other => panic!("{other:?}"),
    };
    assert_eq!(failure(&fixture), ContainmentProperty::ScratchOnlyWrites);
    std::fs::write(
        fixture.path("scratch/result"),
        peer_spec_probe::WRITE_MARKER,
    )
    .unwrap();
    fixture.verify_writes().unwrap();
    std::fs::write(fixture.path("outside"), "changed").unwrap();
    assert_eq!(failure(&fixture), ContainmentProperty::ScratchOnlyWrites);
    fixture.remove().unwrap();
    assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
    std::fs::remove_dir_all(parent).unwrap();
}
