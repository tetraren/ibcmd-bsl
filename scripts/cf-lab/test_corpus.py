import itertools
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import audit
import corpus


class Coverage(unittest.TestCase):
    def test_baseline_single_changes_and_all_pairs(self):
        rows = corpus.cases()
        self.assertEqual(rows, corpus.cases())
        self.assertEqual(len(rows), len({tuple(row.items()) for row in rows}))
        base = {name: values[0] for name, values in corpus.FACTORS.items()}
        self.assertEqual(rows[0], base)
        for key, values in corpus.FACTORS.items():
            for value in values:
                self.assertIn({**base, key: value}, rows)
        for a, b in itertools.combinations(corpus.FACTORS, 2):
            expected = set(itertools.product(corpus.FACTORS[a], corpus.FACTORS[b]))
            self.assertEqual(expected, {(row[a], row[b]) for row in rows})

    def test_scalar_edit_preserves_namespaces_and_rejects_missing_field(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp)
            path = tree / "Configuration.xml"
            path.write_text('<M xmlns:v="urn:v"><Comment/><v:Comment/></M>', encoding="utf-8-sig")
            corpus.edit(tree, {"Comment": "<A> & Б"})
            self.assertEqual(path.read_text(encoding="utf-8-sig"),
                             '<M xmlns:v="urn:v"><Comment>&lt;A&gt; &amp; Б</Comment><v:Comment/></M>')
            with self.assertRaises(ValueError):
                corpus.edit(tree, {"Absent": ""})

    def test_only_version_stamps_in_dump_info_are_exempt(self):
        with tempfile.TemporaryDirectory() as tmp:
            left, right = Path(tmp) / "left", Path(tmp) / "right"
            for i, folder in enumerate((left, right)):
                folder.mkdir()
                (folder / "Configuration.xml").write_bytes(b"<M/>")
                (folder / "ConfigDumpInfo.xml").write_bytes(f'<M configVersion="{i}"/>'.encode())
            self.assertTrue(corpus.compare(left, right)["ok"])
            (right / "ConfigDumpInfo.xml").write_bytes(b'<N configVersion="2"/>')
            (right / "Configuration.xml").write_bytes(b'<M configVersion="2"/>')
            (left / "module.bsl").write_bytes(b"")
            result = corpus.compare(left, right)
            self.assertEqual(result["different"], ["ConfigDumpInfo.xml", "Configuration.xml"])
            self.assertEqual(result["missing"], ["module.bsl"])
            self.assertFalse(result["ok"])

    def test_decode_failure_does_not_skip_native_encode_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            case = Path(tmp)
            (case / "native").mkdir()
            xml = ('<M version="2.21"><Configuration uuid="id"><Properties>'
                   '<CompatibilityMode>Version8_3_27</CompatibilityMode>'
                   '</Properties></Configuration></M>')
            (case / "native/Configuration.xml").write_text(xml)

            def execute(exe, *args):
                if args[:2] == ("cf", "export"):
                    raise RuntimeError("versions error")
                if args[:2] == ("cf", "bootstrap"):
                    self.assertIn("--base-free", args)
                    self.assertIn(case / "native", args)
                    args[-1].touch()
                if args[:3] == ("infobase", "config", "export"):
                    args[-1].mkdir()
                    (args[-1] / "Configuration.xml").write_text(xml)

            probes = [{"ok": True, "revision": n} for n in (76, 68)]
            with patch.object(corpus, "run", execute), patch.object(corpus, "facts", side_effect=probes):
                result = corpus.check("native", "engine", case, case / "checks", "851-compat")
            self.assertFalse(result["decode"]["ok"])
            self.assertTrue(result["encode"]["ok"])
            self.assertFalse(result["same_signature"])
            self.assertEqual(audit.xml_key(case / "native"), audit.xml_key(case / "checks/reloaded"))


if __name__ == "__main__":
    unittest.main()
