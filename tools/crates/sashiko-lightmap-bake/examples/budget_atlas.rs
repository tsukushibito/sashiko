use sashiko_lightmap_bake::{
    Allocation, BakeOptions, Mesh, Result, SceneBaker, SurfaceSample, bake, sample_points,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, BufWriter, Write},
    time::Instant,
};
#[derive(Deserialize)]
struct InputMesh {
    triangles: Vec<[[f32; 3]; 3]>,
    diffuse: [f32; 3],
    emission: [f32; 3],
}
#[derive(Deserialize)]
struct Job {
    meshes: Vec<InputMesh>,
    sky: [f32; 3],
    samples: u32,
    budget: usize,
    #[serde(default)]
    patches: BTreeMap<String, Vec<[f32; 3]>>,
}
fn main() -> Result<()> {
    let start = Instant::now();
    let job: Job = serde_json::from_reader(BufReader::new(fs::File::open("job.json")?))?;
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
    let mut options = BakeOptions::new(job.budget, job.samples);
    for arg in std::env::args().skip(1) {
        options.allocation = match arg.as_str() {
            "--area" => Allocation::SurfaceArea,
            "--adaptive" => Allocation::Adaptive,
            _ => return Err(format!("unknown argument {arg}").into()),
        };
    }
    let result = if job.patches.is_empty() {
        bake(&meshes, job.sky, options)?
    } else {
        let mut baker = SceneBaker::diffuse(&meshes, job.sky, job.samples)?;
        let result = baker.bake(&meshes, options)?;
        baker.finish()?;
        result
    };
    let save = Instant::now();
    let mut file = BufWriter::new(fs::File::create("indirect.rgba16f")?);
    for pixel in &result.rgba16f {
        for v in pixel {
            file.write_all(&v.to_le_bytes())?;
        }
    }
    file.flush()?;
    if let Some(direct) = &result.static_direct {
        let mut file = BufWriter::new(fs::File::create("direct.rgb32f")?);
        for component in direct.iter().flatten() {
            file.write_all(&component.to_le_bytes())?;
        }
        file.flush()?;
    }
    let vertices: Vec<_> = result
        .vertices
        .iter()
        .map(|v| json!([v.position, v.uv]))
        .collect();
    let faces: Vec<_> = result
        .faces
        .iter()
        .map(|f| json!([f.mesh, f.source_triangle, f.indices, f.barycentric]))
        .collect();
    fs::write(
        "drawing.json",
        serde_json::to_vec(&json!({"vertices":vertices,"faces":faces}))?,
    )?;
    let meta = json!({"page":result.size,"resident_bytes":result.rgba16f.len()*8,"gpu":result.device,"driver":result.driver,
                    "vertices":vertices.len(),"triangles":faces.len(),"drawing_bytes":vertices.len()*20+faces.len()*12,
                    "gpu_workspace_bytes":result.gpu_workspace_bytes,"probe_seconds":result.measure_time.as_secs_f64(),"layout_seconds":result.layout_time.as_secs_f64(),
                    "final_seconds":result.final_time.as_secs_f64(),"write_seconds":save.elapsed().as_secs_f64(),
                    "total_seconds":start.elapsed().as_secs_f64(),"development_validation":cfg!(feature="development-validation")});
    fs::write("measurement.json", serde_json::to_vec_pretty(&meta)?)?;
    Ok(())
}
