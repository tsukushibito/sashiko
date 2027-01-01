use crate::invalid;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, fmt, fs, io, path::Path, str::FromStr};

fn parse_hex<const N: usize>(s: &str) -> io::Result<[u8; N]> {
    fn digit(b: u8) -> io::Result<u8> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(invalid("expected lowercase hexadecimal")),
        }
    }
    if s.len() != N * 2 {
        return Err(invalid("incorrect hexadecimal identifier length"));
    }
    let mut result = [0; N];
    for (dst, pair) in result.iter_mut().zip(s.as_bytes().as_chunks::<2>().0) {
        *dst = digit(pair[0])? * 16 + digit(pair[1])?;
    }
    Ok(result)
}

macro_rules! identifier {
    ($name:ident, $len:literal) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; $len]);
        impl FromStr for $name {
            type Err = io::Error;
            fn from_str(s: &str) -> io::Result<Self> {
                Ok(Self(parse_hex(s)?))
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                for byte in &self.0 {
                    write!(f, "{byte:02x}")?;
                }
                Ok(())
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct ReadId;
                impl serde::de::Visitor<'_> for ReadId {
                    type Value = $name;
                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("a lowercase hexadecimal identifier")
                    }
                    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Self::Value, E> {
                        s.parse().map_err(E::custom)
                    }
                }
                d.deserialize_str(ReadId)
            }
        }
    };
}

identifier!(AssetId, 16);
identifier!(Digest, 32);

impl AssetId {
    pub const fn from_u128(value: u128) -> Self {
        Self(value.to_be_bytes())
    }
}

impl Digest {
    pub const fn to_bytes(self) -> [u8; 32] {
        self.0
    }

    pub fn from_sha256(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlobRef {
    pub hash: Digest,
    pub size: u64,
}

impl BlobRef {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            hash: Digest::of(bytes),
            size: bytes.len() as u64,
        }
    }
}

/// Texture channels in their serialized catalog and material order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialSlot {
    BaseColor,
    Normal,
    Orm,
    Emissive,
}
impl MaterialSlot {
    pub const ALL: [Self; 4] = [Self::BaseColor, Self::Normal, Self::Orm, Self::Emissive];

    pub const fn index(self) -> usize {
        self as usize
    }
    pub const fn is_srgb(self) -> bool {
        matches!(self, Self::BaseColor | Self::Emissive)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Primitive {
    pub mesh: BlobRef,
    pub material: BlobRef,
    /// Exactly one reference per reachable map in template order.
    pub images: Vec<BlobRef>,
    /// Joint influences in the mesh's vertex order. Absent on rigid parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<BlobRef>,
}

/// One imported model. A rigged model also owns its rest skeleton and the
/// clips from its source file, all bound to that skeleton by digest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equipment {
    pub primitives: Vec<Primitive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<BlobRef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clips: BTreeMap<String, BlobRef>,
}

impl Equipment {
    fn check(&self) -> Result<(), &'static str> {
        if self.primitives.is_empty() {
            return Err("no primitives");
        }
        if self.rig.is_none()
            && (!self.clips.is_empty() || self.primitives.iter().any(|p| p.skin.is_some()))
        {
            return Err("skins or clips without a skeleton");
        }
        Ok(())
    }

    fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.primitives
            .iter()
            .flat_map(|part| {
                [&part.mesh, &part.material]
                    .into_iter()
                    .chain(&part.images)
                    .chain(&part.skin)
            })
            .chain(&self.rig)
            .chain(self.clips.values())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Catalog {
    pub version: u32,
    pub assets: BTreeMap<AssetId, Equipment>,
}

impl Catalog {
    pub const VERSION: u32 = 3;

    pub fn new(assets: BTreeMap<AssetId, Equipment>) -> Self {
        Self {
            version: Self::VERSION,
            assets,
        }
    }

    /// Read one immutable generation, verifying its content address and format.
    pub fn decode(bytes: &[u8], id: Digest) -> io::Result<Self> {
        if Digest::of(bytes) != id {
            return Err(invalid("catalog digest mismatch"));
        }
        #[derive(Deserialize)]
        struct Record {
            version: u32,
            #[serde(deserialize_with = "read_assets")]
            assets: BTreeMap<AssetId, Equipment>,
        }
        let Record { version, assets } = serde_json::from_slice(bytes).map_err(invalid)?;
        if version != Self::VERSION {
            return Err(invalid(format!("unsupported catalog version {version}")));
        }
        for (asset, equipment) in &assets {
            equipment
                .check()
                .map_err(|e| invalid(format!("equipment {asset}: {e}")))?;
        }
        Ok(Self { version, assets })
    }

    /// Payloads referenced by every model, including shared objects.
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.assets.values().flat_map(Equipment::objects)
    }
}

// An ambiguous ID must never silently replace another definition while importing JSON.
fn read_assets<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<AssetId, Equipment>, D::Error> {
    struct Assets;
    impl<'de> serde::de::Visitor<'de> for Assets {
        type Value = BTreeMap<AssetId, Equipment>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("unique equipment IDs")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut assets = BTreeMap::new();
            while let Some((id, equipment)) = map.next_entry()? {
                if assets.insert(id, equipment).is_some() {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate equipment {id}"
                    )));
                }
            }
            Ok(assets)
        }
    }
    deserializer.deserialize_map(Assets)
}

/// Pins one validated catalog. Resolution never reopens the mutable current pointer.
#[derive(Debug)]
pub struct Generation {
    id: Digest,
    catalog: Catalog,
    #[cfg(feature = "metrics")]
    lookups: std::sync::atomic::AtomicU64,
}

impl Generation {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref();
        let current = fs::read_to_string(root.join("current"))?;
        Self::open_id(root, current.trim_end().parse()?)
    }

    pub fn open_id(root: impl AsRef<Path>, id: Digest) -> io::Result<Self> {
        let bytes = fs::read(root.as_ref().join("catalogs").join(id.to_string()))?;
        let catalog = Catalog::decode(&bytes, id)?;
        Ok(Self {
            id,
            catalog,
            #[cfg(feature = "metrics")]
            lookups: Default::default(),
        })
    }

    pub fn id(&self) -> &Digest {
        &self.id
    }
    pub fn equipment(&self, id: &AssetId) -> io::Result<&Equipment> {
        #[cfg(feature = "metrics")]
        self.lookups
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.catalog.assets.get(id).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, format!("unknown equipment {id}"))
        })
    }
    #[cfg(feature = "metrics")]
    pub fn lookups(&self) -> u64 {
        self.lookups.load(std::sync::atomic::Ordering::Relaxed)
    }
}
