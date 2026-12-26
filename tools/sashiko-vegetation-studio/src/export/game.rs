//! Playable tree, independent of the inspection pedestal and the full
//! authoring export. Both files are required for enhanced terrain playback.
use super::*;
use crate::texture::pine::{Bank, Maps as PineMaps, Sprays};
use sashiko_vegetation_cook::{
    cook::{Part, Surface},
    tree::pine::{
        Design as PineDesign, Surface as Organ,
        game::{self, Skin, TreeDetail},
    },
};
use sha2::{Digest, Sha256};
use std::sync::Arc;

fn bc3(extent: [u32; 2], mut pixels: &[u8], srgb: bool) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let settings = texpresso::Params {
        weights: if srgb {
            texpresso::COLOUR_WEIGHTS_PERCEPTUAL
        } else {
            texpresso::COLOUR_WEIGHTS_UNIFORM
        },
        ..Default::default()
    };
    for lod in 0..Skin::mips(extent)? {
        let [w, h] = extent.map(|x| (x >> lod) as usize);
        let (mip, tail) = pixels.split_at(4 * w * h);
        let start = data.len();
        data.resize(start + w * h, 0);
        texpresso::Format::Bc3.compress(mip, w, h, settings, &mut data[start..]);
        pixels = tail;
    }
    Ok(data)
}

fn skin(
    m: &PineMaps,
    organ: Organ,
    shell: bool,
    sprays: Option<&Sprays>,
) -> Result<(Surface, Skin)> {
    let extent = [m.color.side as u32, m.color.height() as u32];
    let leaf = organ == Organ::Needle;
    let [rgba, normal, response] = if let Some(sprays) = sprays {
        sprays.levels()
    } else {
        let normal = if shell {
            m.shell_mips()
        } else {
            m.levels(organ, 1)
        };
        [m.levels(organ, 0), normal, m.levels(organ, 2)]
    };
    // A compact plain base level is sufficient for legacy forest consumers
    // and the directional canopy. Keep the fine mask for the needle sheets.
    let offset = if leaf { 0 } else { m.color.pixels.len() * 5 };
    let base = if leaf { extent } else { extent.map(|v| v / 4) };
    let mut surface = Surface {
        extent: base,
        rgba: rgba[offset..offset + (base[0] * base[1] * 4) as usize].into(),
        factor: [1.; 4],
        cutoff: leaf.then_some(cooked::ALPHA_CUTOFF as f32),
    };
    // The plain tree still uses a hard cutout. Only the enhanced BC3
    // companion samples the calibrated probabilities of the far tiles.
    if let Some(sprays) = sprays {
        let far = sprays.maps.color.pixels.len() * 3 / 4;
        Arc::make_mut(&mut surface.rgba)[far * 4..]
            .copy_from_slice(sprays.maps.color.pixels[far..].as_flattened());
    }
    let channels = [
        bc3(extent, &rgba, true)?,
        bc3(extent, &normal, false)?,
        bc3(extent, &response, false)?,
    ];
    Ok((surface, Skin { extent, channels }))
}

pub(crate) fn pine(out: &Path, design: &PineDesign, materials: &Path) -> Result<()> {
    let bank = Bank::load(materials, false)?;
    write(out, design, &bank)
}

