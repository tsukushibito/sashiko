//! Walk across a streamed height patch with only the game-facing API.
use sashiko::{
    App,
    math::Vec3,
    streaming::{RegionId, Regions},
    terrain::HeightGrid,
};
use std::num::NonZeroU32;

fn main() {
    let id = RegionId { x: 0, z: 0 };
    let mut regions = Regions::new(1);
    let ticket = regions.request(id).unwrap();
    regions
        .publish(ticket, 0, || {
            HeightGrid::sample(Vec3::ZERO, 2, 1.0, |x, z| x + z)
        })
        .unwrap();
    let mut player = App::new(Vec3::ZERO, NonZeroU32::new(60).unwrap());
    player.advance(
        2,
        |tick, _| regions.active(id).unwrap().0.vertices()[4 * (tick + 1)],
        |position, next| *position = next,
    );
    assert_eq!(player.game, Vec3::new(2.0, 4.0, 2.0));
    assert!(regions.retire(ticket).is_some());
}
