#!/usr/bin/env python3
"""Downloads and verifies the pinned benchmark data described by bench/manifest.json.

Nothing is redistributed in the repository: speech comes from LibriSpeech (OpenSLR)
and noise from ESC-50 (GitHub). Every downloaded file is checked against a SHA-256
pinned in the manifest, so a benchmark run is reproducible only on identical audio.
The DNSMOS P.835 model (used by scripts/bench_quality.py) is fetched from a pinned
DNS-Challenge commit and checked against its SHA-256 as well.
"""

import hashlib
import json
import shutil
import sys
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "bench" / "manifest.json"
DATA = ROOT / "bench" / "data"
# DNSMOS P.835 (SIG/BAK/OVR) ONNX model from microsoft/DNS-Challenge, pinned to a
# commit and verified by hash. Evaluation only; not redistributed.
DNSMOS_URL = (
    "https://raw.githubusercontent.com/microsoft/DNS-Challenge/"
    "785ab12275d5cf9341c5e946b0eee9f8825ece3b/DNSMOS/DNSMOS/sig_bak_ovr.onnx"
)
DNSMOS_SHA256 = "269fbebdb513aa23cddfbb593542ecc540284a91849ac50516870e1ac78f6edd"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download(url: str, dest: Path) -> None:
    print(f"  GET {url}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(url) as response, open(dest, "wb") as f:
        shutil.copyfileobj(response, f)


def verified(path: Path, expected: str) -> bool:
    return path.is_file() and sha256(path) == expected


def fetch_speech(speech: dict) -> None:
    files = speech["files"]
    if all(verified(DATA / "speech" / f["path"], f["sha256"]) for f in files):
        print(f"speech: {speech['name']} already present")
        return
    archive = DATA / ".download" / "speech.tar.gz"
    download(speech["url"], archive)
    actual = sha256(archive)
    if actual != speech["archive_sha256"]:
        sys.exit(f"archive hash mismatch: {actual} != {speech['archive_sha256']}")
    with tarfile.open(archive) as tar:
        for f in files:
            tar.extract(f["path"], path=DATA / "speech", filter="data")
    archive.unlink()
    for f in files:
        if not verified(DATA / "speech" / f["path"], f["sha256"]):
            sys.exit(f"hash mismatch after extraction: {f['path']}")


def fetch_noise(noise: dict) -> None:
    for f in noise["files"]:
        dest = DATA / "noise" / f["path"]
        if verified(dest, f["sha256"]):
            continue
        download(noise["base_url"] + "/" + f["path"], dest)
        if not verified(dest, f["sha256"]):
            sys.exit(f"hash mismatch: {f['path']}")


def fetch_dnsmos_model() -> None:
    dest = DATA / "models" / "sig_bak_ovr.onnx"
    if verified(dest, DNSMOS_SHA256):
        print("dnsmos: model already present")
        return
    download(DNSMOS_URL, dest)
    if not verified(dest, DNSMOS_SHA256):
        sys.exit(f"hash mismatch: {dest}")


def main() -> None:
    manifest = json.loads(MANIFEST.read_text())
    print(f"benchmark data -> {DATA}")
    fetch_speech(manifest["speech"])
    fetch_noise(manifest["noise"])
    fetch_dnsmos_model()
    print(
        f"OK: {len(manifest['speech']['files'])} speech files, "
        f"{len(manifest['noise']['files'])} noise files and the DNSMOS model verified"
    )


if __name__ == "__main__":
    main()
