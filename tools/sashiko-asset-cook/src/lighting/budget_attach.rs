//! Convert budget atlas mip zero to the renderer's addressable irradiance pages.
mod seams;
mod visibility;
use super::*;
use glam::{Mat4, Vec4};
use sashiko_asset::{MeshVertex, scene::Placement};
use sashiko_renderer::pbr::SurfacePageRecord;

#[derive(Deserialize)]
struct Atlas {
    source: String,
    #[serde(default = "super::budget::default_bc6h")]
    bc6h: bool,
    #[serde(default = "super::budget::default_denoise")]
    denoise: bool,
    rough_reflection_lightmaps: Option<bool>,
    max_surface_bytes: Option<u64>,
    #[serde(default)]
    probe_budget: super::probe_plan::Budget,
    #[serde(default)]
    probe_primitives: Vec<usize>,
    pages: Vec<Page>,
}
#[derive(Deserialize)]
struct Page {
    size: [usize; 2],
    faces: usize,
}
#[derive(Default)]
struct Drawing {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
    coordinates: Vec<u8>,
    lookup: HashMap<[u32; 14], u32>,
}

impl Drawing {
    fn corner(&mut self, v: MeshVertex, uv: [f32; 2]) -> Result<(), Error> {
        let mut key = [0; 14];
        for (dst, x) in key.iter_mut().zip(
            v.position
                .into_iter()
                .chain(v.normal)
                .chain(v.tangent)
                .chain(v.uv)
                .chain(uv),
        ) {
            *dst = x.to_bits();
        }
        let index = match self.lookup.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let id = u32::try_from(self.vertices.len())?;
                self.vertices.push(v);
                self.coordinates
                    .extend(uv.into_iter().flat_map(f32::to_le_bytes));
                *e.insert(id)
            }
        };
        self.indices.push(index);
        Ok(())
    }
}

