#!/usr/bin/env python3
"""Reuse a successful build only while its declared inputs and outputs match.

Callers declare every source, toolchain identity, and output. A per-key lock
serializes producers; failures never publish a reusable cache entry.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def run_cached(key, inputs, outputs, command, identity):
    key = Path(key)
    key.parent.mkdir(parents=True, exist_ok=True)
    with key.with_suffix('.lock').open('w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        state = {
            'command': command,
            'identity': identity,
            'cwd': os.getcwd(),
            'inputs': {str(path): digest(path) for path in sorted(set(inputs))},
        }
        previous = json.loads(key.read_text()) if key.exists() else None
        if previous and previous['inputs'] == state and all(
            Path(path).is_file() and digest(path) == checksum
            for path, checksum in previous['outputs'].items()
        ) and set(previous['outputs']) == set(map(str, outputs)):
            print(f'Build cache hit: {key.stem}', flush=True)
            return
        key.unlink(missing_ok=True)
        subprocess.run(command, check=True)
        result = {'inputs': state, 'outputs': {str(path): digest(path) for path in outputs}}
        temporary = key.with_suffix('.tmp')
        temporary.write_text(json.dumps(result, sort_keys=True))
        temporary.replace(key)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--key', required=True)
    parser.add_argument('--input', action='append', default=[])
    parser.add_argument('--output', action='append', required=True)
    parser.add_argument('--identity', required=True)
    parser.add_argument('command', nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ['--'] else args.command
    run_cached(args.key, args.input + [__file__], args.output, command, args.identity)
