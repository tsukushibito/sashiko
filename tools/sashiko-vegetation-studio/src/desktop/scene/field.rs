//! Repeated rigid clumps for the test field. One source plot plus an optional
//! untrampled verge occupy mesh storage, regardless of view range.
use super::*;
use crate::{
    desktop::{
        meadow::View,
        prairie::{self, EDGE, Plane},
    },
    grass::Levels,
};
use grass::SurfaceMaps;
use sashiko_environment::WindField;
use sashiko_renderer::meadow::Tuft;
use sashiko_renderer::{
    model::{LodLayer, LodSelection, ScreenLod},
    pbr::PbrVertex,
};
use sashiko_vegetation_cook::Mesh;
use sashiko_vegetation_cook::grass::{GrassDesign, lod::Knob};

// The cooked four corners delimit a projection and its ground footprint.
// Expand the same indexed prototype for the studio's CPU reference view.
fn expand_tufts(mesh: &Mesh, tuft: Tuft) -> Mesh {
    let mut result = Mesh::default();
    for &[p, q, r, s] in mesh.vertices.as_chunks::<4>().0 {
        let edge = r.position - p.position;
        let depth = Vec3::new(-edge.z(), 0., edge.x());
        for strip in tuft.strips() {
            let base = result.vertices.len() as u32;
            for [u, t, d] in strip {
                let bottom = p.position + edge * u;
                let top = q.position + (s.position - q.position) * u;
                let mut vertex = p;
                vertex.position = bottom + (top - bottom) * t + depth * d;
                vertex.uv = [u, t];
                for (i, x) in vertex.uv.iter_mut().enumerate() {
                    *x = p.uv[i] + (s.uv[i] - p.uv[i]) * *x;
                }
                result.vertices.push(vertex);
            }
            result.indices.extend(Tuft::INDICES.map(|i| base + i));
        }
    }
    result
}

const MAX_TILES: usize = 86 * 86;
// Up to three layers per macro tile, plus visible metre cells within
// the bounded near ring. Independent of the size of the editable stand.
pub const CAPACITY: usize = MAX_TILES * 3 + 5000;
#[derive(Clone, Copy, Default)]
struct History {
    outer: [ScreenLod; 3],
    inner: [[ScreenLod; 2]; 16],
}
struct Clump {
    center: [f32; 2],
    object: RenderObject,
    triangles: usize,
}
struct Batch {
    parts: Vec<Clump>,
    combined: Option<Clump>,
    material: sashiko_renderer::material::MaterialHandle,
}

