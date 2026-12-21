"""8.3.27 compatibility lab: inventory, native oracle, and classified evidence.

Only writes to the caller's new lab/run directory. Original CFs and fixture trees
are never modified. Run inventory, properties, families and full in that order.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from collections import Counter, defaultdict
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape

from corpus import compare, save

ROOT = Path(__file__).resolve().parents[2]
SEED = ROOT / "lab/native-matrix-01/8.3.27"
META = ROOT / "crates/ibcmd-edt/vendor/morph1c/inventory/metamodel.jsonl"
EXAMPLES = ROOT.parent / "examples"
EXTERNAL = ROOT / "tests/fixtures/external"
SCOPES = ["src", "crates/ibcmd-schema/src", "crates/ibcmd-xml/src", "crates/ibcmd-core/src"]
RX = {
    "default-only": r"require_default\s*\(|unsupported.{0,30}default|default.{0,30}only|EvidencedDefault|only.{0,30}(empty|zero|nil|null)",
    "revision-or-shape": r"(unknown|unsupported|unrecognized).{0,55}(revision|layout|shape|tuple|variant)|(?:revision|layout|shape|tuple).{0,35}(unsupported|not supported)",
    "gate-or-stub": r"todo!\(|unimplemented!\(|unsupported|not supported|not (implemented|yet)|fail.on.opaque|not yet handled",
    "evidence-admission": r"unmeasured|unwitnessed|not witnessed|no known stored code|has no (binary|stored|native)|requires (XML|native|evidence)",
    "loss-or-omission": r"(?:skip|omit|lossy|withhold|ignore).{0,50}(?:unsupported|unknown|unmeasured|field|propert)",
}
MD = "http://v8.1c.ru/8.3/MDClasses"


def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def read_props(tree):
    top = ET.parse(tree / "Configuration.xml").getroot()
    cfg = top.find(f"{{{MD}}}Configuration")
    props = cfg.find(f"{{{MD}}}Properties")
    return top, cfg, {node.tag.partition("}")[2]: node for node in props}


def sig(node):
    if node is None:
        return None
    return [node.tag, dict(node.attrib), (node.text or "").strip(), [sig(c) for c in node]]


def inventory(out):
    regexes = {kind: re.compile(pattern, re.I) for kind, pattern in RX.items()}
    files = sorted({path for scope in SCOPES for path in (ROOT / scope).rglob("*.rs")})
    hits = []
    for path in files:
        for i, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
            flags = [name for name, rx in regexes.items() if rx.search(line)]
            if flags:
                hits.append({"path": path.relative_to(ROOT).as_posix(), "line": i, "flags": flags, "text": line.strip()})
    save(out / "serializer-candidates.json", {
        "note": "Lexical candidates, not a proven exhaustive list of runtime restrictions.",
        "files": len(files), "counts": dict(Counter(f for h in hits for f in h["flags"])), "hits": hits,
    })
    shape_data = (ROOT / "src/metadata_model/root.rs").read_text(encoding="utf-8")
    gates = []
    for label, src in [
        ("all", shape_data.split("// Properties no corpus", 1)[1].split("require_default(", 1)[0]),
        ("V76", shape_data.split('("AuxiliaryReportForm"', 1)[1].split("require_default(", 1)[0]),
    ]:
        if label == "V76":
            src = '("AuxiliaryReportForm"' + src
        gates.extend({"layout": label, "property": m[1], "allowed": re.findall(r'"([^"]+)"', m[2])}
                     for m in re.finditer(r'\(\s*"([^"]+)"\s*,\s*&\[([^\]]*)\]', src))
    save(out / "configuration-writer-gates.json", gates)
    native = read_props(SEED)[2]
    mdl = next(row for ln in META.read_text(encoding="utf-8").splitlines() if
               (row := json.loads(ln))["kind"] == "Configuration")
    fields = {f["name"].casefold(): f for f in mdl["fields"] if f["name"].isidentifier()}
    save(out / "configuration-properties.json", {
        "native_seed": str(SEED.relative_to(ROOT)),
        "native": [{"property": n, "nested": bool(len(node)), "model": fields.get(n.casefold())}
                   for n, node in native.items()],
        "model_without_sample": [row for key, row in fields.items() if key not in {n.casefold() for n in native}],
        "warning": "Additional EDT fields may be object children, 8.5-only, internal or separate resources.",
    })
    return {"rust_files": len(files), "candidates": len(hits), "explicit_root_gates": len(gates),
            "native_root_properties": len(native), "model_without_native_sample": len(fields.keys() - {n.casefold() for n in native})}


def change(tree, name, value=None, remove=False):
    """Edit only one direct MD property without changing XML namespace prefixes."""
    path = tree / "Configuration.xml"
    text = path.read_bytes().decode("utf-8-sig")
    start = text.index("<Properties>")
    end = text.index("</Properties>", start)
    body = text[start:end]
    token = rf"<{name}(?:\s*/>|(?:\s[^>\n]*?)?>[\s\S]*?</{name}>)"
    replacement = "" if remove else f"<{name}>{escape(value)}</{name}>"
    body, count = re.subn(token, lambda _: replacement, body)
    if count != 1:
        raise ValueError(f"{name}: property count {count}")
    path.write_bytes((text[:start] + body + text[end:]).encode("utf-8-sig"))


def execute(log_prefix, timeout, exe, *args):
    temp = log_prefix.parent / "tmp"
    temp.mkdir(exist_ok=True)
    env = {**os.environ, "TEMP": str(temp), "TMP": str(temp)}
    with log_prefix.with_suffix(".stdout").open("wb") as stdout, log_prefix.with_suffix(".stderr").open("wb") as stderr:
        p = subprocess.run([str(exe), *map(str, args)], stdin=subprocess.DEVNULL,
                           stdout=stdout, stderr=stderr, timeout=timeout, env=env, cwd=log_prefix.parent)
    if p.returncode:
        pfx = log_prefix
        with pfx.with_suffix(".stderr").open("rb") as f:
            f.seek(max(0, f.seek(0, 2) - 8000))
            msg = f.read().decode("utf-8", "replace")
        if not msg:
            with pfx.with_suffix(".stdout").open("rb") as f:
                f.seek(max(0, f.seek(0, 2) - 8000))
                msg = f.read().decode("utf-8", "replace")
        raise RuntimeError(f"exit={p.returncode}: {msg[-4000:]}")


def properties():
    _, cfg, base = read_props(SEED)
    children = cfg.find(f"{{{MD}}}ChildObjects")
    known_forms = tuple(f"CommonForm.{node.text}" for node in children
                        if node.tag == f"{{{MD}}}CommonForm" and node.text)
    model = next(row for ln in META.read_text(encoding="utf-8").splitlines()
                 if (row := json.loads(ln))["kind"] == "Configuration")
    property_types = {f["name"].casefold(): f["type"] for f in model["fields"]}
    from corpus import FACTORS
    yield ("baseline", None, None, False)
    for name in base:
        yield (f"omit-{name}", name, None, True)
        node = base[name]
        if len(node):
            continue
        value = (node.text or "").strip()
        alternates = set(FACTORS.get(name, ()))
        if value in ("false", "true"):
            alternates.add("true" if value == "false" else "false")
        if property_types.get(name.casefold()) == "CommonForm":
            alternates.update(known_forms)
        if name in {"NamePrefix", "Vendor", "Version", "UpdateCatalogAddress", "Name"}:
            alternates.add({"NamePrefix": "Lab", "Vendor": "Lab test", "Version": "1.2.3",
                            "UpdateCatalogAddress": "https://example.invalid/", "Name": "LabCoverage"}[name])
        for i, other in enumerate(sorted(alternates - {value})):
            yield (f"value-{name}-{i}", name, other, False)


def pipeline(case, source, native, engine, platform, timeout, mutation=None):
    case.mkdir()
    record = {"case": case.name, "source": str(source.relative_to(ROOT.parent)), "platform": platform, "checks": {}}

    def call(stage, exe, *args):
        return execute(case / stage.replace(".", "_"), timeout, exe, *args)

    def test(stage, fn, requires=()):
        if any(not record["checks"].get(pre, {}).get("ok") for pre in requires):
            result = {"ok": False, "class": "blocked", "requires": list(requires)}
        else:
            try:
                result = fn() or {"ok": True}
            except subprocess.TimeoutExpired as e:
                result = {"ok": False, "class": "timeout", "error": str(e)}
            except (OSError, RuntimeError, ValueError, ET.ParseError) as e:
                kind = ("oracle-environment" if stage == "native.create"
                        else "native-input-rejected" if stage == "native.import"
                        else "process-failure")
                result = {"ok": False, "class": kind, "error": str(e)}
        if not result.get("ok") and "class" not in result:
            result["class"] = "output-difference"
        record["checks"][stage] = result
        save(case / "result.json", record)
        print(f"{case.name} {stage} {'ok' if result.get('ok') else result['class']}", flush=True)

    def proceed(stage, exe, *args):
        return test(stage, lambda: call(stage, exe, *args))

    def native_config(stage, db, op, path):
        return call(stage, native, "infobase", "config", op, f"--data={db}", path)

    def native_create(stage, db, cf=None):
        load = [] if cf is None else [f"--load={cf}"]
        return call(stage, native, "infobase", "create", f"--data={db}", *load)

    db = case / "oracle-db"
    ref = case / "oracle-xml"
    cf = source
    if mutation is not None:
        _, name, value, remove = mutation
        xml = case / "input-xml"
        shutil.copytree(source, xml)
        if name:
            change(xml, name, value, remove)
        cf = case / "oracle.cf"
        record["mutation"] = {"property": name, "value": value, "remove": remove}
        test("native.create", lambda: native_create("native.create", db))
        test("native.import", lambda: native_config("native.import", db, "import", xml), ("native.create",))
        test("native.save", lambda: native_config("native.save", db, "save", cf), ("native.import",))
        need = ("native.save",)
    else:
        test("native.load", lambda: native_create("native.load", db, source))
        need = ("native.load",)

    test("native.export", lambda: native_config("native.export", db, "export", ref), need)
    if record["checks"]["native.export"]["ok"]:
        try:
            _, cfg, _ = read_props(ref)
            children = cfg.find(f"{{{MD}}}ChildObjects")
            record["families"] = dict(Counter(c.tag.rsplit("}", 1)[-1] for c in children))
        except (OSError, ET.ParseError, AttributeError, TypeError) as e:
            record["family_inventory_error"] = str(e)
    if mutation is not None and record["checks"]["native.export"]["ok"] and name:
        record["native_changed"] = sig(read_props(ref)[2].get(name)) != sig(read_props(source)[2].get(name))
        save(case / "result.json", record)

    if mutation is None:
        proceed("engine.resolve", engine, "cf", "resolve", cf)
    def decode():
        call("engine.export", engine, "cf", "export", cf, case / "decoded", "--platform", platform)
        report = json.loads((case / "engine_export.stdout").read_text(encoding="utf-8-sig"))
        rows = report.get("export", {}).get("storage", {}).get("entries", [])
        risky = Counter()
        for row in rows:
            name = row.get("logical_name")
            if name in {"root", "version", "versions"} and row.get("disposition") == "opaque":
                continue  # Administrative records have no direct XML output.
            if row.get("disposition") in ("opaque", "failed"):
                risky[(row["disposition"], row.get("message", ""))] += 1
        if not (case / "decoded/Configuration.xml").is_file():
            raise ValueError("missing output Configuration.xml")
        return {"ok": True, "nonadministrative_entries": [
            {"disposition": d, "reason": m, "count": n} for (d, m), n in sorted(risky.items())
        ]}

    test("engine.export", decode, ("native.save",) if mutation is not None else ())
    test("compare.export", lambda: compare(ref, case / "decoded"), ("native.export", "engine.export"))

    built = case / "engine.cf"
    test("engine.build", lambda: call("engine.build", engine, "cf", "bootstrap", "--base-free",
                                     "--platform", platform, ref, built), ("native.export",))
    rebuilt = case / "roundtrip-db"
    test("native.load-built", lambda: native_create("native.load-built", rebuilt, built), ("engine.build",))
    test("native.export-built", lambda: native_config("native.export-built", rebuilt, "export", case / "rebuilt"),
         ("native.load-built",))
    test("compare.build", lambda: compare(ref, case / "rebuilt"), ("native.export-built",))
    return record


def classify(out, records):
    groups = defaultdict(list)
    for row in records:
        for stage, status in row["checks"].items():
            if status["ok"]:
                for finding in status.get("nonadministrative_entries", []):
                    key = stage, "storage-" + finding["disposition"], finding["reason"]
                    groups[key].append(row["case"])
                continue
            if status.get("class") == "blocked":
                continue
            # Preserve the full report per case. Fingerprint only stable syntax,
            # stripping the newly generated lab path; never merge different stages.
            head = status.get("error", "").replace(str(out), "<run>")
            head = re.sub(r"[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}", "<uuid>", head, flags=re.I)
            key = (stage, status["class"], head or json.dumps(
                {k: len(v) for k, v in status.items() if k in {"missing", "extra", "different"}}, sort_keys=True))
            groups[key].append(row["case"])
    save(out / "classified.json", [{"stage": s, "class": c, "detail": d, "cases": sorted(names)}
                                  for (s, c, d), names in sorted(groups.items())])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("inventory", "properties", "families", "full"))
    parser.add_argument("out", type=Path)
    parser.add_argument("--native83", type=Path)
    parser.add_argument("--native85", type=Path)
    parser.add_argument("--engine", type=Path, default=ROOT / "target/release/ibcmd-bsl.exe")
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=2)
    parser.add_argument("--timeout", type=int, default=900)
    parser.add_argument("--limit", type=int)
    args = parser.parse_args()
    out = args.out.resolve()
    if not out.is_relative_to(ROOT / "lab") or out == ROOT / "lab":
        parser.error("output must be a new directory below this checkout's lab directory")
    if args.stage != "inventory" and not args.native83:
        parser.error("--native83 is required")
    if args.stage == "full" and not args.native85:
        parser.error("--native85 is required for the V76 ERP control")
    out.mkdir(exist_ok=False)
    if args.stage == "inventory":
        result = inventory(out)
        save(out / "summary.json", result)
        print(json.dumps(result), flush=True)
        return
    inputs = []
    if args.stage == "properties":
        inputs = [(m[0], SEED, args.native83, "8.3.27", m) for m in properties()]
    elif args.stage == "families":
        for source in sorted(EXTERNAL.rglob("*.cf")):
            bits = source.relative_to(EXTERNAL).parts
            if bits[0] == "export_notes" or any("v85" in part for part in bits):
                continue
            inputs.append(("--".join((*bits[:-1], source.stem)), source, args.native83, "8.3.27", None))
    else:
        for name, file, native, platform in [
            ("uat", "УАТ-типовая-2.2.39.1.cf", args.native83, "8.3.27"),
            ("erp83", "ERP_UH.cf", args.native83, "8.3.27"),
            ("erp", "Enterprise20_2_6_2_76_cf.cf", args.native85, "8.5.1"),
        ]:
            inputs.append((name, EXAMPLES / file, native, platform, None))
    inputs = inputs[:args.limit]
    for _, source, native, _, _ in inputs:
        source.resolve(strict=True)
        native.resolve(strict=True)
    save(out / "tools.json", {
        "engine": {"path": str(args.engine), "sha256": sha(args.engine)},
        "native": {str(n): sha(n) for n in {i[2] for i in inputs}},
        "inputs": [{"case": name, "source": str(src), "sha256": sha(src) if src.is_file() else None,
                    "platform": p, "mutation": m} for name, src, _, p, m in inputs],
    })

    def run(row):
        name, src, native, platform, mutation = row
        return pipeline(out / name, src, native, args.engine, platform, args.timeout, mutation)
    with ThreadPoolExecutor(max_workers=args.jobs) as executor:
        records = list(executor.map(run, inputs))
    save(out / "report.json", records)
    classify(out, records)
    return int(any(not item["ok"] for row in records for item in row["checks"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
