#!/usr/bin/env python3
"""Regression checks for the release inventory, notices and SBOM (SPEC-008 T5.1)."""
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import shutil
import sys
import tarfile
import tempfile
import unittest

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location('release_inventory', Path(__file__).with_name('release-inventory.py'))
inventory = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = inventory  # dataclasses resolve annotations through the module registry
spec.loader.exec_module(inventory)

MIT_TEXT = 'MIT License\n\nCopyright (c) 2026 Fixture\n\nPermission is hereby granted.\n'
PRODUCT_LICENSE = (inventory.REPO_ROOT / 'LICENSE').read_bytes()
INDEX = 'index.crates.io-0000000000000000'


def crate_bytes(name, version, license_value='MIT', files=None):
    """A `.crate` archive: gzip tar with a Cargo.toml and the given extra top-level files."""
    contents = {'Cargo.toml': f'[package]\nname = "{name}"\nversion = "{version}"\nlicense = "{license_value}"\n'}
    contents.update(files or {})
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode='w:gz') as archive:
        for relative, text in contents.items():
            raw = text.encode('utf-8')
            member = tarfile.TarInfo(f'{name}-{version}/{relative}')
            member.size = len(raw)
            archive.addfile(member, io.BytesIO(raw))
    return buffer.getvalue()


def package(name, version, license_value='MIT', source='registry+https://github.com/rust-lang/crates.io-index'):
    return {'id': f'{name} {version}', 'name': name, 'version': version, 'source': source, 'license': license_value,
            'repository': f'https://example.test/{name}', 'description': f'{name} fixture'}


def metadata_for(packages, members):
    """`cargo metadata` shape; only the package records matter, the shipped set comes from the cargo tree."""
    return {'packages': packages, 'workspace_members': [item['id'] for item in packages if item['id'] in members]}


def tree_for(*lines):
    """`cargo tree -e normal --prefix depth -f "{p}"` output: one `<depth><name> v<version>` per line."""
    return '\n'.join(lines) + '\n'


APP_LINE = '0app v0.1.0 (C:\\workspace\\app)'


