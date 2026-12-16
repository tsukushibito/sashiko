use sashiko_audio::*;
#[test]
fn float_wav_trim_and_fades_use_source_frames() {
    use std::io::Cursor;
    let mut data = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut data,
        hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for i in 0..8 {
        writer.write_sample(i as f32 / 8.).unwrap();
    }
    writer.finalize().unwrap();
    let clip = AudioClip::from_wav(data.get_ref().as_slice())
        .unwrap()
        .edited(WaveEdit {
            start: 1,
            end: 6,
            fade_in: 2,
            fade_out: 2,
        })
        .unwrap();
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let id = c.register(clip).unwrap();
    c.play(id, Play::default()).unwrap();
    let mut signal = [[0.; 2]; 5];
    r.render(&mut signal);
    assert_eq!(signal.map(|s| s[0]), [0., 0.125, 0.375, 0.25, 0.]);
    assert_eq!(c.poll().unwrap().frame, 5);
}
#[test]
fn pitch_independent_of_duration() {
    for (speed, key, hz) in [
        (0.5, 0., 440.),
        (2., 0., 440.),
        (1., 12., 880.),
        (1., -12., 220.),
    ] {
        let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
        let wave: Vec<_> = (0..RATE)
            .map(|i| 0.5 * (i as f32 * std::f32::consts::TAU * 440. / RATE as f32).sin())
            .collect();
        let clip = c.register(AudioClip::mono(&wave, RATE).unwrap()).unwrap();
        c.play(
            clip,
            Play {
                speed,
                semitones: key,
                ..Play::default()
            },
        )
        .unwrap();
        let mut out = vec![[0.; 2]; (RATE as f32 / speed) as usize];
        r.render(&mut out);
        assert_eq!(c.poll().unwrap().reason, End::Finished);
        // Exclude grain startup/drain transients from the steady frequency estimate.
        let mid = &out[out.len() / 10..out.len() * 9 / 10];
        let freq = mid
            .windows(2)
            .filter(|s| s[0][0] < 0. && s[1][0] >= 0.)
            .count() as f32
            * speed
            / 0.8;
        assert!((freq - hz).abs() <= 5., "{speed} {key}: {freq}");
    }
}
#[test]
fn loop_wrap_and_crossfade() {
    let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
    let clip = c
        .register(
            AudioClip::mono(&[0.1, 0.2, 0.3, 0.4], RATE)
                .unwrap()
                .with_loop(1, 3)
                .unwrap(),
        )
        .unwrap();
    let p = Play {
        looping: true,
        ..Play::default()
    };
    let v = c.play(clip, p).unwrap();
    let mut out = [[0.; 2]; 5];
    r.render(&mut out);
    assert_eq!(out.map(|f| f[0]), [0.1, 0.2, 0.3, 0.2, 0.3]);
    c.crossfade(v, clip, p, 4).unwrap();
    r.render(&mut out);
    assert_eq!(c.poll().unwrap().id, v);
}
#[test]
#[ignore = "requires the cooked test tone produced by tools/audio"]
fn cooked() {
    use std::fs;
    let dir = std::path::PathBuf::from(std::env::var_os("AUDIO_TEST").unwrap());
    let asset: Asset = serde_json::from_slice(&fs::read(dir.join("tone.json")).unwrap()).unwrap();
    for mode in [Loading::Resident, Loading::Compressed, Loading::Stream] {
        let (mut c, mut r) = AudioController::new(Default::default()).unwrap();
        let mut meta = asset.clone();
        meta.mode = mode;
        let clip = c
            .register(
                meta.load(fs::File::open(dir.join(&asset.file)).unwrap())
                    .unwrap(),
            )
            .unwrap();
        let v = c.play(clip, Play::default()).unwrap();
        if mode != Loading::Resident {
            assert_eq!(c.play(clip, Play::default()), Err(AudioError::StreamBusy));
        }
        // The demo tone fades in over the first quarter second.
        let mut out = [[0.; 2]; 4096];
        r.render(&mut out);
        assert!(out.iter().any(|s| s[0].abs() > 0.03));
        c.seek(v, asset.frames - out.len() as u64).unwrap();
        for _ in 0..100 {
            r.render(&mut out);
            if let Some(end) = c.poll() {
                assert_eq!(end.reason, End::Finished);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(c.position(v), Err(AudioError::StaleVoice));
    }
    let mut bad = asset.clone();
    bad.file = "../other.flac".to_owned();
    assert!(
        bad.load_with::<fs::File>(|_| panic!("invalid filename reached opener"))
            .is_err()
    );
    bad = asset.clone();
    bad.packets[1].offset += 1;
    let open = || fs::File::open(dir.join(&asset.file)).unwrap();
    assert!(bad.clone().load(open()).is_err());
    assert!(bad.decode(open()).is_err());
    assert!(bad.streaming().is_err());
    bad = asset.clone();
    bad.packets[0].digest[0] ^= 1;
    assert!(bad.decode(open()).is_err());
    for mode in [Loading::Resident, Loading::Compressed, Loading::Stream] {
        bad.mode = mode;
        assert!(bad.clone().load(open()).is_err());
    }
}

#[test]
#[ignore = "requires tools/audio/demo.py --codecs"]
fn all_imported_codecs_render_a_signal() {
    use std::fs;
    let dir = std::path::PathBuf::from(std::env::var_os("AUDIO_TEST").unwrap());
    for name in ["tone", "test_ogg", "test_opus", "test_mp3"] {
        let asset: Asset =
            serde_json::from_slice(&fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let mut file = fs::File::open(dir.join(&asset.file)).unwrap();
        let clip = asset.decode(&mut file).unwrap();
        assert!(clip.frames().abs_diff(6 * RATE as u64) < 2048);
        let (mut ctl, mut renderer) = AudioController::new(Default::default()).unwrap();
        let id = ctl.register(clip).unwrap();
        ctl.play(id, Play::default()).unwrap();
        let mut signal = vec![[0.; 2]; RATE as usize / 2];
        renderer.render(&mut signal);
        assert!(signal.iter().any(|frame| frame[0].abs() > 0.05), "{name}");
    }
}
