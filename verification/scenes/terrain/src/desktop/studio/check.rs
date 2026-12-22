//! Drives the same pointer paths as a user, on a fresh, disposable case.
//! No clipboard access and no message is sent to a service.
use super::*;
mod outcrops;
use sashiko_world_review_core::{Digest, edit_timing::Capture, terrain::TerrainProposal};

#[derive(serde::Serialize)]
struct EditSample {
    frame: u32,
    cycle: u32,
    action: u32,
    completed_unix_ms: Option<u128>,
    total_ms: f64,
    steps_ms: Vec<(&'static str, f64)>,
}

pub(super) struct Workflow<'a> {
    rock: Option<outcrops::Trial>,
    root: &'a Path,
    plant_count: Option<usize>,
    meadow: bool,
    alternate: Option<&'static str>,
    initial: Option<Digest>,
    edited: Option<Digest>,
    adopted: Option<Digest>,
    preview: Option<f32>,
    changed: Vec<(u32, f64)>,
    timings: Vec<EditSample>,
    samples: Option<u32>,
    vary_brush: bool,
}

const END: u32 = 181;
// Reuse the workflow's actual panel clicks, ray casts and release events.
// Restore the same bed before every stroke. One complete cycle warms the renderer.
const CYCLE: [u32; 12] = [5, 10, 11, 12, 13, 14, 20, 167, 168, 169, 170, 178];
const START: u32 = 5;

fn event(n: u32) -> u32 {
    if n < START {
        n
    } else {
        CYCLE[(n - START) as usize % CYCLE.len()]
    }
}

