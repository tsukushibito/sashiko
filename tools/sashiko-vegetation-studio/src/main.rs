//! One authoring document, one generator, two front ends.
mod compare;
#[cfg(all(feature = "desktop", windows))]
mod desktop;
mod document;
mod export;
mod grass;
mod herbs;
mod raster;
#[cfg(all(feature = "desktop", windows))]
mod studio;
mod texture;
use clap::{Arg, Command, value_parser};
use document::Document;
#[cfg(all(feature = "desktop", windows))]
use document::read_file;
use sashiko_vegetation_cook::tree::{LeafNormals, build_asset, grow};
use std::{fs, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn command() -> Command {
    let common = |name: &'static str, help: &'static str| {
        let mut cmd = Command::new(name)
            .about(help)
            .arg(
                Arg::new("preset")
                    .long("preset")
                    .value_name("NAME_OR_JSON")
                .help("noshiba, chigaya, susuki, susuki-summer, susuki-autumn, turf, cogon, mixed-grass, trail, plumes, grass, fern, sasa, yellow-flower, blue-flower, konara, arakashi, sugi-ravine, yamatsutsuji, sugi, keyaki, akamatsu, akamatsu-master, akamatsu-meadow, sugi-{clearing,margin,closed,dense}, or design.json")
                    .default_value("sugi"),
            )
            .arg(
                Arg::new("seed")
                    .long("seed")
                    .value_parser(value_parser!(u64)),
            )
            .arg(Arg::new("season").long("season").value_parser(["summer", "autumn"])
                .help("Switch silvergrass foliage and panicles without changing placement"))
            .arg(Arg::new("patch").long("patch").action(clap::ArgAction::SetTrue).help("Group multiple plants into a patch"))
            .arg(Arg::new("age").long("age").value_parser(value_parser!(u16)))
            .arg(
                Arg::new("leaf-normals")
                    .long("leaf-normals")
                    .value_parser(LeafNormals::ALL.map(LeafNormals::name))
                    .help("Transfer leaf normals from branch and/or crown envelopes"),
            )
            .arg(
                Arg::new("habitat")
                    .long("habitat")
                    .value_parser(["open", "edge", "forest"]),
            );
        for field in sashiko_vegetation_cook::herb::Parameter::ALL {
            cmd = cmd.arg(
                Arg::new(field.name())
                    .long(field.name())
                    .value_parser(value_parser!(f32))
                    .help_heading("Ground cover"),
            );
        }
        cmd
    };
    let output = || {
        Arg::new("out")
            .long("out")
            .value_parser(value_parser!(PathBuf))
            .required(true)
    };
    let count = || {
        Arg::new("count")
            .long("count")
            .value_parser(value_parser!(u32).range(1..=1024))
            .default_value("1")
    };
    let command = Command::new("vegetation");
    #[cfg(all(feature = "desktop", windows))]
    let command = command.subcommand(desktop::command(
        common("edit", "Open the 3D vegetation editor").arg(output()),
    ));
    command
        .about("Vegetation studio • noshiba, chigaya, susuki, susuki-summer, susuki-autumn, turf, cogon, mixed-grass, trail, plumes, grass, fern, sasa, yellow-flower, blue-flower, konara, arakashi, sugi-ravine, yamatsutsuji, sugi, keyaki, akamatsu, sugi-clearing, sugi-margin, sugi-closed, sugi-dense")
        .arg_required_else_help(true)
        .arg(Arg::new("library").long("library").global(true).value_parser(value_parser!(PathBuf)).conflicts_with("materials").help("Project asset catalog. --preset selects a library ID"))
        .arg(
            Arg::new("materials")
                .long("materials")
                .global(true)
                .value_parser(value_parser!(PathBuf))
                .help("Directory of <material>_bark.png and <material>_twigs.png"),
        )
        .subcommand(common("stand-profile", "Write only the runtime selection settings").arg(output()))
        .subcommand(common("stand", "Cook a runtime grass stand").arg(output()))
        .subcommand(common("game", "Cook tree LODs, material maps and glTF from konara, arakashi, sugi-ravine, yamatsutsuji, akamatsu-meadow, akamatsu-master or a saved design").arg(output()))
        .subcommand(common("design", "Save an editable preset without generating a mesh").arg(output()))
        .subcommand(common(
            "validate",
            "Check a document without growing a plant",
        ))
        .subcommand(
            common(
                "generate",
                "Export a plant with textures and recipe. akamatsu-master writes a single full-resolution glTF",
            )
            .arg(output()),
        )
        .subcommand(
            common(
                "batch",
                "Export a sequence of seeds in separate directories",
            )
            .arg(Arg::new("habitats").long("habitats")
                .action(clap::ArgAction::SetTrue)
                .help("Woodland batch of three: open, forest edge (+X), interior"))
            .arg(count())
            .arg(output()),
        )
        .subcommand(
            common("compare", "Compare tree growth stages or ground-cover LODs at fixed seeds")
                .arg(count())
                .arg(output()),
        )
        .subcommand(
            Command::new("valley")
                .about("Cook all shared valley prototypes")
                .arg(Arg::new("herb-design").long("herb-design")
                    .action(clap::ArgAction::Append).value_parser(value_parser!(PathBuf))
                    .help("Override one species per JSON file. Valley uses seeds 42–45 and its own patch layout. Each resulting radius must be within 0.01–5 m."))
                .arg(output()),
        )
}

/// Packaged copies resolve all inputs next to the executable. A missing
/// packaged asset is an error even on a machine with the source checkout.
fn packaged_assets() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("sashiko-package.json")
        .is_file()
        .then(|| dir.join("vegetation"))
}

