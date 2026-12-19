#!/usr/bin/env python3
"""Exercise packaging with simulated build and signing tools in a temporary checkout."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).with_name('package-windows.ps1')
SITE = 'https://downloads.example.com'
THUMBPRINT = '1234567890ABCDEF1234567890ABCDEF12345678'
TIMESTAMP = 'http://time.example.com/rfc3161'
VERSION = '1.2.3'
INSTALLER = f'PeerSpec_{VERSION}_x64-setup.exe'

# The build environment is already a script boundary. Keep it entirely inside the temporary
# checkout, with the same artifact paths as the real commands and no access to signing keys.
WINDOWS_BUILD_STUB = r'''
$ErrorActionPreference = 'Stop'
$Repo = Split-Path -Parent $PSScriptRoot
$Target = 'x86_64-pc-windows-msvc'
$CefDir = Join-Path $Repo 'cef'
$env:CARGO_TARGET_DIR = Join-Path $Repo 'target'
$buildTrace = Join-Path $Repo 'build-trace.txt'
$feedTrace = Join-Path $Repo 'feed-args.json'
function Step([string] $Message) {}
function Fail([string] $Message) { throw $Message }
function Initialize-WindowsBuildEnvironment { Add-Content $buildTrace 'build' }
function Build-DesktopFrontend([switch] $Skip) {}
function Invoke-Checked([string] $Description, [scriptblock] $Command) { & $Command }
function cargo {
    New-Item -Force -ItemType Directory (Join-Path $env:CARGO_TARGET_DIR 'release') | Out-Null
    Set-Content (Join-Path $env:CARGO_TARGET_DIR 'release/peer-spec-probe.exe') 'probe'
}
function node {
    $bundle = Join-Path $env:CARGO_TARGET_DIR 'release/bundle/nsis'
    New-Item -Force -ItemType Directory $bundle | Out-Null
    Set-Content (Join-Path $bundle $env:PACKAGING_TEST_INSTALLER) 'installer'
    Set-Content (Join-Path $Repo 'tauri-args.json') (ConvertTo-Json -InputObject @($args))
}
function Get-AuthenticodeSignature([string] $LiteralPath) {
    Add-Content $buildTrace 'authenticode'
    Set-Content (Join-Path $Repo 'authenticode-path.txt') $LiteralPath
    $result = @{
        Status = 'Valid'
        SignatureType = 'Authenticode'
        SignerCertificate = @{ Thumbprint = $env:PACKAGING_TEST_THUMBPRINT }
        TimeStamperCertificate = 'timestamp'
    }
    switch ($env:PACKAGING_TEST_FAILURE) {
        'untrusted' { $result.Status = 'NotTrusted' }
        'catalog' { $result.SignatureType = 'Catalog' }
        'wrong signer' { $result.SignerCertificate.Thumbprint = '0' * 40 }
        'no timestamp' { $result.TimeStamperCertificate = $null }
    }
    return $result
}
function python {
    switch ($args[0]) {
        'scripts/release-inventory.py' {
            $output = $args[$args.IndexOf('--out') + 1]
            New-Item -Force -ItemType Directory (Join-Path $output 'cef') | Out-Null
            foreach ($file in 'LICENSE', 'THIRD_PARTY_NOTICES.txt', 'RUST_NOTICES.txt', 'sbom.cdx.json', 'cef/CREDITS.html') {
                Set-Content (Join-Path $output $file) 'notice'
            }
        }
        'scripts/update-feed.py' {
            Add-Content $buildTrace $args[1]
            if ($args[1] -eq 'verify') {
                if ($env:PACKAGING_TEST_FAILURE -eq 'updater verification') { throw 'Invalid updater signature' }
                return
            }
            Set-Content $feedTrace (ConvertTo-Json -InputObject @($args))
            $output = $args[$args.IndexOf('--out') + 1]
            $installer = $args[$args.IndexOf('--installer') + 1]
            New-Item -Force -ItemType Directory $output | Out-Null
            if ((Split-Path -Parent $installer) -ne $output) {
                Copy-Item -LiteralPath $installer -Destination $output
            }
            Set-Content (Join-Path $output "$(Split-Path -Leaf $installer).sig") 'signature'
            Set-Content (Join-Path $output 'latest.json') '{}'
        }
        default { throw "Unexpected Python command: $($args[0])" }
    }
}
'''


class WindowsPackagingTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.output = self.root / '.build/release/x86_64-pc-windows-msvc'
        self.candidate = self.output / 'public-update-feed' / VERSION
        self.trace = self.root / 'build-trace.txt'
        self.script = self.root / 'scripts' / SCRIPT.name
        self.write('scripts/windows-build-environment.ps1', WINDOWS_BUILD_STUB)
        shutil.copyfile(SCRIPT, self.script)
        self.write('crates/peer-spec-desktop/Cargo.toml', f'[package]\nversion = "{VERSION}"\n')
        self.write('crates/peer-spec-desktop/tauri.conf.json', '{"plugins":{"updater":{"endpoints":[]}}}')
        self.write('desktop/node_modules/@tauri-apps/cli/tauri.js', '// fixture')
        self.write('tools/cef-fetch/cef-archives.json', '''{
            "cef_version": "1.0.0", "archives": {"x86_64-pc-windows-msvc": {"directory": "fixture"}}
        }''')

    def write(self, name, value):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value, encoding='utf-8')

    def run_package(self, *args, failure=None):
        env = os.environ.copy()
        env['PACKAGING_TEST_THUMBPRINT'] = THUMBPRINT
        env['PACKAGING_TEST_INSTALLER'] = INSTALLER
        env['PACKAGING_TEST_FAILURE'] = failure or ''
        env['TAURI_SIGNING_PRIVATE_KEY'] = 'presence only. The Python stub never reads this.'
        env.pop('TAURI_SIGNING_PRIVATE_KEY_PASSWORD', None)
        return subprocess.run(['pwsh', '-NoProfile', '-File', str(self.script), '-SkipFrontend', *args],
                              cwd=self.root, env=env, text=True, capture_output=True)

    def run_public(self, site=SITE, thumbprint=THUMBPRINT, timestamp=TIMESTAMP, **kwargs):
        return self.run_package('-PublicSiteUrl', site, '-CertificateThumbprint', thumbprint,
                                '-TimestampUrl', timestamp, **kwargs)

    def assert_refused(self, result, message):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr + result.stdout)

    def test_public_inputs_are_validated_before_build(self):
        self.assert_refused(self.run_package('-PublicSiteUrl', SITE), 'Public packaging requires')
        self.assert_refused(self.run_package('-PublicSiteUrl', SITE, '-CertificateThumbprint', THUMBPRINT,
                                             '-TimestampUrl', TIMESTAMP, '-UpdateBaseUrl', SITE), 'internal builds')
        for site in ('http://downloads.example.com', SITE + '/foo/..', SITE + '?', SITE + '#',
                     'https://user@downloads.example.com', 'https://downloads.example.com:99999'):
            with self.subTest(site=site):
                self.assert_refused(self.run_public(site=site), 'must be an HTTPS origin')
        self.assert_refused(self.run_public(thumbprint='123'), '40 hexadecimal digits')
        self.assert_refused(self.run_public(timestamp='file:///tmp/foo'), 'HTTP or HTTPS RFC 3161')
        self.assertFalse(self.trace.exists())

    def test_public_overlay_and_feed_are_prepared_for_the_same_site_and_version(self):
        result = self.run_public(site=SITE + '/')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(str(self.candidate), result.stdout)
        self.assertEqual(self.trace.read_text().splitlines(), ['build', 'authenticode', 'feed', 'verify'])
        tauri_args = json.loads((self.root / 'tauri-args.json').read_text())
        overlay = json.loads(Path(tauri_args[-1]).read_text())
        self.assertEqual(tauri_args[-2], '--config')
        self.assertEqual(overlay['version'], VERSION)
        self.assertEqual(overlay['plugins']['updater'], {'endpoints': [f'{SITE}/releases/latest.json']})
        self.assertEqual(overlay['bundle']['windows'], {
            'certificateThumbprint': THUMBPRINT, 'digestAlgorithm': 'sha256',
            'timestampUrl': TIMESTAMP, 'tsp': True,
        })
        feed_args = json.loads((self.root / 'feed-args.json').read_text())
        self.assertIn('--require-pinned-key', feed_args)
        self.assertEqual(feed_args[feed_args.index('--base-url') + 1], f'{SITE}/releases/{VERSION}')
        self.assertEqual(feed_args[feed_args.index('--installer') + 1],
                         (self.root / 'authenticode-path.txt').read_text().strip())
        self.assertEqual({p.name for p in self.candidate.iterdir()}, {INSTALLER, INSTALLER + '.sig', 'latest.json'})
        self.assert_refused(self.run_public(), 'Public feed already prepared')

    def test_public_signing_failures_leave_no_prepared_feed(self):
        for failure, message in (('untrusted', 'trusted Authenticode'), ('wrong signer', 'signer does not match'),
                                 ('catalog', 'trusted Authenticode'), ('no timestamp', 'no verified timestamp')):
            with self.subTest(failure=failure):
                self.trace.unlink(missing_ok=True)
                self.assert_refused(self.run_public(failure=failure), message)
                self.assertEqual(self.trace.read_text().splitlines(), ['build', 'authenticode'])
                self.assertFalse(self.candidate.exists())
        self.assert_refused(self.run_public(failure='updater verification'), 'Invalid updater signature')
        self.assertFalse(self.candidate.exists())
        self.assertEqual(list((self.output / 'stage').glob('public-update-feed-*')), [])

    def test_internal_feed_keeps_its_unsigned_name_and_local_url(self):
        result = self.run_package()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.trace.read_text().splitlines(), ['build', 'feed'])
        feed_args = json.loads((self.root / 'feed-args.json').read_text())
        self.assertNotIn('--require-pinned-key', feed_args)
        self.assertEqual(feed_args[feed_args.index('--base-url') + 1], 'http://127.0.0.1:8787/')
        self.assertTrue((self.output / 'update-feed' / INSTALLER.replace('-setup.exe', '-unsigned-internal-setup.exe')).is_file())
        self.assertFalse(self.candidate.exists())


if __name__ == '__main__':
    unittest.main()
