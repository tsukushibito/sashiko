//! One host-inclusive worker budget for all scene preparation.
use super::Result;
use sashiko::jobs::{JobSystem, SharedJobs};
use std::num::NonZeroUsize;

// One helper wins on the Valley tour. The smaller forest views (up to
// 3,450 objects) stayed within 2% of serial on both APIs.
const AUTO: usize = 2;

pub(super) struct RenderJobs {
    pub(super) team: SharedJobs,
    pub(super) min_objects: NonZeroUsize,
}

fn threshold(requested: &str) -> NonZeroUsize {
    if requested == "auto" {
        NonZeroUsize::new(4096).unwrap()
    } else {
        // An explicit participant count also permits measuring smaller views.
        NonZeroUsize::MIN
    }
}

fn participants(requested: &str, available: usize) -> Result<NonZeroUsize> {
    let limit = match requested {
        "auto" => AUTO,
        value => value
            .parse::<NonZeroUsize>()
            .ok()
            .filter(|_| value.bytes().all(|c| c.is_ascii_digit()))
            .ok_or("--render-threads expects auto or a positive integer")?
            .get(),
    };
    Ok(NonZeroUsize::new(limit.min(available)).unwrap_or(NonZeroUsize::MIN))
}

pub(super) fn prepare(requested: &str) -> Result<Option<RenderJobs>> {
    let available = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let n = participants(requested, available)?;
    if n.get() == 1 {
        return Ok(None);
    }
    match JobSystem::new(n) {
        Ok(team) => Ok(Some(RenderJobs {
            team: team.into(),
            min_objects: threshold(requested),
        })),
        Err(error) if requested == "auto" => {
            eprintln!("Rendering on the main thread: {error}");
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_budget_includes_the_host_and_respects_cpu_limits() {
        assert_eq!(participants("auto", 24).unwrap().get(), AUTO);
        assert_eq!(participants("auto", 1).unwrap().get(), 1);
        assert_eq!(participants("8", 3).unwrap().get(), 3);
        assert_eq!(participants("2", 16).unwrap().get(), 2);
        assert!(threshold("auto").get() > 3450);
        assert!(threshold("auto").get() <= 4173);
        assert_eq!(threshold("2"), NonZeroUsize::MIN);
        assert!(prepare("1").unwrap().is_none());
        for invalid in ["0", "-1", "+2", "many", ""] {
            assert!(participants(invalid, 8).is_err());
        }
    }
}
