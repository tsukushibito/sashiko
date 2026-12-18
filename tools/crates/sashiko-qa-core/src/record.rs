use crate::{
    Analyzer, Frame, Issue, Result, Run, Sample, Verdict,
    archive::{self, Stored},
};
use sashiko_inspector_core::report::{FrameStamp, Gap, Manifest, Outcome};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Summary {
    pub verdict: Verdict,
    pub checked: u32,
    pub pairs: u32,
    pub failures: u64,
    pub reviews: u64,
    pub saved: Vec<u32>,
    pub evidence_bytes: u64,
    pub missing: Vec<u32>,
    pub notes: Vec<String>,
}

impl Summary {
    /// Offline consumers must see the writer's final publication. The files
    /// also exist while the writer is buffering rows and during shutdown.
    pub fn load(root: &Path) -> Result<Self> {
        let manifest = Manifest::read(root)?;
        if manifest.job != "visual-qa" {
            return Err("expected a visual-qa recording".into());
        }
        match manifest.outcome {
            Outcome::Recording => return Err(
                "recording not finalized: wait for run or close, use status --session ID for live progress, or check host.log after interruption".into()
            ),
            Outcome::Failed { reason } => return Err(format!("QA writer failed: {reason}").into()),
            Outcome::Complete | Outcome::Partial { .. } => (),
        }
        let summary: Self = archive::read_json(&root.join("summary.json"))?;
        if summary.checked > crate::MAX_TICKS
            || !manifest.frames.iter().map(|f| f.frame).eq(summary
                .saved
                .iter()
                .copied()
                .map(u64::from))
            || summary
                .saved
                .iter()
                .chain(&summary.missing)
                .any(|&n| n == 0 || n > summary.checked)
        {
            return Err("inconsistent QA frame index".into());
        }
        Ok(summary)
    }
}

struct Pending {
    frame: Arc<Frame>,
    elapsed: u64,
    manual: bool,
}

struct Written {
    stored: Vec<(Stored, FrameStamp)>,
    missed: Vec<u32>,
}

// Merge overlapping requested ranges once. Unscheduled event context
// may use the remaining budget after reserving the requested grids.
fn scheduled(intervals: &[[u32; 2]]) -> Vec<bool> {
    let mut diff = vec![0i32; crate::MAX_TICKS as usize + 2];
    for &[first, last] in intervals {
        diff[first as usize] += 1;
        diff[last as usize + 1] -= 1;
    }
    let mut active = 0;
    diff.into_iter()
        .map(|delta| {
            active += delta;
            active > 0
        })
        .collect()
}

fn estimate(frame: &Frame) -> u64 {
    // Assume full history, uncompressed RGB, and similar placement
    // metadata. The exact remaining-byte check always applies at persist.
    let [w, h] = frame.info.display;
    let [x, y] = frame.info.history;
    let extra = if frame.info.has_previous {
        0
    } else {
        12 * u64::from(x * y)
    };
    let parts = frame
        .parts
        .iter()
        .map(|p| 160 + (p.source.len() + p.object.len() + p.part.len()) as u64)
        .sum::<u64>();
    frame.data.iter().map(|d| d.len() as u64).sum::<u64>()
        + extra
        + 4 * u64::from(w * h)
        + parts
        + 4096
}

fn writer(
    root: PathBuf,
    mut remaining: u64,
    requested: Vec<bool>,
    rx: mpsc::Receiver<Pending>,
) -> Result<Written> {
    let mut future = requested.iter().filter(|&&b| b).count() as u64;
    let mut results = Written {
        stored: vec![],
        missed: vec![],
    };
    for Pending {
        frame,
        elapsed,
        manual,
    } in rx
    {
        let n = frame.info.frame;
        let explicit = requested[n as usize];
        if explicit {
            future -= 1;
        }
        let available = if explicit || manual || future == 0 {
            remaining
        } else {
            remaining.saturating_sub(estimate(&frame) * future)
        };
        if let Some(saved) = frame.persist(&root, available)? {
            remaining -= saved.bytes;
            results.stored.push((
                saved,
                FrameStamp {
                    frame: n.into(),
                    tick: frame.info.tick.into(),
                    elapsed_ns: elapsed,
                    interpolation: None,
                    view: "main".into(),
                    extent: frame.info.display,
                    stage: "final_srgb_ui".into(),
                    layers: None,
                },
            ));
        } else {
            results.missed.push(n);
        }
    }
    Ok(results)
}

/// The ring keeps only the context *before* the next event. Backpressure
/// stalls this offline host between ticks, never the shipping draw path.
pub struct Recorder {
    pub(crate) root: PathBuf,
    pub(crate) run: Run,
    index: Manifest,
    summary: Summary,
    samples: BufWriter<File>,
    issues: BufWriter<File>,
    operations: BufWriter<File>,
    analyzer: Analyzer,
    frames: VecDeque<Pending>,
    pub(crate) spare: Option<Frame>,
    save_until: u32,
    manual_until: u32,
    requested: Vec<bool>,
    queued: Vec<bool>,
    send: SyncSender<Pending>,
    worker: JoinHandle<Result<Written>>,
    start: Instant,
}

