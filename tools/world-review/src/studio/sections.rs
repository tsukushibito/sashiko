//! Measurements belong to a specific review version. Prepare them on an
//! explicit change of route or section; repainting never reads a world.
use super::{Desk, Modal, Scope};
use crate::{
    Result, invalid,
    survey::{Profile, ProfileQuery},
};

pub(super) struct Sections {
    pub index: usize,
    pub count: usize,
    pub across: Option<u8>,
    pub title: String,
    pub numbers: String,
    pub status: String,
    pub warning: bool,
    pub chart: Profile,
    pub route: bool,
}

impl Desk {
    pub(super) fn open_section(&mut self, offset: i32, mut across: Option<u8>) -> Result<()> {
        let version = self.review.chosen(self.scope).ok();
        let (revision, label) = match version {
            None => (self.review.data.base, "基準"),
            Some(v) if self.scope == Scope::Preview => (v.revision, "採用分のみ"),
            Some(v) => (v.revision, "採用＋保留"),
        };
        let work = version.and_then(|v| v.earthworks.as_ref());
        let mut routes = std::collections::BTreeMap::new();
        if let Some(network) = self.survey.as_ref().and_then(|s| s.routes.as_ref()) {
            for r in network.lines() {
                routes.insert(r.id(), r.stations().last().unwrap().distance);
            }
        }
        if let Some(work) = work {
            for r in &work.routes {
                routes.insert(&r.id, r.length);
            }
        }
        let marked = self
            .target
            .as_ref()
            .and_then(|t| t.paths.iter().find(|s| s.len() >= 2));
        let count = routes.len() + usize::from(marked.is_some());
        if count == 0 {
            return Err(invalid("地形に経路を描くか、道・川の提案を開いてください"));
        }
        let initial = self
            .target
            .as_ref()
            .and_then(|t| t.route.as_deref())
            .and_then(|id| routes.keys().position(|&k| k == id))
            .unwrap_or(0);
        let index = (self.sections.as_ref().map_or(initial, |s| s.index) as i32 + offset)
            .rem_euclid(count as i32) as usize;
        let mut numbers = String::new();
        let mut warning = false;
        let mut status = String::new();
        let mut query = ProfileQuery {
            route: None,
            line: vec![],
            across_at: None,
            half_width: None,
            spacing: None,
        };
        let name = if let Some((&id, &length)) = routes.iter().nth(index) {
            query.route = Some(id.to_string());
            query.across_at = across.map(|a| length * f32::from(a) * 0.01);
            if let Some(c) = work.and_then(|w| w.routes.iter().find(|r| r.id == id)) {
                numbers = format!(
                    "延長 {:.1} m    最小幅 {:.1} m    最大勾配 {:.1} %",
                    length,
                    c.min_width,
                    c.max_grade * 100.
                );
                if let Some(d) = c.min_depth {
                    numbers.push_str(&format!("    最小水深 {d:.2} m"));
                }
                if let Some(w) = c.warnings.first() {
                    warning = true;
                    status.clone_from(w);
                }
            } else if version.is_some() {
                status = "削除後の地形を元の中心線に沿って表示しています".into();
            }
            id
        } else {
            across = None;
            query.line = marked
                .unwrap()
                .iter()
                .map(|p| [p[0] as f32, p[2] as f32])
                .collect();
            query.line.dedup();
            "指示の経路"
        };
        let mut chart = self.review.profile(revision, &query)?;
        // Keep the chart inside the fixed UI draw budget even on long tracks.
        let n = chart.samples.len();
        if n > 161 {
            let mut i = 0;
            let step = (n - 1).div_ceil(160);
            chart.samples.retain(|_| {
                i += 1;
                i == n || (i - 1) % step == 0
            });
        }
        if numbers.is_empty() {
            numbers = format!("測線 {:.1} m", chart.samples.last().unwrap().distance);
        }
        if status.is_empty() {
            if let Some(w) = work {
                status = format!(
                    "変更全体    切土 {:.1} m³    盛土 {:.1} m³    影響 {} 区画",
                    w.cut_m3,
                    w.fill_m3,
                    w.cells.len()
                );
            } else {
                status = "基準の地形を表示しています".into();
            }
        }
        self.sections = Some(Sections {
            index,
            count,
            across,
            route: query.route.is_some(),
            title: format!("{} / {count}    {name}    ·    {label}", index + 1),
            numbers,
            status,
            warning,
            chart,
        });
        self.open_modal(Modal::Sections);
        Ok(())
    }
}
