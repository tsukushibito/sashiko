use sashiko_renderer::{
    passes::output::{OutputFragment, SdrEncoding, SdrOutput},
    pbr_deferred::passes::DeferredPrograms,
    pbr_forward_plus::TileCulling,
};
use std::collections::BTreeSet;

// The browser host exposes Forward, Forward+ and Deferred and can open both
// the Bistro daylight and Sponza atrium lighting configurations.
fn main() {
    let output = SdrOutput {
        encoding: SdrEncoding::Srgb,
        fxaa: true,
    };
    let mut modules = BTreeSet::from([
        OutputFragment::ToneNeutral.module(),
        OutputFragment::Sdr(output).module(),
        TileCulling::MODULE,
    ]);
    modules.extend(DeferredPrograms::modules(true).iter().copied());
    println!("{}", serde_json::to_string(&modules).unwrap());
}
