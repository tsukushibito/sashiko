//! Game-authored choices, evaluated once while resolving the asset catalog.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Residency {
    #[default]
    Resident,
    Mip,
    Virtual,
}

/// Byte ceilings apply to physical VT atlases (including the directory)
/// and per-update upload payload respectively. Other streaming systems
/// retain their existing budgets. No VT reservation for an empty selection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TexturePolicy {
    pub default: Residency,
    pub overrides: BTreeMap<String, Residency>,
    pub resident_bytes: u64,
    pub transfer_bytes: u64,
}

impl TexturePolicy {
    pub fn resolve(&self, asset: &str) -> Residency {
        self.overrides.get(asset).copied().unwrap_or(self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ImageBlobFormat,
        vt::{PageFormat, PageKey, PageLayout},
    };

    #[test]
    fn game_settings_distinguish_mixed_use_and_opt_out() {
        let game: TexturePolicy = serde_json::from_str(
            r#"{
            "default":"mip", "overrides":{"facade":"virtual","ui":"resident"},
            "resident_bytes":2097152,"transfer_bytes":131072
        }"#,
        )
        .unwrap();
        assert_eq!(game.resolve("facade"), Residency::Virtual);
        assert_eq!(game.resolve("sign"), Residency::Mip);
        assert_eq!(game.resolve("ui"), Residency::Resident);
        assert_eq!(
            TexturePolicy::default().resolve("facade"),
            Residency::Resident
        );
    }

    #[test]
    fn odd_mips_keep_the_same_parents_in_the_table_and_sampling_path() {
        let layout = PageLayout::image(
            [481, 241],
            PageFormat::Image(ImageBlobFormat::Rgba8),
            [false; 2],
        )
        .unwrap();
        for y in 0..=241 {
            for x in [0, 119, 120, 239, 240, 479, 480, 481] {
                let uv = [x as f32 / 481., y as f32 / 241.];
                let mut page = layout.at_uv(uv, 0).unwrap();
                for mip in 1..=layout.root().mip {
                    page = page.parent().unwrap();
                    assert_eq!(layout.at_uv(uv, mip), Some(page));
                    assert!(layout.index(page).is_ok());
                }
            }
        }
    }

    #[test]
    fn arbitrary_uv_and_partial_pages_share_the_archive_address_space() {
        let layout = PageLayout::image(
            [361, 181],
            PageFormat::Image(ImageBlobFormat::Rgba8Srgb),
            [true, false],
        )
        .unwrap();
        assert_eq!(layout.tiles(), [4, 2]);
        assert_eq!(layout.at_uv([-0.001, 1.3], 0), Some(PageKey::leaf([3, 1])));
        assert_eq!(layout.at_uv([1., -1.], 0), Some(PageKey::leaf([0, 0])));
        assert_eq!(layout.at_uv([0.9999, 1.], 1).unwrap().xy, [1, 0]);
        assert_eq!(layout.at_uv([f32::NAN, 0.], 0), None);
        assert_eq!(layout.page_count(), 11);
        for (i, p) in layout.pages().enumerate() {
            assert_eq!(layout.index(p).unwrap(), i);
        }
        assert!(
            PageLayout::image(
                [361, 181],
                PageFormat::Image(ImageBlobFormat::Bc5),
                [true, false]
            )
            .is_err()
        );
    }
}
