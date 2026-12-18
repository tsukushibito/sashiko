//! Only the selected project's sashiko.toml describes executable operations.
//! Reading metadata, QA evidence and frame reports never runs a project script.
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Component, Path, PathBuf},
};

pub const FILE: &str = "sashiko.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub binary: Option<String>,
    pub run: Option<Host>,
    pub inspect: Option<Host>,
    pub qa: Option<Qa>,
    pub profile: Option<Profile>,
    pub cook: Option<Cook>,
    pub package: Option<Package>,
    #[serde(skip)]
    pub root: PathBuf,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Host {
    pub features: Vec<String>,
    pub args: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Qa {
    pub features: Vec<String>,
    pub default: String,
    pub quick: Option<PathBuf>,
    pub tape: Option<PathBuf>,
    #[serde(default)]
    pub embedded: bool,
    pub scenarios: BTreeMap<String, PathBuf>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub modes: BTreeMap<String, Vec<String>>,
    pub memory: Option<String>,
    pub presets: BTreeMap<String, PathBuf>,
}

/// Graph targets stay in sashiko-assets.toml. A custom preparer is useful
/// for games which also assemble a world, sound banks or procedural assets.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Cook {
    Graph(Graph),
    Prepare(Script),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub target: String,
    pub result: Option<PathBuf>,
    pub profile: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub script: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    pub result: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Package {
    Script(Script),
    Game(Game),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub features: Vec<String>,
    #[serde(default)]
    pub backends: Vec<String>,
}

fn relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("expected a project-relative path: {}", path.display()).into());
    }
    Ok(())
}

fn identifier(value: &str) -> bool {
    !value.starts_with('-')
        && !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

impl Project {
    pub fn discover(requested: Option<&Path>) -> Result<Option<Self>> {
        let path = if let Some(p) = requested {
            let p = std::path::absolute(p)?;
            if p.is_dir() { p.join(FILE) } else { p }
        } else {
            let cwd = env::current_dir()?;
            let Some(p) = cwd.ancestors().map(|d| d.join(FILE)).find(|p| p.is_file()) else {
                return Ok(None);
            };
            p
        };
        Self::load(&path).map(Some)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut p: Self =
            toml::from_str(&source).map_err(|e| format!("{}: {e}", path.display()))?;
        p.root = path.parent().ok_or("missing project directory")?.to_owned();
        p.validate()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(p)
    }

    fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(
                format!("unsupported project version {} (expected 1)", self.version).into(),
            );
        }
        if !identifier(&self.name) || !identifier(self.bin()) {
            return Err("invalid Cargo package or binary name".into());
        }
        let manifest = self.file(Path::new("Cargo.toml"))?;
        let cargo: toml::Value = toml::from_str(&fs::read_to_string(manifest)?)?;
        if cargo
            .get("package")
            .and_then(|v| v.get("name"))
            .and_then(toml::Value::as_str)
            != Some(&self.name)
        {
            return Err("name must match the local Cargo package".into());
        }
        if let Some(q) = &self.qa {
            if !q.scenarios.contains_key(&q.default) || q.scenarios.keys().any(|n| !identifier(n)) {
                return Err("qa.default must select a named scenario".into());
            }
            for path in q
                .scenarios
                .values()
                .chain(q.quick.iter())
                .chain(q.tape.iter())
            {
                self.file(path)?;
            }
        }
        if let Some(p) = &self.profile {
            if p.presets.is_empty()
                || p.presets.keys().any(|n| !identifier(n))
                || !p.modes.contains_key("frame")
                || p.modes
                    .keys()
                    .any(|n| !matches!(n.as_str(), "baseline" | "frame" | "tracy"))
            {
                return Err("profile requires named presets and a frame mode".into());
            }
            for path in p.presets.values() {
                self.file(path)?;
            }
        }
        let check = |s: &Script| -> Result<()> {
            self.file(&s.script)?;
            if let Some(result) = &s.result {
                relative(result)?;
            }
            Ok(())
        };
        match &self.cook {
            Some(Cook::Graph(g)) => {
                self.file(Path::new("sashiko-assets.toml"))?;
                if let Some(path) = &g.result {
                    relative(path)?;
                }
                if !identifier(&g.target) {
                    return Err("invalid cook target".into());
                }
            }
            Some(Cook::Prepare(s)) => check(s)?,
            None => {}
        }
        if let Some(Package::Script(s)) = &self.package {
            check(s)?;
        }
        Ok(())
    }

    pub fn file(&self, path: &Path) -> Result<PathBuf> {
        relative(path)?;
        let p = self.root.join(path);
        if !p.is_file() || !p.canonicalize()?.starts_with(self.root.canonicalize()?) {
            return Err(format!("expected a file within the project: {}", p.display()).into());
        }
        Ok(p)
    }

    pub fn bin(&self) -> &str {
        self.binary.as_deref().unwrap_or(&self.name)
    }

    pub fn describe(&self) -> Value {
        let commands = [
            ("cook", self.cook.is_some()),
            ("run", self.run.is_some()),
            ("inspect", self.inspect.is_some()),
            ("qa", self.qa.is_some()),
            ("profile", self.profile.is_some()),
            ("package", self.package.is_some()),
        ];
        let operations: Vec<_> = commands
            .into_iter()
            .filter_map(|(name, on)| on.then_some(name))
            .collect();
        json!({"name":self.name,"root":self.root,"operations":operations,
            "qa":self.qa,"profile":self.profile})
    }

    pub fn missing(&self, op: &str) -> String {
        format!("{} does not declare [{op}] in {FILE}", self.name)
    }
}

/// The workspace member list is the discovery boundary. Do not walk generated
/// files, sibling worktrees, vendored projects or the user's home directory.
pub fn workspace_projects(root: &Path, area: &str) -> Result<Vec<Value>> {
    let cargo: toml::Value = toml::from_str(&fs::read_to_string(root.join("Cargo.toml"))?)?;
    let mut projects = Vec::new();
    for member in cargo["workspace"]["members"]
        .as_array()
        .ok_or("expected workspace members")?
    {
        let dir = Path::new(member.as_str().ok_or("invalid workspace member")?);
        if dir.starts_with(area) && root.join(dir).join(FILE).is_file() {
            projects.push(Project::load(&root.join(dir).join(FILE))?.describe());
        }
    }
    Ok(projects)
}
