//! Prepared metre-scale rock assets. No generator, texture loader or renderer state.
use super::TileId;
use sashiko_math::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
mod contact;
mod pick;

/// Normalized around the local origin. Shared topology includes all split faces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockMesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl RockMesh {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.positions.len() > 65_536
            || self.triangles.len() > 131_072
            || self.triangles.is_empty()
            || !self.positions.iter().all(|p| p.dot(*p) < 4.)
        {
            return Err("invalid rock mesh bounds");
        }
        for face in &self.triangles {
            if face.iter().any(|&i| i as usize >= self.positions.len()) {
                return Err("invalid rock vertex index");
            }
            let [a, b, c] = face.map(|i| self.positions[i as usize]);
            let n = (b - a).cross(c - a);
            if n.dot(n) < 1e-20 {
                return Err("degenerate rock triangle");
            }
        }
        Ok(())
    }
    /// One smoothing group per closed fragment. The two sides of a joint
    /// never share vertices, even when their fracture lips almost touch.
    pub fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.positions.len()];
        for face in &self.triangles {
            // Weight by the incident angle. Six thin triangles from one
            // cubemap chart must not overwhelm two wider ones at its rim.
            let points = face.map(|i| self.positions[i as usize]);
            let [a, b, c] = points;
            let v = (b - a).cross(c - a).normalize_or_zero();
            for (k, &i) in face.iter().enumerate() {
                let left = points[(k + 1) % 3] - points[k];
                let right = points[(k + 2) % 3] - points[k];
                normals[i as usize] += v * left.cross(right).length().atan2(left.dot(right));
            }
        }
        normals.iter_mut().for_each(|n| *n = n.normalize_or_zero());
        normals
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockPrototype {
    pub lods: [RockMesh; 3],
    /// Maximum deviation at the finest vertices, in fractions of unit size.
    pub error: [f32; 3],
    pub collision: RockMesh,
    pub indirect: RockMesh,
}

impl RockPrototype {
    /// Monotone object-space error bounds in units of the prototype.
    pub fn valid_deviation([full, middle, far]: [f32; 3]) -> bool {
        full == 0. && full <= middle && middle <= far && far <= 4.
    }
    /// A caster is an alias of an existing mesh. Never submit both to one shadow pass.
    pub fn shadow(&self) -> &RockMesh {
        &self.lods[1]
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        for m in self.lods.iter().chain([&self.collision, &self.indirect]) {
            m.validate()?;
        }
        if !Self::valid_deviation(self.error) {
            return Err("invalid rock deviation");
        }
        Ok(())
    }
}

/// RGBA8 pyramids, tightly packed from the base to 1 × 1.
/// Color is sRGB, all other lanes are linear.
/// The height field and its derivatives share a single physical period.
#[derive(Debug, Clone, PartialEq)]
pub struct RockMaterial {
    pub edge: u32,
    pub period_m: f32,
    /// Reflectance RGB, perceptual roughness.
    pub color: Vec<u8>,
    /// Tangent normal XY, height, ambient visibility.
    pub relief: Vec<u8>,
    /// Oxidation, sediment, lichen and water retention.
    pub weather: Vec<u8>,
}

impl RockMaterial {
    /// Shared by the granite cooker and the editor's two live image sets.
    pub const GRANITE_EDGE: u32 = 2048;

