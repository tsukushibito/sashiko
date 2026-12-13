struct Panel {
    center: vec4<f32>,
    u: vec4<f32>,
    v: vec4<f32>,
    radiance: vec4<f32>,
}

struct Frame {
    frame: vec4<u32>,
    originBias: vec4<f32>,
    stepLimit: vec4<f32>,
    counts: vec4<u32>,
    sky: vec4<f32>,
    panels: array<Panel, 8>,
    sunDirection: vec4<f32>,
    sunLuxCount: vec4<f32>,
    farOriginBias: vec4<f32>,
    farStepLimit: vec4<f32>,
    nearRing: vec4<u32>,
    farRing: vec4<u32>,
    plan: array<u32>,
}

struct RegionalProbe {
    mass: array<vec4<f32>, 16>,
    ordinal: array<vec4<f32>, 16>,
    history: array<vec4<f32>, 216>,
    signal: vec4<f32>,
    schedule: vec4<f32>,
}

struct RegionalState {
    detector: array<vec4<f32>, 2>,
    clockState: array<vec4<u32>, 2>,
    probes: array<RegionalProbe>,
}

struct History {
    atlas: array<vec4<f32>>,
}

struct Ray {
    directionDistance: vec4<f32>,
    indirect: vec4<f32>,
}

struct InputRays {
    rays: array<Ray>,
}

var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> ddgiDecision: u32;
@group(0) @binding(2)
var<storage> unnamed: Frame;
@group(0) @binding(3)
var<storage, read_write> unnamed_1: RegionalState;
var<workgroup> localRequest: array<i32, 36>;
var<workgroup> changeVote: array<f32, 36>;
var<workgroup> oldData: vec4<f32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
var<workgroup> rayDirection: array<vec4<f32>, 144>;
var<workgroup> rayLight: array<vec4<f32>, 144>;
var<workgroup> radianceHistory: array<vec4<f32>, 64>;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;
var<workgroup> guideRays: array<atomic<u32>, 128>;
var<workgroup> visitCount: array<atomic<u32>, 64>;
var<workgroup> backCount: atomic<u32>;
var<workgroup> invalidClassification: atomic<u32>;
@group(0) @binding(0)
var<storage> unnamed_3: InputRays;
var<workgroup> classification: array<u32, 32>;
var<workgroup> moments: array<vec2<f32>, 56>;
var<workgroup> guideValues: array<f32, 56>;

fn writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b(start: ptr<function, u32>, size: ptr<function, u32>, index: ptr<function, u32>, value: ptr<function, vec4<f32>>) {
    let _e118 = (*size);
    if (_e118 == 14u) {
        let _e120 = (*index);
        let _e122 = (*index);
        let _e126 = radianceHistory[(_e120 % 64u)][(_e122 / 64u)];
        (*value)[3u] = _e126;
    }
    let _e128 = (*start);
    let _e129 = (*index);
    let _e131 = (*value);
    unnamed_2.atlas[(_e128 + _e129)] = _e131;
    return;
}

fn publishBorders_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b(start_1: ptr<function, u32>, size_1: ptr<function, u32>, i: ptr<function, u32>, value_1: ptr<function, vec4<f32>>) {
    var stride: u32;
    var last: u32;
    var x: u32;
    var y: u32;
    var edgeX: bool;
    var edgeY: bool;
    var param: u32;
    var param_1: u32;
    var param_2: u32;
    var param_3: vec4<f32>;
    var param_4: u32;
    var param_5: u32;
    var param_6: u32;
    var param_7: vec4<f32>;
    var param_8: u32;
    var param_9: u32;
    var param_10: u32;
    var param_11: vec4<f32>;

    let _e136 = (*size_1);
    stride = (_e136 + 2u);
    let _e138 = (*size_1);
    last = (_e138 + 1u);
    let _e140 = (*i);
    let _e141 = (*size_1);
    x = ((_e140 % _e141) + 1u);
    let _e144 = (*i);
    let _e145 = (*size_1);
    y = ((_e144 / _e145) + 1u);
    let _e148 = x;
    let _e150 = x;
    let _e151 = (*size_1);
    edgeX = ((_e148 == 1u) || (_e150 == _e151));
    let _e154 = y;
    let _e156 = y;
    let _e157 = (*size_1);
    edgeY = ((_e154 == 1u) || (_e156 == _e157));
    let _e160 = edgeX;
    if _e160 {
        let _e161 = last;
        let _e162 = y;
        let _e164 = stride;
        let _e166 = x;
        let _e168 = last;
        let _e171 = (*start_1);
        param = _e171;
        let _e172 = (*size_1);
        param_1 = _e172;
        param_2 = (((_e161 - _e162) * _e164) + select(_e168, 0u, (_e166 == 1u)));
        let _e173 = (*value_1);
        param_3 = _e173;
        writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param), (&param_1), (&param_2), (&param_3));
    }
    let _e174 = edgeY;
    if _e174 {
        let _e175 = y;
        let _e177 = last;
        let _e179 = stride;
        let _e181 = last;
        let _e183 = x;
        let _e185 = (*start_1);
        param_4 = _e185;
        let _e186 = (*size_1);
        param_5 = _e186;
        param_6 = (((select(_e177, 0u, (_e175 == 1u)) * _e179) + _e181) - _e183);
        let _e187 = (*value_1);
        param_7 = _e187;
        writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_4), (&param_5), (&param_6), (&param_7));
    }
    let _e188 = edgeX;
    let _e189 = edgeY;
    if (_e188 && _e189) {
        let _e191 = y;
        let _e193 = last;
        let _e195 = stride;
        let _e197 = x;
        let _e199 = last;
        let _e202 = (*start_1);
        param_8 = _e202;
        let _e203 = (*size_1);
        param_9 = _e203;
        param_10 = ((select(0u, _e193, (_e191 == 1u)) * _e195) + select(0u, _e199, (_e197 == 1u)));
        let _e204 = (*value_1);
        param_11 = _e204;
        writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_8), (&param_9), (&param_10), (&param_11));
    }
    return;
}

fn updateDistance_u0028_vf3_u003b_vf3_u003b_f1_u003b(previous: ptr<function, vec3<f32>>, sampleValue: ptr<function, vec3<f32>>, weightSum: ptr<function, f32>) -> vec3<f32> {
    var keep: f32;
    var packed: u32;
    var streak: u32;
    var remaining: u32;
    var mean: f32;
    var sigma: f32;
    var closer: bool;
    var local: u32;
    var fast: bool;
    var next: vec3<f32>;
    var local_1: u32;
    var phi_919_: bool;

    let _e129 = (*previous)[0u];
    keep = select(0f, 0.995f, (_e129 > 0f));
    let _e133 = (*previous)[2u];
    packed = u32(clamp(_e133, 0f, 390f));
    let _e136 = packed;
    streak = (_e136 % 8u);
    let _e138 = packed;
    remaining = (_e138 / 8u);
    let _e141 = (*previous)[0u];
    mean = (2f * _e141);
    let _e144 = (*previous)[1u];
    let _e146 = mean;
    let _e147 = mean;
    sigma = sqrt(max(0f, ((2f * _e144) - (_e146 * _e147))));
    let _e152 = keep;
    let _e154 = (*weightSum);
    let _e156 = ((_e152 > 0f) && (_e154 > 0.000000056f));
    phi_919_ = _e156;
    if _e156 {
        let _e157 = mean;
        let _e159 = (*sampleValue)[0u];
        let _e162 = sigma;
        phi_919_ = ((_e157 - (2f * _e159)) > max(0.05f, _e162));
    }
    let _e166 = phi_919_;
    closer = _e166;
    let _e167 = closer;
    if _e167 {
        let _e168 = streak;
        local = min(6u, (_e168 + 1u));
    } else {
        local = 0u;
    }
    let _e171 = local;
    streak = _e171;
    let _e172 = streak;
    if (_e172 == 6u) {
        remaining = 48u;
    }
    let _e174 = remaining;
    let _e176 = keep;
    fast = ((_e174 > 0u) && (_e176 > 0f));
    let _e179 = fast;
    if _e179 {
        keep = 0.97f;
    }
    let _e180 = (*sampleValue);
    let _e182 = (*previous);
    let _e184 = keep;
    let _e186 = mix(_e180.xy, _e182.xy, vec2(_e184));
    next[0u] = _e186.x;
    next[1u] = _e186.y;
    let _e191 = streak;
    let _e192 = remaining;
    if (_e192 > 0u) {
        let _e194 = remaining;
        local_1 = (_e194 - 1u);
    } else {
        local_1 = 0u;
    }
    let _e196 = local_1;
    next[2u] = f32((_e191 + (8u * _e196)));
    let _e201 = next;
    return _e201;
}

