//! Directional shadow controls shared by the game and the review host.
use super::Result;
use sashiko_renderer_pbr::passes::virtual_shadow::MeshletOptions;

#[derive(Clone, Copy)]
pub(crate) struct ShadowOptions {
    /// First visible LOD to substitute for direct shadow casting.
    pub tree_proxy_from: Option<usize>,
    pub sort: bool,
    meshlets: Option<(MeshletOptions, MeshletTarget)>,
}

impl Default for ShadowOptions {
    fn default() -> Self {
        Self {
            tree_proxy_from: Some(0),
            sort: false,
            meshlets: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MeshletTarget {
    Trees,
    Terrain,
    Both,
}

impl ShadowOptions {
    pub fn meshlet_options(self) -> Option<MeshletOptions> {
        self.meshlets.map(|(options, _)| options)
    }

    pub fn tree_meshlets(self) -> bool {
        self.meshlets
            .is_some_and(|(_, target)| target != MeshletTarget::Terrain)
    }

    pub fn terrain_meshlets(self) -> bool {
        self.meshlets
            .is_some_and(|(_, target)| target != MeshletTarget::Trees)
    }

    pub fn parse(args: &[std::ffi::OsString]) -> Result<Self> {
        let mut options = Self::default();
        if let Some(i) = args.iter().position(|a| a == "--tree-shadow") {
            options.tree_proxy_from = match args.get(i + 1).and_then(|s| s.to_str()) {
                Some("original") => None,
                Some("hybrid") => Some(1),
                Some("proxy") => Some(0),
                _ => return Err("--tree-shadow expects original, hybrid or proxy".into()),
            };
        }
        options.sort = args.iter().any(|a| a == "--shadow-sort");
        let scope = args.iter().position(|a| a == "--vsm-meshlet-target");
        if let Some(i) = args.iter().position(|a| a == "--vsm-meshlets") {
            if !args.iter().any(|a| a == "--vsm") {
                return Err("--vsm-meshlets requires --vsm".into());
            }
            let (cull, sort) = match args.get(i + 1).and_then(|s| s.to_str()) {
                Some("split") => (false, false),
                Some("sort") => (false, true),
                Some("cull") => (true, false),
                Some("both") => (true, true),
                _ => return Err("--vsm-meshlets expects split, sort, cull or both".into()),
            };
            let target = match scope {
                Some(i) => match args.get(i + 1).and_then(|s| s.to_str()) {
                    Some("trees") => MeshletTarget::Trees,
                    Some("terrain") => MeshletTarget::Terrain,
                    Some("both") => MeshletTarget::Both,
                    _ => return Err("--vsm-meshlet-target expects trees, terrain or both".into()),
                },
                None => MeshletTarget::Trees,
            };
            options.meshlets = Some((
                MeshletOptions {
                    // 8 KiB per 32-range group. Two groups cover a terrain tile.
                    // The cedar route uses under 1,300 groups with proxy trees.
                    // Full crowns use several groups per tree. In denser scenes
                    // the renderer falls back to whole meshes at these limits.
                    max_groups: match (target, options.tree_proxy_from) {
                        (MeshletTarget::Terrain, _) => 2 * crate::streaming::CELLS,
                        (_, Some(0)) => 2048,
                        _ => 8192,
                    },
                    cull,
                    sort,
                },
                target,
            ));
        } else if scope.is_some() {
            return Err("--vsm-meshlet-target requires --vsm-meshlets".into());
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_experiments_do_not_silently_change_the_technique() {
        let parse = |s: &str| {
            ShadowOptions::parse(&s.split_whitespace().map(Into::into).collect::<Vec<_>>())
        };
        let defaults = parse("").unwrap();
        assert_eq!(defaults.tree_proxy_from, Some(0));
        assert!(!defaults.sort && defaults.meshlets.is_none());
        let original = parse("--tree-shadow original").unwrap();
        assert_eq!(original.tree_proxy_from, None);
        assert!(!original.sort && original.meshlets.is_none());
        let hybrid = parse("--tree-shadow hybrid --vsm --vsm-meshlets sort --shadow-sort").unwrap();
        assert_eq!(hybrid.tree_proxy_from, Some(1));
        assert!(hybrid.meshlet_options().unwrap().sort);
        assert!(hybrid.sort && hybrid.tree_meshlets() && !hybrid.terrain_meshlets());
        let terrain = parse("--vsm --vsm-meshlets cull --vsm-meshlet-target terrain").unwrap();
        assert!(!terrain.tree_meshlets() && terrain.terrain_meshlets());
        for invalid in [
            "--tree-shadow",
            "--tree-shadow hidden",
            "--vsm-meshlets cull",
            "--vsm --vsm-meshlets",
            "--vsm --vsm-meshlets invalid",
            "--vsm-meshlet-target trees",
            "--vsm --vsm-meshlets both --vsm-meshlet-target unknown",
        ] {
            assert!(parse(invalid).is_err());
        }
    }
}