impl<'a> Workflow<'a> {
    pub(super) fn new(
        root: &'a Path,
        samples: Option<u32>,
        vary_brush: bool,
        rock_edits: bool,
    ) -> Self {
        Self {
            rock: rock_edits.then(outcrops::Trial::default),
            root,
            samples,
            vary_brush,
            plant_count: None,
            meadow: false,
            alternate: None,
            initial: None,
            edited: None,
            adopted: None,
            preview: None,
            changed: Vec::new(),
            timings: Vec::new(),
        }
    }
    pub(super) fn begin_timing(&self, frame: u32) -> Option<Capture> {
        (self.samples.is_some() && matches!(event(frame), 10 | 14 | 20 | 170 | 178))
            .then(Capture::begin)
    }
    pub(super) fn end_timing(
        &mut self,
        frame: u32,
        capture: Capture,
        start: Instant,
        end: Instant,
    ) {
        self.timings.push(EditSample {
            frame,
            cycle: (frame - START) / CYCLE.len() as u32,
            action: event(frame),
            completed_unix_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|t| t.as_millis()),
            total_ms: (end - start).as_secs_f64() * 1e3,
            steps_ms: capture.finish(start, end),
        });
    }
    pub(super) fn before(
        &mut self,
        n: u32,
        i: &mut Controls,
        e: &mut Editor,
        s: &Stage,
    ) -> Result<()> {
        i.events.clear();
        i.moves.fill(false);
        i.look = [0.; 2];
        i.scroll = 0.;
        if let Some(trial) = &mut self.rock {
            return trial.before(n, i, e, s);
        }
        let panel = s.panel.as_ref().ok_or("no panel")?;
        let scale = s.rt.extent[0] as f32 / SIZE[0];
        let pointer = |i: &mut Controls, pos: [f32; 2], down: Option<bool>| {
            i.cursor = pos.map(|x| x * scale);
            if let Some(down) = down {
                i.events.push(Input::Pointer(i.cursor, down));
            }
        };
        let world =
            |p| Panel::project(s.rt.lens, &s.rt.ground.detail, p).ok_or("unprojectable brush");
        let offset = if self.vary_brush && n >= START {
            let i = (n - START) / CYCLE.len() as u32;
            // Sample a two-metre band, in a repeatable order. Keep press,
            // movement and release together for the entire stroke.
            ((i * 97 + 100) % 201) as f32 * 0.01 - 1.
        } else {
            0.
        };
        let n = if self.samples.is_some() { event(n) } else { n };
        let click = match n {
            1 => {
                self.initial = Some(e.review.data().base);
                if s.rt.models.as_ref().is_some_and(|m| m.is_project()) {
                    self.meadow = s.rt.grass.active();
                    if self.meadow {
                        self.alternate = other_season(&s.rt.ground.scene);
                    }
                    if s.rt.ground.scene.plants.iter().any(|p| p.trunk == 0.) {
                        self.plant_count = Some(s.rt.ground.scene.plants.len());
                    }
                }
                None
            }
            3 => Some(Action::Camera(4)),
            5 => Some(Action::Tool(Brush::Raise)),
            6..=9 => {
                pointer(i, world([-7., 0.])?, None);
                None
            }
            10 => {
                pointer(i, world([-7.35, offset])?, Some(true));
                None
            }
            11..=13 => {
                pointer(i, world([-7., offset])?, None);
                None
            }
            14 => {
                pointer(i, world([-6.65, offset])?, Some(false));
                None
            }
            20 => Some(Action::History(false)),
            23 => Some(Action::History(true)),
            25 => Some(Action::Review(true)),
            26 => {
                let p = world([-6., 1.])?;
                pointer(i, p, Some(true));
                pointer(i, p, Some(false));
                None
            }
            27 => Some(Action::StartText),
            28 => {
                i.events.push(Input::Text(
                    "道の脇に低い丘を作り、岩肌の塗り分けは別案にしてください。".into(),
                ));
                None
            }
            30 => Some(Action::Request),
            33 => {
                let mut other = TerrainReview::open(e.review.folder(), lab::ravine)?;
                let key = e.last_request.as_deref().ok_or("missing terrain request")?;
                let req = &other.data().requests[key];
                if (req.at[0] + 6.).abs() > 0.2
                    || req.text.is_empty()
                    || !other.prompt(key)?.contains("review propose")
                {
                    return Err("bad request metadata".into());
                }
                let mut material = Brush::Rock.draw(other.cook(), 3, &[[-9.7, -2.]], 1.4, 0.4)?;
                if let TerrainOperation::Draw { stroke, .. } = &mut material {
                    stroke.id += 1;
                }
                let raise = Brush::Raise.draw(other.cook(), 3, &[req.at], 1.8, 0.8)?;
                let part = |title: &str, op| TerrainProposal {
                    summary: title.to_owned(),
                    reason: String::new(),
                    requires: vec![],
                    operations: vec![op],
                };
                other.propose(
                    key,
                    req.base,
                    vec![
                        part("林道の西に高さ 0.8 m の丘を追加", raise),
                        part("丘の向こう側に岩肌を追加", material),
                    ],
                )?;
                None
            }
            41 => Some(Action::Compare(false)),
            45 => Some(Action::Compare(true)),
            49 => Some(Action::Part(1)),
            50 | 54 => Some(Action::Select),
            55 => Some(Action::Part(-1)),
            57 => Some(Action::Accept),
            60 => Some(Action::Review(false)),
            61 => Some(Action::Publish),
            63 => Some(Action::Reload),
            65 => Some(Action::Camera(2)),
            66 => Some(Action::Rain(2)),
            88 => Some(Action::Pause),
            89 => Some(Action::Publish),
            90 => Some(Action::Light(Light::Dynamic)),
            107 => Some(Action::Light(Light::Fixed)),
            113 => Some(Action::Light(Light::Dynamic)),
            115 => Some(Action::History(false)),
            118 => Some(Action::History(true)),
            122 => Some(Action::Mode(Mode::Walk)),
            123..=132 => {
                i.moves[2] = true;
                if n == 125 || n == 129 {
                    i.events.push(Input::Key(
                        if n == 125 {
                            KeyCode::KeyH
                        } else {
                            KeyCode::KeyG
                        },
                        false,
                    ));
                }
                if matches!(n, 124 | 129) {
                    i.events.push(Input::Key(KeyCode::Tab, false));
                }
                None
            }
            133 => Some(Action::Mode(Mode::Edit)),
            134 => Some(Action::Light(Light::Ibl)),
            135 => Some(Action::Sound(0)),
            136 => Some(Action::Sound(1)),
            137 => Some(Action::Step),
            138 => Some(Action::Reset),
            139 => Some(Action::Add),
            141 | 142 => Some(Action::Lock),
            143 | 144 => Some(Action::Enable),
            145..=149 => Some(Action::History(false)),
            150 => Some(Action::Publish),
            151 => Some(Action::Camera(4)),
            152 => Some(Action::Sun(2)),
            153 => Some(Action::Tool(Brush::Road)),
            154 => {
                pointer(i, world([-7.6, -1.6])?, Some(true));
                None
            }
            155..=157 => {
                pointer(i, world([-7., 0.])?, None);
                None
            }
            158 => {
                pointer(i, world([-6.4, 1.6])?, Some(false));
                None
            }
            161 => Some(Action::History(false)),
            162 => Some(Action::Sun(1)),
            163 => Some(Action::Reload),
            164 => Some(Action::Publish),
            166 => Some(Action::Camera(4)),
            167 => Some(Action::Tool(Brush::Grass)),
            168 => Some(Action::Style(3)),
            169 | 170 | 175 | 176 => {
                pointer(i, world([-7., 0.])?, Some(n == 169 || n == 175));
                None
            }
            171 | 181 => Some(Action::Publish),
            172 => Some(Action::Reload),
            174 => Some(Action::Style(5)),
            178 | 179 => Some(Action::History(false)),
            180 => Some(Action::Layers),
            182 if self.meadow => Some(Action::Plants),
            183 if self.meadow => Some(Action::PlantTool(5)),
            184 | 185 | 187 | 188 | 190 | 191 | 193 | 194 | 199 | 200 if self.meadow => {
                pointer(
                    i,
                    world([-7., 0.])?,
                    Some(matches!(n, 184 | 187 | 190 | 193 | 199)),
                );
                None
            }
            186 if self.meadow => Some(Action::PlantTool(6)),
            189 if self.meadow => Some(Action::PlantTool(7)),
            192 if self.meadow => Some(Action::PlantTool(10)),
            195 if self.meadow => Some(Action::Publish),
            196 if self.meadow => Some(Action::Reload),
            197 if self.meadow => Some(Action::Plants),
            198 if self.meadow => Some(Action::Tool(Brush::Raise)),
            201 if self.meadow => Some(Action::History(false)),
            202 if self.meadow => Some(Action::History(true)),
            203..=207 if self.meadow => Some(Action::History(false)),
            208 if self.meadow => Some(Action::Publish),
            209..=212 if self.alternate.is_some() => {
                let (key, ctrl) = match n {
                    210 => (KeyCode::KeyZ, true),
                    211 => (KeyCode::KeyY, true),
                    _ => (KeyCode::KeyY, false),
                };
                i.events.push(Input::Key(key, ctrl));
                None
            }
            182 => {
                let herb =
                    s.rt.ground
                        .scene
                        .plants
                        .iter()
                        .find(|p| p.trunk == 0.)
                        .ok_or("expected project understory")?;
                e.plant.asset.clone_from(&herb.asset);
                e.plant.spacing = 0.05;
                Some(Action::Plants)
            }
            183 | 184 | 186 | 187 | 189 | 190 => {
                let at = if n < 189 { [-4.5, 0.] } else { [-4.5, -0.65] };
                pointer(i, world(at)?, Some(matches!(n, 183 | 186 | 189)));
                None
            }
            185 => Some(Action::PlantTool(3)),
            188 => Some(Action::PlantTool(4)),
            191 => Some(Action::PlantAdjust(1)),
            192 | 193 | 194 | 196 => Some(Action::History(false)),
            195 => Some(Action::History(true)),
            197 => Some(Action::Publish),
            _ => None,
        };
        if let Some(a) = click {
            let p = panel.center(a)?;
            pointer(i, p, Some(true));
            pointer(i, p, Some(false));
        }
        Ok(())
    }
    /// Reject stale geometry and cover writes after DDGI preparation and
    /// an oversized excavation before GPU work.
    pub(super) fn rollback(
        &self,
        n: u32,
        e: &mut Editor,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        let first_rock = self.rock.is_some() && n == 4;
        if self.samples.is_some() || !(first_rock || matches!(n, 116 | 165)) {
            return Ok(());
        }
        let base = e.review.data().base;
        let water = s.rt.weather.water.checkpoint().clone();
        let undo = e.review.data().undo.clone();
        let redo = e.review.data().redo.clone();
        let rejected = |result: Result<()>, expected: &str| -> Result<()> {
            let err = result.err().ok_or("invalid edit was committed")?;
            if !err.to_string().contains(expected) {
                return Err(err);
            }
            Ok(())
        };
        if first_rock {
            // Fail after registering the new mineral images, LOD meshes and
            // probe scene. The next click must work on the original bed.
            use sashiko_world_cook::terrain::granite::RockEdit;
            let mut other = TerrainReview::open(e.review.folder(), lab::ravine)?;
            let op = TerrainOperation::Rocks {
                edit: RockEdit::Rule {
                    rule: Default::default(),
                },
            };
            let edit = e.review.prepare_edit(&[op])?;
            other.request("conflict", [0.; 2], 1., s.rt.lens.eye.to_array())?;
            rejected(s.install_edit(renderer, edit), "terrain case changed")?;
            if s.rt.ground.rocks.is_some() {
                return Err("rejected edit installed a rock library".into());
            }
        } else if n == 116 {
            let mut other = TerrainReview::open(e.review.folder(), lab::ravine)?;
            let edit = e.review.prepare_history(true)?;
            other.request("conflict", [0.; 2], 1., s.rt.lens.eye.to_array())?;
            rejected(s.install_edit(renderer, edit), "terrain case changed")?;
            // Reuse the same stale reader for a material-only replacement.
            let op = Brush::Grass.draw(e.review.cook(), 3, &[[-7., 0.]], 1.8, 0.4)?;
            let paint = e.review.prepare_edit(&[op])?;
            rejected(s.install_edit(renderer, paint), "terrain case changed")?;
            s.rt.maps.verify_meadow(&s.rt.ground, &s.rt.grass)?;
        } else {
            let op = Brush::Lower.draw(e.review.cook(), 3, &[[32., 0.]], 36., 0.5)?;
            rejected(
                s.install_edit(renderer, e.review.prepare_edit(&[op])?),
                "terrain detail triangle budget",
            )?;
        }
        e.review.reload()?;
        let data = e.review.data();
        if s.rt.weather.water.checkpoint() != &water
            || data.base != base
            || data.undo != undo
            || data.redo != redo
            || s.active_cook().document() != e.review.cook().document()
            || (n != 165 && s.rt.probes.is_none())
        {
            return Err("failed edit replaced the live scene or its saved history".into());
        }
        Ok(())
    }
    pub(super) fn after(&mut self, n: u32, e: &Editor, s: &Stage, elapsed: Duration) -> Result<()> {
        if let Some(trial) = &mut self.rock {
            return trial.after(n, e, s, elapsed);
        }
        let base = e.review.data().base;
        if self.samples.is_some() {
            let action = event(n);
            let editing = matches!(action, 14 | 170);
            if editing == (Some(base) == self.initial)
                || e.review.cook().document() != s.active_cook().document()
                || (action == 10 && e.path.is_empty())
            {
                return Err(format!("unexpected brush state at frame {n}: {}", e.message).into());
            }
            if self.vary_brush && action == 14 {
                if self.edited == Some(base) {
                    return Err("varied brush repeated the previous edit".into());
                }
                self.edited = Some(base);
            }
            if (n < START + CYCLE.len() as u32 || (self.vary_brush && matches!(action, 14 | 20)))
                && matches!(action, 14 | 20 | 170 | 178)
                && self.meadow
            {
                s.rt.maps.verify_meadow(&s.rt.ground, &s.rt.grass)?;
            }
            return Ok(());
        }
        let height =
            s.rt.ground
                .detail
                .height(e.focus)
                .ok_or("focus outside ground")?;
        if self.meadow
            && matches!(
                n,
                176 | 181 | 185 | 188 | 191 | 194 | 196 | 200 | 201 | 202 | 204 | 207..=212
            )
        {
            s.rt.maps.verify_meadow(&s.rt.ground, &s.rt.grass)?;
        }
        let ok = match n {
            10 => !e.path.is_empty() && Some(base) == self.initial,
            14 => {
                self.edited = Some(base);
                Some(base) != self.initial
                    && s.active_cook().document() == e.review.cook().document()
            }
            20 => Some(base) == self.initial,
            23 => Some(base) == self.edited,
            33 => {
                self.preview = Some(height);
                e.after && e.review.pending().count() == 2 && Some(base) == self.edited
            }
            41 => !e.after && height + 0.7 < self.preview.unwrap(),
            45 => e.after && Some(height) == self.preview,
            50 => e.candidate.as_ref().is_some_and(|p| p.keys().len() == 2),
            54 => e.candidate.as_ref().is_some_and(|p| p.keys() == ["t001"]),
            57 => {
                self.adopted = Some(base);
                let doc = s.active_cook().document();
                Some(base) != self.edited
                    && Some(height) == self.preview
                    && doc.layers[2].strokes.len() == 2
                    && doc == e.review.cook().document()
            }
            63 => Some(base) == self.adopted && e.review.folder().join("world").is_dir(),
            88 => e.paused && s.rt.weather.water.stored_m3() > 0.,
            89 => super::verify(e, s)?,
            116 | 165 => {
                (s.rt.weather.water.stored_m3() - s.rt.weather.water.balance().retained_m3()).abs()
                    < 1e-6
            }
            90 | 113 | 118 => s.rt.light == Light::Dynamic && s.rt.probes.is_some(),
            107 => s.rt.light == Light::Fixed,
            115 => Some(base) == self.edited && s.rt.probes.is_some(),
            125..=128 => {
                e.hidden
                    && e.paused
                    && e.mode == Mode::Close
                    && (s.rt.lens.eye.y()
                        - s.rt.ground.detail.height([s.feet.x(), s.feet.z()]).unwrap()
                        - 0.4)
                        .abs()
                        < 1e-4
            }
            124 => e.hidden && e.paused,
            129 => !e.hidden && e.paused,
            132 => e.mode == Mode::Walk && (s.rt.lens.eye.y() - s.feet.y() - 1.55).abs() < 0.001,
            136 => s.rt.weather.sound.enabled == [false; 2],
            138 => s.rt.weather.water.stored_m3() == 0.,
            139 => s.active_cook().document().layers.len() == 4,
            141 => s.active_cook().document().layers[3].locked,
            143 => !s.active_cook().document().layers[3].enabled,
            149 | 161 | 163 => Some(base) == self.adopted,
            152 => s.rt.snapshot.time.solar == HOURS[2].0 * 60 * SECOND,
            154 => !e.path.is_empty() && Some(base) == self.adopted,
            158 => {
                let area = &s.active_cook().document().layers[2]
                    .strokes
                    .last()
                    .unwrap()
                    .area;
                Some(base) != self.adopted
                    && area.points.first().is_some_and(|p| p[1] < -1.)
                    && area.points.last().is_some_and(|p| p[1] > 1.)
            }
            170..=173 | 178 => s.active_cook().surface().query([-7., 0.]).unwrap().cover[3] > 0.95,
            176 | 177 => s.active_cook().surface().query([-7., 0.]).unwrap().cover[3] < 0.05,
            209..=212 if self.alternate.is_some() => {
                let layout =
                    s.rt.ground
                        .scene
                        .meadow
                        .as_ref()
                        .ok_or("lost grass stand")?;
                let changed = n == 209 || n == 211;
                (Some(layout.stands[0].as_str()) == self.alternate) == changed
                    && (Some(base) != self.adopted) == changed
                    && s.rt.grass.active()
                    && s.active_cook().document() == e.review.cook().document()
            }
            182..=208 if self.meadow => {
                let v =
                    s.rt.ground
                        .scene
                        .meadow
                        .as_ref()
                        .ok_or("lost grass overrides")?
                        .at([-7., 0.]);
                match n {
                    185 => v.density.is_some() && v.cogon.is_none(),
                    188 => v.density.is_some() && v.cogon.is_some(),
                    191 | 204 => v.excluded,
                    194 | 196 | 200..=203 => {
                        v.density.is_some() && v.cogon.is_some() && !v.excluded
                    }
                    207 | 208 => Some(base) == self.adopted,
                    _ => true,
                }
            }
            179..=181 | 194 | 196 | 197 => Some(base) == self.adopted,
            184 | 193 | 195 => {
                self.plant_count.map(|count| count + 1) == Some(s.rt.ground.scene.plants.len())
            }
            187 => e.selected.is_some(),
            190..=192 => {
                s.rt.ground
                    .scene
                    .plants
                    .iter()
                    .any(|p| Some(p.id) == e.selected && (p.xz[1] + 0.65).abs() < 0.15)
            }
            160 => {
                // Read the stroke back from disk while its actual mesh is live.
                let reopened = TerrainReview::open(e.review.folder(), lab::ravine)?;
                let restored = reopened.cook().detail(lab::FACE_BUDGET)?;
                let changes = restored.changes_from(&s.rt.ground.detail);
                reopened.data().base == base
                    && changes.shading.is_empty()
                    && changes.samples.is_empty()
                    && changes.collision.is_empty()
                    && changes.drainage.is_empty()
            }
            _ => true,
        };
        if !ok {
            return Err(format!("editor check failed at frame {n}: {}", e.message).into());
        }
        if matches!(
            n,
            10 | 14
                | 20
                | 23
                | 33
                | 41
                | 45
                | 50
                | 54
                | 57
                | 61
                | 90
                | 107
                | 115
                | 118
                | 134
                | 150
                | 154
                | 158
                | 161
                | 170
                | 176
                | 178
                | 179
        ) {
            self.changed.push((n, elapsed.as_secs_f64() * 1e3));
        }
        Ok(())
    }
    pub(super) fn capture(&self, n: u32, all: bool) -> Option<PathBuf> {
        if self.rock.is_some() {
            return (all || outcrops::PHOTOS.contains(&n))
                .then(|| self.root.join(format!("{n:03}.png")));
        }
        if self.samples.is_some() {
            return None;
        }
        (all || matches!(
            n,
            9 | 12
                | 18
                | 29
                | 36
                | 43
                | 53
                | 59
                | 87
                | 103
                | 111
                | 127
                | 132
                | 156
                | 159
                | 161
                | 168
                | 173
                | 177
                | 181
                | 191
                | 194
                | 200
                | 208..=212
        ))
        .then(|| self.root.join(format!("{n:03}.png")))
    }
    pub(super) fn finished(&self, n: u32) -> bool {
        if self.rock.is_some() {
            return n == outcrops::LAST;
        }
        if let Some(count) = self.samples {
            return n == START - 1 + (count + 1) * CYCLE.len() as u32;
        }
        n == if self.alternate.is_some() {
            212
        } else if self.meadow {
            208
        } else if self.plant_count.is_some() {
            197
        } else {
            END
        }
    }
    pub(super) fn finish(self, n: u32, e: &Editor, maps: &Path, vulkan: bool) -> Result<()> {
        let mut reopened = TerrainReview::open(e.review.folder(), lab::ravine)?;
        if let Some(trial) = self.rock {
            let digest = e.review.data().base;
            let assets = reopened.publish_with(Some(maps))?;
            let live = sashiko::landscape::TerrainAsset::open(
                &reopened.folder().join("world"),
                1_600_000,
            )?;
            let field = reopened
                .cook()
                .rocks()
                .ok_or("missing published outcrops")?;
            if n != outcrops::LAST
                || reopened.data().base != digest
                || assets.written != 0
                || live.revision != assets.revision
                || live.document != digest
                || !live
                    .rocks
                    .as_ref()
                    .is_some_and(|f| f.instances == field.instances)
                || !e
                    .review
                    .cook()
                    .rocks()
                    .is_some_and(|f| f.instances == field.instances)
            {
                return Err("reopened rock placements or publication changed".into());
            }
            let summary = serde_json::json!({
                "backend": if vulkan { "vulkan" } else { "d3d12" },
                "frames":n, "source":digest, "published":assets.revision,
                "edits":trial.edits, "instances":field.instances.len(),
                "republished_bytes":assets.bytes
            });
            std::fs::write(
                self.root.join("workflow.json"),
                serde_json::to_vec_pretty(&summary)?,
            )?;
            println!("{}", summary);
            return Ok(());
        }
        if let Some(count) = self.samples {
            if !self.finished(n) || Some(reopened.data().base) != self.initial {
                return Err("incomplete brush benchmark".into());
            }
            let measured: Vec<_> = self
                .timings
                .iter()
                .filter(|sample| sample.cycle != 0)
                .map(|sample| (sample.action, sample.total_ms))
                .collect();
            let mut summary = serde_json::json!({
                "samples": count,
                "backend": if vulkan { "vulkan" } else { "d3d12" },
                "vary_brush": self.vary_brush,
                "initial": self.initial,
                "update_ms": measured,
                "edit_timings": self.timings,
            });
            for (action, name) in [
                (10, "preview"),
                (14, "raise"),
                (20, "undo_raise"),
                (170, "paint"),
                (178, "undo_paint"),
            ] {
                let mut times: Vec<_> = measured
                    .iter()
                    .filter(|v| v.0 == action)
                    .map(|v| v.1)
                    .collect();
                if times.len() != count as usize {
                    return Err("missing brush timings".into());
                }
                times.sort_by(f64::total_cmp);
                let p95 = (times.len() * 95).div_ceil(100) - 1;
                summary["p95_ms"][name] = times[p95].into();
            }
            std::fs::write(
                self.root.join("workflow.json"),
                serde_json::to_vec_pretty(&summary)?,
            )?;
            println!("{}", summary["p95_ms"]);
            return Ok(());
        }
        if !self.finished(n)
            || Some(reopened.data().base) != self.adopted
            || reopened.publish_with(Some(maps))?.written != 0
        {
            return Err("editor check failed to persist the adopted source".into());
        }
        let summary = serde_json::json!({"frames":n,"initial":self.initial,"edited":self.edited,"adopted":self.adopted,"update_ms":self.changed});
        std::fs::write(
            self.root.join("workflow.json"),
            serde_json::to_vec_pretty(&summary)?,
        )?;
        println!("{summary}");
        Ok(())
    }
}
