use super::*;
use std::collections::BTreeSet;

fn next_preset(order: &[usize], current: usize) -> usize {
    let i = order.iter().position(|&value| value == current).unwrap();
    order[(i + 1) % order.len()]
}

fn cycle(i: usize, offset: i32, count: usize) -> usize {
    (i as i32 + offset).rem_euclid(count as i32) as usize
}
fn stamp_text(target: &mut String, value: &str) {
    for c in value.chars() {
        if target.len() + c.len_utf8() > 8192 {
            break;
        }
        if !c.is_control() {
            target.push(c);
        } else if c == '\n' {
            target.push(' ');
        }
    }
}
fn sight(s: &Stage, [x, y]: [f32; 2]) -> Vec3 {
    let [right, up, forward] = s.rt.lens.axes();
    let [w, h] = SIZE;
    let v = forward * camera::FOCAL + right * ((2. * x - w) / h) + up * (1. - 2. * y / h);
    v.normalize_or_zero() * 480.
}
fn point(s: &Stage, pos: [f32; 2], bed: bool) -> Option<[f32; 2]> {
    let ray = sight(s, pos);
    let p = if bed {
        s.rt.ground.detail.bed_ray(s.rt.lens.eye, ray)?
    } else {
        s.rt.ground.ray(s.rt.lens.eye, ray)?
    };
    Some([p.x(), p.z()])
}

impl Editor {
    fn tool_point(&mut self, pos: [f32; 2]) {
        if self
            .path
            .last()
            .is_none_or(|p| (p[0] - pos[0]).hypot(p[1] - pos[1]) > 0.18 * self.radius.max(1.))
        {
            if self.path.len() >= 2 {
                let a = self.path[self.path.len() - 2];
                let b = *self.path.last().unwrap();
                let mid = [(a[0] + pos[0]) * 0.5, (a[1] + pos[1]) * 0.5];
                if (mid[0] - b[0]).hypot(mid[1] - b[1]) < 0.005 * self.radius {
                    self.path.pop();
                }
            }
            self.path.push(pos);
        }
    }
    fn pointer(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        pos: [f32; 2],
        down: bool,
    ) -> Result<()> {
        let panel = s.panel.as_ref().unwrap();
        if down {
            self.path.clear();
            self.typing = false;
            self.composition.clear();
            self.dirty = true;
            if let Some(a) = panel.target(pos) {
                return self.act(s, renderer, a);
            }
            if !panel.canvas(pos) || self.mode != Mode::Edit {
                return Ok(());
            }
            if self.rocks.active && self.rocks.tool == rocks::Tool::Select {
                self.pick_rock(s, sight(s, pos));
                return Ok(());
            }
            let Some(p) = point(s, pos, self.rocks.active) else {
                return Ok(());
            };
            self.focus = p;
            if self.planting.is_some() || self.rocks.active {
                self.tool_point(p);
            } else if self.layers && !self.protect && !self.geology {
                let water = &s.rt.weather.water;
                let map = water.map();
                let i = map.index(p).ok_or("水系の範囲外です")?;
                let c = &map.cells()[i];
                let wet = water
                    .soil_water()
                    .nth(i)
                    .ok_or("水分を取得できません")?
                    .saturation;
                let (_, depth) =
                    s.rt.ground
                        .contact(p, water.ponds())
                        .ok_or("地形の範囲外です")?;
                let protection = s.active_cook().protection(p).unwrap_or_default();
                self.message = format!(
                    "地点 {:.1}, {:.1} m    傾斜 {:.1}°    飽和 {:.0}%    集水 {:.0} m²    水深 {:.1} mm    保護 {:.0}%",
                    p[0],
                    p[1],
                    c.slope.atan().to_degrees(),
                    wet * 100.,
                    c.catchment_m2,
                    depth * 1000.,
                    protection * 100.
                );
            } else if self.review_tab {
                self.message = "依頼する場所を選択しました".to_owned();
            } else {
                self.tool_point(p);
            }
        } else if !self.path.is_empty() {
            if panel.canvas(pos)
                && let Some(p) = point(s, pos, self.rocks.active)
            {
                self.tool_point(p);
            }
            if self.rocks.active {
                let points = std::mem::take(&mut self.path);
                return self.rock_path(s, renderer, points);
            }
            if let Some(tool) = self.planting {
                let path = std::mem::take(&mut self.path);
                return self.plant_action(s, renderer, tool, &path);
            }
            self.draft = std::mem::take(&mut self.path);
            if let Err(err) = self.draw_draft(s, renderer) {
                return Err(
                    format!("{err}  ・  軌跡を保持しました。再読込後 Ctrl+Enter で再適用").into(),
                );
            }
            self.message = format!("{}を適用  ・  元に戻す  Ctrl + Z", self.brush.name());
        }
        Ok(())
    }

