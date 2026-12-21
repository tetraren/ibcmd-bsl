"""Research-only native CF corpus. Never used by the standalone converter."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape


ROOT = Path(__file__).resolve().parents[2]
SEED = ROOT / "tests/fixtures/external/home_page/one_column/input.cf"
PROFILES = {
    # Native writer, expected export dialect, expected compatibility.
    "8327": ("8.3.27", "2.20", "Version8_3_27"),
    "851-compat": ("8.5.1", "2.21", "Version8_3_27"),
    "851": ("8.5.1", "2.21", "Version8_5_1"),
}
FACTORS = {
    "IncludeHelpInContents": ("false", "true"),
    "UseManagedFormInOrdinaryApplication": ("false", "true"),
    "UseOrdinaryFormInManagedApplication": ("false", "true"),
    "ObjectAutonumerationMode": ("NotAutoFree", "AutoFree"),
    "DefaultDynamicListSettingsForm": ("", "CommonForm.ФормаСлева", "CommonForm.ФормаСправа"),
    "Comment": ("", "Тест <CF> & «XML»"),
}


def pairs(values):
    return set(itertools.combinations(enumerate(values), 2))


def cases():
    """Baseline, all single changes, then deterministic greedy pair coverage."""
    domains = list(FACTORS.values())
    base = tuple(d[0] for d in domains)
    rows = [base]
    for i, domain in enumerate(domains):
        rows.extend(base[:i] + (v,) + base[i + 1:] for v in domain[1:])
    candidates = {row: pairs(row) for row in itertools.product(*domains)}
    missing = set().union(*candidates.values())
    for row in rows:
        missing -= candidates[row]
    while missing:
        row = max(candidates, key=lambda x: len(candidates[x] & missing))
        rows.append(row)
        missing -= candidates[row]
    return [dict(zip(FACTORS, row)) for row in rows]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def run(exe, *args):
    cmd = [str(exe), *map(str, args)]
    result = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
    if result.returncode:
        detail = (result.stderr or result.stdout).decode("utf-8", "replace")
        try:
            report = json.loads(detail)
        except ValueError:
            report = None
        if isinstance(report, dict):
            errors = [item["message"] for item in report.get("errors", []) if "message" in item]
            failures = []

            def visit(item):
                if isinstance(item, list):
                    for child in item:
                        visit(child)
                elif isinstance(item, dict):
                    if item.get("disposition") == "failed":
                        failures.append(f"{item.get('logical_name')}: {item.get('message')}")
                    for child in item.values():
                        visit(child)

            visit(report)
            detail = "\n".join(errors + failures) or detail
        raise RuntimeError(f"{cmd[1:4]} exit={result.returncode}: {detail[-2000:]}")


def create(native, db, cf=None):
    load = [] if cf is None else [f"--load={cf}"]
    run(native, "infobase", "create", f"--data={db}", *load)


def config(native, db, operation, path):
    run(native, "infobase", "config", operation, f"--data={db}", path)


def properties(tree):
    root = ET.parse(tree / "Configuration.xml").getroot()
    obj = root.find("{*}Configuration")
    if obj is None or obj.find("{*}Properties") is None or "uuid" not in obj.attrib or "version" not in root.attrib:
        raise ValueError("invalid native Configuration envelope")
    values = {e.tag.split("}")[-1]: e.text or "" for e in obj.find("{*}Properties")}
    return root.attrib["version"], obj.attrib["uuid"], values


def edit(tree, changes):
    # Preserve 1C namespace prefixes (also used in QName attribute values).
    path = tree / "Configuration.xml"
    text = path.read_bytes().decode("utf-8-sig")
    for key, value in changes.items():
        pattern = rf"<{key}(?:\s*/>|>[^<]*</{key}>)"
        replacement = f"<{key}>{escape(value)}</{key}>" if value else f"<{key}/>"
        text, count = re.subn(pattern, lambda _: replacement, text)
        if count != 1:
            raise ValueError(f"{key}: expected one scalar, got {count}")
    path.write_bytes(text.encode("utf-8-sig"))


def inventory(tree):
    if os.name == "nt":
        # XML form item directories routinely make an absolute path longer
        # than MAX_PATH once the same tree is nested in an evidence run.
        root = os.path.abspath(tree)
        if not root.startswith("\\\\?\\"):
            root = "\\\\?\\UNC\\" + root[2:] if root.startswith("\\\\") else "\\\\?\\" + root
        tree = Path(root)
    result = {}

    def refuse_unreadable_directory(error):
        raise error

    for directory, _, filenames in os.walk(tree, onerror=refuse_unreadable_directory):
        relative = Path(directory).relative_to(tree)
        for filename in filenames:
            name = (relative / filename).as_posix()
            with open(os.path.join(directory, filename), "rb") as source:
                data = source.read()
            if name == "ConfigDumpInfo.xml":
                data = re.sub(rb' configVersion="[^"]*"', b' configVersion=""', data)
            result[name] = hashlib.sha256(data).hexdigest()
    return result


def compare(reference, actual):
    left, right = inventory(reference), inventory(actual)
    if "Configuration.xml" not in left:
        raise ValueError("incomplete reference")
    return {
        "ok": left == right,
        "missing": sorted(left.keys() - right.keys()),
        "extra": sorted(right.keys() - left.keys()),
        "different": sorted(k for k in left.keys() & right.keys() if left[k] != right[k]),
    }


def facts(engine, cf, uuid, work):
    """Measure raw fields on this seed, not a general CF detector."""
    def extract(key):
        dst = work / key
        run(engine, "cf", "extract", cf, key, dst)
        return (dst / "unpacked.bin").read_bytes().decode("utf-8-sig").replace("\r", "").replace("\n", "")

    version = extract("version")
    if extract("root").split(",")[1:2] != [uuid]:
        raise ValueError("CF root and XML UUID disagree")
    row = extract(uuid)
    prefix = "{2,{" + uuid + "},7,{9cd510cd-abfc-11d4-9434-004095e12fc7,{1,{"
    if not row.startswith(prefix):
        raise ValueError(f"unrecognized Configuration prefix: {row[:100]}")
    form = "5b6f3a52-0c0e-4d0b-9d49-3f7f2f8e1a11"
    descriptor = re.match(r"^\{1,\{\d+,\{(\d+),", extract(form))
    body = re.match(r"^\{\d+,\{(\d+),", extract(form + ".0"))
    if not descriptor or not body:
        raise ValueError("unrecognized CommonForm prefix")
    return {
        "ok": True, "version": version,
        "configuration_revision": int(row[len(prefix):].split(",", 1)[0]),
        "form_descriptor": int(descriptor[1]), "form_body": int(body[1]),
    }


def attempt(fn):
    try:
        return fn()
    except (RuntimeError, ValueError, OSError, subprocess.TimeoutExpired, ET.ParseError) as exc:
        return {"ok": False, "error": str(exc)}


def check(native, engine, case, dst, profile):
    platform, dialect, compatibility = PROFILES[profile]
    reference, cf = case / "native", case / "native.cf"
    xml, uuid, values = properties(reference)
    if (xml, values.get("CompatibilityMode")) != (dialect, compatibility):
        raise ValueError(f"unexpected native export: {xml}, {values.get('CompatibilityMode')}")
    dst.mkdir(exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dst) as temp:
        work = Path(temp)

        def decode():
            run(engine, "cf", "export", cf, dst / "decoded", "--platform", platform)
            return compare(reference, dst / "decoded")

        def encode():
            built = dst / "built.cf"
            run(engine, "cf", "bootstrap", "--base-free", "--platform", platform,
                "--revision", "format15", reference, built)
            create(native, work / "verify", built)
            config(native, work / "verify", "export", dst / "reloaded")
            return compare(reference, dst / "reloaded")

        checks = {
            "facts": attempt(lambda: facts(engine, cf, uuid, work)),
            "decode": attempt(decode),
            "encode": attempt(encode),
        }
        built = dst / "built.cf"
        if built.is_file():
            probe = work / "rebuilt"
            probe.mkdir()
            checks["built_facts"] = attempt(lambda: facts(engine, built, uuid, probe))
            checks["same_signature"] = checks["facts"]["ok"] and checks["facts"] == checks["built_facts"]
        return checks


def generate(native, template, case, profile, changes):
    case.mkdir()
    updates = dict(changes or {})
    with tempfile.TemporaryDirectory(dir=case) as temp:
        db = Path(temp) / "db"
        if changes is None:
            # Saving an existing CF on 8.5 can retain the original 8.3 layout.
            create(native, db, SEED)
        else:
            source = case / "source"
            shutil.copytree(template, source)
            if profile == "851":
                updates.update(CompatibilityMode="Version8_5_1", ConfigurationExtensionCompatibilityMode="Version8_5_1")
            edit(source, updates)
            create(native, db)
            config(native, db, "import", source)
        config(native, db, "save", case / "native.cf")
        config(native, db, "export", case / "native")
    xml, uuid, values = properties(case / "native")
    return {
        "ok": True, "xml": xml, "uuid": uuid, "compatibility": values.get("CompatibilityMode"),
        "cf_sha256": digest(case / "native.cf"),
        "normalized": {k: values.get(k) for k, v in updates.items() if values.get(k) != v},
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--engine", type=Path, required=True)
    parser.add_argument("--native83", type=Path, required=True)
    parser.add_argument("--native85", type=Path, required=True)
    parser.add_argument("--profiles", choices=PROFILES, nargs="+", default=list(PROFILES))
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=2)
    parser.add_argument("--limit", type=int)
    args = parser.parse_args()
    out = args.out.resolve()
    if args.limit is not None and args.limit < 1:
        parser.error("--limit must be positive")
    native83, native85, engine = (p.resolve(strict=True) for p in (args.native83, args.native85, args.engine))
    out.mkdir(parents=True, exist_ok=False)
    save(out / "tools.json", {str(p): digest(p) for p in (native83, native85, engine, SEED)})
    profiles = list(dict.fromkeys(args.profiles))
    for platform, native in [("8.3.27", native83), ("8.5.1", native85)]:
        if not any(PROFILES[p][0] == platform for p in profiles):
            continue
        with tempfile.TemporaryDirectory(dir=out) as temp:
            db = Path(temp) / "seed"
            create(native, db, SEED)
            config(native, db, "export", out / platform)

    def process(job):
        profile, index, changes = job
        platform = PROFILES[profile][0]
        native = native83 if platform == "8.3.27" else native85
        case = out / (f"{profile}-resave" if changes is None else f"{profile}-{index:03d}")
        result = {"case": case.name, "profile": profile, "changes": changes}
        result["oracle"] = attempt(lambda: generate(native, out / platform, case, profile, changes))
        if result["oracle"]["ok"]:
            result["checks"] = attempt(lambda: check(native, engine, case, case / "checks", profile))
        save(case / "result.json", result)
        print(case.name, "complete", flush=True)
        return result

    jobs = [(p, None, None) for p in profiles if p != "851"]
    jobs += [(p, i, row) for i, row in enumerate(cases()[:args.limit]) for p in profiles]
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        report = list(pool.map(process, jobs))
    save(out / "report.json", report)
    return int(any(not row["oracle"]["ok"] or row["oracle"]["normalized"] or
                   not row["checks"].get("same_signature") or
                   not all(row["checks"].get(k, {}).get("ok") for k in ("facts", "decode", "encode"))
                   for row in report))


if __name__ == "__main__":
    raise SystemExit(main())
