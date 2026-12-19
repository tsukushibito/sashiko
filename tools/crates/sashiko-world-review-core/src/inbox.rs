use crate::{
    Digest, Frame, Note, Operation, Project, Result, Target, Viewpoint, invalid, required,
    storage::{self, Files, Stage, changed, lock, sources},
};
use sashiko_asset::world::{Grid, Placement};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    #[default]
    Waiting,
    Pending,
    Accepted,
    Rejected,
    Rework,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal<O = Operation> {
    pub summary: String,
    pub operations: Vec<O>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instruction {
    #[serde(flatten)]
    pub note: Note,
    pub target: Target,
    pub image: String,
    pub proposal: Option<Proposal>,
    pub decision: Decision,
    pub feedback: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrameRef {
    pub hashes: Files,
    pub viewpoint: Viewpoint,
    pub backend: String,
    pub image: String,
    pub metadata: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Version {
    pub revision: Digest,
    pub instructions: Vec<String>,
    pub changed: Vec<String>,
    pub files: Files,
    pub samples: usize,
    pub placements: Vec<Placement>,
    pub positions: Vec<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impact: Option<crate::Impact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earthworks: Option<crate::survey::Earthworks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<Digest>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Data {
    pub format: u32,
    pub id: String,
    pub title: String,
    pub project: String,
    pub worktree: PathBuf,
    pub source: PathBuf,
    pub assets: PathBuf,
    pub revision: u64,
    pub base: Digest,
    pub original: Files,
    pub snapshot: Files,
    pub frames: BTreeMap<String, FrameRef>,
    pub instructions: BTreeMap<String, Instruction>,
    pub candidate: Option<Version>,
    pub preview: Option<Version>,
    pub published: Option<Version>,
}

#[derive(Clone)]
pub struct Review {
    pub project: Project,
    pub folder: PathBuf,
    pub data: Data,
    #[cfg(feature = "studio")]
    last_write: Option<std::time::SystemTime>,
}

fn valid_id(s: &str, prefix: char) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
}
fn id(keys: &BTreeMap<String, impl Sized>, prefix: char) -> String {
    let mut n = keys.len() + 1;
    loop {
        let name = format!("{prefix}{n:03}");
        if !keys.contains_key(&name) {
            return name;
        }
        n += 1;
    }
}

impl Data {
    pub(crate) fn token(&self) -> Result<Digest> {
        let mut data = self.clone();
        data.preview
            .as_mut()
            .ok_or_else(|| invalid("no preview"))?
            .token = None;
        Ok(Digest::of(&serde_json::to_vec(&data)?))
    }
    pub fn original_world(&self) -> PathBuf {
        self.assets.join("world")
    }
    fn proposal(&self, key: &str) -> Result<&Proposal> {
        self.instructions
            .get(key)
            .and_then(|i| i.proposal.as_ref())
            .ok_or_else(|| invalid(format!("missing proposal {key}")))
    }
    /// Stable topological order. A second edit to the same address must
    /// explicitly depend on the first, directly or through a predecessor.
    pub(crate) fn ordered(&self, grid: &Grid, pending: bool) -> Result<Vec<String>> {
        let todo: BTreeSet<_> = self
            .instructions
            .iter()
            .filter_map(|(k, i)| {
                (i.decision == Decision::Accepted || pending && i.decision == Decision::Pending)
                    .then_some(k.as_str())
            })
            .collect();
        ordered(
            todo,
            |key| self.proposal(key),
            |op| op.writes(grid).map_err(invalid),
        )
    }
}

/// Both inboxes reject ambiguous writes and incomplete partial selections.
pub(crate) fn ordered<'a, O: 'a, K: Ord + std::fmt::Debug + Copy>(
    mut todo: BTreeSet<&'a str>,
    find: impl Fn(&str) -> Result<&'a Proposal<O>>,
    mut writes: impl FnMut(&'a O) -> Result<Vec<K>>,
) -> Result<Vec<String>> {
    let mut ordered = Vec::new();
    let mut owners = BTreeMap::new();
    let mut ancestors: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    while !todo.is_empty() {
        let mut next = None;
        for &key in &todo {
            let proposal = find(key)?;
            let mut deps = BTreeSet::new();
            let mut ready = true;
            for dep in &proposal.requires {
                if let Some(earlier) = ancestors.get(dep.as_str()) {
                    deps.insert(dep.as_str());
                    deps.extend(earlier);
                } else if todo.contains(dep.as_str()) {
                    ready = false;
                } else {
                    return Err(invalid(format!(
                        "{key} requires {dep}: {}",
                        proposal.reason
                    )));
                }
            }
            if !ready {
                continue;
            }
            for op in &proposal.operations {
                for address in writes(op)? {
                    if let Some(earlier) = owners.insert(address, key)
                        && key != earlier
                        && !deps.contains(earlier)
                    {
                        return Err(invalid(format!(
                            "{key} and {earlier} both edit {address:?}. Specify a dependency."
                        )));
                    }
                }
            }
            ancestors.insert(key, deps);
            next = Some(key);
            break;
        }
        let key = next.ok_or_else(|| invalid("circular proposal dependency"))?;
        todo.remove(key);
        ordered.push(key.to_owned());
    }
    Ok(ordered)
}

impl Review {
    pub fn path(&self) -> PathBuf {
        self.folder.join("review.json")
    }
    pub fn version(&self, revision: Digest) -> PathBuf {
        if revision == self.data.base {
            self.folder.join("base")
        } else {
            self.folder.join("versions").join(revision.to_string())
        }
    }
    pub fn inbox(assets: &Path) -> Result<PathBuf> {
        Ok(assets
            .canonicalize()?
            .parent()
            .ok_or_else(|| invalid("missing asset parent"))?
            .join("reviews-v2"))
    }
    pub fn create(project: &Project, assets: &Path, inbox: &Path, title: &str) -> Result<Self> {
        let title = required(title)?;
        let assets = assets.canonicalize()?;
        let source = project.source();
        let _source = project.source_lock()?;
        let _world = lock(&assets.join("world/.publish.lock"))?;
        if project.transaction().exists() {
            return Err(invalid("finish the interrupted publication first"));
        }
        // Reject nesting even if the last path components do not exist yet.
        let ancestor = inbox
            .ancestors()
            .find(|a| a.is_dir())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        let source_absolute = source.canonicalize()?;
        if ancestor.starts_with(&source_absolute) || ancestor.starts_with(&assets) {
            return Err(invalid("keep inbox outside world and assets"));
        }
        fs::create_dir_all(inbox)?;
        let inbox = inbox.canonicalize()?;
        if inbox.starts_with(source_absolute) || inbox.starts_with(&assets) {
            return Err(invalid("invalid review location"));
        }
        let id = storage::unique();
        let folder = inbox.join(&id);
        let original = sources(&source)?;
        let stage = Stage::new(&inbox)?;
        let temp = stage.path().join("case");
        fs::create_dir(&temp)?;
        fs::create_dir(temp.join("comparisons"))?;
        let base = project.compile(&source, &temp.join("base"), &[])?.revision;
        let snapshot = sources(&temp.join("base/source"))?;
        if project.verify(&assets.join("world"))? != base || sources(&source)? != original {
            return Err(invalid(
                "制作原本と起動版が一致しません。素材フォルダーを確認してください。",
            ));
        }
        let data = Data {
            format: 2,
            id,
            title,
            project: project.grid.world.clone(),
            worktree: project.root.clone(),
            source,
            assets,
            revision: 1,
            base,
            original,
            snapshot,
            frames: BTreeMap::new(),
            instructions: BTreeMap::new(),
            candidate: None,
            preview: None,
            published: None,
        };
        storage::write(&temp.join("review.json"), &data)?;
        fs::rename(temp, &folder)?;
        Ok(Self {
            project: project.clone(),
            folder,
            data,
            #[cfg(feature = "studio")]
            last_write: None,
        })
    }

    pub fn open(project: &Project, path: &Path) -> Result<Self> {
        let path = path.canonicalize()?;
        let data: Data = storage::read(&path)?;
        let folder = path
            .parent()
            .ok_or_else(|| invalid("missing case folder"))?
            .to_owned();
        if path.file_name().is_none_or(|s| s != "review.json")
            || data.format != 2
            || data.project != project.grid.world
            || folder.file_name().is_none_or(|s| s != data.id.as_str())
        {
            return Err(invalid("different project or review format"));
        }
        if project.root != data.worktree || project.source() != data.source {
            return Err(invalid("review belongs to another worktree"));
        }
        for (key, f) in &data.frames {
            if !valid_id(key, 'F')
                || f.image != format!("frames/{key}/color.png")
                || f.metadata != format!("frames/{key}/frame.json")
            {
                return Err(invalid("invalid frame reference"));
            }
        }
        if data
            .instructions
            .iter()
            .any(|(k, i)| !valid_id(k, 'I') || !data.frames.contains_key(&i.note.frame))
        {
            return Err(invalid("invalid instruction reference"));
        }
        Ok(Self {
            project: project.clone(),
            folder,
            data,
            #[cfg(feature = "studio")]
            last_write: None,
        })
    }
    /// Called under the case lock, after the atomic rename and local staging.
    /// A writer arriving after unlock must never be mistaken for our own change.
    /// Consume the directory timestamp observed after our most recent write.
    #[cfg(feature = "studio")]
    pub fn take_last_write(&mut self) -> Option<std::time::SystemTime> {
        self.last_write.take()
    }

    pub(crate) fn committed(&mut self, fresh: Self) {
        *self = fresh;
        #[cfg(feature = "studio")]
        {
            // A failed observation must not turn a successful write into an error.
            self.last_write = self.folder.metadata().and_then(|m| m.modified()).ok();
        }
    }
    pub fn reload(&self) -> Result<Self> {
        Self::open(&self.project, &self.path())
    }
    pub fn check(&self, expected: u64) -> Result<()> {
        let d = &self.data;
        if d.revision != expected {
            return Err(invalid(format!(
                "別のセッションが更新しました (r{expected} → r{})",
                d.revision
            )));
        }
        if d.published.is_some() {
            return Err(invalid("確定済みです。新しい案件を作成してください。"));
        }
        if self.project.transaction().exists() {
            return Err(invalid("前回の一括確定を再試行してください。"));
        }
        let changes = changed(&d.original, &sources(&self.project.source())?);
        if !changes.is_empty() {
            return Err(invalid(format!("source changed: {}", changes.join(", "))));
        }
        if sources(&self.folder.join("base/source"))? != d.snapshot
            || self.project.verify(&self.folder.join("base/world"))? != d.base
            || self.project.verify(&d.original_world())? != d.base
        {
            return Err(invalid("基準版か起動版が変更されています。"));
        }
        Ok(())
    }
    fn change<T>(&mut self, expected: u64, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let _case = lock(&self.folder.join(".lock"))?;
        let mut fresh = self.reload()?;
        if fresh.data.assets != self.data.assets {
            return Err(invalid("asset folder changed"));
        }
        fresh.check(expected)?;
        fresh.data.preview = None;
        let result = f(&mut fresh)?;
        fresh.check(expected)?;
        fresh.data.revision = expected
            .checked_add(1)
            .ok_or_else(|| invalid("revision overflow"))?;
        if let Some(token) = fresh
            .data
            .preview
            .as_ref()
            .map(|_| fresh.data.token())
            .transpose()?
            && let Some(preview) = &mut fresh.data.preview
        {
            preview.token = Some(token);
        }
        storage::write(&self.path(), &fresh.data)?;
        self.committed(fresh);
        Ok(result)
    }

    pub fn frame(&self, key: &str) -> Result<Frame> {
        let saved = self
            .data
            .frames
            .get(key)
            .ok_or_else(|| invalid(format!("unknown frame {key}")))?;
        let frame = Frame::open(&self.folder.join("frames").join(key), self.data.base)?;
        if frame.hashes != saved.hashes
            || frame.info.viewpoint != saved.viewpoint
            || frame.info.after
            || frame.info.grid != self.project.grid
            || frame.info.backend != saved.backend
        {
            return Err(invalid("frame changed after capture"));
        }
        Ok(frame)
    }
    /// Import only completed original captures. Copy out of the caller's stage
    /// so validation failures never consume the input or publish a partial case.
    pub fn capture(&mut self, expected: u64, shots: &[PathBuf]) -> Result<String> {
        self.change(expected, |r| {
            let mut last = None;
            for path in shots {
                let f = Frame::open(path, r.data.base)?;
                if f.info.after || f.info.grid != r.project.grid {
                    return Err(invalid("not an original project frame"));
                }
                let frames = r.folder.join("frames");
                fs::create_dir_all(&frames)?;
                let mut n = r.data.frames.len() + 1;
                while frames.join(format!("F{n:03}")).exists() {
                    n += 1;
                }
                let key = format!("F{n:03}");
                storage::copy_files(path, &frames.join(&key), &f.hashes)?;
                r.data.frames.insert(
                    key.clone(),
                    FrameRef {
                        hashes: f.hashes,
                        viewpoint: f.info.viewpoint,
                        backend: f.info.backend,
                        image: format!("frames/{key}/color.png"),
                        metadata: format!("frames/{key}/frame.json"),
                    },
                );
                last = Some(key);
            }
            last.ok_or_else(|| invalid("no snapshots"))
        })
    }

    pub fn annotate(
        &mut self,
        expected: u64,
        mut note: Note,
        replace: Option<&str>,
    ) -> Result<String> {
        self.change(expected, |r| {
            note.text = required(&note.text)?;
            let frame = r.frame(&note.frame)?;
            let mut marked = frame.select(&note, r.project.masked_kinds)?;
            let layers = r.layers(r.data.base)?;
            if let Some(map) = layers.biomes {
                marked.target.describe(&map, layers.routes.as_deref());
            }
            let key = match replace {
                Some(k) if r.data.instructions.contains_key(k) => k.to_owned(),
                Some(_) => return Err(invalid("unknown instruction")),
                None => id(&r.data.instructions, 'I'),
            };
            let image = format!("notes/{key}-r{}.png", expected + 1);
            fs::create_dir_all(r.folder.join("notes"))?;
            marked
                .composite(&frame.image)?
                .save(&r.folder.join(&image))?;
            r.data.instructions.insert(
                key.clone(),
                Instruction {
                    note,
                    target: marked.target,
                    image,
                    proposal: None,
                    decision: Decision::Waiting,
                    feedback: String::new(),
                },
            );
            if replace.is_some() {
                r.rebuild()?;
            }
            Ok(key)
        })
    }
    pub fn propose(&mut self, expected: u64, key: &str, mut proposal: Proposal) -> Result<()> {
        self.change(expected, |r| {
            proposal.summary = required(&proposal.summary)?;
            if proposal.operations.is_empty() {
                return Err(invalid("empty operation list"));
            }
            if !proposal.requires.is_empty() {
                proposal.reason = required(&proposal.reason)?;
            }
            let item = r
                .data
                .instructions
                .get(key)
                .ok_or_else(|| invalid("unknown instruction"))?;
            r.frame(&item.note.frame)?;
            let item = r.data.instructions.get_mut(key).unwrap();
            item.proposal = Some(proposal);
            item.decision = Decision::Pending;
            r.rebuild()
        })
    }
    pub fn decide(&mut self, expected: u64, changes: &[(String, Decision, String)]) -> Result<()> {
        self.change(expected, |r| {
            let mut seen = BTreeSet::new();
            if changes.is_empty() {
                return Err(invalid("no decisions"));
            }
            for (key, decision, feedback) in changes {
                let i = r
                    .data
                    .instructions
                    .get_mut(key)
                    .ok_or_else(|| invalid("unknown instruction"))?;
                if !seen.insert(key)
                    || i.proposal.is_none()
                    || *decision == Decision::Waiting
                    || i.decision == Decision::Rework && *decision != Decision::Rework
                {
                    return Err(invalid(format!("{key} の提案と採否を確認してください。")));
                }
                i.feedback = if *decision == Decision::Rework {
                    required(feedback)?
                } else {
                    String::new()
                };
                i.decision = *decision;
            }
            r.rebuild()
        })
    }
    pub(crate) fn build(&self, keys: Vec<String>) -> Result<Version> {
        let mut ops = Vec::new();
        for key in &keys {
            ops.extend_from_slice(&self.data.proposal(key)?.operations);
        }
        let stage = Stage::new(&self.folder)?;
        let prepared = stage.path().join("version");
        let original = self.layers(self.data.base)?;
        let report = self
            .project
            .compile_version(
                &self.folder.join("base/source"),
                &prepared,
                &ops,
                Some(&original),
            )
            .map_err(|e| invalid(format!("conflict in {}: {e}", keys.join(", "))))?;
        let revision = report.revision;
        if revision == self.data.base {
            return Err(invalid("修正前と同じ結果です。"));
        }
        let files = sources(&prepared.join("source"))?;
        let folder = self.version(revision);
        if folder.exists() {
            if sources(&folder.join("source"))? != files
                || self.project.verify(&folder.join("world"))? != revision
            {
                return Err(invalid("damaged candidate"));
            }
        } else {
            fs::create_dir_all(self.folder.join("versions"))?;
            fs::rename(&prepared, folder)?;
        }
        Ok(Version {
            revision,
            instructions: keys,
            changed: changed(&self.data.snapshot, &files),
            files,
            placements: report.placements,
            positions: report.positions,
            samples: report.samples,
            impact: report.impact,
            earthworks: report.earthworks,
            token: None,
        })
    }
    fn rebuild(&mut self) -> Result<()> {
        let accepted = self.data.ordered(&self.project.grid, false)?;
        let all = self.data.ordered(&self.project.grid, true)?;
        if !accepted.is_empty() && accepted != all {
            self.build(accepted)?;
        }
        self.data.candidate = if all.is_empty() {
            None
        } else {
            Some(self.build(all)?)
        };
        Ok(())
    }
    pub fn preview(&mut self, expected: u64) -> Result<()> {
        self.change(expected, |r| {
            let keys = r.data.ordered(&r.project.grid, false)?;
            if keys.is_empty() {
                return Err(invalid("少なくとも1件の提案を採用してください。"));
            }
            for key in &keys {
                r.frame(&r.data.instructions[key].note.frame)?;
            }
            r.data.preview = Some(r.build(keys)?);
            Ok(())
        })
    }
    pub fn prompt(&self, exe: &Path) -> String {
        format!(
            "「{}」のワールドレビュー（コピー時 r{}）の最新版を確認してください。\n\
             & '{}' show '{}'\n\
             examples/echoes-of-the-valley/docs/review.md#review-proposals を参照し、waiting と rework の指示にだけ修正案を作り、\
             比較結果と影響範囲を報告してください。他の案は残し、採否と一括確定は私が明示したときに行ってください。",
            self.data.title,
            self.data.revision,
            exe.display().to_string().replace('\'', "''"),
            self.path().display().to_string().replace('\'', "''")
        )
    }
}
