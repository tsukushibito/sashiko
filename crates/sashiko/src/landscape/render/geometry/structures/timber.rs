//! Fit authored parts to the surveyed solid only during scene preparation.
//! Normals follow the inverse transpose, including on long narrow planks.
use super::*;
use crate::asset::terrain::timber::Profile;

pub(super) fn append(mesh: &mut Buffer, member: &Member, profile: &Profile) -> Result<()> {
    let [w, h, d] = member.size;
    let rotate = |x, y, z| member.x * x + Vec3::Y * y + member.z * z;
    let offset = mesh.vertices.len() as u32;
    let cut = &member.cut;
    for v in profile.vertices() {
        let [x, y, z] = v.position;
        let [a, b, c] = v.normal;
        let [tx, ty, tz, sign] = v.tangent;
        let normal = rotate(a / w, b / h, c / d).normalize_or_zero();
        let t = rotate(tx * w, ty * h, tz * d);
        let tangent = (t - normal * t.dot(normal)).normalize_or_zero();
        let patch = [cut.face, cut.end, cut.peg, cut.rope][v.uv1.unwrap()[1] as usize];
        mesh.vertices.push(PbrVertex::new(
            (member.base + rotate(x * w, y * h, z * d)).to_array(),
            normal.to_array(),
            [tangent.x(), tangent.y(), tangent.z(), sign],
            uv_at(patch, v.uv[0], v.uv[1]),
        )?);
    }
    mesh.indices
        .extend(profile.indices().iter().map(|i| offset + i));
    Ok(())
}