fn line(out: &mut BufWriter<File>, obj: &impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *out, obj)?;
    out.write_all(b"\n")?;
    Ok(())
}

impl Recorder {
    pub fn new(root: &Path, run: Run) -> Result<Self> {
        run.scenario.validate()?;
        fs::create_dir(root.join("frames"))?;
        let files = [
            "run.json",
            "samples.ndjson",
            "issues.ndjson",
            "operations.ndjson",
        ]
        .map(|n| (n.split('.').next().unwrap().into(), n.into()));
        let mut index = Manifest {
            version: Manifest::VERSION,
            session: run.session.clone(),
            world: run.scenario.game.clone(),
            job: "visual-qa".into(),
            build: run.build.clone(),
            assets: BTreeMap::from([
                ("game".into(), run.assets_sha256.clone()),
                ("shaders".into(), run.shaders_sha256.clone()),
            ]),
            settings: json!({"api":run.api,"quality_version":1,"route":run.scenario.route,"machine":run.machine}),
            requested_tick: 0,
            frames: vec![],
            gaps: vec![],
            files: BTreeMap::from(files),
            outcome: Outcome::Recording,
        };
        for file in ["groups", "device"] {
            let path = format!("{file}.json");
            if root.join(&path).is_file() {
                index.files.insert(file.into(), path);
            }
        }
        let samples = BufWriter::new(File::create_new(root.join("samples.ndjson"))?);
        let issues = BufWriter::new(File::create_new(root.join("issues.ndjson"))?);
        let operations = BufWriter::new(File::create_new(root.join("operations.ndjson"))?);
        index.publish(root)?;
        let (send, rx) = mpsc::sync_channel(1);
        let path = root.to_owned();
        let limit = u64::from(run.scenario.limit_mib) * 1024 * 1024;
        let requested = scheduled(&run.scenario.save);
        let schedule = requested.clone();
        let worker = thread::Builder::new()
            .name("qa evidence".into())
            .spawn(move || writer(path, limit, schedule, rx))?;
        Ok(Self {
            root: root.to_owned(),
            run,
            index,
            summary: Summary::default(),
            samples,
            issues,
            operations,
            analyzer: Analyzer::default(),
            frames: VecDeque::new(),
            spare: None,
            save_until: 0,
            manual_until: 0,
            requested,
            queued: vec![false],
            send,
            worker,
            start: Instant::now(),
        })
    }

    /// Every accepted control is stamped at the last completed tick. Input
    /// and camera effects take place at the *next* tick in replay.json.
    pub(crate) fn log(&mut self, request: &serde_json::Value) -> Result<()> {
        let entry = json!({"after":self.summary.checked,"request":request});
        line(&mut self.operations, &entry)?;
        self.operations.flush()?;
        Ok(())
    }

    pub fn current(&self) -> Option<&Frame> {
        self.frames.back().map(|f| f.frame.as_ref())
    }

    pub(crate) fn has_groups(&self) -> bool {
        self.index.files.contains_key("groups")
    }
    pub fn summary(&self) -> &Summary {
        &self.summary
    }

    fn queue_from(&mut self, first: u32) -> Result<()> {
        for pending in &self.frames {
            let n = pending.frame.info.frame;
            if n >= first && !self.queued[n as usize] {
                self.send
                    .send(Pending {
                        frame: pending.frame.clone(),
                        elapsed: pending.elapsed,
                        manual: pending.manual
                            || n == self.summary.checked && n <= self.manual_until,
                    })
                    .map_err(|_| "QA evidence writer stopped")?;
                self.queued[n as usize] = true;
            }
        }
        Ok(())
    }

    pub fn keep(&mut self, through: u32) -> Result<()> {
        let start = self.summary.checked.max(1);
        if through < start || through > crate::MAX_TICKS {
            return Err("invalid capture interval".into());
        }
        self.requested[start as usize..=through as usize].fill(true);
        self.manual_until = self.manual_until.max(through);
        self.queue_from(self.summary.checked)
    }

