#!/usr/bin/env python3
"""PreToolUse hook: block destructive commands for the Strata repo.

Reads the hook event JSON on stdin. Prints {"decision": "block", "reason": ...}
and exits 0 to block; exits 0 silently to allow. Fails open on any error so a
broken hook never wedges the agent — the permission system remains the backstop.

Policy: irreversible or history-rewriting operations are blocked; recoverable
ones (soft/mixed resets, merge --abort, stash, rm of single files) are allowed.
Sanctioned escape hatches are documented in agent-kickoff-prompt.md.
"""

import json
import os
import re
import shlex
import subprocess
import sys

# Reflog targets that make `git reset --hard` an unambiguous "undo the last
# merge/rebase/pull" operation rather than a blind discard.
_SAFE_HARD_RESET_TARGETS = {"ORIG_HEAD", "@{u}", "@{upstream}", "HEAD@{u}", "HEAD@{upstream}"}

# rm -rf / git clean pathspecs are only allowed under these roots.
_SAFE_DELETE_ROOTS = ("target/", "/tmp")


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


def _simple_commands(tokens):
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


def _norm_path(p):
    """Normalize a path for allowlist checks: strip ./ and trailing slashes."""
    while p.startswith("./"):
        p = p[2:]
    return p.rstrip("/") or p


def _under_safe_root(p):
    p = _norm_path(p)
    return p == "target" or p.startswith("target/") or p.startswith("/tmp")


def _git_parts(group):
    """Split a `git ...` simple command into (subcommand, args), skipping
    git's global options. Returns (None, []) if not a git invocation."""
    if not group:
        return None, []
    exe = os.path.basename(group[0])
    if exe != "git":
        return None, []
    i = 1
    # Global options that consume a separate value argument.
    value_opts = {"-C", "-c", "--git-dir", "--work-tree", "--exec-path", "--namespace"}
    while i < len(group):
        tok = group[i]
        if tok in value_opts:
            i += 2
            continue
        if tok.startswith("-"):
            i += 1  # --no-pager, --paginate, --git-dir=..., etc.
            continue
        break
    if i >= len(group):
        return None, []
    return group[i], group[i + 1 :]


def _flag_args(args):
    """Split args into (flags, positionals); '--' ends flag parsing."""
    flags, pos, end = [], [], False
    for a in args:
        if end:
            pos.append(a)
        elif a == "--":
            end = True
        elif a.startswith("-") and a != "-":
            flags.append(a)
        else:
            pos.append(a)
    return flags, pos


def _has_short_flag(flags, letter):
    """True if any short-option cluster contains `letter` (e.g. -fu, -fd)."""
    for f in flags:
        if f.startswith("--"):
            continue
        if letter in f[1:]:
            return True
    return False


def _current_branch():
    try:
        return subprocess.run(
            ["git", "branch", "--show-current"],
            cwd=os.getcwd(),
            timeout=5,
            capture_output=True,
            text=True,
        ).stdout.strip()
    except Exception:
        return ""


_PROTECTED_BRANCHES = {"main", "master"}


def _refspec_dest(spec, current):
    """Destination branch of a push refspec (`src:dst`, `dst`, or `HEAD`)."""
    dst = spec.split(":", 1)[1] if ":" in spec else spec
    dst = dst.strip()
    if dst == "HEAD":
        dst = current
    for prefix in ("refs/heads/", "refs/remotes/"):
        if dst.startswith(prefix):
            dst = dst[len(prefix) :]
    return dst