fn vertex(src: [MeshVertex; 3], b: [f32; 3], tr: Transform, matrix: Mat4) -> MeshVertex {
    let weighted = |a: [Vec3; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let normal =
        Vec3::from(tr.transform_normal(weighted(src.map(|v| Vec3::from(v.normal))).into()))
            .try_normalize()
            .unwrap_or_else(|| {
                let [a, b, c] = src.map(|v| Vec3::from(tr.transform_point(v.position)));
                (b - a).cross(c - a).normalize_or(Vec3::Y)
            });
    let tangent = matrix.transform_vector3(weighted(src.map(|v| Vec4::from(v.tangent).truncate())));
    let tangent = (tangent - normal * normal.dot(tangent))
        .try_normalize()
        .unwrap_or_else(|| normal.any_orthonormal_vector());
    let sign = src
        .iter()
        .zip(b)
        .map(|(v, w)| v.tangent[3] * w)
        .sum::<f32>();
    let uv = src
        .iter()
        .zip(b)
        .map(|(v, w)| Vec2::from(v.uv) * w)
        .sum::<Vec2>();
    MeshVertex {
        position: tr.transform_point(weighted(src.map(|v| Vec3::from(v.position))).into()),
        normal: normal.into(),
        uv: uv.into(),
        uv1: src[0].uv1.map(|_| {
            src.iter()
                .zip(b)
                .map(|(v, w)| Vec2::from(v.uv1.unwrap()) * w)
                .sum::<Vec2>()
                .into()
        }),
        tangent: tangent
            .extend(if (sign < 0.) ^ tr.mirrored() { -1. } else { 1. })
            .into(),
    }
}

pub(super) fn payload_extent([w, h]: [usize; 2], placements: usize) -> Result<[usize; 2], Error> {
    if w == 0 || h == 0 || w > 2046 || h > 2048 {
        return Err("budget atlas exceeds renderer page addressing".into());
    }
    let pitch = w + 2;
    Ok([pitch, h + 2 + (1 + 2 * placements).div_ceil(pitch)])
}

fn storage_extent(size: [usize; 2], placements: usize, bc6h: bool) -> Result<[usize; 2], Error> {
    let [pitch, rows] = payload_extent(size, placements)?;
    if !bc6h {
        return Ok([pitch, rows]);
    }
    let pitch = pitch.next_multiple_of(4);
    Ok([pitch, size[1] + 2 + (1 + 2 * placements).div_ceil(pitch)])
}

/// Layout cost estimate before tracing scene-dependent sky masks. Use a uniform
/// nonzero mask across the atlas, between the zero-mask header and tail.
/// Mixed 8x8 mask tiles take two palette words and two one-bit index words.
pub(super) fn page_bytes(
    size: [usize; 2],
    placements: usize,
    bc6h: bool,
) -> Result<(u64, u64), Error> {
    let [w, h] = payload_extent(size, placements)?;
    let raw = (w * h * 16) as u64;
    if !bc6h {
        return Ok((raw, raw));
    }
    let [pitch, rows] = storage_extent(size, placements, true)?;
    let padded = rows.next_multiple_of(4);
    let first = 1 + 2 * placements;
    let end = first + pitch * (size[1] + 2);
    let tiles = pitch.div_ceil(8) * padded.div_ceil(8);
    let mut mixed = 0;
    for y in (0..padded).step_by(8) {
        for x in (0..pitch).step_by(8) {
            let cols = (pitch - x).min(8);
            // The whole tile is uniform, except for the run's ends and partial edge tiles.
            let start = y * pitch + x;
            let last = start + 7 * pitch + cols;
            if last <= first || start >= end || (first <= start && last <= end && cols == 8) {
                continue;
            }
            let ones: usize = (0..8)
                .map(|dy| {
                    let at = start + dy * pitch;
                    (at + cols).min(end).saturating_sub(at.max(first))
                })
                .sum();
            mixed += usize::from(ones > 0 && ones < 64);
        }
    }
    let encoded = pitch * padded + first * 16 + 4 * tiles + 16 * mixed;
    Ok((encoded.min(pitch * rows * 16) as u64, raw))
}

fn read_irradiance(
    atlas: &Path,
    filtered: Option<&crate::store::Scratch>,
    page: usize,
    [w, h]: [usize; 2],
) -> Result<Vec<Vec3>, Error> {
    payload_extent([w, h], 0)?;
    if let Some(scratch) = filtered {
        let bytes = fs::read(scratch.0.join(format!("{page}.rgb32f")))?;
        if bytes.len() != w * h * 12 {
            return Err("invalid denoised lightmap size".into());
        }
        return Ok(bytes
            .as_chunks::<12>()
            .0
            .iter()
            .map(|p| {
                Vec3::from_array(std::array::from_fn(|i| {
                    f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())
                })) * std::f32::consts::PI
            })
            .collect());
    }
    let raw = fs::read(atlas.join(format!("{page}.rgba16f")))?;
    let direct = fs::read(atlas.join(format!("{page}.static.rgb32f")))?;
    let base = raw.get(..w * h * 8).ok_or("truncated base mip")?;
    if direct.len() != w * h * 12 {
        return Err("invalid unreflected lighting mip".into());
    }
    Ok(base
        .as_chunks::<8>()
        .0
        .iter()
        .zip(direct.as_chunks::<12>().0)
        .map(|(indirect, sky)| {
            Vec3::from_array(std::array::from_fn(|c| {
                let sky = f32::from_le_bytes(sky[4 * c..4 * c + 4].try_into().unwrap());
                (sky + half::f16::from_le_bytes([indirect[2 * c], indirect[2 * c + 1]]).to_f32())
                    * std::f32::consts::PI
            }))
        })
        .collect())
}

