//! Offline reports. Never edit the recorded frames or silently fill a gap.
#[cfg(test)]
mod tests;

use crate::pipe;
use sashiko_qa_core::{
    Analyzer, Frame, Picture, Plane, Result, Summary, Verdict, read_json, run_spec, write_json,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn saved_frame(root: &Path, n: u32) -> Result<Frame> {
    let summary = Summary::load(root)?;
    if !summary.saved.contains(&n) {
        if n == 0 || n > summary.checked {
            return Err("frame outside the recorded range".into());
        }
        return Err(format!("not retained, use replay --from {n} --frames 1").into());
    }
    Frame::load(root, n)
}

// Coverage is evaluated by the CLI after the host publishes its final
// frame index. Use the same combined verdict in all offline reports.
fn checked_summary(root: &Path) -> Result<(Summary, Option<Value>)> {
    let mut s = Summary::load(root)?;
    let path = root.join("quick.json");
    let mut quick = None;
    if path.is_file() {
        let details: Value = read_json(&path)?;
        if !details["unobserved"]
            .as_array()
            .ok_or("invalid quick coverage")?
            .is_empty()
        {
            s.verdict = s.verdict.max(Verdict::Unverified);
            s.notes.push("incomplete_quick_coverage".into());
        }
        quick = Some(details);
    }
    Ok((s, quick))
}

pub fn summary(root: &Path) -> Result<Value> {
    let run = run_spec(root)?;
    let (checked, quick) = checked_summary(root)?;
    let mut v = serde_json::to_value(checked)?;
    v["run"] = json!(root);
    v["summary"] = json!(root.join("summary.json"));
    for key in ["saved", "missing"] {
        let frames = v[key].as_array_mut().unwrap();
        let count = frames.len();
        frames.truncate(64);
        v[format!("{key}_count")] = json!(count);
    }
    let device = root.join("device.json");
    if device.is_file() {
        v["device"] = read_json(&device)?;
    }
    if let Some(details) = quick {
        v["quick"] = details;
    }
    v["api"] = json!(run.api);
    v["technique"] = json!(run.technique);
    v["material_lod"] = json!(run.material_lod);
    v["occlusion"] = json!(run.occlusion);
    v["build"] = json!(run.build);
    v["scenario"] = json!({"game":run.scenario.game,"route":run.scenario.route,"warmup":run.scenario.warmup,
        "checks":run.scenario.checks,"extent":run.scenario.extent});
    Ok(v)
}

pub fn timeline(
    root: &Path,
    from: u32,
    to: Option<u32>,
    peak: Option<&str>,
    limit: usize,
) -> Result<Value> {
    let summary = Summary::load(root)?;
    let warmup = run_spec(root)?.scenario.warmup;
    let to = to.unwrap_or(summary.checked);
    if from == 0 || from > to || to > summary.checked || to > sashiko_qa_core::MAX_TICKS {
        return Err("expected a range inside 1..=checked".into());
    }
    if !(1..=64).contains(&limit) {
        return Err("expected --limit 1..64".into());
    }
    let saved: std::collections::BTreeSet<_> = summary.saved.into_iter().collect();
    let missing: std::collections::BTreeSet<_> = summary.missing.into_iter().collect();
    let mut rows: Vec<(f64, Value)> = Vec::with_capacity(limit + 1);
    let mut samples = sashiko_qa_core::samples(root)?;
    let mut next = None;
    for frame in 1..=to {
        let s = samples.next().ok_or("incomplete QA timeline")??;
        if s.info.frame != frame || s.info.tick != frame {
            return Err("inconsistent QA timeline".into());
        }
        if frame < from {
            continue;
        }
        if peak.is_none() && rows.len() == limit {
            next = Some(frame);
            break;
        }
        let metrics = serde_json::to_value(s.metrics)?;
        let score = match peak {
            Some(key) => metrics[key]
                .as_f64()
                .ok_or("expected a scalar --peak metric, see list")?,
            None => 0.,
        };
        // Preserve the earlier frame on a tie. Only the requested number
        // of rows is ever retained, independent of the capture length.
        let at = rows.partition_point(|(v, _)| *v >= score);
        if at >= limit {
            continue;
        }
        let mut row = json!({"frame":frame,"warmup":frame<=warmup,"verdict":s.verdict,
            "saved":saved.contains(&frame),"missing":missing.contains(&frame),
            "published":s.info.state["published"],"occlusion":s.info.state["occlusion"],"tracked":s.tracked});
        if peak.is_some() {
            row["value"] = json!(score);
        } else {
            row["metrics"] = metrics;
        }
        rows.insert(at, (score, row));
        rows.truncate(limit);
    }
    let frames: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    Ok(json!({"from":from,"to":to,"peak":peak,"frames":frames,"next":next}))
}

pub fn issues(root: &Path, limit: usize, offset: usize) -> Result<Value> {
    if limit == 0 {
        return Err("use a positive page size".into());
    }
    let summary = Summary::load(root)?;
    let total = usize::try_from(
        summary
            .failures
            .checked_add(summary.reviews)
            .ok_or("invalid issue count")?,
    )?;
    let start = offset.min(total);
    let end = start.saturating_add(limit.min(200)).min(total);
    let mut records = sashiko_qa_core::issues(root)?;
    let mut page = Vec::with_capacity(end - start);
    for i in 0..end {
        let item = records.next().ok_or("incomplete QA issue log")??;
        if i >= start {
            page.push(item);
        }
    }
    if records.next().transpose()?.is_some() != (end < total) {
        return Err("inconsistent QA issue count".into());
    }
    let next = (end < total).then_some(end);
    Ok(json!({"issues":page,"next":next,"total":total}))
}

fn derived(root: &Path, output: Option<&Path>) -> Result<PathBuf> {
    let out = match output {
        Some(dir) => dir.to_path_buf(),
        None => root.join("derived").join(pipe::id()?),
    };
    if let Some(p) = out.parent() {
        fs::create_dir_all(p)?;
    }
    fs::create_dir(&out)?;
    Ok(out)
}

pub fn inspect(
    root: &Path,
    frame: u32,
    view: &str,
    pixel: Option<[u32; 2]>,
    crop: Option<[u32; 4]>,
    around: u32,
    output: Option<&Path>,
) -> Result<Value> {
    if around > 8 {
        return Err("use --around 0..8".into());
    }
    let summary = Summary::load(root)?;
    if !summary.saved.contains(&frame) {
        return Err(format!("not retained, use replay --from {frame} --frames 1").into());
    }
    let f = Frame::load(root, frame)?;
    let image = f.picture(view, crop, None)?;
    let pick = pixel.map(|p| f.pick(p)).transpose()?;
    let out = derived(root, output)?;
    let path = out.join(format!("{frame:06}-{view}.png"));
    image.save(&path)?;
    let mut response = json!({"image":path,"view":view,"extent":image.extent,"crop":crop,"info":f.info(),"sample":pick});
    if around != 0 {
        drop(f);
        let mut tiles = vec![];
        let mut order = vec![];
        let mut gaps = vec![];
        let [w, h] = image.extent;
        let scale = 512.0 / (w.max(h) as f32);
        let size = [w, h].map(|v| ((v as f32 * scale.min(1.)).round() as u32).max(1));
        for n in
            frame.saturating_sub(around).max(1)..=frame.saturating_add(around).min(summary.checked)
        {
            if !summary.saved.contains(&n) {
                gaps.push(n);
                continue;
            }
            let item = Frame::load(root, n)?;
            if matches!(view, "previous" | "previous_statistics") && !item.info().has_previous {
                gaps.push(n);
                continue;
            }
            tiles.push(item.picture(view, crop, Some(size))?);
            order.push(n);
        }
        let count = tiles.len() as u32;
        let columns = if count <= 5 {
            count
        } else {
            (3..=5)
                .min_by_key(|&cols| {
                    let rows = count.div_ceil(cols);
                    (rows * cols - count, rows.abs_diff(cols))
                })
                .unwrap()
        };
        let grid = out.join("context.png");
        Picture::grid(&tiles, columns)?.save(&grid)?;
        response["context"] = json!({"image":grid,"columns":columns,"frames":order,"missing":gaps});
    }
    write_json(&out.join("view.json"), &response)?;
    Ok(response)
}

pub fn analyze(root: &Path) -> Result<Value> {
    let run = run_spec(root)?;
    let (summary, _) = checked_summary(root)?;
    let mut analyzer = Analyzer::default();
    let mut last: Option<Frame> = None;
    let mut pairs = 0;
    let mut verdict = Verdict::Pass;
    let mut issues = Vec::new();
    let mut count = 0usize;
    for &n in &summary.saved {
        let frame = Frame::load(root, n)?;
        if last
            .as_ref()
            .is_some_and(|f| f.info().frame.checked_add(1) != Some(n))
        {
            last = None;
            analyzer = Analyzer::default();
        }
        let sample = analyzer.scan(&frame, last.as_ref(), &run.scenario.checks, None);
        verdict = verdict.max(sample.verdict);
        pairs += usize::from(sample.metrics.surface_pairs > 0);
        count += sample.issues.len();
        issues.extend(sample.issues.into_iter().take(20 - issues.len()));
        last = Some(frame);
    }
    if summary.saved.is_empty()
        || pairs == 0
            && run
                .scenario
                .checks
                .contains(&sashiko_qa_core::Check::Stability)
    {
        verdict = verdict.max(Verdict::Unverified)
    }
    // Saved context can be shorter than the online outlier window. Keep
    // both outcomes so a sparse rescan can never clear an earlier finding.
    Ok(json!({
        "verdict": summary.verdict.max(verdict),
        "online_verdict": summary.verdict, "online_checked": summary.checked,
        "online_failures": summary.failures, "online_reviews": summary.reviews,
        "rescan": {"verdict": verdict, "scanned": summary.saved.len(),
            "pairs": pairs, "issue_count": count, "issues": issues}
    }))
}

// A changed plane can be invisible in an 8-bit preview. Locate a sample
// on its native grid, including shadow maps. A cut can remove an entire
// previous input, in which case there are no common texels to compare.
fn plane_difference(x: &Frame, y: &Frame, plane: Plane) -> Value {
    let view = match plane {
        Plane::Identity => json!("id"),
        Plane::Decision => json!("weight"),
        _ => json!(plane),
    };
    let Some([width, _]) = plane.extent(x.info()) else {
        return json!({"view":view,"absent":"before"});
    };
    if plane.extent(y.info()).is_none() {
        return json!({"view":view,"absent":"after"});
    }
    let mut changes = x
        .plane(plane)
        .chunks_exact(plane.bytes())
        .zip(y.plane(plane).chunks_exact(plane.bytes()))
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i as u32));
    let first = changes.next().map(|i| [i % width, i / width]);
    json!({"view":view, "count":usize::from(first.is_some()) + changes.count(), "first":first})
}

