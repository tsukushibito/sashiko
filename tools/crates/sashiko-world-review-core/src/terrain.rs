//! A local, optimistic terrain inbox. Direct edits, proposals and history all
//! commit one immutable document by replacing the same small case file.
use crate::{
    Decision, Digest, Proposal, Result, edit_timing, inbox, invalid, required, storage,
    terrain_store,
};
use sashiko_asset::{
    terrain::{CURRENT, TerrainIndex},
    world::bounded,
};
use sashiko_terrain::{TerrainChangeSet, TerrainSnapshot};
use sashiko_world_cook::{
    terrain::{TerrainCook, TerrainDocument, TerrainOperation, TerrainUpdate},
    terrain_pages::TerrainBuild,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub type TerrainProposal = Proposal<TerrainOperation>;
const FORMAT: u32 = 1;
const CASE_LIMIT: usize = 16 << 20;
const SOURCE_LIMIT: usize = 256 << 20;
const HISTORY: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub base: Digest,
    pub text: String,
    pub at: [f32; 2],
    pub radius: f32,
    pub eye: [f32; 3],
    pub decision: Decision,
    pub proposal: Option<TerrainProposal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainCase {
    pub format: u32,
    pub revision: u64,
    pub base: Digest,
    pub undo: Vec<Digest>,
    pub redo: Vec<Digest>,
    pub requests: BTreeMap<String, Request>,
}

pub struct TerrainReview {
    folder: PathBuf,
    data: TerrainCase,
    // Recompute on a case change, never while drawing the proposal list.
    available: Vec<String>,
    cook: TerrainCook,
    stamp: Option<SystemTime>,
    published: Option<TerrainBuild>,
}

/// A local change that can be inspected while the caller prepares a new
/// scene. Dropping it leaves both the case and its history untouched.
#[must_use]
pub struct PreparedEdit<'a> {
    review: &'a mut TerrainReview,
    next: TerrainCase,
    cook: TerrainCook,
    changes: TerrainChangeSet,
}

impl PreparedEdit<'_> {
    pub fn cook(&self) -> &TerrainCook {
        &self.cook
    }

    /// Recheck the on-disk revision under the case lock at publication.
    pub fn commit(self) -> Result<TerrainChangeSet> {
        edit_timing::step("validate_changes");
        let changes = self.cook.checked_changes(&self.review.cook, self.changes)?;
        self.review.commit(self.next, Some(self.cook))?;
        Ok(changes)
    }
}

/// A full CPU rebuild, scoped to the exact case that requested it. Only the
/// foreground PreparedEdit can ever update history or publish a revision.
pub struct Regeneration {
    folder: PathBuf,
    revision: u64,
    base: Digest,
    worker: std::thread::JoinHandle<Result<TerrainUpdate>>,
}
impl Regeneration {
    pub fn ready(&self) -> bool {
        self.worker.is_finished()
    }
    pub fn finish(self, review: &mut TerrainReview) -> Result<Option<PreparedEdit<'_>>> {
        let result = self
            .worker
            .join()
            .map_err(|_| invalid("terrain worker failed"))?;
        if self.folder != review.folder
            || self.revision != review.data.revision
            || self.base != review.data.base
        {
            return Ok(None);
        }
        let update = result?;
        review
            .prepare_install(review.data.clone(), update.cooked, update.changes)
            .map(Some)
    }
}

pub struct Candidate {
    cook: TerrainCook,
    origin: Digest,
    revision: u64,
    base: Digest,
    keys: Vec<String>,
    changes: TerrainChangeSet,
    token: Digest,
}
impl Candidate {
    pub fn cook(&self) -> &TerrainCook {
        &self.cook
    }
    pub fn changes(&self) -> &TerrainChangeSet {
        &self.changes
    }
    pub fn keys(&self) -> &[String] {
        &self.keys
    }
    pub fn token(&self) -> Digest {
        self.token
    }
}

