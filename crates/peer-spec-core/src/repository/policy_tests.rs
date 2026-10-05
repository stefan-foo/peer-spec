//! Flag construction and parsing for the Git invocation policy (P7 `a069db3`, binding list).
use super::*;
use std::path::Path;

fn strings(values: &[OsString]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect()
}

fn flags(settings: &[&str]) -> Vec<String> {
    settings
        .iter()
        .flat_map(|setting| ["-c".to_owned(), (*setting).to_owned()])
        .collect()
}

fn environment(
    invocation: &Invocation,
    access: GitAccess,
    ambient: &[(&str, &str)],
) -> Vec<(String, String)> {
    invocation
        .environment(
            access,
            ambient
                .iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        )
        .into_iter()
        .map(|(name, value)| (name.into_string().unwrap(), value.into_string().unwrap()))
        .collect()
}

#[test]
fn versions_below_the_minimum_are_refused_with_the_minimum_named() {
    for accepted in [
        "git version 2.36.0",
        "git version 2.42.0.windows.2\n",
        "git version 2.39.5 (Apple Git-154)",
        "git version 3.0.0",
        "git version 2.50.0.rc1",
    ] {
        assert!(require_supported_version(accepted).is_ok(), "{accepted}");
    }
    let Err(WorkbenchError::Unavailable(message)) =
        require_supported_version("git version 2.34.1\n")
    else {
        panic!("Git 2.34 must be refused as unavailable");
    };
    assert!(message.contains("Git 2.36 or later"), "{message}");
    assert!(message.contains("2.34.1"), "{message}");
    for unreadable in ["", "git version", "version 2.40.0", "git version two.forty"] {
        let Err(WorkbenchError::Unavailable(message)) = require_supported_version(unreadable)
        else {
            panic!("an unreadable version must be refused: {unreadable:?}");
        };
        assert!(message.contains("Git 2.36 or later"), "{message}");
    }
}

#[test]
fn only_repository_scoped_drivers_are_reset_with_dotted_and_equals_names_parsed() {
    let listing = [
        "system",
        "filter.lfs.clean",
        "global",
        "filter.global.smudge",
        "local",
        "filter.evil.clean",
        "local",
        "filter.evil.process",
        "local",
        "filter.d.d.clean",
        "local",
        "filter.a=b.smudge",
        "worktree",
        "diff.pictures.textconv",
        "local",
        "merge.ours.driver",
        "local",
        "diff.external",
        "local",
        "merge.renormalize",
        "command",
        "filter.cli.clean",
    ]
    .join("\0")
        + "\0";
    let drivers = repository_drivers(listing.as_bytes()).unwrap();
    let names = drivers
        .iter()
        .map(|driver| (driver.section, driver.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            (DriverSection::Filter, "a=b"),
            (DriverSection::Filter, "d.d"),
            (DriverSection::Filter, "evil"),
            (DriverSection::Diff, "pictures"),
            (DriverSection::Merge, "ours"),
        ]
    );
    assert!(repository_drivers(b"").unwrap().is_empty());
    assert!(repository_drivers(b"local\0").is_err());
    assert!(repository_drivers(b"local\0core.editor\0").is_err());
    assert!(repository_drivers(b"local\0\xff.x.clean\0").is_err());
}

#[test]
fn inspection_matches_the_p7_argument_list() {
    let hooks = Path::new("/data/empty-git-hooks");
    let drivers = repository_drivers(b"local\0filter.evil.clean\0").unwrap();
    let invocation = Invocation::new(GitAccess::Inspection, hooks, &drivers, &[]);
    let mut expected = vec!["--no-optional-locks".to_owned()];
    expected.extend(flags(&[
        "core.hooksPath=/data/empty-git-hooks",
        "core.fsmonitor=false",
        "core.pager=cat",
        "protocol.ext.allow=never",
        "protocol.git.allow=never",
        "protocol.allow=never",
        "protocol.file.allow=never",
        "protocol.http.allow=never",
        "protocol.https.allow=never",
        "protocol.ssh.allow=never",
        "filter.evil.clean=",
        "filter.evil.smudge=",
        "filter.evil.process=",
        "filter.evil.required=false",
    ]));
    assert_eq!(strings(&invocation.options), expected);
    assert!(invocation.configuration.is_empty());
}

