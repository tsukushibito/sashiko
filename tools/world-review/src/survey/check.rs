//! Compare final cooks. Earthwork volumes approximate the signed difference
//! of the two sample columns, not the sum of overlapping authoring strokes.
use crate::Result;
use sashiko::{
    asset::world::{
        Grid, Layers,
        route::{Ribbon, Section},
    },
    authoring::world::Surface,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Earthworks {
    pub cells: BTreeSet<[u16; 2]>,
    pub cut_m3: f64,
    pub fill_m3: f64,
    pub routes: Vec<LineCheck>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LineCheck {
    pub id: String,
    pub section: Section,
    pub length: f32,
    pub min_width: f32,
    pub max_grade: f32,
    pub max_step: f32,
    pub min_depth: Option<f32>,
    pub warnings: Vec<String>,
}

impl Earthworks {
    pub(crate) fn compare(
        project: &crate::Project,
        base: &Layers,
        selected: &Layers,
    ) -> Result<Self> {
        let mut out = Self::default();
        let grid = &project.grid;
        let mut changes = BTreeMap::new();
        for &(p, d) in &base.terrain {
            changes.insert(p, -i32::from(d));
        }
        for &(p, d) in &selected.terrain {
            *changes.entry(p).or_default() += i32::from(d);
        }
        let (mut cut_cm, mut fill_cm) = (0i64, 0i64);
        for (p, delta) in changes {
            if delta == 0 {
                continue;
            }
            // A changed height affects normals one sample beyond its owner.
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let q = [p[0].saturating_add(dx), p[1].saturating_add(dz)];
                    if let Ok(c) = grid.owner(q, true) {
                        out.cells.insert(c);
                    }
                }
            }
            cut_cm += i64::from((-delta).max(0));
            fill_cm += i64::from(delta.max(0));
        }
        let area = f64::from(grid.step_m).powi(2);
        out.cut_m3 = cut_cm as f64 * area / 100.;
        out.fill_m3 = fill_cm as f64 * area / 100.;
        // Material, speed, width or direction can change independently of
        // the height field. Include new and old footprints for moves/deletes.
        for (old, new) in [(base, selected), (selected, base)] {
            if let Some(routes) = &old.routes {
                for line in routes.lines() {
                    let other = new.routes.as_ref().and_then(|n| n.find(line.id()));
                    if Some(line) != other {
                        for (point, _) in line.footprint() {
                            out.cells.insert(grid.owner(point, true)?);
                        }
                    }
                }
            }
        }
        if let Some(routes) = &selected.routes {
            let surface = Surface::new(grid, project.terrain, selected)?;
            for r in routes.lines() {
                out.routes.push(LineCheck::measure(&surface, r, grid)?);
            }
        }
        Ok(out)
    }
}

impl LineCheck {
    fn measure(surface: &Surface, r: &Ribbon, grid: &Grid) -> Result<Self> {
        let mut out = Self {
            id: r.id().to_owned(),
            section: r.section(),
            length: r.length(),
            min_width: f32::INFINITY,
            max_grade: 0.,
            max_step: 0.,
            min_depth: None,
            warnings: Vec::new(),
        };
        let mut previous: Option<(f32, f32)> = None;
        let mut leaks = 0;
        for s in r.stations() {
            let p = s.point;
            let ground = surface.height(p.xz)?;
            out.min_width = out.min_width.min(p.width);
            let h = if r.section().is_river() {
                let depth = p.y - ground;
                out.min_depth = Some(out.min_depth.map_or(depth, |v| v.min(depth)));
                for side in [-1., 1.] {
                    let bank = s.offset(side * (p.width * 0.5 + r.shoulder() * 0.5));
                    if surface.height(bank)? < p.y - 0.01 {
                        leaks += 1;
                    }
                }
                p.y
            } else {
                ground
            };
            if let Some((d, y)) = previous {
                let step = (h - y).abs();
                out.max_step = out.max_step.max(step);
                out.max_grade = out.max_grade.max(step / (s.distance - d));
            }
            previous = Some((s.distance, h));
        }
        if out.min_width < 2. * f32::from(grid.step_m) {
            out.warnings.push("幅が地形格子2個分未満です".into());
        }
        if let Section::Road { max_grade } = r.section()
            && out.max_grade > max_grade + 0.01
        {
            out.warnings
                .push("地形に反映した道の勾配が指定を超えます".into());
        }
        if out.min_depth.is_some_and(|d| d <= 0.01) {
            out.warnings.push("中心線の水深が不足しています".into());
        }
        if leaks > 0 {
            out.warnings
                .push(format!("水位より低い河岸が {leaks} 点あります"));
        }
        Ok(out)
    }
}
