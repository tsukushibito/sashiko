//! In-world survey camera and a reversible layer of authored scenery.
use super::{
    SaveSlot,
    controls::{Act, Command},
};
use crate::{Game, valley::*};
use sashiko::{math::Vec3, space::OrbitView};
use sashiko_authoring::EditHistory;

pub(crate) struct Editor {
    pub active: bool,
    pub selection: String,
    pub coordinates: String,
    pub stream: String,
    pub debug: bool,
    pub cursor: Placed,
    pub sculpting: bool,
    pub brush: Brush,
    pub radius: u8,
    strength: u8,
    pub status: &'static str,
    pub ready: [bool; 25],
    pub loading: usize,
    pub dirty: bool,
    slot: SaveSlot,
    history: EditHistory<Layout>,
    saved: Layout,
    pending: bool,
    repeat: u8,
    previous: OrbitView,
}

impl Editor {
    pub fn new(slot: SaveSlot, g: &mut Game) -> Self {
        let saved = g.world.layout().clone();
        let e = Self {
            slot,
            selection: String::with_capacity(96),
            coordinates: String::with_capacity(96),
            stream: String::with_capacity(96),
            active: true,
            debug: true,
            dirty: false,
            pending: false,
            ready: [false; 25],
            loading: 0,
            history: EditHistory::new(saved.clone(), 64.try_into().unwrap()),
            saved,
            sculpting: false,
            brush: Brush::Raise,
            radius: 8,
            strength: 2,
            cursor: Placed {
                prop: Prop::Tree,
                x: 29,
                z: 192,
                turn: 0,
                scale: 2,
            },
            status: "カーソルの位置に配置できます",
            repeat: 0,
            previous: g.view,
        };
        e.survey(g);
        e
    }
    pub fn labels(&mut self, layout: &Layout) {
        let count = layout.items().len();
        use std::fmt::Write;
        self.selection.clear();
        self.coordinates.clear();
        self.stream.clear();
        if self.sculpting {
            write!(
                self.selection,
                "半径 {} m     強さ {:.1} m",
                self.radius,
                f32::from(self.strength) * 0.5
            )
            .unwrap();
        } else {
            write!(
                self.selection,
                "倍率 {}     回転 {}°    配置 {}/{}",
                self.cursor.scale,
                u16::from(self.cursor.turn) * 45,
                count,
                MAX_PLACEMENTS
            )
            .unwrap();
        }
        let pos = layout.position(self.cursor);
        write!(
            self.coordinates,
            "X  {} m      Z  {} m      標高  {:.1} m",
            self.cursor.x,
            self.cursor.z,
            pos.y()
        )
        .unwrap();
        write!(
            self.stream,
            "GPU  {}/9      読込中  {}",
            self.ready.iter().filter(|&&v| v).count(),
            self.loading
        )
        .unwrap();
    }
    fn survey(&self, g: &mut Game) {
        let p = g.world.layout().position(self.cursor);
        g.world.update(p, g.clock);
        let zoom = if self.sculpting {
            f32::from(self.radius) * 0.16 + 0.5
        } else if matches!(self.cursor.prop, Prop::Tree | Prop::Fir) {
            (f32::from(self.cursor.scale) * 0.55).max(1.)
        } else {
            1.
        };
        let eye = p + Vec3::new(0., 11., 13.) * zoom;
        g.view = OrbitView {
            eye,
            forward: (p + Vec3::Y * 1.5 - eye).normalize_or_zero(),
        };
    }
    fn edit(
        &mut self,
        action: Act,
        player: Vec3,
    ) -> std::result::Result<&'static str, &'static str> {
        use Act::*;
        match action {
            Confirm | Remove if self.sculpting => {
                let mut next = self.history.current().clone();
                let brush = if action == Remove {
                    Brush::Restore
                } else {
                    self.brush
                };
                next.sculpt(
                    [self.cursor.x.into(), self.cursor.z.into()],
                    self.radius.into(),
                    f32::from(self.strength) * 0.5,
                    brush,
                )?;
                self.history.push(next);
                Ok("地形を更新しました")
            }
            Confirm => {
                let mut next = self.history.current().clone();
                if self.cursor.prop.collides()
                    && (player - next.position(self.cursor)).length() < 5.
                {
                    return Err("旅人から離して配置してください");
                }
                next.place(self.cursor)?;
                self.history.push(next);
                Ok("配置しました")
            }
            Remove => {
                let mut next = self.history.current().clone();
                if !next.remove_nearest(self.cursor.position()) {
                    return Err("近くに追加物がありません");
                }
                self.history.push(next);
                Ok("近くの追加物を削除しました")
            }
            Save => {
                self.saved = self
                    .slot
                    .update(|l: &mut Layout| *l = self.history.current().clone())
                    .map_err(|_| "保存できませんでした")?;
                Ok("地形と配置を保存しました")
            }
            Load => {
                self.saved = self
                    .slot
                    .read_optional()
                    .map_err(|_| "読込失敗　現在の配置を保持しました")?
                    .ok_or("まだ保存されていません")?;
                self.saved.landscape = self.history.current().landscape.clone();
                self.history.push(self.saved.clone());
                Ok("保存した地形と配置を読み込みました")
            }
            Undo if self.history.undo() => Ok("元に戻しました"),
            Redo if self.history.redo() => Ok("やり直しました"),
            _ => Err("これ以上の履歴がありません"),
        }
    }

