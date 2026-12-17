//! Stdio synchronization with the non-elevated localhost collector.
use sashiko::profiling::tracy::{self, Client, Span};
use std::io::Write;

fn signal(event: &str, id: &str, expected: &str) -> super::Result<()> {
    println!(
        "SASHIKO_{event} {}",
        serde_json::json!({"capture_id":id,"pid":std::process::id()})
    );
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    if line.trim() != expected {
        return Err("unexpected Tracy controller response".into());
    }
    Ok(())
}

pub(super) fn begin() -> super::Result<Option<(String, Span)>> {
    let _client = Client::start();
    let Ok(id) = std::env::var("SASHIKO_CAPTURE_ID") else {
        return Ok(None);
    };
    if Client::is_connected() {
        return Err("unexpected existing Tracy connection".into());
    }
    signal("READY", &id, "GO")?;
    // The broker owns a running collector before its TCP handshake completes.
    let start = std::time::Instant::now();
    while !Client::is_connected() {
        if start.elapsed() > std::time::Duration::from_secs(30) {
            return Err("Tracy collector did not connect".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    {
        let identity = tracy::span!("sashiko.capture_identity");
        identity.emit_text(&id);
    }
    Ok(Some((id, tracy::span!("sashiko.measurement"))))
}
pub(super) fn end(capture: Option<(String, Span)>) -> super::Result<()> {
    if let Some((id, span)) = capture {
        drop(span);
        if !Client::is_connected() {
            return Err("Tracy collector disconnected".into());
        }
        signal("DONE", &id, "END")?;
    }
    Ok(())
}
