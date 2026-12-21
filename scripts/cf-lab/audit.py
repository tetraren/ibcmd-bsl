"""Compare observed storage revisions separately from native XML equality."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import tempfile

from corpus import attempt, digest, facts, inventory, properties, run, save


def xml_key(tree):
    return hashlib.sha256(json.dumps(inventory(tree), sort_keys=True).encode()).hexdigest()


def measure(engine, cf, uuid):
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        signature = facts(engine, cf, uuid, work)
        run(engine, "cf", "extract", cf, "versions", work / "versions")
        versions = (work / "versions/unpacked.bin").read_text(encoding="utf-8-sig")
        # The clean-room seed contains only unescaped UUID/suffix keys.
        fields = versions.strip().removeprefix("{").removesuffix("}").split(",")
        if fields[0] != "1" or len(fields) < 4 or len(fields) % 2:
            raise ValueError("unexpected versions grammar on clean-room seed")
        names = [name.strip() for name in fields[2::2]]
        return {
            "ok": True, "signature": signature, "declared": int(fields[1]),
            "actual": len(names), "generation_indices": [i for i, n in enumerate(names) if n == '""'],
        }


def audit(engine, folder, report):
    results = {}
    by_xml = defaultdict(list)
    for row in report:
        name = row["case"]
        case = folder / name
        if not row["oracle"]["ok"]:
            results[name] = {"ok": False, "error": "no reference"}
            continue
        source = case / "native.cf"
        if digest(source) != row["oracle"]["cf_sha256"]:
            raise ValueError(f"{name}: native CF changed")
        uuid = properties(case / "native")[1]
        native = attempt(lambda: measure(engine, source, uuid))
        built = attempt(lambda: measure(engine, case / "checks/built.cf", uuid))
        same = native["ok"] and built["ok"] and native["signature"] == built["signature"]
        results[name] = {"native": native, "built": built, "same_signature": same}
        if native["ok"]:
            by_xml[xml_key(case / "native")].append(name)
    ambiguous = [names for names in by_xml.values()
                 if len({json.dumps(results[n]["native"]["signature"]) for n in names}) > 1]
    return {"cases": results, "same_xml_distinct_signatures": ambiguous}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--engine", type=Path, required=True)
    args = parser.parse_args()
    folder = args.folder.resolve()
    report = json.loads((folder / "report.json").read_text(encoding="utf-8"))
    result = audit(args.engine.resolve(strict=True), folder, report)
    save(folder / "audit.json", result)
    print("Different native signatures with identical normalized XML:",
          result["same_xml_distinct_signatures"])
    mismatches = [n for n, r in result["cases"].items() if not r.get("same_signature")]
    print("Missing or different rebuilt signatures:", mismatches)
    raise SystemExit(int(bool(mismatches)))