fn read_case(root: &Path) -> Result<TerrainCase> {
    let c: TerrainCase = serde_json::from_slice(&bounded(&root.join("review.json"), CASE_LIMIT)?)?;
    if c.format != FORMAT || c.undo.len() > HISTORY || c.redo.len() > HISTORY {
        return Err(invalid("unsupported terrain review"));
    }
    Ok(c)
}
fn source(root: &Path, id: Digest) -> Result<TerrainDocument> {
    let raw = bounded(&root.join("sources").join(id.to_string()), SOURCE_LIMIT)?;
    if Digest::of(&raw) != id {
        return Err(invalid("terrain source revision changed"));
    }
    let doc: TerrainDocument = serde_json::from_slice(&raw)?;
    doc.validate()?;
    Ok(doc)
}
fn store(root: &Path, doc: &TerrainDocument) -> Result<Digest> {
    let bytes = serde_json::to_vec(doc)?;
    if bytes.len() > SOURCE_LIMIT {
        return Err(invalid("terrain source exceeds case limit"));
    }
    let id = Digest::of(&bytes);
    let path = root.join("sources").join(id.to_string());
    if !path.try_exists()? {
        storage::atomic(&path, &bytes)?;
    } else if Digest::of(&bounded(&path, SOURCE_LIMIT)?) != id {
        return Err(invalid("damaged terrain source"));
    }
    Ok(id)
}

fn stamp(root: &Path) -> Option<SystemTime> {
    fs::metadata(root.join("review.json")).ok()?.modified().ok()
}

impl TerrainReview {
    pub fn open(folder: &Path, initial: impl FnOnce() -> TerrainDocument) -> Result<Self> {
        fs::create_dir_all(folder.join("sources"))?;
        let folder = folder.canonicalize()?;
        let guard = storage::lock(&folder.join("review.lock"))?;
        if !folder.join("review.json").try_exists()? {
            let doc = initial();
            let cook = TerrainCook::new(doc)?;
            let base = store(&folder, cook.document())?;
            let data = TerrainCase {
                format: FORMAT,
                revision: 0,
                base,
                undo: vec![],
                redo: vec![],
                requests: BTreeMap::new(),
            };
            storage::write(&folder.join("review.json"), &data)?;
            return Ok(Self {
                stamp: stamp(&folder),
                folder,
                available: Vec::new(),
                data,
                cook,
                published: None,
            });
        }
        let data = read_case(&folder)?;
        let last = stamp(&folder);
        drop(guard);
        let cook = TerrainCook::new(source(&folder, data.base)?)?;
        Ok(Self {
            folder,
            available: data.available(),
            data,
            cook,
            stamp: last,
            published: None,
        })
    }
    pub fn folder(&self) -> &Path {
        &self.folder
    }
    pub fn data(&self) -> &TerrainCase {
        &self.data
    }
    pub fn cook(&self) -> &TerrainCook {
        &self.cook
    }
    pub fn surface(&self) -> &TerrainSnapshot {
        self.cook.surface()
    }

    /// Check once per UI polling interval. A torn or invalid reply cannot
    /// overwrite the currently visible mesh. No model or network is invoked.
    pub fn poll(&mut self) -> Result<bool> {
        let mark = stamp(&self.folder);
        if mark.is_some() && mark == self.stamp {
            return Ok(false);
        }
        self.reload()
    }
    pub fn reload(&mut self) -> Result<bool> {
        let mark = stamp(&self.folder);
        let data = read_case(&self.folder)?;
        let changed = data.revision != self.data.revision || data.base != self.data.base;
        if data.base != self.data.base {
            let next = self.cook.update(source(&self.folder, data.base)?)?.cooked;
            next.prepared()?;
            self.cook = next;
        }
        self.available = data.available();
        self.data = data;
        self.stamp = mark;
        Ok(changed)
    }

