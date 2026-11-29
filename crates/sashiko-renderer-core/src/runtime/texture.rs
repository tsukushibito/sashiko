use super::{ExecutionError, FrameId, ManagedImage, Runtime};
use crate::graph::{GraphError, GraphPool, ImageDesc, ImageRegion};
use std::ops::Range;
use std::{error::Error, fmt};

/// Failure to declare or submit a packed texture upload.
#[derive(Debug)]
pub enum TextureUploadError {
    Graph(GraphError),
    Execution(ExecutionError),
}

impl fmt::Display for TextureUploadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Graph(error) => error.fmt(f),
            Self::Execution(error) => error.fmt(f),
        }
    }
}

impl Error for TextureUploadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(match self {
            Self::Graph(error) => error,
            Self::Execution(error) => error,
        })
    }
}

/// Builds a private image in packed mip order. Each accepted submission advances
/// the cursor. Dropping it cancels the unpublished version without a GPU wait.
pub struct TextureUpload {
    desc: ImageDesc,
    mip: u32,
    block: u64,
    offset: usize,
    owner: Option<ManagedImage>,
}

impl TextureUpload {
    pub fn new(desc: ImageDesc) -> Self {
        Self {
            desc,
            mip: 0,
            block: 0,
            offset: 0,
            owner: None,
        }
    }

    /// Number of source bytes submitted so far, including outstanding work.
    pub fn submitted_bytes(&self) -> usize {
        self.offset
    }

    fn next_region(&self, budget: u64) -> Result<(ImageRegion, u64, bool), GraphError> {
        let [w, h] = self
            .desc
            .mip_extent(self.mip)
            .ok_or_else(|| GraphError::invalid_input("texture upload has no remaining mip"))?;
        let [bw, bh] = self.desc.format.block_extent();
        let columns = u64::from(w.div_ceil(bw));
        let rows = u64::from(h.div_ceil(bh));
        let available = budget / u64::from(self.desc.format.block_bytes());
        if available == 0 || columns == 0 || rows == 0 {
            return Err(GraphError::invalid_input(
                "texture upload must fit one block",
            ));
        }
        let x = self.block % columns;
        let y = self.block / columns;
        let (nx, ny) = if x == 0 && available >= columns {
            (columns, (available / columns).min(rows - y))
        } else {
            ((columns - x).min(available), 1)
        };
        let origin = [x as u32 * bw, y as u32 * bh];
        let extent = [
            (nx * u64::from(bw)).min(u64::from(w - origin[0])) as u32,
            (ny * u64::from(bh)).min(u64::from(h - origin[1])) as u32,
        ];
        let count = nx * ny;
        Ok((
            ImageRegion {
                mip_level: self.mip,
                origin,
                extent,
            },
            count,
            self.block + count == columns * rows,
        ))
    }

    /// Submit at most `budget` packed bytes from the original chain. The final
    /// submission returns the complete image. Earlier calls expose no snapshot.
    pub fn submit_next(
        &mut self,
        runtime: &mut Runtime,
        pool: &mut GraphPool,
        name: &str,
        chain: &[u8],
        budget: u64,
    ) -> Result<(FrameId, Option<ManagedImage>), TextureUploadError> {
        let (region, blocks, complete) = self
            .next_region(budget)
            .map_err(TextureUploadError::Graph)?;
        let mut build = || -> Result<_, GraphError> {
            if self.desc.byte_len() != Some(chain.len() as u64) {
                return Err(GraphError::invalid_input(
                    "texture upload requires the complete packed chain",
                ));
            }
            let bytes = (blocks * u64::from(self.desc.format.block_bytes())) as usize;
            let mut graph = pool.begin()?;
            let dst = match &self.owner {
                Some(owner) => graph.import_image(name, owner.snapshot())?,
                None => graph.image(name, self.desc)?,
            };
            graph.record_image_upload(
                name,
                dst,
                region,
                &chain[self.offset..self.offset + bytes],
                Some(complete),
            )?;
            if complete && self.mip + 1 == self.desc.mip_levels {
                graph.export_image(dst)?;
            } else {
                graph.retain_upload_image(dst)?;
            }
            Ok((graph.compile()?, dst, bytes))
        };
        let (graph, dst, bytes) = build().map_err(TextureUploadError::Graph)?;
        let (receipt, updated) = runtime
            .submit_with_image(&graph, dst)
            .map_err(TextureUploadError::Execution)?;
        if let Some(owner) = &mut self.owner {
            // Keep the original release ticket. The imported output owns none.
            owner.image = updated.image;
        } else {
            self.owner = Some(updated);
        }
        self.offset += bytes;
        if complete {
            self.mip += 1;
            self.block = 0;
        } else {
            self.block += blocks;
        }
        let finished = (self.mip == self.desc.mip_levels).then(|| self.owner.take().unwrap());
        Ok((receipt.id(), finished))
    }
}

