//! Cook the separate 2 km streaming fixture into an existing game cache.
fn main() -> std::io::Result<()> {
    let directory = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: valley-forest <assets>"))?;
    echoes_of_the_valley::valley::forest_trial::prepare(std::path::Path::new(&directory))
}