    fn draw_draft(&mut self, s: &mut Stage, renderer: &mut WindowRenderer) -> Result<()> {
        if self.review_tab || self.comparison.is_some() {
            return Err("直接編集に戻ってください".into());
        }
        let mut ops = Vec::new();
        let mut start = 0;
        loop {
            let end = (start + 4096).min(self.draft.len());
            let mut op = self.brush.draw(
                self.review.cook(),
                self.layer,
                &self.draft[start..end],
                self.radius,
                self.power,
            )?;
            if let TerrainOperation::Draw { stroke, .. } = &mut op {
                stroke.id = stroke
                    .id
                    .checked_add(ops.len() as u64)
                    .ok_or("stroke overflow")?;
                if self.protect {
                    stroke.effect = sashiko_world_cook::terrain::TerrainEffect::Protect {
                        value: self.strength,
                    };
                } else if self.geology {
                    stroke.effect = sashiko_world_cook::terrain::TerrainEffect::Soil {
                        depth: self.power,
                        hardness: self.strength,
                        permeability: self.feather,
                    };
                } else if self.brush == Brush::Grass {
                    use sashiko_world_cook::terrain::TerrainEffect;
                    stroke.effect = TerrainEffect::GroundCover {
                        style: self
                            .review
                            .cook()
                            .document()
                            .palette
                            .get(self.style)
                            .map(|m| m.id.clone()),
                        strength: self.strength,
                    };
                    stroke.area.core = 1. - self.feather;
                }
            }
            ops.push(op);
            if end == self.draft.len() {
                break;
            }
            start = end - 1;
        }
        s.install_edit(renderer, self.review.prepare_edit(&ops)?)?;
        self.committed();
        self.draft.clear();
        Ok(())
    }
    fn motion(&mut self, s: &mut Stage, i: &mut Controls) {
        let [dx, dy] = std::mem::take(&mut i.look);
        if self.typing {
            return;
        }
        let lens = &mut s.rt.lens;
        lens.yaw += 0.003 * dx;
        lens.pitch = (lens.pitch - 0.003 * dy).clamp(-1.55, 1.55);
        let [a, d, w, b, q, e, fast] = i.moves.map(|k| u8::from(k) as f32);
        let [right, _, forward] = lens.axes();
        let stride = match self.mode {
            Mode::Close => 0.48 + fast * 0.9,
            Mode::Walk => 2.5 + fast * 3.,
            _ => 5. + fast * 18.,
        } / 60.;
        let grid = s.rt.ground.detail.base().grid();
        let [lo, hi] = grid.bounds();
        let edge = grid.spacing();
        if self.mode.grounded() {
            let delta =
                (right * (d - a) + Vec3::Y.cross(right) * (w - b)).normalize_or_zero() * stride;
            let p = s.rt.ground.walk(s.feet, delta);
            if (lo[0] + edge..hi[0] - edge).contains(&p.x())
                && (lo[1] + edge..hi[1] - edge).contains(&p.z())
            {
                if !self.paused || self.step {
                    s.rt.weather.walk(s.feet, p);
                }
                s.feet = p;
            }
            self.mode.follow(s);
        } else {
            let delta =
                (right * (d - a) + forward * (w - b) + Vec3::Y * (e - q)).normalize_or_zero();
            let p = lens.eye + delta * stride;
            let x = p.x().clamp(lo[0] + edge, hi[0] - edge);
            let z = p.z().clamp(lo[1] + edge, hi[1] - edge);
            let Some(y) = s.rt.ground.detail.height([x, z]) else {
                return;
            };
            let floor = y + 0.18;
            let target = Vec3::new(x, p.y().min(250.).max(floor), z);
            lens.eye = if self.mode == Mode::Fly {
                s.rt.ground.camera_position(lens.eye, target, 0.09)
            } else {
                target
            };
        }
    }
    fn key(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        key: KeyCode,
        ctrl: bool,
    ) -> Result<()> {
        use KeyCode::*;
        if self.typing {
            match key {
                Escape | Enter | NumpadEnter if self.composition.is_empty() => self.typing = false,
                Backspace if self.composition.is_empty() => {
                    self.text.pop();
                }
                KeyV if ctrl => {
                    let value = clipboard_win::get_clipboard_string()
                        .map_err(|_| "クリップボードを読めません")?;
                    stamp_text(&mut self.text, &value);
                }
                _ => (),
            }
            self.dirty = true;
            return Ok(());
        }
        let action = match key {
            Escape => {
                if !self.path.is_empty() {
                    self.path.clear();
                } else if self.hidden {
                    self.hidden = false;
                    self.dirty = true;
                } else {
                    self.exit = true;
                }
                return Ok(());
            }
            Enter if ctrl && !self.draft.is_empty() => return self.draw_draft(s, renderer),
            KeyS if ctrl => Action::Publish,
            KeyI => Action::Outcrops,
            KeyM if ctrl => Action::Layers,
            KeyZ if ctrl => Action::History(false),
            KeyY if ctrl => Action::History(true),
            KeyY if other_season(&s.rt.ground.scene).is_some() => Action::SwitchSeason,
            Tab => Action::Hide,
            Space => Action::Pause,
            KeyN => Action::Step,
            KeyF => Action::Mode(Mode::Fly),
            KeyG => Action::Mode(Mode::Walk),
            KeyH => Action::Mode(Mode::Close),
            KeyB => Action::Mode(Mode::Edit),
            KeyR => Action::Rain(next_preset(&RAIN_ORDER, self.rain)),
            KeyT => Action::Sun(next_preset(&HOUR_ORDER, self.hour)),
            KeyV => Action::Wind((self.wind + 1) % 3),
            KeyL => Action::Light(match self.light {
                Light::Ibl => Light::Dynamic,
                Light::Dynamic => Light::Fixed,
                Light::Fixed => Light::Ibl,
            }),
            KeyC => Action::Review(!self.review_tab),
            KeyM => Action::Camera(10),
            KeyJ => Action::Camera(11),
            F1 => Action::Camera(12),
            F2 => Action::Camera(13),
            F3 => Action::Camera(14),
            F4 => Action::Camera(15),
            F5 => Action::Camera(16),
            Digit1 => Action::Camera(0),
            Digit7 => Action::Camera(6),
            Digit8 => Action::Camera(7),
            Digit9 => Action::Camera(8),
            Digit0 => Action::Camera(9),
            Digit2 => Action::Camera(1),
            Digit3 => Action::Camera(2),
            Digit4 => Action::Camera(3),
            Digit5 => Action::Camera(4),
            Digit6 => Action::Camera(5),
            _ => return Ok(()),
        };
        self.act(s, renderer, action)
    }
    pub(super) fn input(
        &mut self,
        i: &mut Controls,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        scripted: bool,
    ) -> Result<()> {
        let scale = SIZE[0] / s.rt.extent[0] as f32;
        let logical = |p: [f32; 2]| p.map(|x| x * scale);
        if self.path.is_empty()
            && !self.typing
            && (self.last_poll.elapsed() >= Duration::from_millis(500) || scripted)
        {
            self.last_poll = Instant::now();
            if !scripted
                && self.comparison.is_none()
                && s.rt.models.as_ref().is_some_and(|m| m.is_project())
            {
                let file = library_root(&s.map_root).join("library.json");
                let stamp = std::fs::metadata(file).and_then(|m| m.modified()).ok();
                if self.library_stamp.is_some()
                    && stamp != self.library_stamp
                    && !plant_ids(&s.rt.ground.scene).is_empty()
                {
                    let result = s
                        .replace_with(renderer, self.review.cook().clone(), None, || Ok(()))
                        .map(|()| {
                            self.message = "植生素材を配置済みの個体に反映しました".into();
                            self.published = None;
                            self.dirty = true;
                        });
                    self.report(result, scripted)?;
                }
                self.library_stamp = stamp;
            }
            let result = match self.review.poll() {
                Ok(true) => self.inbox(),
                Ok(false) => Ok(()),
                Err(e) => Err(e.into()),
            };
            self.report(result, scripted)?;
        }
        if self.path.is_empty()
            && !self.typing
            && self.comparison.is_none()
            && self.regeneration.as_ref().is_some_and(Regeneration::ready)
        {
            let result = self.finish_regeneration(s, renderer);
            self.report(result, scripted)?;
        }
        self.motion(s, i);
        for event in i.events.drain(..) {
            let result = match event {
                Input::Pointer(p, down) => self.pointer(s, renderer, logical(p), down),
                Input::Key(k, ctrl) => self.key(s, renderer, k, ctrl),
                Input::Text(t) if self.typing => {
                    stamp_text(&mut self.text, &t);
                    self.dirty = true;
                    Ok(())
                }
                Input::Composition(t) if self.typing => {
                    self.composition = t;
                    self.dirty = true;
                    Ok(())
                }
                Input::Blur => {
                    self.typing = false;
                    self.composition.clear();
                    self.path.clear();
                    self.dirty = true;
                    Ok(())
                }
                _ => Ok(()),
            };
            self.report(result, scripted)?;
        }
        let pos = logical(i.cursor);
        let panel = s.panel.as_mut().unwrap();
        self.dirty |= panel.hover(pos);
        let canvas = panel.canvas(pos);
        let wheel = std::mem::take(&mut i.scroll);
        if wheel != 0. && self.mode == Mode::Edit && !self.typing {
            self.radius = (self.radius * 1.12f32.powf(wheel)).clamp(0.5, 36.);
            self.dirty = true;
        }
        self.aim = if self.mode == Mode::Edit && canvas && !self.hidden && !self.typing {
            point(s, pos, self.rocks.active)
        } else {
            None
        };
        if !self.path.is_empty()
            && let Some(p) = self.aim
        {
            self.tool_point(p);
        }
        Ok(())
    }
    pub(super) fn report(&mut self, result: Result<()>, scripted: bool) -> Result<()> {
        if let Err(e) = result {
            if scripted {
                return Err(e);
            }
            eprintln!("Terrain Lab: {e}");
            self.message = e.to_string();
            self.dirty = true;
        }
        Ok(())
    }

