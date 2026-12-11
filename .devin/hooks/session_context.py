#!/usr/bin/env python3
"""SessionStart hook: inject compact repo orientation context.

Prints a hookSpecificOutput JSON object with additionalContext summarizing the
git state (branch, dirty files, last commit) so sessions orient quickly.
Fails silently (exit 0, no output) outside a git repo or on any error.
"""

import json
import subprocess
import sys


def _git(*args):
    try:
        return subprocess.run(
            ["git", *args],
            capture_output=True,
            text=True,
            timeout=5,
        ).stdout.strip()
    except Exception:
        return ""


def main():
    branch = _git("branch", "--show-current") or "(detached HEAD)"
    dirty = _git("status", "--porcelain")
    dirty_count = len([l for l in dirty.splitlines() if l.strip()])
    last = _git("log", "-1", "--format=%h %s")
    upstream = _git("rev-list", "--left-right", "--count", "HEAD...@{upstream}")

    lines = [
        "Strata repo session context:",
        f"- Branch: {branch}",
        f"- Uncommitted changed files: {dirty_count}",
        f"- Last commit: {last or '(none)'}",
    ]
    if upstream:
        ahead, behind = upstream.split()
        if ahead != "0" or behind != "0":
            lines.append(f"- vs upstream: {ahead} ahead, {behind} behind")
    lines.append(
        "- Start with AGENTS.md routing; roadmap work items live in "
        "docs/development/implementation-roadmap.md."
    )

    context = "\n".join(lines)
    print(
        json.dumps(
            {
                "hookSpecificOutput": {
                    "hookEventName": "SessionStart",
                    "additionalContext": context,
                }
            }
        )
    )


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit(0)
