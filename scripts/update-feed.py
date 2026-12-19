#!/usr/bin/env python3
"""Signs installers and writes the update feed (SPEC-013 D3, D4, D6; REQ-261).

Subcommands:
  sign    sign one installer; writes <installer>.sig.
  verify  check a signature against a public key (and, optionally, the signed version).
  feed    copy an installer into a feed folder, sign the copy and write or merge latest.json.
  publish verify a prepared public feed and atomically switch the self-hosted stable channel.

The Tauri CLI signs with a minisign key but does not record the app version in the signature, and
the updater can then not require the signed version (REQ-075.2). This script signs the same way
the CLI does (minisign prehashed algorithm `ED`) and puts `version:<version>` into the trusted
comment. Formats, all confirmed against minisign-verify 0.3.0 and tauri-plugin-updater 3.0.0:
- Key file: base64 of `untrusted comment: rsign encrypted secret key\\n<base64 key bytes>\\n`. The key
  bytes are `Ed` `Sc` `B2`, the scrypt salt (32), the libsodium scrypt ops and memory limits (two
  u64 little endian) and 104 encrypted bytes: key number (8), Ed25519 secret key (seed 32 and
  public key 32) and a BLAKE2b-256 checksum. The encryption is an XOR with the scrypt output.
- Public key: base64 of `untrusted comment: minisign public key: <ID>\\n<base64 of Ed, key number, key>\\n`.
- Signature file: base64 of four lines: an untrusted comment, base64 of `ED`, key number and the
  Ed25519 signature of the BLAKE2b-512 hash of the file, a trusted comment, and base64 of the
  Ed25519 signature of (file signature + trusted comment bytes).

The key comes from --key, else TAURI_SIGNING_PRIVATE_KEY (the key text or a path), else
~/.peerspec-release/updater.key. The password is TAURI_SIGNING_PRIVATE_KEY_PASSWORD (default
empty). Key material and the password are never printed. Python 3.11+, standard library only.
Exit status: 0 success, 1 a failed check or input error, 2 usage error.
"""
from __future__ import annotations

import argparse
import base64
import binascii
import datetime
import hashlib
import json
import os
import re
import shutil
import struct
import sys
import time
import urllib.parse
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
DESKTOP_CONFIG = REPO_ROOT / "crates" / "peer-spec-desktop" / "tauri.conf.json"
KEY_ENVIRONMENT = "TAURI_SIGNING_PRIVATE_KEY"
PASSWORD_ENVIRONMENT = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
DEFAULT_KEY_PATH = Path.home() / ".peerspec-release" / "updater.key"
SECRET_KEY_COMMENT = "untrusted comment: rsign encrypted secret key"
SIGNATURE_COMMENT = "untrusted comment: signature from tauri secret key"
VERSION_PATTERN = re.compile(r"^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$")
# Feed targets: the manifest keys a platform is published under. A NSIS-marked Windows executable
# asks for the -nsis key; an unmarked testing build asks for the plain one (design section 2).
FEED_PLATFORMS = {"windows-x86_64": ("windows-x86_64-nsis", "windows-x86_64")}
HASH_CHUNK = 1024 * 1024


class UpdateFeedError(Exception):
    """A key, signature or input problem that the person can act on."""


# --- Ed25519 (RFC 8032), pure Python ---------------------------------------------------------

