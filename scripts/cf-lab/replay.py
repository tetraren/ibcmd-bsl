"""Re-check a frozen native corpus without regenerating the input CF files."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import tempfile

from corpus import PROFILES, attempt, compare, create, config, digest, facts, properties, run, save


def replay(case, out, engine, native, expected, profile):
    source = case / "native.cf"
    if digest(source) != expected:
        raise ValueError(f"{case}: input CF changed")
    reference = case / "native"
    uuid = properties(reference)[1]
    out.mkdir()
    decoded = out / "decoded"
    built = out / "built.cf"
    # A legacy CF deliberately exported by 8.5 has an explicit XML target.
    # Every other case must work without any platform hint.
    projection = ["--platform", "8.5.1"] if case.name == "851-compat-resave" else []

    def decode():
        run(engine, "cf", "export", source, decoded, "--write-format", *projection)
        manifest = decoded / ".ibcmd-format.json"
        manifest.rename(out / manifest.name)
        return compare(reference, decoded)

    def build():
        run(engine, "cf", "bootstrap", "--base-free", reference, built)
        with tempfile.TemporaryDirectory(dir=out) as temp:
            signature = facts(engine, built, uuid, Path(temp))
            db = Path(temp) / "db"
            create(native, db, built)
            config(native, db, "export", out / "reloaded")
            return {**compare(reference, out / "reloaded"), "signature": signature}

    def preserve():
        # A separate lane: recompile our export with its provenance. Never
        # place the manifest in the independent native XML reference tree.
        manifest = out / ".ibcmd-format.json"
        manifest.rename(decoded / manifest.name)
        try:
            preserved = out / "preserved.cf"
            run(engine, "cf", "bootstrap", "--base-free", decoded, preserved)
            with tempfile.TemporaryDirectory(dir=out) as temp:
                return facts(engine, preserved, uuid, Path(temp))
        finally:
            (decoded / manifest.name).rename(manifest)

    return {"case": case.name, "profile": profile, "decode": attempt(decode),
            "encode": attempt(build), "preserve": attempt(preserve)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("corpus", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--engine", type=Path, required=True)
    parser.add_argument("--native83", type=Path, required=True)
    parser.add_argument("--native85", type=Path, required=True)
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=2)
    args = parser.parse_args()
    source = args.corpus.resolve()
    old = json.loads((source / "report.json").read_text(encoding="utf-8"))
    tools = json.loads((source / "tools.json").read_text(encoding="utf-8"))
    for path in (args.native83, args.native85):
        if tools.get(str(path.resolve())) != digest(path):
            parser.error(f"native tool differs from reference: {path}")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    save(out / "tools.json", {str(p): digest(p) for p in (args.engine, args.native83, args.native85)})

    def process(row):
        name, profile = row["case"], row["profile"]
        if Path(name).name != name or name in (".", ".."):
            raise ValueError(name)
        native = args.native83 if PROFILES[profile][0] == "8.3.27" else args.native85
        result = replay(source / name, out / name, args.engine, native,
                        row["oracle"]["cf_sha256"], profile)
        result["matches_input_signature"] = result["encode"].get("signature") == row["checks"]["facts"]
        result["preserves_input_signature"] = result["preserve"] == row["checks"]["facts"]
        save(out / name / "result.json", result)
        return result

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(process, old))
    save(out / "report.json", results)
    for key in ("decode", "encode"):
        print(key, sum(r[key]["ok"] for r in results), "/", len(results))
    print("preserve", sum(r["preserves_input_signature"] for r in results), "/", len(results))
    return int(any(not row["decode"]["ok"] or not row["encode"]["ok"]
                   or not row["preserves_input_signature"] for row in results))


if __name__ == "__main__":
    raise SystemExit(main())
