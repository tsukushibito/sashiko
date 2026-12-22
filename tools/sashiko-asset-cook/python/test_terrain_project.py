import unittest
import terrain_project


class PhysicalInputs(unittest.TestCase):
    def test_ground_relief_is_staged_independently_of_rock_placement(self):
        doc = dict(format=1, recipe=dict(seed=1))
        base = terrain_project.physical_base(doc)
        doc['bedrock'] = dict(joint_azimuth_deg=90, joint_spacing_m=3, rocks=dict(pins=[]))
        self.assertEqual(terrain_project.physical_base(doc), base)
        doc['bedrock']['exfoliation_m'] = 0.72
        carved = terrain_project.physical_base(doc)
        self.assertEqual(carved['bedrock'],
                         dict(joint_azimuth_deg=90, joint_spacing_m=3, exfoliation_m=0.72))
        doc['bedrock']['rocks']['pins'].append(dict(id=52))
        doc['bedrock']['weathering'] = 0.12
        self.assertEqual(terrain_project.physical_base(doc), carved)
        doc['bedrock']['joint_spacing_m'] = 2
        self.assertNotEqual(terrain_project.physical_base(doc), carved)