    fn apply(&mut self, g: &mut Game) -> bool {
        let ground = |l: &Layout| l.height(g.player.x(), g.player.z());
        let dy = ground(self.history.current()) - ground(g.world.layout());
        match g.world.set_layout(self.history.current().clone()) {
            Ok(()) => {}
            Err(LayoutError::Busy) => {
                self.status = "地形の読み込みを待っています";
                return false;
            }
            Err(LayoutError::Physics(_)) => {
                self.history.amend(g.world.layout().clone());
                self.dirty = self.history.current() != &self.saved;
                self.pending = false;
                self.status = "衝突判定用の領域を確保できないため編集を取り消しました";
                return true;
            }
        }
        if dy.abs() > 0.001 {
            g.player += Vec3::Y * dy;
            self.previous.eye += Vec3::Y * dy;
            g.motion.reset();
            g.traveller.reset(g.motion.facing());
        }
        if self.pending {
            self.status = "編集を反映しました";
            self.pending = false;
        }
        true
    }

    /// True consumes the tick. Do not advance quests or write a journey save while editing.
    pub fn tick(&mut self, g: &mut Game, c: &Command) -> bool {
        use Act::*;
        if self.active && self.pending && !self.apply(g) {
            return true;
        }
        if c.tool == Some(Toggle) {
            self.active = !self.active;
            if self.active {
                self.previous = g.view;
                self.survey(g)
            } else {
                g.view = self.previous;
                g.world.update(g.player, g.clock);
            }
            return true;
        }
        if c.tool == Some(Debug) {
            self.debug = !self.debug
        }
        if !self.active {
            return false;
        }
        let [x, z] = c.input.walk;
        if x.abs().max(z.abs()) < 0.4 {
            self.repeat = 0
        } else if self.repeat > 0 {
            self.repeat -= 1
        } else {
            let step = if c.input.run { 5 } else { 1 };
            self.cursor.x =
                (self.cursor.x + x.round().clamp(-1., 1.) as i16 * step).clamp(-240, 240);
            self.cursor.z =
                (self.cursor.z - z.round().clamp(-1., 1.) as i16 * step).clamp(-240, 240);
            self.repeat = 4;
        }
        let action = c.tool.or(c.select.then_some(Confirm));
        match action {
            Some(Terrain) => {
                self.sculpting = !self.sculpting;
                self.status = if self.sculpting {
                    "水色の円内を編集します　遺跡や昇降台の周辺は保護区域です"
                } else {
                    "配置モードに切り替えました"
                };
            }
            Some(Cycle) if self.sculpting => {
                self.brush = match self.brush {
                    Brush::Raise => Brush::Lower,
                    Brush::Lower => Brush::Flatten,
                    Brush::Flatten => Brush::Smooth,
                    Brush::Smooth | Brush::Restore => Brush::Raise,
                }
            }
            Some(Rotate) if self.sculpting => self.strength = self.strength % 4 + 1,
            Some(Scale) if self.sculpting => self.radius = self.radius % 16 + 4,
            Some(Cycle) => {
                self.cursor.prop = match self.cursor.prop {
                    Prop::Tree => Prop::Fir,
                    Prop::Fir => Prop::Boulder,
                    Prop::Boulder => Prop::Bush,
                    Prop::Bush => Prop::Fern,
                    Prop::Fern => Prop::Tree,
                }
            }
            Some(Rotate) => self.cursor.turn = (self.cursor.turn + 1) % 8,
            Some(Scale) => self.cursor.scale = self.cursor.scale % 4 + 1,
            Some(action) if action != Debug => {
                self.status = self.edit(action, g.player).unwrap_or_else(|e| e);
                self.dirty = self.history.current() != &self.saved;
                if g.world.layout() != self.history.current() && !self.apply(g) {
                    self.pending = true;
                    return true;
                }
            }
            _ => {}
        }
        self.survey(g);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn add_undo_reload_and_playtest_use_the_same_layer() -> std::io::Result<()> {
        let temp = std::env::temp_dir().join(format!(
            "sashiko-editor-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut game = Game::new(Default::default());
        let mut editor = Editor::new(SaveSlot::new(&temp), &mut game);
        let cmd = |tool| Command {
            tool: Some(tool),
            ..Default::default()
        };
        for tool in [Act::Confirm, Act::Undo, Act::Redo, Act::Save, Act::Remove] {
            assert!(editor.tick(&mut game, &cmd(tool)));
        }
        assert!(game.world.layout().items().is_empty() && editor.dirty);
        editor.tick(&mut game, &cmd(Act::Load));
        assert_eq!(game.world.layout().items(), &[editor.cursor]);
        assert!(!editor.dirty);
        let original = game.world.layout().position(editor.cursor);
        for tool in [
            Act::Terrain,
            Act::Scale,
            Act::Rotate,
            Act::Confirm,
            Act::Save,
            Act::Undo,
        ] {
            editor.tick(&mut game, &cmd(tool));
        }
        assert_eq!(game.world.layout().position(editor.cursor), original);
        for tool in [Act::Redo, Act::Remove, Act::Load] {
            editor.tick(&mut game, &cmd(tool));
        }
        assert!(game.world.layout().position(editor.cursor).y() > original.y() + 1.);
        assert!(!editor.dirty);
        editor.tick(&mut game, &cmd(Act::Toggle));
        assert!(!editor.tick(&mut game, &Command::default()));
        assert_eq!(game.clock, 0);
        std::fs::remove_file(temp.join("data.json"))?;
        std::fs::remove_file(temp.join("write.lock"))?;
        std::fs::remove_dir(temp)
    }
}
