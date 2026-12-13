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
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;
var<workgroup> guideRays: array<atomic<u32>, 128>;
var<workgroup> visitCount: array<atomic<u32>, 64>;
var<workgroup> backCount: atomic<u32>;
var<workgroup> invalidClassification: atomic<u32>;
@group(0) @binding(0)
var<storage> unnamed_3: InputRays;
var<workgroup> classification: array<u32, 32>;
var<workgroup> oldData: vec4<f32>;
var<workgroup> rayDirection: array<vec4<f32>, 144>;
var<workgroup> rayLight: array<vec4<f32>, 144>;
var<workgroup> moments: array<vec2<f32>, 56>;
var<workgroup> guideValues: array<f32, 56>;

fn writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b(start: ptr<function, u32>, size: ptr<function, u32>, index: ptr<function, u32>, value: ptr<function, vec4<f32>>) {
    let _e116 = (*start);
    let _e117 = (*index);
    let _e119 = (*value);
    unnamed_2.atlas[(_e116 + _e117)] = _e119;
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

    let _e134 = (*size_1);
    stride = (_e134 + 2u);
    let _e136 = (*size_1);
    last = (_e136 + 1u);
    let _e138 = (*i);
    let _e139 = (*size_1);
    x = ((_e138 % _e139) + 1u);
    let _e142 = (*i);
    let _e143 = (*size_1);
    y = ((_e142 / _e143) + 1u);
    let _e146 = x;
    let _e148 = x;
    let _e149 = (*size_1);
    edgeX = ((_e146 == 1u) || (_e148 == _e149));
    let _e152 = y;
    let _e154 = y;
    let _e155 = (*size_1);
    edgeY = ((_e152 == 1u) || (_e154 == _e155));
    let _e158 = edgeX;
    if _e158 {
        let _e159 = last;
        let _e160 = y;
        let _e162 = stride;
        let _e164 = x;
        let _e166 = last;
        let _e169 = (*start_1);
        param = _e169;
        let _e170 = (*size_1);
        param_1 = _e170;
        param_2 = (((_e159 - _e160) * _e162) + select(_e166, 0u, (_e164 == 1u)));
        let _e171 = (*value_1);
        param_3 = _e171;
        writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param), (&param_1), (&param_2), (&param_3));
    }
    let _e172 = edgeY;
    if _e172 {
        let _e173 = y;
        let _e175 = last;
        let _e177 = stride;
        let _e179 = last;
        let _e181 = x;
        let _e183 = (*start_1);
        param_4 = _e183;
        let _e184 = (*size_1);
        param_5 = _e184;
        param_6 = (((select(_e175, 0u, (_e173 == 1u)) * _e177) + _e179) - _e181);
        let _e185 = (*value_1);
        param_7 = _e185;
        writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_4), (&param_5), (&param_6), (&param_7));
    }
    let _e186 = edgeX;
    let _e187 = edgeY;
    if (_e186 && _e187) {
        let _e189 = y;
        let _e191 = last;
        let _e193 = stride;
        let _e195 = x;
        let _e197 = last;
        let _e200 = (*start_1);
        param_8 = _e200;
        let _e201 = (*size_1);
        param_9 = _e201;
        param_10 = ((select(0u, _e191, (_e189 == 1u)) * _e193) + select(0u, _e197, (_e195 == 1u)));
        let _e202 = (*value_1);
        param_11 = _e202;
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
    var phi_911_: bool;

    let _e127 = (*previous)[0u];
    keep = select(0f, 0.995f, (_e127 > 0f));
    let _e131 = (*previous)[2u];
    packed = u32(clamp(_e131, 0f, 390f));
    let _e134 = packed;
    streak = (_e134 % 8u);
    let _e136 = packed;
    remaining = (_e136 / 8u);
    let _e139 = (*previous)[0u];
    mean = (2f * _e139);
    let _e142 = (*previous)[1u];
    let _e144 = mean;
    let _e145 = mean;
    sigma = sqrt(max(0f, ((2f * _e142) - (_e144 * _e145))));
    let _e150 = keep;
    let _e152 = (*weightSum);
    let _e154 = ((_e150 > 0f) && (_e152 > 0.000000056f));
    phi_911_ = _e154;
    if _e154 {
        let _e155 = mean;
        let _e157 = (*sampleValue)[0u];
        let _e160 = sigma;
        phi_911_ = ((_e155 - (2f * _e157)) > max(0.05f, _e160));
    }
    let _e164 = phi_911_;
    closer = _e164;
    let _e165 = closer;
    if _e165 {
        let _e166 = streak;
        local = min(6u, (_e166 + 1u));
    } else {
        local = 0u;
    }
    let _e169 = local;
    streak = _e169;
    let _e170 = streak;
    if (_e170 == 6u) {
        remaining = 48u;
    }
    let _e172 = remaining;
    let _e174 = keep;
    fast = ((_e172 > 0u) && (_e174 > 0f));
    let _e177 = fast;
    if _e177 {
        keep = 0.97f;
    }
    let _e178 = (*sampleValue);
    let _e180 = (*previous);
    let _e182 = keep;
    let _e184 = mix(_e178.xy, _e180.xy, vec2(_e182));
    next[0u] = _e184.x;
    next[1u] = _e184.y;
    let _e189 = streak;
    let _e190 = remaining;
    if (_e190 > 0u) {
        let _e192 = remaining;
        local_1 = (_e192 - 1u);
    } else {
        local_1 = 0u;
    }
    let _e194 = local_1;
    next[2u] = f32((_e189 + (8u * _e194)));
    let _e199 = next;
    return _e199;
}