fn centered_u0028_vf3_u003b(v: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e115 = (*v);
    let _e117 = (*v)[0u];
    let _e119 = (*v)[1u];
    let _e122 = (*v)[2u];
    return (_e115 - vec3((((_e117 + _e119) + _e122) / 3f)));
}

fn updateRegional_u0028_u1_u003b_u1_u003b_vf3_u003b_f1_u003b_f1_u003b(p: ptr<function, u32>, bin: ptr<function, u32>, x_1: ptr<function, vec3<f32>>, peak: ptr<function, f32>, total: ptr<function, f32>) -> vec3<f32> {
    var a: u32;
    var previous_1: vec4<f32>;
    var fast_1: vec4<f32>;
    var spread: vec4<f32>;
    var slow: vec4<f32>;
    var anchor: vec4<f32>;
    var state: vec4<f32>;
    var limited: vec3<f32>;
    var priorFast: vec3<f32>;
    var trend: vec3<f32>;
    var residual: vec3<f32>;
    var residualColor: vec3<f32>;
    var param_12: vec3<f32>;
    var residualY: f32;
    var delta: vec3<f32>;
    var color: vec3<f32>;
    var param_13: vec3<f32>;
    var dy: f32;
    var py: f32;
    var pc: f32;
    var vy: f32;
    var vc: f32;
    var polarity: f32;
    var local_2: f32;
    var local_3: f32;
    var local_4: f32;
    var unitColor: vec3<f32>;
    var yTarget: f32;
    var local_5: f32;
    var colorTarget: f32;
    var local_6: f32;
    var target_: f32;
    var gain: f32;
    var remaining_1: f32;
    var support: f32;
    var pending: bool;
    var local_7: i32;
    var publishedY: f32;
    var recentY: f32;
    var tolerance: f32;
    var phi_603_: bool;
    var phi_689_: bool;
    var phi_730_: bool;
    var phi_755_: bool;
    var phi_767_: bool;
    var phi_768_: bool;

    let _e159 = (*bin);
    a = (6u * _e159);
    let _e161 = (*p);
    let _e162 = a;
    let _e167 = unnamed_1.probes[_e161].history[_e162];
    previous_1 = _e167;
    let _e168 = (*p);
    let _e169 = a;
    let _e175 = unnamed_1.probes[_e168].history[(_e169 + 1u)];
    fast_1 = _e175;
    let _e176 = (*p);
    let _e177 = a;
    let _e183 = unnamed_1.probes[_e176].history[(_e177 + 2u)];
    spread = _e183;
    let _e184 = (*p);
    let _e185 = a;
    let _e191 = unnamed_1.probes[_e184].history[(_e185 + 3u)];
    slow = _e191;
    let _e192 = (*p);
    let _e193 = a;
    let _e199 = unnamed_1.probes[_e192].history[(_e193 + 4u)];
    anchor = _e199;
    let _e200 = (*p);
    let _e201 = a;
    let _e207 = unnamed_1.probes[_e200].history[(_e201 + 5u)];
    state = _e207;
    let _e209 = state[3u];
    if (_e209 == 0f) {
        let _e211 = (*x_1);
        slow[0u] = _e211.x;
        slow[1u] = _e211.y;
        slow[2u] = _e211.z;
        fast_1[0u] = _e211.x;
        fast_1[1u] = _e211.y;
        fast_1[2u] = _e211.z;
        previous_1[0u] = _e211.x;
        previous_1[1u] = _e211.y;
        previous_1[2u] = _e211.z;
    }
    let _e230 = (*x_1);
    let _e231 = (*x_1);
    let _e232 = fast_1;
    let _e236 = spread;
    limited = (_e230 - max(vec3<f32>(0f, 0f, 0f), (_e231 - ((vec3(0.1f) + _e232.xyz) + (sqrt(max(_e236.xyz, vec3<f32>(0.00001f, 0.00001f, 0.00001f))) * 8f)))));
    let _e245 = fast_1;
    priorFast = _e245.xyz;
    let _e247 = priorFast;
    let _e248 = slow;
    trend = (_e247 - _e248.xyz);
    let _e251 = limited;
    let _e252 = fast_1;
    residual = (_e251 - _e252.xyz);
    let _e255 = fast_1;
    let _e257 = limited;
    let _e259 = mix(_e255.xyz, _e257, vec3(0.08f));
    fast_1[0u] = _e259.x;
    fast_1[1u] = _e259.y;
    fast_1[2u] = _e259.z;
    let _e266 = spread;
    let _e268 = residual;
    let _e269 = limited;
    let _e270 = fast_1;
    let _e275 = mix(_e266.xyz, (_e268 * (_e269 - _e270.xyz)), vec3(0.04f));
    spread[0u] = _e275.x;
    spread[1u] = _e275.y;
    spread[2u] = _e275.z;
    let _e282 = slow;
    let _e284 = limited;
    let _e286 = mix(_e282.xyz, _e284, vec3(0.02f));
    slow[0u] = _e286.x;
    slow[1u] = _e286.y;
    slow[2u] = _e286.z;
    let _e293 = residual;
    param_12 = _e293;
    let _e294 = centered_u0028_vf3_u003b((&param_12));
    residualColor = _e294;
    let _e295 = residual;
    residualY = dot(vec3<f32>(0.2126f, 0.7152f, 0.0722f), _e295);
    let _e298 = state[0u];
    let _e299 = residualColor;
    let _e300 = residualColor;
    state[0u] = (0.92f * (_e298 + (0.12f * dot(_e299, _e300))));
    let _e307 = slow[3u];
    let _e308 = residualY;
    let _e310 = residualY;
    slow[3u] = (0.92f * (_e307 + ((0.08f * _e308) * _e310)));
    let _e315 = fast_1;
    let _e317 = slow;
    delta = (_e315.xyz - _e317.xyz);
    let _e320 = delta;
    param_13 = _e320;
    let _e321 = centered_u0028_vf3_u003b((&param_13));
    color = _e321;
    let _e322 = delta;
    dy = dot(_e322, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e324 = dy;
    let _e325 = dy;
    py = (_e324 * _e325);
    let _e327 = color;
    let _e328 = color;
    pc = (1.5f * dot(_e327, _e328));
    let _e332 = slow[3u];
    vy = max(0.0000000001f, _e332);
    let _e335 = state[0u];
    vc = max(0.0000000001f, _e335);
    let _e337 = py;
    let _e338 = vy;
    if (_e337 > (0.64f * _e338)) {
        let _e341 = dy;
        local_2 = sign(_e341);
    } else {
        local_2 = 0f;
    }
    let _e343 = local_2;
    polarity = _e343;
    let _e344 = polarity;
    if (_e344 == 0f) {
        local_3 = 0f;
    } else {
        let _e346 = polarity;
        let _e348 = state[1u];
        let _e350 = polarity;
        if (sign(_e348) == _e350) {
            let _e353 = state[1u];
            local_4 = min(4f, (abs(_e353) + 1f));
        } else {
            local_4 = 1f;
        }
        let _e357 = local_4;
        local_3 = (_e346 * _e357);
    }
    let _e359 = local_3;
    state[1u] = _e359;
    let _e361 = pc;
    let _e362 = vc;
    if (_e361 > (0.64f * _e362)) {
        let _e365 = color;
        unitColor = normalize(_e365);
        let _e368 = anchor[3u];
        let _e369 = (_e368 == 0f);
        phi_603_ = _e369;
        if !(_e369) {
            let _e371 = unitColor;
            let _e372 = anchor;
            phi_603_ = (dot(_e371, _e372.xyz) < 0.70710677f);
        }
        let _e377 = phi_603_;
        if _e377 {
            let _e378 = unitColor;
            anchor = vec4<f32>(_e378.x, _e378.y, _e378.z, 1f);
        } else {
            let _e384 = anchor[3u];
            anchor[3u] = min(4f, (_e384 + 1f));
        }
    } else {
        anchor[3u] = 0f;
    }
    let _e390 = state[1u];
    if (abs(_e390) >= 4f) {
        let _e393 = py;
        let _e394 = py;
        let _e395 = vy;
        local_5 = (_e393 / (_e394 + _e395));
    } else {
        local_5 = 0f;
    }
    let _e398 = local_5;
    yTarget = _e398;
    let _e400 = anchor[3u];
    if (_e400 >= 4f) {
        let _e402 = pc;
        let _e403 = pc;
        let _e404 = vc;
        local_6 = (_e402 / (_e403 + _e404));
    } else {
        local_6 = 0f;
    }
    let _e407 = local_6;
    colorTarget = _e407;
    let _e408 = yTarget;
    let _e409 = colorTarget;
    target_ = max(_e408, _e409);
    let _e411 = target_;
    let _e413 = state[2u];
    state[2u] = max(_e411, (0.92f * _e413));
    let _e418 = state[2u];
    gain = (0.229251f * mix(0.015625f, 1f, _e418));
    let _e422 = state[3u];
    remaining_1 = max(0f, (abs(_e422) - 1f));
    let _e426 = gain;
    let _e427 = remaining_1;
    gain = max(_e426, select(0f, 0.05f, (_e427 > 0f)));
    let _e431 = (*peak);
    let _e432 = (*total);
    let _e434 = (_e431 > (0.5f * _e432));
    phi_689_ = _e434;
    if _e434 {
        let _e435 = limited;
        let _e437 = priorFast;
        phi_689_ = (dot(_e435, vec3<f32>(0.2126f, 0.7152f, 0.0722f)) > (2f * dot(_e437, vec3<f32>(0.2126f, 0.7152f, 0.0722f))));
    }
    let _e442 = phi_689_;
    if _e442 {
        let _e443 = (*total);
        let _e444 = (*peak);
        let _e447 = (*total);
        support = clamp(((2f * (_e443 - _e444)) / _e447), 0f, 1f);
        let _e450 = trend;
        let _e451 = limited;
        let _e452 = previous_1;
        if (dot(_e450, (_e451 - _e452.xyz)) < 0f) {
            support = 0f;
        }
        let _e457 = gain;
        let _e458 = support;
        let _e459 = support;
        gain = mix(0.0035820468f, _e457, (_e458 * _e459));
    }
    let _e462 = gain;
    let _e463 = (*p);
    let _e468 = unnamed_1.probes[_e463].schedule[1u];
    gain = max(_e462, _e468);
    let _e470 = remaining_1;
    remaining_1 = max(0f, (_e470 - 1f));
    let _e473 = target_;
    let _e474 = (_e473 > 0f);
    phi_730_ = _e474;
    if _e474 {
        let _e476 = state[3u];
        phi_730_ = (_e476 <= 0f);
    }
    let _e479 = phi_730_;
    let _e480 = remaining_1;
    if (_e479 && (_e480 == 0f)) {
        remaining_1 = 60f;
    }
    let _e483 = remaining_1;
    let _e485 = target_;
    state[3u] = ((_e483 + 1f) * select(-1f, 1f, (_e485 > 0f)));
    let _e491 = state[1u];
    let _e493 = (abs(_e491) > 0f);
    phi_755_ = _e493;
    if _e493 {
        let _e495 = state[1u];
        phi_755_ = (abs(_e495) < 4f);
    }
    let _e499 = phi_755_;
    phi_768_ = _e499;
    if !(_e499) {
        let _e502 = anchor[3u];
        let _e503 = (_e502 > 0f);
        phi_767_ = _e503;
        if _e503 {
            let _e505 = anchor[3u];
            phi_767_ = (_e505 < 4f);
        }
        let _e508 = phi_767_;
        phi_768_ = _e508;
    }
    let _e510 = phi_768_;
    pending = _e510;
    let _e511 = (*bin);
    let _e512 = remaining_1;
    if (_e512 > 0f) {
        local_7 = 2i;
    } else {
        let _e514 = pending;
        local_7 = select(0i, 1i, _e514);
    }
    let _e516 = local_7;
    localRequest[_e511] = _e516;
    let _e518 = previous_1;
    publishedY = dot(_e518.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e521 = fast_1;
    recentY = dot(_e521.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e524 = recentY;
    let _e525 = publishedY;
    let _e530 = slow[3u];
    tolerance = ((0.00001f + (0.05f * max(_e524, _e525))) + (0.2f * sqrt(max(0f, _e530))));
    let _e535 = (*bin);
    let _e536 = recentY;
    let _e537 = publishedY;
    let _e539 = tolerance;
    changeVote[_e535] = clamp(((_e536 - _e537) / _e539), -1f, 1f);
    let _e543 = (*p);
    let _e544 = a;
    let _e545 = previous_1;
    let _e547 = limited;
    let _e548 = gain;
    let _e550 = mix(_e545.xyz, _e547, vec3(_e548));
    let _e551 = gain;
    unnamed_1.probes[_e543].history[_e544] = vec4<f32>(_e550.x, _e550.y, _e550.z, _e551);
    let _e560 = (*p);
    let _e561 = a;
    let _e563 = fast_1;
    unnamed_1.probes[_e560].history[(_e561 + 1u)] = _e563;
    let _e568 = (*p);
    let _e569 = a;
    let _e571 = spread;
    unnamed_1.probes[_e568].history[(_e569 + 2u)] = _e571;
    let _e576 = (*p);
    let _e577 = a;
    let _e579 = slow;
    unnamed_1.probes[_e576].history[(_e577 + 3u)] = _e579;
    let _e584 = (*p);
    let _e585 = a;
    let _e587 = anchor;
    unnamed_1.probes[_e584].history[(_e585 + 4u)] = _e587;
    let _e592 = (*p);
    let _e593 = a;
    let _e595 = state;
    unnamed_1.probes[_e592].history[(_e593 + 5u)] = _e595;
    let _e600 = (*p);
    let _e601 = a;
    let _e606 = unnamed_1.probes[_e600].history[_e601];
    return pow(max(_e606.xyz, vec3<f32>(0f, 0f, 0f)), vec3<f32>(0.2f, 0.2f, 0.2f));
}

fn nonzeroSign_u0028_vf2_u003b(v_1: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e115 = (*v_1);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e115 >= vec2<f32>(0f, 0f)));
}

fn octDecode_u0028_vf2_u003b(uv: ptr<function, vec2<f32>>) -> vec3<f32> {
    var n: vec3<f32>;
    var param_14: vec2<f32>;

    let _e117 = (*uv);
    let _e119 = (*uv)[0u];
    let _e123 = (*uv)[1u];
    n = vec3<f32>(_e117.x, _e117.y, ((1f - abs(_e119)) - abs(_e123)));
    let _e130 = n[2u];
    if (_e130 < 0f) {
        let _e132 = n;
        let _e137 = n;
        param_14 = _e137.xy;
        let _e139 = nonzeroSign_u0028_vf2_u003b((&param_14));
        let _e140 = ((vec2(1f) - abs(_e132.yx)) * _e139);
        n[0u] = _e140.x;
        n[1u] = _e140.y;
    }
    let _e145 = n;
    return normalize(_e145);
}

fn texelDirection_u0028_u1_u003b_u1_u003b(index_1: ptr<function, u32>, size_2: ptr<function, u32>) -> vec3<f32> {
    var param_15: vec2<f32>;

    let _e117 = (*index_1);
    let _e118 = (*size_2);
    let _e121 = (*index_1);
    let _e122 = (*size_2);
    let _e128 = (*size_2);
    param_15 = (((vec2<f32>(f32((_e117 % _e118)), f32((_e121 / _e122))) + vec2(0.5f)) * (2f / f32(_e128))) - vec2(1f));
    let _e134 = octDecode_u0028_vf2_u003b((&param_15));
    return _e134;
}

fn interiorIndex_u0028_u1_u003b_u1_u003b(index_2: ptr<function, u32>, size_3: ptr<function, u32>) -> u32 {
    let _e116 = (*index_2);
    let _e117 = (*size_3);
    let _e120 = (*size_3);
    let _e123 = (*index_2);
    let _e124 = (*size_3);
    return (((((_e116 / _e117) + 1u) * (_e120 + 2u)) + (_e123 % _e124)) + 1u);
}

fn integrateRadiance_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_b1_u003b(start_2: ptr<function, u32>, bin_1: ptr<function, u32>, probe: ptr<function, u32>, end: ptr<function, u32>, lit: ptr<function, bool>) {
    var history: vec4<f32>;
    var c: u32;
    var axis: vec3<f32>;
    var param_16: u32;
    var param_17: u32;
    var observation: vec4<f32>;
    var r: u32;
    var ray: vec4<f32>;
    var cone: f32;
    var square: f32;
    var weight: f32;
    var local_8: f32;
    var cell: vec2<u32>;
    var a_1: u32;
    var local_9: f32;
    var gain_1: f32;

    history = vec4<f32>(0f, 0f, 0f, 0f);
    let _e136 = oldData[3u];
    if (_e136 > 0f) {
        c = 0u;
        loop {
            let _e138 = c;
            if (_e138 < 4u) {
                let _e140 = c;
                let _e141 = (*start_2);
                let _e142 = (*bin_1);
                let _e144 = c;
                let _e150 = unnamed_2.atlas[((_e141 + _e142) + (64u * _e144))][3u];
                history[_e140] = _e150;
                continue;
            } else {
                break;
            }
            continuing {
                let _e152 = c;
                c = (_e152 + bitcast<u32>(1i));
            }
        }
    }
    let _e155 = (*lit);
    if _e155 {
        let _e156 = (*bin_1);
        param_16 = _e156;
        param_17 = 8u;
        let _e157 = texelDirection_u0028_u1_u003b_u1_u003b((&param_16), (&param_17));
        axis = _e157;
        observation = vec4<f32>(0f, 0f, 0f, 0f);
        r = 32u;
        loop {
            let _e158 = r;
            let _e159 = (*end);
            if (_e158 < _e159) {
                let _e161 = r;
                let _e163 = rayDirection[_e161];
                ray = _e163;
                let _e164 = axis;
                let _e165 = ray;
                cone = max(((4f * dot(_e164, _e165.xyz)) - 3f), 0f);
                let _e171 = cone;
                let _e172 = cone;
                square = (_e171 * _e172);
                let _e175 = ray[3u];
                if (_e175 < 0f) {
                    local_8 = 0f;
                } else {
                    let _e177 = square;
                    let _e178 = square;
                    let _e180 = r;
                    let _e183 = rayLight[_e180][3u];
                    local_8 = ((_e177 * _e178) * _e183);
                }
                let _e185 = local_8;
                weight = _e185;
                let _e186 = r;
                let _e189 = rayLight[_e186][3u];
                let _e191 = cone;
                if ((_e189 <= 0f) && (_e191 > 0f)) {
                    let _e194 = (*bin_1);
                    let _e195 = history;
                    radianceHistory[_e194] = _e195;
                    return;
                }
                let _e197 = r;
                let _e199 = rayLight[_e197];
                let _e200 = _e199.xyz;
                let _e205 = weight;
                let _e207 = observation;
                observation = (_e207 + (vec4<f32>(_e200.x, _e200.y, _e200.z, 1f) * _e205));
                continue;
            } else {
                break;
            }
            continuing {
                let _e209 = r;
                r = (_e209 + bitcast<u32>(1i));
            }
        }
        let _e212 = (*end);
        let _e215 = observation;
        observation = (_e215 / vec4(f32((_e212 - 32u))));
        let _e219 = observation[3u];
        if (_e219 > 0f) {
            let _e221 = (*bin_1);
            let _e223 = (*bin_1);
            cell = ((((vec2<u32>((_e221 % 8u), (_e223 / 8u)) * vec2(2u)) + vec2(1u)) * vec2(6u)) / vec2(16u));
            let _e235 = cell[0u];
            let _e237 = cell[1u];
            a_1 = ((_e235 + (6u * _e237)) * 6u);
            let _e241 = (*probe);
            let _e242 = a_1;
            let _e248 = unnamed_1.probes[_e241].history[_e242][3u];
            local_9 = clamp(_e248, 0.0035820468f, 0.05f);
            let _e250 = (*probe);
            let _e255 = unnamed_1.probes[_e250].schedule[1u];
            let _e256 = local_9;
            gain_1 = max(_e255, _e256);
            let _e258 = history;
            let _e259 = observation;
            let _e260 = gain_1;
            history = mix(_e258, _e259, vec4(_e260));
        }
    }
    let _e263 = (*bin_1);
    let _e264 = history;
    radianceHistory[_e263] = _e264;
    return;
}

fn guideBin_u0028_vf3_u003b(d: ptr<function, vec3<f32>>) -> u32 {
    var phi: f32;
    var local_10: f32;
    var phi_293_: bool;

    let _e118 = (*d)[0u];
    let _e119 = (_e118 == 0f);
    phi_293_ = _e119;
    if _e119 {
        let _e121 = (*d)[1u];
        phi_293_ = (_e121 == 0f);
    }
    let _e124 = phi_293_;
    if _e124 {
        local_10 = 0f;
    } else {
        let _e126 = (*d)[1u];
        let _e128 = (*d)[0u];
        local_10 = atan2(_e126, _e128);
    }
    let _e130 = local_10;
    phi = _e130;
    let _e131 = phi;
    let _e139 = (*d)[2u];
    return (min(7u, u32((8f * fract(((_e131 / 6.2831855f) + 1f))))) + (8u * min(7u, u32((4f * (clamp(_e139, -1f, 1f) + 1f))))));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local_11: vec4<f32>;

    let _e116 = (*level);
    if (_e116 == 0u) {
        let _e119 = unnamed.stepLimit;
        local_11 = _e119;
    } else {
        let _e121 = unnamed.farStepLimit;
        local_11 = _e121;
    }
    let _e122 = local_11;
    return _e122;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e115 = unnamed.counts;
    return clamp(_e115.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e115 = gridSize_u0028_();
    s = _e115;
    let _e117 = s[0u];
    let _e119 = s[1u];
    let _e122 = s[2u];
    return ((_e117 * _e119) * _e122);
}

fn lightingCount_u0028_u1_u003b(p_1: ptr<function, u32>) -> u32 {
    let _e115 = (*p_1);
    let _e120 = unnamed_1.probes[_e115].schedule[0u];
    return select(56u, 112u, (abs(_e120) == 112f));
}

fn reuseGeometry_u0028_u1_u003b(p_2: ptr<function, u32>) -> bool {
    let _e115 = (*p_2);
    let _e120 = unnamed_1.probes[_e115].schedule[0u];
    return (_e120 < -1f);
}

fn ddgiUniform_u0028_u1_u003b(value_2: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e116 = gl_LocalInvocationIndex_1;
    if (_e116 == 0u) {
        let _e118 = (*value_2);
        ddgiDecision = _e118;
    }
    let _e119 = workgroupUniformLoad(&ddgiDecision); result = _e119;
    let _e120 = result;
    return _e120;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var probe_1: u32;
    var bin_2: u32;
    var lane: u32;
    var slots: u32;
    var param_18: u32;
    var refresh: bool;
    var param_19: u32;
    var base: u32;
    var source: u32;
    var last_1: u32;
    var param_20: u32;
    var i_1: u32;
    var param_21: u32;
    var spacing: vec3<f32>;
    var param_22: u32;
    var path: vec4<f32>;
    var nearby: bool;
    var at: u32;
    var moved: bool;
    var counts: u32;
    var i_2: u32;
    var activeStatus: f32;
    var local_12: f32;
    var param_23: u32;
    var end_1: u32;
    var param_24: u32;
    var selected: u32;
    var i_3: u32;
    var ray_1: Ray;
    var back: bool;
    var r_1: u32;
    var t: f32;
    var key: u32;
    var param_25: vec3<f32>;
    var local_13: f32;
    var sums: vec4<f32>;
    var hits: vec4<f32>;
    var c_1: u32;
    var key_1: u32;
    var visits: vec4<f32>;
    var halfIndex: u32;
    var mask: u32;
    var prev: vec4<f32>;
    var backs: u32;
    var lit_1: bool;
    var param_26: u32;
    var param_27: u32;
    var param_28: u32;
    var param_29: u32;
    var param_30: bool;
    var c_2: u32;
    var maxDistance: f32;
    var tiles: u32;
    var tile: u32;
    var light: bool;
    var size_4: u32;
    var limit: u32;
    var start_3: u32;
    var i_4: u32;
    var where_: u32;
    var param_31: u32;
    var param_32: u32;
    var previous_2: vec3<f32>;
    var local_14: vec3<f32>;
    var next_1: vec3<f32>;
    var cv: f32;
    var n_1: vec3<f32>;
    var param_33: u32;
    var param_34: u32;
    var sum: vec3<f32>;
    var weightSum_1: f32;
    var peak_1: f32;
    var r_2: u32;
    var path_1: vec4<f32>;
    var cosine: f32;
    var w: f32;
    var local_15: f32;
    var local_16: vec3<f32>;
    var sampleValue_1: vec3<f32>;
    var local_17: vec3<f32>;
    var param_35: u32;
    var param_36: u32;
    var param_37: vec3<f32>;
    var param_38: f32;
    var param_39: f32;
    var param_40: vec3<f32>;
    var param_41: vec3<f32>;
    var param_42: f32;
    var param_43: u32;
    var param_44: u32;
    var param_45: u32;
    var param_46: vec4<f32>;
    var param_47: u32;
    var param_48: u32;
    var param_49: u32;
    var param_50: vec4<f32>;
    var vote: f32;
    var request: i32;
    var i_5: u32;
    var demand: f32;
    var local_18: f32;
    var phi_1309_: bool;
    var phi_1401_: bool;
    var phi_1482_: bool;
    var phi_1573_: bool;
    var phi_2015_: bool;
    var phi_2028_: bool;

    let _e216 = gl_WorkGroupIDArg[0u];
    probe_1 = _e216;
    let _e218 = gl_LocalInvocationID_1[0u];
    bin_2 = _e218;
    let _e219 = probe_1;
    lane = _e219;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u);
    let _e225 = slots;
    let _e226 = lane;
    if ((_e225 + _e226) >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        return;
    }
    let _e233 = slots;
    let _e234 = lane;
    let _e238 = unnamed.plan[(_e233 + _e234)];
    probe_1 = _e238;
    let _e239 = probe_1;
    let _e240 = slots;
    let _e241 = (_e239 >= _e240);
    phi_1309_ = _e241;
    if !(_e241) {
        let _e243 = probe_1;
        let _e246 = unnamed.plan[_e243];
        let _e248 = lane;
        phi_1309_ = ((_e246 & 2147483647u) != (_e248 + 1u));
    }
    let _e252 = phi_1309_;
    if _e252 {
        return;
    }
    let _e253 = probe_1;
    if (_e253 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.probes))))) {
        return;
    }
    let _e259 = probe_1;
    let _e264 = unnamed_1.probes[_e259].schedule[0u];
    param_18 = select(0u, 1u, (_e264 == -1f));
    let _e267 = ddgiUniform_u0028_u1_u003b((&param_18));
    if (_e267 != 0u) {
        return;
    }
    let _e269 = probe_1;
    param_19 = _e269;
    let _e270 = reuseGeometry_u0028_u1_u003b((&param_19));
    refresh = !(_e270);
    let _e272 = bin_2;
    let _e273 = bin_2;
    let _e275 = bin_2;
    atomicStore((&visitCount[_e275]), 0u);
    atomicStore((&guideRays[(64u + _e273)]), 0u);
    atomicStore((&guideRays[_e272]), 0u);
    let _e279 = bin_2;
    if (_e279 < 36u) {
        let _e281 = bin_2;
        localRequest[_e281] = 0i;
        let _e283 = bin_2;
        changeVote[_e283] = 0f;
    }
    let _e285 = bin_2;
    if (_e285 == 0u) {
        let _e287 = probe_1;
        unnamed_1.probes[_e287].signal[0u] = vec3<f32>(0f, 0f, 0f).x;
        unnamed_1.probes[_e287].signal[1u] = vec3<f32>(0f, 0f, 0f).y;
        unnamed_1.probes[_e287].signal[2u] = vec3<f32>(0f, 0f, 0f).z;
        atomicStore((&backCount), 0u);
    }
    let _e303 = probe_1;
    base = (_e303 * 321u);
    let _e305 = lane;
    source = (_e305 * 160u);
    let _e307 = bin_2;
    if (_e307 == 0u) {
        atomicStore((&invalidClassification), 0u);
    }
    workgroupBarrier();
    let _e309 = refresh;
    if _e309 {
        let _e310 = bin_2;
        let _e311 = (_e310 < 32u);
        phi_1401_ = _e311;
        if _e311 {
            let _e312 = source;
            let _e313 = bin_2;
            let _e319 = unnamed_3.rays[(_e312 + _e313)].indirect[3u];
            phi_1401_ = (_e319 < 0f);
        }
        let _e322 = phi_1401_;
        if _e322 {
            let _e323 = atomicOr((&invalidClassification), 1u);
        }
    }
    let _e324 = base;
    let _e329 = unnamed_2.atlas[(_e324 + 320u)][3u];
    if (_e329 == 0f) {
        let _e331 = probe_1;
        param_20 = _e331;
        let _e332 = lightingCount_u0028_u1_u003b((&param_20));
        last_1 = (32u + _e332);
        let _e334 = bin_2;
        i_1 = (32u + _e334);
        loop {
            let _e336 = i_1;
            let _e337 = last_1;
            if (_e336 < _e337) {
                let _e339 = source;
                let _e340 = i_1;
                let _e346 = unnamed_3.rays[(_e339 + _e340)].indirect[3u];
                if (_e346 <= 0f) {
                    let _e348 = atomicOr((&invalidClassification), 1u);
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e349 = i_1;
                i_1 = (_e349 + 64u);
            }
        }
    }
    workgroupBarrier();
    let _e351 = atomicLoad((&invalidClassification));
    param_21 = _e351;
    let _e352 = ddgiUniform_u0028_u1_u003b((&param_21));
    if (_e352 != 0u) {
        return;
    }
    let _e354 = probe_1;
    let _e355 = levelSize_u0028_();
    param_22 = (_e354 / _e355);
    let _e357 = levelStep_u0028_u1_u003b((&param_22));
    spacing = _e357.xyz;
    let _e359 = refresh;
    let _e360 = bin_2;
    if (_e359 && (_e360 < 32u)) {
        let _e363 = source;
        let _e364 = bin_2;
        let _e369 = unnamed_3.rays[(_e363 + _e364)].directionDistance;
        path = _e369;
        let _e371 = path[3u];
        let _e372 = (_e371 >= 0f);
        phi_1482_ = _e372;
        if _e372 {
            let _e373 = path;
            let _e377 = path[3u];
            let _e379 = spacing;
            phi_1482_ = all(((abs(_e373.xyz) * _e377) <= _e379));
        }
        let _e383 = phi_1482_;
        nearby = _e383;
        let _e384 = bin_2;
        at = ((6u * _e384) + 1u);
        let _e387 = probe_1;
        let _e388 = at;
        let _e394 = unnamed_1.probes[_e387].history[_e388][3u];
        let _e396 = path[3u];
        moved = (_e394 != _e396);
        let _e398 = probe_1;
        let _e399 = at;
        let _e401 = path[3u];
        unnamed_1.probes[_e398].history[_e399][3u] = _e401;
        let _e407 = probe_1;
        let _e408 = at;
        let _e410 = source;
        let _e411 = bin_2;
        let _e417 = unnamed_3.rays[(_e410 + _e411)].indirect[0u];
        unnamed_1.probes[_e407].history[(_e408 + 1u)][3u] = _e417;
        let _e423 = bin_2;
        let _e425 = path[3u];
        let _e428 = nearby;
        let _e432 = moved;
        classification[_e423] = ((select(0u, 1u, (_e425 < 0f)) + (256u * select(0u, 1u, _e428))) + (65536u * select(0u, 1u, _e432)));
    }
    let _e437 = bin_2;
    if (_e437 == 0u) {
        let _e439 = base;
        let _e443 = unnamed_2.atlas[(_e439 + 320u)];
        oldData = _e443;
        let _e444 = probe_1;
        let _e447 = unnamed.frame[0u];
        unnamed_1.probes[_e444].schedule[2u] = bitcast<f32>(_e447);
    }
    workgroupBarrier();
    let _e453 = refresh;
    let _e454 = bin_2;
    if (_e453 && (_e454 == 0u)) {
        counts = 0u;
        i_2 = 0u;
        loop {
            let _e457 = i_2;
            if (_e457 < 32u) {
                let _e459 = i_2;
                let _e461 = classification[_e459];
                let _e462 = counts;
                counts = (_e462 + _e461);
                continue;
            } else {
                break;
            }
            continuing {
                let _e464 = i_2;
                i_2 = (_e464 + bitcast<u32>(1i));
            }
        }
        let _e467 = counts;
        let _e469 = ((_e467 & 255u) < 8u);
        phi_1573_ = _e469;
        if _e469 {
            let _e470 = counts;
            phi_1573_ = ((_e470 & 65280u) != 0u);
        }
        let _e474 = phi_1573_;
        activeStatus = select(-1f, 1f, _e474);
        let _e476 = probe_1;
        let _e477 = counts;
        if ((_e477 >> bitcast<u32>(16u)) != 0u) {
            local_12 = 0f;
        } else {
            let _e481 = probe_1;
            let _e486 = unnamed_1.probes[_e481].schedule[3u];
            local_12 = min(180f, (_e486 + 1f));
        }
        let _e489 = local_12;
        unnamed_1.probes[_e476].schedule[3u] = _e489;
        let _e494 = base;
        let _e497 = oldData[3u];
        let _e499 = activeStatus;
        let _e502 = activeStatus;
        unnamed_2.atlas[(_e494 + 320u)][3u] = select(_e502, 0f, ((_e497 < 0f) && (_e499 > 0f)));
    }
    let _e508 = oldData[3u];
    param_23 = select(0u, 1u, (_e508 < 0f));
    let _e511 = ddgiUniform_u0028_u1_u003b((&param_23));
    if (_e511 != 0u) {
        return;
    }
    let _e513 = probe_1;
    param_24 = _e513;
    let _e514 = lightingCount_u0028_u1_u003b((&param_24));
    end_1 = (32u + _e514);
    let _e516 = bin_2;
    if (_e516 < 24u) {
        let _e518 = source;
        let _e520 = bin_2;
        let _e523 = bin_2;
        let _e529 = unnamed_3.rays[((_e518 + 144u) + (_e520 / 4u))].indirect[(_e523 % 4u)];
        selected = u32(_e529);
        let _e531 = selected;
        if (_e531 < 64u) {
            let _e533 = selected;
            let _e535 = atomicAdd((&visitCount[_e533]), 1u);
        }
    }
    let _e536 = bin_2;
    i_3 = (_e536 + 32u);
    loop {
        let _e538 = i_3;
        let _e539 = end_1;
        if (_e538 < _e539) {
            let _e541 = source;
            let _e542 = i_3;
            let _e546 = unnamed_3.rays[(_e541 + _e542)];
            ray_1.directionDistance = _e546.directionDistance;
            ray_1.indirect = _e546.indirect;
            let _e551 = i_3;
            let _e553 = ray_1.directionDistance;
            rayDirection[_e551] = _e553;
            let _e555 = i_3;
            let _e557 = ray_1.indirect;
            rayLight[_e555] = _e557;
            let _e561 = ray_1.directionDistance[3u];
            back = (_e561 < 0f);
            let _e563 = back;
            if _e563 {
                let _e564 = atomicAdd((&backCount), 1u);
            }
            let _e565 = i_3;
            if (_e565 < 88u) {
                let _e567 = i_3;
                r_1 = (_e567 - 32u);
                let _e571 = ray_1.directionDistance[3u];
                let _e573 = spacing;
                t = min(abs(_e571), (length(_e573) * 1.5f));
                let _e577 = r_1;
                let _e578 = t;
                let _e579 = t;
                let _e580 = t;
                moments[_e577] = vec2<f32>(_e578, (_e579 * _e580));
                let _e585 = ray_1.directionDistance;
                param_25 = _e585.xyz;
                let _e587 = guideBin_u0028_vf3_u003b((&param_25));
                key = _e587;
                let _e590 = ray_1.indirect[3u];
                if (_e590 > 0f) {
                    let _e592 = key;
                    let _e593 = r_1;
                    let _e598 = r_1;
                    let _e602 = atomicOr((&guideRays[(_e592 + ((_e593 / 32u) * 64u))]), (1u << bitcast<u32>((_e598 % 32u))));
                }
                let _e603 = i_3;
                let _e605 = back;
                if _e605 {
                    local_13 = 0f;
                } else {
                    let _e607 = ray_1.indirect;
                    local_13 = dot(_e607.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
                }
                let _e610 = local_13;
                guideValues[(_e603 - 32u)] = _e610;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e612 = i_3;
            i_3 = (_e612 + 64u);
        }
    }
    workgroupBarrier();
    let _e614 = bin_2;
    if (_e614 < 16u) {
        sums = vec4<f32>(0f, 0f, 0f, 0f);
        hits = vec4<f32>(0f, 0f, 0f, 0f);
        c_1 = 0u;
        loop {
            let _e616 = c_1;
            if (_e616 < 4u) {
                let _e618 = bin_2;
                let _e620 = c_1;
                key_1 = ((_e618 * 4u) + _e620);
                let _e622 = c_1;
                let _e623 = key_1;
                let _e625 = atomicLoad((&visitCount[_e623]));
                visits[_e622] = f32(_e625);
                halfIndex = 0u;
                loop {
                    let _e628 = halfIndex;
                    if (_e628 < 2u) {
                        let _e630 = key_1;
                        let _e631 = halfIndex;
                        let _e635 = atomicLoad((&guideRays[(_e630 + (_e631 * 64u))]));
                        mask = _e635;
                        let _e636 = c_1;
                        let _e637 = mask;
                        let _e641 = hits[_e636];
                        hits[_e636] = (_e641 + f32(countOneBits(_e637)));
                        loop {
                            let _e644 = mask;
                            if (_e644 != 0u) {
                                let _e646 = c_1;
                                let _e647 = halfIndex;
                                let _e649 = mask;
                                let _e654 = guideValues[((_e647 * 32u) + bitcast<u32>(firstTrailingBit(_e649)))];
                                let _e656 = sums[_e646];
                                sums[_e646] = (_e656 + _e654);
                                let _e659 = mask;
                                let _e661 = mask;
                                mask = (_e661 & (_e659 - 1u));
                                continue;
                            } else {
                                break;
                            }
                        }
                        continue;
                    } else {
                        break;
                    }
                    continuing {
                        let _e663 = halfIndex;
                        halfIndex = (_e663 + bitcast<u32>(1i));
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e666 = c_1;
                c_1 = (_e666 + bitcast<u32>(1i));
            }
        }
        let _e669 = probe_1;
        let _e670 = bin_2;
        let _e671 = probe_1;
        let _e672 = bin_2;
        let _e677 = unnamed_1.probes[_e671].ordinal[_e672];
        let _e678 = visits;
        let _e679 = (_e677 + _e678);
        unnamed_1.probes[_e669].ordinal[_e670] = (_e679 - (floor((_e679 / vec4<f32>(16777216f, 16777216f, 16777216f, 16777216f))) * vec4<f32>(16777216f, 16777216f, 16777216f, 16777216f)));
        let _e688 = probe_1;
        let _e689 = bin_2;
        let _e694 = unnamed_1.probes[_e688].mass[_e689];
        prev = _e694;
        let _e695 = probe_1;
        let _e696 = bin_2;
        let _e697 = prev;
        let _e698 = prev;
        let _e699 = sums;
        let _e700 = hits;
        let _e705 = hits;
        unnamed_1.probes[_e695].mass[_e696] = select(_e697, mix(_e698, (_e699 / max(_e700, vec4<f32>(1f, 1f, 1f, 1f))), vec4(0.125f)), (_e705 > vec4<f32>(0f, 0f, 0f, 0f)));
    }
    let _e712 = atomicLoad((&backCount));
    backs = _e712;
    let _e713 = backs;
    let _e714 = end_1;
    lit_1 = (_e713 < max(1u, u32((0.1f * f32((_e714 - 32u))))));
    let _e721 = base;
    param_26 = (_e721 + 64u);
    let _e723 = bin_2;
    param_27 = _e723;
    let _e724 = probe_1;
    param_28 = _e724;
    let _e725 = end_1;
    param_29 = _e725;
    let _e726 = lit_1;
    param_30 = _e726;
    integrateRadiance_u0028_u1_u003b_u1_u003b_u1_u003b_u1_u003b_b1_u003b((&param_26), (&param_27), (&param_28), (&param_29), (&param_30));
    storageBarrier();
    workgroupBarrier();
    let _e727 = refresh;
    if !(_e727) {
        c_2 = 0u;
        loop {
            let _e729 = c_2;
            if (_e729 < 4u) {
                let _e731 = base;
                let _e733 = bin_2;
                let _e735 = c_2;
                let _e738 = bin_2;
                let _e739 = c_2;
                let _e742 = radianceHistory[_e738][_e739];
                unnamed_2.atlas[(((_e731 + 64u) + _e733) + (64u * _e735))][3u] = _e742;
                continue;
            } else {
                break;
            }
            continuing {
                let _e746 = c_2;
                c_2 = (_e746 + bitcast<u32>(1i));
            }
        }
    }
    let _e749 = spacing;
    maxDistance = (length(_e749) * 1.5f);
    let _e752 = refresh;
    tiles = select(1u, 2u, _e752);
    tile = 0u;
    loop {
        let _e754 = tile;
        let _e755 = tiles;
        if (_e754 < _e755) {
            let _e757 = tile;
            light = (_e757 == 0u);
            let _e759 = light;
            size_4 = select(14u, 6u, _e759);
            let _e761 = light;
            let _e762 = end_1;
            limit = select(88u, _e762, _e761);
            let _e764 = base;
            let _e765 = light;
            start_3 = (_e764 + select(64u, 0u, _e765));
            let _e768 = bin_2;
            i_4 = _e768;
            loop {
                let _e769 = i_4;
                let _e770 = size_4;
                let _e771 = size_4;
                if (_e769 < (_e770 * _e771)) {
                    let _e774 = start_3;
                    let _e775 = i_4;
                    param_31 = _e775;
                    let _e776 = size_4;
                    param_32 = _e776;
                    let _e777 = interiorIndex_u0028_u1_u003b_u1_u003b((&param_31), (&param_32));
                    where_ = (_e774 + _e777);
                    let _e781 = unnamed.frame[0u];
                    if (_e781 == 0u) {
                        local_14 = vec3<f32>(0f, 0f, 0f);
                    } else {
                        let _e783 = where_;
                        let _e786 = unnamed_2.atlas[_e783];
                        local_14 = _e786.xyz;
                    }
                    let _e788 = local_14;
                    previous_2 = _e788;
                    let _e789 = previous_2;
                    next_1 = _e789;
                    cv = 0f;
                    let _e790 = light;
                    let _e792 = lit_1;
                    if (!(_e790) || _e792) {
                        let _e794 = i_4;
                        param_33 = _e794;
                        let _e795 = size_4;
                        param_34 = _e795;
                        let _e796 = texelDirection_u0028_u1_u003b_u1_u003b((&param_33), (&param_34));
                        n_1 = _e796;
                        sum = vec3<f32>(0f, 0f, 0f);
                        weightSum_1 = 0f;
                        peak_1 = 0f;
                        r_2 = 32u;
                        loop {
                            let _e797 = r_2;
                            let _e798 = limit;
                            if (_e797 < _e798) {
                                let _e800 = r_2;
                                let _e802 = rayDirection[_e800];
                                path_1 = _e802;
                                let _e803 = n_1;
                                let _e804 = path_1;
                                cosine = max(0f, dot(_e803, _e804.xyz));
                                let _e808 = light;
                                phi_2015_ = _e808;
                                if _e808 {
                                    let _e809 = r_2;
                                    let _e812 = rayLight[_e809][3u];
                                    phi_2015_ = (_e812 <= 0f);
                                }
                                let _e815 = phi_2015_;
                                let _e816 = cosine;
                                if (_e815 && (_e816 > 0f)) {
                                    weightSum_1 = 0f;
                                    break;
                                }
                                let _e819 = light;
                                phi_2028_ = _e819;
                                if _e819 {
                                    let _e821 = path_1[3u];
                                    phi_2028_ = (_e821 < 0f);
                                }
                                let _e824 = phi_2028_;
                                if _e824 {
                                    continue;
                                }
                                let _e825 = r_2;
                                let _e828 = rayLight[_e825][3u];
                                let _e830 = light;
                                if _e830 {
                                    let _e831 = cosine;
                                    local_15 = _e831;
                                } else {
                                    let _e832 = cosine;
                                    local_15 = pow(_e832, 50f);
                                }
                                let _e834 = local_15;
                                w = (abs(_e828) * _e834);
                                let _e836 = light;
                                if _e836 {
                                    let _e837 = peak_1;
                                    let _e838 = w;
                                    let _e839 = r_2;
                                    let _e841 = rayLight[_e839];
                                    peak_1 = max(_e837, (_e838 * dot(_e841.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f))));
                                }
                                let _e846 = w;
                                let _e847 = light;
                                if _e847 {
                                    let _e848 = r_2;
                                    let _e850 = rayLight[_e848];
                                    local_16 = _e850.xyz;
                                } else {
                                    let _e852 = r_2;
                                    let _e855 = moments[(_e852 - 32u)];
                                    local_16 = vec3<f32>(_e855.x, _e855.y, 0f);
                                }
                                let _e859 = local_16;
                                let _e861 = sum;
                                sum = (_e861 + (_e859 * _e846));
                                let _e863 = w;
                                let _e864 = weightSum_1;
                                weightSum_1 = (_e864 + _e863);
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e866 = r_2;
                                r_2 = (_e866 + bitcast<u32>(1i));
                            }
                        }
                        let _e869 = sum;
                        let _e870 = weightSum_1;
                        let _e871 = limit;
                        sampleValue_1 = (_e869 * (0.5f / max(_e870, (f32((_e871 - 32u)) * 0.000000001f))));
                        let _e878 = weightSum_1;
                        if (_e878 > 0f) {
                            let _e880 = light;
                            if _e880 {
                                let _e881 = sampleValue_1;
                                let _e883 = sum;
                                let _e885 = probe_1;
                                param_35 = _e885;
                                let _e886 = i_4;
                                param_36 = _e886;
                                param_37 = max(_e881, vec3<f32>(0f, 0f, 0f));
                                let _e887 = peak_1;
                                param_38 = _e887;
                                param_39 = dot(_e883, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
                                let _e888 = updateRegional_u0028_u1_u003b_u1_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_35), (&param_36), (&param_37), (&param_38), (&param_39));
                                local_17 = _e888;
                            } else {
                                let _e889 = previous_2;
                                param_40 = _e889;
                                let _e890 = sampleValue_1;
                                param_41 = _e890;
                                let _e891 = weightSum_1;
                                param_42 = _e891;
                                let _e892 = updateDistance_u0028_vf3_u003b_vf3_u003b_f1_u003b((&param_40), (&param_41), (&param_42));
                                local_17 = _e892;
                            }
                            let _e893 = local_17;
                            next_1 = _e893;
                        }
                    }
                    let _e894 = where_;
                    let _e895 = start_3;
                    let _e897 = next_1;
                    let _e902 = start_3;
                    param_43 = _e902;
                    let _e903 = size_4;
                    param_44 = _e903;
                    param_45 = (_e894 - _e895);
                    param_46 = vec4<f32>(_e897.x, _e897.y, _e897.z, 1f);
                    writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_43), (&param_44), (&param_45), (&param_46));
                    let _e904 = next_1;
                    let _e909 = start_3;
                    param_47 = _e909;
                    let _e910 = size_4;
                    param_48 = _e910;
                    let _e911 = i_4;
                    param_49 = _e911;
                    param_50 = vec4<f32>(_e904.x, _e904.y, _e904.z, 1f);
                    publishBorders_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_47), (&param_48), (&param_49), (&param_50));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e912 = i_4;
                    i_4 = (_e912 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e914 = tile;
            tile = (_e914 + bitcast<u32>(1i));
        }
    }
    workgroupBarrier();
    let _e917 = bin_2;
    if (_e917 == 0u) {
        vote = 0f;
        request = 0i;
        i_5 = 0u;
        loop {
            let _e919 = i_5;
            if (_e919 < 36u) {
                let _e921 = i_5;
                let _e923 = changeVote[_e921];
                let _e924 = vote;
                vote = (_e924 + _e923);
                let _e926 = request;
                let _e927 = i_5;
                let _e929 = localRequest[_e927];
                request = max(_e926, _e929);
                continue;
            } else {
                break;
            }
            continuing {
                let _e931 = i_5;
                i_5 = (_e931 + bitcast<u32>(1i));
            }
        }
        let _e934 = request;
        if (_e934 == 2i) {
            local_18 = 1f;
        } else {
            let _e936 = request;
            local_18 = select(0f, -1f, (_e936 == 1i));
        }
        let _e939 = local_18;
        demand = _e939;
        let _e940 = probe_1;
        let _e941 = vote;
        let _e943 = demand;
        let _e944 = vec3<f32>((_e941 / 36f), 1f, _e943);
        unnamed_1.probes[_e940].signal[0u] = _e944.x;
        unnamed_1.probes[_e940].signal[1u] = _e944.y;
        unnamed_1.probes[_e940].signal[2u] = _e944.z;
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(local_invocation_index) gl_LocalInvocationIndex: u32, @builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>) {
    gl_LocalInvocationIndex_1 = gl_LocalInvocationIndex;
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    main_1(gl_WorkGroupID);
}
