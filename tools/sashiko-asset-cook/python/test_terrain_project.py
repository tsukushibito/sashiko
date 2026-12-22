import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import json
import terrain_project


class PhysicalInputs(unittest.TestCase):
    def test_package_deduplicates_shared_geometry_and_empty_sectors(self):
        ref = lambda name: {'hash': name}
        prototype = dict(lods=[ref('near'), ref('middle'), ref('far')],
                         collision=ref('physics'), indirect=ref('gi'))
        rocks = dict(maps=[ref('colour'), ref('relief'), ref('weather')],
                     prototypes=[prototype, prototype], placements=[ref('empty')] * 2)
        forms = dict(sites=[ref('strata')], rocks=rocks)
        self.assertEqual(list(terrain_project.formation_pages(None)), [])
        self.assertEqual(list(terrain_project.formation_pages(dict(sites=[ref('s')], rocks=None))),
                         [ref('s')])
        catalog = dict(pages=[ref('bed')], resources=dict(
            detail=[ref('detail')], water=None, maps={}, vegetation={}, formations=forms))
        with TemporaryDirectory() as folder:
            root = Path(folder)
            out = root / 'out'
            (root / 'revisions').mkdir()
            (root / 'objects').mkdir()
            (root / 'terrain.json').write_text(json.dumps('current'))
            (root / 'revisions/current').write_text(json.dumps(catalog))
            keys = 'bed detail strata colour relief weather near middle far physics gi empty'.split()
            for key in keys:
                (root / 'objects' / key).write_text(key)
            with patch.object(terrain_project, 'shader_files', return_value=[]):
                terrain_project.emit(root, root, out)
            files = json.loads((out / 'package.json').read_text())['files']
            self.assertEqual(files, ['terrain/terrain.json', 'terrain/revisions/current'] +
                             ['terrain/objects/' + key for key in keys])
            self.assertTrue(all((out / f).is_file() for f in files))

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
