//! Benchmark adapter. Writes linear RGB32F pages, row zero at V=0.
use sashiko_lightmap_bake::{Mesh, Result, SurfaceSample, bake_uniform, sample_points};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

#[derive(Deserialize)]
struct Source {
    triangles: Vec<[[f32; 3]; 3]>,
    diffuse: [f32; 3],
    emission: [f32; 3],
}
#[derive(Deserialize)]
struct Job {
    meshes: Vec<Source>,
    sky: [f32; 3],
    samples: u32,
    density: u32,
    patches: BTreeMap<String, Vec<[f32; 3]>>,
}

fn write_page(path: &Path, values: &[[f32; 3]]) -> Result<()> {
    let mut file = BufWriter::new(fs::File::create(path)?);
    for rgb in values {
        for v in rgb {
            file.write_all(&v.to_le_bytes())?;
        }
    }
    file.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let start = Instant::now();
    let job: Job = serde_json::from_reader(fs::File::open("job.json")?)?;
    let meshes: Vec<_> = job
        .meshes
        .into_iter()
        .map(|m| Mesh {
            triangles: m.triangles,
            diffuse: m.diffuse,
            emission: m.emission,
        })
        .collect();
    if std::env::args().nth(1).as_deref() == Some("--patches") {
        let points: Vec<_> = job
            .patches
            .values()
            .flatten()
            .map(|&position| SurfaceSample {
                position,
                normal: [0., 1., 0.],
            })
            .collect();
        let values = sample_points(&meshes, job.sky, job.samples, &points)?;
        let mut patches = BTreeMap::new();
        let mut first = 0;
        for (name, positions) in job.patches {
            let count = positions.len();
            if count == 0 {
                return Err("empty reference patch".into());
            }
            let mean = |signal: usize| -> [f64; 3] {
                std::array::from_fn(|i| {
                    values[first..first + count]
                        .iter()
                        .map(|v| f64::from(v[signal][i]))
                        .sum::<f64>()
                        / count as f64
                })
            };
            patches.insert(name, json!({"direct":mean(0), "indirect":mean(1)}));
            first += count;
        }
        fs::write("patches.json", serde_json::to_vec_pretty(&patches)?)?;
        return Ok(());
    }
    let result = bake_uniform(&meshes, job.sky, job.samples, job.density)?;
    let baked = start.elapsed().as_secs_f64();
    let mut floor = None;
    let mut mapping = vec![];
    for c in &result.layout.charts {
        mapping.push(json!({"mesh":c.mesh,"first_triangle":c.first_triangle,"uv":c.uv}));
        let triangles = &meshes[c.mesh].triangles[c.first_triangle..c.first_triangle + c.uv.len()];
        if triangles.iter().flatten().all(|p| p[1].abs() < 1e-6) {
            if floor.is_some() {
                return Err("ambiguous M0 floor chart".into());
            }
            let [w, h] = result.layout.size.map(|v| v as f32);
            let [x, y] = c.origin.map(|v| v as f32);
            let [cw, ch] = c.size.map(|v| v as f32);
            let rect = [x / w, y / h, cw / w, ch / h];
            // Confirm the benchmark's world-to-floor parameterization using
            // the emitted vertex UVs before evaluating a single patch.
            for (vertices, uvs) in triangles.iter().zip(&c.uv) {
                for (p, uv) in vertices.iter().zip(uvs) {
                    let u = rect[0] + (1. + p[0]) * 0.5 * rect[2];
                    let v = rect[1] + (1. - p[2]) * 0.5 * rect[3];
                    if (uv[0] - u).abs().max((uv[1] - v).abs()) > 1e-6 {
                        return Err("unexpected floor UV mapping".into());
                    }
                }
            }
            floor = Some(rect);
        }
    }
    write_page(Path::new("direct.rgb32f"), &result.direct)?;
    write_page(Path::new("indirect.rgb32f"), &result.indirect)?;
    fs::write("mapping.json", serde_json::to_vec(&mapping)?)?;
    let metadata = json!({"uv":floor.ok_or("missing floor")?, "pages":[result.layout.size],
        "floor_layer":0,"top_origin":false,"gpu":result.device.split_once(' ').ok_or("unexpected device format")?.1,
        "driver":result.driver, "development_validation":cfg!(feature="development-validation"),
        "bake_seconds":baked,"prepare_and_bake_seconds":start.elapsed().as_secs_f64()});
    fs::write("measurement.json", serde_json::to_vec_pretty(&metadata)?)?;
    Ok(())
}
