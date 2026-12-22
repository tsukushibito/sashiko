//! Mineral maps only change at an idle edit boundary. The old images stay
//! owned by Maps until persistence and scene preparation both succeed.
use super::*;

pub struct Minerals(Option<[ManagedImage; 3]>);

impl Minerals {
    pub fn prepare(renderer: &mut WindowRenderer, ground: &Ground) -> Result<Self> {
        let Some(field) = ground.rocks.as_deref().filter(|r| r.mineral_surface) else {
            return Ok(Self(None));
        };
        let maps = &field.library.material;
        maps.validate()?;
        let [color, relief, weather] = Self::descriptions(maps.edge);
        Ok(Self(Some([
            upload(renderer, color, &maps.color)?,
            upload(renderer, relief, &maps.relief)?,
            upload(renderer, weather, &maps.weather)?,
        ])))
    }

    pub(super) fn descriptions(n: u32) -> [ImageDesc; 3] {
        let levels = n.ilog2() + 1;
        let linear = ImageDesc::rgba8(n, n).with_mip_levels(levels);
        let albedo = ImageDesc::rgba8_srgb(n, n).with_mip_levels(levels);
        [albedo, linear, linear]
    }

    // A project without strata can add its first outcrop without replacing
    // the window. The inactive template borrows the three gravel bindings.
    pub(super) fn images<'a>(&'a self, base: &'a [ManagedImage]) -> &'a [ManagedImage] {
        self.0.as_ref().map_or(&base[2..5], |v| &v[..])
    }
}

impl Maps {
    pub fn bind_minerals(
        &self,
        materials: &mut Materials,
        handle: MaterialHandle,
        minerals: &Minerals,
    ) -> Result<()> {
        for (key, tex) in ["mineral", "fracture", "stain"]
            .into_iter()
            .zip(minerals.images(&self.fixed))
        {
            materials.set_image(handle, key, fixed(tex)?)?;
        }
        Ok(())
    }
}
