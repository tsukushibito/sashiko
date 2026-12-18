use sashiko_asset::Digest;
use sashiko_vegetation::forest::{Surface, ViewLayout, decode_tree};
use sashiko_vegetation_cook::cook::{TreeSource, cook_tree};

#[test]
fn standalone_tree_identity_covers_its_full_cooked_source() {
    let source = ViewLayout::Square.impostor(0);
    let mut tree = cook_tree(TreeSource::Static(vec![(
        source.into(),
        Surface::solid([45, 85, 15, 255]),
    )]))
    .unwrap();
    let bytes = tree.encode();
    let (prototype, model) = decode_tree(&bytes).unwrap();
    assert_eq!(model, tree);
    assert_eq!(prototype.center, tree.canopy.center.to_array());
    assert_eq!(prototype.size, tree.canopy.size);
    assert_eq!(prototype.digest, Digest::of(&bytes));
    assert!(decode_tree(&bytes[..bytes.len() - 1]).is_err());
    tree.parts[0].surface.factor[0] = 0.5;
    assert_ne!(
        prototype.digest,
        decode_tree(&tree.encode()).unwrap().0.digest
    );
}
