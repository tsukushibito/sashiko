//! Shared document boundary for the CLI and the interactive editor.
use crate::Result;
use sashiko_vegetation_cook::grass::GrassDesign;
use sashiko_vegetation_cook::{
    Error,
    herb::{HerbDesign, Parameter},
    tree::{Design, Habitat, LeafNormals, pine, woodland},
};
use std::{fs, io::Read, path::Path};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Document {
    Woodland(woodland::Design),
    Pine(pine::Design),
    Herb(HerbDesign),
    Grass(Box<GrassDesign>),
    Tree(Box<Design>),
}
fn read_design(preset: &str) -> Result<Document> {
    if let Some(d) = woodland::Design::preset(preset) {
        return Ok(Document::Woodland(d));
    }
    if preset == pine::PRESET {
        return Ok(Document::Pine(pine::Design::default()));
    }
    if preset == pine::MEADOW {
        return Ok(Document::Pine(pine::Design::meadow()));
    }
    if let Some(d) = GrassDesign::preset(preset) {
        return Ok(Document::Grass(Box::new(d)));
    }
    match HerbDesign::preset(preset) {
        Err(Error::UnknownPreset) => {}
        result => return Ok(Document::Herb(result?)),
    }

    match Design::preset(preset) {
        Err(Error::UnknownPreset) => read_file(Path::new(preset)),
        result => Ok(Document::Tree(Box::new(result?))),
    }
}

pub fn read_file(path: &Path) -> Result<Document> {
    const LIMIT: u64 = 1024 * 1024;
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("preset larger than 1 MiB".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

impl Document {
    pub fn name(&self) -> &str {
        match self {
            Self::Woodland(d) => d.species.name(),
            Self::Pine(_) => "アカマツ原木",
            Self::Tree(t) => &t.species.name,
            Self::Herb(h) => h.herb.name(),
            Self::Grass(g) => g.name(),
        }
    }

    #[cfg(all(test, feature = "memory-profiling", windows))]
    pub fn from_args(args: &clap::ArgMatches) -> Result<Self> {
        Self::from_library(args, None)
    }
    pub fn from_library(args: &clap::ArgMatches, design: Option<Document>) -> Result<Self> {
        let mut doc = match design {
            Some(d) => d,
            None => read_design(args.get_one::<String>("preset").unwrap())?,
        };
        if let Some(&seed) = args.get_one::<u64>("seed") {
            doc.set_seed(seed);
        }
        if let Some(value) = args.get_one::<String>("season") {
            use sashiko_vegetation_cook::grass::Season;
            let Self::Grass(design) = &mut doc else {
                return Err("--season requires a susuki preset".into());
            };
            design.set_season(if value == "summer" {
                Season::Summer
            } else {
                Season::Autumn
            })?;
        }
        match &mut doc {
            Self::Grass(_) | Self::Pine(_) | Self::Woodland(_) => {
                if args.get_flag("patch")
                    || Parameter::ALL.iter().any(|p| args.contains_id(p.name()))
                    || ["age", "leaf-normals", "habitat"]
                        .iter()
                        .any(|p| args.contains_id(p))
                {
                    return Err("edit the parameters of this preset in design JSON".into());
                }
            }
            Self::Herb(d) => {
                if ["age", "leaf-normals", "habitat"]
                    .into_iter()
                    .any(|key| args.contains_id(key))
                {
                    return Err("age, leaf-normals and habitat are tree controls".into());
                }
                for &p in Parameter::ALL {
                    if let Some(&v) = args.get_one::<f32>(p.name()) {
                        p.set(d, v)?;
                    }
                }
                d.patch |= args.get_flag("patch");
            }
            Self::Tree(d) => {
                if args.get_flag("patch")
                    || Parameter::ALL.iter().any(|p| args.contains_id(p.name()))
                {
                    return Err("ground-cover options require a ground-cover preset".into());
                }
                if let Some(&age) = args.get_one::<u16>("age") {
                    d.growth.age = age;
                }
                if let Some(n) = args.get_one::<String>("leaf-normals") {
                    d.species.leaf_normals = LeafNormals::ALL
                        .into_iter()
                        .find(|x| x.name() == n)
                        .unwrap();
                }
                if let Some(h) = args.get_one::<String>("habitat") {
                    d.environment.habitat =
                        Habitat::ALL.into_iter().find(|x| x.name() == h).unwrap();
                }
            }
        }
        doc.validate()?;
        Ok(doc)
    }

    pub fn seed(&self) -> u64 {
        match self {
            Self::Woodland(d) => d.seed,
            Self::Pine(d) => d.seed,
            Self::Tree(t) => t.growth.seed,
            Self::Grass(d) => d.seed,
            Self::Herb(d) => d.seed,
        }
    }
    pub fn set_seed(&mut self, seed: u64) {
        match self {
            Self::Woodland(d) => d.seed = seed,
            Self::Pine(d) => d.seed = seed,
            Self::Tree(t) => t.growth.seed = seed,
            Self::Grass(d) => d.seed = seed,
            Self::Herb(d) => d.seed = seed,
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Woodland(d) => d.validate()?,
            Self::Pine(d) => d.validate()?,
            Self::Tree(t) => t.validate()?,
            Self::Grass(d) => d.validate()?,
            Self::Herb(d) => d.validate()?,
        }
        Ok(())
    }
}
