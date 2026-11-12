#!/usr/bin/env python3
"""Check that background-install preflight refuses unsafe input before side effects."""
import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('install-windows.ps1')


class InstallPreflightTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.installer = self.root / 'not-an-installer.exe'
        self.installer.write_bytes(b'never execute this fixture')
        self.checksum = hashlib.sha256(self.installer.read_bytes()).hexdigest()
        self.destination = self.root / 'Peer Spec'
        self.destination.mkdir()
        (self.destination / 'peer-spec-desktop.exe').write_bytes(b'existing installation')

    def run_install(self, *extra, checksum=None, destination=None):
        result = subprocess.run([
            'pwsh', '-NoProfile', '-File', str(SCRIPT),
            '-Installer', str(self.installer), '-InstallerSha256', checksum or self.checksum,
            '-InstallDirectory', str(destination or self.destination), *extra,
        ], text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual((self.destination / 'peer-spec-desktop.exe').read_bytes(), b'existing installation')
        return result.stdout + result.stderr

    def test_wrong_hash_never_executes_the_file(self):
        self.assertIn('Checksum mismatch', self.run_install(checksum='0' * 64))

    def test_relative_destination_is_refused(self):
        self.assertIn('must be an absolute path', self.run_install(destination='relative'))

    def test_missing_installation_is_not_created(self):
        absent = self.root / 'absent'
        self.assertIn('not an existing Peer Spec installation', self.run_install(destination=absent))
        self.assertFalse(absent.exists())

    def test_package_without_its_approved_hash_is_refused(self):
        self.assertIn('one matching SHA-256', self.run_install('-PluginPackage', str(self.root / 'plugin.zip')))


if __name__ == '__main__':
    unittest.main()