    fn apply(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        op: TerrainOperation,
    ) -> Result<()> {
        s.install_edit(renderer, self.review.prepare_edit(&[op])?)?;
        self.committed();
        Ok(())
    }
    pub(super) fn committed(&mut self) {
        self.sync = true;
        self.candidate = None;
        self.after = false;
        self.part = 0;
        self.dirty = true;
        self.path.clear();
    }
    pub(super) fn inbox(&mut self) -> Result<()> {
        self.committed();
        let key = self.review.pending().next().map(str::to_owned);
        if let Some(key) = key {
            self.review_tab = true;
            self.rocks.active = false;
            self.hidden = false;
            self.focus = self.review.data().requests[&key].at;
            self.message = format!(
                "{} 件の提案  ・  選択した案を比較中",
                self.review.pending().count()
            );
            self.select(true)?;
        }
        Ok(())
    }
    pub(super) fn current(&self) -> Option<&str> {
        self.review.pending().nth(self.part)
    }
    fn select(&mut self, only: bool) -> Result<()> {
        let key = self.current().ok_or("採否を選べる案がありません")?;
        let mut keys = BTreeSet::new();
        if !only && let Some(c) = &self.candidate {
            keys.extend(c.keys().iter().cloned());
        }
        if keys.remove(key) {
            for k in &keys {
                if self
                    .review
                    .data()
                    .with_dependencies(k)?
                    .iter()
                    .any(|dep| dep == key)
                {
                    return Err("選択中の別の案に必要です".into());
                }
            }
        } else {
            keys.extend(self.review.data().with_dependencies(key)?);
        }
        self.candidate = if keys.is_empty() {
            None
        } else {
            Some(self.review.preview(&keys.into_iter().collect::<Vec<_>>())?)
        };
        self.after = self.candidate.is_some();
        self.sync = true;
        Ok(())
    }
    fn act(&mut self, s: &mut Stage, renderer: &mut WindowRenderer, a: Action) -> Result<()> {
        use Action::*;
        self.dirty = true;
        self.path.clear();
        self.typing = false;
        if self.comparison.is_some()
            && matches!(
                a,
                History(_)
                    | SwitchSeason
                    | Reset
                    | Step
                    | Add
                    | Lock
                    | Enable
                    | Seed
                    | Erode
                    | Sun(_)
                    | Rain(_)
                    | Wind(_)
                    | Pause
            )
        {
            return Err("変更前に戻してから操作してください".into());
        }
        match a {
            Hide => self.hidden = !self.hidden,
            Outcrops => {
                if self.comparison.is_some() {
                    return Err("比較を終了してください".into());
                }
                self.rocks.active = !self.rocks.active;
                self.layers = false;
                self.review_tab = false;
                self.planting = None;
                self.geology = false;
                self.protect = false;
                self.survey = 0;
                self.mode = super::Mode::Edit;
                self.message = if self.rocks.active {
                    self.rocks.hint()
                } else {
                    "地形ブラシ"
                }
                .into();
            }
            Stone(command) => self.rock_command(s, renderer, command)?,
            SwitchSeason => {
                let mut doc = self.review.cook().document().clone();
                let next = other_season(&doc.scene).ok_or("主群落にススキを指定してください")?;
                set_stand(&mut doc.scene, 0, next.into());
                s.install_edit(renderer, self.review.prepare_replace(doc)?)?;
                self.committed();
                if let Some(next) = other_season(&s.rt.ground.scene) {
                    self.message = season_hint(next);
                }
            }
            Mode(m) => {
                if m.grounded() {
                    s.feet =
                        s.rt.ground
                            .feet_below(s.rt.lens.eye, 512.)
                            .ok_or("no walk surface under camera")?;
                    m.follow(s);
                    s.rt.lens.pitch = if m == super::Mode::Close {
                        s.rt.lens.pitch.min(-0.76)
                    } else {
                        s.rt.lens.pitch.max(-0.32)
                    };
                    self.cut = true;
                }
                self.mode = m;
            }
            Camera(n) => {
                s.rt.lens = camera_at(n, &s.rt.ground);
                if self.mode.grounded() {
                    self.mode = super::Mode::Fly;
                }
                self.cut = true;
            }
            Plants => {
                if self.comparison.is_some()
                    || !s.rt.models.as_ref().is_some_and(|m| m.is_project())
                {
                    return Err("通常の地形エディタで植生を編集してください".into());
                }
                self.rocks.active = false;
                self.planting = if self.planting.is_some() {
                    None
                } else {
                    Some(0)
                };
                self.layers = false;
                self.review_tab = false;
                self.mode = super::Mode::Edit;
            }
            PlantTool(tool) => {
                self.planting = Some(tool);
                self.mode = super::Mode::Edit;
            }
            PlantSetting(i, dir) => {
                let k = 1.25_f32.powi(i32::from(dir));
                let step = |v: u8| (v as i16 + i16::from(dir) * 5).clamp(0, 100) as u8;
                let p = &mut self.plant;
                match i {
                    6 => {
                        self.grass_density = step(self.grass_density);
                        self.planting = Some(5);
                    }
                    7 => {
                        self.grass_cogon = step(self.grass_cogon);
                        self.planting = Some(6);
                    }
                    8 => self.grass_slot = (self.grass_slot as i8 + dir).rem_euclid(3) as usize,
                    0 => self.radius = (self.radius * k).clamp(0.5, 36.),
                    1 => p.density = (p.density * k).clamp(0.05, 10.),
                    2 => p.spacing = (p.spacing * k).clamp(0.02, 15.),
                    3 => p.min = (p.min * k).clamp(0.02, p.max),
                    4 => p.max = (p.max * k).clamp(p.min, 10.),
                    _ => p.seed = p.seed.wrapping_add_signed(i64::from(dir)),
                }
            }
            PlantAdjust(change) => self.adjust_plant(s, renderer, change, None)?,
            Map => {
                self.survey = (self.survey + 1) % 6;
            }
            Layers => {
                self.rocks.active = false;
                self.planting = None;
                self.survey = 0;
                self.layers = !self.layers;
                self.mode = super::Mode::Edit;
                self.protect = false;
                self.geology = false;
                self.review_tab = false;
                self.after = false;
                self.sync = true;
            }
            Pick(id) => {
                self.layer = id;
                self.node = 0;
            }
            Node(d) => self.node = self.node.saturating_add_signed(d as isize),
            Inspect => {
                self.protect = false;
                self.geology = false;
                self.mode = super::Mode::Edit;
            }
            Protect | Geology => {
                self.protect = a == Protect;
                self.geology = a == Geology;
                self.mode = super::Mode::Edit;
                self.brush = Brush::Raise;
            }
            Library => {
                if self.comparison.is_some() {
                    return Err("比較を終了してください".into());
                }
                use sashiko_world_cook::terrain::TerrainEffect;
                let used = self
                    .review
                    .cook()
                    .document()
                    .layers
                    .iter()
                    .flat_map(|l| &l.strokes)
                    .filter_map(|stroke| match &stroke.effect {
                        TerrainEffect::GroundCover {
                            style: Some(id), ..
                        } => Some(id),
                        _ => None,
                    })
                    .collect::<BTreeSet<_>>();
                let path = s.map_root.parent().ok_or("素材フォルダがありません")?;
                let script = std::env::var_os("SASHIKO_TERRAIN_LIBRARY")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| path.join("terrain_library.py"));
                if !script.is_file() {
                    return Err("プロジェクトの terrain edit から素材を開いてください".into());
                }
                std::process::Command::new("python")
                    .arg("-B")
                    .arg(script)
                    .arg(&s.map_root)
                    .args(used)
                    .status()?
                    .success()
                    .then_some(())
                    .ok_or("素材の更新に失敗しました")?;
                let pick = s.map_root.join("picked.json");
                if pick.is_file() {
                    let key: String = serde_json::from_slice(&std::fs::read(&pick)?)?;
                    if !s.rt.models.as_ref().is_some_and(|m| m.is_project()) {
                        return Err("植生を表示した状態で素材を選択してください".into());
                    }
                    let library = asset_library(&s.map_root)?;
                    let record = library.get(&key)?;
                    if record.kind == "grass-reference" {
                        return Err("単株は植生スタジオで群落にしてから配置してください".into());
                    }
                    if record.kind == "grass-stand" {
                        let mut doc = self.review.cook().document().clone();
                        set_stand(&mut doc.scene, self.grass_slot, key);
                        for id in stand_ids(&doc.scene) {
                            if library.get(id)?.kind != "grass-stand" {
                                return Err("草地の群落を選択してください".into());
                            }
                        }
                        if &doc != self.review.cook().document() {
                            s.install_edit(renderer, self.review.prepare_replace(doc)?)?;
                            self.committed();
                        }
                        self.planting = Some(5);
                        self.layers = false;
                        self.review_tab = false;
                        self.message = "立体草の群落を適用しました".into();
                        return Ok(());
                    }
                    self.plant.asset = key;
                    self.plant.trunk = record.trunk;
                    self.plant.spacing = if record.trunk > 0. { 2.5 } else { 0.22 };
                    self.plant.density = if record.trunk > 0. { 0.16 } else { 3. };
                    self.planting = Some(0);
                    self.layers = false;
                    self.review_tab = false;
                    self.message = "植生を選択しました".to_owned();
                    return Ok(());
                }
                let mut doc = self.review.cook().document().clone();
                let base = s.map_root.join("substrate.json");
                if base.is_file() {
                    let selection: [String; 3] = serde_json::from_slice(&std::fs::read(base)?)?;
                    if doc.substrate.is_some() || selection != ["soil", "gravel", "stone"] {
                        doc.substrate = Some(selection);
                    }
                }
                doc.palette =
                    serde_json::from_slice(&std::fs::read(s.map_root.join("palette.json"))?)?;
                if &doc != self.review.cook().document() {
                    s.install_edit(renderer, self.review.prepare_replace(doc)?)?;
                    self.committed();
                    self.message = "素材を反映しました".to_owned();
                }
            }
            Order(_) | Duplicate | Delete | Rename | Opacity(_) | Mask | NodeMove | NodeWidth
            | NodeHeight(_) | NodeDepth => {
                if self.comparison.is_some() {
                    return Err("比較を終了してください".into());
                }
                self.manage(s, renderer, a)?;
            }
            Tool(b) => {
                self.rocks.active = false;
                self.planting = None;
                self.survey = 0;
                self.protect = false;
                self.geology = false;
                self.layers = false;
                self.brush = b;
                self.mode = super::Mode::Edit;
            }
            Style(i) => self.style = i,
            Strength(d) => self.strength = (self.strength + d as f32 * 0.1).clamp(0.1, 1.),
            Feather(d) => self.feather = (self.feather + d as f32 * 0.1).clamp(0., 1.),
            Radius(d) => self.radius = (self.radius * 1.25f32.powi(i32::from(d))).clamp(0.5, 36.),
            Power(d) => self.power = (self.power + f32::from(d) * 0.1).clamp(0.1, 5.),
            Add | Enable | Lock | Layer(_) | Seed | Erode => self.layer_action(s, renderer, a)?,
            Sun(j) => {
                self.hour = j;
                self.refresh = true;
                self.cut = true;
            }
            Rain(j) | Wind(j) => {
                if matches!(a, Rain(_)) {
                    self.rain = j;
                } else {
                    self.wind = j;
                }
                s.env = self.climate()?;
                self.refresh = true;
            }
            Sound(j) => {
                if j == 2 {
                    s.rt.weather.sound.grass_enabled ^= true;
                } else {
                    s.rt.weather.sound.enabled[j] ^= true;
                }
                self.refresh = true;
            }
            Pause => self.paused = !self.paused,
            Step => {
                self.paused = true;
                self.step = true;
            }
            Reset => {
                s.rt.weather.reset();
                s.rt.grass.motion.clear();
                self.rain = 0;
                s.env = self.climate()?;
                self.refresh = true;
            }
            Light(light) => self.light = light,
            History(redo) => {
                s.install_edit(renderer, self.review.prepare_history(redo)?)?;
                self.committed();
                self.message = if redo {
                    "やり直しました"
                } else {
                    "元に戻しました"
                }
                .to_owned();
            }
            Reload => {
                self.review.reload()?;
                self.message = "再読込しました".to_owned();
                self.inbox()?;
            }
            Publish => {
                if self.after || s.active_cook().document() != self.review.cook().document() {
                    return Err("提案を採用するか元の地形に戻してから保存してください".into());
                }
                let snapshot = super::water::Saved::capture(self, s);
                let saved = self.review.publish_with(Some(&s.map_root))?;
                self.published = Some((self.review.data().base, None));
                snapshot
                    .save(&self.review)
                    .map_err(|err| format!("地形は保存済みです。水の保存に失敗しました。{err}"))?;
                self.published = Some((self.review.data().base, Some(s.rt.weather.water.time())));
                self.message = format!(
                    "地形 {} と水の状態を保存  ・  {} ファイル更新",
                    &saved.revision.to_string()[..8],
                    saved.written + 1
                );
            }
            Review(on) => {
                self.rocks.active = false;
                self.planting = None;
                self.survey = 0;
                self.protect = false;
                self.geology = false;
                self.layers = false;
                self.review_tab = on;
                self.after = on && self.candidate.is_some();
                self.sync = true;
                self.mode = super::Mode::Edit;
            }
            StartText => self.typing = true,
            Request => {
                let key = self.review.request(
                    &self.text,
                    self.focus,
                    self.radius,
                    s.rt.lens.eye.to_array(),
                )?;
                self.message = format!("{key} を作成  ・  「指示をコピー」でチャットに渡せます");
                self.last_request = Some(key);
                self.text.clear();
                self.candidate = None;
                self.after = false;
                self.sync = true;
            }
            Copy => {
                let key = self
                    .last_request
                    .as_ref()
                    .ok_or("先に依頼を作成してください")?;
                let prompt = self.review.prompt(key)?;
                clipboard_win::set_clipboard_string(&prompt).map_err(|_| "コピーできません")?;
                self.message =
                    format!("{key} をコピーしました  ・  Codex のチャットに貼り付けてください");
            }
            Part(d) => {
                let n = self.review.pending().count();
                if n != 0 {
                    self.part = cycle(self.part, d, n);
                }
            }
            Select => self.select(false)?,
            Focus => {
                let key = self.current().ok_or("案がありません")?;
                let r = &self.review.data().requests[key];
                let [x, z] = r.at;
                self.focus = r.at;
                let y = s
                    .active_cook()
                    .surface()
                    .height([x, z])
                    .ok_or("選択範囲が地形外です")?;
                let h = (r.radius * 1.8).clamp(3., 150.);
                s.rt.lens = Lens::look([x, h + y, z + h], [x, y, z]);
                self.mode = super::Mode::Edit;
                self.cut = true;
            }
            Compare(after) => {
                if after && self.candidate.is_none() {
                    self.select(true)?;
                }
                self.after = after;
                self.sync = true;
            }
            Accept => {
                if !self.after
                    || self.sync
                    || self
                        .candidate
                        .as_ref()
                        .is_none_or(|p| p.cook().document() != s.active_cook().document())
                {
                    return Err("選んだ案を表示してから採用してください".into());
                }
                let candidate = self.candidate.take().ok_or("案を選んでください")?;
                self.after = false;
                self.sync = true;
                let n = candidate.keys().len();
                self.review.accept(candidate)?;
                self.comparison = None;
                self.committed();
                self.message = format!("{n} 件を採用  ・  残りの案は元の版に記録");
            }
            Reject(rework) => {
                let key = self.current().ok_or("案がありません")?.to_owned();
                self.review.reject(&key, rework)?;
                self.last_request = Some(key);
                self.message = if rework {
                    "再提案を依頼できます"
                } else {
                    "見送りました"
                }
                .to_owned();
                self.inbox()?;
            }
        }
        Ok(())
    }
    fn finish_regeneration(&mut self, s: &mut Stage, renderer: &mut WindowRenderer) -> Result<()> {
        let job = self.regeneration.take().ok_or("再生成がありません")?;
        self.dirty = true;
        let Some(edit) = job.finish(&mut self.review)? else {
            self.message = "編集が進んだので古い再生成結果を破棄しました".to_owned();
            return Ok(());
        };
        s.install_edit(renderer, edit)?;
        self.committed();
        self.message = "地形を再生成しました".to_owned();
        Ok(())
    }
    fn layer_action(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        a: Action,
    ) -> Result<()> {
        let doc = self.review.cook().document();
        let layers = &doc.layers;
        if a == Action::Add {
            let layer = layers
                .iter()
                .map(|l| l.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or("層の上限です")?;
            self.apply(
                s,
                renderer,
                TerrainOperation::Add {
                    layer,
                    name: format!("編集 {layer}"),
                },
            )?;
            self.layer = layer;
        } else if matches!(a, Action::Seed | Action::Erode) {
            let mut doc = doc.clone();
            let recipe = &mut doc.recipe;
            if a == Action::Seed {
                recipe.seed = recipe.seed.wrapping_add(1);
            } else {
                recipe.erosion.steps = if recipe.erosion.steps > 0 { 0 } else { 10 };
            }
            if self.regeneration.is_some() {
                return Err("再生成中です。完了後にもう一度選んでください".into());
            }
            self.regeneration = Some(self.review.regenerate(doc)?);
            self.message =
                "地形を再生成中です。別の編集を確定すると新しい編集を優先します".to_owned();
        } else {
            let index = layers
                .iter()
                .position(|l| l.id == self.layer)
                .ok_or("層を追加してください")?;
            let item = &layers[index];
            let layer = item.id;
            match a {
                Action::Layer(d) => self.layer = layers[cycle(index, d, layers.len())].id,
                Action::Lock => self.apply(
                    s,
                    renderer,
                    TerrainOperation::Lock {
                        layer,
                        locked: !item.locked,
                    },
                )?,
                Action::Enable => self.apply(
                    s,
                    renderer,
                    TerrainOperation::Enable {
                        layer,
                        enabled: !item.enabled,
                    },
                )?,
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}

impl Editor {
    fn manage(&mut self, s: &mut Stage, renderer: &mut WindowRenderer, a: Action) -> Result<()> {
        use sashiko_world_cook::terrain::{
            BrushPath, TerrainEffect as Effect, TerrainOperation as Op,
        };
        let doc = self.review.cook().document();
        let layer = self.layer;
        let index = doc
            .layers
            .iter()
            .position(|l| l.id == layer)
            .ok_or("層を選択してください")?;
        let l = &doc.layers[index];
        let op = match a {
            Action::Order(d) => Op::Move {
                layer,
                index: index
                    .saturating_add_signed(d as isize)
                    .min(doc.layers.len() - 1),
            },
            Action::Duplicate => Op::Duplicate {
                layer,
                copy: doc
                    .layers
                    .iter()
                    .map(|l| l.id)
                    .max()
                    .unwrap()
                    .checked_add(1)
                    .ok_or("ID上限")?,
                name: format!("{} のコピー", l.name),
            },
            Action::Delete => Op::Delete { layer },
            Action::Rename => Op::Rename {
                layer,
                name: clipboard_win::get_clipboard_string()
                    .map_err(|_| "新しい名前をコピーしてください")?
                    .trim()
                    .to_owned(),
            },
            Action::Opacity(d) => Op::Opacity {
                layer,
                value: (l.opacity + d as f32 * 0.1).clamp(0., 1.),
            },
            Action::Mask => Op::Mask {
                layer,
                mask: l
                    .mask
                    .is_none()
                    .then(|| BrushPath::circle(self.focus, self.radius)),
            },
            _ => {
                let (stroke, k) = l
                    .strokes
                    .iter()
                    .filter(|s| matches!(s.effect, Effect::Road { .. } | Effect::River { .. }))
                    .flat_map(|s| (0..s.area.points.len()).map(move |k| (s, k)))
                    .nth(self.node)
                    .ok_or("道または川の制御点を選択してください")?;
                let mut stroke = stroke.clone();
                match a {
                    Action::NodeMove => stroke.area.points[k] = self.focus,
                    Action::NodeWidth => stroke.area.radius = self.radius,
                    Action::NodeHeight(v) => match &mut stroke.effect {
                        Effect::Road {
                            elevations: levels, ..
                        }
                        | Effect::River { levels, .. } => levels[k] += self.power * v as f32,
                        _ => unreachable!(),
                    },
                    Action::NodeDepth => {
                        if let Effect::River { depth, .. } = &mut stroke.effect {
                            use sashiko_world_cook::terrain::RiverProfile;
                            match depth {
                                RiverProfile::Constant(d) => *d = self.power,
                                RiverProfile::Knots(values) => values[k] = self.power,
                            }
                        } else {
                            return Err("川の制御点を選択してください".into());
                        }
                    }
                    _ => unreachable!(),
                }
                Op::Replace { layer, stroke }
            }
        };
        self.apply(s, renderer, op)
    }
}

fn library_root(maps: &Path) -> PathBuf {
    std::env::var_os("SASHIKO_TERRAIN_MATERIALS")
        .map(PathBuf::from)
        .unwrap_or_else(|| maps.parent().unwrap_or(maps).join("materials"))
}
fn asset_library(maps: &Path) -> Result<sashiko_asset_library::Library> {
    Ok(sashiko_asset_library::Library::open(&library_root(maps))?)
}
impl Editor {
    fn plant_action(
        &mut self,
        s: &mut Stage,
        r: &mut WindowRenderer,
        tool: u8,
        path: &[[f32; 2]],
    ) -> Result<()> {
        use sashiko_world_cook::terrain::planting::distance;
        let cook = self.review.cook();
        if tool >= 5 {
            use sashiko::terrain::{GrassPaint::*, GrassStroke};
            let mut doc = cook.document().clone();
            let Some(layout) = doc.scene.meadow.as_mut() else {
                return Err("素材ライブラリから群落を選択してください".into());
            };
            let paint = match tool {
                5 => Density(Some(self.grass_density)),
                6 => Cogon(Some(self.grass_cogon)),
                7 => Exclude(true),
                8 => Density(None),
                9 => Cogon(None),
                10 => Exclude(false),
                _ => Reset,
            };
            for chunk in path.chunks(4096) {
                layout.strokes.push(GrassStroke {
                    path: chunk.to_vec(),
                    radius: self.radius,
                    paint,
                });
            }
            s.install_edit(r, self.review.prepare_replace(doc)?)?;
            self.committed();
            self.message = "立体草の指定を更新しました   ・   元に戻す Ctrl + Z".into();
            return Ok(());
        }
        if tool == 3 {
            self.selected = cook
                .document()
                .scene
                .plants
                .iter()
                .filter(|p| distance(path[0], p.xz) < self.radius)
                .min_by(|a, b| distance(path[0], a.xz).total_cmp(&distance(path[0], b.xz)))
                .map(|p| p.id);
            self.dirty = true;
            return Ok(());
        }
        if tool == 4 {
            return self.adjust_plant(s, r, 0, Some(path[0]));
        }
        let doc = self
            .plant
            .stamp(cook, path, self.radius, tool == 1, tool == 2)?;
        if &doc != cook.document() {
            s.install_edit(r, self.review.prepare_replace(doc)?)?;
            self.committed();
            self.message = "植生レイヤーを更新しました".to_owned();
        }
        Ok(())
    }
    fn adjust_plant(
        &mut self,
        s: &mut Stage,
        r: &mut WindowRenderer,
        change: i8,
        position: Option<[f32; 2]>,
    ) -> Result<()> {
        let mut doc = self.review.cook().document().clone();
        let p = doc
            .scene
            .plants
            .iter_mut()
            .find(|p| Some(p.id) == self.selected)
            .ok_or("先に個体を選択してください")?;
        let allowed = |xz| self.review.cook().protection(xz).unwrap_or(1.) <= 0.;
        if !allowed(p.xz) {
            return Err("保護範囲内です".into());
        }
        match change {
            -1 | 1 => p.yaw += f32::from(change) * 0.2617994,
            -2 | 2 => {
                p.scale = (p.scale * 1.12_f32.powi(i32::from(change.signum()))).clamp(0.02, 10.)
            }
            3 if !self.plant.asset.is_empty() => {
                p.asset.clone_from(&self.plant.asset);
                p.trunk = self.plant.trunk;
            }
            4 => {
                doc.scene.plants.retain(|a| Some(a.id) != self.selected);
            }
            0 if position.is_some_and(|xz| {
                allowed(xz) && s.rt.ground.query(xz).is_some_and(|q| q.river_depth <= 0.)
            }) =>
            {
                p.xz = position.unwrap()
            }
            _ => return Err("素材または移動先を確認してください".into()),
        }
        if let Some(selected) = doc
            .scene
            .plants
            .iter()
            .find(|p| Some(p.id) == self.selected)
            && doc.scene.plants.iter().any(|other| {
                other.id != selected.id
                    && sashiko_world_cook::terrain::planting::distance(selected.xz, other.xz)
                        < other.scale * other.trunk + selected.scale * selected.trunk
            })
            && !matches!(change, 1 | -1)
        {
            return Err("幹が別の個体と重なります".into());
        }
        s.install_edit(r, self.review.prepare_replace(doc)?)?;
        if change == 4 {
            self.selected = None;
        }
        self.committed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cycle_in_time_order_and_keep_saved_indices() {
        let mut hour = 0;
        for minute in [390, 585, 910, 990, 1320] {
            assert_eq!(HOURS[hour].0, minute);
            hour = next_preset(&HOUR_ORDER, hour);
        }
        assert_eq!(hour, 0);
        assert_eq!(HOURS[2], (990, "16:30"));
        assert_eq!(HOURS[NIGHT_HOUR], (1320, "22:00"));
        assert_eq!(HOURS[BACKLIGHT_HOUR], (910, "15:10"));
    }
}