pub(super) struct Field {
    pub view: [[f32; 4]; 13],
    pub motion: sashiko::vegetation::grass::interaction::GrassInteractionField,
    pub last_step: u64,
    pub last_input: u64,
    pub last_position: Option<[f32; 2]>,
    last_reset: u64,
    steps: sashiko::rain::Footsteps,
    plot: Group,
    verge: Option<Group>,
    history: Vec<History>,
    pub counts: [usize; 6],
}
struct Group {
    levels: Arc<Levels>,
    charts: SurfaceMaps,
    layers: Vec<Batch>,
    color: bool,
}
impl Field {
    pub fn new(
        levels: &Arc<Levels>,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Materials,
    ) -> Result<Self> {
        Ok(Self {
            view: [[0.; 4]; 13],
            motion: Default::default(),
            last_step: 0,
            last_input: 0,
            last_position: None,
            last_reset: 0,
            steps: Default::default(),
            plot: Group::new(levels, v, r, m)?,
            verge: None,
            history: vec![History::default(); MAX_TILES],
            counts: [0; 6],
        })
    }
    pub fn materials(&self) -> [sashiko_renderer::material::MaterialHandle; 15] {
        std::array::from_fn(|i| {
            let group = if i / 5 == 1 {
                self.verge.as_ref().unwrap_or(&self.plot)
            } else {
                &self.plot
            };
            group.layers[i % 5].material
        })
    }
    pub fn matches(&self, levels: &Arc<Levels>, v: &View) -> bool {
        self.plot.matches(levels, v)
    }
    pub fn register(&self, a: &mut SceneAssets<'_>) {
        self.plot.register(a);
        if let Some(verge) = &self.verge {
            verge.register(a);
        }
        a.reserve_repeated_pbr_instances(CAPACITY);
    }
    pub fn release(self, m: &mut Meshes, a: &mut Materials) -> Result<()> {
        if let Some(verge) = self.verge {
            verge.release(m, a)?;
        }
        self.plot.release(m, a)
    }
    pub fn update(
        &mut self,
        g: &crate::grass::Reference,
        blades: &SurfaceMaps,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        self.plot
            .update(g.levels.as_ref().unwrap(), blades, v, r, m, a)?;
        if let Some(levels) = &g.verge {
            if self.verge.is_none() {
                self.verge = Some(Group::new(levels, v, r, a)?);
            }
            self.verge
                .as_mut()
                .unwrap()
                .update(levels, blades, v, r, m, a)?;
        } else if let Some(verge) = self.verge.take() {
            verge.release(m, a)?;
        }
        self.history.fill(History::default());
        Ok(())
    }
}
impl Group {
    fn new(
        levels: &Arc<Levels>,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Materials,
    ) -> Result<Self> {
        let charts = SurfaceMaps::new(&levels.projected.maps, r, m, v, false)?;
        Ok(Self {
            levels: levels.clone(),
            charts,
            layers: Vec::new(),
            color: v.colors,
        })
    }
    pub fn matches(&self, levels: &Arc<Levels>, v: &View) -> bool {
        Arc::ptr_eq(levels, &self.levels) && self.color == v.colors
    }
    pub fn register(&self, a: &mut SceneAssets<'_>) {
        for b in &self.layers {
            for c in b.parts.iter().chain(&b.combined) {
                a.add_object(c.object);
            }
        }
    }
    pub fn release(self, m: &mut Meshes, a: &mut Materials) -> Result<()> {
        for b in self.layers {
            for c in b.parts.into_iter().chain(b.combined) {
                m.remove(c.object.mesh)?;
            }
            a.remove(b.material)?;
        }
        a.remove(self.charts.material)?;
        Ok(())
    }
    pub fn update(
        &mut self,
        levels: &Arc<Levels>,
        blades: &SurfaceMaps,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        let design = &levels.design;
        if !Arc::ptr_eq(&levels.projected, &self.levels.projected) {
            let fresh = SurfaceMaps::new(&levels.projected.maps, r, a, v, false)?;
            a.remove(self.charts.material)?;
            self.charts = fresh;
        }

        for (l, cpu) in levels.layers.iter().enumerate() {
            let surface = if l < 3 { blades } else { &self.charts };
            let material = surface.layer(v, l)?;
            if let Some(b) = self.layers.get_mut(l) {
                a.replace_pbr(b.material, material)?;
                if Arc::ptr_eq(cpu, &self.levels.layers[l]) {
                    continue;
                }
                for c in b.parts.drain(..).chain(b.combined.take()) {
                    m.remove(c.object.mesh)?;
                }
            } else {
                self.layers.push(Batch {
                    parts: Vec::new(),
                    combined: None,
                    material: a.insert_pbr(material),
                });
            }
            let batch = &mut self.layers[l];
            for patch in &cpu.cells {
                let expanded = Tuft::level(l).map(|tuft| expand_tufts(&patch.mesh, tuft));
                let mesh = expanded.as_ref().unwrap_or(&patch.mesh);
                let side = design.stand.side;
                let repeat = (prairie::stride(side) / side) as usize;
                if l >= 3 && repeat > 1 {
                    let mut vertices = Vec::new();
                    let mut indices = Vec::new();
                    for dz in 0..repeat {
                        for dx in 0..repeat {
                            let delta = |k: usize| (k as f32 + 0.5 - repeat as f32 * 0.5) * side;
                            let base = vertices.len() as u32;
                            let shift = Vec3::new(delta(dx), 0., delta(dz));
                            let angle = turn(design, dx, dz);
                            let (sn, cs) = angle.sin_cos();
                            let rotate = |p: Vec3| {
                                Vec3::new(cs * p.x() + sn * p.z(), p.y(), cs * p.z() - sn * p.x())
                            };
                            for p in &mesh.vertices {
                                let [x, y, z, w] = p.tangent;
                                let [x, y, z] = rotate(Vec3::new(x, y, z)).to_array();
                                vertices.push(PbrVertex::new(
                                    (rotate(p.position) + shift).into(),
                                    rotate(p.normal).into(),
                                    [x, y, z, w],
                                    p.uv,
                                )?);
                            }
                            indices.extend(mesh.indices.iter().map(|i| base + i));
                        }
                    }
                    let handle =
                        m.create(sashiko_renderer::mesh::MeshData::pbr(&vertices, &indices)?)?;
                    batch.combined = Some(Clump {
                        center: [0.; 2],
                        object: RenderObject::new(handle, batch.material),
                        triangles: indices.len() / 3,
                    });
                }
                let mut vertices = Vec::with_capacity(mesh.vertices.len());
                for p in &mesh.vertices {
                    vertices.push(PbrVertex::new(
                        p.position.into(),
                        p.normal.into(),
                        p.tangent,
                        p.uv,
                    )?);
                }
                let handle = m.create(sashiko_renderer::mesh::MeshData::pbr(
                    &vertices,
                    &mesh.indices,
                )?)?;
                batch.parts.push(Clump {
                    center: patch.center,
                    object: RenderObject::new(handle, batch.material),
                    triangles: mesh.indices.len() / 3,
                });
            }
        }
        self.levels = levels.clone();
        self.color = v.colors;
        Ok(())
    }
}

