"""Summarize an 8.3.27 lab run without losing per-case evidence."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re

from corpus import compare, save
from coverage_lab import ROOT


def load(path):
    try:
        # A concurrent case may be replacing its checkpoint. The final per-stage
        # report is used once present; a transient read is not a test failure.
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return None


def read_log(case, stage):
    for suffix in ("stderr", "stdout"):
        p = case / (stage.replace(".", "_") + "." + suffix)
        if p.is_file() and 0 < p.stat().st_size <= 100 * 1024 * 1024:
            raw = p.read_text(encoding="utf-8-sig", errors="replace")
            at = raw.find("\n{")
            prefix = "" if raw.lstrip().startswith("{") else raw[:at] if at >= 0 else raw
            try:
                report = json.loads(raw[len(prefix):])
            except ValueError:
                continue
            if isinstance(report, dict):
                report["_diagnostic_prefix"] = prefix
                return report
    return {}


def clean(detail, case):
    text = detail.replace(str(case), "<CASE>").replace(case.as_posix(), "<CASE>")
    return re.sub(r"\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b", "<UUID>", text, flags=re.I)


def descriptor(tag, state, report, case):
    if state.get("class") == "output-difference":
        for difference in ("missing", "extra", "different"):
            count = Counter(p.split("/", 1)[0] for p in state.get(difference, []))
            for family, n in count.items():
                yield "output-difference", f"{difference}: {family}", n
        return
    property_default = re.compile(r"Configuration <([^>]+)>.*no corpus shows", re.S)
    reasons = report.get("errors", ())
    if reasons:
        for error in reasons:
            code = error.get("code", "process-failure")
            detail = clean(error.get("message", code), case)
            if code == "configuration_not_exported":
                slots = sorted(set(re.findall(r"Configuration field (\d+) holds .*?; every known configuration holds",
                                              report.get("_diagnostic_prefix", ""))))
                if slots:
                    for slot in slots:
                        yield "configuration-reader-nondefault-slot", slot, 1
                    continue
                for entry in report.get("export", {}).get("storage", {}).get("entries", ()):
                    msg = entry.get("message", "")
                    if "Configuration.xml not written" in msg:
                        detail += ": " + clean(msg, case)
                        break
            if code == "base_free_compile_failed" and "rows of the tree" in detail:
                rows = []
                for line in detail.splitlines()[1:]:
                    if re.match(r"^\S.*?\.xml\b.*?: ", line):
                        rows.append(line.partition(": ")[2])
                    elif rows:
                        rows[-1] += " " + line.strip()
                for row in rows:
                    reason = row
                    subcode = code
                    rules = (
                        ("MXL source cannot be compiled:", "mxl-writer"),
                        ("Role rights writer refused:", "rights-writer"),
                        ("the native form writer refuses it:", "form-writer"),
                        ("unsupported AdditionalIndexes:", "additional-indexes-writer"),
                    )
                    for marker, category in rules:
                        if marker in row:
                            reason = row.partition(marker)[2].strip()
                            subcode = category
                            break
                    if reason.startswith("unsupported object category:"):
                        reason = reason.split(" in ", 1)[0]
                    match = property_default.search(reason)
                    if match:
                        subcode, reason = "configuration-default-only", match[1]
                    yield subcode, reason, 1
                if rows:
                    continue
            matches = property_default.findall(detail)
            if matches:
                for name in sorted(set(matches)):
                    yield "configuration-default-only", name, 1
            else:
                yield code, detail, 1
    else:
        yield state.get("class", "unknown"), clean(state.get("error", tag), case), 1


def summarize(run):
    result = {"stages": {}, "failure_groups": []}
    groups = defaultdict(lambda: {"case_occurrences": Counter(), "occurrences": 0})
    for name in ("properties", "families", "full"):
        path = run / name
        tools = load(path / "tools.json") or {}
        final = load(path / "report.json")
        rows = final if isinstance(final, list) else (
            [r for f in path.glob("*/result.json") if (r := load(f)) is not None] if path.is_dir() else []
        )
        stats = Counter()
        family_counts = Counter()
        cases = []
        for row in rows:
            case = path / row["case"]
            checks = row["checks"]
            changed = row.get("native_changed")
            stats["native-changed"] += changed is True
            stats["native-not-changed"] += changed is False
            stats["finish"] += "compare.build" in checks
            for key, v in checks.items():
                stats[key + (":pass" if v["ok"] else ":" + v.get("class", "fail"))] += 1
            family_counts.update(row.get("families", {}))
            failures = [tag for tag, v in checks.items() if not v["ok"] and v.get("class") != "blocked"]
            records = {tag: read_log(case, tag) for tag in failures + ["engine.resolve", "engine.export"]}
            manifest = next((rec["format"]["manifest"] for rec in records.values()
                             if rec.get("format", {}).get("manifest")), {})
            profile = (row["platform"], manifest.get("configuration_revision"),
                       manifest.get("compatibility"))
            property_name = row.get("mutation", {}).get("property")
            all_reasons = []
            normalized = False
            control = case / "native-control-xml"
            if (control / "Configuration.xml").is_file() and (case / "rebuilt/Configuration.xml").is_file():
                normalized = (not compare(case / "oracle-xml", control)["ok"]
                              and compare(control, case / "rebuilt")["ok"])
                stats["verified-native-normalization"] += normalized
            for tag in failures:
                if tag == "compare.build" and normalized:
                    all_reasons.append((tag, "verified-native-normalization",
                                        "native XML import/export reproduces all differences", 1))
                else:
                    all_reasons.extend((tag, c, d, n)
                                       for c, d, n in descriptor(tag, checks[tag], records[tag], case))
            for tag, check in checks.items():
                for e in check.get("nonadministrative_entries", ()):
                    all_reasons.append((tag, "storage-" + e["disposition"],
                                        clean(e["reason"], case), e["count"]))
            for tag, code, d, n in all_reasons:
                key = (name, tag, *profile, property_name, code, d)
                groups[key]["case_occurrences"][row["case"]] += n
                groups[key]["occurrences"] += n
            cases.append({"case": row["case"], "profile": profile, "mutation": row.get("mutation"),
                          "native_changed": changed, "checks": {tag: v["ok"] for tag, v in checks.items()},
                          "reports": str((case / "result.json").relative_to(run))})
        result["stages"][name] = {
            "status": "complete" if isinstance(final, list) else "running" if path.is_dir() else "pending",
            "expected": len(tools.get("inputs", ())), "tracked": len(rows),
            "stats": stats, "families": family_counts, "cases": sorted(cases, key=lambda x: x["case"]),
        }
    for k, v in sorted(groups.items(), key=lambda e: str(e[0])):
        stage, step, platform, revision, compatibility, prop, code, reason = k
        result["failure_groups"].append({
            "stage": stage, "step": step, "platform": platform, "revision": revision,
            "compatibility": compatibility, "property": prop, "code": code, "reason": reason,
            "occurrences": v["occurrences"], "cases": sorted(v["case_occurrences"]),
            "case_occurrences": dict(sorted(v["case_occurrences"].items())),
        })
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    args = parser.parse_args()
    run = args.run.resolve(strict=True)
    if not run.is_relative_to(ROOT / "lab") or run == ROOT / "lab":
        parser.error("run must be inside this checkout's lab directory")
    result = summarize(run)
    save(run / "summary.json", result)
    print(json.dumps({key: {"status": row["status"], "expected": row["expected"],
                            "complete": row["stats"]["finish"]}
                      for key, row in result["stages"].items()}, ensure_ascii=False))
    print("Failure groups:", len(result["failure_groups"]))


if __name__ == "__main__":
    main()
