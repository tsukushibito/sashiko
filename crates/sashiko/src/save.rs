//! Versioned JSON saves and settings. Use one snapshot writer per slot.
//! Native slots also support locked read-modify-write updates.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::{RawValue, to_raw_value};
use std::io;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::{SaveSlot, SaveWriter};
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{SaveSlot, SaveWriter, user_directory};

pub trait SaveData: Serialize + DeserializeOwned + Default {
    const VERSION: u32;
    /// Called after loading and before publication, including after migration.
    fn validate(&self) -> io::Result<()> {
        Ok(())
    }
    /// Applications can migrate earlier versions while retaining the original save on error.
    fn migrate(version: u32, _: serde_json::Value) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported save version {version}"),
        ))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    version: u32,
    #[serde(borrow)]
    data: &'a RawValue,
    // Files written before checksums have only version and data.
    #[serde(default, deserialize_with = "read_checksum")]
    crc32: Option<u32>,
}

// A missing field is legacy. A present but null checksum is malformed.
fn read_checksum<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(d).map(Some)
}

fn checksum(version: u32, data: &RawValue) -> u32 {
    let mut hash = crc32fast::Hasher::new();
    hash.update(&version.to_le_bytes());
    hash.update(data.get().as_bytes());
    hash.finalize()
}

fn encode<T: SaveData>(value: &T) -> io::Result<String> {
    value.validate()?;
    let data = to_raw_value(value)?;
    Ok(serde_json::to_string(&Envelope {
        version: T::VERSION,
        data: &data,
        crc32: Some(checksum(T::VERSION, &data)),
    })?)
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn decode<T: SaveData>(bytes: &[u8]) -> io::Result<T> {
    let Envelope {
        version,
        data,
        crc32,
    } = serde_json::from_slice(bytes).map_err(invalid)?;
    if crc32.is_some_and(|expected| checksum(version, data) != expected) {
        return Err(invalid("save checksum mismatch"));
    }
    let value: T = match version.cmp(&T::VERSION) {
        std::cmp::Ordering::Equal => serde_json::from_str(data.get()).map_err(invalid)?,
        std::cmp::Ordering::Less => {
            T::migrate(version, serde_json::from_str(data.get()).map_err(invalid)?)
                .map_err(invalid)?
        }
        std::cmp::Ordering::Greater => {
            return Err(invalid(format!(
                "save version {version} requires a newer application"
            )));
        }
    };
    value.validate().map_err(invalid)?;
    Ok(value)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
