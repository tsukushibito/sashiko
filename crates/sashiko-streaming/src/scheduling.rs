//! Frame-local admission. Outstanding work (including cancelled transfers
//! and retiring resources) must be charged before speculative loads.
use super::{RegionId, StreamReserveError, Vec3};
use crate::capacity::{Importance, Outcome};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamCost {
    pub cpu_bytes: u64,
    pub gpu_bytes: u64,
    pub io_bytes: u64,
    pub upload_bytes: u64,
    pub cpu_micros: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct StreamBudget {
    limit: StreamCost,
    remaining: StreamCost,
}
impl StreamBudget {
    pub fn new(available: StreamCost) -> Self {
        Self {
            limit: available,
            remaining: available,
        }
    }
    pub fn remaining(self) -> StreamCost {
        self.remaining
    }
    /// Debit all dimensions or none. A required change can exhaust the time
    /// allowance, never the byte limits. An impossible batch must be resized
    /// or reconfigured, even after the next refill.
    pub fn admit(
        &mut self,
        cost: StreamCost,
        count: u64,
        importance: Importance,
    ) -> Result<Outcome, StreamReserveError> {
        let reserve = |r: StreamCost| {
            let debit = |a: u64, b: u64| a.checked_sub(b.checked_mul(count)?);
            Some(StreamCost {
                cpu_bytes: debit(r.cpu_bytes, cost.cpu_bytes)?,
                gpu_bytes: debit(r.gpu_bytes, cost.gpu_bytes)?,
                io_bytes: debit(r.io_bytes, cost.io_bytes)?,
                upload_bytes: debit(r.upload_bytes, cost.upload_bytes)?,
                cpu_micros: if importance == Importance::Required {
                    r.cpu_micros
                        .saturating_sub(cost.cpu_micros.saturating_mul(count))
                } else {
                    debit(r.cpu_micros, cost.cpu_micros)?
                },
            })
        };
        if let Some(left) = reserve(self.remaining) {
            self.remaining = left;
            Ok(Outcome::Accepted)
        } else if reserve(self.limit).is_none() {
            Err(StreamReserveError::ExceedsLimit)
        } else {
            Ok(importance.unavailable())
        }
    }
}

/// Coordinates and lookahead are relative to the current cell's center,
/// measured in cell widths. The camera cone changes priority only.
#[derive(Clone, Copy, Debug)]
pub struct Prefetch {
    pub offset: Vec3,
    pub lookahead: Vec3,
    pub forward: Vec3,
    pub half_fov_cos: f32,
}
impl Prefetch {
    /// Keep the current cell first. Use a fixed array, including at i32 limits.
    /// Cut excessive prediction on teleports and fall back to center-first ordering.
    pub fn ordered(self, here: RegionId) -> impl Iterator<Item = RegionId> {
        let planar = |v: Vec3| Vec3::new(v.x(), 0., v.z());
        let offset = planar(self.offset);
        let offset = if offset.length() <= 1. {
            offset
        } else {
            Vec3::ZERO
        };
        let ahead = planar(self.lookahead);
        let aim = offset
            + if ahead.length() <= 1.5 {
                ahead
            } else {
                Vec3::ZERO
            };
        let forward = planar(self.forward).normalize_or_zero();
        let mut work = [(0f32, here); 9];
        let mut size = 0;
        for candidate in here.neighborhood() {
            let center = candidate.relative_to(here, Vec3::ZERO, 1.);
            let inside = (center - offset).normalize_or_zero().dot(forward) >= self.half_fov_cos;
            let score = if candidate == here {
                -1.
            } else {
                (center - aim).length() + if inside { 0. } else { 0.35 }
            };
            // At most eight moves, ties retain the deterministic neighborhood order.
            let mut j = size;
            while j > 0 && work[j - 1].0 > score {
                work[j] = work[j - 1];
                j -= 1;
            }
            work[j] = (score, candidate);
            size += 1;
        }
        work.into_iter().take(size).map(|(_, r)| r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_is_atomic_and_charges_retirement_before_io() {
        let cap = StreamCost {
            cpu_bytes: 100,
            gpu_bytes: 80,
            io_bytes: 30,
            upload_bytes: 10,
            cpu_micros: 40,
        };
        let mut budget = StreamBudget::new(cap);
        let item = StreamCost {
            cpu_bytes: 30,
            gpu_bytes: 30,
            io_bytes: 10,
            upload_bytes: 4,
            cpu_micros: 15,
        };
        assert_eq!(
            budget.admit(item, u64::MAX, Importance::Required),
            Err(StreamReserveError::ExceedsLimit)
        );
        assert_eq!(budget.remaining(), cap);
        assert_eq!(
            budget.admit(item, 2, Importance::Deferrable),
            Ok(Outcome::Accepted)
        );
        let left = budget.remaining();
        assert_eq!(
            budget.admit(item, 1, Importance::Optional),
            Ok(Outcome::Skipped)
        );
        assert_eq!(left, budget.remaining());
        for c in [
            StreamCost {
                cpu_bytes: 41,
                ..Default::default()
            },
            StreamCost {
                gpu_bytes: 21,
                ..Default::default()
            },
            StreamCost {
                io_bytes: 11,
                ..Default::default()
            },
            StreamCost {
                upload_bytes: 3,
                ..Default::default()
            },
            StreamCost {
                cpu_micros: 11,
                ..Default::default()
            },
        ] {
            assert_eq!(
                budget.admit(c, 1, Importance::Deferrable),
                Ok(Outcome::Deferred)
            );
            if c.cpu_micros == 0 {
                assert_eq!(
                    budget.admit(c, 1, Importance::Required),
                    Ok(Outcome::Blocked)
                );
            }
            assert_eq!(budget.remaining(), left);
        }
    }
    #[test]
    fn only_required_changes_can_exhaust_the_time_allowance() {
        let cap = StreamCost {
            io_bytes: 3,
            cpu_micros: 1200,
            ..Default::default()
        };
        let mut budget = StreamBudget::new(cap);
        let floor = StreamCost {
            io_bytes: 1,
            cpu_micros: 350,
            ..Default::default()
        };
        assert_eq!(
            budget.admit(
                StreamCost {
                    cpu_micros: 1000,
                    ..floor
                },
                1,
                Importance::Deferrable
            ),
            Ok(Outcome::Accepted)
        );
        assert_eq!(budget.remaining().cpu_micros, 200);
        assert_eq!(
            budget.admit(floor, 1, Importance::Required),
            Ok(Outcome::Accepted)
        );
        let left = StreamCost {
            io_bytes: 1,
            ..Default::default()
        };
        assert_eq!(budget.remaining(), left);
        assert_eq!(
            budget.admit(floor, 1, Importance::Deferrable),
            Ok(Outcome::Deferred)
        );
        assert_eq!(
            budget.admit(floor, 4, Importance::Required),
            Err(StreamReserveError::ExceedsLimit)
        );
        assert_eq!(budget.remaining(), left);
    }
    #[test]
    fn forward_and_velocity_reorder_neighbors_without_displacing_the_floor() {
        let id = RegionId { x: 5, z: 6 };
        let mut p = Prefetch {
            offset: Vec3::ZERO,
            lookahead: Vec3::ZERO,
            forward: Vec3::X,
            half_fov_cos: 0.8,
        };
        let priorities = |p: Prefetch| p.ordered(id).take(2).collect::<Vec<_>>();
        assert_eq!(priorities(p), [id, RegionId { x: 6, z: 6 }]);
        p.lookahead = -Vec3::X;
        assert_eq!(priorities(p), [id, RegionId { x: 4, z: 6 }]);
        p.lookahead = Vec3::Z * 80.;
        assert_eq!(priorities(p), [id, RegionId { x: 6, z: 6 }]);
        assert_eq!(
            p.ordered(RegionId {
                x: i32::MAX,
                z: i32::MIN
            })
            .count(),
            4
        );
    }
}