class Fixture(unittest.TestCase):
    """A fake Cargo home and lockfile; `crates` maps (name, version) to archive bytes."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.policy = inventory.ReleasePolicy.load()

    def install(self, crates, checksums=None):
        cache = self.root / 'cargo' / 'registry' / 'cache' / INDEX
        cache.mkdir(parents=True, exist_ok=True)
        lines = []
        for (name, version), data in crates.items():
            (cache / f'{name}-{version}.crate').write_bytes(data)
            checksum = (checksums or {}).get((name, version), hashlib.sha256(data).hexdigest())
            lines.append(f'[[package]]\nname = "{name}"\nversion = "{version}"\nchecksum = "{checksum}"\n')
        lock = self.root / 'Cargo.lock'
        lock.write_text('version = 4\n\n' + '\n'.join(lines), encoding='utf-8')
        return self.root / 'cargo', lock

    def rust(self, case, crates, shipped=('app',), checksums=None):
        metadata, tree = case
        home, lock = self.install(crates, checksums)
        return inventory.rust_components(metadata, tree, lock, list(shipped), home, self.policy)


def app_with_dependency(in_normal_tree=True, license_value='MIT'):
    """(metadata, cargo tree) of an app and a dep; a dep outside the normal tree is a build or dev dependency."""
    app = package('app', '0.1.0', source=None)
    dependency = package('dep', '1.0.0', license_value)
    tree = tree_for(APP_LINE, *(['1dep v1.0.0'] if in_normal_tree else []))
    return metadata_for([app, dependency], {'app 0.1.0'}), tree


class RustInventoryTests(Fixture):
    def test_licence_text_comes_from_the_crate_archive(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'LICENSE': MIT_TEXT})}
        workspace, registry, not_shipped, errors = self.rust(app_with_dependency(), crates)
        self.assertEqual(errors, [])
        self.assertEqual([item.name for item in workspace], ['app'])
        self.assertEqual([(item.name, item.provenance) for item in registry], [('dep', 'crate archive license/notice files')])
        self.assertEqual(registry[0].texts, [('LICENSE', MIT_TEXT)])
        self.assertEqual(not_shipped, [])

    def test_archive_that_differs_from_the_lock_checksum_fails(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'LICENSE': MIT_TEXT})}
        _, _, _, errors = self.rust(app_with_dependency(), crates, checksums={('dep', '1.0.0'): '0' * 64})
        self.assertEqual(len(errors), 1)
        self.assertIn('Cargo.lock records', errors[0])

    def test_missing_archive_says_how_to_fetch_it(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'LICENSE': MIT_TEXT})}
        home, lock = self.install(crates)
        next((home / 'registry' / 'cache' / INDEX).glob('*.crate')).unlink()
        metadata, tree = app_with_dependency()
        _, _, _, errors = inventory.rust_components(metadata, tree, lock, ['app'], home, self.policy)
        self.assertTrue(any('cargo fetch --locked' in error for error in errors), errors)

    def test_build_only_crate_is_not_in_the_notices(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'LICENSE': MIT_TEXT})}
        _, registry, not_shipped, errors = self.rust(app_with_dependency(in_normal_tree=False), crates)
        self.assertEqual((errors, registry, not_shipped), ([], [], ['dep 1.0.0']))

    def test_build_only_crate_with_a_build_only_licence_does_not_fail_the_inventory(self):
        # bzip2-1.0.6 is allowed only for build-only crates; outside the normal tree it is left out.
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', 'bzip2-1.0.6', {'LICENSE': MIT_TEXT})}
        _, registry, _, errors = self.rust(app_with_dependency(False, 'bzip2-1.0.6'), crates)
        self.assertEqual((errors, registry), ([], []))
        _, _, _, errors = self.rust(app_with_dependency(True, 'bzip2-1.0.6'), crates)
        self.assertTrue(any('not allowed for a shipped component' in error for error in errors), errors)

    def test_shipped_crate_with_a_rejected_licence_fails(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', 'GPL-3.0-only', {'LICENSE': MIT_TEXT})}
        _, _, _, errors = self.rust(app_with_dependency(True, 'GPL-3.0-only'), crates)
        self.assertTrue(any('GPL-3.0-only' in error for error in errors), errors)

    def test_archive_without_licence_file_needs_a_pinned_fallback(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'README.md': 'dep readme\n'})}
        _, registry, _, errors = self.rust(app_with_dependency(), crates)
        self.assertEqual(registry, [])
        self.assertTrue(any('no [[license-text-fallback]] for dep@1.0.0' in error and 'never invent' in error for error in errors), errors)

    def test_pinned_fallback_uses_the_canonical_text_and_the_archive_readme(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'README.md': 'dep readme\n'})}
        self.policy.fallbacks['dep@1.0.0'] = ['MIT']
        _, registry, _, errors = self.rust(app_with_dependency(), crates)
        self.assertEqual(errors, [])
        self.assertIn('canonical SPDX text', registry[0].provenance)
        self.assertEqual(registry[0].texts, [('MIT (canonical text)', self.policy.texts['MIT'])])
        self.assertEqual(registry[0].readme, ('README.md', 'dep readme\n'))

    def test_fallback_that_does_not_satisfy_the_expression_fails(self):
        crates = {('dep', '1.0.0'): crate_bytes('dep', '1.0.0', 'MIT AND Apache-2.0')}
        self.policy.fallbacks['dep@1.0.0'] = ['MIT']
        _, _, _, errors = self.rust(app_with_dependency(True, 'MIT AND Apache-2.0'), crates)
        self.assertTrue(any('do not satisfy' in error for error in errors), errors)

    def test_registry_outside_the_policy_fails(self):
        metadata, tree = app_with_dependency()
        metadata['packages'][1]['source'] = 'registry+https://example.test/index'
        _, _, _, errors = self.rust((metadata, tree), {})
        self.assertTrue(any('not an allowed registry' in error for error in errors), errors)

    def test_notices_print_a_text_once_and_leave_out_build_only_crates(self):
        crates = {
            ('dep', '1.0.0'): crate_bytes('dep', '1.0.0', files={'LICENSE': MIT_TEXT}),
            ('twin', '2.0.0'): crate_bytes('twin', '2.0.0', files={'LICENSE-MIT': MIT_TEXT}),
            ('gen', '3.0.0'): crate_bytes('gen', '3.0.0', files={'LICENSE': MIT_TEXT}),
        }
        packages = [package('app', '0.1.0', source=None), package('dep', '1.0.0'), package('twin', '2.0.0'), package('gen', '3.0.0')]
        tree = tree_for(APP_LINE, '1dep v1.0.0', '1twin v2.0.0')  # gen is a build dependency
        workspace, registry, _, errors = self.rust((metadata_for(packages, {'app 0.1.0'}), tree), crates)
        self.assertEqual(errors, [])
        model = inventory.Model('x86_64-pc-windows-msvc', 'PeerSpec', '0.1.0', 'lock', PRODUCT_LICENSE,
                                workspace=workspace, rust=registry)
        text = inventory.render_rust_notices(model)
        self.assertIn('BEGIN PACKAGE dep 1.0.0', text)
        self.assertIn('BEGIN PACKAGE twin 2.0.0', text)
        self.assertNotIn('gen 3.0.0', text)
        self.assertEqual(text.count('----- BEGIN TEXT'), 1)


class CargoTreeTests(Fixture):
    def test_features_of_a_build_only_user_do_not_make_a_dependency_ship(self):
        # ureq is shipped without TLS; a build tool's use of ureq with TLS adds webpki-roots to
        # `cargo metadata`'s merged resolve but not to the normal tree of the shipped crate.
        packages = [package('app', '0.1.0', source=None), package('ureq', '3.4.2'),
                    package('webpki-roots', '1.0.9', 'CDLA-Permissive-2.0')]
        metadata = metadata_for(packages, {'app 0.1.0'})
        crates = {('ureq', '3.4.2'): crate_bytes('ureq', '3.4.2', files={'LICENSE': MIT_TEXT})}
        _, registry, not_shipped, errors = self.rust((metadata, tree_for(APP_LINE, '1ureq v3.4.2')), crates)
        self.assertEqual((errors, [item.name for item in registry], not_shipped), ([], ['ureq'], ['webpki-roots 1.0.9']))

    def test_a_repeated_package_keeps_every_parent_edge(self):
        roots, edges = inventory.parse_cargo_tree(tree_for(
            APP_LINE, '1left v1.0.0', '2shared v1.0.0', '3leaf v1.0.0', '1right v1.0.0', '2shared v1.0.0 (*)',
            '1macro v1.0.0 (proc-macro)'))
        self.assertEqual(roots, [('app', '0.1.0')])
        self.assertEqual(edges[('right', '1.0.0')], {('shared', '1.0.0')})
        self.assertEqual(edges[('app', '0.1.0')], {('left', '1.0.0'), ('right', '1.0.0'), ('macro', '1.0.0')})
        self.assertEqual(edges[('shared', '1.0.0')], {('leaf', '1.0.0')})

    def test_each_shipped_crate_is_a_root_of_the_tree(self):
        metadata, _ = app_with_dependency()
        with self.assertRaises(inventory.InventoryError) as raised:
            inventory.shipped_graph(metadata, tree_for('0dep v1.0.0'), ['app'])
        self.assertIn('not the shipped crates', str(raised.exception))

    def test_a_package_unknown_to_cargo_metadata_fails(self):
        metadata, _ = app_with_dependency()
        with self.assertRaises(inventory.InventoryError) as raised:
            inventory.shipped_graph(metadata, tree_for(APP_LINE, '1other v9.9.9'), ['app'])
        self.assertIn('other 9.9.9', str(raised.exception))

    def test_unreadable_tree_output_fails(self):
        with self.assertRaises(inventory.InventoryError):
            inventory.parse_cargo_tree('app 0.1.0\n')


class SbomTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.policy = inventory.ReleasePolicy.load()

    def model(self, target, skip_cef=True):
        release = self.policy.release_target(target)
        model = inventory.Model(target, release['product'], '0.1.0', 'lock', PRODUCT_LICENSE)
        model.workspace = [inventory.Component('cargo', 'peer-spec-core', '0.1.0', inventory.PRODUCT_LICENSE_ID,
                                               purl='pkg:cargo/peer-spec-core@0.1.0')]
        model.root_dependencies = ['pkg:cargo/peer-spec-core@0.1.0']
        model.renderer = inventory.renderer_components(self.policy)
        if release['npm']:
            model.desktop_vendor = inventory.desktop_vendor_components(self.policy)
        model.binary_distributions = inventory.binary_distributions(self.policy, target, None, skip_cef, model)
        model.system_runtimes = inventory.system_runtimes(self.policy, release['os'])
        return model

    def sbom(self, target):
        return inventory.render_sbom(self.model(target), '2026-10-06T00:00:00Z')

    def test_system_runtimes_are_external_not_bundled(self):
        bom = self.sbom('x86_64-unknown-linux-gnu')
        runtimes = {item['name']: item for item in bom['components'] if item['type'] == 'platform'}
        self.assertEqual(set(runtimes), {'WebKitGTK 4.1', 'GTK 3', 'GTK 4'})
        for item in runtimes.values():
            properties = {entry['name']: entry['value'] for entry in item['properties']}
            self.assertEqual((properties['peerspec:bundled'], properties['peerspec:distribution']), ('false', 'external'))
        self.assertEqual(runtimes['GTK 4']['scope'], 'required')
        self.assertEqual(runtimes['WebKitGTK 4.1']['scope'], 'optional')
        self.assertIn(runtimes['GTK 4']['bom-ref'], bom['dependencies'][0]['dependsOn'])

    def test_macos_lists_the_system_webkit_and_no_cef(self):
        bom = self.sbom('aarch64-apple-darwin')
        self.assertEqual([item['name'] for item in bom['components'] if item['type'] == 'platform'], ['WKWebView (WebKit framework)'])
        self.assertEqual([item for item in bom['components'] if item['type'] == 'framework'], [])

    def test_offline_qr_generator_is_in_the_desktop_notices_and_sbom(self):
        model = self.model('aarch64-apple-darwin')
        bom = inventory.render_sbom(model, '2026-12-06T00:00:00Z')
        qr = next(item for item in bom['components'] if item['name'] == 'QR Code generator')
        self.assertEqual(qr['licenses'], [{'expression': 'MIT'}])
        self.assertEqual(qr['version'], '1.8.0')
        self.assertEqual(qr['hashes'][0]['content'], inventory.sha256_hex((inventory.REPO_ROOT / 'vendor/nayuki/qrcodegen.js').read_bytes()))
        self.assertIn(qr['bom-ref'], bom['dependencies'][0]['dependsOn'])
        self.assertIn('Copyright (c) Project Nayuki.', inventory.render_notices(model))

    def test_modified_desktop_vendor_files_block_the_release_inventory(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            inputs = root / 'vendor' / 'nayuki'
            shutil.copytree(inventory.REPO_ROOT / 'vendor' / 'nayuki', inputs)
            for relative in ('qrcodegen.js', 'upstream/qrcodegen.ts', 'LICENSE'):
                file = inputs / relative
                before = file.read_bytes()
                file.write_bytes(before + b' ')
                with self.subTest(relative=relative), self.assertRaisesRegex(inventory.InventoryError, 'SHA-256 mismatch'):
                    inventory.desktop_vendor_components(self.policy, root)
                file.write_bytes(before)

    def test_cef_is_a_shipped_component_on_windows_and_linux(self):
        for target in ('x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu'):
            with self.subTest(target=target):
                frameworks = [item for item in self.sbom(target)['components'] if item['type'] == 'framework']
                self.assertEqual(len(frameworks), 1)
                self.assertIn('chromium-152', frameworks[0]['version'])
                self.assertEqual(frameworks[0]['hashes'][0]['alg'], 'SHA-256')
                self.assertEqual({entry['name']: entry['value'] for entry in frameworks[0]['properties']}['peerspec:class'], 'shipped (binary distribution)')

    def test_document_is_a_consistent_cyclonedx_bom(self):
        bom = self.sbom('x86_64-pc-windows-msvc')
        self.assertEqual((bom['bomFormat'], bom['specVersion'], bom['version']), ('CycloneDX', '1.5', 1))
        self.assertTrue(bom['serialNumber'].startswith('urn:uuid:'))
        refs = [item['bom-ref'] for item in bom['components']]
        self.assertEqual(len(refs), len(set(refs)))
        known = set(refs) | {bom['metadata']['component']['bom-ref']}
        for entry in bom['dependencies']:
            self.assertIn(entry['ref'], known)
            self.assertLessEqual(set(entry['dependsOn']), known)
        properties = {entry['name']: entry['value'] for entry in bom['metadata']['component']['properties']}
        self.assertEqual(properties['peerspec:notices-complete'], 'false')  # --skip-cef-texts

    def test_release_outputs_reproduce_the_first_party_license(self):
        model = self.model('aarch64-apple-darwin')
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            inventory.write_outputs(model, out, {'notices', 'inventory', 'sbom'})
            self.assertEqual((out / 'LICENSE').read_bytes(), PRODUCT_LICENSE)
            release_inventory = json.loads((out / 'inventory.json').read_bytes())
            bom = json.loads((out / 'sbom.cdx.json').read_bytes())
        self.assertEqual(release_inventory['productLicense'], {
            'id': 'LicenseRef-Peer-Spec', 'file': 'LICENSE', 'sha256': hashlib.sha256(PRODUCT_LICENSE).hexdigest(),
        })
        (application_license,) = bom['metadata']['component']['licenses']
        self.assertEqual(application_license['license']['name'], 'LicenseRef-Peer-Spec')
        self.assertEqual(application_license['license']['text']['content'], PRODUCT_LICENSE.decode('utf-8'))
        crate = next(item for item in bom['components'] if item['name'] == 'peer-spec-core')
        self.assertEqual(crate['licenses'], [{'license': {'name': 'LicenseRef-Peer-Spec'}}])

    def test_cef_notice_files_are_required_unless_skipped(self):
        with tempfile.TemporaryDirectory() as directory:
            model = inventory.Model('x86_64-pc-windows-msvc', 'PeerSpec', '0.1.0', 'lock', PRODUCT_LICENSE)
            with self.assertRaises(inventory.InventoryError) as raised:
                inventory.binary_distributions(self.policy, 'x86_64-pc-windows-msvc', Path(directory), False, model)
            self.assertIn('--skip-cef-texts', str(raised.exception))
            (Path(directory) / 'LICENSE.txt').write_text('CEF licence\n', encoding='utf-8')
            (Path(directory) / 'CREDITS.html').write_text('<html></html>', encoding='utf-8')
            (component,) = inventory.binary_distributions(self.policy, 'x86_64-pc-windows-msvc', Path(directory), False, model)
        self.assertEqual(component.texts, [('LICENSE.txt', 'CEF licence\n')])
        self.assertEqual(list(model.cef_notice_files), ['CREDITS.html'])
        self.assertTrue(model.complete)


class RendererTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.copy = Path(directory.name) / 'renderer'
        shutil.copytree(inventory.RENDERER_DIR, self.copy)
        self.policy = inventory.ReleasePolicy.load()

    def edit_manifest(self, change):
        path = self.copy / 'manifest.json'
        manifest = json.loads(path.read_text(encoding='utf-8'))
        change(manifest)
        path.write_text(json.dumps(manifest), encoding='utf-8')

    def test_the_vendored_renderer_verifies(self):
        self.assertEqual(inventory.verify_renderer(self.policy), [])
        self.assertEqual(inventory.verify_renderer(self.policy, self.copy), [])

    def test_manifest_hash_mismatch_fails(self):
        self.edit_manifest(lambda manifest: manifest['resources'].update({'vendor/mermaid.js': '0' * 64}))
        errors = inventory.verify_renderer(self.policy, self.copy)
        self.assertTrue(any('SHA-256 mismatch for vendor/mermaid.js' in error for error in errors), errors)

    def test_changed_resource_fails(self):
        with open(self.copy / 'vendor' / 'dompurify.js', 'ab') as file:
            file.write(b'\n// tampered\n')
        errors = inventory.verify_renderer(self.policy, self.copy)
        self.assertTrue(any('dompurify.js' in error and 'mismatch' in error for error in errors), errors)

    def test_version_drift_from_the_audited_pin_fails(self):
        self.edit_manifest(lambda manifest: manifest['versions'].update({'mermaid': '11.18.0'}))
        errors = inventory.verify_renderer(self.policy, self.copy)
        self.assertTrue(any('audited pin is 11.17.2' in error for error in errors), errors)

    def test_file_missing_from_the_manifest_fails(self):
        (self.copy / 'vendor' / 'extra.js').write_text('// not audited\n', encoding='utf-8')
        errors = inventory.verify_renderer(self.policy, self.copy)
        self.assertTrue(any('vendor/extra.js is not in the manifest' in error for error in errors), errors)

    def test_missing_licence_notice_fails(self):
        (self.copy / 'licenses' / 'khroma-license').unlink()
        errors = inventory.verify_renderer(self.policy, self.copy)
        self.assertTrue(any('khroma-license' in error for error in errors), errors)


class NpmTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def project(self, packages, licenses=None):
        lock = {'lockfileVersion': 3, 'packages': {'': {'dependencies': {'shipped': '1.0.0'}}, **packages}}
        (self.root / 'package-lock.json').write_text(json.dumps(lock), encoding='utf-8')
        for key, package in packages.items():
            directory = self.root / key
            directory.mkdir(parents=True)
            (directory / 'package.json').write_text(json.dumps({'name': key.rsplit('node_modules/', 1)[-1], 'version': package['version']}), encoding='utf-8')
            if (licenses or {}).get(key, True):
                (directory / 'LICENSE').write_text(MIT_TEXT, encoding='utf-8')
        return self.root / 'package-lock.json', self.root / 'node_modules'

    def test_only_production_packages_for_the_target_ship(self):
        lock, modules = self.project({
            'node_modules/shipped': {'version': '1.0.0', 'license': 'MIT', 'integrity': 'sha512-AAAA'},
            'node_modules/tool': {'version': '1.0.0', 'license': 'MIT', 'dev': True},
            'node_modules/native-win': {'version': '1.0.0', 'license': 'MIT', 'optional': True, 'os': ['win32'], 'cpu': ['x64']},
            'node_modules/native-mac': {'version': '1.0.0', 'license': 'MIT', 'optional': True, 'os': ['darwin']},
        })
        windows = inventory.npm_components(lock, modules, 'windows', 'x86_64')
        linux = inventory.npm_components(lock, modules, 'linux', 'x86_64')
        self.assertEqual([item.name for item in windows], ['native-win', 'shipped'])
        self.assertEqual([item.name for item in linux], ['shipped'])
        self.assertEqual(windows[1].checksum[0], 'SHA-512')

    def test_package_without_a_licence_file_fails(self):
        lock, modules = self.project({'node_modules/shipped': {'version': '1.0.0', 'license': 'MIT'}}, {'node_modules/shipped': False})
        with self.assertRaises(inventory.InventoryError) as raised:
            inventory.npm_components(lock, modules, 'linux', 'x86_64')
        self.assertIn('no licence file', str(raised.exception))

    def test_missing_install_says_how_to_install(self):
        lock, modules = self.project({'node_modules/shipped': {'version': '1.0.0', 'license': 'MIT'}})
        shutil.rmtree(self.root / 'node_modules')
        with self.assertRaises(inventory.InventoryError) as raised:
            inventory.npm_components(lock, modules, 'linux', 'x86_64')
        self.assertIn('npm ci --ignore-scripts', str(raised.exception))


class PolicyTests(unittest.TestCase):
    def test_every_target_is_defined_and_pins_canonical_texts(self):
        policy = inventory.ReleasePolicy.load()
        for target in ('x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu', 'aarch64-apple-darwin'):
            self.assertIn('shipped-crates', policy.release_target(target))
        with self.assertRaises(inventory.InventoryError):
            policy.release_target('riscv64-unknown-none')

    def test_a_changed_canonical_text_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'supply-chain').mkdir()
            shutil.copytree(inventory.REPO_ROOT / 'supply-chain' / 'license-texts', root / 'supply-chain' / 'license-texts')
            shutil.copyfile(inventory.POLICY_PATH, root / 'supply-chain' / 'policy.toml')
            shutil.copyfile(inventory.REPO_ROOT / 'supply-chain' / 'approvals.toml', root / 'supply-chain' / 'approvals.toml')
            self.assertIsNotNone(inventory.ReleasePolicy.load(root / 'supply-chain' / 'policy.toml', root))
            with open(root / 'supply-chain' / 'license-texts' / 'MIT.txt', 'a', encoding='utf-8') as file:
                file.write('Altered.\n')
            with self.assertRaises(inventory.InventoryError) as raised:
                inventory.ReleasePolicy.load(root / 'supply-chain' / 'policy.toml', root)
            self.assertIn('MIT.txt', str(raised.exception))


if __name__ == '__main__':
    unittest.main()
