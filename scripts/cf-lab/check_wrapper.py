"""Offline contract check: build the same XCF tree twice through BSLunpack."""

import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from corpus import SEED, facts, inventory, properties


def check(wrapper, work):
    engine = wrapper.parent / "codec/engine/ibcmd-rs.exe"
    tree = work / "tree"

    def invoke(*args, reject=False):
        run = subprocess.run(
            [wrapper, *args, "--db", work / "index.db", "--json-progress"],
            cwd=work, stdin=subprocess.DEVNULL, capture_output=True, timeout=90,
        )
        if (run.returncode != 0) != reject:
            raise RuntimeError(f"{args}: exit={run.returncode}, {run.stderr.decode('utf-8', 'replace')}")
        if reject:
            return run.stderr
        events = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
        if not events or events[-1].get("event") != "result":
            raise AssertionError(f"no completion event: {run.stdout!r}")
        return events[-1]

    invoke("unpack", SEED, tree, "--platform", "8.5.1")
    xml, uuid, props = properties(tree)
    if (xml, props["CompatibilityMode"]) != ("2.21", "Version8_3_27"):
        raise AssertionError("explicit XML projection changed")
    sidecar = tree / ".ibcmd-format.json"
    saved = json.loads(sidecar.read_bytes())
    if saved["configuration_uuid"] != uuid or saved["configuration_revision"] != 68:
        raise AssertionError(saved)
    initial = inventory(tree)
    invoke("unpack", SEED, tree, "--platform=8.5.1", "--use-cache")
    if inventory(tree) != initial:
        raise AssertionError("cached unpack changed the projection or manifest")
    for label, revisions in (("manifest", (68, 13, 50)), ("assume", (76, 14, 59))):
        if label == "assume":
            sidecar.rename(work / "saved.json")
        before = inventory(tree)
        output = work / f"{label}.cf"
        invoke("pack", tree, output)
        if inventory(tree) != before:
            raise AssertionError("pack changed its input")
        probe = work / label
        probe.mkdir()
        observed = facts(engine, output, uuid, probe)
        actual = tuple(observed[k] for k in ("configuration_revision", "form_descriptor", "form_body"))
        if actual != revisions or observed["version"] != "{{216,0,{80327,0}}}":
            raise AssertionError((label, observed))
        print(label, actual)

    saved["configuration_uuid"] = "00000000-0000-0000-0000-000000000001"
    sidecar.write_text(json.dumps(saved), encoding="utf-8")
    rejected = work / "foreign.cf"
    error = invoke("pack", tree, rejected, reject=True)
    if rejected.exists() or b".ibcmd-format.json" not in error:
        raise AssertionError(f"unexpected foreign manifest handling: {error!r}")
    print("foreign manifest rejected")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("wrapper", type=Path)
    args = parser.parse_args()
    with TemporaryDirectory() as tmp:
        check(args.wrapper.resolve(strict=True), Path(tmp))
