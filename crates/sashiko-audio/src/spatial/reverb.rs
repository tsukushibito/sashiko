use crate::{AudioController, AudioError, AudioListener, BusId, RATE, Result};

#[derive(Clone, Copy, Debug)]
pub struct ReverbZone {
    pub center: sashiko_math::Vec3,
    pub radius: f32,
    pub edge: f32,
    pub bus: BusId,
}
impl ReverbZone {
    /// Feed a wet-only return by a send. Blend at the edge of the zone.
    pub fn update(self, c: &mut AudioController, listener: &AudioListener) -> Result<()> {
        if !self.radius.is_finite()
            || self.radius <= 0.
            || !self.edge.is_finite()
            || self.edge <= 0.
        {
            return Err(AudioError::Invalid);
        }
        let d = self
            .center
            .distance_squared(listener.pose.translation)
            .sqrt();
        c.set_bus(
            self.bus,
            ((self.radius - d) / self.edge).clamp(0., 1.),
            RATE / 20,
        )
    }
}
