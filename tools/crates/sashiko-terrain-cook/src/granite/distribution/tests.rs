use super::*;

#[test]
fn rule_and_cell_are_independent_at_both_sides_of_the_origin() {
    let mut ids = std::collections::BTreeSet::new();
    for rule in [1, 2, 8] {
        for z in -20..20 {
            for foot in [false, true] {
                let key = address(0, rule, 0, z, foot);
                for part in 0..=12 {
                    assert!(ids.insert(feature(key, part)));
                }
            }
        }
    }
}
