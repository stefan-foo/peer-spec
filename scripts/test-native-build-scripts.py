#!/usr/bin/env python3
"""Exercise native package selection, reviewed SQLite inputs and driver probe reuse."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class NativeBuildScriptTests(unittest.TestCase):
    """Run real entry points with disposable toolchain and repository fixtures."""

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        (self.root / 'scripts').mkdir()
        (self.root / '.build').mkdir()
        self.calls = self.root / 'calls.json'
        self.environment = dict(os.environ, PATH=f'{self.bin}:{os.environ["PATH"]}',
                                CALLS=str(self.calls))

    def copy_script(self, name):
        shutil.copy2(ROOT / 'scripts' / name, self.root / 'scripts' / name)
        return self.root / 'scripts' / name

    def executable(self, name, content):
        path = self.bin / name
        path.write_text(content)
        path.chmod(0o755)
        return path

    def prepare_stub(self):
        path = self.root / 'scripts/prepare-sqlite.sh'
        path.write_text('#!/bin/bash\nmkdir -p "$1/lib/pkgconfig"\n'
                        'echo SQLITE_SOURCE_ID=reviewed > "$1/BUILD-MANIFEST.txt"\n')
        path.chmod(0o755)

    def cargo_stub(self):
        path = self.executable('cargo', '''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
if sys.argv[1:] == ['--version']:
    print('cargo 1.98.1 test')
else:
    Path(os.environ['CALLS']).write_text(json.dumps({
        'args': sys.argv[1:], 'env': dict(os.environ)}))
    raise SystemExit(42)
''')
        self.environment['CARGO_BIN'] = str(path)
        rustc = self.executable('rustc', '#!/bin/bash\necho "rustc 1.98.1 test"\n')
        self.environment['RUSTC_BIN'] = str(rustc)

    def run_script(self, name, *args):
        return subprocess.run(['bash', str(self.root / 'scripts' / name), *args],
                              cwd=self.root, env=self.environment,
                              capture_output=True, text=True)

    def assert_reviewed_pkg_config(self, call):
        prefix = str(self.root / '.build/sqlite-prefix/lib/pkgconfig')
        for variable in ('PKG_CONFIG_PATH', 'PKG_CONFIG_LIBDIR',
                         'PKG_CONFIG_PATH_aarch64_apple_darwin',
                         'PKG_CONFIG_LIBDIR_aarch64_apple_darwin'):
            self.assertEqual(call['env'][variable], prefix)

    def test_default_tests_select_native_packages_and_keep_explicit_selection(self):
        self.copy_script('test-core.sh')
        self.prepare_stub()
        self.cargo_stub()
        self.environment['PKG_CONFIG_PATH'] = '/opt/homebrew/lib/pkgconfig'
        self.environment['PKG_CONFIG_LIBDIR'] = '/opt/homebrew/lib/pkgconfig'
        self.assertEqual(self.run_script('test-core.sh').returncode, 42)
        call = json.loads(self.calls.read_text())
        self.assertNotIn('--workspace', call['args'])
        packages = [call['args'][i + 1] for i, arg in enumerate(call['args']) if arg == '-p']
        self.assertEqual(packages, ['peer-spec-core', 'peer-spec-ffi', 'peer-spec-probe'])
        self.assertIn('--offline', call['args'])
        self.assertIn('--locked', call['args'])
        self.assert_reviewed_pkg_config(call)
        self.assertEqual(self.run_script('test-core.sh', '-p', 'peer-spec-probe', '--',
                                         '--test-threads=2').returncode, 42)
        call = json.loads(self.calls.read_text())
        self.assertEqual(call['args'].count('-p'), 1)
        self.assertEqual(call['args'][-4:], ['-p', 'peer-spec-probe', '--', '--test-threads=2'])

    def test_app_build_selects_ffi_and_probe_without_tauri(self):
        self.copy_script('build-app.sh')
        self.prepare_stub()
        self.cargo_stub()
        (self.root / 'scripts/release-inventory.py').write_text('pass\n')
        for command in ('clang', 'swift', 'swiftc', 'codesign', 'install_name_tool', 'otool'):
            self.executable(command, '#!/bin/bash\nexit 0\n')
        self.assertEqual(self.run_script('build-app.sh').returncode, 42)
        call = json.loads(self.calls.read_text())
        packages = [call['args'][i + 1] for i, arg in enumerate(call['args']) if arg == '-p']
        self.assertEqual(packages, ['peer-spec-ffi', 'peer-spec-probe'])
        self.assertNotIn('--workspace', call['args'])
        self.assertIn('--locked', call['args'])
        self.assertIn('--offline', call['args'])
        self.assert_reviewed_pkg_config(call)

    def sqlite_fixture(self):
        self.copy_script('compile-sqlite.sh')
        source = self.root / 'vendor/sqlite'
        source.mkdir(parents=True)
        (source / 'sqlite3.c').write_text('reviewed-source-id\n')
        (source / 'sqlite3.h').write_text('#define SQLITE_VERSION_NUMBER 3053004\n')
        (source / 'sqlite3ext.h').write_text('fixture\n')
        checksum = subprocess.check_output(['openssl', 'dgst', '-sha3-256',
                                            str(source / 'sqlite3.c')], text=True).split()[-1]
        (source / 'SOURCE-MANIFEST.txt').write_text(
            f'SQLITE_VERSION=3.53.4\nSQLITE_SOURCE_ID=reviewed-source-id\nSQLITE3_C_SHA3_256={checksum}\n')
        options = self.root / 'tools/sqlite-build/reviewed-options.txt'
        options.parent.mkdir(parents=True)
        options.write_bytes((ROOT / 'tools/sqlite-build/reviewed-options.txt').read_bytes())
        compiler = self.executable('clang', '''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
Path(os.environ['CALLS']).write_text(json.dumps(sys.argv[1:]))
raise SystemExit(42)
''')
        self.environment['CC'] = str(compiler)
        return options

    def test_sqlite_compiler_consumes_shared_list_and_refuses_invalid_options(self):
        options = self.sqlite_fixture()
        options.write_text(options.read_text() + '\nSQLITE_EXTRA_REVIEWED=1\n')
        self.assertEqual(self.run_script('compile-sqlite.sh').returncode, 42)
        definitions = [arg[2:] for arg in json.loads(self.calls.read_text()) if arg.startswith('-D')]
        expected = [line.strip() for line in options.read_text().splitlines()
                    if line.strip() and not line.strip().startswith('#')]
        self.assertEqual(definitions, expected)
        self.calls.unlink()
        options.write_text(options.read_text().replace('SQLITE_OMIT_LOAD_EXTENSION=1', ''))
        self.assertNotEqual(self.run_script('compile-sqlite.sh').returncode, 42)
        self.assertFalse(self.calls.exists())
        options.write_text('\n'.join(expected) + '\nSQLITE_INVALID -include unreviewed.h\n')
        self.assertNotEqual(self.run_script('compile-sqlite.sh').returncode, 42)
        self.assertFalse(self.calls.exists())

    def test_reviewed_options_change_invalidates_sqlite_cache(self):
        options = self.sqlite_fixture()
        self.copy_script('prepare-sqlite.sh')
        self.copy_script('build-cache.py')
        self.executable('clang', '#!/bin/bash\necho fixture-clang\n')
        self.executable('xcrun', '#!/bin/bash\necho fixture-sdk\n')
        (self.root / 'scripts/compile-sqlite.sh').write_text("""#!/bin/bash
