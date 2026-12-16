use super::*;
use sashiko::post_process::{
    PostProcessProfile, PostProcessPrograms, PostProcessQuality, PostProcessSettings,
    PostProcessVolume,
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    low: PostProcessSettings,
    balanced: PostProcessSettings,
    high: PostProcessSettings,
    volumes: Vec<PostProcessVolume>,
}
pub struct Post {
    path: std::path::PathBuf,
    pub(super) quality: PostProcessQuality,
    pub(super) active: bool,
    pub(super) profile: PostProcessProfile,
    pub(super) programs: Option<PostProcessPrograms>,
}
impl Post {
    fn read(path: &Path, quality: PostProcessQuality) -> Result<PostProcessProfile> {
        let db: Profiles = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut settings = match quality {
            PostProcessQuality::Low => db.low,
            PostProcessQuality::Balanced => db.balanced,
            PostProcessQuality::High => db.high,
        };
        settings.quality = quality;
        Ok(PostProcessProfile::new(settings, db.volumes)?)
    }
    pub fn open(folder: &Path, arg: Option<&std::ffi::OsStr>, off: bool) -> Result<Self> {
        let quality = match arg.map(|s| s.to_str().unwrap_or("")).unwrap_or("balanced") {
            "low" => PostProcessQuality::Low,
            "balanced" => PostProcessQuality::Balanced,
            "high" => PostProcessQuality::High,
            _ => return Err("expected --post-quality low|balanced|high".into()),
        };
        let path = folder.join("postprocess.json");
        let profile = if off {
            PostProcessProfile::new(Default::default(), vec![])?
        } else {
            Self::read(&path, quality)?
        };
        Ok(Self {
            path,
            quality,
            active: !off,
            profile,
            programs: None,
        })
    }
}
impl View {
    pub fn change_post(
        &mut self,
        reload: bool,
        toggle: bool,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        let p = &mut self.post;
        let Some(programs) = &p.programs else {
            return Ok(());
        };
        if reload {
            match Post::read(&p.path, p.quality) {
                Ok(profile) if programs.supports(&profile) => p.profile = profile,
                Ok(_) => eprintln!("New effects require a restart. Keeping the previous profile."),
                Err(e) => eprintln!("Cannot reload postprocess.json: {e}"),
            }
        }
        if toggle {
            p.active = !p.active;
            if !p.active {
                renderer.set_exposure_mode(ExposureMode::Fixed(FIXED_EV))?;
                renderer.set_exposure_compensation(0.)?;
            }
        }
        Ok(())
    }
}
