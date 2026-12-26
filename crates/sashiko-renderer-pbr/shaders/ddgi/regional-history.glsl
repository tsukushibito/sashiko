// The strongest direction decides the cadence. Only a confirmed change
// requests extra rays. A persistent offset must not keep a probe awake
// after its local timer has expired.
const int pendingChange = 1, burstRequest = 2;
shared int localRequest[36];
shared float changeVote[36];
vec3 centered(vec3 v) { return v - vec3((v.r + v.g + v.b) / 3.); }
const vec3 luma = vec3(.2126, .7152, .0722);
vec3 updateRegional(uint p, uint bin, vec3 x, float peak, float total) {
  uint a = 6u * bin;
  vec4 previous = probes[p].history[a], fast = probes[p].history[a + 1u],
       spread = probes[p].history[a + 2u];
  vec4 slow = probes[p].history[a + 3u], anchor = probes[p].history[a + 4u],
       state = probes[p].history[a + 5u];
  if (state.w == 0.) {
    previous.rgb = fast.rgb = slow.rgb = x;
  }
  // Track luminance and chroma against their own observation variance.
  vec3 limited = x - max(vec3(0), x - (.1 + fast.rgb +
                                       8. * sqrt(max(spread.rgb, vec3(1e-5)))));
  vec3 priorFast = fast.rgb;
  vec3 trend = priorFast - slow.rgb;
  vec3 residual = limited - fast.rgb;
  fast.rgb = mix(fast.rgb, limited, .08);
  spread.rgb = mix(spread.rgb, residual * (limited - fast.rgb), .04);
  slow.rgb = mix(slow.rgb, limited, .02);
  vec3 residualColor = centered(residual);
  float residualY = dot(luma, residual);
  state.x = .92 * (state.x + .08 * 1.5 * dot(residualColor, residualColor));
  slow.w = .92 * (slow.w + .08 * residualY * residualY);
  vec3 delta = fast.rgb - slow.rgb, color = centered(delta);
  float dy = dot(delta, luma), py = dy * dy, pc = 1.5 * dot(color, color);
  float vy = max(1e-10, slow.w), vc = max(1e-10, state.x);
  float polarity = py > .64 * vy ? sign(dy) : 0.;
  state.y = polarity == 0. ? 0.
                           : polarity * (sign(state.y) == polarity
                                             ? min(4., abs(state.y) + 1.)
                                             : 1.);
  if (pc > .64 * vc) {
    vec3 unitColor = normalize(color);
    if (anchor.w == 0. || dot(unitColor, anchor.rgb) < .70710678) {
      anchor = vec4(unitColor, 1.);
    } else
      anchor.w = min(4., anchor.w + 1.);
  } else
    anchor.w = 0.;
  float yTarget = abs(state.y) >= 4. ? py / (py + vy) : 0.;
  float colorTarget = anchor.w >= 4. ? pc / (pc + vc) : 0.;
  float target = max(yTarget, colorTarget);
  state.z = max(target, .92 * state.z);
  float gain = .229251 * mix(1. / 64., 1., state.z);
  // The sign records the preceding detection; magnitude stores the local timer
  // + 1.
  float remaining = max(0., abs(state.w) - 1.);
  gain = max(gain, remaining > 0. ? .05 : 0.);
  // A rare hit can reverse the short mean. Use the pre-observation trend
  // and only damp a spike if one ray outweighs all the others together.
  // Repeated bright observations raise the short mean and regain full gain.
  if (peak > .5 * total && dot(limited, luma) > 2. * dot(priorFast, luma)) {
    float support = clamp(2. * (total - peak) / total, 0., 1.);
    if (dot(trend, limited - previous.rgb) < 0.)
      support = 0.;
    gain = mix(.229251 / 64., gain, support * support);
  }
  gain = max(gain, probes[p].schedule.y);
  remaining = max(0., remaining - 1.);
  if (target > 0. && state.w <= 0. && remaining == 0.)
    remaining = 60.;
  state.w = (remaining + 1.) * (target > 0. ? 1. : -1.);
  bool pending = (abs(state.y) > 0. && abs(state.y) < 4.) ||
                 (anchor.w > 0. && anchor.w < 4.);
  localRequest[bin] = remaining > 0. ? burstRequest : (pending ? pendingChange : 0);
  float publishedY = dot(previous.rgb, luma);
  float recentY = dot(fast.rgb, luma);
  float tolerance =
      1e-5 + .05 * max(recentY, publishedY) + .2 * sqrt(max(0., slow.w));
  changeVote[bin] = clamp((recentY - publishedY) / tolerance, -1., 1.);

  probes[p].history[a] = vec4(mix(previous.rgb, limited, gain), gain);
  probes[p].history[a + 1u] = fast;
  probes[p].history[a + 2u] = spread;
  probes[p].history[a + 3u] = slow;
  probes[p].history[a + 4u] = anchor;
  probes[p].history[a + 5u] = state;
  return pow(max(probes[p].history[a].rgb, vec3(0)), vec3(.2));
}

vec3 updateDistance(vec3 previous, vec3 sampleValue, float weightSum) {
  float keep = previous.x > 0. ? .995 : 0.;
  vec3 next;
  uint packed = uint(clamp(previous.z, 0., 390.));
  uint streak = packed % 8u, remaining = packed / 8u;
  float mean = 2. * previous.x;
  float sigma = sqrt(max(0., 2. * previous.y - mean * mean));
  bool closer = keep > 0. && weightSum > 56. * 1e-9 &&
                mean - 2. * sampleValue.x > max(.05, sigma);
  streak = closer ? min(6u, streak + 1u) : 0u;
  if (streak == 6u)
    remaining = 48u;
  bool fast = remaining > 0u && keep > 0.;
  if (fast)
    keep = .97;
  next.xy = mix(sampleValue.xy, previous.xy, keep);
  next.z = float(streak + 8u * (remaining > 0u ? remaining - 1u : 0u));
  return next;
}