fn turn(d: &GrassDesign, x: usize, z: usize) -> f32 {
    if d.stand.track > 0. {
        0.
    } else {
        subplot(x, z) as f32 * std::f32::consts::FRAC_PI_2
    }
}
fn subplot(x: usize, z: usize) -> usize {
    (x * 7 + z * 5 + x * z) % 4
}

/// Shared by reference meshes, the shadow proxies and the GPU placement.
pub(super) struct Layout {
    pub verge: bool,
    pub height: f32,
    turn: usize,
    mirror: bool,
    path: bool,
}
impl Layout {
    pub fn new(d: &GrassDesign, has_verge: bool, p: Plane, [i, j]: [i32; 2]) -> Self {
        let (s, c) = d.stand.direction.to_radians().sin_cos();
        let across = s.abs() > c.abs();
        let (column, row) = if across { (-j - 1, i) } else { (i, j) };
        let verge = has_verge && column != -1;
        let path = !verge && d.stand.track > 0.;
        // Reverse every other section to join the trail on the common edge.
        let mirror = path && row % 2 != 0;
        let phase = (i as f32 * 13.73 + j as f32 * 37.42).sin() * 912.713;
        let turn = if path {
            2 * usize::from(across && mirror)
        } else {
            phase.floor().rem_euclid(4.) as usize
        };
        let height = 1. + 0.13 * (p.x * 0.37 + p.z * 0.49).sin() + 0.11 * phase.fract();
        Self {
            verge,
            height,
            turn,
            mirror,
            path,
        }
    }
    pub fn orientation(&self, x: usize, z: usize, repeat: usize) -> usize {
        if self.path {
            return self.turn + 4 * usize::from(self.mirror);
        }
        let (x, z) = (x % repeat, z % repeat);
        let hi = repeat - 1;
        let (u, v) = match self.turn {
            0 => (x, z),
            1 => (hi - z, x),
            2 => (hi - x, hi - z),
            _ => (z, hi - x),
        };
        (self.turn + subplot(u, v)) % 4
    }
    fn tile(&self, p: Plane) -> Tile {
        let mut t = Tile::new(
            p,
            self.turn as f32 * std::f32::consts::FRAC_PI_2,
            self.height,
        );
        if self.mirror {
            t.mirror = -1.;
        }
        t
    }
}
#[derive(Clone, Copy)]
struct Tile {
    plane: Plane,
    cos: f32,
    sin: f32,
    h: f32,
    mirror: f32,
}
impl Tile {
    fn new(plane: Plane, angle: f32, h: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self {
            plane,
            sin,
            cos,
            h,
            mirror: 1.,
        }
    }
    fn shifted(&self, x: f32, z: f32, angle: f32) -> Self {
        let p = self.point([x, z]);
        let mut sub = Self::new(
            Plane {
                x: p.x(),
                z: p.z(),
                y: p.y(),
                ..self.plane
            },
            self.sin.atan2(self.cos) + angle,
            self.h,
        );
        sub.mirror = self.mirror;
        sub
    }
    fn point(&self, [x, z]: [f32; 2]) -> Vec3 {
        let p = self.plane;
        let z = z * self.mirror;
        let (x, z) = (
            p.x + self.cos * x + self.sin * z,
            p.z - self.sin * x + self.cos * z,
        );
        Vec3::new(x, p.height(x, z), z)
    }
    fn transform(&self, bend: [f32; 2], scale: f32) -> Result<Transform> {
        let p = self.plane;
        let (c, s) = (self.cos * scale, self.sin * scale);
        Ok(Transform::new([
            [c, bend[0], s * self.mirror, p.x],
            [
                p.dx * c - p.dz * s,
                self.h,
                (p.dx * s + p.dz * c) * self.mirror,
                p.y,
            ],
            [-s, bend[1], c * self.mirror, p.z],
        ])?)
    }
}