    pub fn levels(&self) -> u32 {
        self.edge.checked_ilog2().map_or(0, |n| n + 1)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.edge.is_power_of_two()
            || !(64..=4096).contains(&self.edge)
            || !(0.05..=128.).contains(&self.period_m)
            || [&self.color, &self.relief, &self.weather]
                .iter()
                .any(|v| v.len() != 4 * ((self.edge as usize).pow(2) * 4 - 1) / 3)
        {
            return Err("invalid mineral atlas");
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct RockLibrary {
    pub prototypes: Vec<RockPrototype>,
    pub material: Arc<RockMaterial>,
}

impl RockLibrary {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.prototypes.is_empty() || self.prototypes.len() > 256 {
            return Err("invalid rock prototype count");
        }
        self.material.validate()?;
        self.prototypes.iter().try_for_each(RockPrototype::validate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RockKind {
    Wall,
    Block,
    Scree,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockPose {
    pub center: Vec3,
    /// Full dimensions in metres along local X, Y and Z.
    pub size: Vec3,
    /// Right-handed radians about Y after the local tilt about X.
    pub yaw: f32,
    #[serde(default)]
    pub tilt: f32,
}

impl RockPose {
    pub fn valid(&self) -> bool {
        self.center
            .to_array()
            .iter()
            .all(|x| x.abs() <= 10_000_000.)
            && self
                .size
                .to_array()
                .iter()
                .all(|v| (0.02..=128.).contains(v))
            && self.yaw.is_finite()
            && self.tilt.is_finite()
    }
    pub fn rotate(&self, p: Vec3) -> Vec3 {
        let (s, c) = self.tilt.sin_cos();
        let (r, q) = self.yaw.sin_cos();
        let z = p.y() * s + p.z() * c;
        Vec3::new(p.x() * q + z * r, p.y() * c - p.z() * s, z * q - p.x() * r)
    }
    pub fn point(&self, p: Vec3) -> Vec3 {
        self.center
            + self.rotate(Vec3::new(
                p.x() * self.size.x(),
                p.y() * self.size.y(),
                p.z() * self.size.z(),
            ))
    }
    pub fn normal(&self, n: Vec3) -> Vec3 {
        self.rotate(Vec3::new(
            n.x() / self.size.x(),
            n.y() / self.size.y(),
            n.z() / self.size.z(),
        ))
        .normalize_or_zero()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockInstance {
    pub id: u64,
    pub parent: Option<u64>,
    pub owner: TileId,
    pub prototype: u16,
    pub kind: RockKind,
    pub pose: RockPose,
    pub weathering: f32,
    pub wetness: f32,
}

#[derive(Clone, Debug)]
pub struct RockField {
    pub library: Arc<RockLibrary>,
    pub instances: Vec<RockInstance>,
    pub mineral_surface: bool,
}

impl RockField {
    /// A site tint or a decorative fragment does not affect a body.
    pub fn same_solids(&self, other: &Self) -> bool {
        fn solids(f: &RockField) -> impl Iterator<Item = (TileId, u16, RockPose)> + '_ {
            f.instances
                .iter()
                .filter(|p| p.kind != RockKind::Scree)
                .map(|p| (p.owner, p.prototype, p.pose))
        }
        Arc::ptr_eq(&self.library, &other.library) && solids(self).eq(solids(other))
    }
    /// Called at preparation or import. Parents precede their children so
    /// validating the hierarchy requires one pass and rules out all cycles.
    pub fn validate_placements(&self, grid: super::TerrainGrid) -> Result<(), &'static str> {
        Self::validate_group(grid, self.library.prototypes.len(), &self.instances)
    }
    /// Check a standalone owner page without decoding the render library.
    pub fn validate_group(
        grid: super::TerrainGrid,
        prototypes: usize,
        instances: &[RockInstance],
    ) -> Result<(), &'static str> {
        let mut ids = std::collections::BTreeMap::new();
        for p in instances {
            let xz = [p.pose.center.x(), p.pose.center.z()];
            let home = grid.tile_at(xz).ok_or("rock outside the terrain")?;
            if (p.parent.is_none() && p.owner != home)
                || p.parent
                    .is_some_and(|parent| ids.get(&parent) != Some(&p.owner))
            {
                return Err("rock group has a missing parent or inconsistent owner");
            }
            if p.id == 0 || ids.insert(p.id, p.owner).is_some() {
                return Err("reserved or duplicate rock id");
            }
            if !p.pose.valid()
                || p.prototype as usize >= prototypes
                || grid.tile_index(p.owner).is_none()
                || !(0. ..=1.).contains(&p.wetness)
                || !(0. ..=1.).contains(&p.weathering)
            {
                return Err("invalid rock placement");
            }
        }
        Ok(())
    }
}

/// IDs refer to the owning tile of the group, even for a child across the seam.
/// Geometry and material dirtiness are independent of height-field updates.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct RockChanges {
    pub placement: Vec<TileId>,
    pub shading: Vec<TileId>,
    pub collision: Vec<TileId>,
    /// Rebind shared material data even on an exposed bed without placements.
    pub surface: bool,
}

impl RockChanges {
    pub fn between(
        grid: super::TerrainGrid,
        old: Option<&RockField>,
        new: Option<&RockField>,
    ) -> Self {
        if old.zip(new).is_some_and(|(a, b)| std::ptr::eq(a, b)) {
            return Self::default();
        }
        let shared = old
            .zip(new)
            .is_some_and(|(a, b)| Arc::ptr_eq(&a.library, &b.library));
        let surface = match (old, new) {
            (None, None) => return Self::default(),
            (Some(a), Some(b)) => !shared || a.mineral_surface != b.mineral_surface,
            _ => true,
        };
        let mut changes = Self {
            surface,
            ..Self::default()
        };
        let mut actors = std::collections::BTreeMap::new();
        for a in old.into_iter().flat_map(|f| &f.instances) {
            actors.insert(a.id, a);
        }
        let mut dirty = vec![[false; 3]; grid.tile_count()];
        let mut mark = |a: &RockInstance, moved: bool, shade: bool| {
            if let Some(i) = grid.tile_index(a.owner) {
                dirty[i][0] |= moved;
                dirty[i][1] |= shade || moved;
                dirty[i][2] |= moved && a.kind != RockKind::Scree;
            }
        };
        for b in new.into_iter().flat_map(|f| &f.instances) {
            if let Some(a) = actors.remove(&b.id) {
                let moved = !shared
                    || a.pose != b.pose
                    || a.owner != b.owner
                    || a.kind != b.kind
                    || a.parent != b.parent
                    || a.prototype != b.prototype;
                let shade = surface || a.wetness != b.wetness || a.weathering != b.weathering;
                mark(a, moved, shade);
                mark(b, moved, shade);
            } else {
                mark(b, true, true);
            }
        }
        for a in actors.values() {
            mark(a, true, true);
        }
        for (id, [placement, shading, collision]) in grid.tiles().zip(dirty) {
            if placement {
                changes.placement.push(id);
            }
            if shading {
                changes.shading.push(id);
            }
            if collision {
                changes.collision.push(id);
            }
        }
        changes
    }
}
