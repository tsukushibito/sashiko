//! Audio inspection shared by the studio session and native scene host.
#![forbid(unsafe_code)]
use sashiko_audio::{AudioController, BusId};

/// Build the audio response on the control thread.
pub fn report(control: &AudioController) -> serde_json::Value {
    use serde_json::json;
    let metrics = control.metrics();
    let voices = control.voices().map(|(id, clip, p)| json!({
            "id":id, "clip":clip, "owner":p.owner, "priority":p.priority,
            "bus":p.bus, "position":p.emitter.pose.translation, "frame":control.position(id).ok(),
            "gain":p.gain, "pan":p.pan, "speed":p.speed, "semitones":p.semitones,
            "obstruction":p.emitter.obstruction, "binaural":p.emitter.binaural,
        })).collect::<Vec<_>>();
    let peaks = (0..metrics.buses)
        .map(|i| control.meter(BusId(i)))
        .collect::<Vec<_>>();
    json!({
        "stats":control.stats(), "voices":voices, "peaks":peaks,
        "latency_frames":control.latency_frames(),
        "callback_ns":metrics.callback_ns,
        "max_callback_ns":metrics.max_callback_ns,
        "callbacks":metrics.callbacks,
        "total_callback_ns":metrics.total_callback_ns,
        "late":metrics.late, "commands_free":metrics.commands_free
    })
}
