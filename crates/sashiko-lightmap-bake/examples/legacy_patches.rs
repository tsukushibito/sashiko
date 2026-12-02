//! Sample a triangulated Cycles fixture through the existing CPU surface baker.
use sashiko_lighting_bake::{
    BakeBackend, BakeScene, Lighting, Material, SurfaceSample, Triangle, Vec3,
};
use serde::Deserialize;
use std::{collections::BTreeMap, error::Error, io};

#[derive(Deserialize)]
struct Mesh {
    diffuse: Vec3,
    emission: Vec3,
    triangles: Vec<[Vec3; 3]>,
}

#[derive(Deserialize)]
struct Fixture {
    meshes: Vec<Mesh>,
    sky: Vec3,
    patches: BTreeMap<String, Vec<Vec3>>,
}

fn measure(
    fixture: &Fixture,
    rays: u32,
    black: bool,
) -> Result<BTreeMap<String, Vec3>, Box<dyn Error>> {
    let mut triangles = Vec::new();
    let mut materials = Vec::new();
    for mesh in &fixture.meshes {
        let material = materials.len();
        materials.push(Material {
            diffuse: if black { [0.; 3] } else { mesh.diffuse },
            emissive_nits: mesh.emission,
            ..Material::default()
        });
        triangles.extend(mesh.triangles.iter().map(|&positions| Triangle {
            positions,
            uv: [[0.; 2]; 3],
            material,
        }));
    }
    let scene = BakeScene::new(triangles, materials, vec![])?;
    let mut bake =
        scene.prepare_surface_bake(Lighting::uniform_sky(fixture.sky), BakeBackend::Cpu, rays)?;
    let mut patches = BTreeMap::new();
    for (name, positions) in &fixture.patches {
        let points: Vec<_> = positions
            .iter()
            .map(|&position| SurfaceSample {
                position,
                normal: [0., 1., 0.],
            })
            .collect();
        if points.is_empty() {
            return Err("empty floor patch".into());
        }
        let values = bake.sample_points(&points)?;
        let divisor = std::f64::consts::PI * values.len() as f64;
        let mean = std::array::from_fn(|i| {
            (values.iter().map(|v| f64::from(v[0][i])).sum::<f64>() / divisor) as f32
        });
        patches.insert(name.clone(), mean);
    }
    bake.finish()?;
    Ok(patches)
}

fn main() -> Result<(), Box<dyn Error>> {
    let rays = std::env::args()
        .nth(1)
        .ok_or("expected rays per receiver")?
        .parse()?;
    let fixtures: BTreeMap<String, Fixture> = serde_json::from_reader(io::stdin().lock())?;
    let mut output = BTreeMap::new();
    for (name, fixture) in fixtures {
        let total = measure(&fixture, rays, false)?;
        let direct = measure(&fixture, rays, true)?;
        let mut patches = BTreeMap::new();
        for (patch, sum) in total {
            let direct = direct[&patch];
            let indirect: Vec3 = std::array::from_fn(|i| sum[i] - direct[i]);
            patches.insert(
                patch,
                serde_json::json!({ "total": sum, "direct": direct, "indirect": indirect }),
            );
        }
        output.insert(name, patches);
    }
    serde_json::to_writer(io::stdout().lock(), &output)?;
    Ok(())
}
