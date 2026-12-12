# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security vulnerabilities.

Use GitHub's private vulnerability reporting:
**Security → Report a vulnerability** on the repository page
(<https://github.com/syntacticsinner/strata/security/advisories/new>).

You should receive an acknowledgement within a few days. Please include
details of the vulnerability, affected versions/commits, and any
reproduction steps.

## Scope

Strata analyzes source code, build files, and project metadata —
including repositories it does not control. Security issues in how
Strata parses or handles **untrusted input** (malformed source,
hostile build manifests, path traversal in analysis output) are
in scope and of particular interest.

## Supported versions

Strata is pre-1.0 (`0.x`). Only the latest release on `main` receives
security fixes.
