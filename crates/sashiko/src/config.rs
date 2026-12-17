//! Engine settings resolved once by the application host at startup.
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{io, num::NonZeroUsize, path::Path};

/// Windows frame thread preference. Loading a setting has no side effects.
/// A Windows host applies it on the thread running the game loop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FrameThreadPolicy {
    /// Inherit the operating system and caller's settings.
    #[default]
    System,
    /// Request high execution speed without selecting processors.
    HighQos,
    /// Request the fastest class of CPU Sets on a suitable hybrid processor.
    CpuSets,
}

/// Startup configuration. Hosts may deserialize JSON provided in memory.
#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "Map<String, Value>")]
pub struct EngineConfig {
    parallelism: Option<NonZeroUsize>,
    /// The host can override this default with a player's saved preference.
    pub frame_thread: FrameThreadPolicy,
}

// Each section currently has one optional setting. Reject misspelled keys at startup.
fn optional_field(mut object: Map<String, Value>, name: &str) -> Result<Option<Value>, String> {
    let value = object.remove(name);
    if let Some(key) = object.keys().next() {
        return Err(format!("unknown setting {key:?}, expected {name:?}"));
    }
    Ok(value)
}

impl TryFrom<Map<String, Value>> for EngineConfig {
    type Error = String;

    fn try_from(mut root: Map<String, Value>) -> Result<Self, Self::Error> {
        let mut config = Self::default();
        if let Some(windows) = root.remove("windows") {
            let Value::Object(settings) = windows else {
                return Err("windows must be an object".into());
            };
            if let Some(value) = optional_field(settings, "frame_thread")? {
                config.frame_thread = serde_json::from_value(value)
                    .map_err(|err| format!("windows.frame_thread: {err}"))?;
            }
        }
        if let Some(jobs) = optional_field(root, "jobs")? {
            let Value::Object(settings) = jobs else {
                return Err("jobs must be an object".into());
            };
            if let Some(value) = optional_field(settings, "parallelism")?
                && value.as_str() != Some("auto")
            {
                let n = value
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(NonZeroUsize::new)
                    .ok_or("jobs.parallelism must be \"auto\" or a positive integer")?;
                config.parallelism = Some(n);
            }
        }
        Ok(config)
    }
}

impl EngineConfig {
    /// Read a required JSON file at the path selected by the host.
    pub fn load(path: &Path) -> io::Result<Self> {
        let read = || -> io::Result<Self> { Ok(serde_json::from_slice(&std::fs::read(path)?)?) };
        read().map_err(|err| io::Error::new(err.kind(), format!("{}: {err}", path.display())))
    }

    /// Resolve the host-inclusive budget. Supply the host's available parallelism
    /// for automatic sizing, or None when the platform cannot report it.
    pub fn parallelism(&self, available: impl FnOnce() -> Option<NonZeroUsize>) -> NonZeroUsize {
        self.parallelism
            .or_else(available)
            .unwrap_or(NonZeroUsize::MIN)
    }

    /// Resolve the participant budget once at host startup.
    pub fn host_parallelism(&self) -> NonZeroUsize {
        self.parallelism(|| std::thread::available_parallelism().ok())
    }

    /// Start one native team. Convert it to `crate::jobs::SharedJobs` to share
    /// the budget across physics, animation and rendering.
    #[cfg(all(
        any(feature = "animation", feature = "physics"),
        not(target_arch = "wasm32")
    ))]
    pub fn create_jobs(&self) -> io::Result<crate::jobs::JobSystem> {
        crate::jobs::JobSystem::new(self.host_parallelism())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_budget_uses_the_host_estimate_or_one() {
        for json in [
            r#"{}"#,
            r#"{"jobs":{}}"#,
            r#"{"jobs":{"parallelism":"auto"}}"#,
        ] {
            let config: EngineConfig = serde_json::from_str(json).unwrap();
            assert_eq!(config.parallelism(|| NonZeroUsize::new(12)).get(), 12);
            assert_eq!(config.parallelism(|| None).get(), 1);
        }
    }

    #[test]
    fn fixed_budget_selects_the_requested_team() {
        for n in [1, 4] {
            let config: EngineConfig =
                serde_json::from_value(serde_json::json!({"jobs":{"parallelism":n}})).unwrap();
            assert_eq!(
                config
                    .parallelism(|| panic!("fixed budget queried CPU count"))
                    .get(),
                n
            );
            assert_eq!(config.host_parallelism().get(), n);
            #[cfg(all(
                any(feature = "animation", feature = "physics"),
                not(target_arch = "wasm32")
            ))]
            assert_eq!(config.create_jobs().unwrap().parallelism().get(), n);
        }
    }

    #[test]
    fn frame_thread_is_an_independent_opt_in() {
        use super::FrameThreadPolicy::*;
        for (name, policy) in [
            ("system", System),
            ("high-qos", HighQos),
            ("cpu-sets", CpuSets),
        ] {
            let config: EngineConfig = serde_json::from_value(serde_json::json!({
                "jobs": {"parallelism": 3}, "windows": {"frame_thread": name}
            }))
            .unwrap();
            assert_eq!(config.frame_thread, policy);
            assert_eq!(serde_json::to_value(policy).unwrap(), name);
            assert_eq!(config.host_parallelism().get(), 3);
        }
        for json in [
            "{}",
            r#"{"windows":{}}"#,
            r#"{"jobs":{"parallelism":"auto"}}"#,
        ] {
            assert_eq!(
                serde_json::from_str::<EngineConfig>(json)
                    .unwrap()
                    .frame_thread,
                System
            );
        }
        for json in [
            r#"{"windows":null}"#,
            r#"{"windows":{"frame_thread":"auto"}}"#,
            r#"{"windows":{"frame_thread":null}}"#,
            r#"{"windows":{"thread":"system"}}"#,
        ] {
            assert!(serde_json::from_str::<EngineConfig>(json).is_err());
        }
    }

    #[test]
    fn malformed_budgets_fail_at_load() {
        for value in ["0", "-1", "1.5", "null", "true", "\"4\"", "\"automatic\""] {
            let json = format!(r#"{{"jobs":{{"parallelism":{value}}}}}"#);
            assert!(
                serde_json::from_str::<EngineConfig>(&json).is_err(),
                "{json}"
            );
        }
        for json in ["[]", r#"{"jobs":[4]}"#, r#"{"jobs":{"paralellism":4}}"#] {
            assert!(
                serde_json::from_str::<EngineConfig>(json).is_err(),
                "{json}"
            );
        }
    }
}
