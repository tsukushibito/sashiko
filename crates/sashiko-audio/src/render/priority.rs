//! Rank eligible voices without allocating scratch space. Keep ties deterministic.
use super::voice::Voice;
use crate::{
    AudioConfig, BusId, Frame,
    mix::{MAX, Ramp},
    spatial::hrtf::Filter,
};
use std::cmp::Reverse;

fn rank(voices: &[Voice], order: &mut [usize], config: AudioConfig, gains: &[Ramp; MAX]) {
    let warning = |i: usize| voices[i].p.bus == BusId::WARNING;
    order.sort_unstable_by_key(|&i| {
        let v = &voices[i];
        (!warning(i), Reverse(v.p.priority), v.id.generation)
    });
    let reserved = order
        .iter()
        .take(config.warning_reserve.min(config.voices))
        .take_while(|&&i| warning(i))
        .count();
    order[reserved..].sort_unstable_by_key(|&i| {
        let v = &voices[i];
        (
            v.fading_to_silence() || gains[v.p.bus.0].end == 0.,
            Reverse(v.p.priority),
            v.id.generation,
        )
    });
}

/// Return the number of physical voices used. Binaural processing has its own budget.
pub(super) fn assign(
    voices: &mut [Voice],
    order: &mut [usize],
    config: AudioConfig,
    gains: &[Ramp; MAX],
    filters: &mut [Filter],
    tail: &mut Frame,
) -> usize {
    rank(voices, order, config, gains);
    let mut physical = 0;
    let mut binaural = 0;
    for &i in order.iter() {
        let voice = &mut voices[i];
        let bus = gains[voice.p.bus.0];
        let muted = bus.now == 0. && bus.end == 0.;
        let audible = physical < config.voices && !muted && !voice.silent();
        let use_hrtf = audible && binaural < config.hrtf_limit && voice.wants_hrtf();
        voice.assign(audible, muted, use_hrtf, &mut filters[voice.id.slot], tail);
        physical += usize::from(audible);
        binaural += usize::from(use_hrtf);
    }
    physical
}
