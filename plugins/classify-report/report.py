#!/usr/bin/env python3
"""Example Strata plugin (protocol v1) consuming strata-entities payloads.

`strata concepts <dir> --export entities.json` produces a
`strata-entities/1` document (`profiles` + `classifications`). This
plugin demonstrates the two canonical uses of that payload:

- `summarize`: verdict counts per concept over the classifications.
- `navigate`: fetch one entity profile (concept-to-code drill-down) by
  entity id. Build the input with e.g.:
      jq '{profiles, entity_id: "function:app/src/lib.rs::transform_record"}' \
        entities.json > in.json
      strata plugin run plugins/classify-report navigate --input in.json

See docs/decisions/plugin-runtime.md for the protocol.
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


def summarize(data):
    classifications = data.get("classifications")
    if not isinstance(classifications, list):
        return {"found": False, "error": "input has no 'classifications' array"}
    totals = {"match": 0, "candidate": 0, "rejected": 0}
    by_concept = {}
    for c in classifications:
        if not isinstance(c, dict):
            continue
        verdict = c.get("verdict")
        concept = c.get("concept", "<unknown>")
        if verdict in totals:
            totals[verdict] += 1
        slot = by_concept.setdefault(concept, {"match": 0, "candidate": 0, "rejected": 0})
        if verdict in slot:
            slot[verdict] += 1
    profiles = data.get("profiles")
    return {
        "found": True,
        "totals": totals,
        "by_concept": by_concept,
        "entities": len(profiles) if isinstance(profiles, list) else None,
        "classifications": len(classifications),
    }


def navigate(data):
    profiles = data.get("profiles")
    entity_id = data.get("entity_id")
    if not isinstance(profiles, list) or not isinstance(entity_id, str):
        return {"found": False, "error": "input needs 'profiles' array and 'entity_id' string"}
    for p in profiles:
        entity = p.get("entity", {}) if isinstance(p, dict) else {}
        if entity.get("id") == entity_id:
            loc = p.get("location") or {}
            cls = [
                {
                    "concept": c.get("concept"),
                    "verdict": c.get("verdict"),
                    "version": c.get("concept_version"),
                }
                for c in data.get("classifications", [])
                if isinstance(c, dict)
                and (c.get("entity") or {}).get("id") == entity_id
            ]
            return {
                "found": True,
                "entity": entity,
                "language": p.get("language"),
                "location": loc,
                "doc": p.get("doc"),
                "classifications": cls,
                "source": p.get("source"),
            }
    return {"found": False, "entity_id": entity_id}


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
    data = request.get("input") or {}
    if not isinstance(data, dict):
        respond(False, error="input must be a JSON object")
        return 0

    if command == "summarize":
        respond(True, summarize(data))
    elif command == "navigate":
        respond(True, navigate(data))
    else:
        respond(False, error=f"unknown command: {command}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
