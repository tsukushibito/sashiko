#[cfg(test)]
mod tests {
    use super::super::*;
    use sashiko::landscape::render::geometry::*;

    #[test]
    fn every_raster_page_uses_the_collision_faces_and_chart_exactly_once() -> Result<()> {
        let cook = TerrainCook::new(lab::ravine())?;
        let detail = cook.detail(lab::FACE_BUDGET)?;
        let mut ids = std::collections::BTreeSet::new();
        for group in TILES {
            let (data, chart) = patch(&detail, group)?;
            let (faces, rest) = data.indices.as_chunks::<3>();
            assert!(rest.is_empty());
            let mut faces = faces.iter();
            assert_eq!(data.vertices.len(), chart.len());
            for &id in group {
                assert!(ids.insert(id));
                let source = detail.tile(id).unwrap();
                for face in source.triangles() {
                    for (&index, &local) in faces.next().unwrap().iter().zip(face) {
                        let p = source.vertices()[local as usize];
                        assert_eq!(data.vertices[index as usize].position(), p.to_array());
                        assert_eq!(chart[index as usize], grain_chart([p.x(), p.z()]));
                    }
                }
            }
            assert!(faces.next().is_none());
        }
        assert_eq!(ids.len(), detail.base().grid().tile_count());
        let ground = crate::lab::prepare(&cook)?;
        let _water = water(
            &ground,
            Bounds::new([-129., -32., -129.], [129., 112., 129.])?,
        )?;
        for face in ground.pools.faces() {
            for p in face.bed {
                let y = detail.height([p.x(), p.z()]).unwrap();
                assert!((y - p.y()).abs() < 1e-4);
            }
        }
        Ok(())
    }
}
