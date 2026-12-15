use super::{Desk, Job, Result, View, invalid};
use crate::{ReviewLayer, landscape};
use sashiko::asset::world::BiomeMap;
use std::sync::Arc;

pub(super) struct Survey {
    pub map: Arc<BiomeMap>,
    pub routes: Option<Arc<sashiko::asset::world::route::Routes>>,
    pub layers: Vec<Layer>,
}
pub(super) struct Layer {
    pub kind: ReviewLayer,
    pub caption: String,
    pub legend: Vec<([u8; 3], String)>,
    pub range: Option<String>,
}

impl Survey {
    pub fn new(
        map: Arc<BiomeMap>,
        routes: Option<Arc<sashiko::asset::world::route::Routes>>,
    ) -> Self {
        // The reference map stays immutable until the case is replaced.
        // Do not rescan every lattice channel when painting a menu row.
        let layers = landscape::layers(&map)
            .into_iter()
            .map(|(kind, caption)| {
                let range = if let ReviewLayer::Environment(i) = kind {
                    map.environment_range(&map.fields()[i as usize])
                        .map(|[a, b]| format!("{a:.2}  –  {b:.2}"))
                } else {
                    None
                };
                Layer {
                    kind,
                    caption,
                    range,
                    legend: landscape::legend(&map, kind),
                }
            })
            .collect();
        Self {
            layers,
            map,
            routes,
        }
    }
}

impl Desk {
    pub(super) fn overview(&mut self) -> Result<()> {
        if !self.writable() || self.live_pair || self.view.paired() || self.busy() {
            return Err(invalid("基準ワールドから俯瞰図を開いてください"));
        }
        let mut pose = self.pose;
        pose.overhead = true;
        if pose.layer == ReviewLayer::Surface {
            pose.layer = ReviewLayer::Biomes;
        }
        let stage = self.review.render_stage()?;
        let dir = stage.path().join("maps");
        self.review.overview(pose, &self.backend, None, &dir)?;
        self.jobs.push_back((Job::Original, String::new()));
        let result = self.received(&dir);
        if result.is_err() {
            self.abort_capture();
        }
        result
    }

    pub(super) fn choose_layer(&mut self, layer: ReviewLayer) -> Result<()> {
        if !self
            .survey
            .as_ref()
            .is_some_and(|s| s.layers.iter().any(|l| l.kind == layer))
        {
            return Err(invalid("このレイヤーは利用できません"));
        }
        self.close_modal();
        if self.pose.overhead && layer == ReviewLayer::Surface {
            self.pose.overhead = false;
            self.view = View::Live;
            self.canvas.pixels = self.pose.extent;
            self.canvas.fit();
        }
        if self.pose.layer == layer {
            return Ok(());
        }
        let prev = self.pose.layer;
        self.pose.layer = layer;
        if self.pose.overhead
            && let Err(e) = self.overview()
        {
            self.pose.layer = prev;
            return Err(e);
        }
        self.changed = true;
        Ok(())
    }

    /// Look down at the marked position, on the side with room for the camera.
    pub(super) fn jump(&mut self) -> Result<()> {
        let [x, z] = self
            .target
            .as_ref()
            .and_then(|t| t.focus())
            .ok_or_else(|| invalid("先に地形か物体を指定してください"))?;
        let s = self
            .survey
            .as_ref()
            .ok_or_else(|| invalid("バイオームがありません"))?;
        let y = |pos| {
            s.map
                .sample(pos)
                .and_then(|v| v.environment("elevation"))
                .unwrap_or(0.)
        };
        let side = if z > s.map.grid().origin[1] as f32
            + f32::from(s.map.grid().dimensions[1]) * f32::from(s.map.grid().region_m) * 0.5
        {
            -1.
        } else {
            1.
        };
        let eye_z = z + side * 16.;
        let target = y([x, z]);
        let eye_y = (target + 10.).max(y([x, eye_z]) + 4.);
        self.pose.eye = [x, eye_y, eye_z];
        self.pose.yaw = if side > 0. { 0. } else { std::f32::consts::PI };
        self.pose.pitch = (target - eye_y).atan2(16.).max(-1.54);
        self.pose.layer = ReviewLayer::Surface;
        self.pose.overhead = false;
        self.pose.terrain_only = false;
        self.live_pair = false;
        self.after = false;
        self.view = View::Live;
        self.canvas.fit();
        self.status = format!("選択地点  X {x:.1}   Z {z:.1}  に移動しました");
        self.changed = true;
        Ok(())
    }
}
