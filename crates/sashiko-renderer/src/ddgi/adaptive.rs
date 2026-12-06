// The trace stages bind (world, frame, previous published atlas, cache).
// The other stages bind (frame, cache, atlas). Only resolve writes the atlas.
pub(super) struct Stage {
    pub name: &'static str,
    pub shader: &'static [u8],
    pub index: usize,
    pub local: u32,
    pub traces: bool,
    pub walks: bool,
}

macro_rules! stage {
    ($name:literal, $file:literal, $index:literal, $local:literal, $traces:literal, $walks:literal) => {
        Stage {
            name: $name,
            shader: include_bytes!(concat!("../../shaders/ddgi/", $file, ".spv")),
            index: $index,
            local: $local,
            traces: $traces,
            walks: $walks,
        }
    };
}

pub(super) const STATIC: Stage =
    stage!("trace ADGI static chains", "paper-walk", 0, 64, true, true);
pub(super) const RESOLVE: Stage = stage!(
    "resolve ADGI directional caches",
    "paper-resolve",
    1,
    64,
    false,
    false
);
pub(super) const STAGES: [Stage; 7] = [
    stage!(
        "trace paired ADGI pilots",
        "paper-pilot",
        6,
        32,
        true,
        false
    ),
    stage!(
        "filter ADGI changes along X",
        "x-paper-guide",
        7,
        8,
        false,
        false
    ),
    stage!(
        "filter ADGI changes along Y",
        "y-paper-guide",
        8,
        8,
        false,
        false
    ),
    stage!(
        "build ADGI directional guides",
        "z-paper-guide",
        9,
        8,
        false,
        false
    ),
    stage!(
        "reduce ADGI dynamic proxies",
        "paper-proxy",
        10,
        8,
        false,
        false
    ),
    stage!(
        "select ADGI dynamic octants",
        "dynamic-paper-walk",
        11,
        64,
        false,
        true
    ),
    stage!(
        "trace ADGI dynamic octants",
        "paper-dynamic",
        12,
        64,
        true,
        false
    ),
];

pub(super) fn ordered() -> impl Iterator<Item = &'static Stage> {
    STAGES[..5]
        .iter()
        .chain([&STATIC])
        .chain(&STAGES[5..])
        .chain([&RESOLVE])
}
