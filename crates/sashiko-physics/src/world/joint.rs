use super::{BodyId, Joint, PhysicsWorld};
use crate::{Limit, PhysicsError, WrongWorld};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JointKey(u64);
impl JointKey {
    pub fn serial(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JointId {
    world: u64,
    serial: u64,
}
impl JointId {
    pub fn key(self) -> JointKey {
        JointKey(self.serial)
    }
}

impl PhysicsWorld {
    pub fn joint_by_serial(&self, serial: u64) -> Option<JointId> {
        self.joint_id(JointKey(serial))
    }

    /// A bilateral centre-to-centre distance constraint.
    pub fn add_distance_joint(
        &mut self,
        a: BodyId,
        b: BodyId,
        distance: f32,
    ) -> Result<JointId, PhysicsError> {
        let i = self.index(a)?;
        let j = self.index(b)?;
        if a == b
            || !distance.is_finite()
            || distance <= 0.
            || !(self.state.slots[i].unwrap().dynamic() || self.state.slots[j].unwrap().dynamic())
        {
            return Err(PhysicsError::InvalidParameter);
        }
        if self.state.joints.len() == self.config.capacity.joints {
            return Err(PhysicsError::Capacity(Limit::Joints));
        }
        let serial = self.state.next()?;
        self.settled = false;
        self.work.invalidate();
        self.state.joints.push(Joint {
            serial,
            pair: [a.key, b.key],
            distance,
            impulse: 0.,
        });
        self.state.slots[i].as_mut().unwrap().awake();
        self.state.slots[j].as_mut().unwrap().awake();
        Ok(JointId {
            world: self.id,
            serial,
        })
    }

    pub fn joint_id(&self, key: JointKey) -> Option<JointId> {
        self.state
            .joints
            .iter()
            .any(|j| j.serial == key.0)
            .then_some(JointId {
                world: self.id,
                serial: key.0,
            })
    }

    pub fn remove_joint(&mut self, id: JointId) -> Result<(), PhysicsError> {
        if id.world != self.id {
            return Err(WrongWorld);
        }
        let i = self
            .state
            .joints
            .iter()
            .position(|j| j.serial == id.serial)
            .ok_or(WrongWorld)?;
        self.settled = false;
        self.work.invalidate();
        for key in self.state.joints.remove(i).pair {
            self.state.slots[key.slot].as_mut().unwrap().awake();
        }
        Ok(())
    }
}
