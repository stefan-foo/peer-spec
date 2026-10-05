#!/usr/bin/env python3
"""Regression checks for the dependency gate (SPEC-008 T0.2; SCN-180, SCN-234)."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location('dependency_gate', Path(__file__).with_name('dependency-gate.py'))
gate = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = gate  # dataclasses resolve annotations through the module registry
spec.loader.exec_module(gate)

REGISTRY = 'https://registry.npmjs.org/'


def npm_package(name, licence, dev=False, resolved=None, integrity='sha512-AAAA'):
    package = {
        'version': '1.0.0',
        'resolved': resolved if resolved is not None else f'{REGISTRY}{name}/-/{name}-1.0.0.tgz',
        'integrity': integrity,
        'license': licence,
    }
    if dev:
        package['dev'] = True
    return package


class LicenceExpressionTests(unittest.TestCase):
    allowed = frozenset({'MIT', 'Apache-2.0'})

    def test_or_needs_one_allowed_option(self):
        self.assertTrue(gate.spdx_satisfied('MIT OR GPL-3.0-only', self.allowed))
        self.assertTrue(gate.spdx_satisfied('MIT/Apache-2.0', self.allowed))

    def test_and_needs_every_term(self):
        self.assertFalse(gate.spdx_satisfied('MIT AND LGPL-2.1-or-later', self.allowed))
        self.assertTrue(gate.spdx_satisfied('(MIT OR Apache-2.0) AND MIT', self.allowed))

    def test_with_exception_is_one_identifier(self):
        self.assertFalse(gate.spdx_satisfied('Apache-2.0 WITH LLVM-exception', self.allowed))
        self.assertTrue(gate.spdx_satisfied('Apache-2.0 WITH LLVM-exception', self.allowed | {'Apache-2.0 WITH LLVM-exception'}))

    def test_malformed_expression_is_an_error(self):
        for expression in ('(MIT OR', 'MIT OR AND', 'AND', 'MIT or GPL-3.0-only', ')'):
            with self.subTest(expression=expression), self.assertRaises(ValueError):
                gate.spdx_satisfied(expression, self.allowed)


class PolicyTests(unittest.TestCase):
    def test_deny_toml_matches_policy(self):
        self.assertEqual(gate.check_consistency(gate.Policy.load()), [])

    def test_drift_between_deny_toml_and_policy_is_reported(self):
        with tempfile.TemporaryDirectory() as directory:
            deny = Path(directory) / 'deny.toml'
            deny.write_text(gate.DENY_PATH.read_text(encoding='utf-8').replace('    "Zlib",\n', '    "Zlib",\n    "LGPL-2.1",\n'), encoding='utf-8')
            errors = gate.check_consistency(gate.Policy.load(), deny)
        self.assertTrue(any('LGPL-2.1' in error for error in errors), errors)

    def consistency_with(self, deny_edit=lambda text: text, policy_edit=lambda text: text, approvals_text=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            deny, policy, approvals = root / 'deny.toml', root / 'policy.toml', root / 'approvals.toml'
            deny.write_text(deny_edit(gate.DENY_PATH.read_text(encoding='utf-8')), encoding='utf-8')
            policy.write_text(policy_edit(gate.POLICY_PATH.read_text(encoding='utf-8')), encoding='utf-8')
            approvals.write_text(gate.APPROVALS_PATH.read_text(encoding='utf-8') if approvals_text is None else approvals_text, encoding='utf-8')
            return gate.check_consistency(gate.Policy.load(policy, approvals), deny)

    def test_policy_cannot_admit_a_rejected_licence(self):
        errors = self.consistency_with(policy_edit=lambda text: text.replace('    "Python-2.0",\n', '    "Python-2.0",\n    "GPL-3.0-only",\n'))
        self.assertTrue(any('rejected licence GPL-3.0-only' in error for error in errors), errors)

    def test_registry_drift_is_reported(self):
        errors = self.consistency_with(deny_edit=lambda text: text.replace('allow-registry = ["https://github.com/rust-lang/crates.io-index"]',
                                                                           'allow-registry = ["https://example.invalid/index"]'))
        self.assertTrue(any('allow-registry' in error for error in errors), errors)

    def test_ignored_advisory_needs_an_approval_record(self):
        ignore = lambda text: text.replace('ignore = [', 'ignore = [\n    "RUSTSEC-2099-0001",', 1)
        current = gate.APPROVALS_PATH.read_text(encoding='utf-8')
        errors = self.consistency_with(deny_edit=ignore, approvals_text=current)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn('advisory RUSTSEC-2099-0001', errors[0])
        recorded = current + '\n[[deny-exception]]\nid = "advisory RUSTSEC-2099-0001"\nreason = "not reachable"\napproval = "user"\n'
        self.assertEqual(self.consistency_with(deny_edit=ignore, approvals_text=recorded), [])

    BUILD_ONLY_ENTRY = ('\n[[build-only-license-exception]]\ncrate = "example@1.0.0"\nlicense = "Sleepycat"\n'
                        'reason = "build only"\napproval = "user"\n')

    def test_build_only_licence_exception_needs_a_policy_entry(self):
        extra = '    { allow = ["Sleepycat"], crate = "example@1.0.0" },\n'
        deny_edit = lambda text: text.replace('    { allow = ["bzip2-1.0.6"]', extra + '    { allow = ["bzip2-1.0.6"]', 1)
        errors = self.consistency_with(deny_edit=deny_edit)
        self.assertTrue(any('example@1.0.0' in error for error in errors), errors)
        self.assertEqual(self.consistency_with(deny_edit=deny_edit, policy_edit=lambda text: text + self.BUILD_ONLY_ENTRY), [])

    def test_policy_build_only_licence_exception_needs_a_deny_entry(self):
        errors = self.consistency_with(policy_edit=lambda text: text + self.BUILD_ONLY_ENTRY)
        self.assertTrue(any('example@1.0.0' in error for error in errors), errors)

    def test_webkitgtk_is_a_system_runtime_not_a_shipped_component(self):
        policy = gate.Policy.load()
        self.assertIn('WebKitGTK 4.1', policy.runtime_patterns)
        self.assertNotIn('LGPL-2.1-or-later', policy.shipped)


class NpmLockfileTests(unittest.TestCase):
    def check(self, packages, root_dependencies=None, root_dev=None):
        root = {'name': 'desktop', 'version': '0.1.0', 'dependencies': root_dependencies or {}, 'devDependencies': root_dev or {}}
        lock = {'name': 'desktop', 'lockfileVersion': 3, 'packages': {'': root, **{f'node_modules/{name}': value for name, value in packages.items()}}}
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'package-lock.json'
            path.write_text(json.dumps(lock), encoding='utf-8')
            return gate.check_npm(path, gate.Policy.load())

    def test_permissive_shipped_and_build_only_packages_pass(self):
        errors = self.check(
            {'react': npm_package('react', 'MIT'), 'caniuse-lite': npm_package('caniuse-lite', 'CC-BY-4.0', dev=True)},
            root_dependencies={'react': '1.0.0'},
        )
        self.assertEqual(errors, [])

    def test_gpl_shipped_package_fails(self):
        errors = self.check({'left-pad-gpl': npm_package('left-pad-gpl', 'GPL-3.0-only')})
        self.assertTrue(any('GPL-3.0-only' in error and 'shipped' in error for error in errors), errors)

    def test_lgpl_build_only_package_fails(self):
        errors = self.check({'tool': npm_package('tool', 'LGPL-2.1-or-later', dev=True)})
        self.assertTrue(any('LGPL' in error for error in errors), errors)

    def test_build_only_licence_is_not_allowed_when_shipped(self):
        errors = self.check({'data': npm_package('data', 'CC-BY-4.0')})
        self.assertTrue(any('CC-BY-4.0' in error for error in errors), errors)

    def test_range_version_in_package_json_fails(self):
        errors = self.check({'react': npm_package('react', 'MIT')}, root_dependencies={'react': '^1.0.0'})
        self.assertTrue(any('exact version' in error for error in errors), errors)

    def test_package_outside_registry_fails(self):
        errors = self.check({'evil': npm_package('evil', 'MIT', resolved='git+https://example.invalid/evil.git')})
        self.assertTrue(any('outside the allowed registries' in error for error in errors), errors)

    def test_lockfile_without_packages_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'package-lock.json'
            path.write_text(json.dumps({'lockfileVersion': 3}), encoding='utf-8')
            errors = gate.check_npm(path, gate.Policy.load())
        self.assertTrue(errors and 'no `packages` map' in errors[0], errors)

    def test_alias_is_checked_under_its_real_name(self):
        package = npm_package('real-gpl', 'GPL-3.0-only')
        package['name'] = 'real-gpl'
        errors = self.check({'innocent-alias': package})
        self.assertTrue(any(error.startswith('real-gpl@1.0.0') for error in errors), errors)

    def test_multiple_integrity_hashes_with_sha512_pass(self):
        errors = self.check({'a': npm_package('a', 'MIT', integrity='sha1-AAAA sha512-BBBB')})
        self.assertEqual(errors, [])

    def test_non_spdx_licence_fields_need_a_clarification(self):
        see = npm_package('see', 'SEE LICENSE IN LICENSE.md')
        unlicensed = npm_package('closed', 'UNLICENSED')
        legacy = npm_package('legacy', 'MIT')
        legacy['license'] = {'type': 'MIT'}
        errors = self.check({'see': see, 'closed': unlicensed, 'legacy': legacy})
        self.assertEqual(sum('no SPDX licence recorded' in error for error in errors), 3, errors)

    def test_missing_integrity_or_licence_fails(self):
        errors = self.check({
            'a': npm_package('a', 'MIT', integrity=''),
            'b': npm_package('b', ''),
        })
        self.assertTrue(any('a@1.0.0: missing sha512 integrity' in error for error in errors), errors)
        self.assertTrue(any('b@1.0.0: no SPDX licence recorded' in error for error in errors), errors)


class LicenceClarificationTests(unittest.TestCase):
    """A package without licence metadata passes only with a recorded clarification."""

    def lock_with_unlabelled_package(self, directory):
        lock = {'lockfileVersion': 3, 'packages': {'': {'name': 'desktop'}, 'node_modules/tiny': npm_package('tiny', None)}}
        del lock['packages']['node_modules/tiny']['license']
        path = Path(directory) / 'package-lock.json'
        path.write_text(json.dumps(lock), encoding='utf-8')
        return path

    def policy_with(self, directory, version, licence, files):
        clarification = '\n'.join([
            '',
            '[[license-clarification]]',
            'ecosystem = "npm"',
            'name = "tiny"',
            f'version = "{version}"',
            f'license = "{licence}"',
            f'license-files = {json.dumps(files)}',
            'evidence = "licence text in the package files"',
            '',
        ])
        path = Path(directory) / 'policy.toml'
        path.write_text(gate.POLICY_PATH.read_text(encoding='utf-8') + clarification, encoding='utf-8')
        return gate.Policy.load(path)

    def check(self, policy_factory):
        with tempfile.TemporaryDirectory() as directory:
            return gate.check_npm(self.lock_with_unlabelled_package(directory), policy_factory(directory))

    def test_missing_licence_without_clarification_fails(self):
        errors = self.check(lambda directory: gate.Policy.load())
        self.assertTrue(any('tiny@1.0.0: no SPDX licence recorded' in error for error in errors), errors)

    def test_clarified_permissive_licence_passes(self):
        errors = self.check(lambda directory: self.policy_with(directory, '1.0.0', 'MIT', ['LICENSE']))
        self.assertEqual(errors, [])

    def test_clarification_for_another_version_does_not_apply(self):
        errors = self.check(lambda directory: self.policy_with(directory, '0.9.0', 'MIT', ['LICENSE']))
        self.assertTrue(any('no SPDX licence recorded' in error for error in errors), errors)

    def test_clarified_gpl_still_fails(self):
        errors = self.check(lambda directory: self.policy_with(directory, '1.0.0', 'GPL-3.0-only', ['COPYING']))
        self.assertTrue(any('GPL-3.0-only' in error for error in errors), errors)


class BundleTests(unittest.TestCase):
    def test_bundled_system_runtime_fails_and_clean_bundle_passes(self):
        policy = gate.Policy.load()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'usr' / 'lib').mkdir(parents=True)
            (root / 'usr' / 'lib' / 'libpeer.so').write_bytes(b'')
            self.assertEqual(gate.check_bundle(root, policy), [])
            (root / 'usr' / 'lib' / 'libwebkit2gtk-4.1.so.0').write_bytes(b'')
            (root / 'msedgewebview2.exe').write_bytes(b'')
            errors = gate.check_bundle(root, policy)
        self.assertEqual(len(errors), 2, errors)
        self.assertTrue(any('WebKitGTK' in error for error in errors))
        self.assertTrue(any('WebView2' in error for error in errors))

    def test_case_variants_and_archive_members_are_inspected(self):
        import io
        import tarfile
        import zipfile

        policy = gate.Policy.load()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with zipfile.ZipFile(root / 'setup.zip', 'w') as archive:
                archive.writestr('runtime/MSEdgeWebView2.exe', b'')
            # A minimal .deb: an ar archive whose data.tar holds the WebKitGTK library.
            payload = io.BytesIO()
            with tarfile.open(fileobj=payload, mode='w') as data:
                info = tarfile.TarInfo('./usr/lib/libwebkit2gtk-4.1.so.0')
                data.addfile(info, io.BytesIO(b''))
            body = payload.getvalue()
            header = f'{"data.tar/":<16}{0:<12}{0:<6}{0:<6}{100644:<8}{len(body):<10}`\n'.encode('ascii')
            (root / 'peer-spec.deb').write_bytes(b'!<arch>\n' + header + body + (b'\n' if len(body) % 2 else b''))
            (root / 'Peer Spec.AppImage').write_bytes(b'')
            errors = gate.check_bundle(root, policy)
        self.assertTrue(any('setup.zip!runtime/MSEdgeWebView2.exe' in error for error in errors), errors)
        self.assertTrue(any('peer-spec.deb!data.tar/./usr/lib/libwebkit2gtk-4.1.so.0' in error for error in errors), errors)
        self.assertTrue(any('AppImage' in error for error in errors), errors)


def cargo_deny_available():
    cargo = shutil.which('cargo')
    if cargo is None:
        return False
    return subprocess.run([cargo, 'deny', '--version'], capture_output=True, check=False).returncode == 0


@unittest.skipUnless(cargo_deny_available(), 'cargo-deny is not installed; CI installs it (T0.3)')
class CargoLicenceTests(unittest.TestCase):
    """A shipped crate with a rejected licence fails `cargo deny check licenses` (SCN-180, SCN-234)."""

    def workspace(self, licence):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        (root / 'app' / 'src').mkdir(parents=True)
        (root / 'dep' / 'src').mkdir(parents=True)
        (root / 'Cargo.toml').write_text('[workspace]\nmembers = ["app", "dep"]\nresolver = "2"\n', encoding='utf-8')
        shutil.copyfile(gate.DENY_PATH, root / 'deny.toml')  # cargo-deny reads it beside the manifest
        (root / 'app' / 'Cargo.toml').write_text(
            '[package]\nname = "fixture-app"\nversion = "0.1.0"\nedition = "2024"\nlicense = "MIT"\npublish = false\n\n'
            '[dependencies]\nfixture-dep = { path = "../dep", version = "0.1.0" }\n', encoding='utf-8')
        (root / 'app' / 'src' / 'lib.rs').write_text('', encoding='utf-8')
        (root / 'dep' / 'Cargo.toml').write_text(
            f'[package]\nname = "fixture-dep"\nversion = "0.1.0"\nedition = "2024"\nlicense = "{licence}"\n', encoding='utf-8')
        (root / 'dep' / 'src' / 'lib.rs').write_text('', encoding='utf-8')
        subprocess.run(['cargo', 'generate-lockfile', '--offline', '--manifest-path', str(root / 'Cargo.toml')],
                       check=True, capture_output=True)
        return root / 'Cargo.toml'

    def licence_check(self, licence):
        manifest = self.workspace(licence)
        result = subprocess.run(
            ['cargo', 'deny', '--color', 'never', '--manifest-path', str(manifest), '--locked', 'check', 'licenses'],
            capture_output=True, text=True, encoding='utf-8', errors='replace', check=False,
            env={**os.environ, 'CARGO_TERM_COLOR': 'never'})
        return result.returncode, result.stderr

    def test_gpl_crate_fails(self):
        status, output = self.licence_check('GPL-3.0-only')
        self.assertNotEqual(status, 0, output)
        self.assertIn('GPL-3.0', output)

    def test_lgpl_crate_linked_into_the_binary_fails(self):
        status, output = self.licence_check('LGPL-2.1-or-later')
        self.assertNotEqual(status, 0, output)
        self.assertIn('LGPL-2.1', output)

    def test_permissive_crate_passes(self):
        status, output = self.licence_check('MIT OR Apache-2.0')
        self.assertEqual(status, 0, output)


if __name__ == '__main__':
    unittest.main()