fn centered_u0028_vf3_u003b(v: ptr<function, vec3<f32>>) -> vec3<f32> {
    let _e113 = (*v);
    let _e115 = (*v)[0u];
    let _e117 = (*v)[1u];
    let _e120 = (*v)[2u];
    return (_e113 - vec3((((_e115 + _e117) + _e120) / 3f)));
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
    var phi_594_: bool;
    var phi_680_: bool;
    var phi_721_: bool;
    var phi_747_: bool;
    var phi_759_: bool;
    var phi_760_: bool;

    let _e157 = (*bin);
    a = (6u * _e157);
    let _e159 = (*p);
    let _e160 = a;
    let _e165 = unnamed_1.probes[_e159].history[_e160];
    previous_1 = _e165;
    let _e166 = (*p);
    let _e167 = a;
    let _e173 = unnamed_1.probes[_e166].history[(_e167 + 1u)];
    fast_1 = _e173;
    let _e174 = (*p);
    let _e175 = a;
    let _e181 = unnamed_1.probes[_e174].history[(_e175 + 2u)];
    spread = _e181;
    let _e182 = (*p);
    let _e183 = a;
    let _e189 = unnamed_1.probes[_e182].history[(_e183 + 3u)];
    slow = _e189;
    let _e190 = (*p);
    let _e191 = a;
    let _e197 = unnamed_1.probes[_e190].history[(_e191 + 4u)];
    anchor = _e197;
    let _e198 = (*p);
    let _e199 = a;
    let _e205 = unnamed_1.probes[_e198].history[(_e199 + 5u)];
    state = _e205;
    let _e207 = state[3u];
    if (_e207 == 0f) {
        let _e209 = (*x_1);
        slow[0u] = _e209.x;
        slow[1u] = _e209.y;
        slow[2u] = _e209.z;
        fast_1[0u] = _e209.x;
        fast_1[1u] = _e209.y;
        fast_1[2u] = _e209.z;
        previous_1[0u] = _e209.x;
        previous_1[1u] = _e209.y;
        previous_1[2u] = _e209.z;
    }
    let _e228 = (*x_1);
    let _e229 = (*x_1);
    let _e230 = fast_1;
    let _e234 = spread;
    limited = (_e228 - max(vec3<f32>(0f, 0f, 0f), (_e229 - ((vec3(0.1f) + _e230.xyz) + (sqrt(max(_e234.xyz, vec3<f32>(0.00001f, 0.00001f, 0.00001f))) * 8f)))));
    let _e243 = fast_1;
    priorFast = _e243.xyz;
    let _e245 = priorFast;
    let _e246 = slow;
    trend = (_e245 - _e246.xyz);
    let _e249 = limited;
    let _e250 = fast_1;
    residual = (_e249 - _e250.xyz);
    let _e253 = fast_1;
    let _e255 = limited;
    let _e257 = mix(_e253.xyz, _e255, vec3(0.08f));
    fast_1[0u] = _e257.x;
    fast_1[1u] = _e257.y;
    fast_1[2u] = _e257.z;
    let _e264 = spread;
    let _e266 = residual;
    let _e267 = limited;
    let _e268 = fast_1;
    let _e273 = mix(_e264.xyz, (_e266 * (_e267 - _e268.xyz)), vec3(0.04f));
    spread[0u] = _e273.x;
    spread[1u] = _e273.y;
    spread[2u] = _e273.z;
    let _e280 = slow;
    let _e282 = limited;
    let _e284 = mix(_e280.xyz, _e282, vec3(0.02f));
    slow[0u] = _e284.x;
    slow[1u] = _e284.y;
    slow[2u] = _e284.z;
    let _e291 = residual;
    param_12 = _e291;
    let _e292 = centered_u0028_vf3_u003b((&param_12));
    residualColor = _e292;
    let _e293 = residual;
    residualY = dot(vec3<f32>(0.2126f, 0.7152f, 0.0722f), _e293);
    let _e296 = state[0u];
    let _e297 = residualColor;
    let _e298 = residualColor;
    state[0u] = (0.92f * (_e296 + (0.12f * dot(_e297, _e298))));
    let _e305 = slow[3u];
    let _e306 = residualY;
    let _e308 = residualY;
    slow[3u] = (0.92f * (_e305 + ((0.08f * _e306) * _e308)));
    let _e313 = fast_1;
    let _e315 = slow;
    delta = (_e313.xyz - _e315.xyz);
    let _e318 = delta;
    param_13 = _e318;
    let _e319 = centered_u0028_vf3_u003b((&param_13));
    color = _e319;
    let _e320 = delta;
    dy = dot(_e320, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e322 = dy;
    let _e323 = dy;
    py = (_e322 * _e323);
    let _e325 = color;
    let _e326 = color;
    pc = (1.5f * dot(_e325, _e326));
    let _e330 = slow[3u];
    vy = max(0.0000000001f, _e330);
    let _e333 = state[0u];
    vc = max(0.0000000001f, _e333);
    let _e335 = py;
    let _e336 = vy;
    if (_e335 > (0.64f * _e336)) {
        let _e339 = dy;
        local_2 = sign(_e339);
    } else {
        local_2 = 0f;
    }
    let _e341 = local_2;
    polarity = _e341;
    let _e342 = polarity;
    if (_e342 == 0f) {
        local_3 = 0f;
    } else {
        let _e344 = polarity;
        let _e346 = state[1u];
        let _e348 = polarity;
        if (sign(_e346) == _e348) {
            let _e351 = state[1u];
            local_4 = min(4f, (abs(_e351) + 1f));
        } else {
            local_4 = 1f;
        }
        let _e355 = local_4;
        local_3 = (_e344 * _e355);
    }
    let _e357 = local_3;
    state[1u] = _e357;
    let _e359 = pc;
    let _e360 = vc;
    if (_e359 > (0.64f * _e360)) {
        let _e363 = color;
        unitColor = normalize(_e363);
        let _e366 = anchor[3u];
        let _e367 = (_e366 == 0f);
        phi_594_ = _e367;
        if !(_e367) {
            let _e369 = unitColor;
            let _e370 = anchor;
            phi_594_ = (dot(_e369, _e370.xyz) < 0.70710677f);
        }
        let _e375 = phi_594_;
        if _e375 {
            let _e376 = unitColor;
            anchor = vec4<f32>(_e376.x, _e376.y, _e376.z, 1f);
        } else {
            let _e382 = anchor[3u];
            anchor[3u] = min(4f, (_e382 + 1f));
        }
    } else {
        anchor[3u] = 0f;
    }
    let _e388 = state[1u];
    if (abs(_e388) >= 4f) {
        let _e391 = py;
        let _e392 = py;
        let _e393 = vy;
        local_5 = (_e391 / (_e392 + _e393));
    } else {
        local_5 = 0f;
    }
    let _e396 = local_5;
    yTarget = _e396;
    let _e398 = anchor[3u];
    if (_e398 >= 4f) {
        let _e400 = pc;
        let _e401 = pc;
        let _e402 = vc;
        local_6 = (_e400 / (_e401 + _e402));
    } else {
        local_6 = 0f;
    }
    let _e405 = local_6;
    colorTarget = _e405;
    let _e406 = yTarget;
    let _e407 = colorTarget;
    target_ = max(_e406, _e407);
    let _e409 = target_;
    let _e411 = state[2u];
    state[2u] = max(_e409, (0.92f * _e411));
    let _e416 = state[2u];
    gain = (0.229251f * mix(0.015625f, 1f, _e416));
    let _e420 = state[3u];
    remaining_1 = max(0f, (abs(_e420) - 1f));
    let _e424 = gain;
    let _e425 = remaining_1;
    gain = max(_e424, select(0f, 0.05f, (_e425 > 0f)));
    let _e429 = (*peak);
    let _e430 = (*total);
    let _e432 = (_e429 > (0.5f * _e430));
    phi_680_ = _e432;
    if _e432 {
        let _e433 = limited;
        let _e435 = priorFast;
        phi_680_ = (dot(_e433, vec3<f32>(0.2126f, 0.7152f, 0.0722f)) > (2f * dot(_e435, vec3<f32>(0.2126f, 0.7152f, 0.0722f))));
    }
    let _e440 = phi_680_;
    if _e440 {
        let _e441 = (*total);
        let _e442 = (*peak);
        let _e445 = (*total);
        support = clamp(((2f * (_e441 - _e442)) / _e445), 0f, 1f);
        let _e448 = trend;
        let _e449 = limited;
        let _e450 = previous_1;
        if (dot(_e448, (_e449 - _e450.xyz)) < 0f) {
            support = 0f;
        }
        let _e455 = gain;
        let _e456 = support;
        let _e457 = support;
        gain = mix(0.0035820468f, _e455, (_e456 * _e457));
    }
    let _e460 = gain;
    let _e461 = (*p);
    let _e466 = unnamed_1.probes[_e461].schedule[1u];
    gain = max(_e460, _e466);
    let _e468 = remaining_1;
    remaining_1 = max(0f, (_e468 - 1f));
    let _e471 = target_;
    let _e472 = (_e471 > 0f);
    phi_721_ = _e472;
    if _e472 {
        let _e474 = state[3u];
        phi_721_ = (_e474 <= 0f);
    }
    let _e477 = phi_721_;
    let _e478 = remaining_1;
    if (_e477 && (_e478 == 0f)) {
        remaining_1 = 60f;
    }
    let _e481 = remaining_1;
    let _e483 = target_;
    state[3u] = ((_e481 + 1f) * select(-1f, 1f, (_e483 > 0f)));
    let _e489 = state[1u];
    let _e491 = (abs(_e489) > 0f);
    phi_747_ = _e491;
    if _e491 {
        let _e493 = state[1u];
        phi_747_ = (abs(_e493) < 4f);
    }
    let _e497 = phi_747_;
    phi_760_ = _e497;
    if !(_e497) {
        let _e500 = anchor[3u];
        let _e501 = (_e500 > 0f);
        phi_759_ = _e501;
        if _e501 {
            let _e503 = anchor[3u];
            phi_759_ = (_e503 < 4f);
        }
        let _e506 = phi_759_;
        phi_760_ = _e506;
    }
    let _e508 = phi_760_;
    pending = _e508;
    let _e509 = (*bin);
    let _e510 = remaining_1;
    if (_e510 > 0f) {
        local_7 = 2i;
    } else {
        let _e512 = pending;
        local_7 = select(0i, 1i, _e512);
    }
    let _e514 = local_7;
    localRequest[_e509] = _e514;
    let _e516 = previous_1;
    publishedY = dot(_e516.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e519 = fast_1;
    recentY = dot(_e519.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
    let _e522 = recentY;
    let _e523 = publishedY;
    let _e528 = slow[3u];
    tolerance = ((0.00001f + (0.05f * max(_e522, _e523))) + (0.2f * sqrt(max(0f, _e528))));
    let _e533 = (*bin);
    let _e534 = recentY;
    let _e535 = publishedY;
    let _e537 = tolerance;
    changeVote[_e533] = clamp(((_e534 - _e535) / _e537), -1f, 1f);
    let _e541 = (*p);
    let _e542 = a;
    let _e543 = previous_1;
    let _e545 = limited;
    let _e546 = gain;
    let _e548 = mix(_e543.xyz, _e545, vec3(_e546));
    let _e549 = gain;
    unnamed_1.probes[_e541].history[_e542] = vec4<f32>(_e548.x, _e548.y, _e548.z, _e549);
    let _e558 = (*p);
    let _e559 = a;
    let _e561 = fast_1;
    unnamed_1.probes[_e558].history[(_e559 + 1u)] = _e561;
    let _e566 = (*p);
    let _e567 = a;
    let _e569 = spread;
    unnamed_1.probes[_e566].history[(_e567 + 2u)] = _e569;
    let _e574 = (*p);
    let _e575 = a;
    let _e577 = slow;
    unnamed_1.probes[_e574].history[(_e575 + 3u)] = _e577;
    let _e582 = (*p);
    let _e583 = a;
    let _e585 = anchor;
    unnamed_1.probes[_e582].history[(_e583 + 4u)] = _e585;
    let _e590 = (*p);
    let _e591 = a;
    let _e593 = state;
    unnamed_1.probes[_e590].history[(_e591 + 5u)] = _e593;
    let _e598 = (*p);
    let _e599 = a;
    let _e604 = unnamed_1.probes[_e598].history[_e599];
    return pow(max(_e604.xyz, vec3<f32>(0f, 0f, 0f)), vec3<f32>(0.2f, 0.2f, 0.2f));
}

fn nonzeroSign_u0028_vf2_u003b(v_1: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e113 = (*v_1);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e113 >= vec2<f32>(0f, 0f)));
}

fn octDecode_u0028_vf2_u003b(uv: ptr<function, vec2<f32>>) -> vec3<f32> {
    var n: vec3<f32>;
    var param_14: vec2<f32>;

    let _e115 = (*uv);
    let _e117 = (*uv)[0u];
    let _e121 = (*uv)[1u];
    n = vec3<f32>(_e115.x, _e115.y, ((1f - abs(_e117)) - abs(_e121)));
    let _e128 = n[2u];
    if (_e128 < 0f) {
        let _e130 = n;
        let _e135 = n;
        param_14 = _e135.xy;
        let _e137 = nonzeroSign_u0028_vf2_u003b((&param_14));
        let _e138 = ((vec2(1f) - abs(_e130.yx)) * _e137);
        n[0u] = _e138.x;
        n[1u] = _e138.y;
    }
    let _e143 = n;
    return normalize(_e143);
}

fn texelDirection_u0028_u1_u003b_u1_u003b(index_1: ptr<function, u32>, size_2: ptr<function, u32>) -> vec3<f32> {
    var param_15: vec2<f32>;

    let _e115 = (*index_1);
    let _e116 = (*size_2);
    let _e119 = (*index_1);
    let _e120 = (*size_2);
    let _e126 = (*size_2);
    param_15 = (((vec2<f32>(f32((_e115 % _e116)), f32((_e119 / _e120))) + vec2(0.5f)) * (2f / f32(_e126))) - vec2(1f));
    let _e132 = octDecode_u0028_vf2_u003b((&param_15));
    return _e132;
}

fn interiorIndex_u0028_u1_u003b_u1_u003b(index_2: ptr<function, u32>, size_3: ptr<function, u32>) -> u32 {
    let _e114 = (*index_2);
    let _e115 = (*size_3);
    let _e118 = (*size_3);
    let _e121 = (*index_2);
    let _e122 = (*size_3);
    return (((((_e114 / _e115) + 1u) * (_e118 + 2u)) + (_e121 % _e122)) + 1u);
}

fn guideBin_u0028_vf3_u003b(d: ptr<function, vec3<f32>>) -> u32 {
    var phi: f32;
    var local_8: f32;
    var phi_284_: bool;

    let _e116 = (*d)[0u];
    let _e117 = (_e116 == 0f);
    phi_284_ = _e117;
    if _e117 {
        let _e119 = (*d)[1u];
        phi_284_ = (_e119 == 0f);
    }
    let _e122 = phi_284_;
    if _e122 {
        local_8 = 0f;
    } else {
        let _e124 = (*d)[1u];
        let _e126 = (*d)[0u];
        local_8 = atan2(_e124, _e126);
    }
    let _e128 = local_8;
    phi = _e128;
    let _e129 = phi;
    let _e137 = (*d)[2u];
    return (min(7u, u32((8f * fract(((_e129 / 6.2831855f) + 1f))))) + (8u * min(7u, u32((4f * (clamp(_e137, -1f, 1f) + 1f))))));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local_9: vec4<f32>;

    let _e114 = (*level);
    if (_e114 == 0u) {
        let _e117 = unnamed.stepLimit;
        local_9 = _e117;
    } else {
        let _e119 = unnamed.farStepLimit;
        local_9 = _e119;
    }
    let _e120 = local_9;
    return _e120;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e113 = unnamed.counts;
    return clamp(_e113.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e113 = gridSize_u0028_();
    s = _e113;
    let _e115 = s[0u];
    let _e117 = s[1u];
    let _e120 = s[2u];
    return ((_e115 * _e117) * _e120);
}

fn lightingCount_u0028_u1_u003b(p_1: ptr<function, u32>) -> u32 {
    let _e113 = (*p_1);
    let _e118 = unnamed_1.probes[_e113].schedule[0u];
    return select(56u, 112u, (abs(_e118) == 112f));
}

fn reuseGeometry_u0028_u1_u003b(p_2: ptr<function, u32>) -> bool {
    let _e113 = (*p_2);
    let _e118 = unnamed_1.probes[_e113].schedule[0u];
    return (_e118 < -1f);
}

fn ddgiUniform_u0028_u1_u003b(value_2: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e114 = gl_LocalInvocationIndex_1;
    if (_e114 == 0u) {
        let _e116 = (*value_2);
        ddgiDecision = _e116;
    }
    let _e117 = workgroupUniformLoad(&ddgiDecision); result = _e117;
    let _e118 = result;
    return _e118;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var probe: u32;
    var bin_1: u32;
    var lane: u32;
    var slots: u32;
    var param_16: u32;
    var refresh: bool;
    var param_17: u32;
    var base: u32;
    var source: u32;
    var last_1: u32;
    var param_18: u32;
    var i_1: u32;
    var param_19: u32;
    var spacing: vec3<f32>;
    var param_20: u32;
    var path: vec4<f32>;
    var nearby: bool;
    var at: u32;
    var moved: bool;
    var counts: u32;
    var i_2: u32;
    var activeStatus: f32;
    var local_10: f32;
    var param_21: u32;
    var end: u32;
    var param_22: u32;
    var selected: u32;
    var i_3: u32;
    var ray: Ray;
    var back: bool;
    var r: u32;
    var t: f32;
    var key: u32;
    var param_23: vec3<f32>;
    var local_11: f32;
    var sums: vec4<f32>;
    var hits: vec4<f32>;
    var c: u32;
    var key_1: u32;
    var visits: vec4<f32>;
    var halfIndex: u32;
    var mask: u32;
    var prev: vec4<f32>;
    var backs: u32;
    var lit: bool;
    var maxDistance: f32;
    var tiles: u32;
    var tile: u32;
    var light: bool;
    var size_4: u32;
    var limit: u32;
    var start_2: u32;
    var i_4: u32;
    var where_: u32;
    var param_24: u32;
    var param_25: u32;
    var previous_2: vec3<f32>;
    var local_12: vec3<f32>;
    var next_1: vec3<f32>;
    var cv: f32;
    var n_1: vec3<f32>;
    var param_26: u32;
    var param_27: u32;
    var sum: vec3<f32>;
    var weightSum_1: f32;
    var peak_1: f32;
    var r_1: u32;
    var path_1: vec4<f32>;
    var cosine: f32;
    var w: f32;
    var local_13: f32;
    var local_14: vec3<f32>;
    var sampleValue_1: vec3<f32>;
    var local_15: vec3<f32>;
    var param_28: u32;
    var param_29: u32;
    var param_30: vec3<f32>;
    var param_31: f32;
    var param_32: f32;
    var param_33: vec3<f32>;
    var param_34: vec3<f32>;
    var param_35: f32;
    var param_36: u32;
    var param_37: u32;
    var param_38: u32;
    var param_39: vec4<f32>;
    var param_40: u32;
    var param_41: u32;
    var param_42: u32;
    var param_43: vec4<f32>;
    var vote: f32;
    var request: i32;
    var i_5: u32;
    var demand: f32;
    var local_16: f32;
    var phi_1118_: bool;
    var phi_1212_: bool;
    var phi_1293_: bool;
    var phi_1386_: bool;
    var phi_1796_: bool;
    var phi_1809_: bool;

    let _e208 = gl_WorkGroupIDArg[0u];
    probe = _e208;
    let _e210 = gl_LocalInvocationID_1[0u];
    bin_1 = _e210;
    let _e211 = probe;
    lane = _e211;
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.atlas)))) / 321u);
    let _e217 = slots;
    let _e218 = lane;
    if ((_e217 + _e218) >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        return;
    }
    let _e225 = slots;
    let _e226 = lane;
    let _e230 = unnamed.plan[(_e225 + _e226)];
    probe = _e230;
    let _e231 = probe;
    let _e232 = slots;
    let _e233 = (_e231 >= _e232);
    phi_1118_ = _e233;
    if !(_e233) {
        let _e235 = probe;
        let _e238 = unnamed.plan[_e235];
        let _e240 = lane;
        phi_1118_ = ((_e238 & 2147483647u) != (_e240 + 1u));
    }
    let _e244 = phi_1118_;
    if _e244 {
        return;
    }
    let _e245 = probe;
    if (_e245 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.probes))))) {
        return;
    }
    let _e251 = probe;
    let _e256 = unnamed_1.probes[_e251].schedule[0u];
    param_16 = select(0u, 1u, (_e256 == -1f));
    let _e259 = ddgiUniform_u0028_u1_u003b((&param_16));
    if (_e259 != 0u) {
        return;
    }
    let _e261 = probe;
    param_17 = _e261;
    let _e262 = reuseGeometry_u0028_u1_u003b((&param_17));
    refresh = !(_e262);
    let _e264 = bin_1;
    let _e265 = bin_1;
    let _e267 = bin_1;
    atomicStore((&visitCount[_e267]), 0u);
    atomicStore((&guideRays[(64u + _e265)]), 0u);
    atomicStore((&guideRays[_e264]), 0u);
    let _e271 = bin_1;
    if (_e271 < 36u) {
        let _e273 = bin_1;
        localRequest[_e273] = 0i;
        let _e275 = bin_1;
        changeVote[_e275] = 0f;
    }
    let _e277 = bin_1;
    if (_e277 == 0u) {
        let _e279 = probe;
        unnamed_1.probes[_e279].signal[0u] = vec3<f32>(0f, 0f, 0f).x;
        unnamed_1.probes[_e279].signal[1u] = vec3<f32>(0f, 0f, 0f).y;
        unnamed_1.probes[_e279].signal[2u] = vec3<f32>(0f, 0f, 0f).z;
        atomicStore((&backCount), 0u);
    }
    let _e295 = probe;
    base = (_e295 * 321u);
    let _e297 = lane;
    source = (_e297 * 160u);
    let _e299 = bin_1;
    if (_e299 == 0u) {
        atomicStore((&invalidClassification), 0u);
    }
    workgroupBarrier();
    let _e301 = refresh;
    if _e301 {
        let _e302 = bin_1;
        let _e303 = (_e302 < 32u);
        phi_1212_ = _e303;
        if _e303 {
            let _e304 = source;
            let _e305 = bin_1;
            let _e311 = unnamed_3.rays[(_e304 + _e305)].indirect[3u];
            phi_1212_ = (_e311 < 0f);
        }
        let _e314 = phi_1212_;
        if _e314 {
            let _e315 = atomicOr((&invalidClassification), 1u);
        }
    }
    let _e316 = base;
    let _e321 = unnamed_2.atlas[(_e316 + 320u)][3u];
    if (_e321 == 0f) {
        let _e323 = probe;
        param_18 = _e323;
        let _e324 = lightingCount_u0028_u1_u003b((&param_18));
        last_1 = (32u + _e324);
        let _e326 = bin_1;
        i_1 = (32u + _e326);
        loop {
            let _e328 = i_1;
            let _e329 = last_1;
            if (_e328 < _e329) {
                let _e331 = source;
                let _e332 = i_1;
                let _e338 = unnamed_3.rays[(_e331 + _e332)].indirect[3u];
                if (_e338 <= 0f) {
                    let _e340 = atomicOr((&invalidClassification), 1u);
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e341 = i_1;
                i_1 = (_e341 + 64u);
            }
        }
    }
    workgroupBarrier();
    let _e343 = atomicLoad((&invalidClassification));
    param_19 = _e343;
    let _e344 = ddgiUniform_u0028_u1_u003b((&param_19));
    if (_e344 != 0u) {
        return;
    }
    let _e346 = probe;
    let _e347 = levelSize_u0028_();
    param_20 = (_e346 / _e347);
    let _e349 = levelStep_u0028_u1_u003b((&param_20));
    spacing = _e349.xyz;
    let _e351 = refresh;
    let _e352 = bin_1;
    if (_e351 && (_e352 < 32u)) {
        let _e355 = source;
        let _e356 = bin_1;
        let _e361 = unnamed_3.rays[(_e355 + _e356)].directionDistance;
        path = _e361;
        let _e363 = path[3u];
        let _e364 = (_e363 >= 0f);
        phi_1293_ = _e364;
        if _e364 {
            let _e365 = path;
            let _e369 = path[3u];
            let _e371 = spacing;
            phi_1293_ = all(((abs(_e365.xyz) * _e369) <= _e371));
        }
        let _e375 = phi_1293_;
        nearby = _e375;
        let _e376 = bin_1;
        at = ((6u * _e376) + 1u);
        let _e379 = probe;
        let _e380 = at;
        let _e386 = unnamed_1.probes[_e379].history[_e380][3u];
        let _e388 = path[3u];
        moved = (_e386 != _e388);
        let _e390 = probe;
        let _e391 = at;
        let _e393 = path[3u];
        unnamed_1.probes[_e390].history[_e391][3u] = _e393;
        let _e399 = probe;
        let _e400 = at;
        let _e402 = source;
        let _e403 = bin_1;
        let _e409 = unnamed_3.rays[(_e402 + _e403)].indirect[0u];
        unnamed_1.probes[_e399].history[(_e400 + 1u)][3u] = _e409;
        let _e415 = bin_1;
        let _e417 = path[3u];
        let _e420 = nearby;
        let _e424 = moved;
        classification[_e415] = ((select(0u, 1u, (_e417 < 0f)) + (256u * select(0u, 1u, _e420))) + (65536u * select(0u, 1u, _e424)));
    }
    let _e429 = bin_1;
    if (_e429 == 0u) {
        let _e431 = base;
        let _e435 = unnamed_2.atlas[(_e431 + 320u)];
        oldData = _e435;
        let _e436 = probe;
        let _e439 = unnamed.frame[0u];
        unnamed_1.probes[_e436].schedule[2u] = bitcast<f32>(_e439);
    }
    workgroupBarrier();
    let _e445 = refresh;
    let _e446 = bin_1;
    if (_e445 && (_e446 == 0u)) {
        counts = 0u;
        i_2 = 0u;
        loop {
            let _e449 = i_2;
            if (_e449 < 32u) {
                let _e451 = i_2;
                let _e453 = classification[_e451];
                let _e454 = counts;
                counts = (_e454 + _e453);
                continue;
            } else {
                break;
            }
            continuing {
                let _e456 = i_2;
                i_2 = (_e456 + bitcast<u32>(1i));
            }
        }
        let _e459 = counts;
        let _e461 = ((_e459 & 255u) < 8u);
        phi_1386_ = _e461;
        if _e461 {
            let _e462 = counts;
            phi_1386_ = ((_e462 & 65280u) != 0u);
        }
        let _e466 = phi_1386_;
        activeStatus = select(-1f, 1f, _e466);
        let _e468 = probe;
        let _e469 = counts;
        if ((_e469 >> bitcast<u32>(16u)) != 0u) {
            local_10 = 0f;
        } else {
            let _e473 = probe;
            let _e478 = unnamed_1.probes[_e473].schedule[3u];
            local_10 = min(180f, (_e478 + 1f));
        }
        let _e481 = local_10;
        unnamed_1.probes[_e468].schedule[3u] = _e481;
        let _e486 = base;
        let _e489 = oldData[3u];
        let _e491 = activeStatus;
        let _e494 = activeStatus;
        unnamed_2.atlas[(_e486 + 320u)][3u] = select(_e494, 0f, ((_e489 < 0f) && (_e491 > 0f)));
    }
    let _e500 = oldData[3u];
    param_21 = select(0u, 1u, (_e500 < 0f));
    let _e503 = ddgiUniform_u0028_u1_u003b((&param_21));
    if (_e503 != 0u) {
        return;
    }
    let _e505 = probe;
    param_22 = _e505;
    let _e506 = lightingCount_u0028_u1_u003b((&param_22));
    end = (32u + _e506);
    let _e508 = bin_1;
    if (_e508 < 24u) {
        let _e510 = source;
        let _e512 = bin_1;
        let _e515 = bin_1;
        let _e521 = unnamed_3.rays[((_e510 + 144u) + (_e512 / 4u))].indirect[(_e515 % 4u)];
        selected = u32(_e521);
        let _e523 = selected;
        if (_e523 < 64u) {
            let _e525 = selected;
            let _e527 = atomicAdd((&visitCount[_e525]), 1u);
        }
    }
    let _e528 = bin_1;
    i_3 = (_e528 + 32u);
    loop {
        let _e530 = i_3;
        let _e531 = end;
        if (_e530 < _e531) {
            let _e533 = source;
            let _e534 = i_3;
            let _e538 = unnamed_3.rays[(_e533 + _e534)];
            ray.directionDistance = _e538.directionDistance;
            ray.indirect = _e538.indirect;
            let _e543 = i_3;
            let _e545 = ray.directionDistance;
            rayDirection[_e543] = _e545;
            let _e547 = i_3;
            let _e549 = ray.indirect;
            rayLight[_e547] = _e549;
            let _e553 = ray.directionDistance[3u];
            back = (_e553 < 0f);
            let _e555 = back;
            if _e555 {
                let _e556 = atomicAdd((&backCount), 1u);
            }
            let _e557 = i_3;
            if (_e557 < 88u) {
                let _e559 = i_3;
                r = (_e559 - 32u);
                let _e563 = ray.directionDistance[3u];
                let _e565 = spacing;
                t = min(abs(_e563), (length(_e565) * 1.5f));
                let _e569 = r;
                let _e570 = t;
                let _e571 = t;
                let _e572 = t;
                moments[_e569] = vec2<f32>(_e570, (_e571 * _e572));
                let _e577 = ray.directionDistance;
                param_23 = _e577.xyz;
                let _e579 = guideBin_u0028_vf3_u003b((&param_23));
                key = _e579;
                let _e582 = ray.indirect[3u];
                if (_e582 > 0f) {
                    let _e584 = key;
                    let _e585 = r;
                    let _e590 = r;
                    let _e594 = atomicOr((&guideRays[(_e584 + ((_e585 / 32u) * 64u))]), (1u << bitcast<u32>((_e590 % 32u))));
                }
                let _e595 = i_3;
                let _e597 = back;
                if _e597 {
                    local_11 = 0f;
                } else {
                    let _e599 = ray.indirect;
                    local_11 = dot(_e599.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
                }
                let _e602 = local_11;
                guideValues[(_e595 - 32u)] = _e602;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e604 = i_3;
            i_3 = (_e604 + 64u);
        }
    }
    workgroupBarrier();
    let _e606 = bin_1;
    if (_e606 < 16u) {
        sums = vec4<f32>(0f, 0f, 0f, 0f);
        hits = vec4<f32>(0f, 0f, 0f, 0f);
        c = 0u;
        loop {
            let _e608 = c;
            if (_e608 < 4u) {
                let _e610 = bin_1;
                let _e612 = c;
                key_1 = ((_e610 * 4u) + _e612);
                let _e614 = c;
                let _e615 = key_1;
                let _e617 = atomicLoad((&visitCount[_e615]));
                visits[_e614] = f32(_e617);
                halfIndex = 0u;
                loop {
                    let _e620 = halfIndex;
                    if (_e620 < 2u) {
                        let _e622 = key_1;
                        let _e623 = halfIndex;
                        let _e627 = atomicLoad((&guideRays[(_e622 + (_e623 * 64u))]));
                        mask = _e627;
                        let _e628 = c;
                        let _e629 = mask;
                        let _e633 = hits[_e628];
                        hits[_e628] = (_e633 + f32(countOneBits(_e629)));
                        loop {
                            let _e636 = mask;
                            if (_e636 != 0u) {
                                let _e638 = c;
                                let _e639 = halfIndex;
                                let _e641 = mask;
                                let _e646 = guideValues[((_e639 * 32u) + bitcast<u32>(firstTrailingBit(_e641)))];
                                let _e648 = sums[_e638];
                                sums[_e638] = (_e648 + _e646);
                                let _e651 = mask;
                                let _e653 = mask;
                                mask = (_e653 & (_e651 - 1u));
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
                        let _e655 = halfIndex;
                        halfIndex = (_e655 + bitcast<u32>(1i));
                    }
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e658 = c;
                c = (_e658 + bitcast<u32>(1i));
            }
        }
        let _e661 = probe;
        let _e662 = bin_1;
        let _e663 = probe;
        let _e664 = bin_1;
        let _e669 = unnamed_1.probes[_e663].ordinal[_e664];
        let _e670 = visits;
        let _e671 = (_e669 + _e670);
        unnamed_1.probes[_e661].ordinal[_e662] = (_e671 - (floor((_e671 / vec4<f32>(16777216f, 16777216f, 16777216f, 16777216f))) * vec4<f32>(16777216f, 16777216f, 16777216f, 16777216f)));
        let _e680 = probe;
        let _e681 = bin_1;
        let _e686 = unnamed_1.probes[_e680].mass[_e681];
        prev = _e686;
        let _e687 = probe;
        let _e688 = bin_1;
        let _e689 = prev;
        let _e690 = prev;
        let _e691 = sums;
        let _e692 = hits;
        let _e697 = hits;
        unnamed_1.probes[_e687].mass[_e688] = select(_e689, mix(_e690, (_e691 / max(_e692, vec4<f32>(1f, 1f, 1f, 1f))), vec4(0.125f)), (_e697 > vec4<f32>(0f, 0f, 0f, 0f)));
    }
    let _e704 = atomicLoad((&backCount));
    backs = _e704;
    let _e705 = backs;
    let _e706 = end;
    lit = (_e705 < max(1u, u32((0.1f * f32((_e706 - 32u))))));
    let _e713 = spacing;
    maxDistance = (length(_e713) * 1.5f);
    let _e716 = refresh;
    tiles = select(1u, 2u, _e716);
    tile = 0u;
    loop {
        let _e718 = tile;
        let _e719 = tiles;
        if (_e718 < _e719) {
            let _e721 = tile;
            light = (_e721 == 0u);
            let _e723 = light;
            size_4 = select(14u, 6u, _e723);
            let _e725 = light;
            let _e726 = end;
            limit = select(88u, _e726, _e725);
            let _e728 = base;
            let _e729 = light;
            start_2 = (_e728 + select(64u, 0u, _e729));
            let _e732 = bin_1;
            i_4 = _e732;
            loop {
                let _e733 = i_4;
                let _e734 = size_4;
                let _e735 = size_4;
                if (_e733 < (_e734 * _e735)) {
                    let _e738 = start_2;
                    let _e739 = i_4;
                    param_24 = _e739;
                    let _e740 = size_4;
                    param_25 = _e740;
                    let _e741 = interiorIndex_u0028_u1_u003b_u1_u003b((&param_24), (&param_25));
                    where_ = (_e738 + _e741);
                    let _e745 = unnamed.frame[0u];
                    if (_e745 == 0u) {
                        local_12 = vec3<f32>(0f, 0f, 0f);
                    } else {
                        let _e747 = where_;
                        let _e750 = unnamed_2.atlas[_e747];
                        local_12 = _e750.xyz;
                    }
                    let _e752 = local_12;
                    previous_2 = _e752;
                    let _e753 = previous_2;
                    next_1 = _e753;
                    cv = 0f;
                    let _e754 = light;
                    let _e756 = lit;
                    if (!(_e754) || _e756) {
                        let _e758 = i_4;
                        param_26 = _e758;
                        let _e759 = size_4;
                        param_27 = _e759;
                        let _e760 = texelDirection_u0028_u1_u003b_u1_u003b((&param_26), (&param_27));
                        n_1 = _e760;
                        sum = vec3<f32>(0f, 0f, 0f);
                        weightSum_1 = 0f;
                        peak_1 = 0f;
                        r_1 = 32u;
                        loop {
                            let _e761 = r_1;
                            let _e762 = limit;
                            if (_e761 < _e762) {
                                let _e764 = r_1;
                                let _e766 = rayDirection[_e764];
                                path_1 = _e766;
                                let _e767 = n_1;
                                let _e768 = path_1;
                                cosine = max(0f, dot(_e767, _e768.xyz));
                                let _e772 = light;
                                phi_1796_ = _e772;
                                if _e772 {
                                    let _e773 = r_1;
                                    let _e776 = rayLight[_e773][3u];
                                    phi_1796_ = (_e776 <= 0f);
                                }
                                let _e779 = phi_1796_;
                                let _e780 = cosine;
                                if (_e779 && (_e780 > 0f)) {
                                    weightSum_1 = 0f;
                                    break;
                                }
                                let _e783 = light;
                                phi_1809_ = _e783;
                                if _e783 {
                                    let _e785 = path_1[3u];
                                    phi_1809_ = (_e785 < 0f);
                                }
                                let _e788 = phi_1809_;
                                if _e788 {
                                    continue;
                                }
                                let _e789 = r_1;
                                let _e792 = rayLight[_e789][3u];
                                let _e794 = light;
                                if _e794 {
                                    let _e795 = cosine;
                                    local_13 = _e795;
                                } else {
                                    let _e796 = cosine;
                                    local_13 = pow(_e796, 50f);
                                }
                                let _e798 = local_13;
                                w = (abs(_e792) * _e798);
                                let _e800 = light;
                                if _e800 {
                                    let _e801 = peak_1;
                                    let _e802 = w;
                                    let _e803 = r_1;
                                    let _e805 = rayLight[_e803];
                                    peak_1 = max(_e801, (_e802 * dot(_e805.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f))));
                                }
                                let _e810 = w;
                                let _e811 = light;
                                if _e811 {
                                    let _e812 = r_1;
                                    let _e814 = rayLight[_e812];
                                    local_14 = _e814.xyz;
                                } else {
                                    let _e816 = r_1;
                                    let _e819 = moments[(_e816 - 32u)];
                                    local_14 = vec3<f32>(_e819.x, _e819.y, 0f);
                                }
                                let _e823 = local_14;
                                let _e825 = sum;
                                sum = (_e825 + (_e823 * _e810));
                                let _e827 = w;
                                let _e828 = weightSum_1;
                                weightSum_1 = (_e828 + _e827);
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e830 = r_1;
                                r_1 = (_e830 + bitcast<u32>(1i));
                            }
                        }
                        let _e833 = sum;
                        let _e834 = weightSum_1;
                        let _e835 = limit;
                        sampleValue_1 = (_e833 * (0.5f / max(_e834, (f32((_e835 - 32u)) * 0.000000001f))));
                        let _e842 = weightSum_1;
                        if (_e842 > 0f) {
                            let _e844 = light;
                            if _e844 {
                                let _e845 = sampleValue_1;
                                let _e847 = sum;
                                let _e849 = probe;
                                param_28 = _e849;
                                let _e850 = i_4;
                                param_29 = _e850;
                                param_30 = max(_e845, vec3<f32>(0f, 0f, 0f));
                                let _e851 = peak_1;
                                param_31 = _e851;
                                param_32 = dot(_e847, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
                                let _e852 = updateRegional_u0028_u1_u003b_u1_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_28), (&param_29), (&param_30), (&param_31), (&param_32));
                                local_15 = _e852;
                            } else {
                                let _e853 = previous_2;
                                param_33 = _e853;
                                let _e854 = sampleValue_1;
                                param_34 = _e854;
                                let _e855 = weightSum_1;
                                param_35 = _e855;
                                let _e856 = updateDistance_u0028_vf3_u003b_vf3_u003b_f1_u003b((&param_33), (&param_34), (&param_35));
                                local_15 = _e856;
                            }
                            let _e857 = local_15;
                            next_1 = _e857;
                        }
                    }
                    let _e858 = where_;
                    let _e859 = start_2;
                    let _e861 = next_1;
                    let _e866 = start_2;
                    param_36 = _e866;
                    let _e867 = size_4;
                    param_37 = _e867;
                    param_38 = (_e858 - _e859);
                    param_39 = vec4<f32>(_e861.x, _e861.y, _e861.z, 1f);
                    writeTexel_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_36), (&param_37), (&param_38), (&param_39));
                    let _e868 = next_1;
                    let _e873 = start_2;
                    param_40 = _e873;
                    let _e874 = size_4;
                    param_41 = _e874;
                    let _e875 = i_4;
                    param_42 = _e875;
                    param_43 = vec4<f32>(_e868.x, _e868.y, _e868.z, 1f);
                    publishBorders_u0028_u1_u003b_u1_u003b_u1_u003b_vf4_u003b((&param_40), (&param_41), (&param_42), (&param_43));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e876 = i_4;
                    i_4 = (_e876 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e878 = tile;
            tile = (_e878 + bitcast<u32>(1i));
        }
    }
    workgroupBarrier();
    let _e881 = bin_1;
    if (_e881 == 0u) {
        vote = 0f;
        request = 0i;
        i_5 = 0u;
        loop {
            let _e883 = i_5;
            if (_e883 < 36u) {
                let _e885 = i_5;
                let _e887 = changeVote[_e885];
                let _e888 = vote;
                vote = (_e888 + _e887);
                let _e890 = request;
                let _e891 = i_5;
                let _e893 = localRequest[_e891];
                request = max(_e890, _e893);
                continue;
            } else {
                break;
            }
            continuing {
                let _e895 = i_5;
                i_5 = (_e895 + bitcast<u32>(1i));
            }
        }
        let _e898 = request;
        if (_e898 == 2i) {
            local_16 = 1f;
        } else {
            let _e900 = request;
            local_16 = select(0f, -1f, (_e900 == 1i));
        }
        let _e903 = local_16;
        demand = _e903;
        let _e904 = probe;
        let _e905 = vote;
        let _e907 = demand;
        let _e908 = vec3<f32>((_e905 / 36f), 1f, _e907);
        unnamed_1.probes[_e904].signal[0u] = _e908.x;
        unnamed_1.probes[_e904].signal[1u] = _e908.y;
        unnamed_1.probes[_e904].signal[2u] = _e908.z;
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
