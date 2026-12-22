//! Preserve index order for the publisher. A change to a single cluster does
//! not rehash, copy or re-encode the shared rock library.
use super::*;
use sashiko_asset::terrain::formations::{
    Formations, PrototypePages, RockCatalog, encode_mesh, encode_sites,
};
use sashiko_terrain::{RockField, RockLibrary, RockMaterial};

#[derive(Clone)]
pub(super) enum Payload {
    Encoded(Arc<Vec<u8>>),
    Color(Arc<RockMaterial>),
    Relief(Arc<RockMaterial>),
    Weather(Arc<RockMaterial>),
}

impl Payload {
    pub(super) fn bytes(&self) -> &[u8] {
        match self {
            Self::Encoded(v) => v,
            Self::Color(m) => &m.color,
            Self::Relief(m) => &m.relief,
            Self::Weather(m) => &m.weather,
        }
    }
}

#[derive(Clone)]
pub(super) struct Shared {
    library: Arc<RockLibrary>,
    pub(super) prototypes: Vec<PrototypePages>,
    pub(super) maps: [BlobRef; 3],
    pub(super) objects: Vec<Payload>,
}

impl Shared {
    pub(super) fn new(library: &Arc<RockLibrary>) -> io::Result<Self> {
        library.validate().map_err(crate::invalid)?;
        let material = &library.material;
        let mut objects = vec![
            Payload::Color(material.clone()),
            Payload::Relief(material.clone()),
            Payload::Weather(material.clone()),
        ];
        let maps = std::array::from_fn(|i| BlobRef::of(objects[i].bytes()));
        let mut mesh = |m| Ok::<_, io::Error>(record(&mut objects, encode_mesh(m)?));
        let mut prototypes = Vec::with_capacity(library.prototypes.len());
        for p in &library.prototypes {
            prototypes.push(PrototypePages {
                error: p.error,
                lods: [mesh(&p.lods[0])?, mesh(&p.lods[1])?, mesh(&p.lods[2])?],
                collision: mesh(&p.collision)?,
                indirect: mesh(&p.indirect)?,
            });
        }
        Ok(Self {
            library: library.clone(),
            prototypes,
            maps,
            objects,
        })
    }

    fn catalog(
        &self,
        objects: &mut Vec<Payload>,
        field: &RockField,
        grid: sashiko_terrain::TerrainGrid,
    ) -> io::Result<RockCatalog> {
        field.validate_placements(grid).map_err(crate::invalid)?;
        objects.extend_from_slice(&self.objects);
        let mut placements = vec![Vec::new(); grid.tile_count()];
        for instance in &field.instances {
            let i = grid
                .tile_index(instance.owner)
                .ok_or_else(|| crate::invalid("invalid owner"))?;
            placements[i].push(instance);
        }
        let placements = placements
            .into_iter()
            .map(|group| Ok(record(objects, serde_json::to_vec(&group)?)))
            .collect::<io::Result<_>>()?;
        Ok(RockCatalog {
            mineral_surface: field.mineral_surface,
            edge: self.library.material.edge,
            period_m: self.library.material.period_m,
            maps: self.maps,
            prototypes: self.prototypes.clone(),
            placements,
        })
    }
}

pub(super) fn record(objects: &mut Vec<Payload>, bytes: Vec<u8>) -> BlobRef {
    let page = BlobRef::of(&bytes);
    objects.push(Payload::Encoded(Arc::new(bytes)));
    page
}

pub(super) fn encode(
    objects: &mut Vec<Payload>,
    cook: Option<&TerrainCook>,
    prior: Option<&TerrainBuild>,
) -> io::Result<(Option<Formations>, Option<Arc<Shared>>)> {
    let Some(cook) = cook else {
        return Ok((None, None));
    };
    let Some(map) = cook.bedrock() else {
        return Ok((None, None));
    };
    let grid = map.grid();
    let sites = grid
        .tiles()
        .map(|id| record(objects, encode_sites(map.tile(id).unwrap())))
        .collect();
    let mut shared = None;
    let rocks = if let Some(field) = cook.rocks() {
        let frozen = match prior
            .and_then(|p| p.shared.as_ref())
            .filter(|s| Arc::ptr_eq(&s.library, &field.library))
        {
            Some(cached) => cached.clone(),
            None => Arc::new(Shared::new(&field.library)?),
        };
        let catalog = frozen.catalog(objects, field, grid)?;
        shared = Some(frozen);
        Some(catalog)
    } else {
        None
    };
    Ok((Some(Formations { sites, rocks }), shared))
}
