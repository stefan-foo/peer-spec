#!/usr/bin/env python3
"""Exercise stable project identity across an APFS volume remount."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def run_checked(command: list[str]) -> None:
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode == 0:
        return
    if result.stdout:
        print(result.stdout, end="", file=sys.stderr)
    if result.stderr:
        print(result.stderr, end="", file=sys.stderr)
    raise subprocess.CalledProcessError(result.returncode, command)


def detach(hdiutil: str, mountpoint: Path) -> tuple[bool, str]:
    result = subprocess.run(
        [hdiutil, "detach", str(mountpoint)],
        text=True,
        capture_output=True,
    )
    if result.returncode == 0:
        return True, ""
    detail = (result.stderr or result.stdout).strip()
    return False, detail or f"hdiutil detach exited {result.returncode}"


def compile_driver(repo_root: Path, run_dir: Path) -> Path:
    swiftc = shutil.which("swiftc")
    if swiftc is None:
        raise SystemExit("swiftc is required; install the macOS Command Line Tools.")

    generated = repo_root / "macOS/PeerSpecApp/Generated/peer_spec_ffi.swift"
    generated_ffi = repo_root / "macOS/PeerSpecApp/GeneratedFFI"
    driver_source = repo_root / "macOS/PeerSpecAppTests/IdentityRemountDriver.swift"
    rust_library = repo_root / ".build/cargo/aarch64-apple-darwin/release"
    dylib = rust_library / "libpeer_spec_ffi.dylib"
    for required in (generated, generated_ffi, driver_source, dylib):
        if not required.exists():
            raise SystemExit(
                f"Required build input is missing: {required}\n"
                "Run scripts/build-app.sh first to generate the matched native bridge."
            )

    binary = run_dir / "identity-remount-driver"
    command = [
        swiftc,
        "-O",
        "-swift-version",
        "6",
        "-strict-concurrency=complete",
        "-module-cache-path",
        str(repo_root / ".build/swift-module-cache"),
        "-I",
        str(generated_ffi),
        "-L",
        str(rust_library),
        "-lpeer_spec_ffi",
        "-Xlinker",
        "-rpath",
        "-Xlinker",
        str(rust_library),
        "-framework",
        "Foundation",
        str(generated),
        str(driver_source),
        "-o",
        str(binary),
    ]
    run_checked(command)
    return binary


def create_image(hdiutil: str, image: Path, volume_name: str) -> None:
    run_checked(
        [
            hdiutil,
            "create",
            "-size",
            "128m",
            "-fs",
            "APFS",
            "-type",
            "SPARSE",
            "-volname",
            volume_name,
            "-nospotlight",
            str(image),
        ]
    )


def attach(hdiutil: str, image: Path, mountpoint: Path) -> None:
    mountpoint.mkdir(parents=True, exist_ok=True)
    run_checked(
        [
            hdiutil,
            "attach",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
            str(mountpoint),
            str(image),
        ]
    )


def main() -> int:
    repo_root = Path(__file__).resolve().parents[1]
    hdiutil = shutil.which("hdiutil")
    if hdiutil is None:
        raise SystemExit("hdiutil is required; run this regression on macOS.")

    run_dir = Path(tempfile.mkdtemp(prefix="peer-spec-remount-", dir="/private/tmp"))
    original_mount = run_dir / "original-mount"
    occupier_mount = run_dir / "occupier-mount"
    original_image = run_dir / "original.sparseimage"
    occupier_image = run_dir / "occupier.sparseimage"
    state_directory = run_dir / "state"
    baseline = run_dir / "baseline.json"
    original_attached = False
    occupier_attached = False
    failure: BaseException | None = None

    try:
        driver = compile_driver(repo_root, run_dir)
        create_image(hdiutil, original_image, "PeerSpec Remount Original")
        original_attached = True
        attach(hdiutil, original_image, original_mount)

        source_path = original_mount / ".specs/example/README.md"
        setup_command = [
            str(driver),
            "setup",
            str(original_mount),
            str(state_directory),
            str(baseline),
        ]
        run_checked(setup_command)
        first_stat = os.stat(source_path, follow_symlinks=False)

        detached, detail = detach(hdiutil, original_mount)
        if not detached:
            raise RuntimeError(f"could not detach original image before remount: {detail}")
        original_attached = False

        create_image(hdiutil, occupier_image, "PeerSpec Remount Occupier")
        occupier_attached = True
        attach(hdiutil, occupier_image, occupier_mount)
        original_attached = True
        attach(hdiutil, original_image, original_mount)

        second_stat = os.stat(source_path, follow_symlinks=False)
        if first_stat.st_dev == second_stat.st_dev:
            raise RuntimeError(
                "APFS remount did not change st_dev; the fixture did not exercise the identity regression"
            )
        if first_stat.st_ino != second_stat.st_ino:
            raise RuntimeError(
                "APFS remount changed st_ino; the fixture did not preserve the source file identity"
            )
        print(
            f"APFS_REMOUNT_STAT=PASS st_dev={first_stat.st_dev}->{second_stat.st_dev} "
            f"st_ino={first_stat.st_ino}"
        )

        verify_command = [
            str(driver),
            "verify",
            str(original_mount),
            str(state_directory),
            str(baseline),
        ]
        run_checked(verify_command)
        print("IDENTITY_REMOUNT=PASS")
    except BaseException as error:  # cleanup must run for every failure, including interrupts
        failure = error
    finally:
        cleanup_errors: list[str] = []
        if original_attached:
            detached, detail = detach(hdiutil, original_mount)
            if not detached:
                cleanup_errors.append(f"{original_mount}: {detail}")
            else:
                original_attached = False
        if occupier_attached:
            detached, detail = detach(hdiutil, occupier_mount)
            if not detached:
                cleanup_errors.append(f"{occupier_mount}: {detail}")
            else:
                occupier_attached = False

        if cleanup_errors:
            print(
                "Cleanup failed; disposable artifacts were retained at "
                f"{run_dir}:\n- "
                + "\n- ".join(cleanup_errors),
                file=sys.stderr,
            )
        else:
            shutil.rmtree(run_dir)

    if failure is not None:
        if isinstance(failure, KeyboardInterrupt):
            raise failure
        print(f"IDENTITY_REMOUNT=FAIL: {failure}", file=sys.stderr)
        return 1
    if cleanup_errors:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
