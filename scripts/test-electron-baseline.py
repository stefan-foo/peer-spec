#!/usr/bin/env python3
"""Exercise read-only Electron baseline capture against disposable Git repositories."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

SCRIPT = Path(__file__).with_name('capture-electron-baseline.py')
spec = importlib.util.spec_from_file_location('electron_baseline', SCRIPT)
baseline = importlib.util.module_from_spec(spec)
spec.loader.exec_module(baseline)


class ElectronBaselineTests(unittest.TestCase):
    """Protect exact source evidence, explicit failures and capture immutability."""

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.repo = self.root / 'repository'
        self.repo.mkdir()
        self.git('init', '-q')
        (self.repo / '.gitignore').write_text('ignored/\n.build/\n')
        (self.repo / 'tracked.md').write_bytes(b'original\n')
        (self.repo / 'deleted.md').write_bytes(b'to remove\n')
        self.commit()

    def git(self, *arguments):
        return subprocess.run(
            ['git', '-c', 'core.hooksPath=/dev/null', '-c', 'user.name=Baseline test',
             '-c', 'user.email=baseline@example.invalid', *arguments],
            cwd=self.repo, check=True, capture_output=True,
        ).stdout

    def commit(self):
        self.git('add', '--all')
        self.git('commit', '-q', '-m', 'Disposable baseline fixture')

    def capture(self, app=None):
        return baseline.collect_baseline(self.repo, app=app, include_toolchains=False)

    def app_fixture(self):
        app = self.repo / '.build' / 'Peer Spec.app'
        contents = {
            'Contents/Info.plist': b'<plist>fixture</plist>\n',
            'Contents/MacOS/PeerSpecApp': b'\x00executable fixture\xff',
            'Contents/Frameworks/libpeer_spec_ffi.dylib': b'\x00ffi fixture\xff',
            'Contents/Resources/renderer/index.html': b'<p>renderer fixture</p>\n',
        }
        for relative, data in contents.items():
            path = app / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        (app / 'Contents/MacOS/PeerSpecApp').chmod(0o755)
        return app, contents

    def snapshot(self, root):
        result = {}
        for path in sorted(root.rglob('*')):
            stat = path.lstat()
            identity = (stat.st_mode, stat.st_mtime_ns)
            if path.is_symlink():
                result[str(path.relative_to(root))] = (*identity, os.readlink(path))
            elif path.is_file():
                result[str(path.relative_to(root))] = (*identity, path.read_bytes())
            else:
                result[str(path.relative_to(root))] = identity
        return result

    def assert_file_bytes(self, record, data, tracked):
        self.assertEqual(record['kind'], 'regular')
        self.assertEqual(record['size_bytes'], len(data))
        self.assertEqual(record['sha256'], hashlib.sha256(data).hexdigest())
        self.assertEqual(record['tracked'], tracked)

    def test_exact_bytes_dirty_status_and_nonignored_paths(self):
        (self.repo / 'tracked.md').write_bytes(b'staged\r\n')
        self.git('add', 'tracked.md')
        dirty = b'\xef\xbb\xbfworking tree\r\n\r\n'
        (self.repo / 'tracked.md').write_bytes(dirty)
        (self.repo / 'deleted.md').unlink()
        untracked = {
            '.hidden.md': b'\xef\xbb\xbfhidden\r\n',
            'space tab\tquote" newline\n雪.bin': b'\x00\xff\r\n\x80',
            'folder/other.md': b'ordinary\n',
        }
        for relative, data in untracked.items():
            path = self.repo / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        ignored = self.repo / 'ignored' / '.hidden-secret'
        ignored.parent.mkdir()
        ignored.write_bytes(b'excluded fixture')

        report = self.capture()
        files = {record['path']: record for record in report['files']}
        self.assert_file_bytes(files['tracked.md'], dirty, tracked=True)
        self.assertEqual(files['deleted.md']['kind'], 'deleted')
        self.assertTrue(files['deleted.md']['tracked'])
        for relative, data in untracked.items():
            self.assert_file_bytes(files[relative], data, tracked=False)
        self.assertFalse(any(path.startswith('ignored/') or path.startswith('.git/') for path in files))

        status = {record['path']: record for record in report['repository']['status']}
        self.assertEqual((status['tracked.md']['index_status'], status['tracked.md']['worktree_status']), ('M', 'M'))
        self.assertEqual(status['deleted.md']['worktree_status'], 'D')
        for relative in untracked:
            self.assertEqual((status[relative]['index_status'], status[relative]['worktree_status']), ('?', '?'))
        self.assertEqual(report['repository']['head'], self.git('rev-parse', 'HEAD').decode().strip())

    def test_staged_rename_and_deletion_keep_exact_paths(self):
        original = 'old name\t雪.md'
        renamed = 'new name\n"雪.md'
        (self.repo / original).write_bytes(b'rename fixture\n')
        self.commit()
        self.git('mv', '--', original, renamed)
        self.git('rm', '-q', '--', 'deleted.md')

        report = self.capture()
        status = {record['path']: record for record in report['repository']['status']}
        self.assertEqual(status[renamed]['index_status'], 'R')
        self.assertEqual(status[renamed]['original_path'], original)
        self.assertEqual(status['deleted.md']['index_status'], 'D')
        files = {record['path']: record for record in report['files']}
        self.assert_file_bytes(files[renamed], b'rename fixture\n', tracked=True)
        self.assertNotIn(original, files)

    def test_symlinks_record_links_without_external_content(self):
        external = self.root / 'external'
        external.mkdir()
        target = external / 'private.bin'
        target.write_bytes(b'external content is not source')
        file_link = self.repo / '.linked-file'
        folder_link = self.repo / 'linked-directory'
        file_link.symlink_to(target)
        folder_link.symlink_to(external, target_is_directory=True)
        self.commit()

        before = {record['path']: record for record in self.capture()['files']}
        target.unlink()
        after = {record['path']: record for record in self.capture()['files']}
        for path, target_path in ((file_link, target), (folder_link, external)):
            relative = path.relative_to(self.repo).as_posix()
            self.assertEqual(before[relative], after[relative])
            self.assertEqual(before[relative]['kind'], 'symlink')
            self.assertEqual(before[relative]['target'], str(target_path))
            self.assertNotIn('sha256', before[relative])
        self.assertFalse(any(path.startswith('linked-directory/') for path in before))

    def test_capture_leaves_source_git_index_and_app_unchanged(self):
        app, contents = self.app_fixture()
        (self.repo / 'tracked.md').write_bytes(b'local edits\r\n')
        self.git('add', 'tracked.md')
        (self.repo / '.untracked').write_bytes(b'preserve me')
        before = self.snapshot(self.repo)

        report = self.capture(app)

        self.assertEqual(self.snapshot(self.repo), before)
        self.assertEqual(Path(report['app']['path']), app)
        app_files = {record['path']: record for record in report['app']['files']}
        for relative, data in contents.items():
            self.assertEqual(app_files[relative]['sha256'], hashlib.sha256(data).hexdigest())
            self.assertEqual(app_files[relative]['size_bytes'], len(data))
        self.assertFalse(any(record['path'].startswith('.build/') for record in report['files']))

    def test_write_is_exclusive_and_preserves_existing_output(self):
        report = self.capture()
        output = self.root / 'baseline.json'
        baseline.write_baseline(report, output)
        self.assertEqual(json.loads(output.read_text()), report)
        before = output.read_bytes()
        with self.assertRaises(FileExistsError):
            baseline.write_baseline(report, output)
        self.assertEqual(output.read_bytes(), before)
        linked_output = self.root / 'linked-baseline.json'
        linked_output.symlink_to(output)
        with self.assertRaises(FileExistsError):
            baseline.write_baseline(report, linked_output)
        self.assertTrue(linked_output.is_symlink())
        self.assertEqual(output.read_bytes(), before)

    def test_invalid_repository_and_missing_app_fail_explicitly(self):
        invalid = self.root / 'not-a-repository'
        invalid.mkdir()
        with self.assertRaises(baseline.BaselineError):
            baseline.collect_baseline(invalid, include_toolchains=False)
        with self.assertRaises(baseline.BaselineError):
            self.capture(self.root / 'missing.app')
        incomplete = self.root / 'incomplete.app'
        incomplete.mkdir()
        with self.assertRaises(baseline.BaselineError):
            self.capture(incomplete)

    def test_cli_reports_failure_without_output_or_overwrite(self):
        output = self.root / 'cli-baseline.json'
        command = [sys.executable, str(SCRIPT), '--repo', str(self.repo),
                   '--output', str(output), '--skip-toolchains']
        failed = subprocess.run(command + ['--app', str(self.root / 'missing.app')], capture_output=True)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn(b'Requested app', failed.stderr)
        self.assertFalse(output.exists())

        success = subprocess.run(command, capture_output=True)
        self.assertEqual(success.returncode, 0, success.stderr.decode())
        original = output.read_bytes()
        failed = subprocess.run(command, capture_output=True)
        self.assertNotEqual(failed.returncode, 0)
        self.assertTrue(failed.stderr)
        self.assertEqual(output.read_bytes(), original)


if __name__ == '__main__':
    unittest.main()
