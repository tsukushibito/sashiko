//! One directory per run. Only a successfully flushed frame is indexed.
use crate::{Frame, Info, Part, Plane, Result, Run, frame::pixels};
use sashiko_inspector_core::report::Manifest;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

pub fn digest(reader: impl Read) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut reader.take(u64::MAX), &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path)?;
    if file.metadata()?.len() > 64 * 1024 * 1024 {
        return Err("unexpectedly large QA index".into());
    }
    Ok(serde_json::from_reader(BufReader::new(file))?)
}
pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut out = BufWriter::new(File::create_new(path)?);
    serde_json::to_writer(&mut out, value)?;
    out.flush()?;
    Ok(())
}
pub fn run_spec(path: &Path) -> Result<Run> {
    let spec: Run = read_json(&path.join("run.json"))?;
    spec.scenario.validate()?;
    Ok(spec)
}

#[derive(Serialize)]
struct Index<'a> {
    version: u32,
    info: &'a Info,
    parts: &'a [Part],
    sha256: String,
}

#[derive(Deserialize)]
struct OwnedIndex {
    version: u32,
    info: Info,
    parts: Vec<Part>,
    sha256: String,
}

fn stem(frame: u32) -> String {
    format!("frames/{frame:06}")
}

pub(crate) struct Stored {
    pub number: u32,
    pub bytes: u64,
}

impl Frame {
    pub(crate) fn persist(&self, root: &Path, left: u64) -> Result<Option<Stored>> {
        let size = self.data.iter().map(|d| d.len() as u64).sum::<u64>();
        if size > left {
            return Ok(None);
        }
        let mut png = Vec::new();
        self.picture("color", None, None)?.png(&mut png)?;
        let mut hash = Sha256::new();
        for bytes in &self.data {
            hash.update(bytes);
        }
        let metadata = serde_json::to_vec(&Index {
            version: 1,
            info: &self.info,
            parts: &self.parts,
            sha256: format!("{:x}", hash.finalize()),
        })?;
        let total = size + png.len() as u64 + metadata.len() as u64;
        if total > left {
            return Ok(None);
        }
        let stem = stem(self.info.frame);
        let mut raw = File::create_new(root.join(format!("{stem}.bin")))?;
        for bytes in &self.data {
            raw.write_all(bytes)?;
        }
        raw.flush()?;
        for (ext, data) in [("png", png), ("json", metadata)] {
            let mut out = File::create_new(root.join(format!("{stem}.{ext}")))?;
            out.write_all(&data)?;
            out.flush()?;
        }
        Ok(Some(Stored {
            number: self.info.frame,
            bytes: total,
        }))
    }

    /// Do not interpret the raw file unless all dimensions and its digest match.
    pub fn load(root: &Path, number: u32) -> Result<Self> {
        let stem = stem(number);
        let index: OwnedIndex = read_json(&root.join(format!("{stem}.json")))?;
        if index.version != 1 || number != index.info.frame {
            return Err("unexpected frame header".into());
        }
        let mut f = Self {
            info: index.info,
            parts: index.parts,
            data: Default::default(),
        };
        f.check_table()?;
        let mut raw = File::open(root.join(format!("{stem}.bin")))?;
        let mut lengths = [0; Plane::ALL.len()];
        let mut total = 0u64;
        for p in Plane::ALL {
            if let Some(extent) = p.extent(&f.info) {
                let n = pixels(extent)? * p.bytes();
                lengths[p as usize] = n;
                total += n as u64;
            }
        }
        if total > 1024 * 1024 * 1024 || raw.metadata()?.len() != total {
            return Err("wrong or excessive frame size".into());
        }
        let mut hash = Sha256::new();
        for (bytes, n) in f.data.iter_mut().zip(lengths) {
            bytes.try_reserve_exact(n)?;
            bytes.resize(n, 0);
            raw.read_exact(bytes)?;
            hash.update(bytes);
        }
        if format!("{:x}", hash.finalize()) != index.sha256 {
            return Err("damaged frame data".into());
        }
        Ok(f)
    }
}

pub(crate) fn add_files(manifest: &mut Manifest, n: u32) {
    let stem = stem(n);
    for (key, ext) in [("frame", "png"), ("raw", "bin"), ("metadata", "json")] {
        manifest
            .files
            .insert(format!("{key}_{n:06}"), format!("{stem}.{ext}"));
    }
}