    fn commit(&mut self, mut next: TerrainCase, new: Option<TerrainCook>) -> Result<()> {
        edit_timing::step("case_lock");
        let _guard = storage::lock(&self.folder.join("review.lock"))?;
        edit_timing::step("case_read");
        let active = read_case(&self.folder)?;
        if active.revision != self.data.revision || active.base != self.data.base {
            return Err(invalid("terrain case changed; reload first"));
        }
        if let Some(cook) = &new {
            edit_timing::step("source_store");
            next.base = store(&self.folder, cook.document())?;
        }
        edit_timing::step("case_encode");
        next.revision = active
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("case revision exhausted"))?;
        let bytes = serde_json::to_vec_pretty(&next)?;
        if bytes.len() > CASE_LIMIT {
            return Err(invalid("terrain case exceeds inbox limit"));
        }
        edit_timing::step("case_store");
        storage::atomic(&self.folder.join("review.json"), &bytes)?;
        edit_timing::step("history");
        self.stamp = stamp(&self.folder);
        self.available = next.available();
        self.data = next;
        if let Some(cook) = new {
            self.cook = cook;
        }
        Ok(())
    }

    fn prepare_install(
        &mut self,
        mut case: TerrainCase,
        cook: TerrainCook,
        changes: TerrainChangeSet,
    ) -> Result<PreparedEdit<'_>> {
        if cook.document() == self.cook.document() {
            return Err(invalid("no terrain changes"));
        }
        if case.undo.len() == HISTORY {
            case.undo.remove(0);
        }
        case.undo.push(self.data.base);
        case.redo.clear();
        Ok(PreparedEdit {
            review: self,
            next: case,
            cook,
            changes,
        })
    }
    pub fn prepare_edit(&mut self, ops: &[TerrainOperation]) -> Result<PreparedEdit<'_>> {
        edit_timing::step("cook");
        let update = self.cook.apply(ops)?;
        self.prepare_install(self.data.clone(), update.cooked, update.changes)
    }
    pub fn regenerate(&self, doc: TerrainDocument) -> Result<Regeneration> {
        let prior = self.cook.clone();
        let worker = std::thread::Builder::new()
            .name("terrain-generation".into())
            .spawn(move || {
                let update = prior.update(doc)?;
                update.cooked.prepared()?;
                Ok(update)
            })?;
        Ok(Regeneration {
            folder: self.folder.clone(),
            revision: self.data.revision,
            base: self.data.base,
            worker,
        })
    }
    pub fn prepare_replace(&mut self, doc: TerrainDocument) -> Result<PreparedEdit<'_>> {
        let update = self.cook.update(doc)?;
        self.prepare_install(self.data.clone(), update.cooked, update.changes)
    }
    pub fn prepare_history(&mut self, redo: bool) -> Result<PreparedEdit<'_>> {
        let mut data = self.data.clone();
        let (from, to) = if redo {
            (&mut data.redo, &mut data.undo)
        } else {
            (&mut data.undo, &mut data.redo)
        };
        let target = from.pop().ok_or_else(|| invalid("empty terrain history"))?;
        to.push(data.base);
        edit_timing::step("history_read");
        let document = source(&self.folder, target)?;
        edit_timing::step("history_cook");
        let update = self.cook.update(document)?;
        Ok(PreparedEdit {
            review: self,
            next: data,
            cook: update.cooked,
            changes: update.changes,
        })
    }
    pub fn edit(&mut self, ops: &[TerrainOperation]) -> Result<TerrainChangeSet> {
        self.prepare_edit(ops)?.commit()
    }
    pub fn replace(&mut self, doc: TerrainDocument) -> Result<TerrainChangeSet> {
        self.prepare_replace(doc)?.commit()
    }
    pub fn history(&mut self, redo: bool) -> Result<TerrainChangeSet> {
        self.prepare_history(redo)?.commit()
    }

    pub fn request(
        &mut self,
        text: &str,
        at: [f32; 2],
        radius: f32,
        eye: [f32; 3],
    ) -> Result<String> {
        if !self.surface().grid().contains(at)
            || !(radius > 0. && radius <= 100_000.)
            || !eye.iter().all(|f| f.is_finite())
            || text.len() > 8192
        {
            return Err(invalid("invalid terrain request area"));
        }
        let mut next = self.data.clone();
        let key = format!("t{:03}", next.requests.len() + 1);
        if next.requests.contains_key(&key) {
            return Err(invalid("duplicate request ID"));
        }
        next.requests.insert(
            key.clone(),
            Request {
                base: next.base,
                text: required(text)?,
                at,
                radius,
                eye,
                decision: Decision::Waiting,
                proposal: None,
            },
        );
        self.commit(next, None)?;
        Ok(key)
    }

    pub fn prompt(&self, key: &str) -> Result<String> {
        let r = self
            .data
            .requests
            .get(key)
            .ok_or_else(|| invalid("unknown terrain request"))?;
        Ok(format!(
            "地形のローカル案件 {} の {} に提案を返してください。\n{}\n中心 XZ {:?} m、半径 {} m、視点 {:?} m。原本 sources/{} を読み、変更は独立に採否を選べる JSON 配列に分割してください。各要素は summary、operations（TerrainOperation の配列）、必要なら requires と reason を持ちます。原本を直接書き換えず、次のコマンドで案だけを登録してください。\ncargo run --locked -p terrain-lab -- --workspace \"{}\" review propose {} --base {} --file proposal.json",
            self.folder.display(),
            key,
            r.text,
            r.at,
            r.radius,
            r.eye,
            r.base,
            self.folder.display(),
            key,
            r.base
        ))
    }

    pub fn propose(
        &mut self,
        key: &str,
        expected: Digest,
        parts: Vec<TerrainProposal>,
    ) -> Result<Vec<String>> {
        if parts.is_empty() || parts.len() > 64 {
            return Err(invalid("expected 1..64 proposal parts"));
        }
        let original = self
            .data
            .requests
            .get(key)
            .ok_or_else(|| invalid("missing request"))?;
        if expected != self.data.base
            || original.base != expected
            || !matches!(original.decision, Decision::Waiting | Decision::Rework)
        {
            return Err(invalid("stale or resolved terrain request"));
        }
        let mut next = self.data.clone();
        let mut keys = Vec::new();
        let mut suffix = 2;
        for (i, part) in parts.into_iter().enumerate() {
            let id = if i == 0 {
                key.to_owned()
            } else {
                // A new version of the first part must not overwrite its
                // existing siblings, even if they have already been decided.
                loop {
                    let id = format!("{key}.{suffix}");
                    suffix += 1;
                    if !next.requests.contains_key(&id) {
                        break id;
                    }
                }
            };
            if part.operations.is_empty()
                || part.operations.len() > 512
                || part.summary.trim().is_empty()
                || part.requires.iter().any(|k| k == &id)
            {
                return Err(invalid("empty or self-dependent terrain proposal"));
            }
            next.requests.insert(
                id.clone(),
                Request {
                    proposal: Some(part),
                    decision: Decision::Pending,
                    ..original.clone()
                },
            );
            keys.push(id);
        }
        // Allow alternatives to conflict with each other, but every part
        // must work with its declared predecessors against this exact base.
        for k in &keys {
            let deps = next.with_dependencies(k)?;
            let ops = next.operations(&deps, self.surface().grid())?;
            self.cook.document().apply(&ops)?;
        }
        self.commit(next, None)?;
        Ok(keys)
    }
    pub fn pending(&self) -> impl Iterator<Item = &str> {
        self.available.iter().map(String::as_str)
    }
    pub fn preview(&self, keys: &[String]) -> Result<Candidate> {
        let ops = self.data.operations(keys, self.surface().grid())?;
        let update = self.cook.apply(&ops)?;
        let origin = Digest::of(self.folder.as_os_str().as_encoded_bytes());
        let token = Digest::of(&serde_json::to_vec(&(
            origin,
            self.data.revision,
            self.data.base,
            keys,
            update.cooked.document(),
        ))?);
        let changes = update.cooked.checked_changes(&self.cook, update.changes)?;
        Ok(Candidate {
            cook: update.cooked,
            origin,
            revision: self.data.revision,
            base: self.data.base,
            keys: keys.to_vec(),
            changes,
            token,
        })
    }
    pub fn accept(&mut self, candidate: Candidate) -> Result<TerrainChangeSet> {
        if candidate.origin != Digest::of(self.folder.as_os_str().as_encoded_bytes())
            || candidate.revision != self.data.revision
            || candidate.base != self.data.base
        {
            return Err(invalid("preview is stale"));
        }
        let mut next = self.data.clone();
        for k in &candidate.keys {
            next.requests
                .get_mut(k)
                .ok_or_else(|| invalid("unknown proposal part"))?
                .decision = Decision::Accepted;
        }
        // Non-selected parts remain in the history against their original base.
        self.prepare_install(next, candidate.cook, candidate.changes)?
            .commit()
    }
    pub fn reject(&mut self, key: &str, rework: bool) -> Result<()> {
        let mut next = self.data.clone();
        let part = next
            .requests
            .get_mut(key)
            .ok_or_else(|| invalid("unknown proposal part"))?;
        if part.decision != Decision::Pending || part.base != next.base {
            return Err(invalid("proposal part is not pending"));
        }
        part.decision = if rework {
            Decision::Rework
        } else {
            Decision::Rejected
        };
        self.commit(next, None)
    }
    pub fn publish(&mut self) -> Result<terrain_store::Publication> {
        self.publish_with(None)
    }
    pub fn publish_with(
        &mut self,
        maps: Option<&std::path::Path>,
    ) -> Result<terrain_store::Publication> {
        let mut build = TerrainBuild::new(&self.cook, self.published.as_ref())?;
        if let Some(root) = maps {
            build.attach(root)?;
            build.vegetation(&root.join("plants"))?;
        }
        let _guard = storage::lock(&self.folder.join("review.lock"))?;
        if read_case(&self.folder)?.base != self.data.base {
            return Err(invalid("cannot publish a stale terrain"));
        }
        let root = self.folder.join("world");
        let active = if root.join(CURRENT).try_exists()? {
            Some(TerrainIndex::open(&root)?.revision())
        } else {
            None
        };
        let result = terrain_store::publish(&root, &build, active)?;
        self.published = Some(build);
        Ok(result)
    }
}