_P = 2**255 - 19
_Q = 2**252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, _P - 2, _P) % _P
_SQRT_M1 = pow(2, (_P - 1) // 4, _P)


def _point_add(a, b):
    """Add two points in extended coordinates (X, Y, Z, T)."""
    e1 = (a[1] - a[0]) * (b[1] - b[0]) % _P
    e2 = (a[1] + a[0]) * (b[1] + b[0]) % _P
    c = 2 * a[3] * b[3] * _D % _P
    d = 2 * a[2] * b[2] % _P
    e, f, g, h = e2 - e1, d - c, d + c, e2 + e1
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _point_mul(scalar, point):
    result = (0, 1, 1, 0)
    while scalar > 0:
        if scalar & 1:
            result = _point_add(result, point)
        point = _point_add(point, point)
        scalar >>= 1
    return result


def _point_equal(a, b):
    return (a[0] * b[2] - b[0] * a[2]) % _P == 0 and (a[1] * b[2] - b[1] * a[2]) % _P == 0


def _recover_x(y, sign):
    if y >= _P:
        return None
    x2 = (y * y - 1) * pow(_D * y * y + 1, _P - 2, _P) % _P
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (_P + 3) // 8, _P)
    if (x * x - x2) % _P != 0:
        x = x * _SQRT_M1 % _P
    if (x * x - x2) % _P != 0:
        return None
    if (x & 1) != sign:
        x = _P - x
    return x


_BASE_Y = 4 * pow(5, _P - 2, _P) % _P
_BASE_X = _recover_x(_BASE_Y, 0)
_BASE = (_BASE_X, _BASE_Y, 1, _BASE_X * _BASE_Y % _P)


def _compress(point):
    z_inverse = pow(point[2], _P - 2, _P)
    x = point[0] * z_inverse % _P
    y = point[1] * z_inverse % _P
    return int.to_bytes(y | ((x & 1) << 255), 32, "little")


def _decompress(encoded):
    if len(encoded) != 32:
        return None
    y = int.from_bytes(encoded, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    if x is None:
        return None
    return (x, y, 1, x * y % _P)


def _sha512_mod_q(data):
    return int.from_bytes(hashlib.sha512(data).digest(), "little") % _Q


def _expand_seed(seed):
    digest = hashlib.sha512(seed).digest()
    scalar = int.from_bytes(digest[:32], "little")
    scalar &= (1 << 254) - 8
    scalar |= 1 << 254
    return scalar, digest[32:]


def ed25519_public_key(seed: bytes) -> bytes:
    scalar, _ = _expand_seed(seed)
    return _compress(_point_mul(scalar, _BASE))


def ed25519_sign(seed: bytes, message: bytes) -> bytes:
    scalar, prefix = _expand_seed(seed)
    public = _compress(_point_mul(scalar, _BASE))
    r = _sha512_mod_q(prefix + message)
    encoded_r = _compress(_point_mul(r, _BASE))
    h = _sha512_mod_q(encoded_r + public + message)
    s = (r + h * scalar) % _Q
    return encoded_r + int.to_bytes(s, 32, "little")


def ed25519_verify(public: bytes, message: bytes, signature: bytes) -> bool:
    point = _decompress(public)
    if point is None or len(signature) != 64:
        return False
    r_point = _decompress(signature[:32])
    if r_point is None:
        return False
    s = int.from_bytes(signature[32:], "little")
    if s >= _Q:
        return False
    h = _sha512_mod_q(signature[:32] + public + message)
    return _point_equal(_point_mul(s, _BASE), _point_add(r_point, _point_mul(h, point)))


# --- Keys ------------------------------------------------------------------------------------


@dataclass(frozen=True)
class SecretKey:
    """A decrypted Tauri updater key: the Ed25519 seed, its public key and the minisign key number."""

    key_number: bytes
    seed: bytes
    public: bytes


def _scrypt_parameters(ops_limit: int, mem_limit: int) -> tuple[int, int, int]:
    """libsodium's crypto_pwhash_scryptsalsa208sha256 pickparams: (log2 N, r, p)."""
    ops_limit = max(ops_limit, 32768)
    r = 8
    if ops_limit < mem_limit // 32:
        p = 1
        max_n = ops_limit // (r * 4)
    else:
        max_n = mem_limit // (r * 128)
        p = None
    n_log2 = next(n for n in range(1, 63) if (1 << n) > max_n // 2)
    if p is None:
        max_rp = min((ops_limit // 4) // (1 << n_log2), 0x3FFFFFFF)
        p = max_rp // r
    return n_log2, r, p


def _decode_base64(text: str, what: str) -> bytes:
    try:
        return base64.b64decode(text.strip(), validate=True)
    except (binascii.Error, ValueError):
        raise UpdateFeedError(f"{what} is not valid base64.") from None


def _decode_text(text: str, what: str) -> str:
    try:
        return _decode_base64(text, what).decode("utf-8")
    except UnicodeDecodeError:
        raise UpdateFeedError(f"{what} is not valid text after base64 decoding.") from None


def decrypt_secret_key(key_text: str, password: str) -> SecretKey:
    """Decrypt the CLI's key file content (base64 of the rsign secret key text)."""
    lines = _decode_text(key_text, "The updater key").splitlines()
    if len(lines) < 2 or not lines[0].startswith("untrusted comment:"):
        raise UpdateFeedError("The updater key is not a Tauri updater key (missing the rsign key header).")
    data = _decode_base64(lines[1], "The updater key")
    if len(data) != 158 or data[:2] != b"Ed" or data[4:6] != b"B2":
        raise UpdateFeedError("The updater key is not a Tauri updater key (unexpected layout).")
    kdf_algorithm = data[2:4]
    salt = data[6:38]
    ops_limit, mem_limit = struct.unpack("<QQ", data[38:54])
    protected = data[54:158]
    if kdf_algorithm == b"\x00\x00":
        plain = protected
    elif kdf_algorithm == b"Sc":
        n_log2, r, p = _scrypt_parameters(ops_limit, mem_limit)
        mask = hashlib.scrypt(
            password.encode("utf-8"),
            salt=salt,
            n=1 << n_log2,
            r=r,
            p=p,
            maxmem=129 * r * (1 << n_log2) + 128 * r * p + (1 << 20),
            dklen=104,
        )
        plain = bytes(a ^ b for a, b in zip(protected, mask))
    else:
        raise UpdateFeedError("The updater key uses an unsupported key derivation.")
    key_number, secret, checksum = plain[:8], plain[8:72], plain[72:]
    expected = hashlib.blake2b(b"Ed" + key_number + secret, digest_size=32).digest()
    if checksum != expected:
        raise UpdateFeedError("The updater key could not be decrypted: wrong password or not a Tauri updater key.")
    seed, public = secret[:32], secret[32:]
    if ed25519_public_key(seed) != public:
        raise UpdateFeedError("The updater key is inconsistent: its public half does not match its secret half.")
    return SecretKey(key_number=key_number, seed=seed, public=public)


def load_key_text(key_option: str | None) -> str:
    """The key file content: --key, else the environment (text or path), else the default file."""
    if key_option:
        return _read_key_file(Path(key_option))
    value = os.environ.get(KEY_ENVIRONMENT, "").strip()
    if value:
        try:
            if Path(value).is_file():
                return _read_key_file(Path(value))
        except OSError:
            pass  # not a path: the value is the key text
        return value
    if DEFAULT_KEY_PATH.is_file():
        return _read_key_file(DEFAULT_KEY_PATH)
    raise UpdateFeedError(
        f"No updater key: pass --key, set {KEY_ENVIRONMENT} or create {DEFAULT_KEY_PATH} "
        "(see docs/features/installation-and-upgrade.md)."
    )


def _read_key_file(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8").strip()
    except OSError as error:
        raise UpdateFeedError(f"The updater key file {path} cannot be read: {error.strerror}.") from None


def load_secret_key(key_option: str | None) -> SecretKey:
    return decrypt_secret_key(load_key_text(key_option), os.environ.get(PASSWORD_ENVIRONMENT, ""))


@dataclass(frozen=True)
class PublicKey:
    key_number: bytes
    public: bytes


def decode_public_key(public_key_base64: str) -> PublicKey:
    lines = _decode_text(public_key_base64, "The public key").splitlines()
    if len(lines) < 2:
        raise UpdateFeedError("The public key is not a minisign public key.")
    data = _decode_base64(lines[1], "The public key")
    if len(data) != 42 or data[:2] not in (b"Ed", b"ED"):
        raise UpdateFeedError("The public key is not a minisign public key.")
    return PublicKey(key_number=data[2:10], public=data[10:42])


# --- Signatures ------------------------------------------------------------------------------


def file_digest(path: Path) -> bytes:
    digest = hashlib.blake2b(digest_size=64)
    with path.open("rb") as file:
        while chunk := file.read(HASH_CHUNK):
            digest.update(chunk)
    return digest.digest()


def sign_file(path: Path, version: str, key: SecretKey, timestamp: int | None = None) -> str:
    """The `.sig` file content (base64, no trailing newline) for `path`, signed for `version`."""
    if not VERSION_PATTERN.match(version):
        raise UpdateFeedError(f"'{version}' is not a semantic version.")
    if "\t" in path.name or "\n" in path.name or "\r" in path.name:
        raise UpdateFeedError("The installer's file name contains a tab or a line break and cannot be signed.")
    trusted_comment = f"timestamp:{int(time.time()) if timestamp is None else timestamp}\tfile:{path.name}\tversion:{version}"
    file_signature = ed25519_sign(key.seed, file_digest(path))
    global_signature = ed25519_sign(key.seed, file_signature + trusted_comment.encode("utf-8"))
    text = (
        f"{SIGNATURE_COMMENT}\n"
        f"{base64.b64encode(b'ED' + key.key_number + file_signature).decode()}\n"
        f"trusted comment: {trusted_comment}\n"
        f"{base64.b64encode(global_signature).decode()}\n"
    )
    return base64.b64encode(text.encode("utf-8")).decode()


def signed_version(trusted_comment: str) -> str | None:
    """The `version:` field of a trusted comment, as the updater reads it."""
    return next((field[len("version:"):] for field in trusted_comment.split("\t") if field.startswith("version:")), None)


def verify_file(path: Path, signature_text: str, public_key: PublicKey, expected_version: str | None = None) -> str:
    """Check `path` against the `.sig` content; returns the trusted comment. Raises UpdateFeedError."""
    lines = _decode_text(signature_text, "The signature").splitlines()
    if len(lines) < 4 or not lines[0].startswith("untrusted comment:") or not lines[2].startswith("trusted comment: "):
        raise UpdateFeedError("The signature is not a minisign signature.")
    first = _decode_base64(lines[1], "The signature")
    global_signature = _decode_base64(lines[3], "The signature")
    if len(first) != 74 or len(global_signature) != 64:
        raise UpdateFeedError("The signature is not a minisign signature.")
    algorithm, key_number, file_signature = first[:2], first[2:10], first[10:]
    if algorithm not in (b"ED", b"Ed"):
        raise UpdateFeedError("The signature uses an unsupported algorithm.")
    if key_number != public_key.key_number:
        raise UpdateFeedError("The signature was made with a different key than the public key.")
    message = file_digest(path) if algorithm == b"ED" else path.read_bytes()
    trusted_comment = lines[2][len("trusted comment: "):]
    if not ed25519_verify(public_key.public, message, file_signature):
        raise UpdateFeedError(f"The signature does not match {path.name}.")
    if not ed25519_verify(public_key.public, file_signature + trusted_comment.encode("utf-8"), global_signature):
        raise UpdateFeedError("The signature's trusted comment was changed.")
    if expected_version is not None:
        found = signed_version(trusted_comment)
        if found != expected_version:
            raise UpdateFeedError(f"The installer is signed for version {found or '(none)'}, not {expected_version}.")
    return trusted_comment


def public_key_from_config(config: Path) -> PublicKey:
    try:
        pubkey = json.loads(config.read_text(encoding="utf-8"))["plugins"]["updater"]["pubkey"]
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise UpdateFeedError(f"{config} has no readable plugins.updater.pubkey ({type(error).__name__}).") from None
    return decode_public_key(pubkey)


# --- Feed ------------------------------------------------------------------------------------


def write_feed(installer: Path, version: str, out_dir: Path, base_url: str, notes: str | None,
               platform: str, key: SecretKey, now: datetime.datetime | None = None) -> tuple[Path, Path, Path]:
    """Copy and sign the installer into `out_dir` and merge latest.json; returns (installer, sig, manifest)."""
    if not base_url.startswith(("https://", "http://")):
        raise UpdateFeedError("--base-url must start with https:// or http://.")
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / installer.name
    if installer.resolve() != target.resolve():
        shutil.copyfile(installer, target)
    signature_text = sign_file(target, version, key)
    signature_path = target.with_name(target.name + ".sig")
    signature_path.write_text(signature_text, encoding="utf-8", newline="")
    url = base_url.rstrip("/") + "/" + urllib.parse.quote(target.name, safe="")
    entry = {"url": url, "signature": signature_text}

    manifest_path = out_dir / "latest.json"
    manifest = {"version": version, "notes": "", "platforms": {}}
    if manifest_path.is_file():
        try:
            existing = json.loads(manifest_path.read_text(encoding="utf-8"))
        except ValueError:
            raise UpdateFeedError(f"{manifest_path} is not valid JSON; remove it to start a new feed.") from None
        if existing.get("version") == version:
            manifest = existing
    if notes is not None:
        manifest["notes"] = notes
    moment = (now or datetime.datetime.now(datetime.timezone.utc)).astimezone(datetime.timezone.utc)
    manifest["pub_date"] = moment.strftime("%Y-%m-%dT%H:%M:%SZ")
    manifest["version"] = version
    platforms = manifest.setdefault("platforms", {})
    for name in FEED_PLATFORMS[platform]:
        platforms[name] = dict(entry)
    manifest.setdefault("notes", "")
    ordered = {key_: manifest[key_] for key_ in ("version", "notes", "pub_date", "platforms")}
    manifest_path.write_text(json.dumps(ordered, indent=2) + "\n", encoding="utf-8")
    return target, signature_path, manifest_path


# --- Command line ----------------------------------------------------------------------------


def command_sign(args) -> int:
    installer = Path(args.installer)
    require_file(installer)
    signature_path = installer.with_name(installer.name + ".sig")
    signature_path.write_text(sign_file(installer, args.version, load_secret_key(args.key)), encoding="utf-8", newline="")
    print(f"Signed {installer.name} for version {args.version}: {signature_path}")
    return 0


def command_verify(args) -> int:
    path, signature_path = Path(args.file), Path(args.signature)
    require_file(path)
    require_file(signature_path)
    public_key = decode_public_key(args.public_key) if args.public_key else public_key_from_config(Path(args.config))
    signature_text = signature_path.read_text(encoding="utf-8")
    trusted_comment = verify_file(path, signature_text, public_key, args.version)
    print(f"Valid signature for {path.name} ({trusted_comment.replace(chr(9), ', ')})")
    return 0


def command_feed(args) -> int:
    installer = Path(args.installer)
    require_file(installer)
    key = load_secret_key(args.key)
    if args.require_pinned_key and PublicKey(key.key_number, key.public) != public_key_from_config(DESKTOP_CONFIG):
        raise UpdateFeedError("The signing key does not match the updater public key pinned in the desktop app.")
    target, signature_path, manifest_path = write_feed(
        installer, args.version, Path(args.out), args.base_url, args.notes, args.platform, key
    )
    print(f"Installer: {target}")
    print(f"Signature: {signature_path}")
    print(f"Manifest:  {manifest_path}")
    return 0


def release_version(value: str) -> tuple[int, int, int]:
    """The public stable channel orders releases by their three numeric components."""
    if not isinstance(value, str) or not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", value):
        raise UpdateFeedError("The public channel requires a stable major.minor.patch version.")
    return tuple(map(int, value.split(".")))


def publish_release(feed: Path, releases: Path, site_url: str, public_key: PublicKey) -> Path:
    """Promote a verified Windows feed to a static site. Bytes become visible before latest.json."""
    origin = urllib.parse.urlsplit(site_url)
    if (origin.scheme != "https" or not origin.hostname or origin.username is not None
            or origin.password is not None or origin.path not in ("", "/") or origin.query or origin.fragment):
        raise UpdateFeedError("The site URL must be the HTTPS origin of the download site.")
    manifest = json.loads((feed / "latest.json").read_text(encoding="utf-8"))
    if not isinstance(manifest, dict) or set(manifest) != {"version", "notes", "pub_date", "platforms"}:
        raise UpdateFeedError("Expected the Windows packaging manifest fields: version, notes, pub_date and platforms.")
    version = manifest["version"]
    candidate = release_version(version)
    platforms = manifest["platforms"]
    targets = FEED_PLATFORMS["windows-x86_64"]
    if set(platforms) != set(targets) or platforms[targets[0]] != platforms[targets[1]]:
        raise UpdateFeedError("Expected the two matching Windows x64 installer entries.")
    entry = platforms[targets[0]]
    if not isinstance(entry, dict) or set(entry) != {"url", "signature"}:
        raise UpdateFeedError("Expected a Windows release entry containing its URL and signature.")
    name = urllib.parse.unquote(urllib.parse.urlsplit(entry["url"]).path.rsplit("/", 1)[-1])
    if (not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._ +()-]*\.exe", name, flags=re.ASCII | re.IGNORECASE)
            or "unsigned" in name.lower()):
        raise UpdateFeedError("Supply a public Windows installer. Unsigned builds cannot be published to the updater.")
    if not isinstance(manifest.get("notes"), str) or not isinstance(manifest.get("pub_date"), str):
        raise UpdateFeedError("The release needs notes and a publication date from the packaging feed.")
    try:
        moment = datetime.datetime.strptime(manifest["pub_date"], "%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        raise UpdateFeedError("The publication date must be a UTC timestamp from the packaging feed.") from None
    if moment.isoformat(timespec="seconds") + "Z" != manifest["pub_date"]:
        raise UpdateFeedError("The publication date must use the packaging feed's RFC 3339 format.")
    signature = (feed / (name + ".sig")).read_text(encoding="utf-8").strip()
    if signature != entry["signature"]:
        raise UpdateFeedError("The feed and detached installer signatures differ.")
    asset_url = f"{site_url.rstrip('/')}/releases/{version}/{urllib.parse.quote(name, safe='')}"
    if entry["url"] != asset_url:
        raise UpdateFeedError("The installer URL must match the public site's versioned release URL.")

    releases.mkdir(parents=True, exist_ok=True)
    # Filesystem ownership authorizes promotion. Atomic mkdir serializes different publisher processes.
    lock = releases / ".publishing"
    try:
        lock.mkdir()
    except FileExistsError:
        raise UpdateFeedError("A publication is active or needs recovery. Inspect .publishing first.") from None
    latest = releases / "latest.json"
    try:
        if latest.exists():
            current = json.loads(latest.read_text(encoding="utf-8"))
            active = release_version(current["version"])
            if active > candidate or (active == candidate and manifest != current):
                raise UpdateFeedError("Publish a higher version. An active release cannot be replaced.")
        stage = lock / version
        stage.mkdir()
        installer = stage / name
        shutil.copyfile(feed / name, installer)
        signed = verify_file(installer, signature, public_key, version)
        if f"file:{name}" not in signed.split("\t"):
            raise UpdateFeedError("The installer name differs from the name recorded at signing.")
        (stage / (name + ".sig")).write_text(signature, encoding="utf-8")
        destination = releases / version
        if destination.exists():
            # A previous process may have promoted the directory before switching the manifest.
            if (destination / (name + ".sig")).read_text(encoding="utf-8") != signature:
                raise UpdateFeedError("This version already contains a different signed installer.")
            verify_file(destination / name, signature, public_key, version)
        else:
            stage.rename(destination)
        manifest_file = lock / "latest.json"
        manifest_file.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        os.replace(manifest_file, latest)
    finally:
        shutil.rmtree(lock)
    return latest


def command_publish(args) -> int:
    try:
        path = publish_release(Path(args.feed), Path(args.releases_dir), args.site_url,
                               public_key_from_config(DESKTOP_CONFIG))
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise UpdateFeedError(f"Could not publish the release: {error}") from None
    print(f"Published: {path}")
    return 0


def require_file(path: Path) -> None:
    if not path.is_file():
        raise UpdateFeedError(f"{path} is not a file.")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)

    sign = commands.add_parser("sign", help="sign an installer and write <installer>.sig")
    sign.add_argument("--installer", required=True)
    sign.add_argument("--version", required=True)
    sign.add_argument("--key", help="key file (default: environment, then ~/.peerspec-release/updater.key)")
    sign.set_defaults(handler=command_sign)

    verify = commands.add_parser("verify", help="verify a signature against a public key")
    verify.add_argument("--file", required=True)
    verify.add_argument("--signature", required=True)
    source = verify.add_mutually_exclusive_group()
    source.add_argument("--public-key", help="base64 public key as pinned in tauri.conf.json")
    source.add_argument("--config", default=str(DESKTOP_CONFIG), help="tauri.conf.json that pins plugins.updater.pubkey")
    verify.add_argument("--version", help="require this signed version")
    verify.set_defaults(handler=command_verify)

    feed = commands.add_parser("feed", help="write the update feed folder for one installer")
    feed.add_argument("--installer", required=True)
    feed.add_argument("--version", required=True)
    feed.add_argument("--out", required=True, help="feed folder (created if missing)")
    feed.add_argument("--base-url", required=True, help="URL of the folder that serves the feed")
    feed.add_argument("--notes", help="release notes (kept from an existing same-version manifest when omitted)")
    feed.add_argument("--platform", choices=sorted(FEED_PLATFORMS), default="windows-x86_64")
    feed.add_argument("--key", help="key file (default: environment, then ~/.peerspec-release/updater.key)")
    feed.add_argument("--require-pinned-key", action="store_true", help="require the packaged app's updater key")
    feed.set_defaults(handler=command_feed)

    publish = commands.add_parser("publish", help="promote a verified Windows release to a public site")
    publish.add_argument("--feed", required=True, help="prepared Windows feed directory")
    publish.add_argument("--releases-dir", required=True, help="the site's public releases directory")
    publish.add_argument("--site-url", required=True, help="public HTTPS origin of the site")
    publish.set_defaults(handler=command_publish)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return args.handler(args)
    except UpdateFeedError as error:
        print(f"update-feed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
