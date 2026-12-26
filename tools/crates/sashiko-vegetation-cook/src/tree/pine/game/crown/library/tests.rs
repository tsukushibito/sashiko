use super::*;

#[test]
fn representatives_are_real_forks_and_each_target_gets_the_closest_one() {
    let shapes = [0., 0.07, 0.1, 0.95, 0.96, 1.].map(|x| [x; DIMENSIONS]);
    let (sources, slots) = cluster::<2>(&shapes);
    assert_eq!(sources, [1, 4]);
    assert_eq!(slots, [0, 0, 0, 1, 1, 1]);
    assert_eq!(cluster::<2>(&shapes), (sources, slots));
}

#[test]
fn a_sparse_or_uniform_tree_may_reuse_a_tile() {
    let (sources, slots) = cluster::<16>(&[[0.; DIMENSIONS]; 2]);
    assert!(sources.iter().all(|&i| i < 2));
    assert_eq!(slots, [0, 0]);
}