fn page_payload(
    mut irradiance: Vec<Vec3>,
    sky: &[u32],
    [w, h]: [usize; 2],
    ids: Vec<u32>,
    bc6h: bool,
    rough_reflection_lightmaps: bool,
    seams: &[seams::Seam],
) -> Result<(SurfacePageRecord, Vec<u8>), Error> {
    let [pitch, height] = storage_extent([w, h], ids.len(), bc6h)?;
    seams::reconcile(&mut irradiance, [w, h], seams);
    let start = 1 + 2 * ids.len();
    let mut bytes = Vec::with_capacity(height * pitch * 16);
    let mut push = |p: [f32; 4]| bytes.extend(p.into_iter().flat_map(f32::to_le_bytes));
    push([
        ids.len() as f32,
        1.,
        start as f32,
        (2 + u8::from(rough_reflection_lightmaps)) as f32,
    ]);
    let origin = (pitch + 1) as f32;
    for _ in &ids {
        push([origin, pitch as f32, origin, pitch as f32]);
        push([w as f32, h as f32, 0., 0.]);
    }
    for y in 0..h + 2 {
        for x in 0..pitch {
            let col = x.saturating_sub(1).min(w - 1);
            let row = y.saturating_sub(1).min(h - 1);
            let i = row * w + col;
            push(irradiance[i].extend(sky[i] as f32).to_array());
        }
    }
    bytes.resize(height * pitch * 16, 0);
    let record = SurfacePageRecord::from_texels(1, [pitch as u32, height as u32], ids, &bytes)?;
    if bc6h {
        return Ok(record.encode_compact(bytes)?);
    }
    Ok((record, bytes))
}

pub(crate) fn attach(dir: &Path, atlas: &Path) -> Result<(), Error> {
    let _lock = crate::store::lock(&dir.join("scene-cook.lock"))?;
    let original = source(dir)?;
    let scene = from_source(dir, &original, atlas)?;
    publish(dir, &scene, &original)
}

