#!/usr/bin/env python3
"""Compile the native regression drivers, reusing unchanged executable builds.

The shell test entry points retain ownership of source selection and execution.
This wrapper tracks their Swift inputs, FFI headers/library, compiler, SDK and
flags. Tests themselves always run; only successful compilation is cached.
"""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('build_cache', root / 'scripts/build-cache.py')
cache = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cache)
args = sys.argv[1:]
compiler = shutil.which('swiftc')
if compiler is None:
    raise SystemExit('swiftc is required')
output = Path(args[args.index('-o') + 1]).resolve()
output.relative_to(root / '.build')
inputs = [Path(__file__), root / 'scripts/build-cache.py']
inputs.extend(Path(arg) for arg in args if arg.endswith('.swift'))
probe = None
for index, arg in enumerate(args[:-1]):
    if arg == '-I':
        inputs.extend(path for path in Path(args[index + 1]).rglob('*') if path.is_file())
    elif arg == '-L':
        library_directory = Path(args[index + 1])
        inputs.append(library_directory / 'libpeer_spec_ffi.dylib')
        # Release libraries keep the probe beside them; bundled libraries keep
        # it beside the app executable in Contents/MacOS.
        probe = (library_directory.parent / 'MacOS/peer-spec-probe'
                 if library_directory.name == 'Frameworks'
                 else library_directory / 'peer-spec-probe')
        if not probe.is_file() or not os.access(probe, os.X_OK):
            raise SystemExit(f'Containment probe is missing or not executable: {probe}; '
                             'run scripts/build-app.sh first')
identity = {
    'compiler': subprocess.check_output([compiler, '--version'], text=True),
    'sdk': subprocess.check_output(['xcrun', '--show-sdk-path'], text=True),
    'sdk_version': subprocess.check_output(['xcrun', '--show-sdk-version'], text=True),
    'environment': {key: os.environ.get(key) for key in (
        'SDKROOT', 'DEVELOPER_DIR', 'TOOLCHAINS', 'MACOSX_DEPLOYMENT_TARGET',
        'CPATH', 'LIBRARY_PATH', 'SWIFT_EXEC',
    )},
}
cache.run_cached(
    root / '.build/native-test-cache' / (output.stem + '.json'),
    inputs, [output], [compiler, *args], json.dumps(identity, sort_keys=True),
)

# The core resolves the probe beside the running driver, including on cache hits.
# Updating only the probe must not force a Swift rebuild.
if probe is not None:
    destination = output.parent / 'peer-spec-probe'
    if (not destination.is_file() or destination.read_bytes() != probe.read_bytes()
            or not os.access(destination, os.X_OK)):
        shutil.copy2(probe, destination)
