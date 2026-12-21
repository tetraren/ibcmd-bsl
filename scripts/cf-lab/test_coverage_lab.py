from pathlib import Path
import tempfile
import unittest

import coverage_lab as lab


class CoverageLabTests(unittest.TestCase):
    def test_all_native_root_properties_have_an_omission_probe(self):
        names = lab.read_props(lab.SEED)[2]
        cases = list(lab.properties())
        self.assertEqual(set(names), {name for _, name, _, omit in cases if omit})
        self.assertEqual(len(cases), len({row[0] for row in cases}))
        self.assertIn(("baseline", None, None, False), cases)

    def test_omit_nested_property_keeps_ext_and_child_objects(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp)
            path = tree / "Configuration.xml"
            path.write_text(
                '<M xmlns="x" xmlns:z="y"><Configuration><Properties><Name>A</Name>'
                '<Synonym><z:entry>T</z:entry></Synonym><DefaultRoles/>'
                '</Properties><ChildObjects><Name>child</Name></ChildObjects>'
                '</Configuration></M>', encoding="utf-8-sig")
            lab.change(tree, "Synonym", remove=True)
            lab.change(tree, "Name", "T < &")
            result = path.read_text(encoding="utf-8-sig")
            self.assertIn("<Name>T &lt; &amp;</Name>", result)
            self.assertIn("<ChildObjects><Name>child</Name></ChildObjects>", result)
            self.assertIn("xmlns:z=", result)
            self.assertNotIn("<Synonym>", result)
