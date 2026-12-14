//! Per-user drafts never enter review.json or the agent's prompt.
use crate::{Digest, Note, Result, Review, invalid, storage};
use sashiko_ui::{
    style::{Scheme, Shape, Theme},
    workspace::Panels,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub left: f32,
    pub right: f32,
    pub collapsed: bool,
    pub folded: bool,
    pub theme: u8,
    pub square: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        let panels = Panels::default();
        Self {
            left: panels.left,
            right: panels.right,
            collapsed: false,
            folded: false,
            theme: 0,
            square: false,
        }
    }
}
impl Preferences {
    pub fn scheme(self) -> Scheme {
        match self.theme {
            1 => Scheme::Light,
            2 => Scheme::Indigo,
            _ => Scheme::Dark,
        }
    }
    pub fn style(self) -> Theme {
        Theme::new(
            self.scheme(),
            if self.square {
                Shape::Square
            } else {
                Shape::Soft
            },
        )
    }
    pub fn panels(self) -> Panels {
        Panels {
            left: self.left,
            right: self.right,
            collapsed: self.collapsed,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Draft {
    pub note: Note,
    pub edit: Option<String>,
    original: Option<Digest>,
}
impl Draft {
    pub fn load(review: &Review, frame: &str, key: Option<&str>) -> Result<Self> {
        match key {
            Some(key) => {
                let i = review
                    .data
                    .instructions
                    .get(key)
                    .ok_or_else(|| invalid("指示がありません"))?;
                Ok(Self {
                    note: i.note.clone(),
                    edit: Some(key.to_owned()),
                    original: Some(fingerprint(i)?),
                })
            }
            None => Ok(Self {
                note: Note {
                    frame: frame.to_owned(),
                    ..Note::default()
                },
                ..Self::default()
            }),
        }
    }
    pub fn conflict(&self, review: &Review) -> bool {
        self.edit.as_ref().is_some_and(|k| {
            self.original
                != review
                    .data
                    .instructions
                    .get(k)
                    .and_then(|i| fingerprint(i).ok())
        })
    }
    pub fn slot(&self) -> String {
        slot(&self.note.frame, self.edit.as_deref())
    }
}
fn fingerprint(i: &crate::Instruction) -> Result<Digest> {
    Ok(Digest::of(&serde_json::to_vec(i)?))
}
pub(super) fn slot(frame: &str, key: Option<&str>) -> String {
    key.map_or_else(|| format!("new-{frame}"), str::to_owned)
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    frame: String,
    edit: Option<String>,
    drafts: BTreeMap<String, Draft>,
}

/// All writers publish by directory-local rename. Watch that directory
/// through a retained handle. Do not reopen and parse the document on every
/// timer tick. Writes still recheck the revision while holding the file lock.
pub(super) struct Observed {
    dir: fs::File,
    pub seen: std::time::SystemTime,
}
impl Observed {
    pub fn new(folder: &Path) -> Result<Self> {
        let mut options = fs::File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        let dir = options.open(folder)?;
        let seen = dir.metadata()?.modified()?;
        Ok(Self { dir, seen })
    }
    pub fn stamp(&self) -> Result<std::time::SystemTime> {
        self.dir.metadata()?.modified()
    }
    pub fn changed(&self) -> Result<bool> {
        Ok(self.stamp()? != self.seen)
    }
}

pub(super) struct Local {
    pub prefs: Preferences,
    pub inbox: PathBuf,
    file: PathBuf,
    _writer: storage::FileLock,
    saved: Saved,
}

fn read_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match storage::read(path) {
        Ok(v) => Ok(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}
impl Local {
    pub fn open(review: &Review) -> Result<Self> {
        let inbox = review
            .folder
            .parent()
            .ok_or_else(|| invalid("missing review inbox"))?
            .to_path_buf();
        let dir = inbox.join(".local");
        fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{}.json", review.data.id));
        let writer = storage::lock(&file.with_extension("lock"))?;
        Ok(Self {
            prefs: read_or_default(&dir.join("layout.json"))?,
            inbox,
            saved: read_or_default(&file)?,
            file,
            _writer: writer,
        })
    }
    pub fn save_layout(&self) -> Result<()> {
        storage::write(&self.inbox.join(".local/layout.json"), &self.prefs)
    }
    /// Publish the new slot and retire the previous slot in one file replacement.
    pub fn transfer(&mut self, previous: &str, d: &Draft) -> Result<()> {
        self.saved.drafts.remove(previous);
        self.remember(d, true)
    }
    pub fn remember(&mut self, d: &Draft, dirty: bool) -> Result<()> {
        let key = d.slot();
        if dirty {
            self.saved.drafts.insert(key, d.clone());
        } else {
            self.saved.drafts.remove(&key);
        }
        self.saved.frame.clone_from(&d.note.frame);
        self.saved.edit.clone_from(&d.edit);
        storage::write(&self.file, &self.saved)
    }
    pub fn active<'a>(&'a self, review: &'a Review) -> (&'a str, Option<&'a str>) {
        let key = self
            .saved
            .edit
            .as_deref()
            .filter(|k| review.data.instructions.contains_key(*k));
        let frame = if let Some(k) = key {
            review.data.instructions[k].note.frame.as_str()
        } else if review.data.frames.contains_key(&self.saved.frame) {
            self.saved.frame.as_str()
        } else {
            review
                .data
                .frames
                .keys()
                .next_back()
                .map_or("", String::as_str)
        };
        (frame, key)
    }
    pub fn restore(
        &self,
        review: &Review,
        frame: &str,
        key: Option<&str>,
    ) -> Result<(Draft, bool)> {
        if let Some(d) = self.saved.drafts.get(&slot(frame, key)) {
            if d.note.frame != frame || d.edit.as_deref() != key {
                return Err(invalid("下書きの参照先が一致しません。"));
            }
            return Ok((d.clone(), true));
        }
        Ok((Draft::load(review, frame, key)?, false))
    }
    pub fn has_new(&self, frame: &str) -> bool {
        self.saved.drafts.contains_key(&slot(frame, None))
    }
    pub fn has_edits(&self) -> bool {
        !self.saved.drafts.is_empty()
    }
}

pub(super) fn cases(project: &crate::Project, inbox: &Path, assets: &Path) -> Result<Vec<Review>> {
    let mut cases = Vec::new();
    if inbox.try_exists()? {
        for entry in fs::read_dir(inbox)? {
            let path = entry?.path().join("review.json");
            if let Ok(r) = Review::open(project, &path)
                && r.data.assets == assets
            {
                cases.push(r);
            }
        }
    }
    cases.sort_by(|a, b| b.data.id.cmp(&a.data.id));
    Ok(cases)
}
