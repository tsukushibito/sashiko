//! One authoring document, one generator, two front ends.
mod compare;
#[cfg(all(feature = "desktop", windows))]
mod desktop;
mod export;
#[cfg(all(feature = "desktop", windows))]
mod studio;
mod texture;
use clap::{Arg, Command, value_parser};
use sashiko_vegetation::{Design, Habitat, PRESETS, build_asset, grow};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn command() -> Command {
    let common = |name: &'static str, help: &'static str| {
        Command::new(name)
            .about(help)
            .arg(
                Arg::new("preset")
                    .long("preset")
                    .value_name("NAME_OR_JSON")
                    .default_value("sugi"),
            )
            .arg(
                Arg::new("seed")
                    .long("seed")
                    .value_parser(value_parser!(u64)),
            )
            .arg(Arg::new("age").long("age").value_parser(value_parser!(u16)))
            .arg(
                Arg::new("habitat")
                    .long("habitat")
                    .value_parser(["open", "edge", "forest"]),
            )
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
        common("edit", "Open the 3D tree editor").arg(output()),
    ));
    command
        .about("Offline tree studio • built-in presets: sugi, keyaki, akamatsu")
        .arg_required_else_help(true)
        .arg(
            Arg::new("materials")
                .long("materials")
                .global(true)
                .value_parser(value_parser!(PathBuf))
                .help("Directory of <material>_bark.png and <material>_twigs.png"),
        )
        .subcommand(common(
            "validate",
            "Check a document without growing a tree",
        ))
        .subcommand(
            common(
                "generate",
                "Export three glTF levels, textures, wind weights and recipe",
            )
            .arg(output()),
        )
        .subcommand(
            common(
                "batch",
                "Export a sequence of seeds in separate directories",
            )
            .arg(count())
            .arg(output()),
        )
        .subcommand(
            common("compare", "Compare four growth stages at fixed seeds")
                .arg(count())
                .arg(output()),
        )
        .subcommand(
            Command::new("valley")
                .about("Cook all shared valley prototypes")
                .arg(output()),
        )
}

fn read_design(preset: &str) -> Result<Design> {
    if let Some((_, source)) = PRESETS.iter().find(|p| p.0 == preset) {
        return Ok(serde_json::from_str(source)?);
    }
    let path = Path::new(preset);
    if path.metadata().map_err(|e| format!("{preset}: {e}"))?.len() > 1024 * 1024 {
        return Err("preset larger than 1 MiB".into());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn run() -> Result<()> {
    let parsed = command().get_matches();
    let Some((name, args)) = parsed.subcommand() else {
        return Err("specify a command".into());
    };
    let materials = args
        .get_one::<PathBuf>("materials")
        .cloned()
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("materials"));
    if name == "valley" {
        return export::valley(&materials, args.get_one::<PathBuf>("out").unwrap());
    }
    let preset = args.get_one::<String>("preset").unwrap();
    let mut d = read_design(preset)?;
    if let Some(seed) = args.get_one::<u64>("seed") {
        d.growth.seed = *seed;
    }
    if let Some(age) = args.get_one::<u16>("age") {
        d.growth.age = *age;
    }
    if let Some(h) = args.get_one::<String>("habitat") {
        d.environment.habitat = Habitat::ALL.into_iter().find(|x| x.name() == h).unwrap();
    }
    d.validate()?;
    if name == "validate" {
        println!(
            "{} • {} years • seed {} • valid",
            d.species.name, d.growth.age, d.growth.seed
        );
        return Ok(());
    }
    let out = args.get_one::<PathBuf>("out").unwrap();
    #[cfg(all(feature = "desktop", windows))]
    if name == "edit" {
        return desktop::run(d, materials, out, args).map_err(|e| e.to_string().into());
    }
    let count = if name == "generate" {
        1
    } else {
        *args.get_one::<u32>("count").unwrap()
    };
    d.growth
        .seed
        .checked_add(u64::from(count - 1))
        .ok_or("seed range overflows")?;
    let maps = texture::Maps::load(&materials, &d.species.material)?;
    if name == "compare" {
        return compare::run(d, count, &maps, out);
    }
    let first = d.growth.seed;
    for i in 0..count {
        d.growth.seed = first + u64::from(i);
        let path = if name == "batch" {
            out.join(format!("tree-{}", d.growth.seed))
        } else {
            out.clone()
        };
        let tree = grow(&d)?;
        let asset = build_asset(&tree)?;
        export::gltf(&path, &d, &asset, &maps)?;
        println!(
            "{}: {} segments, {:.2} m, {:?} triangles",
            path.display(),
            tree.segments().len(),
            asset.height,
            asset
                .lods
                .each_ref()
                .map(|l| (l.wood.indices.len() + l.foliage.indices.len()) / 3)
        );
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
