#!/usr/bin/env python3
"""Computes PESQ-WB, STOI and DNSMOS P.835 for the rendered benchmark WAVs.

Input: `bench/out/results.json` plus the WAVs it references, written by
`safimic-cli bench`. Output: `bench/out/metrics.json` with per-case and mean
metrics and the exact version of every tool, so a report can quote them.

Usage: python3 scripts/bench_quality.py [--out-dir bench/out] [--no-dnsmos]
"""

import argparse
import hashlib
import json
import platform
import socket
from importlib.metadata import version
from math import gcd
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly

ROOT = Path(__file__).resolve().parent.parent
TARGET_RATE = 16000
# The P.835 model expects 9.01 s of 16 kHz audio per window.
DNSMOS_WINDOW = 144160


def load_wav(path: Path) -> tuple[int, np.ndarray]:
    rate, data = wavfile.read(path)
    if data.dtype == np.int16:
        data = data.astype(np.float32) / 32768.0
    elif data.dtype == np.int32:
        data = data.astype(np.float32) / 2147483648.0
    elif data.dtype == np.uint8:
        data = (data.astype(np.float32) - 128.0) / 128.0
    else:
        data = data.astype(np.float32)
    if data.ndim > 1:
        data = data.mean(axis=1)
    return int(rate), data


def to_16k(rate: int, samples: np.ndarray) -> np.ndarray:
    if rate == TARGET_RATE:
        return samples.astype(np.float32)
    step = gcd(rate, TARGET_RATE)
    return resample_poly(samples, TARGET_RATE // step, rate // step).astype(np.float32)


def dnsmos(session, samples_16k: np.ndarray) -> np.ndarray:
    windows = [
        samples_16k[i : i + DNSMOS_WINDOW]
        for i in range(0, max(len(samples_16k), 1), DNSMOS_WINDOW)
    ]
    scores = []
    for window in windows:
        padded = np.pad(window, (0, max(0, DNSMOS_WINDOW - len(window))))
        out = session.run(
            None, {"input_1": padded[None, :].astype(np.float32)}
        )[0][0]
        scores.append(out)
    return np.mean(scores, axis=0)


def pesq_wb(reference: np.ndarray, degraded: np.ndarray) -> float | None:
    from pesq import pesq

    n = min(len(reference), len(degraded))
    try:
        return float(pesq(TARGET_RATE, reference[:n], degraded[:n], "wb"))
    except Exception:  # pesq raises on pathological (near-silent) inputs
        return None


def stoi_16k(reference: np.ndarray, degraded: np.ndarray) -> float | None:
    from pystoi import stoi

    n = min(len(reference), len(degraded))
    try:
        return float(stoi(reference[:n], degraded[:n], TARGET_RATE, extended=False))
    except Exception:
        return None


def mean(values: list) -> float | None:
    values = [v for v in values if v is not None]
    return sum(values) / len(values) if values else None


def summarize(variants: dict) -> dict:
    keys = ("si_sdr_db", "pesq_wb", "stoi", "dnsmos_sig", "dnsmos_bak", "dnsmos_ovr")
    return {key: mean([v.get(key) for v in variants.values()]) for key in keys}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", type=Path, default=ROOT / "bench" / "out")
    parser.add_argument(
        "--model",
        type=Path,
        default=ROOT / "bench" / "data" / "models" / "sig_bak_ovr.onnx",
    )
    parser.add_argument(
        "--no-dnsmos",
        action="store_true",
        help="skip DNSMOS (the model or onnxruntime is unavailable)",
    )
    args = parser.parse_args()

    results = json.loads((args.out_dir / "results.json").read_text())
    session = None
    model_sha = None
    if not args.no_dnsmos:
        import onnxruntime as ort

        if not args.model.is_file():
            raise SystemExit(
                f"DNSMOS model missing: {args.model} (run scripts/fetch_bench_data.py)"
            )
        model_sha = hashlib.sha256(args.model.read_bytes()).hexdigest()
        session = ort.InferenceSession(str(args.model), providers=["CPUExecutionProvider"])

    clean_cache: dict[str, np.ndarray] = {}
    cases = []
    for case in results["cases"]:
        case_id = case["id"]
        clean_path = args.out_dir / case_id / "clean.wav"
        if case_id not in clean_cache:
            rate, clean = load_wav(clean_path)
            clean_cache[case_id] = to_16k(rate, clean)
        clean = clean_cache[case_id]
        variants = {}
        for key, variant in case["variants"].items():
            if not variant.get("wav"):
                continue
            rate, degraded = load_wav(args.out_dir / variant["wav"])
            degraded = to_16k(rate, degraded)
            entry = {"si_sdr_db": variant["si_sdr_db"]}
            entry["pesq_wb"] = pesq_wb(clean, degraded)
            entry["stoi"] = stoi_16k(clean, degraded)
            if session is not None:
                sig, bak, ovr = dnsmos(session, degraded)
                entry["dnsmos_sig"] = float(sig)
                entry["dnsmos_bak"] = float(bak)
                entry["dnsmos_ovr"] = float(ovr)
            variants[key] = entry
        cases.append(
            {
                "id": case_id,
                "speech": case["speech"],
                "degradation": case["degradation"],
                "variants": variants,
            }
        )
        print(f"{case_id}: " + ", ".join(variants))

    by_variant: dict[str, dict] = {}
    by_degradation: dict[str, dict] = {}
    for case in cases:
        for key, entry in case["variants"].items():
            by_variant.setdefault(key, {})[case["id"]] = entry
            by_degradation.setdefault(case["degradation"], {}).setdefault(key, {})[
                case["id"]
            ] = entry

    metrics = {
        "generated": np.datetime64("now", "s").astype(str),
        "host": {
            "hostname": socket.gethostname(),
            "platform": platform.platform(),
            "python": platform.python_version(),
            "cpus": platform.machine(),
        },
        "versions": {
            "numpy": version("numpy"),
            "scipy": version("scipy"),
            "pesq": version("pesq"),
            "pystoi": version("pystoi"),
            "onnxruntime": version("onnxruntime") if session is not None else None,
            "dnsmos_model_sha256": model_sha,
        },
        "cases": cases,
        "summary": {key: summarize(entries) for key, entries in by_variant.items()},
        "by_degradation": {
            degradation: {key: summarize(entries) for key, entries in variants.items()}
            for degradation, variants in by_degradation.items()
        },
    }
    (args.out_dir / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print(f"wrote {args.out_dir / 'metrics.json'}")


if __name__ == "__main__":
    main()
