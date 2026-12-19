#!/usr/bin/env python3
"""Regression checks for update feed signing and verification (SPEC-013 D6, REQ-261)."""
import base64
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location('update_feed', Path(__file__).with_name('update-feed.py'))
feed = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = feed  # dataclasses resolve annotations through the module registry
spec.loader.exec_module(feed)

FIXTURES = Path(__file__).with_name('fixtures') / 'update-feed'
FIXTURE_PASSWORD = 'fixture-password'
INSTALLER_NAME = 'PeerSpec_0.1.0_x64-unsigned-setup.exe'


def public_key_text(key):
    """The base64 public key as `plugins.updater.pubkey` pins it."""
    key_id = ''.join(f'{byte:02X}' for byte in reversed(key.key_number))
    text = f'untrusted comment: minisign public key: {key_id}\n' + base64.b64encode(b'Ed' + key.key_number + key.public).decode() + '\n'
    return base64.b64encode(text.encode()).decode()


class Ed25519Tests(unittest.TestCase):
    """RFC 8032 section 7.1, tests 1 and 2."""

    def check(self, seed, public, message, signature):
        seed, public, message, signature = (bytes.fromhex(value) for value in (seed, public, message, signature))
        self.assertEqual(feed.ed25519_public_key(seed), public)
        self.assertEqual(feed.ed25519_sign(seed, message), signature)
        self.assertTrue(feed.ed25519_verify(public, message, signature))
        self.assertFalse(feed.ed25519_verify(public, message + b'x', signature))

    def test_empty_message(self):
        self.check(
            '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60',
            'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a',
            '',
            'e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155'
            '5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b',
        )

    def test_one_byte_message(self):
        self.check(
            '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb',
            '3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c',
            '72',
            '92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da'
            '085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00',
        )


