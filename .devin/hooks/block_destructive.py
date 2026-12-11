#!/usr/bin/env python3
"""PreToolUse hook: block destructive commands for the Strata repo.

Reads the hook event JSON on stdin. Prints {"decision": "block", "reason": ...}
and exits 0 to block; exits 0 silently to allow. Fails open on any error so a
broken hook never wedges the agent — the permission system remains the backstop.
"""

import json
import re
import shlex
import sys


def _commands(payload):
    """Extract shell command strings from the tool input."""
    tool_input = payload.get("tool_input") or {}
    out = []
    for key in ("command", "text_input", "bytes_input"):
        value = tool_input.get(key)
        if isinstance(value, str) and value.strip():
            out.append(value)
    return out


def _block(reason):
    print(json.dumps({"decision": "block", "reason": reason}))
    sys.exit(0)


def _tokens(cmd):
    try:
        return shlex.split(cmd)
    except ValueError:
        return cmd.split()


def _simple_command(tokens):
    """Return tokens of each simple command (split on &&, ||, ;, |)."""
    groups, current = [], []
    for tok in tokens:
        if tok in ("&&", "||", ";", "|"):
            if current:
                groups.append(current)
                current = []
        else:
            current.append(tok)
    if current:
        groups.append(current)
    return groups


def check(cmd):
    """Return a block reason string, or None to allow."""
    # Fast substring checks for unambiguous patterns.
    if re.search(r"\bgit\s+push\b[^\n|;&]*?(--force\b|-f\b|--force-with-lease\b|--mirror\b)", cmd):
        return "force-push rewrites remote history; Strata forbids it (AGENTS.md). Push a normal branch instead."
    if re.search(r"\bgit\s+reset\s+--hard\b", cmd):
        return "git reset --hard discards uncommitted work; forbidden without explicit user approval."
    if re.search(r"\bgit\s+clean\s+[^\n|;&]*-[a-zA-Z]*f", cmd):
        return "git clean -f deletes untracked files irreversibly; forbidden without explicit user approval."
    if re.search(r"\bgit\s+branch\s+-D\b", cmd):
        return "git branch -D force-deletes a branch, possibly with unmerged work."
    if re.search(r"\bgit\s+tag\s+-d\b", cmd):
        return "git tag -d deletes tags; release-plz owns release tags."
    if re.search(r"\bgit\s+checkout\s+--", cmd):
        return "git checkout -- discards uncommitted changes to files."
    if re.search(r"\bgit\s+restore\b(?![^\n|;&]*--staged)", cmd):
        return "git restore discards uncommitted changes to files (use --staged to unstage safely)."
    if re.search(r"\bsudo\b", cmd):
        return "sudo/privilege escalation is not permitted for agent sessions."
    if re.search(r"\b(shutdown|reboot|mkfs|fdisk)\b", cmd):
        return "system-level destructive command blocked."
    if re.search(r"\bdd\s+.*\bof=/dev/", cmd):
        return "raw device writes via dd are blocked."

    # rm -rf / rm -fr: parse per simple command and check flags + targets.
    for group in _simple_command(_tokens(cmd)):
        for i, tok in enumerate(group):
            if tok == "rm" or (tok.endswith("/rm") and "/" in tok):
                flags, paths = "", []
                for arg in group[i + 1:]:
                    if arg.startswith("-") and not paths:
                        flags += arg.lstrip("-")
                    elif arg == "--":
                        continue
                    else:
                        paths.append(arg)
                recursive = "r" in flags or "R" in flags
                force = "f" in flags
                if recursive and force and paths:
                    allowed = all(
                        p.startswith("target/") or p.startswith("/tmp") or p == "target"
                        for p in paths
                    )
                    if not allowed:
                        return (
                            "rm -rf outside target/ or /tmp is blocked; delete specific "
                            "files instead, or ask the user."
                        )
    return None


def main():
    try:
        payload = json.load(sys.stdin)
    except Exception:
        return  # fail open
    for cmd in _commands(payload):
        reason = check(cmd)
        if reason:
            _block(reason)


if __name__ == "__main__":
    main()
