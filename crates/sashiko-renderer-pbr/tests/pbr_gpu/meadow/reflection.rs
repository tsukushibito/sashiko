//! Isolate indirect specular on a black leaf in both foliage paths.
use super::*;
use sashiko_renderer_pbr::pipeline::EnvironmentMaps;

pub(super) struct Swatches {
    pub cards: [MaterialHandle; 4],
    pub environment: EnvironmentMaps,
    _textures: [ManagedImage; 3],
}

impl Swatches {
    pub fn new(
        renderer: &mut Renderer,
        materials: &mut Materials,
        color: &ManagedImage,
        detail: &ManagedImage,
    ) -> PipelineResult<Self> {
        let white = upload(renderer, TEXEL, &[255; 4])?;
        let cavity = upload(renderer, TEXEL, &[128, 128, 96, 160])?;
        // A monotone BRDF ramp isolates the lookup angle. Retain a small
        // normal-incidence response so occlusion remains measurable.
        let ramp = ImageDesc::rgba8(4, 1);
        renderer.prepare_texture("plot", ramp, 1)?;
        let lut = upload(
            renderer,
            ramp,
            &[
                255, 255, 0, 255, 255, 175, 0, 255, 255, 95, 0, 255, 255, 20, 0, 255,
            ],
        )?;
        let leaf = |map: &ManagedImage| {
            let mut card = LeafCluster::new(
                color.snapshot().clone().into(),
                map.snapshot().clone().into(),
                0.5,
            );
            card.tint = [0., 0., 0., 1.];
            card.fill_nits = [0.08; 3];
            card
        };
        Ok(Self {
            cards: [
                materials.insert_pbr(leaf(detail).sprays(1.)?),
                materials.insert_pbr(leaf(detail).sprays(0.)?),
                materials.insert_pbr(leaf(&cavity).sprays(1.)?),
                materials.insert_pbr(leaf(detail).crown_view(1.)?),
            ],
            environment: EnvironmentMaps {
                irradiance: white.snapshot().clone(),
                reflection: white.snapshot().clone(),
                brdf_lut: lut.snapshot().clone(),
                nits_per_unit: 1.,
                yaw_radians: 0.,
                max_prefilter_lod: 0,
            },
            _textures: [white, cavity, lut],
        })
    }

    pub fn check(
        &self,
        mut capture: impl FnMut(Probe) -> PipelineResult<Vec<u8>>,
    ) -> PipelineResult<()> {
        let [wet, dry, interior, crown] = self.cards;
        let mut read = |material, y: f32, z: f32, sky, beam| -> PipelineResult<u8> {
            // Rotate the outward normal, keeping the centre in front of
            // the grass on the same camera ray.
            let pose = Transform::new([[0.8, 0., 0., -0.4], [0., z, y, 0.], [0., -y, z, -1.25]])?
                .with_foliage_occlusion(sky, beam);
            let pixels = capture(Probe::Reflection(material, pose))?;
            Ok(pixels[(SIDE / 2 * SIDE + SIDE / 2) * 4])
        };
        for material in [wet, crown] {
            let face = read(material, 0., 1., 0, 0)?;
            let back = read(material, 0., -1., 0, 0)?;
            let blocked = read(material, 0., 1., 255, 0)?;
            let beam = read(material, 0., 1., 0, 255)?;
            assert!(
                face.abs_diff(back) <= 3,
                "grazing on reversal: {face} {back}"
            );
            assert!(
                face.abs_diff(beam) <= 3,
                "sun leaked into sky: {face} {beam}"
            );
            assert!(
                face > blocked.saturating_add(3),
                "no shelter: {face} {blocked}"
            );
        }
        let up = read(wet, 0.6, 0.8, 0, 0)?;
        let down = read(wet, -0.6, 0.8, 0, 0)?;
        let shaded = read(interior, 0.6, 0.8, 0, 0)?;
        let matte = read(dry, 0.6, 0.8, 0, 0)?;
        assert!(up > down.saturating_add(4), "no inclination: {up} {down}");
        assert!(up > matte.saturating_add(8), "no wet glint: {up} {matte}");
        assert!(
            shaded > 0 && shaded < matte,
            "cavity: {shaded} dry: {matte}"
        );
        Ok(())
    }
}
