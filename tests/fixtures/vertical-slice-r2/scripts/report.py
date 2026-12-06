#!/usr/bin/env python3
"""Summarize the JSON-lines output produced by the Rust transform step."""

import json
import sys


def summarize(records: list) -> str:
    """Return a one-line summary of parsed JSON records."""
    total = sum(r["amount"] for r in records)
    return f"records={len(records)} total_amount={total:g}"


def main(path: str, verbose: bool = False) -> int:
    total = 0.0
    count = 0
    records = []
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            record = json.loads(line)
            records.append(record)
            total += record["amount"]
            count += 1
    if verbose:
        print(summarize(records))
    else:
        print(f"records={count} total_amount={total:g}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
