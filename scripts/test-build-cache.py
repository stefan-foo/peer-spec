#!/usr/bin/env python3
"""Regression checks for build reuse, invalidation and failed compilation."""
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location('build_cache', Path(__file__).with_name('build-cache.py'))
cache = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cache)


class BuildCacheTests(unittest.TestCase):
    """Exercise the cache against real disposable build commands and files."""

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        root = Path(self.directory.name)
        self.source = root / 'source'
        self.source.write_text('first')
        self.output = root / 'output'
        self.counter = root / 'counter'
        self.key = root / 'cache.json'
        self.command = [sys.executable, '-c', (
            'from pathlib import Path; import sys; '
            'source, output, counter = map(Path, sys.argv[1:]); '
            'output.write_bytes(source.read_bytes()); '
            'counter.write_text(counter.read_text() + "x" if counter.exists() else "x")'
        ), str(self.source), str(self.output), str(self.counter)]

    def build(self, identity='compiler-v1'):
        cache.run_cached(self.key, [self.source], [self.output], self.command, identity)

    def test_unchanged_inputs_and_touch_reuse_output(self):
        self.build()
        timestamp = self.output.stat().st_mtime_ns
        self.source.touch()
        self.build()
        self.assertEqual(self.counter.read_text(), 'x')
        self.assertEqual(self.output.stat().st_mtime_ns, timestamp)

    def test_source_toolchain_and_command_changes_rebuild(self):
        self.build()
        self.source.write_text('second')
        self.build()
        self.assertEqual(self.output.read_text(), 'second')
        self.build('compiler-v2')
        self.command[2] += '; pass'
        self.build('compiler-v2')
        self.assertEqual(self.counter.read_text(), 'xxxx')

    def test_missing_and_corrupted_outputs_rebuild(self):
        self.build()
        self.output.unlink()
        self.build()
        self.output.write_text('corrupted')
        self.build()
        self.assertEqual(self.output.read_text(), 'first')
        self.assertEqual(self.counter.read_text(), 'xxx')

    def test_failed_build_cannot_reuse_previous_record(self):
        self.build()
        with self.assertRaises(subprocess.CalledProcessError):
            cache.run_cached(self.key, [self.source], [self.output],
                             [sys.executable, '-c', 'raise SystemExit(1)'], 'compiler-v1')
        self.assertFalse(self.key.exists())
        self.build()
        self.assertEqual(self.counter.read_text(), 'xx')


if __name__ == '__main__':
    unittest.main()
