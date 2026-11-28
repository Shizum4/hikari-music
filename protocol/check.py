#!/usr/bin/env python3
"""Hikari Music sync protocol self-check, and the reference merge both apps mirror.

    python3 protocol/check.py

1. every fixtures/valid/<schema>.<name>.json validates against schema/<schema>.json
2. every fixtures/invalid/<schema>.<name>.json does NOT validate (so the check is not vacuous)
3. every fixtures/merge/*.json is a valid merge-case, map keys match their items, and
   merge(local, remote) == merge(remote, local) == expected, merge(expected, expected) == expected
"""
import json
import sys
from pathlib import Path

try:
    from jsonschema import Draft202012Validator
    from referencing import Registry, Resource
except ImportError:
    sys.exit("needs the jsonschema package (pacman -S python-jsonschema or pip install jsonschema)")

HERE = Path(__file__).resolve().parent
HISTORY_CAP = 5000


# ---------- reference merge (docs/SYNC.md "Merge rules") ----------

def canon(x):
    """Last-resort tie-break key: compact JSON, keys sorted, non-ASCII kept, compared as UTF-8 bytes."""
    return json.dumps(x, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def win(a, b):
    """Last writer wins: newer `at`; same `at`: the tombstone; still equal: the larger canonical JSON."""
    if a["at"] != b["at"]:
        return a if a["at"] > b["at"] else b
    if bool(a.get("deleted")) != bool(b.get("deleted")):
        return a if a.get("deleted") else b
    return a if canon(a) >= canon(b) else b


def merge_map(a, b):
    out = dict(a)
    for k, v in b.items():
        out[k] = win(out[k], v) if k in out else v
    return out


def merge(local, remote):
    if local["profile"]["id"] != remote["profile"]["id"]:
        raise ValueError("different profiles are never merged")
    events = {}
    for e in local["history"] + remote["history"]:
        events[e["id"]] = win(events[e["id"]], e) if e["id"] in events else e
    history = sorted(events.values(), key=lambda e: (e["at"], e["id"]), reverse=True)[:HISTORY_CAP]
    return {
        "v": 1,
        "profile": win(local["profile"], remote["profile"]),
        "likes": {k: merge_map(local["likes"][k], remote["likes"][k]) for k in ("songs", "albums", "playlists", "artists")},
        "playlists": merge_map(local["playlists"], remote["playlists"]),
        "history": history,
        "downloads": merge_map(local["downloads"], remote["downloads"]),
        "settings": merge_map(local["settings"], remote["settings"]),
    }


def key_errors(doc):
    """Map keys of likes and downloads must be source:id of their item."""
    bad = []
    maps = [("likes." + k, doc["likes"][k]) for k in doc["likes"]] + [("downloads", doc["downloads"])]
    for where, m in maps:
        for k, e in m.items():
            if "item" in e and k != e["item"]["source"] + ":" + e["item"]["id"]:
                bad.append(f"{where}[{k}] holds {e['item']['source']}:{e['item']['id']}")
    return bad


# ---------- checks ----------

def main():
    schemas = {p.stem: json.loads(p.read_text()) for p in sorted((HERE / "schema").glob("*.json"))}
    registry = Registry().with_resources((s["$id"], Resource.from_contents(s)) for s in schemas.values())
    validators = {}
    for name, s in schemas.items():
        Draft202012Validator.check_schema(s)
        validators[name] = Draft202012Validator(s, registry=registry)

    fails, count = [], 0

    def errors(schema, doc):
        return [f"{'/'.join(map(str, e.absolute_path)) or '<root>'}: {e.message[:200]}" for e in validators[schema].iter_errors(doc)]

    for kind in ("valid", "invalid"):
        for p in sorted((HERE / "fixtures" / kind).glob("*.json")):
            count += 1
            schema = p.name.split(".")[0]
            if schema not in validators:
                fails.append(f"{p.name}: no schema/{schema}.json")
                continue
            errs = errors(schema, json.loads(p.read_text()))
            if kind == "valid" and errs:
                fails.append(f"{kind}/{p.name}: " + "; ".join(errs))
            if kind == "invalid" and not errs:
                fails.append(f"{kind}/{p.name}: validated but must not")

    for p in sorted((HERE / "fixtures" / "merge").glob("*.json")):
        count += 1
        case = json.loads(p.read_text())
        errs = errors("merge-case", case)
        if errs:
            fails.append(f"merge/{p.name}: " + "; ".join(errs))
            continue
        for side in ("local", "remote", "expected"):
            fails += [f"merge/{p.name} {side}: {e}" for e in key_errors(case[side])]
        l, r, e = case["local"], case["remote"], case["expected"]
        for label, got in (("merge(local, remote)", merge(l, r)), ("merge(remote, local)", merge(r, l)),
                           ("merge(expected, expected)", merge(e, e))):
            if got != e:  # dict == compares parsed JSON: key order free, array order significant
                fails.append(f"merge/{p.name}: {label} != expected\n  got {json.dumps(got, sort_keys=True)}")

    for f in fails:
        print("FAIL", f)
    print(f"{count} fixtures, {len(fails)} failures")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
