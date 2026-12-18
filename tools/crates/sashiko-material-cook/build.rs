use std::{env, fs, path::PathBuf};

fn main() {
    // The shader includes the same grid directly. Compile the data once so CPU
    // evaluation needs neither a shader toolchain nor a runtime parser.
    println!("cargo:rerun-if-changed=../../../crates/sashiko-material/tables/eon_balance.lut");
    let words: Vec<_> = include_str!("../../../crates/sashiko-material/tables/eon_balance.lut")
        .split(',')
        .map(|word| {
            let hex = word.trim().strip_prefix("0x").expect("hex EON coefficient");
            u32::from_str_radix(hex, 16).expect("packed EON coefficient")
        })
        .collect();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("eon_balance.rs"), format!("{words:?}")).unwrap();
}