def _check_git_push(args):
    flags, pos = _flag_args(args)
    all_args = flags + pos
    # Remote deletion: `git push --delete`, `git push origin :branch`,
    # `git push origin --delete`. The sanctioned cleanup path is
    # `gh pr merge --delete-branch`.
    if "--delete" in flags or "--mirror" in flags:
        return "git push --delete/--mirror removes remote refs; use `gh pr merge --delete-branch` for merged branches instead."
    for a in pos:
        if a.startswith(":") or a.startswith("+"):
            return "git push refspecs starting with ':' delete remote refs and '+' force-update them; both are blocked. Push a normal branch instead."
    # Force pushes, incl. combined short flags (-fu) and --force* variants.
    for a in all_args:
        if a.startswith("--force") or a.startswith("--mirror"):
            return "force-push rewrites remote history; Strata forbids it (AGENTS.md). Push a normal branch or open a revert PR instead."
    if _has_short_flag(flags, "f"):
        return "force-push rewrites remote history; Strata forbids it (AGENTS.md). Push a normal branch or open a revert PR instead."
    # Never push to the protected branches directly — PRs only.
    current = _current_branch()
    # First positional is the repository; the rest are refspecs. With no
    # refspecs, push updates the current branch's upstream.
    refspecs = pos[1:] if pos else []
    if refspecs:
        for spec in refspecs:
            if _refspec_dest(spec, current) in _PROTECTED_BRANCHES:
                return (
                    "pushing directly to main/master is forbidden; open a PR "
                    "instead (branching-strategy.md)."
                )
    elif current in _PROTECTED_BRANCHES:
        return (
            f"`git push` while on {current} pushes to the protected branch; "
            "open a PR instead (branching-strategy.md)."
        )
    return None


def _check_git_reset(args):
    flags, pos = _flag_args(args)
    if "--hard" not in flags:
        return None
    targets = [p for p in pos]
    if targets and all(t in _SAFE_HARD_RESET_TARGETS for t in targets):
        return None
    return (
        "git reset --hard discards uncommitted work. Only `git reset --hard "
        "ORIG_HEAD` / `@{u}` (undo the last merge/rebase/pull) is allowed; "
        "otherwise commit or stash your work first, or ask the user."
    )


def _check_git_clean(args):
    flags, pos = _flag_args(args)
    # `git clean` requires -f/--force or -n (dry run); only forced cleans delete.
    force = "--force" in flags or _has_short_flag(flags, "f")
    if not force:
        return None
    if pos and all(_under_safe_root(p) for p in pos):
        return None
    return (
        "git clean -f deletes untracked files irreversibly; only pathspecs under "
        "target/ are allowed. Delete specific files instead, or ask the user."
    )


def _check_git_branch(args):
    flags, pos = _flag_args(args)
    # -d (lowercase) is safe: git refuses to delete unmerged branches.
    # -D or a cluster containing D forces deletion of possibly-unmerged work.
    if not _has_short_flag(flags, "D"):
        return None
    names = [p for p in pos if not p.startswith("-")]
    if not names:
        return "git branch -D requires a branch name."
    for name in names:
        try:
            merged = subprocess.run(
                ["git", "merge-base", "--is-ancestor", name, "HEAD"],
                cwd=os.getcwd(),
                timeout=5,
                capture_output=True,
            ).returncode == 0
        except Exception:
            merged = False
        if not merged:
            return (
                f"git branch -D {name} may discard unmerged work. Use `git branch -d` "
                "(refuses unmerged branches) or ask the user to confirm deletion."
            )
    return None


def _check_git_checkout_switch(sub, args):
    flags, pos = _flag_args(args)
    if "--" in args:
        return (
            f"git {sub} -- <paths> discards uncommitted changes to those paths; "
            "commit or stash first, or restore via `git show HEAD:<path> > <path>`."
        )
    if sub == "checkout" and ("-f" in flags or "--force" in flags):
        return "git checkout -f discards uncommitted changes; commit or stash first."
    if sub == "switch" and (
        "--discard-changes" in flags or "-f" in flags or "--force" in flags
    ):
        return "git switch -f/--discard-changes discards uncommitted changes; commit or stash first."
    if any(p in (".", "..") for p in pos):
        return f"git {sub} <path> restores files from HEAD, discarding local edits; use `git show HEAD:<path> > <path>` for a single file instead."
    return None


