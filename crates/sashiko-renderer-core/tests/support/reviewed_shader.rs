// The trusted import tests must read the same fixture at run time that was
// reviewed at build time. A moved file should fail to compile at the call site.
macro_rules! load_reviewed_shader {
    ($relative:literal) => {{
        const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/", $relative);
        let reviewed = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $relative));
        let bytes = std::fs::read(PATH).unwrap_or_else(|error| panic!("{PATH}: {error}"));
        assert_eq!(
            bytes.as_slice(),
            reviewed.as_slice(),
            "unreviewed fixture: {PATH}"
        );
        bytes
    }};
}
