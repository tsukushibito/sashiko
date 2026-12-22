import tempfile
import unittest
from pathlib import Path
import section_review


class Profiles(unittest.TestCase):
    def test_only_corresponding_finite_half_metre_sections_can_be_compared(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rows = "section,x,z,detail_m,step_m,angle_deg,soil_m\n" + "".join(
                f"{k},{x},0,2,0,0,0.1\n"
                for k in section_review.SECTIONS for x in (-0.5, 0, 0.5)
            )
            for name in ("base", "graded", "rocky"):
                (root / (name + ".csv")).write_text(rows, encoding="utf-8-sig")
            self.assertEqual(len(section_review.load(root)["road"]["rocky"]), 3)
            for invalid in (rows.replace("0,2,0", "0,nan,0"),
                            rows.replace("road,0,", "road,1,"),
                            rows.replace("0,2,0", "1,2,0"),
                            rows[:rows.index("ford,")]):
                (root / "rocky.csv").write_text(invalid, encoding="utf8")
                with self.assertRaises(ValueError):
                    section_review.load(root)
