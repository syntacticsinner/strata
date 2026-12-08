#!/usr/bin/env python3
"""Example Strata plugin (protocol v1).

Reads one JSON request from stdin and writes one JSON response to
stdout. See docs/decisions/plugin-runtime.md for the protocol.
"""

import json
import sys

PROTOCOL_VERSION = 1


def respond(ok, output=None, error=None):
    response = {"protocol": PROTOCOL_VERSION, "ok": ok}
    if output is not None:
        response["output"] = output
    if error is not None:
        response["error"] = error
    sys.stdout.write(json.dumps(response) + "\n")
    sys.stdout.flush()


def main():
    try:
        request = json.loads(sys.stdin.read())
    except Exception as exc:  # noqa: BLE001 - report any parse failure
        respond(False, error=f"invalid request JSON: {exc}")
        return 0

    if request.get("protocol") != PROTOCOL_VERSION:
        respond(False, error="unsupported protocol version")
        return 0

    command = request.get("command")
    if command == "ping":
        respond(True, {"pong": True, "plugin": "echo"})
    elif command == "echo":
        respond(True, {"echo": request.get("input")})
    else:
        respond(False, error=f"unknown command: {command}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
