use super::*;

#[test]
fn optional_station_uses_the_published_order() {
    let sites = [7., 5.].map(|x| CameraSite {
        eye: [x, 4., 3.],
        target: [0.; 3],
    });
    let read = |s: &str| {
        let args = s.split_whitespace().map(String::from).collect::<Vec<_>>();
        start_camera(&args, &sites)
    };
    assert_eq!(read("--ddgi").unwrap(), None);
    assert_eq!(read("--start-camera 0").unwrap(), Some(sites[0]));
    assert_eq!(
        read("--rain --start-camera 1 --mute").unwrap(),
        Some(sites[1])
    );
    for s in ["--start-camera", "--start-camera -1", "--start-camera 2"] {
        assert!(read(s).is_err());
    }
}
