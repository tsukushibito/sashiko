use super::*;

#[test]
fn filtering_keeps_partial_cracks_but_preserves_uniform_surfaces() {
    for step in [2, 4, 8, 16, 32] {
        let n = (step * step) as f32;
        for blocked in [0., 80., 255.] {
            assert_eq!(
                filtered_opening([n * blocked, n * blocked * blocked], step),
                255 - blocked as u8
            );
        }
        let partial = filtered_opening([n * 255. / 4., n * 255. * 255. / 4.], step);
        assert!(partial > 64 && partial < 191);
    }
    assert!(filtered_opening([255., 255. * 255.], 16) > 250);
}

#[test]
fn only_the_portable_material_folds_the_cone_into_ao() {
    let mut shell = Maps {
        color: Image::build(4, |_, _| [90, 70, 60, 255]),
        normal: Image::build(4, |x, _| [128, 128, 255, if x == 0 { 0 } else { 255 }]),
        orm: Image::build(4, |_, _| [200, 130, 0, 255]),
    };
    let chain = shell.shell_mips();
    assert_eq!(chain[3], 0);
    assert_eq!(chain[7], 255);
    assert!(chain[64 + 3] < 128);
    assert_eq!(chain[64 + 7], 255);
    assert_eq!(shell.orm.at(0, 0)[0], 200);
    shell.flatten_opening();
    assert_eq!(shell.orm.at(0, 0)[0], 50);
    assert_eq!(shell.orm.at(1, 0)[0], 200);
    assert_eq!(shell.normal.at(0, 0)[3], 255);
}
