use super::{WaveEdit, read_wav};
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
    let clip = read_wav(data.get_ref().as_slice()).unwrap();
    let clip = WaveEdit {
        start: 1,
        end: 6,
        fade_in: 2,
        fade_out: 2,
    }
    .apply(&clip)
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
fn range_errors_preserve_the_source() {
    let clip = AudioClip::mono(&[0.25, 0.5], RATE).unwrap();
    for (start, end) in [(0, 0), (1, 0), (1, 3), (0, u64::MAX)] {
        assert!(
            WaveEdit {
                start,
                end,
                fade_in: 0,
                fade_out: 0
            }
            .apply(&clip)
            .is_err()
        );
    }
    assert_eq!(clip.resident_pcm().unwrap(), &[[0.25; 2], [0.5; 2]]);
}
