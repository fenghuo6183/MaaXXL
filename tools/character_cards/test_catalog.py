"""The tool must index the whole library, independently of any account."""
import unittest
from pathlib import Path
import tempfile
from PIL import Image
from build_cards import catalog

class CardLibraryTest(unittest.TestCase):
    def test_variants_stay_together_and_avatars_do_not_count(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for role, slot, kind, height in [(10301,0,'tex',567),(10301,0,'sprite',567),
                    (10301,1,'tex',568),(10301,4,'tex',566),(20071,0,'tex',256)]:
                folder = root / f"ui_single_character_cs{role}_assets_all"
                folder.mkdir(exist_ok=True)
                Image.new('RGB',(256,height),'blue').save(folder / f"cs{role}_{slot}_{kind}.png")
            rows = catalog(root, {10301:"示例"}, { (10301,1) })
            self.assertEqual([(v["id"],v["slot"],v["kind"]) for v in rows],
                             [(10301,0,'初始'), (10301,1,'脱衣'), (10301,4,'其他造型')])
            self.assertEqual(rows[0]["name"],"示例")
            self.assertNotIn("owned",rows[0])

if __name__ == "__main__":
    unittest.main()

