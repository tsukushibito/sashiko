//! A complete, editable art pass over the graded ravine. Each entry becomes
//! an ordinary studio stroke. Never move its existing path, river or pins.
#[path = "common/contacts.rs"]
mod contacts;

use sashiko::terrain::RockKind::{self, Block, Scree, Wall};
use sashiko_world_cook::terrain::{
    BedrockPatch, BrushPath, Geology, TerrainCook, TerrainDocument, TerrainOperation,
    granite::{RockEdit, RockGuide, RockSupport},
};
use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
};

fn path(radius: f32, points: &[[f32; 2]]) -> BrushPath {
    BrushPath {
        points: points.to_vec(),
        radius,
        core: 0.53,
        spline: true,
    }
}

fn edits() -> Vec<TerrainOperation> {
    let mut ops = Vec::new();
    for (id, strike, spacing, weathering, area) in [
        (
            1,
            -73.,
            3.25,
            0.31,
            path(11., &[[22., -60.], [21., -37.], [25., -20.], [18., -4.]]),
        ),
        (
            2,
            69.,
            2.21,
            0.6,
            path(9., &[[-27., -43.], [-17., -31.], [-19., -14.], [-22., 0.]]),
        ),
        (
            3,
            -47.,
            1.55,
            0.52,
            path(6., &[[-15., -99.], [-16., -87.], [-23., -71.]]),
        ),
    ] {
        let patch = BedrockPatch {
            id,
            area,
            geology: Geology::Granite,
            joint_azimuth_deg: strike,
            joint_spacing_m: spacing,
            weathering,
        };
        ops.push(TerrainOperation::Rocks {
            edit: RockEdit::Strata { patch },
        });
    }
    // The two sides share a strike within each outcrop. Vary the spacing
    // between the parent sheets and the fans of weathered blocks below.
    for (id, kind, span_m, step_m, path) in [
        (
            1,
            Wall,
            10.8,
            6.2,
            path(2.8, &[[23., -31.], [20., -24.], [17.5, -17.], [18., -9.]]),
        ),
        (
            2,
            Wall,
            8.4,
            4.15,
            path(1.5, &[[28., -28.], [26., -17.], [24., -12.], [24., -2.]]),
        ),
        (
            3,
            Wall,
            12.8,
            7.2,
            path(3.1, &[[12., -44.], [12.6, -56.], [14., -63.], [18., -78.]]),
        ),
        (
            4,
            Wall,
            6.8,
            4.4,
            path(0.95, &[[12.5, -24.], [13.4, -20.], [11.6, -15.8]]),
        ),
        (
            5,
            Wall,
            7.8,
            5.8,
            path(1.6, &[[-17., -13.], [-16.4, -7.], [-17., -2.], [-16., 5.]]),
        ),
        (
            6,
            Wall,
            12.1,
            7.3,
            path(
                2.3,
                &[[-17., -22.], [-14.2, -32.], [-18.4, -40.], [-23., -49.]],
            ),
        ),
        (
            7,
            Wall,
            8.1,
            4.8,
            path(
                1.6,
                &[[-22., -52.], [-26., -62.], [-25., -72.], [-22., -79.]],
            ),
        ),
        (
            8,
            Wall,
            5.6,
            3.4,
            path(1.5, &[[-10.2, -87.], [-9.7, -92.], [-7.4, -101.]]),
        ),
        (
            9,
            Wall,
            6.2,
            4.2,
            path(1.45, &[[7.5, -53.], [6., -48.], [8., -43.]]),
        ),
        (
            10,
            Block,
            3.5,
            2.93,
            path(2.25, &[[8., -39.], [9., -34.], [12.5, -31.]]),
        ),
        (
            11,
            Block,
            3.1,
            3.2,
            path(2.6, &[[-12.2, -20.], [-11.1, -13.], [-12., -7.5]]),
        ),
        (
            12,
            Block,
            1.74,
            2.22,
            path(2.4, &[[6.3, -18.], [6.1, -12.], [7.2, -7.], [9., -3.]]),
        ),
        (
            13,
            Block,
            2.42,
            2.35,
            path(1.38, &[[-8.7, -28.], [-6.1, -32.], [-7.5, -37.]]),
        ),
        (
            14,
            Block,
            1.65,
            1.97,
            path(1.1, &[[3.3, -9.], [3.1, -6.], [3.7, -2.4]]),
        ),
        (
            15,
            Block,
            1.84,
            2.04,
            path(1.4, &[[-0.3, -47.], [3.4, -43.], [4., -39.]]),
        ),
        (
            16,
            Block,
            1.05,
            1.71,
            path(0.86, &[[3.2, 1.], [3.8, 4.1], [4.7, 8.7]]),
        ),
        (
            17,
            Block,
            1.42,
            2.04,
            path(1.1, &[[7.4, -30.], [8.7, -26.], [7.1, -23.]]),
        ),
        // Irregular lenses of grit follow the channel margin. Gaps between
        // bars are intentional. Small children are purely decorative.
        (
            18,
            Scree,
            0.25,
            0.39,
            path(
                0.67,
                &[[3.3, -12.], [1.28, -7.3], [2.28, -4.1], [1.34, -1.]],
            ),
        ),
        (
            19,
            Scree,
            0.29,
            0.32,
            path(0.93, &[[-0.2, -11.], [-1.8, -7.8], [-1.38, -4.5]]),
        ),
        (
            20,
            Scree,
            0.37,
            0.44,
            path(1.2, &[[0.8, -43.], [4.4, -37.7], [6.7, -31.]]),
        ),
        (
            21,
            Scree,
            0.17,
            0.25,
            path(0.43, &[[3.5, 10.], [1.91, 5.1], [2.13, 2.6], [1.57, -0.1]]),
        ),
        (
            22,
            Scree,
            0.33,
            0.34,
            path(0.77, &[[6.26, -23.4], [5.4, -18.2], [4.1, -14.]]),
        ),
        (
            23,
            Scree,
            0.28,
            0.48,
            path(0.85, &[[3.5, -26.], [2.47, -20.], [1., -15.]]),
        ),
        (
            24,
            Scree,
            0.23,
            0.35,
            path(0.74, &[[-1.7, -0.8], [-1.1, 3.5], [-1.67, 5.], [-0.6, 9.]]),
        ),
        (
            25,
            Scree,
            0.38,
            0.57,
            path(1.46, &[[4., 5.8], [3.2, 2.], [3.2, -1.6], [4.2, -5.1]]),
        ),
        (
            26,
            Scree,
            0.35,
            0.72,
            path(1.6, &[[7.5, -19.], [7.4, -16.], [6.1, -11.], [5.6, -7.4]]),
        ),
        (
            27,
            Wall,
            10.4,
            5.2,
            path(
                1.8,
                &[[-24., -21.], [-21.4, -27.], [-20.6, -31.], [-21., -37.]],
            ),
        ),
        (
            28,
            Wall,
            8.1,
            5.3,
            path(2.5, &[[-25., -33.], [-27., -41.], [-30., -53.]]),
        ),
        (
            29,
            Wall,
            11.7,
            6.1,
            path(1.7, &[[30.5, -44.], [31.7, -35.], [31., -26.], [35., -15.]]),
        ),
        (
            30,
            Wall,
            8.8,
            5.4,
            path(2.3, &[[21., -53.], [22., -60.], [25., -69.]]),
        ),
        (
            31,
            Scree,
            0.26,
            0.29,
            path(
                0.54,
                &[[-2.17, -6.3], [-1.72, -4.25], [-2.09, -2.5], [-2.28, -1.2]],
            ),
        ),
        (
            32,
            Scree,
            0.14,
            0.21,
            path(0.78, &[[-2.26, -6.25], [-1.92, -4.4], [-2.15, -2.8]]),
        ),
        (
            33,
            Scree,
            0.35,
            0.47,
            path(
                0.73,
                &[[-2.64, -1.45], [-2.2, 0.], [-1.92, 1.8], [-1.74, 3.]],
            ),
        ),
    ] {
        let guide = RockGuide {
            id,
            kind,
            path,
            step_m,
            span_m,
        };
        ops.push(TerrainOperation::Rocks {
            edit: RockEdit::Guide { guide },
        });
    }
    ops
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(
        args.next()
            .ok_or("expected output directory and groups.json")?,
    );
    let source: TerrainDocument =
        serde_json::from_reader(File::open(args.next().ok_or("expected groups.json")?)?)?;
    let prior = TerrainCook::new(source)?;
    let update = prior.apply(&edits())?;
    let cooked = update.cooked;
    let doc = cooked.document();
    let field = cooked.rocks().ok_or("missing field")?;
    let strata = cooked.bedrock().ok_or("missing strata")?;
    let bed = cooked.surface();
    let palette = doc
        .bedrock
        .as_ref()
        .and_then(|r| r.rocks.as_ref())
        .ok_or("missing constraints")?;
    if prior.surface().tiles() != bed.tiles() || !update.changes.samples.is_empty() {
        return Err("an art stroke changed the hydrographic bed".into());
    }
    let fresh = TerrainCook::neighbour(doc.clone(), Some(&cooked))?;
    if fresh.rocks().map(|r| &r.instances) != Some(&field.instances) {
        return Err("published and interactive placements differ".into());
    }
    let mut wash = 0;
    let mut counts = [0; 3];
    let mut report = BufWriter::new(File::create(out.join("ledges.csv"))?);
    writeln!(
        report,
        "id,parent,kind,x,y,z,width,height,depth,bank,wetness,embedded,exposed"
    )?;
    for r in &field.instances {
        let shape = &field.library.prototypes[r.prototype as usize].collision;
        let support = RockSupport::for_kind(bed, strata, shape, r.pose, r.kind);
        let [x, y, z] = r.pose.center.to_array();
        let [w, h, d] = r.pose.size.to_array();
        let site = strata.nearest([x, z]).ok_or("missing support")?;
        if !support.grounded() || site.road > 0.18 || site.protection > 0.05 {
            return Err(format!("invalid {} at {x}/{z} {support:?}", r.id).into());
        }
        if site.bank > 0.48 {
            if r.kind != RockKind::Scree || bed.bed_and_depth([x, z]).unwrap().1 > 0.035 {
                return Err(format!("blocked channel by {}", r.id).into());
            }
            wash += 1;
        }
        counts[match r.kind {
            Wall => 0,
            Block => 1,
            Scree => 2,
        }] += 1;
        writeln!(
            report,
            "{},{},{:?},{x},{y},{z},{w},{h},{d},{},{},{},{}",
            r.id,
            r.parent.unwrap_or_default(),
            r.kind,
            site.bank,
            r.wetness,
            support.embedded,
            support.exposed
        )?;
    }
    let summary = serde_json::json!({
        "pins":palette.pins.len(),"guides":palette.guides.len(),
        "patches":doc.bedrock.as_ref().unwrap().patches.len(),
        "instances":field.instances.len(),"walls":counts[0],"blocks":counts[1],
        "scree":counts[2],"wash":wash,"evaluated":update.placement_work.evaluated,
        "reused":update.placement_work.reused
    });
    println!("{summary}");
    if wash == 0 || update.placement_work.reused == 0 {
        return Err("missing wash-line placement or reuse".into());
    }
    contacts::check_walk(&cooked, &mut File::create(out.join("ledge-contact.csv"))?)?;
    serde_json::to_writer_pretty(File::create(out.join("art.json"))?, &summary)?;
    serde_json::to_writer_pretty(File::create(out.join("ledges.json"))?, doc)?;
    Ok(())
}
