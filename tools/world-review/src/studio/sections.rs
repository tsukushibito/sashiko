//! Measurements belong to a specific review version. Prepare them on an
//! explicit change of route or section; repainting never reads a world.
use super::{Desk, Modal, Scope};
use crate::{
    Operation, Result, invalid,
    survey::{Earthworks, Profile, ProfileQuery, Profiles},
};

use std::sync::Arc;

pub(super) struct Sections {
    source: Arc<Profiles>,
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
                routes.insert(r.id(), r.length());
            }
        }
        if let Some(work) = work {
            for r in &work.routes {
                routes.insert(&r.id, r.length);
            }
        }
        let mut marked = self
            .target
            .iter()
            .flat_map(|t| &t.paths)
            .filter(|line| line.len() >= 2);
        let count = routes.len() + marked.clone().count();
        if count == 0 {
            return Err(invalid("地形に経路を描くか、道・川の提案を開いてください"));
        }
        let preferred = self
            .draft
            .edit
            .as_ref()
            .and_then(|key| self.review.data.instructions.get(key))
            .and_then(|instruction| instruction.proposal.as_ref())
            .and_then(|p| {
                p.operations.iter().find_map(|op| match op {
                    Operation::PutRoute { route } => Some(route.id.as_str()),
                    Operation::RemoveRoute { id } => Some(id.as_str()),
                    _ => None,
                })
            })
            .or_else(|| self.target.as_ref()?.route.as_deref());
        let initial = preferred
            .and_then(|id| routes.keys().position(|&k| k == id))
            .unwrap_or(if count > routes.len() {
                routes.len()
            } else {
                0
            });
        let (source, previous) = match &self.sections {
            Some(old) if old.source.revision == revision => (old.source.clone(), old.index),
            _ => (Arc::new(self.review.profiles(revision)?), initial),
        };
        let index = (previous as i64 + i64::from(offset)).rem_euclid(count as i64) as usize;
        let mut numbers = String::new();
        let mut warning = false;
        let mut status = String::new();
        let mut query = ProfileQuery::default();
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
                .nth(index - routes.len())
                .ok_or_else(|| invalid("指示線がありません"))?
                .iter()
                .map(|p| [p[0] as f32, p[2] as f32])
                .collect();
            query.line.dedup();
            "指示の経路"
        };
        let mut chart = source.measure(&query)?;
        // Keep the chart inside the fixed UI draw budget even on long tracks.
        let n = chart.samples.len();
        if n > 161 {
            let mut i = 0;
            let step = (n - 1).div_ceil(160);
            chart.samples.retain(|_| {
                i += 1;
                i == n || (i - 1).is_multiple_of(step)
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
            source,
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

impl Earthworks {
    pub(crate) fn summary(&self) -> String {
        use std::fmt::Write;
        if self.cells.is_empty() && self.routes.is_empty() {
            return String::new();
        }
        let mut msg = format!(
            "\n\n地形  {} 区画    切土 {:.1} m³    盛土 {:.1} m³",
            self.cells.len(),
            self.cut_m3,
            self.fill_m3
        );
        for r in &self.routes {
            let _ = write!(
                msg,
                "\n{}    {:.1} m    最大勾配 {:.1} %",
                r.id,
                r.length,
                r.max_grade * 100.
            );
            for note in &r.warnings {
                let _ = write!(msg, "\n  {note}");
            }
        }
        msg
    }
}