    pub fn push(&mut self, frame: Frame, track: Option<&str>) -> Result<Sample> {
        let n = frame.info.frame;
        if n != self.summary.checked + 1 {
            return Err("nonconsecutive frame".into());
        }
        let elapsed = self.start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
        let last = self.frames.back().map(|p| p.frame.as_ref());
        let sample = self
            .analyzer
            .scan(&frame, last, &self.run.scenario.checks, track);
        line(&mut self.samples, &sample)?;
        for issue in &sample.issues {
            line(&mut self.issues, issue)?;
            match issue.verdict {
                Verdict::Review => self.summary.reviews += 1,
                Verdict::Fail => self.summary.failures += 1,
                _ => (),
            }
        }
        self.summary.verdict = self.summary.verdict.max(sample.verdict);
        self.summary.checked = n;
        self.queued.push(false);
        self.summary.pairs += u32::from(sample.metrics.surface_pairs > 0);
        let s = &self.run.scenario;
        self.frames.push_back(Pending {
            frame: Arc::new(frame),
            elapsed,
            manual: n <= self.manual_until,
        });
        let triggered = s.save_events && !sample.issues.is_empty();
        if triggered {
            self.save_until = self.save_until.max(n.saturating_add(s.around));
        }
        let first = if triggered {
            n.saturating_sub(s.around)
        } else {
            n
        };
        let keep = n <= self.save_until.max(self.manual_until) || self.requested[n as usize];
        let len = s.around.max(1) as usize;
        if keep {
            self.queue_from(first)?;
        }
        while self.frames.len() > len {
            let old = self.frames.pop_front().unwrap();
            if let Ok(frame) = Arc::try_unwrap(old.frame) {
                self.spare = Some(frame);
            }
        }
        Ok(sample)
    }

    pub fn finish(mut self, interrupted: Option<String>) -> Result<Summary> {
        self.frames.clear();
        drop(self.send);
        let result = self.worker.join().map_err(|_| "QA writer panicked")?;
        self.samples.flush()?;
        self.issues.flush()?;
        self.operations.flush()?;
        match result {
            Ok(mut written) => {
                written.stored.sort_unstable_by_key(|(s, _)| s.number);
                for (item, stamp) in written.stored {
                    archive::add_files(&mut self.index, item.number);
                    self.index.frames.push(stamp);
                    self.summary.evidence_bytes += item.bytes;
                    self.summary.saved.push(item.number);
                }
                self.summary.missing = written.missed;
            }
            Err(e) => {
                self.index.outcome = Outcome::Failed {
                    reason: e.to_string(),
                };
                self.index.publish(&self.root)?;
                return Err(e);
            }
        }
        for &n in &self.summary.missing {
            self.index.gaps.push(Gap {
                first: n.into(),
                last: n.into(),
                unit: "frame".into(),
                reason: "evidence_budget".into(),
            });
        }
        if !self.summary.missing.is_empty() {
            self.summary.notes.push("evidence_budget".into());
        }
        if let Some(reason) = interrupted {
            self.summary.notes.push(reason);
        }
        if self.summary.checked == 0 {
            self.summary.notes.push("no_frames".into());
        }
        if self.summary.pairs == 0 && self.run.scenario.checks.contains(&crate::Check::Stability) {
            self.summary
                .notes
                .push("no_corresponding_surface_pairs".into());
        }
        self.index.outcome = if self.summary.notes.is_empty() {
            Outcome::Complete
        } else {
            self.summary.verdict = self.summary.verdict.max(Verdict::Unverified);
            Outcome::Partial {
                reason: self.summary.notes.join(", "),
            }
        };
        // A live session may be shorter or longer than its initial plan.
        // Persist the actual timeline, including interactive capture ranges.
        let s = &mut self.run.scenario;
        let end = self.summary.checked;
        if end > 0 {
            s.warmup = s.warmup.min(end - 1);
            s.frames = end - s.warmup;
            s.actions.retain(|a| a.tick() <= end);
            s.save.clear();
            for n in 1..=end {
                if self.requested[n as usize] {
                    if let Some([_, last]) = s.save.last_mut()
                        && *last + 1 == n
                    {
                        *last = n;
                    } else {
                        s.save.push([n, n]);
                    }
                }
            }
        }
        archive::write_json(&self.root.join("replay.json"), s)?;
        archive::write_json(&self.root.join("summary.json"), &self.summary)?;
        self.index
            .files
            .insert("summary".into(), "summary.json".into());
        self.index
            .files
            .insert("replay".into(), "replay.json".into());
        self.index.publish(&self.root)?;
        Ok(self.summary)
    }
}

pub fn issues(root: &Path) -> Result<impl Iterator<Item = Result<Issue>>> {
    records(root.join("issues.ndjson"))
}

/// All checked frames in tick order, including unsaved frames.
pub fn samples(root: &Path) -> Result<impl Iterator<Item = Result<Sample>>> {
    records(root.join("samples.ndjson"))
}

fn records<T: serde::de::DeserializeOwned>(
    path: PathBuf,
) -> Result<impl Iterator<Item = Result<T>>> {
    use std::io::BufRead;
    let file = File::open(path)?;
    Ok(std::io::BufReader::new(file)
        .lines()
        .map(|l| Ok(serde_json::from_str(&l?)?)))
}