pub(crate) fn write(out: &Path, design: &PineDesign, bank: &Bank) -> Result<()> {
    let game::Game {
        shoots,
        mut levels,
        trunk,
        atlas,
        bark,
        shadow,
        height,
        patch,
        axis,
        original_triangles,
    } = game::build(design)?;
    let wood_uv = levels[1][0].vertices.iter().map(|v| v.uv).collect();
    for mesh in &mut levels[1] {
        for v in &mut mesh.vertices {
            v.uv = trunk.uv(v.uv);
        }
    }
    let sprays = Sprays::new(atlas);
    let contact = game::contact::bake(&levels[1][0], &levels[0][0], &bark);
    let exposure = crate::texture::Image {
        side: game::Chart::WIDTH,
        // BC3 stores alpha independently of the low-precision colour block.
        pixels: contact.stem,
    };
    let stem_visibility = bc3(
        [game::Chart::WIDTH as u32, game::Chart::HEIGHT as u32],
        &exposure.mips(sashiko_material_cook::mip::Filter::Linear),
        false,
    )?;
    let mut stem = PineMaps::stem(
        &trunk,
        &exposure.pixels,
        &bank.0[Organ::Bole as usize],
        &bank.0[Organ::OuterBark as usize],
    );
    let organs = [
        Organ::Root,
        Organ::Bole,
        Organ::Limb,
        Organ::Needle,
        Organ::OuterBark,
        Organ::Bole,
    ];
    let mut maps = organs.map(|kind| &bank.0[kind as usize]);
    let mut roots = PineMaps::roots(&trunk, &contact.roots, maps[0], maps[4], &stem);
    maps[0] = &roots;
    maps[1] = &stem;
    maps[3] = &sprays.maps;
    let sprays = &sprays;
    let textures = std::thread::scope(|scope| {
        let jobs = maps
            .into_iter()
            .zip(organs)
            .enumerate()
            .map(|(i, (m, kind))| {
                scope.spawn(move || skin(m, kind, i < 2, (kind == Organ::Needle).then_some(sprays)))
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .map(|j| j.join().map_err(|_| "pine skin worker panicked")?)
            .collect::<Result<Vec<_>>>()
    })?;
    let (surfaces, skins): (Vec<_>, Vec<_>) = textures.into_iter().unzip();
    let parts = levels
        .into_iter()
        .zip(surfaces)
        .map(|(level, surface)| Part {
            levels: level.map(Arc::new),
            surface,
        })
        .collect();
    let tree = cook_tree(TreeSource::Levels(parts))?;
    let model = tree.encode();
    let detail = TreeDetail {
        shoots,
        skins: skins.try_into().map_err(|_| "missing pine material")?,
        bark,
        shadow,
        wood_uv,
        stem_visibility,
        plate_visibility: contact.plates,
    };
    let bytes = detail.encode(Sha256::digest(&model).into())?;
    fs::create_dir_all(out)?;
    fs::write(out.join("model.tree"), &model)?;
    fs::write(out.join("model.bark"), &bytes)?;
    // The portable inspections use ordinary PBR glTF. The renderer chooses
    // the raised bark separately, so it never enters the normal LOD export.
    let mut names = Vec::new();
    let mut bindings = Vec::new();
    roots.flatten_opening();
    stem.flatten_opening();
    for (m, kind) in [&roots, &stem, &bank.0[Organ::Limb as usize], &sprays.maps]
        .into_iter()
        .zip(organs)
    {
        let name = format!("{kind:?}").to_ascii_lowercase();
        let first = names.len();
        for (suffix, image) in [("color", &m.color), ("normal", &m.normal), ("orm", &m.orm)] {
            let file = format!("{name}-{suffix}.png");
            image.save_png(&out.join(&file))?;
            names.push(file);
        }
        let mut pbr = foliage(&name, first);
        if kind != Organ::Needle {
            pbr.as_object_mut().unwrap().remove("alphaMode");
            pbr.as_object_mut().unwrap().remove("alphaCutoff");
        }
        bindings.push(pbr);
    }
    let files = names.iter().map(String::as_str).collect::<Vec<_>>();
    let mut views = Vec::new();
    let mut counts = Vec::new();
    for level in 0..3 {
        let prim: Vec<_> = tree
            .parts
            .iter()
            .map(|p| p.levels[level].as_ref())
            .collect();
        counts.push(prim.iter().map(|p| p.indices.len() / 3).collect::<Vec<_>>());
        views.push(write_level(
            out,
            &format!("akamatsu-{level}"),
            &prim,
            &files,
            &json!(bindings),
        )?);
    }
    json_file(&out.join("preset.json"), design)?;
    let summary = json!({"schema":1,"height_m":height,"trunk_radius_m":design.diameter_cm*0.005,
        "stem":game::stem_profile(design)?,
        "patch":patch.to_array(),"axis":axis.to_array(),"master_triangles":original_triangles,
        "shoots":detail.shoots.len(),
        "needle_pairs":detail.shoots.iter().map(|s| s.bud[3] as usize).sum::<usize>(),
        "triangles":counts,"parts":["root","bole","limb","needle"],"bark_triangles":detail.bark.mesh.indices.len()/3,
        "meshlets":detail.bark.meshlet_count(),"pages":detail.bark.pages.len(),"shadow_triangles":detail.shadow.faces.len(),
        "tree_bytes":model.len(),"bark_bytes":bytes.len(),"levels":views,"wind_format":WIND_FORMAT});
    println!("{summary}");
    json_file(&out.join("tree.json"), &summary)
}
