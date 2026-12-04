// The archived fixture supplies intersect(), hitPanel(), and the identical
// material model.
vec3 sampleRay(uint p, vec3 d, uint randomSeed, out float distance,
               out float directY, bool bounced) {
  uint slot = physical(p);
  vec3 pos = gridPosition(slot) + probeOffset(slot * bins) * stepLimit.xyz;
  int tri = intersect(pos, d, stepLimit.w, originBias.w * .004, distance);
  for (uint i = 0u; i < panelCount(); ++i) {
    float t = panelDistance(panels[i], pos, d, distance);
    if (t < distance) {
      distance = t;
      tri = -1;
    }
  }
  float plate = plateHit(pos, d, distance);
  if (plate < distance) {
    distance = plate;
    tri = -1;
  }
  directY = 0.;
  if (tri < 0)
    return vec3(0);
  uint base = 2u * uint(tri);
  vec3 n = scene[base].xyz;
  bool back = dot(n, d) > 0.;
  if (back)
    n = -n;
  vec3 hit = pos + d * distance;
  if (back)
    distance = -distance;
  vec4 material = scene[base + 1u];
  float tag = scene[base].w;
  vec3 diffuse =
      material.rgb * (1. - (tag >= 1. ? clamp(material.w, 0., 1.) : 0.));
  vec3 direct = diffuse * sky.rgb;
  if (abs(dot(n, n) - 1.) < .001) {
    for (uint i = 0u; i < panelCount(); ++i) {
      uint k = hash(randomSeed ^ hash(i));
      direct += panels[i].radiance.rgb *
                hitPanel(i, hit, n, -d, material, tag,
                         vec2(uniform01(k), uniform01(k + 1u)));
    }
  }
  directY = dot(direct, luma);
  return direct +
         ((bounced && frame.x != 0u) ? diffuse * irradiance(hit, n) : vec3(0));
}
