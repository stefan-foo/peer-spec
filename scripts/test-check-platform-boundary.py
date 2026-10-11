#!/usr/bin/env python3
"""Tests for scripts/check-platform-boundary.py using fixture source trees in a temp directory.

Usage: python3 scripts/test-check-platform-boundary.py   (Python 3.11+, standard library only)
"""

from __future__ import annotations

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "check-platform-boundary.py"
spec = importlib.util.spec_from_file_location("check_platform_boundary", SCRIPT)
boundary = importlib.util.module_from_spec(spec)
spec.loader.exec_module(boundary)

PERMISSIONS = "use std::os::unix::fs::PermissionsExt;"


class BoundaryTests(unittest.TestCase):
    def setUp(self) -> None:
        self._directory = tempfile.TemporaryDirectory()
        self.addCleanup(self._directory.cleanup)
        self.core = Path(self._directory.name)

    def write(self, relative: str, text: str) -> None:
        path = self.core / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def run_check(self, allowlist=None):
        violations, used, _gates = boundary.check(self.core, allowlist or {})
        return violations, used

    def assertFlagged(self, source: str, relative: str = "src/lib.rs") -> None:
        self.write(relative, source)
        violations, _ = self.run_check()
        self.assertTrue(violations, f"expected a violation for:\n{source}")

    def assertClean(self, source: str, relative: str = "src/lib.rs") -> None:
        self.write(relative, source)
        violations, _ = self.run_check()
        self.assertEqual([], violations, f"unexpected violation for:\n{source}")

    def test_unix_only_test_gate_above_test_is_counted_not_flagged(self) -> None:
        self.write(
            "src/lib.rs",
            '#[cfg_attr(not(unix), ignore = "needs the fake provider (T1.18)")]\n'
            "#[test]\nfn a() {}\n"
            "#[cfg(unix)] // Unix-only: Windows has no signal masks.\n#[test]\nfn b() {}\n",
        )
        violations, _used, gates = boundary.check(self.core, {})
        self.assertEqual([], violations)
        self.assertEqual(2, gates)

    def test_gate_without_reason_or_not_above_test_is_flagged(self) -> None:
        self.assertFlagged('#[cfg_attr(not(unix), ignore = "short")]\n#[test]\nfn a() {}\n')
        self.assertFlagged("#[cfg(unix)]\n#[test]\nfn a() {}\n")
        self.assertFlagged('#[cfg_attr(not(unix), ignore = "a reason long enough")]\nfn a() {}\n')

    def test_grouped_multi_line_import(self) -> None:
        self.assertFlagged(
            "use std::{\n    io,\n    os::unix::process::CommandExt,\n    path::Path,\n};\n"
        )

    def test_use_std_os_then_relative_path(self) -> None:
        self.assertFlagged("use std::os;\n")
        self.assertFlagged("use std::{io, os};\n")
        self.assertFlagged("fn f() { let _ = os::unix::fs::symlink(a, b); }\n")

    def test_os_path_families(self) -> None:
        for family in ("unix", "fd", "windows", "darwin", "linux", "raw", "wasi"):
            self.assertFlagged(f"fn f() {{ let _ = os::{family}::thing(); }}\n")

    def test_libc(self) -> None:
        self.assertFlagged("fn f() { unsafe { libc::getpid() }; }\n")
        self.assertFlagged("use libc;\n")

    def test_multi_line_cfg_attribute(self) -> None:
        self.assertFlagged("#[cfg(any(\n    unix,\n    feature = \"x\",\n))]\nfn f() {}\n")

    def test_multi_line_cfg_attr_and_cfg_macro(self) -> None:
        self.assertFlagged("#[cfg_attr(\n    windows,\n    allow(dead_code)\n)]\nfn f() {}\n")
        self.assertFlagged("fn f() -> bool {\n    cfg!(\n        target_os = \"macos\"\n    )\n}\n")
        self.assertFlagged("fn f() -> bool { cfg!(windows) }\n")

    def test_single_line_cfg_forms(self) -> None:
        for atom in ("unix", "windows", 'target_os = "linux"', 'target_family = "unix"'):
            self.assertFlagged(f"#[cfg({atom})]\nfn f() {{}}\n")

    def test_target_vendor_and_env(self) -> None:
        self.assertFlagged('#[cfg(target_vendor = "apple")]\nfn f() {}\n')
        self.assertFlagged('#[cfg(all(\n    target_env = "msvc",\n    debug_assertions\n))]\nfn f() {}\n')

    def test_extern_and_link(self) -> None:
        self.assertFlagged('extern "C" {\n    fn getpid() -> i32;\n}\n')
        self.assertFlagged('extern "system" fn callback() {}\n')
        self.assertFlagged("extern {\n    fn f();\n}\n")
        self.assertFlagged('#[link(name = "c")]\nmod ffi {}\n')
        self.assertFlagged('#[\n    link(name = "c")\n]\nmod ffi {}\n')

    def test_platform_crate_paths(self) -> None:
        for crate in ("windows_sys", "windows", "nix", "rustix", "winapi"):
            self.assertFlagged(f"fn f() {{ let _ = {crate}::thing(); }}\n")
            self.assertFlagged(f"use {crate}::thing;\n")

    def test_comments_and_strings_not_flagged(self) -> None:
        self.assertClean(
            "//! Uses #[cfg(unix)] and std::os::unix internally.\n"
            "/// See libc::getpid and cfg!(windows).\n"
            "/* block: use std::os::unix::fs; #[cfg(target_os = \"linux\")]\n"
            "   /* nested extern \"C\" */ still comment */\n"
            "fn f() {\n"
            '    let a = "std::os::unix #[cfg(unix)] libc::x";\n'
            '    let b = r#"cfg!(windows) and "quoted" nix::x"#;\n'
            "    let c = '\"';\n"
            "    let d = \"escaped \\\" libc::y\";\n"
            "    let e = 1; // trailing std::os::unix\n"
            "}\n"
        )

    def test_code_after_string_still_flagged(self) -> None:
        self.assertFlagged('fn f() { let _ = "ok"; libc::getpid(); }\n')

    def test_ordinary_code_not_flagged(self) -> None:
        self.assertClean(
            "use std::io;\n#[derive(Debug)]\nstruct A;\nfn f<'a>(x: &'a str) -> &'a str { x }\n"
            "fn g(v: &[u8]) { for _w in v.windows(2) {} }\n#[cfg(test)]\nmod tests {}\n"
        )

    def test_platform_directory_exempt(self) -> None:
        self.assertClean(
            "use std::os::unix::fs::PermissionsExt;\n#[cfg(unix)]\nfn f() { libc::getpid(); }\n",
            relative="src/platform/unix.rs",
        )
        self.assertFlagged(PERMISSIONS + "\n", relative="src/other/unix.rs")

    def test_tests_directory_scanned(self) -> None:
        self.assertFlagged(PERMISSIONS + "\n", relative="tests/flow.rs")

    def test_allowlist_hit(self) -> None:
        self.write("tests/flow.rs", PERMISSIONS + "\n")
        key = ("tests/flow.rs", PERMISSIONS)
        violations, used = self.run_check({key: "Unix fixture"})
        self.assertEqual([], violations)
        self.assertEqual({key}, used)

    def test_allowlist_multi_line_statement_uses_collapsed_text(self) -> None:
        self.write("tests/flow.rs", "use std::{\n    io,\n    os::unix::fs::symlink,\n};\n")
        key = ("tests/flow.rs", "use std::{ io, os::unix::fs::symlink, };")
        violations, used = self.run_check({key: "Unix fixture"})
        self.assertEqual([], violations)
        self.assertEqual({key}, used)

    def test_allowlist_is_exact(self) -> None:
        self.write("tests/flow.rs", PERMISSIONS + "\nuse std::os::unix::fs::symlink;\n")
        violations, used = self.run_check({("tests/flow.rs", PERMISSIONS): "Unix fixture"})
        self.assertEqual(1, len(violations))
        self.assertIn("symlink", violations[0])
        self.assertEqual({("tests/flow.rs", PERMISSIONS)}, used)

    def test_allowlist_does_not_cover_production_files(self) -> None:
        self.write("src/lib.rs", PERMISSIONS + "\n")
        violations, used = self.run_check({("src/lib.rs", PERMISSIONS): "not a test"})
        self.assertEqual(1, len(violations))
        self.assertEqual(set(), used)

    def test_stale_allowlist_entry_reported(self) -> None:
        self.write("tests/flow.rs", "fn f() {}\n")
        key = ("tests/flow.rs", PERMISSIONS)
        violations, used = self.run_check({key: "Unix fixture"})
        self.assertEqual([], violations)
        self.assertEqual([key], sorted(set({key: 1}) - used))

    def test_exact_exception_inside_inline_test_module_does_not_cover_production(self) -> None:
        key = ("src/lib.rs", "cfg!(windows),")
        self.write("src/lib.rs", '#[cfg(test)]\nmod tests {\n'
                   '    #[test]\n    fn relocation() {\n        assert_eq!(\n'
                   '            cfg!(windows),\n            expected);\n    }\n}\n'
                   'fn production() {\n    assert_eq!(\n        cfg!(windows),\n        expected);\n}\n')
        violations, used = self.run_check({key: "Windows relocation assertion"})
        self.assertEqual({key}, used)
        self.assertEqual(1, len(violations))
        self.assertIn("src/lib.rs:12:", violations[0])

    def test_inline_test_scope_ignores_braces_in_literals_and_comments(self) -> None:
        key = ("src/lib.rs", "cfg!(windows),")
        self.write("src/lib.rs", '#[cfg(test)]\nmod tests {\n'
                   '    const BRACES: &str = "}"; // }\n'
                   '    /* } */\n    fn fixture() {\n        assert_eq!(\n'
                   '            cfg!(windows),\n            expected);\n    }\n}\n')
        violations, used = self.run_check({key: "Windows fixture"})
        self.assertEqual([], violations)
        self.assertEqual({key}, used)

    def test_test_module_name_without_cfg_test_does_not_allow_fixture(self) -> None:
        key = ("src/lib.rs", "cfg!(windows),")
        self.write("src/lib.rs", 'mod tests {\n    fn fixture() {\n        assert_eq!(\n'
                   '            cfg!(windows),\n            expected);\n    }\n}\n')
        violations, used = self.run_check({key: "misplaced fixture"})
        self.assertEqual(1, len(violations))
        self.assertEqual(set(), used)

    def test_exact_windows_fixture_gate_accepts_multiline_test_only(self) -> None:
        gate = '#[cfg_attr(\n    not(windows),\n    ignore = "Windows share-mode fixture"\n)]'
        key = ("src/tests.rs", boundary.collapse(gate))
        self.write("src/tests.rs", gate + '\n#[test]\nfn held_file() {}\n')
        violations, used = self.run_check({key: "Windows fixture"})
        self.assertEqual([], violations)
        self.assertEqual({key}, used)
        self.write("src/lib.rs", gate + '\nfn production() {}\n')
        violations, _ = self.run_check({key: "Windows fixture",
                                        ("src/lib.rs", key[1]): "misplaced fixture"})
        self.assertEqual(1, len(violations))

    def test_real_allowlist_entries_are_scoped_to_test_code(self) -> None:
        core = SCRIPT.parent.parent / 'crates/peer-spec-core'
        for relative, key_text in boundary.ALLOWLIST:
            if boundary.is_test_file(relative):
                continue
            text = (core / relative).read_text()
            test_lines = boundary.inline_test_lines(text)
            self.assertTrue(any(number in test_lines and finding == key_text
                                for number, finding in boundary.scan_file(text)), relative)


if __name__ == "__main__":
    unittest.main()
