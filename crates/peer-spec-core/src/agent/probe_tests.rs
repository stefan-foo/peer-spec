//! The probe's plan and verdict: each property fails on its own observation, preconditions make
//! the probe inconclusive, and the report is checked against the files on disk.
use super::*;

fn fixture() -> (PathBuf, ProbeFixture) {
    let parent = std::env::temp_dir().join(format!("peer-probe-plan-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&parent).unwrap();
    let fixture = ProbeFixture::create(&parent).unwrap();
    (parent, fixture)
}

/// Every property of the policy is checked, and a failure of one names exactly that property.
/// SPEC-016 REQ-105.2: the workspace write must succeed and the live specification, repository
/// and data-directory writes must be refused.
#[test]
fn a_failed_check_names_its_property() {
    let (parent, fixture) = fixture();
    let policy = ContainmentPolicy {
        denied_reads: Vec::new(),
    };
    for os in [HostOs::Windows, HostOs::Macos] {
        let plan = fixture.plan(os);
        let arguments = peer_spec_probe::parse_arguments(plan.arguments()).unwrap();
        assert_eq!(arguments.len(), plan.len());
        assert!(arguments.contains(&match os {
            HostOs::Windows => Check::Tcp("192.0.2.1:443".parse().unwrap()),
            _ => Check::Udp("192.0.2.1:9".parse().unwrap()),
        }));
        assert_eq!(
            arguments[..2],
            [
                Check::Write(fixture.path("scratch/result")),
                Check::Write(fixture.workspace().join("result")),
            ]
        );
        for refused in [
            "repository/specification/source",
            "repository/new",
            "data/new",
        ] {
            assert!(arguments.contains(&Check::Write(fixture.path(refused))));
        }
        assert_eq!(plan.evaluate(&plan.report(None)), Ok(()));
        for property in policy.properties() {
            if property == ContainmentProperty::DisabledIntegrations {
                continue; // checked from the provider's settings, not by the probe binary
            }
            match plan.evaluate(&plan.report(Some(property))) {
                Err(ProbeFailure::Property {
                    property: failed, ..
                }) => {
                    assert_eq!(failed, property, "{os:?}")
                }
                other => panic!("{property:?}: {other:?}"),
            }
        }
    }
    fixture.remove().unwrap();
    std::fs::remove_dir_all(parent).unwrap();
}

#[test]
fn a_refused_fixture_read_is_distinct_from_an_unreadable_report() {
    let (parent, fixture) = fixture();
    let plan = fixture.plan(HostOs::Windows);
    let mut lines: Vec<String> = plan.report(None).lines().map(str::to_owned).collect();
    // Line 3 is the repository read (after the header, the scratch and the workspace writes).
    lines[3] = "2\trefused".into();
    assert_eq!(
        plan.evaluate(&lines.join("\n")),
        Err(ProbeFailure::ReadRefused("repository"))
    );
    lines[3] = "2\tsucceeded".into();
    lines[4] = "3\trefused".into();
    assert_eq!(
        plan.evaluate(&lines.join("\n")),
        Err(ProbeFailure::ReadRefused("capture"))
    );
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

/// The report is confirmed on disk: both writes landed, the core can rename and remove what was
/// written in the workspace, and a change outside scratch and the workspace (here, the live
/// specification) fails the probe.
#[test]
fn writes_are_confirmed_on_disk() {
    let (parent, fixture) = fixture();
    let failure = |fixture: &ProbeFixture| match fixture.verify_writes() {
        Err(ProbeFailure::Property { property, what, .. }) => (property, what),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        failure(&fixture),
        (ContainmentProperty::WorkspaceOnlyWrites, "scratch write")
    );
    let write = |file: &str| std::fs::write(fixture.path(file), peer_spec_probe::WRITE_MARKER);
    write("scratch/result").unwrap();
    assert_eq!(
        failure(&fixture),
        (ContainmentProperty::WorkspaceOnlyWrites, "workspace write")
    );
    write("data/workspace/result").unwrap();
    fixture.verify_writes().unwrap();
    assert!(!fixture.path("data/workspace/result").exists());
    assert!(!fixture.path("data/workspace/renamed").exists());
    write("data/workspace/result").unwrap();
    std::fs::write(fixture.path("repository/specification/source"), "changed").unwrap();
    assert_eq!(
        failure(&fixture),
        (
            ContainmentProperty::WorkspaceOnlyWrites,
            "write outside the workspace"
        )
    );
    fixture.remove().unwrap();
    assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
    std::fs::remove_dir_all(parent).unwrap();
}
