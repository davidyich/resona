"""List the benchmark filenames or score JSONL from the fleurs example."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import unicodedata


def words(text):
    text = unicodedata.normalize("NFKC", text).lower().replace("ё", "е")
    return re.findall(r"[^\W_]+", re.sub("['’‘]", "", text))


def references(tsv):
    rows = [line.split("\t") for line in tsv.read_text(encoding="utf-8").splitlines()]
    rows.sort(key=lambda r: hashlib.sha256(r[1].encode("utf-8")).digest())
    refs, seen = {}, set()
    for gender in ("MALE", "FEMALE"):
        count = 0
        for row in rows:
            if row[-1] != gender or row[0] in seen:
                continue
            seen.add(row[0])
            refs[row[1]] = words(row[2])
            count += 1
            if count == 50:
                break
    if len(refs) != 100:
        raise ValueError(f"{tsv}: incomplete FLEURS sample")
    return refs


def distance(reference, prediction):
    row = list(range(len(prediction) + 1))
    for i, x in enumerate(reference, 1):
        previous, row = row, [i]
        for j, y in enumerate(prediction, 1):
            row.append(min(row[-1] + 1, previous[j] + 1, previous[j - 1] + (x != y)))
    return row[-1]


def score(refs, path):
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8-sig").splitlines()]
    if sorted(refs) != sorted(r["file"] for r in rows):
        raise ValueError(f"{path}: missing, extra or duplicate clips")
    total = sum(map(len, refs.values()))
    errors = sum(distance(refs[r["file"]], words(r["text"])) for r in rows)
    elapsed = sum(r["ms"] for r in rows) / 1000
    duration = sum(r["samples"] for r in rows) / 16000
    empty = sum(not r["text"].strip() for r in rows)
    print(f"{path.name}  {errors}/{total}  WER {100*errors/total:.2f}%  "
          f"{duration:.2f}s in {elapsed:.3f}s  {duration/elapsed:.2f}x  empty {empty}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tsv", type=Path)
    parser.add_argument("results", type=Path, nargs="*")
    args = parser.parse_args()
    refs = references(args.tsv)
    if not args.results:
        print(*sorted(refs), sep="\n")
    for result in args.results:
        score(refs, result)
