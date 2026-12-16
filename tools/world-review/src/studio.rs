//! The shared review desk. The host supplies a single scene texture and
//! captures of that same camera. No platform window or device is needed here.
mod actions;
mod input;
mod layout;
mod local;
mod pictures;
mod sections;
mod survey;

use crate::{
    Decision, Digest, Frame, Image, Mark, Mode, Project, RenderRequest, Result, Review, Scope,
    Subject, Target, Tool, Viewpoint, cli::GuiOptions, invalid,
};
pub use input::{Event, Key, Modifiers, Pointer};
use local::{Draft, Local};
use pictures::Pictures;
use sashiko_ui::{
    Rect,
    editor::TextEditor,
    studio::Studio,
    text::{TextEngine, TextLayout},
    workspace::{Canvas, Scroll, Selection},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub const UI_DRAWS: usize = 4096;
pub const LIVE: u64 = 0;
const FONT: &[u8] =
    include_bytes!("../../../examples/renderer-scenes/assets/gui/NotoSansJP-Regular.otf");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Live,
    Still,
    Split,
    Before,
    After,
    Difference,
}
impl View {
    fn paired(self) -> bool {
        !matches!(self, Self::Still | Self::Live)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Cases,
    NewCase,
    Case(usize),
    Frame(usize),
    NewNote,
    Note(usize),
    Navigator,
    Fold,
    Left,
    Right,
    Previous,
    Next,
    Up,
    Down,
    Theme(u8),
    Shape,
    Reset,
    Settings,
    Help,
    Display(View),
    Compare,
    CompareScope(Scope),
    ToggleMarks,
    LivePair,
    Switch,
    Side(bool),
    Home,
    Overview,
    Layers,
    Layer(crate::ReviewLayer),
    Sections,
    SectionMove(i32),
    SectionAt(Option<u8>),
    Jump,
    Terrain,
    Capture,
    Canvas,
    Divider,
    Tool(Tool),
    Smaller,
    Larger,
    Undo,
    Redo,
    Fit,
    ZoomIn,
    ZoomOut,
    Mode(Mode),
    Placement(usize),
    Edit,
    Save,
    Discard,
    SaveCopy,
    Prompt,
    Decide(Decision),
    Preview,
    Publish,
    Close,
    Confirm,
    Acknowledge,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modal {
    Settings,
    Cases,
    New,
    Help,
    Placement,
    Generated,
    Layers,
    Sections,
    Rework,
    Confirm,
    Replace,
    Discard,
    Conflict,
    Details,
    Error,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    Left,
    Right,
    Pan,
    Split,
    Stroke,
    Text,
    Look,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Original,
    Pair(Scope),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub base: Digest,
    pub version: Option<Digest>,
    pub pose: Viewpoint,
    pub after: bool,
    pub capture: bool,
    pub visible: bool,
}

pub struct Desk {
    survey: Option<survey::Survey>,
    sections: Option<sections::Sections>,
    review: Review,
    backend: String,
    local: Local,
    ui: Studio<Action>,
    pictures: Pictures,
    frame: Option<Frame>,
    draft: Draft,
    editor: TextEditor,
    dialog_editor: TextEditor,
    field: Option<(Arc<TextLayout>, [f32; 2], Rect)>,
    scroll: Scroll,
    dialog_scroll: Scroll,
    follow_caret: bool,
    focused: bool,
    dirty: bool,
    pending_save: Option<Instant>,
    conflict: bool,
    target: Option<Target>,
    selection: Selection<String>,
    redo: Vec<Mark>,
    tool: Tool,
    radius: u32,
    gesture: Option<Mark>,
    released: bool,
    view: View,
    scope: Scope,
    show_marks: bool,
    compare_marks: bool,
    split: f32,
    canvas: Canvas,
    pose: Viewpoint,
    camera_cut: bool,
    live_pair: bool,
    after: bool,
    jobs: VecDeque<(Job, String)>,
    last_pair: bool,
    prepared_preview: Option<Digest>,
    modal: Option<Modal>,
    choices: Vec<String>,
    cases: Vec<Review>,
    dialog_page: usize,
    frames_start: usize,
    notes_start: usize,
    status: String,
    error: String,
    last_poll: Instant,
    observed: local::Observed,
    changed: bool,
    cursor: [f32; 2],
    drag: Option<Drag>,
    axes: [bool; 7],
    clipboard: Option<String>,
}

impl Desk {
    pub fn open(project: &Project, options: GuiOptions) -> Result<Self> {
        let review = if let Some(path) = options.review {
            Review::open(project, &path)?
        } else {
            let assets = options
                .assets
                .ok_or_else(|| invalid("--assets または --review を指定してください。"))?
                .canonicalize()?;
            let inbox = options.inbox.map_or_else(|| Review::inbox(&assets), Ok)?;
            let active = local::cases(project, &inbox, &assets)?
                .into_iter()
                .find(|r| r.data.published.is_none());
            match active {
                Some(r) => r,
                None => Review::create(project, &assets, &inbox, project.title)?,
            }
        };
        Self::from_review(review, options.backend)
    }

    fn from_review(review: Review, backend: String) -> Result<Self> {
        let local = Local::open(&review)?;
        let observed = local::Observed::new(&review.folder)?;
        let review = review.reload()?;
        let (key, edit) = local.active(&review);
        let (draft, dirty) = local.restore(&review, key, edit)?;
        let frame = (!key.is_empty()).then(|| review.frame(key)).transpose()?;
        let pose = frame
            .as_ref()
            .map_or(review.project.viewpoint, |f| f.info.viewpoint);
        let view = if frame.is_none() {
            View::Live
        } else {
            View::Still
        };
        let conflict = dirty && draft.conflict(&review);
        let mut editor = TextEditor::default();
        editor.insert(&draft.note.text);
        let text =
            TextEngine::new("ja-JP", [FONT.to_vec()]).map_err(|e| invalid(format!("{e:?}")))?;
        let mut selection = Selection::default();
        if let Some(k) = edit {
            selection.keys.insert(k.to_owned());
        }
        let layers = review.layers(review.data.base)?;
        let mut desk = Self {
            sections: None,
            survey: layers
                .biomes
                .map(|map| survey::Survey::new(map, layers.routes)),
            review,
            backend,
            local,
            ui: Studio::new(text, "Noto Sans JP", 192, UI_DRAWS),
            pictures: Pictures::default(),
            frame,
            draft,
            editor,
            dialog_editor: TextEditor::default(),
            field: None,
            scroll: Scroll::default(),
            dialog_scroll: Scroll::default(),
            follow_caret: true,
            focused: false,
            dirty,
            pending_save: None,
            conflict,
            target: None,
            selection,
            redo: Vec::new(),
            tool: Tool::Pin,
            radius: 20,
            gesture: None,
            released: false,
            view,
            scope: Scope::Candidate,
            show_marks: true,
            compare_marks: false,
            split: 0.5,
            canvas: Canvas::new(Rect::UNIT, pose.extent).unwrap(),
            pose,
            camera_cut: true,
            live_pair: false,
            after: false,
            jobs: VecDeque::new(),
            last_pair: false,
            prepared_preview: None,
            modal: conflict.then_some(Modal::Conflict),
            choices: Vec::new(),
            cases: Vec::new(),
            dialog_page: 0,
            frames_start: 0,
            notes_start: 0,
            status: if dirty {
                "下書きを復元しました"
            } else {
                "準備完了"
            }
            .into(),
            error: String::new(),
            last_poll: Instant::now(),
            observed,
            changed: true,
            cursor: [0.; 2],
            drag: None,
            axes: [false; 7],
            clipboard: None,
        };
        desk.follow_selection();
        desk.update_frame()?;
        Ok(desk)
    }

    pub fn review(&self) -> &Review {
        &self.review
    }
    pub fn ui(&self) -> &Studio<Action> {
        &self.ui
    }
    pub fn view(&self) -> View {
        self.view
    }
    pub fn canvas(&self) -> Canvas {
        self.canvas
    }
    pub fn snapshot(&self) -> &crate::Note {
        &self.draft.note
    }
    pub fn has_conflict(&self) -> bool {
        self.conflict
    }
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }
    pub fn take_copy(&mut self) -> Option<String> {
        self.clipboard.take()
    }
    pub fn backend(&self) -> &str {
        &self.backend
    }
    pub fn field_cursor(&self) -> Option<Rect> {
        let (layout, origin, clip) = self.field.as_ref()?;
        if !self.focused {
            return None;
        }
        layout.caret().map(|r| {
            Rect::xywh(
                origin[0] + r.min[0],
                (origin[1] + r.min[1]).clamp(clip.min[1], clip.max[1]),
                1.,
                r.size()[1],
            )
        })
    }
    pub fn photos(&self) -> impl Iterator<Item = (u64, u64, &Image)> {
        self.pictures.iter()
    }
    fn writable(&self) -> bool {
        self.review.data.published.is_none()
    }
    fn follow_selection(&mut self) {
        let frame = &self.draft.note.frame;
        let d = &self.review.data;
        self.frames_start = d
            .frames
            .keys()
            .position(|k| k == frame)
            .unwrap_or_default()
            .saturating_sub(2);
        self.notes_start = d
            .instructions
            .keys()
            .position(|k| Some(k) == self.draft.edit.as_ref())
            .unwrap_or_default()
            .saturating_sub(1);
    }
    fn save_soon(&mut self) {
        self.pending_save = Some(Instant::now());
    }
    fn edited(&mut self) {
        self.dirty = true;
        self.save_soon();
        self.changed = true;
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.pending_save.is_some() {
            self.local.remember(&self.draft, self.dirty)?;
            self.pending_save = None;
            self.changed = true;
        }
        Ok(())
    }
    fn activate(&mut self, frame: &str, key: Option<&str>) -> Result<()> {
        self.flush()?;
        let (draft, dirty) = self.local.restore(&self.review, frame, key)?;
        let frame = (!frame.is_empty())
            .then(|| self.review.frame(frame))
            .transpose()?;
        self.frame = frame;
        self.camera_cut = true;
        if let Some(f) = &self.frame {
            self.pose = f.info.viewpoint;
            self.view = View::Still;
        } else {
            self.view = View::Live;
        }
        self.live_pair = false;
        self.after = false;
        self.canvas.pixels = self.pose.extent;
        self.canvas.fit();
        self.editor = TextEditor::default();
        self.editor.insert(&draft.note.text);
        self.scroll = Scroll::default();
        self.follow_caret = true;
        self.dirty = dirty;
        self.draft = draft;
        self.redo.clear();
        self.conflict = dirty && self.draft.conflict(&self.review);
        self.update_frame()?;
        if self.conflict {
            self.open_modal(Modal::Conflict);
        }
        self.save_soon();
        self.changed = true;
        Ok(())
    }
    pub fn refresh(&mut self) -> Result<()> {
        if self.busy() {
            return Ok(());
        }
        let stamp = self.observed.stamp()?;
        let fresh = self.review.reload()?;
        self.observed.seen = stamp;
        if fresh.data.revision == self.review.data.revision {
            return Ok(());
        }
        let affected = self.draft.conflict(&fresh);
        self.review = fresh;
        self.changed = true;
        self.scope = Scope::Candidate;
        self.prepared_preview = None;
        self.live_pair = false;
        self.after = false;
        self.selection
            .keys
            .retain(|k| self.review.data.instructions.contains_key(k));
        if matches!(
            self.modal,
            Some(Modal::Confirm | Modal::Replace | Modal::Rework | Modal::Sections)
        ) {
            self.close_modal();
        }
        if self.view.paired() {
            self.view = View::Still;
        }
        self.clear_pair();
        self.status = format!(
            "外部の更新を反映しました  ·  r{}",
            self.review.data.revision
        );
        if affected {
            if self.dirty {
                self.conflict = true;
                self.open_modal(Modal::Conflict);
            } else {
                let key = self
                    .draft
                    .edit
                    .clone()
                    .filter(|k| self.review.data.instructions.contains_key(k));
                let frame = key.as_ref().map_or_else(
                    || self.draft.note.frame.clone(),
                    |k| self.review.data.instructions[k].note.frame.clone(),
                );
                self.activate(&frame, key.as_deref())?;
            }
        }
        self.thumbnails()
    }
    pub fn tick(&mut self, dt: Duration) -> Result<()> {
        if let Some(stamp) = self.review.last_write.take() {
            self.observed.seen = stamp;
        }
        if self
            .pending_save
            .is_some_and(|i| i.elapsed() >= Duration::from_millis(350))
        {
            self.flush()?;
        }
        if !self.busy()
            && self.drag.is_none()
            && self.last_poll.elapsed() >= Duration::from_millis(850)
        {
            self.last_poll = Instant::now();
            if self.observed.changed()? {
                self.refresh()?;
            }
        }
        if self.can_fly() && self.axes[..6].contains(&true) {
            let speed = if self.axes[6] { 52. } else { 10. } * dt.as_secs_f32().min(0.10);
            let axis =
                |i: usize| (i32::from(self.axes[i + 1]) - i32::from(self.axes[i])) as f32 * speed;
            self.pose.fly([axis(0), axis(2), axis(4)], [0.; 2]);
        }
        Ok(())
    }
    pub fn report(&mut self, e: impl std::fmt::Display) {
        self.error = e.to_string();
        self.open_modal(Modal::Error);
    }
    pub fn clamp_eye(&mut self, min: [f32; 3], max: [f32; 3]) {
        if !self.busy() {
            self.pose.eye = std::array::from_fn(|i| self.pose.eye[i].clamp(min[i], max[i]));
        }
    }
    /// Restoring a shot or jumping on the map breaks camera history.
    /// Continuous flight, look and zoom do not.
    pub fn take_camera_cut(&mut self) -> bool {
        std::mem::take(&mut self.camera_cut)
    }
    pub fn scene(&self) -> Scene {
        let job = self.jobs.front();
        let (pose, scope, after) = match job {
            Some((Job::Pair(scope), key)) => (
                self.review.data.frames[key].viewpoint,
                Some(*scope),
                self.last_pair,
            ),
            _ => (self.pose, self.live_pair.then_some(self.scope), self.after),
        };
        Scene {
            base: self.review.data.base,
            version: scope
                .and_then(|s| self.review.chosen(s).ok())
                .map(|v| v.revision),
            pose,
            after,
            capture: job.is_some(),
            visible: self.view == View::Live || job.is_some(),
        }
    }
    pub fn request(&self, output: PathBuf) -> Result<RenderRequest> {
        let scene = self.scene();
        self.review
            .request(scene.pose, scene.version.map(|_| self.scope), true, output)
    }
}
