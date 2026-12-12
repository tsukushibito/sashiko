use crate::core::program::ShaderImportError;

/// Requested at scene preparation, never changed mid-frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DdgiTraceMode {
    #[default]
    Auto,
    Hardware,
    Sdf,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DdgiPath {
    Hardware,
    Sdf,
    /// Retain the scene's baked lighting or environment without binding DDGI.
    SceneLighting,
}
pub struct DdgiSelection<T> {
    pub path: DdgiPath,
    pub reason: &'static str,
    pub prepared: T,
}
impl DdgiTraceMode {
    /// Lazily open just the selected device and assets. A probe returns None
    /// only for an unavailable profile, missing optional asset or unsupported
    /// capacity. Corruption, device failures and other errors must propagate.
    pub fn prepare<T, E: From<ShaderImportError>>(
        self,
        hardware: impl FnOnce() -> Result<Option<T>, E>,
        sdf: impl FnOnce() -> Result<Option<T>, E>,
        scene_lighting: impl FnOnce() -> Result<T, E>,
    ) -> Result<DdgiSelection<T>, E> {
        if self != Self::Sdf {
            if let Some(prepared) = hardware()? {
                return Ok(DdgiSelection {
                    path: DdgiPath::Hardware,
                    reason: "hardware ray query available",
                    prepared,
                });
            }
            if self == Self::Hardware {
                return Err(
                    ShaderImportError::InvalidDescriptor("hardware DDGI unavailable").into(),
                );
            }
        }
        if let Some(prepared) = sdf()? {
            return Ok(DdgiSelection {
                path: DdgiPath::Sdf,
                reason: if self == Self::Sdf {
                    "SDF requested"
                } else {
                    "hardware DDGI unavailable"
                },
                prepared,
            });
        }
        if self == Self::Sdf {
            return Err(ShaderImportError::InvalidDescriptor("SDF DDGI unavailable").into());
        }
        Ok(DdgiSelection {
            path: DdgiPath::SceneLighting,
            reason: "no supported DDGI profile",
            prepared: scene_lighting()?,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_preparation_is_lazy_and_failures_are_not_capability_misses() {
        let yes = || Ok::<_, ShaderImportError>(Some(()));
        let no = || Ok::<_, ShaderImportError>(None);
        let never = || panic!("unselected allocation");
        assert_eq!(
            DdgiTraceMode::Auto
                .prepare(yes, never, || panic!())
                .unwrap()
                .path,
            DdgiPath::Hardware
        );
        assert_eq!(
            DdgiTraceMode::Auto
                .prepare(no, yes, || panic!())
                .unwrap()
                .path,
            DdgiPath::Sdf
        );
        assert_eq!(
            DdgiTraceMode::Auto.prepare(no, no, || Ok(())).unwrap().path,
            DdgiPath::SceneLighting
        );
        assert!(DdgiTraceMode::Sdf.prepare(never, no, || panic!()).is_err());
        assert!(
            DdgiTraceMode::Hardware
                .prepare(no, never, || panic!())
                .is_err()
        );
        assert!(
            DdgiTraceMode::Auto
                .prepare(
                    no,
                    || Err(ShaderImportError::InvalidDescriptor("corrupt")),
                    || panic!()
                )
                .is_err()
        );
    }
}