impl TerrainCase {
    // Keep dependants in the case when a prerequisite is sent back. Display
    // them again when its replacement arrives. Missing or cyclic chains
    // cannot be opened automatically, but independent proposals still work.
    fn available(&self) -> Vec<String> {
        let mut unmet = BTreeMap::new();
        let mut dependants: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut ready = Vec::new();
        for (key, r) in &self.requests {
            if r.base != self.base || r.decision != Decision::Pending {
                continue;
            }
            let Some(p) = &r.proposal else { continue };
            unmet.insert(key.as_str(), p.requires.len());
            if p.requires.is_empty() {
                ready.push(key.as_str());
            }
            for dependency in &p.requires {
                dependants.entry(dependency).or_default().push(key);
            }
        }
        while let Some(key) = ready.pop() {
            if let Some(children) = dependants.remove(key) {
                for child in children {
                    let count = unmet.get_mut(child).unwrap();
                    *count -= 1;
                    if *count == 0 {
                        ready.push(child);
                    }
                }
            }
        }
        unmet
            .into_iter()
            .filter(|(_, n)| *n == 0)
            .map(|(key, _)| key.to_owned())
            .collect()
    }

    fn proposal(&self, key: &str) -> Result<&TerrainProposal> {
        self.requests
            .get(key)
            .filter(|r| r.base == self.base && r.decision == Decision::Pending)
            .and_then(|r| r.proposal.as_ref())
            .ok_or_else(|| invalid(format!("unknown or stale part {key}")))
    }
    pub fn with_dependencies(&self, key: &str) -> Result<Vec<String>> {
        let mut included = BTreeSet::new();
        let mut todo = vec![key.to_owned()];
        while let Some(k) = todo.pop() {
            if included.insert(k.clone()) {
                todo.extend(self.proposal(&k)?.requires.iter().cloned());
            }
        }
        Ok(included.into_iter().collect())
    }
    fn operations(
        &self,
        keys: &[String],
        g: sashiko_terrain::TerrainGrid,
    ) -> Result<Vec<TerrainOperation>> {
        let todo: BTreeSet<_> = keys.iter().map(String::as_str).collect();
        if todo.is_empty() || todo.len() != keys.len() {
            return Err(invalid("select unique proposal parts"));
        }
        // Bound the conflict table even if the document spans a very large grid.
        let mut remaining = 1 << 20;
        let order = inbox::ordered(
            todo,
            |key| self.proposal(key),
            |op| {
                let keys = op.writes(g, remaining)?;
                remaining -= keys.len();
                Ok(keys)
            },
        )?;
        let mut operations = Vec::new();
        for k in order {
            operations.extend_from_slice(&self.proposal(&k)?.operations);
        }
        Ok(operations)
    }
}

#[cfg(test)]
mod tests;