fn arguments() -> clap::ArgMatches {
    #[cfg(all(windows, feature = "desktop"))]
    if std::env::args_os().len() == 1
        && let Some(bundle) = packaged_assets()
    {
        let out = bundle.with_file_name("exports");
        return command().get_matches_from([
            "vegetation".into(),
            "edit".into(),
            "--out".into(),
            out.into_os_string(),
        ]);
    }
    command().get_matches()
}

fn source_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.ends_with("tools/sashiko-vegetation-studio"))
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())
}

fn run() -> Result<()> {
    let parsed = arguments();
    let Some((name, args)) = parsed.subcommand() else {
        return Err("specify a command".into());
    };
    let mut materials = args
        .get_one::<PathBuf>("materials")
        .cloned()
        .unwrap_or_else(|| {
            packaged_assets()
                .unwrap_or_else(source_dir)
                .join("materials")
        });
    if name == "valley" {
        let paths = args
            .get_many::<PathBuf>("herb-design")
            .into_iter()
            .flatten();
        let herbs = herbs::Valley::prepare(paths.map(|p| p.as_path()))?;
        let out = args.get_one::<PathBuf>("out").unwrap();
        export::valley(&materials, out)?;
        return herbs.write(out);
    }
    let project = args
        .get_one::<PathBuf>("library")
        .map(|dir| sashiko_asset_library::Library::open(dir))
        .transpose()?;
    let design = if let Some(lib) = &project {
        let entry = lib.get(args.get_one::<String>("preset").unwrap())?;
        let design: Document =
            serde_json::from_value(entry.design.clone().ok_or("expected vegetation design")?)?;
        if matches!(&design, Document::Grass(_))
            && !matches!(name, "validate" | "design" | "stand-profile")
        {
            let inputs = args.get_one::<PathBuf>("out").unwrap().join("inputs");
            fs::create_dir_all(&inputs)?;
            for (role, file) in [
                ("fibre", "grass_fibre.png"),
                ("soil", "soil.png"),
                ("soil-normal", "soil_normal.png"),
            ] {
                let bytes = lib.image(entry, role)?;
                fs::write(inputs.join(file), bytes)?;
            }
            materials = inputs;
        }
        if let Document::Tree(tree) = &design {
            let name = &tree.species.material;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err("invalid material key".into());
            }
            for role in ["bark", "twigs"] {
                let data = lib.image(entry, role)?;
                if let Ok(Some(out)) = args.try_get_one::<PathBuf>("out") {
                    materials = out.join("inputs");
                    fs::create_dir_all(&materials)?;
                    fs::write(materials.join(format!("{name}_{role}.png")), data)?;
                }
            }
        }
        Some(design)
    } else {
        None
    };
    let d = Document::from_library(args, design)?;
    if name == "validate" {
        println!("{} • seed {} • valid", d.name(), d.seed());
        return Ok(());
    }
    let out = args.get_one::<PathBuf>("out").unwrap();
    if name == "game" && !matches!(d, Document::Woodland(_)) {
        let Document::Pine(design) = &d else {
            return Err("game requires a woodland or red pine design".into());
        };
        return export::game::pine(out, design, &materials);
    }
    if matches!(name, "stand" | "stand-profile") {
        let Document::Grass(g) = &d else {
            return Err("expected a grass stand".into());
        };
        if !matches!(g.plot, sashiko_vegetation_cook::grass::Plot::Stand) {
            return Err("expected a grass stand".into());
        }
        if name == "stand-profile" {
            fs::create_dir_all(out)?;
            grass::profile(g).write(&mut fs::File::create(out.join("profile"))?)?;
            return Ok(());
        }
    }
    if name == "design" {
        fs::create_dir_all(out)?;
        fs::write(out.join("design.json"), serde_json::to_vec_pretty(&d)?)?;
        return Ok(());
    }
    #[cfg(all(feature = "desktop", windows))]
    if name == "edit" {
        return desktop::run(d, materials, out, args, project.as_ref())
            .map_err(|e| e.to_string().into());
    }
    let count = match name {
        "batch" | "compare" => *args.get_one::<u32>("count").unwrap(),
        _ => 1,
    };
    let habitats = name == "batch" && args.get_flag("habitats");
    if habitats && (count != 3 || !matches!(&d, Document::Woodland(_))) {
        return Err("--habitats requires a woodland design and --count 3".into());
    }
    let first = d.seed();
    let last = first
        .checked_add(u64::from(count - 1))
        .ok_or("seed range overflows")?;
    fs::create_dir_all(out)?;
    let destination = |prefix: &str, seed| {
        if name == "batch" {
            out.join(format!("{prefix}-{seed}"))
        } else {
            out.clone()
        }
    };
    match d {
        Document::Woodland(p) => {
            use sashiko_vegetation_cook::tree::woodland;
            if name == "compare" {
                return Err("Use edit and the A/B controls to compare woodland designs".into());
            }
            let maps = texture::Maps::woodland(p.species);
            let forms = p.habitats();
            for seed in first..=last {
                let mut p = if habitats {
                    forms[(seed - first) as usize].clone()
                } else {
                    p.clone()
                };
                p.seed = seed;
                let model = woodland::grow(&p, || false)?;
                let levels = model.asset.lods.each_ref().map(|l| l.triangles());
                println!(
                    "{} {seed} {:.2} m {levels:?}",
                    p.species.key(),
                    model.asset.height
                );
                export::gltf(
                    &destination(p.species.key(), seed),
                    &p,
                    &model.asset,
                    &maps,
                    Some(&model.specimen),
                )?;
            }
        }
        Document::Pine(mut p) => {
            use sashiko_vegetation_cook::tree::pine;
            if name == "compare" {
                return Err(
                    "compare authoring masters with edit --study or the A/B controls".into(),
                );
            }
            let bank = texture::pine::Bank::load(&materials, false)?;
            for seed in first..=last {
                p.seed = seed;
                let now = std::time::Instant::now();
                let model = pine::generate(&p, || false)?;
                println!(
                    "{} {seed}: {:?}, {} triangles, generated in {:?}",
                    pine::PRESET,
                    model.counts,
                    model.triangles(),
                    now.elapsed()
                );
                export::pine(&destination(pine::PRESET, seed), &p, &model, &bank)?;
            }
        }
        Document::Grass(mut g) => {
            let mut cache = grass::Cache::default();
            for seed in first..=last {
                g.seed = seed;
                let now = std::time::Instant::now();
                let model = cache.build(&g, &materials, || false)?;
                println!(
                    "{} {:?} plants, {} triangles, generated in {:?}",
                    g.name(),
                    model.mesh.count,
                    model.mesh.triangles,
                    now.elapsed()
                );
                let vertices: usize = model
                    .mesh
                    .sections
                    .iter()
                    .map(|p| p.mesh.vertices.len())
                    .sum();
                println!("{vertices} reference vertices");
                if let Some(levels) = &model.levels {
                    println!(
                        "LOD triangles {:?}",
                        levels.layers.each_ref().map(|l| l.triangles())
                    );
                }
                let folder = destination(g.name(), seed);
                if name == "compare" {
                    model.compare(&folder)?
                } else if name == "stand" {
                    model.stand(&folder)?
                } else {
                    model.export(&folder)?
                }
            }
        }
        Document::Herb(mut h) => {
            for seed in first..=last {
                h.seed = seed;
                herbs::generate(&h, &destination(h.herb.name(), seed), name == "compare")?;
            }
        }
        Document::Tree(mut t) => {
            let maps = texture::Maps::load(&materials, &t.species.material)?;
            if name == "compare" {
                return compare::run(*t, count, &maps, out);
            }
            for seed in first..=last {
                t.growth.seed = seed;
                let tree = grow(&t)?;
                let asset = build_asset(&tree)?;
                let path = destination("tree", seed);
                export::gltf(&path, &t, &asset, &maps, None)?;
                println!(
                    "{}: {} segments, {:.2} m, {:?} triangles",
                    path.display(),
                    tree.segments().len(),
                    asset.height,
                    asset.lods.each_ref().map(|l| l.triangles())
                );
            }
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vegetation: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