// Adding a complementary material draw can renumber every token that
// follows it. Compare stable object names on the scene grid as well as
// the original bytes. A missing table entry leaves this metric unknown.
fn changed_object_pixels(x: &Frame, y: &Frame) -> Option<usize> {
    fn objects(frame: &Frame) -> impl Iterator<Item = Option<&str>> {
        frame.plane(Plane::Identity).as_chunks::<4>().0.iter().map(
            |&bytes| match u32::from_le_bytes(bytes) {
                0 => Some(""),
                token => frame.part(token).map(|part| part.object.as_str()),
            },
        )
    }
    objects(x)
        .zip(objects(y))
        .try_fold(0, |count, (a, b)| Some(count + usize::from(a? != b?)))
}

pub fn compare(before: &Path, after: &Path, output: Option<&Path>) -> Result<Value> {
    let (a, b) = (run_spec(before)?, run_spec(after)?);
    let (sa, sb) = (checked_summary(before)?.0, checked_summary(after)?.0);
    let history_until = sa.checked.min(sb.checked);
    let inputs = |root: &Path| -> Result<Vec<sashiko_qa_core::Action>> {
        let s: sashiko_qa_core::Scenario = read_json(&root.join("replay.json"))?;
        s.validate()?;
        Ok(s.actions
            .into_iter()
            .take_while(|a| a.tick() <= history_until)
            .collect())
    };
    let same_actions = inputs(before)? == inputs(after)?;
    let same_assets = a.assets_sha256 == b.assets_sha256;
    let same_shaders = a.shaders_sha256 == b.shaders_sha256;
    let same_route = a.scenario.game == b.scenario.game && a.scenario.route == b.scenario.route;
    let dir = derived(after, output)?;
    let mut rows = vec![];
    let mut skipped = vec![];
    let mut compared = 0;
    let mut changed = 0;
    let mut changed_evidence = 0;
    let mut changed_placements = 0;
    for &n in &sa.saved {
        if !sb.saved.contains(&n) {
            skipped.push(n);
            continue;
        }
        let x = Frame::load(before, n)?;
        let y = Frame::load(after, n)?;
        if x.info().tick != y.info().tick
            || x.info().display != y.info().display
            || x.info().scene != y.info().scene
            || x.info().history != y.info().history
            || x.info().shadow != y.info().shadow
            || x.info().eye != y.info().eye
            || x.info().view_projection != y.info().view_projection
            || x.info().jitter != y.info().jitter
            || x.info().clock != y.info().clock
            || !same_route
        {
            skipped.push(n);
            continue;
        }
        let mut count = 0;
        let mut sum = 0u64;
        let mut max = 0u8;
        let mut peak = None;
        let width = x.info().display[0];
        for (i, (l, r)) in x
            .plane(Plane::Color)
            .as_chunks::<4>()
            .0
            .iter()
            .zip(y.plane(Plane::Color).as_chunks::<4>().0)
            .enumerate()
        {
            count += usize::from(l[..3] != r[..3]);
            for c in 0..3 {
                let diff = l[c].abs_diff(r[c]);
                sum += u64::from(diff);
                if diff > max {
                    peak = Some([i as u32 % width, i as u32 / width]);
                    max = diff;
                }
            }
        }
        let planes = Plane::ALL
            .into_iter()
            .filter(|&p| x.plane(p) != y.plane(p))
            .collect::<Vec<_>>();
        let differences: Vec<_> = planes
            .iter()
            .map(|&p| plane_difference(&x, &y, p))
            .collect();
        let placement_changed = x.parts() != y.parts();
        let state_changed = x.info().exposure != y.info().exposure
            || x.info().previous_jitter != y.info().previous_jitter
            || x.info().reused != y.info().reused
            || x.info().state["published"] != y.info().state["published"]
            || x.info().state["high"] != y.info().state["high"];
        changed_placements += usize::from(placement_changed);
        changed_evidence += usize::from(!planes.is_empty() || placement_changed || state_changed);
        let mut row = json!({"frame":n,"changed_pixels":count,"max_linear_u8":max,
            "mean_linear_u8":sum as f64/(3*sashiko_qa_core::pixels(x.info().display)?) as f64,
            "peak_pixel":peak,"changed_planes":planes,"differences":differences,
            "placement_table_changed":placement_changed,"changed_object_pixels":changed_object_pixels(&x, &y),
            "state_changed":state_changed});
        if count != 0 {
            if changed < 8 {
                let file = dir.join(format!("diff-{n:06}.png"));
                x.picture("color", None, None)?
                    .difference(&y.picture("color", None, None)?)?
                    .save(&file)?;
                row["absolute_srgb_x8"] = json!(file);
            }
            changed += 1;
        }
        rows.push(row);
        compared += 1;
    }
    for n in sb.saved {
        if !sa.saved.contains(&n) {
            skipped.push(n)
        }
    }
    let path = dir.join("comparison.json");
    let mut response = json!({"before":before,"after":after,"compared":compared,"changed_color":changed,
        "same_executable":a.executable_sha256==b.executable_sha256,"same_backend":a.api==b.api,"same_technique":a.technique==b.technique,
        "same_material_lod":a.material_lod==b.material_lod,"same_route":same_route,
        "same_occlusion":a.occlusion==b.occlusion,
        "same_assets":same_assets,"same_shaders":same_shaders,"same_actions":same_actions,"skipped":skipped,
        "changed_evidence":changed_evidence,"changed_placements":changed_placements,
        "before_verdict":sa.verdict,"after_verdict":sb.verdict,
        "verdict":if compared==0{Verdict::Unverified}else if changed_evidence!=0||!skipped.is_empty()||!same_assets||!same_shaders||!same_actions||a.api!=b.api||a.technique!=b.technique||a.material_lod!=b.material_lod||a.occlusion!=b.occlusion{Verdict::Review}else{Verdict::Pass},
        "report":path,"frames":rows});
    write_json(&path, &response)?;
    response["frames"].as_array_mut().unwrap().truncate(8);
    response["skipped_count"] = json!(skipped.len());
    response["skipped"].as_array_mut().unwrap().truncate(64);
    Ok(response)
}