class FixtureKeyTests(unittest.TestCase):
    """Uses the Tauri CLI's own key and signature in fixtures/update-feed (a throwaway test key)."""

    @classmethod
    def setUpClass(cls):
        cls.key_text = (FIXTURES / 'test.key').read_text(encoding='utf-8')
        cls.key = feed.decrypt_secret_key(cls.key_text, FIXTURE_PASSWORD)
        cls.public = feed.decode_public_key((FIXTURES / 'test.key.pub').read_text(encoding='utf-8'))

    def setUp(self):
        self.directory = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.directory, ignore_errors=True)
        self.installer = self.directory / INSTALLER_NAME
        self.installer.write_bytes(b'MZ installer bytes ' * 1000)

    def test_decrypted_key_matches_the_public_key_file(self):
        self.assertEqual(self.key.public, self.public.public)
        self.assertEqual(self.key.key_number, self.public.key_number)
        self.assertEqual(public_key_text(self.key), (FIXTURES / 'test.key.pub').read_text(encoding='utf-8').strip())

    def test_wrong_password_is_refused_clearly(self):
        with self.assertRaises(feed.UpdateFeedError) as raised:
            feed.decrypt_secret_key(self.key_text, 'not-the-password')
        self.assertIn('wrong password or not a Tauri updater key', str(raised.exception))

    def test_something_that_is_not_a_key_is_refused(self):
        with self.assertRaises(feed.UpdateFeedError):
            feed.decrypt_secret_key(base64.b64encode(b'hello\nworld\n').decode(), '')

    def test_signature_made_by_the_tauri_cli_verifies(self):
        payload = FIXTURES / 'payload.bin'
        signature = (FIXTURES / 'payload.bin.sig').read_text(encoding='utf-8')
        comment = feed.verify_file(payload, signature, self.public)
        self.assertIn('file:payload.bin', comment)
        with self.assertRaises(feed.UpdateFeedError):
            feed.verify_file(payload, signature, self.public, expected_version='1.0.0')

    def test_sign_then_verify_records_the_version(self):
        signature = feed.sign_file(self.installer, '0.1.0', self.key, timestamp=1_700_000_000)
        comment = feed.verify_file(self.installer, signature, self.public, expected_version='0.1.0')
        self.assertEqual(comment, f'timestamp:1700000000\tfile:{INSTALLER_NAME}\tversion:0.1.0')
        self.assertEqual(feed.signed_version(comment), '0.1.0')

    def test_signature_text_has_the_cli_layout(self):
        text = base64.b64decode(feed.sign_file(self.installer, '0.1.0', self.key)).decode()
        self.assertTrue(text.startswith('untrusted comment: signature from tauri secret key\n'))
        self.assertEqual(len(text.splitlines()), 4)
        self.assertEqual(len(base64.b64decode(text.splitlines()[1])), 74)

    def test_a_different_version_is_refused(self):
        signature = feed.sign_file(self.installer, '0.1.0', self.key)
        with self.assertRaises(feed.UpdateFeedError) as raised:
            feed.verify_file(self.installer, signature, self.public, expected_version='0.2.0')
        self.assertIn('0.1.0', str(raised.exception))

    def test_a_tampered_file_is_refused(self):
        signature = feed.sign_file(self.installer, '0.1.0', self.key)
        self.installer.write_bytes(self.installer.read_bytes() + b'!')
        with self.assertRaises(feed.UpdateFeedError):
            feed.verify_file(self.installer, signature, self.public)

    def test_a_tampered_trusted_comment_is_refused(self):
        signature = feed.sign_file(self.installer, '0.1.0', self.key)
        text = base64.b64decode(signature).decode().replace('version:0.1.0', 'version:9.9.9')
        forged = base64.b64encode(text.encode()).decode()
        with self.assertRaises(feed.UpdateFeedError) as raised:
            feed.verify_file(self.installer, forged, self.public, expected_version='9.9.9')
        self.assertIn('trusted comment', str(raised.exception))

    def test_another_key_is_refused(self):
        signature = feed.sign_file(self.installer, '0.1.0', self.key)
        other = feed.PublicKey(key_number=b'\x00' * 8, public=self.public.public)
        with self.assertRaises(feed.UpdateFeedError):
            feed.verify_file(self.installer, signature, other)

    def test_file_names_with_a_tab_or_line_break_are_refused(self):
        # Windows cannot create such a file, so the name alone is checked (before the file is read).
        with self.assertRaises(feed.UpdateFeedError):
            feed.sign_file(Path('bad\tname.exe'), '0.1.0', self.key)

    def test_a_version_that_is_not_semantic_is_refused(self):
        with self.assertRaises(feed.UpdateFeedError):
            feed.sign_file(self.installer, '0.1\tx', self.key)

    def write_feed(self, version='0.1.0', notes='First notes', platform='windows-x86_64', installer=None):
        return feed.write_feed(installer or self.installer, version, self.directory / 'out', 'https://example.test/releases/',
                               notes, platform, self.key)

    def test_feed_writes_both_windows_keys_with_an_encoded_url(self):
        installer, signature_path, manifest_path = self.write_feed()
        manifest = json.loads(manifest_path.read_text(encoding='utf-8'))
        self.assertEqual(manifest['version'], '0.1.0')
        self.assertEqual(manifest['notes'], 'First notes')
        self.assertRegex(manifest['pub_date'], r'^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$')
        expected = {
            'url': 'https://example.test/releases/PeerSpec_0.1.0_x64-unsigned-setup.exe',
            'signature': signature_path.read_text(encoding='utf-8'),
        }
        self.assertEqual(manifest['platforms'], {'windows-x86_64-nsis': expected, 'windows-x86_64': expected})
        self.assertEqual(installer.read_bytes(), self.installer.read_bytes())
        feed.verify_file(installer, expected['signature'], self.public, expected_version='0.1.0')

    def test_feed_keeps_other_platforms_of_the_same_version_and_replaces_other_versions(self):
        _, _, manifest_path = self.write_feed()
        manifest = json.loads(manifest_path.read_text(encoding='utf-8'))
        manifest['platforms']['linux-x86_64'] = {'url': 'https://example.test/x.deb', 'signature': 'abc'}
        manifest_path.write_text(json.dumps(manifest), encoding='utf-8')

        self.write_feed(notes=None)
        merged = json.loads(manifest_path.read_text(encoding='utf-8'))
        self.assertIn('linux-x86_64', merged['platforms'])
        self.assertEqual(merged['notes'], 'First notes')

        newer = self.directory / 'PeerSpec_0.2.0_x64-unsigned-setup.exe'
        newer.write_bytes(b'newer installer')
        self.write_feed(version='0.2.0', notes='Second notes', installer=newer)
        replaced = json.loads(manifest_path.read_text(encoding='utf-8'))
        self.assertEqual(replaced['version'], '0.2.0')
        self.assertEqual(replaced['notes'], 'Second notes')
        self.assertEqual(set(replaced['platforms']), {'windows-x86_64-nsis', 'windows-x86_64'})
        self.assertTrue((self.directory / 'out' / INSTALLER_NAME).is_file(), 'older installers stay in the folder')

    def test_feed_refuses_a_base_url_without_a_scheme(self):
        with self.assertRaises(feed.UpdateFeedError):
            feed.write_feed(self.installer, '0.1.0', self.directory / 'out', 'example.test/', None, 'windows-x86_64', self.key)

    def public_feed(self, version, name='PeerSpec x64-setup.exe'):
        source = self.directory / name
        source.write_bytes(b'public release fixture ' + version.encode())
        return feed.write_feed(source, version, self.directory / 'stage',
                               'https://example.test/releases/' + version, 'New release',
                               'windows-x86_64', self.key)

    def promote(self):
        return feed.publish_release(self.directory / 'stage', self.directory / 'www' / 'releases',
                                    'https://example.test', self.public)

    def test_publication_keeps_versioned_bytes_and_retries_safely(self):
        first, _, first_manifest = self.public_feed('1.2.0')
        latest = self.promote()
        self.assertEqual(latest.read_bytes(), first_manifest.read_bytes())
        self.assertEqual(self.promote(), latest)
        first_bytes = first.read_bytes()
        second, _, _ = self.public_feed('1.10.0')
        self.promote()
        self.assertEqual(json.loads(latest.read_bytes())['version'], '1.10.0')
        self.assertEqual((latest.parent / '1.2.0' / first.name).read_bytes(), first_bytes)
        self.assertEqual((latest.parent / '1.10.0' / second.name).read_bytes(), second.read_bytes())
        self.public_feed('1.3.0')
        with self.assertRaisesRegex(feed.UpdateFeedError, 'higher version'):
            self.promote()
        self.assertEqual(json.loads(latest.read_bytes())['version'], '1.10.0')

    def test_tampering_and_competing_publishers_leave_the_active_release_usable(self):
        self.public_feed('1.0.0')
        latest = self.promote()
        before = latest.read_bytes()
        installer, _, _ = self.public_feed('1.1.0')
        installer.write_bytes(b'tampered')
        with self.assertRaisesRegex(feed.UpdateFeedError, 'signature'):
            self.promote()
        self.assertFalse((latest.parent / '1.1.0').exists())
        lock = latest.parent / '.publishing'
        lock.mkdir()
        with self.assertRaisesRegex(feed.UpdateFeedError, 'publication is active'):
            self.promote()
        self.assertTrue(lock.is_dir())
        self.assertEqual(latest.read_bytes(), before)

    def test_only_the_configured_public_origin_and_public_installer_are_accepted(self):
        for name in (INSTALLER_NAME, INSTALLER_NAME.replace('-unsigned-', '-unsigned-internal-')):
            with self.subTest(name=name):
                self.public_feed('1.0.0', name=name)
                with self.assertRaisesRegex(feed.UpdateFeedError, 'Unsigned builds'):
                    self.promote()
        installer, _, manifest_path = self.public_feed('1.0.0')
        manifest = json.loads(manifest_path.read_bytes())
        for target in manifest['platforms'].values():
            target['url'] = 'https://other.example/releases/1.0.0/' + feed.urllib.parse.quote(installer.name)
        manifest_path.write_text(json.dumps(manifest), encoding='utf-8')
        with self.assertRaisesRegex(feed.UpdateFeedError, 'versioned release URL'):
            self.promote()

    def test_retry_after_manifest_replacement_failed(self):
        installer, _, _ = self.public_feed('1.0.0')
        with mock.patch.object(feed.os, 'replace', side_effect=OSError('simulated interruption')):
            with self.assertRaises(OSError):
                self.promote()
        releases = self.directory / 'www' / 'releases'
        self.assertTrue((releases / '1.0.0' / installer.name).is_file())
        self.assertFalse((releases / 'latest.json').exists())
        self.assertTrue(self.promote().is_file())

    def test_unreadable_desktop_metadata_cannot_replace_a_working_manifest(self):
        self.public_feed('1.0.0')
        latest = self.promote()
        original = latest.read_bytes()
        _, _, candidate = self.public_feed('1.1.0')
        metadata = json.loads(candidate.read_bytes())
        for change in ({'pub_date': '2026-02-31'}, {'pub_date': '2026-1-17T1:10:09Z'}, {'name': '2.0.0'}):
            with self.subTest(change=change):
                candidate.write_text(json.dumps(metadata | change), encoding='utf-8')
                with self.assertRaises(feed.UpdateFeedError):
                    self.promote()
                self.assertEqual(latest.read_bytes(), original)

    def run_cli(self, *arguments):
        out, err = io.StringIO(), io.StringIO()
        environment = {feed.KEY_ENVIRONMENT: str(FIXTURES / 'test.key'), feed.PASSWORD_ENVIRONMENT: FIXTURE_PASSWORD}
        with mock.patch.dict(os.environ, environment), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = feed.main(list(arguments))
        return code, out.getvalue(), err.getvalue()

    def test_command_line_signs_and_verifies_with_exit_codes(self):
        public_key = (FIXTURES / 'test.key.pub').read_text(encoding='utf-8').strip()
        code, _, _ = self.run_cli('sign', '--installer', str(self.installer), '--version', '0.1.0')
        self.assertEqual(code, 0)
        signature = str(self.installer) + '.sig'
        verify = ['verify', '--file', str(self.installer), '--signature', signature, '--public-key', public_key]
        self.assertEqual(self.run_cli(*verify, '--version', '0.1.0')[0], 0)
        code, _, error = self.run_cli(*verify, '--version', '0.2.0')
        self.assertEqual(code, 1)
        self.assertIn('0.1.0', error)

    def test_command_line_feed_reads_the_key_from_the_environment(self):
        out = self.directory / 'feed'
        code, output, _ = self.run_cli('feed', '--installer', str(self.installer), '--version', '0.1.0', '--out', str(out),
                                       '--base-url', 'http://127.0.0.1:8787/')
        self.assertEqual(code, 0)
        self.assertTrue((out / 'latest.json').is_file())
        self.assertNotIn(FIXTURE_PASSWORD, output)

    def test_public_feed_refuses_wrong_signing_key_before_writing(self):
        out = self.directory / 'public-feed'
        arguments = ['feed', '--installer', str(self.installer), '--version', '1.0.0',
                     '--out', str(out), '--base-url', 'https://example.test/releases/1.0.0',
                     '--require-pinned-key']
        code, _, error = self.run_cli(*arguments)
        self.assertEqual(code, 1)
        self.assertIn('pinned', error)
        self.assertFalse(out.exists())
        with mock.patch.object(feed, 'public_key_from_config', return_value=self.public):
            self.assertEqual(self.run_cli(*arguments)[0], 0)

    def test_missing_key_is_reported(self):
        with mock.patch.object(feed, 'DEFAULT_KEY_PATH', self.directory / 'none.key'), \
                mock.patch.dict(os.environ, {}, clear=False):
            os.environ.pop(feed.KEY_ENVIRONMENT, None)
            with self.assertRaises(feed.UpdateFeedError) as raised:
                feed.load_key_text(None)
        self.assertIn('No updater key', str(raised.exception))


class PinnedConfigTests(unittest.TestCase):
    def test_the_pinned_public_key_is_readable(self):
        key = feed.public_key_from_config(feed.DESKTOP_CONFIG)
        self.assertEqual(len(key.key_number), 8)
        self.assertEqual(len(key.public), 32)


if __name__ == '__main__':
    unittest.main()
