#!/usr/bin/env python3
"""Summarize the JSON-lines output produced by the Rust transform step."""

import json
import sys


def main(path: str) -> int:
    total = 0.0
    count = 0
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            record = json.loads(line)
            total += record["amount"]
            count += 1
    print(f"records={count} total_amount={total:g}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
