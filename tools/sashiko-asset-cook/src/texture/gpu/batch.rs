use super::{BatchLimits, CompressionVariant, GpuTimings, ImageBlob};
use std::{collections::VecDeque, sync::mpsc};

pub(super) struct Request {
    pub(super) image: ImageBlob,
    pub(super) variant: CompressionVariant,
    pub(super) output_size: u64,
    working_bytes: u64,
    reply: mpsc::Sender<Result<Vec<u8>, String>>,
}

impl Request {
    pub(super) fn new(
        image: ImageBlob,
        variant: CompressionVariant,
        reply: mpsc::Sender<Result<Vec<u8>, String>>,
    ) -> Self {
        let mut output_size = 0;
        let mut upload_bytes = 0;
        for level in 0..image.mip_levels {
            let w = (image.width >> level).max(1);
            let h = (image.height >> level).max(1);
            output_size += variant.blocks_byte_size(w, h) as u64;
            upload_bytes += u64::from(w.next_multiple_of(4)) * u64::from(h.next_multiple_of(4)) * 4;
        }
        Self {
            image,
            variant,
            output_size,
            working_bytes: upload_bytes + 2 * output_size,
            reply,
        }
    }
}

pub(super) fn run_batches(
    receiver: mpsc::Receiver<Request>,
    limits: BatchLimits,
    max_output: u64,
    mut encode: impl FnMut(&[Request], u64, &mut GpuTimings) -> Result<Vec<Vec<u8>>, String>,
) -> GpuTimings {
    let mut stats = GpuTimings::default();
    let mut pending = VecDeque::<Request>::new();
    let mut batch = Vec::new();
    while let Some(first) = pending.pop_front().or_else(|| receiver.recv().ok()) {
        let mut size = first.output_size;
        let mut working_bytes = first.working_bytes;
        batch.push(first);
        // Always serve the oldest image. Fill its remaining space with ready
        // images, even if an earlier image needs a separate submission.
        pending.extend(receiver.try_iter());
        while batch.len() < limits.max_images {
            let candidate = pending
                .iter()
                .enumerate()
                .filter(|(_, job)| {
                    size + job.output_size <= max_output
                        && working_bytes + job.working_bytes <= limits.working_bytes
                })
                .max_by_key(|(_, job)| job.working_bytes);
            let Some((index, _)) = candidate else { break };
            let next = pending.remove(index).expect("selected pending image");
            size += next.output_size;
            working_bytes += next.working_bytes;
            batch.push(next);
        }
        match encode(&batch, size, &mut stats) {
            Ok(results) => {
                stats.peak_working_bytes = stats.peak_working_bytes.max(working_bytes);
                for (job, bytes) in batch.drain(..).zip(results) {
                    let _ = job.reply.send(Ok(bytes));
                }
            }
            Err(error) => {
                for job in batch.drain(..).chain(pending.drain(..)).chain(receiver) {
                    let _ = job.reply.send(Err(error.clone()));
                }
                break;
            }
        }
    }
    stats
}
#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_asset::ImageBlobFormat;

    fn image(seed: u8) -> ImageBlob {
        ImageBlob {
            width: 7,
            height: 3,
            mip_levels: 3,
            format: ImageBlobFormat::Rgba8,
            pixels: (0..100u8)
                .map(|v| v.wrapping_mul(13).wrapping_add(seed))
                .collect(),
        }
    }

    #[test]
    fn fills_unused_space_past_a_large_waiting_image() {
        let (sender, receiver) = mpsc::channel();
        for bytes in [60, 90, 68, 38] {
            let (reply, _) = mpsc::channel();
            let mut job = Request::new(image(0), CompressionVariant::BC1, reply);
            job.working_bytes = bytes;
            sender.send(job).unwrap();
        }
        drop(sender);
        let mut batches = Vec::new();
        run_batches(
            receiver,
            BatchLimits {
                working_bytes: 128,
                ..Default::default()
            },
            u64::MAX,
            |jobs, _, _| {
                batches.push(jobs.iter().map(|job| job.working_bytes).collect::<Vec<_>>());
                Ok(vec![Vec::new(); jobs.len()])
            },
        );
        assert_eq!(batches, [vec![60, 68], vec![90, 38]]);
    }

    #[test]
    fn budget_splits_batches_and_reports_a_failure_to_pending_images() {
        let (sender, receiver) = mpsc::channel();
        let mut replies = Vec::new();
        let budget = 1024;
        for size in [budget / 2, budget / 2, budget + 1, 64, 64] {
            let (reply, result) = mpsc::channel();
            let mut job = Request::new(image(0), CompressionVariant::BC1, reply);
            job.working_bytes = size;
            sender.send(job).unwrap();
            replies.push(result);
        }
        drop(sender);
        let mut sizes = Vec::new();
        run_batches(
            receiver,
            BatchLimits {
                working_bytes: budget,
                ..Default::default()
            },
            u64::MAX,
            |jobs, _, _| {
                sizes.push(jobs.len());
                if jobs[0].working_bytes > budget {
                    Err("device lost".into())
                } else {
                    Ok(vec![vec![42]; jobs.len()])
                }
            },
        );
        assert_eq!(sizes, [2, 1]);
        for (i, reply) in replies.into_iter().enumerate() {
            let expected = if i < 2 {
                Ok(vec![42])
            } else {
                Err("device lost".into())
            };
            assert_eq!(reply.recv().unwrap(), expected);
        }
    }

    #[test]
    #[ignore = "requires a hardware GPU BC encoder"]
    fn sixteen_ready_1k_images_share_one_readback() -> Result<(), String> {
        use super::super::DeviceEncoder;
        let (mut device, _) = DeviceEncoder::open()?;
        for (variant, budget_mib) in [
            (CompressionVariant::BC1, 128),
            (CompressionVariant::BC3, 129),
        ] {
            let (sender, receiver) = mpsc::channel();
            let mut replies = Vec::new();
            let pixels = (0..11)
                .map(|level| (1024usize >> level).pow(2))
                .sum::<usize>();
            for seed in 0..16 {
                let image = ImageBlob {
                    width: 1024,
                    height: 1024,
                    mip_levels: 11,
                    format: ImageBlobFormat::Rgba8,
                    pixels: vec![seed; pixels * 4],
                };
                let (reply, result) = mpsc::channel();
                let job = Request::new(image, variant, reply);
                replies.push((job.output_size, result));
                sender.send(job).unwrap();
            }
            drop(sender);
            let stats = run_batches(
                receiver,
                BatchLimits {
                    working_bytes: budget_mib * 1024 * 1024,
                    ..Default::default()
                },
                device.device.limits().max_storage_buffer_binding_size,
                |jobs, size, stats| device.encode_batch(jobs, size, stats),
            );
            for (length, reply) in replies {
                assert_eq!(reply.recv().unwrap()?.len() as u64, length);
            }
            assert_eq!(stats.images_per_submission, [(16, 1)].into());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a hardware GPU BC encoder"]
    fn mixed_images_and_mip_tails_match_single_submissions() -> Result<(), String> {
        use super::super::DeviceEncoder;
        use CompressionVariant::{BC1, BC3, BC5};
        let (mut device, _) = DeviceEncoder::open()?;
        let mut encode = |limit| -> Result<_, String> {
            let (sender, receiver) = mpsc::channel();
            let mut replies = Vec::new();
            for (i, variant) in [BC1, BC3, BC5, BC1].into_iter().enumerate() {
                let (reply, bytes) = mpsc::channel();
                sender
                    .send(Request::new(image(i as u8), variant, reply))
                    .unwrap();
                replies.push(bytes);
            }
            drop(sender);
            let stats = run_batches(
                receiver,
                BatchLimits {
                    max_images: limit,
                    ..Default::default()
                },
                u64::MAX,
                |jobs, size, stats| device.encode_batch(jobs, size, stats),
            );
            let images = replies
                .into_iter()
                .map(|r| r.recv().unwrap())
                .collect::<Result<Vec<_>, _>>()?;
            Ok((images, stats))
        };
        let (single, first) = encode(1)?;
        let (mixed, batched) = encode(3)?;
        assert_eq!(first.submissions, 4);
        assert_eq!(batched.images_per_submission, [(1, 1), (3, 1)].into());
        assert_eq!(single, mixed);
        Ok(())
    }
}