impl Runtime {
    /// Upload a packed texture from engine-owned asset data. The result can
    /// be used immediately by later submissions on this Runtime. Retain the
    /// owner as long as future Graphs need the texture. Reserve one pool slot
    /// per concurrent upload or follow-up Graph and poll the frame
    /// through the usual completion API. No host wait is performed here.
    ///
    /// To batch several textures and other work in one submission, use
    /// [`crate::graph::Graph::upload_texture_for_export`] and [`Runtime::submit_with_images`].
    pub fn upload_texture(
        &mut self,
        pool: &mut GraphPool,
        name: &str,
        desc: ImageDesc,
        bytes: &[u8],
    ) -> Result<(FrameId, ManagedImage), TextureUploadError> {
        let mut graph = pool.begin().map_err(TextureUploadError::Graph)?;
        let image = graph
            .upload_texture_for_export(name, desc, bytes)
            .map_err(TextureUploadError::Graph)?;
        let plan = graph.compile().map_err(TextureUploadError::Graph)?;
        let (submission, image) = self
            .submit_with_image(&plan, image)
            .map_err(TextureUploadError::Execution)?;
        Ok((submission.id(), image))
    }

    /// Create an immutable sampled image version. New bytes are tightly packed
    /// in increasing mip order. Previously initialized levels outside this range
    /// can be copied from another version without changing its revision.
    pub fn upload_texture_mips(
        &mut self,
        pool: &mut GraphPool,
        name: &str,
        desc: ImageDesc,
        previous: Option<&ManagedImage>,
        levels: Range<u32>,
        mut bytes: &[u8],
    ) -> Result<(FrameId, ManagedImage), TextureUploadError> {
        let mut build = || -> Result<_, GraphError> {
            if levels.is_empty()
                || levels.end > desc.mip_levels
                || previous.is_some_and(|p| p.snapshot().desc() != desc)
            {
                return Err(GraphError::invalid_input(
                    "invalid texture mip selection or source description",
                ));
            }
            let mut graph = pool.begin()?;
            let image = graph.image(name, desc)?;
            let source = previous
                .map(|p| graph.import_image(name, p.snapshot()))
                .transpose()?;
            for mip in 0..desc.mip_levels {
                let region = ImageRegion::mip(desc, mip)?;
                if levels.contains(&mip) {
                    let size = desc
                        .format
                        .packed_byte_len(region.extent[0], region.extent[1])
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or_else(|| GraphError::invalid_input("texture mip size overflow"))?;
                    let (data, rest) = bytes
                        .split_at_checked(size)
                        .ok_or_else(|| GraphError::invalid_input("truncated texture mip"))?;
                    bytes = rest;
                    graph.upload_image_region(name, image, region, data)?;
                } else if let Some(src) = source
                    && previous.is_some_and(|p| p.snapshot().is_mip_initialized(mip))
                {
                    graph.copy_image_region(name, src, region, image, mip, [0, 0])?;
                } else {
                    continue;
                }
                graph.export_image_mips(image, mip..mip + 1)?;
            }
            if !bytes.is_empty() {
                return Err(GraphError::invalid_input("trailing texture mip data"));
            }
            Ok((graph.compile()?, image))
        };
        let (plan, image) = build().map_err(TextureUploadError::Graph)?;
        let (submission, owner) = self
            .submit_with_image(&plan, image)
            .map_err(TextureUploadError::Execution)?;
        Ok((submission.id(), owner))
    }
}
