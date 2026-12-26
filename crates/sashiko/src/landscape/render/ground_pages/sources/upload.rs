use super::super::super::textures::SurfaceMaps;
use super::{Key, Layout, Result, SLOTS, Sources, TRANSFER, View};
use sashiko_renderer_pbr::{
    core::{
        capacity::CapacityRecovery,
        graph::{GraphCapacityKind, ImageRegion},
        runtime::{FrameId, ManagedImage},
    },
    pipeline::TransferQueue,
};
use std::sync::Arc;

fn region(origin: Key, extent: Key) -> ImageRegion {
    ImageRegion {
        mip_level: 0,
        origin: origin.map(|v| v as u32),
        extent: extent.map(|v| v as u32),
    }
}

impl Layout {
    // Budget native row pitches as well as payloads. D3D12 aligns each
    // row to 256 bytes and each placed footprint to 512 bytes.
    pub(super) fn chart_chunk(self, first: bool, remaining: usize) -> usize {
        let row = (self.cells + 1) * 16;
        let masks = if first {
            2 * ((4 * self.pitch()).next_multiple_of(256) * self.pitch()).next_multiple_of(512)
        } else {
            0
        };
        let rows = (TRANSFER - masks - 2 * 512) / row.next_multiple_of(256);
        remaining.min(rows * row)
    }

    fn index(self, [x, y]: Key) -> usize {
        x + y * self.n
    }
}

impl Sources {
    // No frame waits for a file read. A rejected or obsolete tile never
    // enters the directory. Leave failed keys on the overview until reopen.
    pub fn poll(&mut self, view: View, moving: bool) -> Result<bool> {
        let l = self.layout;
        let window = l.window(view, moving);
        if self.settled == Some(window) {
            return Ok(false);
        }
        if self.reading {
            let Some(mut job) = self.worker.poll()? else {
                return Ok(false);
            };
            if job.failed {
                self.stats.failed += 1;
                self.failed[l.index(job.key)] = true;
                job.len = 0;
            }
            self.job = Some(job);
            self.reading = false;
        }
        let [u, v] = view.uv.map(|a| a * l.n as f32 - 0.5);
        let distance = |[x, y]: Key| ((x as f32 - u).powi(2) + (y as f32 - v).powi(2)).to_bits();
        // Prefer a missing dependency to speculative neighbours. Once
        // stopped, spend bandwidth only on the current view and gutters.
        let wanted = |key| window.contains(key) && (moving || self.missing.contains(key));
        let job = self.job.as_mut().unwrap();
        if job.len != 0 {
            if wanted(job.key) {
                if job.sent == 0 {
                    self.cursor = (0..SLOTS)
                        .map(|i| (self.cursor + i) % SLOTS)
                        .filter(|&i| self.slots[i].is_none_or(|key| !window.contains(key)))
                        .max_by_key(|&i| self.slots[i].map_or(u32::MAX, distance))
                        .expect("the target window is smaller than the pool");
                }
                return Ok(true);
            }
            self.stats.discarded += 1;
            job.len = 0;
        }
        let next = window
            .keys()
            .filter(|&key| {
                wanted(key) && !self.failed[l.index(key)] && !self.resident.contains(key)
            })
            .min_by_key(|&k| (!self.missing.contains(k), distance(k)));
        if let Some(key) = next {
            let mut job = self.job.take().unwrap();
            job.key = key;
            self.worker.send(job)?;
            self.reading = true;
            self.settled = None;
        } else {
            self.settled = Some(window);
        }
        Ok(false)
    }

    pub fn upload(
        &mut self,
        q: &mut TransferQueue<'_>,
        surface: &mut SurfaceMaps,
        chart: &mut ManagedImage,
    ) -> Result<Option<FrameId>> {
        let l = self.layout;
        let job = self.job.as_mut().unwrap();
        let mut graph = match q.begin() {
            Ok(graph) => graph,
            Err(e)
                if e.capacity()
                    .is_some_and(|c| c.kind == GraphCapacityKind::Slots) =>
            {
                self.stats.deferred += 1;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        let [_, _, mask, details] = &mut surface.images;
        let mask = Arc::get_mut(mask).ok_or("shared mutable ground mask")?;
        let details = Arc::get_mut(details).ok_or("shared mutable ground details")?;
        let [x, y] = l.coord(self.cursor);
        let old = self.slots[self.cursor];
        let first = job.sent == 0;
        let mut total = 0;
        let row = (l.cells + 1) * 16;
        let bytes = &job.chart(l)[job.sent..];
        let count = l.chart_chunk(first, bytes.len());
        let grid = graph.import_image("ground chart", chart.snapshot())?;
        graph.export_image(grid)?;
        graph.upload_image_region(
            "ground chart",
            grid,
            region(
                [x * (l.cells + 1), y * l.height + job.sent / row],
                [l.cells + 1, count / row],
            ),
            &bytes[..count],
        )?;
        total += count;
        // The directory and the final rows are committed by one ordered
        // submission. Partial charts remain unreachable by the producer.
        let done = count == bytes.len();
        if first || done {
            let dest = graph.import_image("ground directory", mask.snapshot())?;
            graph.export_image(dest)?;
            if first {
                if let Some(old) = old {
                    graph.upload_image_region(
                        "ground remove",
                        dest,
                        region(l.dir(old), [1; 2]),
                        &[0; 4],
                    )?;
                    total += 4;
                }
                let extra = graph.import_image("ground detail", details.snapshot())?;
                graph.export_image(extra)?;
                let rect = region([x * l.pitch(), y * l.pitch()], [l.pitch(); 2]);
                for (image, pixels) in [dest, extra].into_iter().zip(job.masks(l)) {
                    graph.upload_image_region("ground tile", image, rect, pixels)?;
                    total += pixels.len();
                }
            }
            if done {
                graph.upload_image_region(
                    "ground publish",
                    dest,
                    region(l.dir(job.key), [1; 2]),
                    &[(self.cursor + 1) as u8, 0, 0, 0],
                )?;
                total += 4;
            }
        }
        let plan = graph.compile()?;
        let receipt = match q.submit(&plan) {
            Ok(frame) => frame,
            Err(e)
                if e.capacity().is_some_and(|c| {
                    matches!(
                        c.recovery,
                        CapacityRecovery::Poll
                            | CapacityRecovery::ReleaseOwners
                            | CapacityRecovery::ReleaseResults
                    )
                }) =>
            {
                self.stats.deferred += 1;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        if first || done {
            q.refresh(mask)?;
        }
        if first {
            q.refresh(details)?;
        }
        q.refresh(chart)?;
        self.last_bytes = total as u64;
        self.stats.transferred += self.last_bytes;
        if let Some(old) = self.slots[self.cursor].take() {
            self.resident.remove(old);
            self.stats.evicted += 1;
            self.stats.resident -= 1;
        }
        job.sent += count;
        if done {
            self.slots[self.cursor] = Some(job.key);
            self.resident.insert(job.key);
            self.stats.loaded += 1;
            self.stats.resident += 1;
            job.len = 0;
            self.cursor = (self.cursor + 1) % SLOTS;
        }
        Ok(Some(receipt.id()))
    }
}