pub(super) fn from_source(
    dir: &Path,
    original: &[u8],
    atlas: &Path,
) -> Result<ScenePackage, Error> {
    let mut scene: ScenePackage = serde_json::from_slice(original)?;
    scene.validate()?;
    let metadata: Atlas = serde_json::from_slice(&fs::read(atlas.join("atlas.json"))?)?;
    if metadata.source != Digest::of(original).to_string() {
        return Err("atlas source manifest mismatch".into());
    }
    let filtered = if metadata.denoise {
        let scratch = crate::store::Scratch::new(dir)?;
        let python = std::env::var_os("PYTHON")
            .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into());
        let status = std::process::Command::new(python)
            .args([
                "-B",
                "-c",
                include_str!("../../python/lightmap/denoise_budget.py"),
            ])
            .arg(atlas)
            .arg(&scratch.0)
            .status()?;
        if !status.success() {
            return Err(format!("OIDN lightmap denoising failed ({status})").into());
        }
        Some(scratch)
    } else {
        None
    };
    let store = ObjectStore::new(dir);
    let mut cache = MeshCache::new();
    let settings = Settings {
        probe_budget: metadata.probe_budget,
        probe_primitives: metadata.probe_primitives,
        ..Default::default()
    };
    let (diffuse, reflections) =
        super::probe_plan::on_source(dir, &scene, &settings, &store, &mut cache)?;
    let transport =
        transport_geometry(&scene, &store, &mut cache, Some(&settings.probe_primitives))?;
    let (materials, textures) = materials::materials(&scene, &store)?;
    let visibility_world = BakeScene::from_surfaces(transport.triangles, materials, textures)?;
    let mut uv_objects = BTreeMap::new();
    let mut mapped = HashSet::new();
    let mut placements = Vec::new();
    let mut records = Vec::new();
    let mut pages = Vec::new();
    let mut page_hashes = HashSet::new();
    let mut encoded_bytes = 0u64;
    for (page, info) in metadata.pages.iter().enumerate() {
        let bytes = fs::read(atlas.join(format!("{page}.faces")))?;
        let (faces, tail) = bytes.as_chunks::<68>();
        if !tail.is_empty() || faces.len() != info.faces {
            return Err("invalid budget drawing size".into());
        }
        let mut drawings = BTreeMap::<usize, Drawing>::new();
        for f in faces {
            let word = |off: usize| u32::from_le_bytes(f[off..off + 4].try_into().unwrap());
            let id = word(0) as usize;
            let triangle = word(4) as usize;
            let p = scene
                .placements
                .get(id)
                .ok_or("invalid drawing placement")?;
            let source = mesh(&store, &mut cache, scene.primitives[p.primitive].mesh)?;
            let tr = transform(p.transform)?;
            let mat = Mat4::from_cols_array_2d(&p.transform);
            let tri = source
                .indices
                .as_chunks::<3>()
                .0
                .get(triangle)
                .ok_or("invalid source triangle")?;
            let winding = if tr.mirrored() { [0, 2, 1] } else { [0, 1, 2] };
            let source = winding.map(|k| source.vertices[tri[k] as usize]);
            let draw = drawings.entry(id).or_default();
            for corner in 0..3 {
                let floats: [f32; 5] =
                    std::array::from_fn(|i| f32::from_bits(word(8 + 20 * corner + 4 * i)));
                let [a, b, c, u, v] = floats;
                if !floats.iter().all(|x| x.is_finite())
                    || [a, b, c].iter().any(|w| !(-1e-4..=1.0001).contains(w))
                    || !(0.0..=1.).contains(&u)
                    || !(0.0..=1.).contains(&v)
                    || (a + b + c - 1.).abs() > 1e-4
                {
                    return Err("invalid drawing coordinates".into());
                }
                draw.corner(vertex(source, [a, b, c], tr, mat), [u, v])?;
            }
        }
        payload_extent(info.size, drawings.len())?;
        let mut receivers = visibility::Receivers::new(info.size);
        let mut ids = Vec::new();
        let mut seams = Vec::new();
        for (source, drawing) in drawings {
            receivers.add(&drawing);
            seams::collect(&drawing, info.size, &mut seams);
            mapped.insert(source);
            let geometry = MeshBlob {
                vertices: drawing.vertices,
                indices: drawing.indices,
            };
            let mut primitive = scene.primitives[scene.placements[source].primitive].clone();
            primitive.mesh = object(dir, &geometry.encode()?)?;
            let coordinates = object(dir, &drawing.coordinates)?;
            if uv_objects
                .insert(primitive.mesh.hash, coordinates)
                .is_some_and(|old| old != coordinates)
            {
                return Err("inconsistent lightmap UVs for identical drawing meshes".into());
            }
            let id = u32::try_from(placements.len())?;
            placements.push(Placement {
                primitive: scene.primitives.len(),
                lightmap: Some(id),
                lod_world_bounds: None,
                transform: Mat4::IDENTITY.to_cols_array_2d(),
            });
            scene.primitives.push(primitive);
            ids.push(id);
        }
        let (record, bytes) = page_payload(
            read_irradiance(atlas, filtered.as_ref(), page, info.size)?,
            &receivers.trace(&visibility_world),
            info.size,
            ids,
            metadata.bc6h,
            metadata.rough_reflection_lightmaps.unwrap_or(true),
            &seams,
        )?;
        encoded_bytes += bytes.len() as u64;
        if metadata
            .max_surface_bytes
            .is_some_and(|cap| encoded_bytes > cap)
        {
            return Err(format!(
                "encoded surface pages exceed the configured byte budget at page {page}"
            )
            .into());
        }
        let blob = object(dir, &bytes)?;
        if page_hashes.insert(blob.hash) {
            pages.push(blob);
        }
        records.push(record);
    }
    placements.extend(
        scene
            .placements
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !mapped.contains(i))
            .map(|(_, mut p)| {
                p.lightmap = None;
                p
            }),
    );
    scene.placements = placements;
    let index = object(
        dir,
        &SurfaceLightmapIndex::new(1, records, diffuse.hash.to_bytes())?.to_bytes(),
    )?;
    scene.baked = Some(SceneBake {
        index,
        pages,
        diffuse,
        reflections,
        mesh_uvs: uv_objects,
    });
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_estimate_matches_a_uniform_visibility_page() {
        for (size, count) in [
            ([8, 16], 1),
            ([32, 8], 24),
            ([16, 64], 7),
            ([64, 16], 180),
            ([1, 1], 1),
        ] {
            for compact in [false, true] {
                let (_, payload) = page_payload(
                    vec![Vec3::ONE; size[0] * size[1]],
                    &vec![1; size[0] * size[1]],
                    size,
                    (0..count as u32).collect(),
                    compact,
                    false,
                    &[],
                )
                .unwrap();
                let (stored, raw) = page_bytes(size, count, compact).unwrap();
                assert_eq!(payload.len() as u64, stored);
                let [pitch, rows] = payload_extent(size, count).unwrap();
                assert_eq!(raw, (16 * pitch * rows) as u64);
            }
        }
    }
}
