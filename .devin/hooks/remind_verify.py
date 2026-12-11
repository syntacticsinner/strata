#!/usr/bin/env python3
"""PostToolUse hook: remind to verify after Rust file edits.

Fires after edit/write tool calls. If the touched file is a .rs file, injects
a one-line reminder to run fmt/tests before committing — at most once per
turn (keyed on session_id + prompt_id) to avoid noise. Fails open silently.
"""

import json
import os
import sys
import tempfile


def main():
    payload = json.load(sys.stdin)
    tool_input = payload.get("tool_input") or {}
    path = tool_input.get("file_path") or tool_input.get("path") or ""
    if not path.endswith(".rs"):
        return

    session_id = payload.get("session_id", "unknown")
    prompt_id = payload.get("prompt_id", "noprompt")
    key = f"{session_id}:{prompt_id}:{os.path.basename(path)}"
    marker_dir = os.path.join(tempfile.gettempdir(), "strata-remind-verify")
    marker = os.path.join(marker_dir, key.replace("/", "_"))
    try:
        os.makedirs(marker_dir, exist_ok=True)
        if os.path.exists(marker):
            return
        open(marker, "w").close()
    except OSError:
        pass  # fail open: still emit the reminder

    print(
        json.dumps(
            {
                "hookSpecificOutput": {
                    "hookEventName": "PostToolUse",
                    "additionalContext": (
                        f"Edited {os.path.basename(path)} (Rust). Before "
                        "committing: run cargo fmt on touched files and the "
                        "affected tests — /verify runs the full CI suite."
                    ),
                }
            }
        )
    )


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit(0)
