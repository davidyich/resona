"""Refresh offline Handy measurements from a pinned, independently reviewed T3 catalog."""
import argparse
import hashlib
import json
import math
from pathlib import Path
from urllib.request import urlopen

SOURCE = "https://raw.githubusercontent.com/pingdotgg/t3code/v0.1.18/apps/server/src/speech/catalog.json"
DIGEST = "09766b3ef7a18299c66a1b06e477957fea725b06e2ffff8eb1798dff861ac2fe"
SPEECH = Path(__file__).resolve().parents[1] / "rust/crates/audio/src/speech"
LANGUAGES = ("ru", "en", "uk", "zh", "es", "pt")


def extract(raw):
    if hashlib.sha256(raw).hexdigest() != DIGEST:
        raise ValueError("Unexpected upstream catalog revision")
    by_hash = {row["sha256"]: row for row in json.loads(raw)["models"]}
    measurements = {}
    for spec in json.loads((SPEECH / "models.json").read_text(encoding="utf-8")):
        model = by_hash.get(spec["sha256"])
        if not model or not model.get("benchmark"):
            continue
        if model["size"] != spec["bytes"]:
            raise ValueError(spec["id"])
        stats = model["benchmark"]
        cpu = stats["secondsPer30s"]["cpu"]
        errors = {
            code: stats["accuracy"][code]["errorPercent"]
            for code in LANGUAGES
            if code in model["languages"] and code in stats["accuracy"]
        }
        if not errors or cpu <= 0 or not all(math.isfinite(x) and x >= 0 for x in [cpu, *errors.values()]):
            raise ValueError(model["id"])
        measurements[spec["id"]] = {
            "sha256": model["sha256"],
            "seconds_per_30s": cpu,
            "streaming": model["supportsStreaming"],
            "errors": errors,
        }
    return {"source": SOURCE, "sha256": DIGEST, "models": measurements}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", nargs="?", type=Path, help="Local copy of the pinned JSON")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.catalog:
        data = args.catalog.read_bytes()
    else:
        with urlopen(SOURCE, timeout=30) as response:
            data = response.read()
    output = SPEECH / "models/handy.json"
    text = json.dumps(extract(data), indent=2) + "\n"
    if args.check:
        if text != output.read_text(encoding="utf-8"):
            raise SystemExit("Stale speech benchmarks")
    else:
        output.write_bytes(text.encode())
