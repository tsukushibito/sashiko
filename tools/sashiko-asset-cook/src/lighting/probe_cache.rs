use super::*;
use serde::de::DeserializeOwned;

// Hash the ordered inputs actually traced. UV chart seams can duplicate mesh
// vertices without changing any world-space triangle or material coordinate.
pub(super) fn transport_digest(triangles: &[Triangle]) -> Digest {
    let mut hash = Sha256::new();
    for t in triangles {
        hash.update((t.material as u64).to_le_bytes());
        for v in t
            .positions
            .iter()
            .flatten()
            .chain(t.uv.iter().flatten())
            .chain(t.uv1.iter().flatten())
        {
            hash.update(v.to_le_bytes());
        }
    }
    Digest::from_sha256(hash.finalize().into())
}

pub(super) struct Keys {
    pub irradiance: Digest,
    pub reflection: Digest,
}

impl Keys {
    pub fn new(
        scene: &ScenePackage,
        settings: &Settings,
        geometry: Digest,
        backend: BakeBackend,
        fallback: (Vec3, Vec3),
        primitive_count: usize,
    ) -> Result<Self, Error> {
        let s = &scene.settings;
        let materials: Vec<_> = scene.primitives[..primitive_count]
            .iter()
            .map(|p| (p.material, &p.images))
            .collect();
        let sky = scene
            .environment
            .as_ref()
            .map(|env| (&env.maps[1], env.yaw_radians, env.nits_per_unit));
        let shared = key(&(
            crate::cache::Cache::converter()?,
            geometry,
            materials,
            sky,
            s.sky_color,
            s.sun_direction,
            s.sun_color,
            s.sun_lux,
        ))?;
        let policy = &settings.reflection_probes;
        let authored = scene
            .baked
            .as_ref()
            .filter(|_| policy.is_none())
            .map(|b| &b.reflections);
        let views = authored.is_none().then_some(&s.views);
        Ok(Self {
            irradiance: key(&(
                shared,
                &settings.irradiance_probes,
                &settings.probe_primitives,
                format!("{backend:?}"),
            ))?,
            reflection: key(&(
                shared,
                policy,
                format!("{backend:?}"),
                authored,
                views,
                fallback.0.to_array(),
                fallback.1.to_array(),
            ))?,
        })
    }
}

fn key(value: &impl Serialize) -> Result<Digest, Error> {
    Ok(Digest::of(&serde_json::to_vec(value)?))
}

// Keep one verified record per stage beside the cook inputs. Its checksum
// binds the input key to the output, including spatial metadata in a catalog.
#[derive(Serialize, Deserialize)]
struct Record<T> {
    checksum: Digest,
    output: T,
}

pub(super) fn get_or_bake<T: Serialize + DeserializeOwned>(
    dir: &Path,
    stage: &str,
    input: Digest,
    valid: impl FnOnce(&T) -> bool,
    bake: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let start = Instant::now();
    let path = dir
        .join("lighting-inputs")
        .join("probe-cache")
        .join(format!("{stage}.json"));
    if let Some(bytes) = crate::store::read_if_present(&path)?
        && let Ok(record) = serde_json::from_slice::<Record<T>>(&bytes)
        && record.checksum == key(&(input, &record.output))?
        && valid(&record.output)
    {
        eprintln!(
            "{stage} probes: reused in {:.3}s",
            start.elapsed().as_secs_f64()
        );
        return Ok(record.output);
    }
    let output = bake()?;
    let record = Record {
        checksum: key(&(input, &output))?,
        output,
    };
    crate::store::publish(&path, &serde_json::to_vec(&record)?)?;
    eprintln!(
        "{stage} probes: baked in {:.3}s",
        start.elapsed().as_secs_f64()
    );
    Ok(record.output)
}