def _check_git_restore(args):
    flags, pos = _flag_args(args)
    staged = "--staged" in flags or _has_short_flag(flags, "S")
    worktree = "--worktree" in flags or _has_short_flag(flags, "W")
    conflict = {"--ours", "--theirs", "--merge"} & set(flags)
    # Default action (no -S/-W) restores the worktree.
    if worktree or conflict or not staged:
        return (
            "git restore discards uncommitted changes to files. Only "
            "`git restore --staged` (unstage) is allowed; to recover file "
            "contents use `git show HEAD:<path> > <path>`."
        )
    return None


def _check_git_tag(args):
    flags, _ = _flag_args(args)
    if "-d" in flags or "--delete" in flags:
        return "git tag -d deletes tags; release-plz owns release tags."
    return None


def _check_git_stash(args):
    flags, pos = _flag_args(args)
    sub = pos[0] if pos else ""
    if sub in ("drop", "clear"):
        return f"git stash {sub} permanently discards stashed work; ask the user first."
    return None


def _check_git_update_ref(args):
    flags, pos = _flag_args(args)
    if "-d" in flags or "--delete" in flags:
        return "git update-ref -d deletes refs directly, bypassing branch safety checks."
    return None


_GIT_SUBCOMMAND_CHECKS = {
    "push": _check_git_push,
    "reset": _check_git_reset,
    "clean": _check_git_clean,
    "branch": _check_git_branch,
    "checkout": lambda a: _check_git_checkout_switch("checkout", a),
    "switch": lambda a: _check_git_checkout_switch("switch", a),
    "restore": _check_git_restore,
    "tag": _check_git_tag,
    "stash": _check_git_stash,
    "update-ref": _check_git_update_ref,
}

# Subcommands that rewrite history or expire recovery data.
_GIT_BLOCKED_SUBCOMMANDS = {
    "filter-branch": "git filter-branch rewrites history; forbidden.",
    "filter-repo": "git filter-repo rewrites history; forbidden.",
}


def _check_rm(group):
    """Check an `rm` invocation. ~ expansion is not performed; literal ~ paths
    are treated as unsafe (they won't match the safe-root allowlist)."""
    flags, paths = "", []
    seen_dashdash = False
    for arg in group[1:]:
        if arg == "--" and not seen_dashdash:
            seen_dashdash = True
            continue
        if not seen_dashdash and arg.startswith("-") and arg != "-":
            flags += arg.lstrip("-")
        else:
            paths.append(arg)
    recursive = "r" in flags.lower()
    if recursive and paths and not all(_under_safe_root(p) for p in paths):
        return (
            "rm -r outside target/ or /tmp is blocked (it deletes directories "
            "irreversibly); delete specific files instead, or ask the user."
        )
    return None


def _check_group(group):
    """Return a block reason for one simple command, or None."""
    if not group:
        return None
    exe = os.path.basename(group[0])

    if exe == "rm":
        return _check_rm(group)
    if exe == "find" and "-delete" in group[1:]:
        return "find -delete removes files recursively; delete specific files instead, or ask the user."

    sub, args = _git_parts(group)
    if sub is None:
        return None
    if sub in _GIT_BLOCKED_SUBCOMMANDS:
        return _GIT_BLOCKED_SUBCOMMANDS[sub]
    if sub == "reflog" and args and args[0] in ("expire", "delete"):
        return "git reflog expire/delete destroys recovery points; forbidden without user approval."
    check = _GIT_SUBCOMMAND_CHECKS.get(sub)
    return check(args) if check else None


def check(cmd):
    """Return a block reason string, or None to allow."""
    # Fast substring checks for unambiguous non-git patterns.
    if re.search(r"\bsudo\b", cmd):
        return "sudo/privilege escalation is not permitted for agent sessions."
    if re.search(r"\b(shutdown|reboot|mkfs|fdisk)\b", cmd):
        return "system-level destructive command blocked."
    if re.search(r"\bdd\s+.*\bof=/dev/", cmd):
        return "raw device writes via dd are blocked."

    for group in _simple_commands(_tokens(cmd)):
        reason = _check_group(group)
        if reason:
            return reason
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