#[test]
fn inspection_refuses_every_configured_protocol_and_equals_names_use_the_environment() {
    let protocols = configured_protocols(
        b"protocol.http.allow\0protocol.custom.allow\0protocol.ext.allow\0protocol.a=b.allow\0",
    )
    .unwrap();
    assert_eq!(protocols, ["http", "custom", "ext", "a=b"]);
    let drivers = repository_drivers(
        b"local\0filter.a=b.clean\0local\0diff.d.d.textconv\0local\0merge.m.driver\0",
    )
    .unwrap();
    let invocation = Invocation::new(
        GitAccess::Inspection,
        Path::new("/hooks"),
        &drivers,
        &protocols,
    );
    let options = strings(&invocation.options);
    for setting in [
        "protocol.custom.allow=never",
        "protocol.http.allow=never",
        "diff.d.d.textconv=",
        "diff.d.d.command=",
        "merge.m.driver=",
    ] {
        assert!(options.iter().any(|option| option == setting), "{setting}");
    }
    // `ext` and `git` are already refused once; configured names are not repeated.
    assert_eq!(
        options
            .iter()
            .filter(|option| option.starts_with("protocol.ext.allow")
                || option.starts_with("protocol.http.allow"))
            .count(),
        2
    );
    assert!(options.iter().all(|option| !option.contains("a=b")));
    assert_eq!(
        invocation.configuration,
        [
            ("protocol.a=b.allow".to_owned(), "never".to_owned()),
            ("filter.a=b.clean".into(), String::new()),
            ("filter.a=b.smudge".into(), String::new()),
            ("filter.a=b.process".into(), String::new()),
            ("filter.a=b.required".into(), "false".into()),
        ]
    );
    let environment = environment(&invocation, GitAccess::Inspection, &[]);
    for pair in [
        ("GIT_CONFIG_COUNT", "5"),
        ("GIT_CONFIG_KEY_0", "protocol.a=b.allow"),
        ("GIT_CONFIG_VALUE_0", "never"),
        ("GIT_CONFIG_KEY_4", "filter.a=b.required"),
        ("GIT_CONFIG_VALUE_4", "false"),
    ] {
        assert!(
            environment.contains(&(pair.0.to_owned(), pair.1.to_owned())),
            "{pair:?}"
        );
    }
}

#[test]
fn user_commands_keep_normal_transports_and_credentials() {
    let drivers = repository_drivers(b"local\0filter.evil.smudge\0").unwrap();
    let invocation = Invocation::new(
        GitAccess::UserCommand(UserOperation::Fetch),
        Path::new("/hooks"),
        &drivers,
        &[],
    );
    let expected = flags(&[
        "core.hooksPath=/hooks",
        "core.fsmonitor=false",
        "core.pager=cat",
        "protocol.ext.allow=never",
        "protocol.git.allow=never",
        "filter.evil.clean=",
        "filter.evil.smudge=",
        "filter.evil.process=",
        "filter.evil.required=false",
    ]);
    assert_eq!(strings(&invocation.options), expected);
    let environment = environment(
        &invocation,
        GitAccess::UserCommand(UserOperation::Fetch),
        &[("GCM_INTERACTIVE", "auto"), ("SSH_AUTH_SOCK", "/agent")],
    );
    assert!(environment.contains(&("GCM_INTERACTIVE".into(), "auto".into())));
    assert!(environment.contains(&("SSH_AUTH_SOCK".into(), "/agent".into())));
    assert!(
        !environment
            .iter()
            .any(|(name, _)| name == "GIT_CONFIG_COUNT")
    );
}

#[test]
fn the_environment_is_an_allowlist_with_fixed_prompt_pager_and_locale() {
    let ambient = [
        ("PATH", "/usr/bin"),
        ("Path", "C:\\Windows"),
        ("HOME", "/home/user"),
        ("http_proxy", "http://proxy"),
        ("GCM_CREDENTIAL_STORE", "secretservice"),
        ("GCM_INTERACTIVE", "always"),
        ("GIT_DIR", "/elsewhere"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_SSH_COMMAND", "evil"),
        ("LC_ALL", "de_DE.UTF-8"),
        ("LANG", "de_DE.UTF-8"),
        ("SECRET_TOKEN", "value"),
    ];
    let environment = environment(&Invocation::default(), GitAccess::Inspection, &ambient);
    let names = environment
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            ("PATH", "/usr/bin"),
            ("Path", "C:\\Windows"),
            ("HOME", "/home/user"),
            ("http_proxy", "http://proxy"),
            ("GCM_CREDENTIAL_STORE", "secretservice"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_PAGER", "cat"),
            ("LC_ALL", "C"),
            ("GCM_INTERACTIVE", "never"),
        ]
    );
}

#[test]
fn authentication_variables_reach_user_commands_but_not_inspection() {
    let ambient = [
        ("GIT_SSH_COMMAND", "ssh -i key"),
        ("GIT_SSH", "plink"),
        ("GIT_SSH_VARIANT", "plink"),
        ("GIT_ASKPASS", "askpass"),
        ("SSH_ASKPASS", "ssh-askpass"),
        ("SSH_ASKPASS_REQUIRE", "force"),
        ("GIT_HTTP_PROXY_AUTHMETHOD", "basic"),
        ("GIT_DIR", "/elsewhere"),
    ];
    let user = environment(
        &Invocation::default(),
        GitAccess::UserCommand(UserOperation::Fetch),
        &ambient,
    );
    for (name, value) in &ambient[..7] {
        assert!(
            user.contains(&((*name).to_owned(), (*value).to_owned())),
            "{name}"
        );
    }
    assert!(!user.iter().any(|(name, _)| name == "GIT_DIR"));
    let inspection = environment(&Invocation::default(), GitAccess::Inspection, &ambient);
    assert!(
        inspection
            .iter()
            .all(|(name, _)| !ambient.iter().any(|(ambient, _)| name == ambient)),
        "{inspection:?}"
    );
}

#[test]
fn fetch_names_one_remote_and_pins_upload_pack() {
    assert_eq!(
        fetch_arguments("origin").unwrap(),
        [
            "fetch",
            "--upload-pack=git-upload-pack",
            "--no-recurse-submodules",
            "--progress",
            "origin",
            "--prune",
            "--no-tags",
        ]
    );
    for refused in ["", "-c", "--upload-pack=evil"] {
        assert!(
            matches!(
                fetch_arguments(refused),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{refused:?}"
        );
    }
}
