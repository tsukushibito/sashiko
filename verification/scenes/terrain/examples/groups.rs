//! Extend an ordinary edited terrain source with repeatable scattering rules.
//! The default pilot has a traversable shelf. Keep the contact and route probes
//! used with the hand-set controls, including their camera sweeps.
#[path = "common/contacts.rs"]
mod contacts;

use sashiko::terrain::{RockInstance, RockKind};
use sashiko_world_cook::terrain::{
    TerrainCook, TerrainDocument,
    granite::{RockRule, RockSupport},
};
use std::{collections::BTreeMap, error::Error, fs::File, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(
        args.next()
            .ok_or("expected output directory, pinned terrain and optional rule")?,
    );
    let mut doc: TerrainDocument =
        serde_json::from_reader(File::open(args.next().ok_or("expected a ravine source")?)?)?;
    let rules = match args.next() {
        Some(path) => vec![serde_json::from_reader(File::open(path)?)?],
        // Cliff spacing follows the joints. Smaller debris collects much
        // closer together along bank and toe, independently of wall spans.
        None => vec![
            RockRule {
                rubble_density: 0.,
                ..RockRule::default()
            },
            RockRule {
                id: 2,
                spacing_m: 9,
                fragments: 6,
                cliff_density: 0.,
                rubble_density: 0.91,
                ..RockRule::default()
            },
        ],
    };
    let recipe = doc
        .bedrock
        .get_or_insert_default()
        .rocks
        .get_or_insert_default();
    let pins = recipe.pins.len();
    recipe.rules.clone_from(&rules);
    let cooked = TerrainCook::new(doc.clone())?;
    let field = cooked.rocks().ok_or("missing groups")?;
    let strata = cooked.bedrock().ok_or("missing geology")?;
    let bed = cooked.surface();
    let grid = bed.grid();
    let mut groups = BTreeMap::new();
    let mut counts = [0; 3];
    let mut boundary = 0;
    let mut solids = File::create(out.join("groups.csv"))?;
    writeln!(
        solids,
        "id,parent,owner_x,owner_z,prototype,kind,x,y,z,width,height,depth,embedded,exposed,min_m,max_m"
    )?;
    for &r in &field.instances {
        let RockInstance {
            id,
            owner: [i, j],
            kind,
            pose,
            prototype,
            parent,
            ..
        } = r;
        let shell = &field.library.prototypes[prototype as usize].collision;
        let support = RockSupport::inspect(bed, strata, shell, pose);
        if !support.grounded() {
            return Err(format!("invalid contact {id} {support:?}").into());
        }
        let [x, y, z] = pose.center.to_array();
        let [w, h, d] = pose.size.to_array();
        let local = grid
            .lattice([x, z])
            .map(|p| (p as usize / grid.cells()) as u16);
        boundary += usize::from(local != r.owner);
        *groups.entry(parent.unwrap_or(id)).or_insert(0_usize) += 1;
        counts[match kind {
            RockKind::Wall => 0,
            RockKind::Block => 1,
            RockKind::Scree => 2,
        }] += 1;
        writeln!(
            solids,
            "{id},{},{i},{j},{prototype},{kind:?},{x},{y},{z},{w},{h},{d},{},{},{},{}",
            parent.unwrap_or(0),
            support.embedded,
            support.exposed,
            support.min_m,
            support.max_m
        )?;
    }
    let contact = field.contacts(bed);
    let summary = serde_json::json!({
        "pins":pins,"instances":field.instances.len(),"roots":groups.len(),
        "clusters":groups.values().filter(|&&n|n>1).count(),
        "walls":counts[0],"blocks":counts[1],"scree":counts[2],
        "across_seam":boundary,"ground_contacts":contact.iter().filter(|&&v|v>0).count(),
        "max_cluster":groups.values().max(),"rules":rules
    });
    println!("{summary}");
    if field.instances.len() <= pins || boundary == 0 {
        return Err("no groups crossing seams".into());
    }
    contacts::check_walk(&cooked, &mut File::create(out.join("contact.csv"))?)?;
    serde_json::to_writer_pretty(File::create(out.join("distribution.json"))?, &summary)?;
    serde_json::to_writer_pretty(File::create(out.join("groups.json"))?, &doc)?;
    Ok(())
}