// One transition uses complementary fragment masks and a single shadow owner.
// The pixel error of a 1080p reference at the nominal distance is one pixel.
fn select<const N: usize>(
    history: &mut [ScreenLod; N],
    d: &GrassDesign,
    start: usize,
    distance: f32,
    focal: f32,
) -> LodSelection {
    sashiko::vegetation::grass::render::select(history, distance, focal, |i| {
        let l = start + i;
        let s = d.lod[l];
        (Knob::End.value(s, l), Knob::Fade.value(s, l))
    })
}
struct Output<'a> {
    group: &'a Group,
    motion: Option<&'a sashiko::vegetation::grass::interaction::GrassInteractionField>,
    ground: RenderObject,
    counts: &'a mut [usize; 6],
    objects: &'a mut Vec<RenderObject>,
    wind: &'a WindField,
    seconds: f32,
    stiffness: f32,
    wide: bool,
    gpu: bool,
}
impl Output<'_> {
    fn part(
        &mut self,
        l: usize,
        patch: &Clump,
        tile: &Tile,
        layer: Option<LodLayer>,
    ) -> Result<()> {
        let root = tile.point(patch.center);
        let bend = if l == 5 {
            [0.; 2]
        } else {
            sashiko::vegetation::grass::render::bend(
                root,
                self.stiffness,
                self.wind.bend(root).to_array(),
                self.seconds,
            )
        };
        let mut proxy = *tile;
        let mut bend = bend;
        if let Some(motion) = self.motion
            && l == 2
        {
            let contact = motion.bend([root.x(), root.z()], usize::from(self.stiffness > 0.56));
            proxy.h *= 1. - 0.75 * (contact[0].powi(2) + contact[1].powi(2)).min(1.);
            bend[0] += contact[0];
            bend[1] += contact[1];
        }
        let obj = sashiko::vegetation::grass::render::instance(
            patch.object,
            proxy.transform(bend, 1.)?,
            l,
            layer,
        );
        self.counts[l] += patch.triangles;
        self.objects.push(obj);
        Ok(())
    }
    fn bed(&mut self, tile: &Tile, side: f32) -> Result<()> {
        let mut soil = self.ground;
        soil.transform = tile.transform([0.; 2], side * 0.25)?;
        self.objects.push(soil);
        Ok(())
    }
    fn shadow(&mut self, tile: &Tile) -> Result<()> {
        for c in &self.group.layers[2].parts {
            self.part(2, c, tile, None)?;
            self.objects.last_mut().unwrap().camera_visible = false;
        }
        Ok(())
    }
    fn fixed(&mut self, tile: &Tile, d: &GrassDesign, l: usize, soil: bool) -> Result<()> {
        if soil && l < 2 {
            self.bed(tile, d.stand.side)?;
        }
        if self.gpu && l < 5 {
            self.shadow(tile)?;
        } else {
            for part in &self.group.layers[l].parts {
                self.part(l, part, tile, None)?
            }
        }
        if (2..5).contains(&l) && soil {
            self.part(5, &self.group.layers[5].parts[0], tile, None)?;
        }
        Ok(())
    }
    fn broad(&mut self, l: usize, tile: &Tile, layer: Option<LodLayer>) -> Result<()> {
        let b = &self.group.layers[l];
        if let Some(p) = b.combined.as_ref().or(b.parts.first()) {
            self.part(l, p, tile, layer)?;
        }
        Ok(())
    }
    fn auto(
        &mut self,
        t: &Tile,
        d: &GrassDesign,
        eye: Vec3,
        focal: f32,
        h: &mut History,
        soil: bool,
    ) -> Result<()> {
        let center = t.point([0.; 2]);
        let range = (center - eye).length();
        let outer = select(&mut h.outer, d, 2, range, focal);
        let mut it = outer.layers(255);
        let first = it.next().unwrap();
        let next = it.next();
        // Gradually replace bare trial soil by projected ground cover.
        // Neither ground layer is cut out when the last tufts disappear.
        let outgoing = first.level + 2;
        let side = d.stand.side as usize;
        let width = if self.wide {
            prairie::stride(d.stand.side) as usize
        } else {
            side
        };
        let repeat = width / side;
        let layout = &self.group.levels.design;
        let sub = |x: usize, z: usize| {
            let offset = |v: usize| (v as f32 + 0.5 - repeat as f32 * 0.5) * d.stand.side;
            t.shifted(offset(x), offset(z), turn(layout, x, z))
        };
        let top = if self.wide {
            self.group.layers[5]
                .combined
                .as_ref()
                .unwrap_or(&self.group.layers[5].parts[0])
        } else {
            &self.group.layers[5].parts[0]
        };
        if outgoing == 5 || (soil && range > 6.) {
            self.part(5, top, t, None)?;
        } else if soil {
            self.bed(t, width as f32)?;
            if range > 2.0 {
                let threshold = (255. * ((6. - range) * 0.25)) as u8;
                let bed = self.objects.last_mut().unwrap();
                bed.transform = bed.transform.with_lod_coverage(threshold, false);
                self.part(5, top, t, None)?;
                let turf = self.objects.last_mut().unwrap();
                turf.transform = turf.transform.with_lod_coverage(threshold, true);
            }
        }
        if self.gpu {
            if range < 4.5 {
                for z in 0..repeat {
                    for x in 0..repeat {
                        self.shadow(&sub(x, z))?;
                    }
                }
            }
            return Ok(());
        }
        if outgoing == 2 && next.is_none() {
            for z in 0..width {
                for x in 0..width {
                    let offset = [x, z].map(|v| (v % side) as f32 + 0.5 - side as f32 * 0.5);
                    let local = sub(x / side, z / side);
                    let p = local.point(offset);
                    let near = select(&mut h.inner[z * width + x], d, 0, (p - eye).length(), focal);
                    for layer in near.layers(255) {
                        let l = layer.level;
                        if let Some(c) = self.group.layers[l]
                            .parts
                            .iter()
                            .find(|c| c.center == offset)
                        {
                            self.part(l, c, &local, Some(layer))?;
                        }
                    }
                }
            }
        } else {
            for layer in std::iter::once(first).chain(next) {
                let l = layer.level + 2;
                if l >= 5 {
                    continue;
                }
                if l >= 3 && self.wide {
                    self.broad(l, t, Some(layer))?;
                } else {
                    for z in 0..repeat {
                        for x in 0..repeat {
                            for c in &self.group.layers[l].parts {
                                self.part(l, c, &sub(x, z), Some(layer))?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Field {
    fn simulate_contact(&mut self, e: &Editor, d: &GrassDesign, eye: Vec3) {
        use sashiko::vegetation::grass::interaction::GrassInteractor;
        let v = &e.meadow;
        let now = (v.elapsed * 60.).round() as u64;
        if self.last_reset != v.reset || now < self.last_step {
            self.motion.clear();
            self.last_reset = v.reset;
            self.last_position = None;
            self.steps = Default::default();
        }
        let pos = [eye.x(), eye.z()];
        let elapsed = now.saturating_sub(self.last_step).min(12);
        let start = self.last_position.unwrap_or(pos);
        let active = e.in_field() && v.walking;
        let rain = [0., 5., 25., 90.][v.rain];
        for k in 0..elapsed {
            self.motion
                .advance(rain, 0.48 + v.values[1] * 0.09, [d.response; 3]);
            if active {
                let point = |i: u64| {
                    std::array::from_fn::<_, 2, _>(|j| {
                        start[j] + (pos[j] - start[j]) * i as f32 / elapsed as f32
                    })
                };
                let a = point(k);
                let b = point(k + 1);
                let foot = self
                    .steps
                    .walk(a.into(), b.into())
                    .map(|p| p.position.to_array());
                self.motion.touch(
                    GrassInteractor {
                        id: 0,
                        from: a,
                        to: b,
                        foot,
                        radius: 0.25,
                        height: 1.65,
                        speed: (b[0] - a[0]).hypot(b[1] - a[1]) * 60.,
                        grounded: true,
                    },
                    d.response,
                );
            }
            let tick = self.last_step + k;
            if rain > 0. && tick.is_multiple_of((90. / rain).ceil() as u64) {
                let arg = tick as f32 * 1.76;
                let center = if e.in_field() { pos } else { [0.; 2] };
                self.motion.hit(
                    [
                        center[0] + arg.sin() * 0.46,
                        center[1] + (arg * 1.73).cos() * 0.46,
                    ],
                    [0.7, 0.2],
                    0.95,
                    d.response,
                );
            }
        }
        self.last_step = now;
        if elapsed > 0 || !e.wind {
            self.last_position = active.then_some(pos);
        }
        if !active {
            self.steps = Default::default();
        }
        if self.last_input != v.action
            && let Some([x, y]) = v.click
        {
            self.last_input = v.action;
            let vector = |i: usize| Vec3::new(self.view[i][0], self.view[i][1], self.view[i][2]);
            let ray = vector(3)
                + vector(1) * ((x * 2. - 1.) * self.view[1][3])
                + vector(2) * ((1. - y * 2.) * self.view[2][3]);
            if ray.y() < -0.001 {
                let mut h = if active || e.in_field() {
                    eye.y() - v.walk.height
                } else {
                    0.
                };
                let mut pt = eye;
                for _ in 0..4 {
                    pt = eye + ray * ((h - eye.y()) / ray.y());
                    if e.in_field() {
                        h = Plane::under(pt.x(), pt.z(), prairie::stride(d.stand.side))
                            .height(pt.x(), pt.z());
                    }
                }
                let p = [pt.x(), pt.z()];
                if v.test == Some(true) {
                    self.motion.hit(p, [ray.x(), ray.z()], 1., d.response);
                } else {
                    self.motion.touch(
                        GrassInteractor {
                            id: 1,
                            from: [p[0] - 0.02, p[1] + 0.03],
                            to: p,
                            foot: Some(p),
                            radius: 0.22,
                            height: 1.5,
                            speed: if v.running { 5.5 } else { 2.5 },
                            grounded: true,
                        },
                        d.response,
                    );
                }
            }
        }
        if v.values[0] > 0. {
            for w in self.motion.water.iter_mut().flatten() {
                *w = w.max(v.values[0]);
            }
        }
        self.motion.prepare(pos, [d.response; 3]);
    }
    pub fn draw(
        &mut self,
        e: &Editor,
        camera: CameraView,
        ground: RenderObject,
        wind: &WindField,
        seconds: f32,
        objects: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let crate::studio::Preview::Grass(g) = e.shown().as_ref() else {
            unreachable!()
        };
        let d = &g.design;
        let view = &e.meadow;
        let side = d.stand.side;
        let mix = d.stand.ratio;
        let stiffness =
            1. - 0.84 * (d.plants[0].stiffness * (1. - mix) + d.plants[1].stiffness * mix);
        self.counts = [0; 6];
        let eye: Vec3 = camera.camera.eye().into();
        let focal = (camera.extent[1] as f32 / 1080.).clamp(0.75, 1.4);
        if view.gpu {
            self.view = super::gpu::view(
                e,
                camera,
                side,
                self.verge.is_none() || !e.in_field(),
                wind,
                seconds,
            );
            self.simulate_contact(e, d, eye);
        }
        let mut out = Output {
            group: &self.plot,
            motion: view.gpu.then_some(&self.motion),
            ground,
            wind,
            seconds,
            stiffness,
            wide: e.in_field(),
            gpu: view.gpu,
            counts: &mut self.counts,
            objects,
        };
        if !e.in_field() {
            let t = Tile::new(
                Plane {
                    x: 0.,
                    y: 0.,
                    z: 0.,
                    dx: 0.,
                    dz: 0.,
                },
                0.,
                1.,
            );
            if view.automatic {
                out.auto(&t, d, eye, focal, &mut self.history[0], view.soil)?;
            } else {
                out.fixed(&t, d, view.level, view.soil)?;
            }
            return Ok(());
        }
        let size = prairie::stride(side);
        let (_, dir) = view.walk.pose(size);
        let right = dir.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(dir);
        let slope = 28f32.to_radians().tan();
        let horizontal = slope * camera.extent[0] as f32 / camera.extent[1] as f32;
        let focus = view.walk.aimed(size);
        let radius = (EDGE / size).ceil() as i32;

        for j in -radius..radius {
            for i in -radius..radius {
                if view.isolate && !view.automatic && [i, j] != focus {
                    continue;
                }
                let p = Plane::new([i, j], size);
                let rel = Vec3::new(p.x, p.y + 0.35, p.z) - eye;
                let depth = rel.dot(dir);
                let safe = rel.length() < 8.;
                if !safe
                    && (depth < -5.
                        || rel.dot(right).abs() > depth * horizontal + 6. + horizontal * 3.
                        || rel.dot(up).abs() > depth * slope + 6.)
                {
                    continue;
                }
                let layout = Layout::new(d, self.verge.is_some(), p, [i, j]);
                let group = if layout.verge {
                    self.verge.as_ref().unwrap()
                } else {
                    &self.plot
                };
                out.group = group;
                let tile = layout.tile(p);
                let slot = ((j + radius) * radius * 2 + i + radius) as usize;
                if !view.automatic && [i, j] == focus {
                    let repeat = (size / side) as usize;
                    for z in 0..repeat {
                        for x in 0..repeat {
                            let delta = |v: usize| (v as f32 + 0.5) * side - size * 0.5;
                            out.fixed(
                                &tile.shifted(delta(x), delta(z), turn(&group.levels.design, x, z)),
                                d,
                                view.level,
                                true,
                            )?;
                        }
                    }
                } else {
                    out.auto(&tile, d, eye, focal, &mut self.history[slot], true)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn root_does_not_move_when_wind_bends_a_rotated_cell() {
        let base = Plane::new([-9, 12], 4.);
        for i in 0..4 {
            let mut macro_tile = Tile::new(base, std::f32::consts::FRAC_PI_2 * i as f32, 1.13);
            if i % 2 == 1 {
                macro_tile.mirror = -1.;
            }
            let tile = macro_tile.shifted(1.5, -0.5, 1.57);
            let pos = [0.31, 0., -0.22];
            let root = tile.point([pos[0], pos[2]]);
            for wind in [[0., 0.], [0.3, -0.2]] {
                let transform = tile.transform(wind, 1.).unwrap();
                let p: Vec3 = transform.transform_point(pos).into();
                assert!((root - p).length() < 1e-5);
                assert!((root.y() - base.height(p.x(), p.z())).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn trail_joins_adjacent_tilted_plots() {
        let a = Tile::new(Plane::new([-1, 0], 4.), 0., 1.);
        let mut b = Tile::new(Plane::new([-1, 1], 4.), 0., 1.);
        b.mirror = -1.;
        for x in [-1., 0., 0.42, 1.] {
            assert!((a.point([x, 2.]) - b.point([x, 2.])).length() < 1e-5);
        }
    }
    #[test]
    fn projected_thresholds_share_one_shadow_and_survive_round_trip() {
        let doc = GrassDesign::preset("plumes").unwrap();
        let mut history = [ScreenLod::default(); 5];
        for i in (0..5).chain((0..5).rev()) {
            let end = Knob::End.value(doc.lod[i], i);
            for f in [0.75, 1., 1.4] {
                let layers: Vec<_> = select(&mut history, &doc, 0, end * f, f)
                    .layers(255)
                    .collect();
                assert_eq!(layers.len(), 2);
                assert_eq!([layers[0].level, layers[1].level], [i, i + 1]);
                assert_eq!(layers.iter().filter(|l| l.casts_shadow).count(), 1);
            }
        }
    }
}