set -eu
mkdir -p "$1/lib/pkgconfig" "$1/include"
for output in lib/libsqlite3.a include/sqlite3.h include/sqlite3ext.h lib/pkgconfig/sqlite3.pc BUILD-MANIFEST.txt BUILD-COMMAND.txt; do
  echo fixture > "$1/$output"
done
printf x >> "$CALLS"
""")
        self.assertEqual(self.run_script('prepare-sqlite.sh').returncode, 0)
        self.assertEqual(self.run_script('prepare-sqlite.sh').returncode, 0)
        self.assertEqual(self.calls.read_text(), 'x')
        options.write_text(options.read_text() + '\nSQLITE_EXTRA_REVIEWED=1\n')
        self.assertEqual(self.run_script('prepare-sqlite.sh').returncode, 0)
        self.assertEqual(self.calls.read_text(), 'xx')

    def test_driver_probe_is_restored_and_updated_on_cache_hits(self):
        wrapper = self.copy_script('build-native-test.py')
        self.copy_script('build-cache.py')
        self.executable('xcrun', '#!/bin/bash\necho fixture-sdk\n')
        self.executable('swiftc', '''#!/usr/bin/env python3
import os, sys
from pathlib import Path
if sys.argv[1:] == ['--version']:
    print('fixture Swift')
else:
    output = Path(sys.argv[sys.argv.index('-o') + 1])
    output.write_text('driver')
    counter = Path(os.environ['CALLS'])
    counter.write_text(counter.read_text() + 'x' if counter.exists() else 'x')
''')
        for layout in ('release', 'Bundle.app/Contents/Frameworks'):
            library = self.root / '.build' / layout
            library.mkdir(parents=True)
            (library / 'libpeer_spec_ffi.dylib').write_text('ffi')
            probe = (library.parent / 'MacOS/peer-spec-probe'
                     if library.name == 'Frameworks' else library / 'peer-spec-probe')
            probe.parent.mkdir(exist_ok=True)
            probe.write_text('probe-v1')
            probe.chmod(0o755)
            output = self.root / '.build' / ('driver-' + library.name)
            command = [sys.executable, '-B', str(wrapper), '-L', str(library), '-o', str(output)]
            result = subprocess.run(command, env=self.environment, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            destination = output.parent / 'peer-spec-probe'
            self.assertEqual(destination.read_text(), 'probe-v1')
            destination.unlink()
            probe.write_text('probe-v2')
            before = self.calls.read_text()
            result = subprocess.run(command, env=self.environment, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(destination.read_text(), 'probe-v2')
            self.assertTrue(os.access(destination, os.X_OK))
            self.assertEqual(self.calls.read_text(), before)
            probe.unlink()
            result = subprocess.run(command, env=self.environment, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('Containment probe is missing', result.stderr)


if __name__ == '__main__':
    unittest.main()
