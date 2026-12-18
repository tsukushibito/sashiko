use crate::Vec3;
pub(crate) fn tangent_frame(n: Vec3, du: Vec3, sign: f32) -> [f32; 4] {
    let t = du - n * n.dot(du);
    let t = if t.dot(t) < 1e-8 {
        radial(n, 0.)
    } else {
        t.normalize_or_zero()
    };
    [t.x(), t.y(), t.z(), sign]
}

/// Transport a radial basis about an axis, including vertical trunks.
pub(crate) fn radial(axis: Vec3, angle: f32) -> Vec3 {
    let reference = if axis.x().abs() < 0.95 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let v = axis.cross(reference).normalize_or_zero();
    let u = v.cross(axis);
    u * angle.cos() + v * angle.sin()
}
