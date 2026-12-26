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
}

struct History {
    atlas: array<vec4<f32>>,
}

struct World {
    scene: array<vec4<f32>>,
}

struct Receivers {
    points: array<vec4<f32>>,
}

struct Samples {
    values: array<vec4<f32>>,
}

var<private> sdfUnknown: bool;
@group(0) @binding(1)
var<uniform> unnamed: Frame;
@group(0) @binding(0)
var<storage> unnamed_1: History;
@group(0) @binding(4)
var<storage> unnamed_2: World;
var<private> sdfNormal: mat3x3<f32>;
var<private> gl_GlobalInvocationID_1: vec3<u32>;
@group(0) @binding(2)
var<storage> unnamed_3: Receivers;
@group(0) @binding(3)
var<storage, read_write> unnamed_4: Samples;
var<workgroup> ddgiDecision: u32;

fn hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(material: ptr<function, vec4<f32>>, roughnessTag: ptr<function, f32>, n: ptr<function, vec3<f32>>, v: ptr<function, vec3<f32>>, l: ptr<function, vec3<f32>>) -> vec3<f32> {
    var roughness: f32;
    var metal: f32;
    var nl: f32;
    var nv: f32;
    var halfVector: vec3<f32>;
    var h: vec3<f32>;
    var nh: f32;
    var vh: f32;
    var f0_: vec3<f32>;
    var fresnel: vec3<f32>;
    var alpha: f32;
    var a2_: f32;
    var denom: f32;
    var visibility: f32;

    let _e120 = (*roughnessTag);
    if (_e120 < 1f) {
        let _e122 = (*material);
        return _e122.xyz;
    }
    let _e124 = (*roughnessTag);
    roughness = clamp((_e124 - 1f), 0f, 1f);
    let _e128 = (*material)[3u];
    metal = clamp(_e128, 0f, 1f);
    let _e130 = (*n);
    let _e131 = (*l);
    nl = max(dot(_e130, _e131), 0f);
    let _e134 = (*n);
    let _e135 = (*v);
    nv = max(dot(_e134, _e135), 0f);
    let _e138 = (*v);
    let _e139 = (*l);
    halfVector = (_e138 + _e139);
    let _e141 = halfVector;
    let _e142 = halfVector;
    let _e143 = halfVector;
    h = (_e141 * inverseSqrt(max(dot(_e142, _e143), 0.000000000001f)));
    let _e148 = (*n);
    let _e149 = h;
    nh = clamp(dot(_e148, _e149), 0f, 1f);
    let _e152 = (*v);
    let _e153 = h;
    vh = clamp(dot(_e152, _e153), 0f, 1f);
    let _e156 = (*material);
    let _e158 = metal;
    f0_ = mix(vec3<f32>(0.04f, 0.04f, 0.04f), _e156.xyz, vec3(_e158));
    let _e161 = f0_;
    let _e162 = f0_;
    let _e165 = vh;
    fresnel = (_e161 + ((vec3(1f) - _e162) * pow((1f - _e165), 5f)));
    let _e170 = roughness;
    let _e171 = roughness;
    alpha = max((_e170 * _e171), 0.41421357f);
    let _e174 = alpha;
    let _e175 = alpha;
    a2_ = (_e174 * _e175);
    let _e177 = a2_;
    let _e179 = nh;
    let _e181 = nh;
    denom = (1f + (((_e177 - 1f) * _e179) * _e181));
    let _e184 = nv;
    let _e185 = a2_;
    let _e186 = a2_;
    let _e188 = nl;
    let _e190 = nl;
    let _e195 = nl;
    let _e196 = a2_;
    let _e197 = a2_;
    let _e199 = nv;
    let _e201 = nv;
    visibility = (0.5f / max(((_e184 * sqrt((_e185 + (((1f - _e186) * _e188) * _e190)))) + (_e195 * sqrt((_e196 + (((1f - _e197) * _e199) * _e201))))), 0.000001f));
    let _e209 = fresnel;
    let _e212 = metal;
    let _e215 = (*material);
    let _e218 = fresnel;
    let _e219 = a2_;
    let _e220 = denom;
    let _e221 = denom;
    let _e225 = visibility;
    return ((((vec3(1f) - _e209) * (1f - _e212)) * _e215.xyz) + ((_e218 * (_e219 / (_e220 * _e221))) * _e225));
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v_1: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e106 = (*turn)[0u];
    if _e106 {
        let _e107 = (*v_1);
        local = _e107.yzx;
    } else {
        let _e110 = (*turn)[1u];
        if _e110 {
            let _e111 = (*v_1);
            local_1 = _e111.zxy;
        } else {
            let _e113 = (*v_1);
            local_1 = _e113;
        }
        let _e114 = local_1;
        local = _e114;
    }
    let _e115 = local;
    return _e115;
}

fn sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(p: ptr<function, vec3<f32>>, turn_1: ptr<function, vec2<bool>>, s: ptr<function, vec2<f32>>, dz: ptr<function, f32>, a: ptr<function, vec3<f32>>, b: ptr<function, vec3<f32>>, c: ptr<function, vec3<f32>>) -> f32 {
    var param: vec3<f32>;
    var param_1: vec2<bool>;
    var param_2: vec3<f32>;
    var param_3: vec2<bool>;
    var param_4: vec3<f32>;
    var param_5: vec2<bool>;
    var u: vec2<f32>;
    var v_2: vec2<f32>;
    var w: vec2<f32>;
    var bary: vec3<f32>;
    var det: f32;
    var phi_1165_: bool;
    var phi_1166_: bool;

    let _e119 = (*a);
    let _e120 = (*p);
    param = (_e119 - _e120);
    let _e122 = (*turn_1);
    param_1 = _e122;
    let _e123 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e123;
    let _e124 = (*b);
    let _e125 = (*p);
    param_2 = (_e124 - _e125);
    let _e127 = (*turn_1);
    param_3 = _e127;
    let _e128 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e128;
    let _e129 = (*c);
    let _e130 = (*p);
    param_4 = (_e129 - _e130);
    let _e132 = (*turn_1);
    param_5 = _e132;
    let _e133 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c) = _e133;
    let _e134 = (*a);
    let _e136 = (*s);
    let _e138 = (*a)[2u];
    u = (_e134.xy - (_e136 * _e138));
    let _e141 = (*b);
    let _e143 = (*s);
    let _e145 = (*b)[2u];
    v_2 = (_e141.xy - (_e143 * _e145));
    let _e148 = (*c);
    let _e150 = (*s);
    let _e152 = (*c)[2u];
    w = (_e148.xy - (_e150 * _e152));
    let _e156 = v_2[0u];
    let _e158 = w[1u];
    let _e161 = v_2[1u];
    let _e163 = w[0u];
    let _e167 = w[0u];
    let _e169 = u[1u];
    let _e172 = w[1u];
    let _e174 = u[0u];
    let _e178 = u[0u];
    let _e180 = v_2[1u];
    let _e183 = u[1u];
    let _e185 = v_2[0u];
    bary = vec3<f32>(((_e156 * _e158) - (_e161 * _e163)), ((_e167 * _e169) - (_e172 * _e174)), ((_e178 * _e180) - (_e183 * _e185)));
    let _e190 = bary[0u];
    let _e192 = bary[1u];
    let _e195 = bary[2u];
    det = ((_e190 + _e192) + _e195);
    let _e197 = det;
    let _e198 = (_e197 == 0f);
    phi_1166_ = _e198;
    if !(_e198) {
        let _e200 = bary;
        let _e202 = any((_e200 < vec3<f32>(0f, 0f, 0f)));
        phi_1165_ = _e202;
        if _e202 {
            let _e203 = bary;
            phi_1165_ = any((_e203 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e207 = phi_1165_;
        phi_1166_ = _e207;
    }
    let _e209 = phi_1166_;
    if _e209 {
        return -1f;
    }
    let _e210 = bary;
    let _e212 = (*a)[2u];
    let _e214 = (*b)[2u];
    let _e216 = (*c)[2u];
    let _e219 = det;
    let _e220 = (*dz);
    return (dot(_e210, vec3<f32>(_e212, _e214, _e216)) / (_e219 * _e220));
}

fn infiniteBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e102 = (*v_3);
    return ((bitcast<vec3<u32>>(_e102) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_4: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e102 = (*v_4);
    return ((bitcast<vec3<u32>>(_e102) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn sdfIncomplete_u0028_() {
    sdfUnknown = true;
    return;
}

fn sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b(origin: ptr<function, vec3<f32>>, direction: ptr<function, vec3<f32>>, limit: ptr<function, f32>, epsilon: ptr<function, f32>, anyHit: ptr<function, bool>, best: ptr<function, f32>) -> i32 {
    var found: i32;
    var size: u32;
    var footer: vec4<u32>;
    var table: u32;
    var instance: u32;
    var row: u32;
    var h_1: vec4<u32>;
    var r0_: vec4<f32>;
    var r1_: vec4<f32>;
    var r2_: vec4<f32>;
    var axes: mat3x3<f32>;
    var p_1: vec3<f32>;
    var d: vec3<f32>;
    var grid: vec4<f32>;
    var dims: vec4<u32>;
    var width: f32;
    var start: vec3<f32>;
    var param_6: vec3<f32>;
    var param_7: vec3<f32>;
    var param_8: vec3<f32>;
    var param_9: vec3<f32>;
    var inv: vec3<f32>;
    var nearT: vec3<f32>;
    var farT: vec3<f32>;
    var first: vec3<f32>;
    var last: vec3<f32>;
    var t: f32;
    var stop: f32;
    var ad: vec3<f32>;
    var turn_2: vec2<bool>;
    var aligned: vec3<f32>;
    var param_10: vec3<f32>;
    var param_11: vec2<bool>;
    var shear: vec2<f32>;
    var norm2_: f32;
    var budget: u32;
    var q: vec3<f32>;
    var param_12: vec3<f32>;
    var lookup: vec3<f32>;
    var cell: vec3<u32>;
    var index: u32;
    var slot: u32;
    var pair: vec4<f32>;
    var info: vec2<f32>;
    var local_2: vec2<f32>;
    var f: vec3<f32>;
    var off: vec3<f32>;
    var radius: f32;
    var along: f32;
    var inside: f32;
    var safe: f32;
    var local_3: f32;
    var tagged: u32;
    var begin: u32;
    var end: u32;
    var local_4: f32;
    var boundary: vec3<f32>;
    var child: vec3<u32>;
    var j: u32;
    var range: u32;
    var lo: u32;
    var hi: u32;
    var paths: vec3<f32>;
    var exitT: f32;
    var j_1: u32;
    var id: u32;
    var a_1: u32;
    var distance_: f32;
    var param_13: vec3<f32>;
    var param_14: vec2<bool>;
    var param_15: vec2<f32>;
    var param_16: f32;
    var param_17: vec3<f32>;
    var param_18: vec3<f32>;
    var param_19: vec3<f32>;
    var phi_1218_: bool;
    var phi_1227_: bool;
    var phi_1236_: bool;
    var phi_1244_: bool;
    var phi_1348_: bool;
    var phi_1356_: bool;
    var phi_1365_: bool;
    var phi_1404_: bool;
    var phi_1412_: bool;
    var phi_1420_: bool;
    var phi_1428_: bool;
    var phi_1437_: bool;
    var phi_1447_: bool;
    var phi_1459_: bool;
    var phi_1539_: bool;
    var phi_1552_: bool;
    var phi_1780_: bool;
    var phi_1858_: bool;
    var phi_1937_: bool;
    var phi_1984_: bool;

    let _e182 = (*limit);
    (*best) = _e182;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.scene))));
    let _e187 = size;
    if (_e187 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e189 = size;
    let _e193 = unnamed_2.scene[(_e189 - 1u)];
    footer = bitcast<vec4<u32>>(_e193);
    let _e196 = footer[0u];
    let _e197 = (_e196 == 0u);
    phi_1218_ = _e197;
    if !(_e197) {
        let _e200 = footer[0u];
        phi_1218_ = (_e200 > 64u);
    }
    let _e203 = phi_1218_;
    phi_1227_ = _e203;
    if !(_e203) {
        let _e205 = size;
        let _e207 = footer[0u];
        phi_1227_ = (_e205 <= (4u * _e207));
    }
    let _e211 = phi_1227_;
    phi_1236_ = _e211;
    if !(_e211) {
        let _e214 = footer[1u];
        let _e215 = size;
        phi_1236_ = (_e214 > (_e215 / 2u));
    }
    let _e219 = phi_1236_;
    phi_1244_ = _e219;
    if !(_e219) {
        let _e222 = footer[2u];
        phi_1244_ = (_e222 != 826688595u);
    }
    let _e225 = phi_1244_;
    if _e225 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e226 = size;
    let _e229 = footer[0u];
    table = ((_e226 - 1u) - (4u * _e229));
    instance = 0u;
    loop {
        let _e232 = instance;
        let _e234 = footer[0u];
        if (_e232 < _e234) {
            let _e236 = table;
            let _e237 = instance;
            row = (_e236 + (4u * _e237));
            let _e240 = row;
            let _e243 = unnamed_2.scene[_e240];
            h_1 = bitcast<vec4<u32>>(_e243);
            let _e245 = row;
            let _e249 = unnamed_2.scene[(_e245 + 1u)];
            r0_ = _e249;
            let _e250 = row;
            let _e254 = unnamed_2.scene[(_e250 + 2u)];
            r1_ = _e254;
            let _e255 = row;
            let _e259 = unnamed_2.scene[(_e255 + 3u)];
            r2_ = _e259;
            let _e260 = r0_;
            if all((_e260.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e264 = r0_;
            let _e265 = _e264.xyz;
            let _e266 = r1_;
            let _e267 = _e266.xyz;
            let _e268 = r2_;
            let _e269 = _e268.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e265.x, _e265.y, _e265.z), vec3<f32>(_e267.x, _e267.y, _e267.z), vec3<f32>(_e269.x, _e269.y, _e269.z));
            let _e283 = (*origin);
            let _e284 = axes;
            let _e287 = r0_[3u];
            let _e289 = r1_[3u];
            let _e291 = r2_[3u];
            p_1 = ((_e283 * _e284) + vec3<f32>(_e287, _e289, _e291));
            let _e294 = (*direction);
            let _e295 = axes;
            d = (_e294 * _e295);
            let _e298 = h_1[0u];
            let _e299 = size;
            let _e301 = (_e298 >= (_e299 - 3u));
            phi_1348_ = _e301;
            if !(_e301) {
                let _e304 = h_1[2u];
                let _e305 = size;
                phi_1348_ = (_e304 >= _e305);
            }
            let _e308 = phi_1348_;
            phi_1356_ = _e308;
            if !(_e308) {
                let _e311 = h_1[3u];
                let _e312 = size;
                phi_1356_ = (_e311 >= _e312);
            }
            let _e315 = phi_1356_;
            phi_1365_ = _e315;
            if !(_e315) {
                let _e318 = h_1[1u];
                let _e320 = footer[1u];
                phi_1365_ = (_e318 >= _e320);
            }
            let _e323 = phi_1365_;
            if _e323 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e325 = h_1[0u];
            let _e329 = unnamed_2.scene[(_e325 + 1u)];
            grid = _e329;
            let _e331 = h_1[0u];
            let _e335 = unnamed_2.scene[(_e331 + 2u)];
            dims = bitcast<vec4<u32>>(_e335);
            let _e338 = grid[3u];
            width = _e338;
            let _e339 = p_1;
            let _e340 = grid;
            let _e343 = width;
            start = ((_e339 - _e340.xyz) / vec3(_e343));
            let _e346 = width;
            let _e348 = !((_e346 > 0f));
            phi_1404_ = _e348;
            if !(_e348) {
                let _e350 = start;
                param_6 = _e350;
                let _e351 = nanBits_u0028_vf3_u003b((&param_6));
                phi_1404_ = any(_e351);
            }
            let _e354 = phi_1404_;
            phi_1412_ = _e354;
            if !(_e354) {
                let _e356 = start;
                param_7 = _e356;
                let _e357 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_1412_ = any(_e357);
            }
            let _e360 = phi_1412_;
            phi_1420_ = _e360;
            if !(_e360) {
                let _e362 = d;
                param_8 = _e362;
                let _e363 = nanBits_u0028_vf3_u003b((&param_8));
                phi_1420_ = any(_e363);
            }
            let _e366 = phi_1420_;
            phi_1428_ = _e366;
            if !(_e366) {
                let _e368 = d;
                param_9 = _e368;
                let _e369 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_1428_ = any(_e369);
            }
            let _e372 = phi_1428_;
            phi_1437_ = _e372;
            if !(_e372) {
                let _e374 = dims;
                phi_1437_ = any((_e374.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e379 = phi_1437_;
            phi_1447_ = _e379;
            if !(_e379) {
                let _e381 = dims;
                phi_1447_ = any((_e381.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e386 = phi_1447_;
            phi_1459_ = _e386;
            if !(_e386) {
                let _e389 = dims[3u];
                let _e391 = footer[1u];
                let _e393 = h_1[1u];
                phi_1459_ = (_e389 > (_e391 - _e393));
            }
            let _e397 = phi_1459_;
            if _e397 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e398 = width;
            let _e400 = d;
            let _e401 = d;
            inv = (vec3(_e398) / select(_e400, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e401 == vec3<f32>(0f, 0f, 0f))));
            let _e405 = start;
            let _e407 = inv;
            nearT = (-(_e405) * _e407);
            let _e409 = dims;
            let _e412 = start;
            let _e414 = inv;
            farT = ((vec3<f32>(_e409.xyz) - _e412) * _e414);
            let _e416 = nearT;
            let _e417 = farT;
            first = min(_e416, _e417);
            let _e419 = nearT;
            let _e420 = farT;
            last = max(_e419, _e420);
            let _e422 = (*epsilon);
            let _e424 = first[0u];
            let _e426 = first[1u];
            let _e428 = first[2u];
            t = max(_e422, max(_e424, max(_e426, _e428)));
            let _e432 = (*best);
            let _e434 = last[0u];
            let _e436 = last[1u];
            let _e438 = last[2u];
            stop = min(_e432, min(_e434, min(_e436, _e438)));
            let _e442 = t;
            let _e443 = stop;
            if (_e442 >= _e443) {
                continue;
            }
            let _e445 = d;
            ad = abs(_e445);
            let _e448 = ad[0u];
            let _e450 = ad[1u];
            let _e451 = (_e448 > _e450);
            phi_1539_ = _e451;
            if _e451 {
                let _e453 = ad[0u];
                let _e455 = ad[2u];
                phi_1539_ = (_e453 > _e455);
            }
            let _e458 = phi_1539_;
            let _e460 = ad[1u];
            let _e462 = ad[0u];
            let _e463 = (_e460 >= _e462);
            phi_1552_ = _e463;
            if _e463 {
                let _e465 = ad[1u];
                let _e467 = ad[2u];
                phi_1552_ = (_e465 > _e467);
            }
            let _e470 = phi_1552_;
            turn_2 = vec2<bool>(_e458, _e470);
            let _e472 = d;
            param_10 = _e472;
            let _e473 = turn_2;
            param_11 = _e473;
            let _e474 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e474;
            let _e475 = aligned;
            let _e478 = aligned[2u];
            shear = (_e475.xy / vec2(_e478));
            let _e481 = d;
            let _e482 = d;
            norm2_ = dot(_e481, _e482);
            let _e485 = dims[0u];
            let _e488 = dims[1u];
            let _e491 = dims[2u];
            budget = (4u * (((4u + _e485) + _e488) + _e491));
            loop {
                let _e494 = t;
                let _e495 = stop;
                if (_e494 < _e495) {
                    let _e497 = budget;
                    budget = (_e497 - bitcast<u32>(1i));
                    if (_e497 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e501 = start;
                    let _e502 = d;
                    let _e503 = t;
                    let _e504 = width;
                    let _e508 = dims;
                    q = clamp((_e501 + (_e502 * (_e503 / _e504))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e508.xyz));
                    let _e512 = q;
                    param_12 = _e512;
                    let _e513 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e513) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e515 = q;
                    let _e516 = d;
                    lookup = (_e515 + (sign(_e516) * 0.0005f));
                    let _e520 = lookup;
                    let _e523 = dims;
                    cell = min(vec3<u32>(max(_e520, vec3<f32>(0f, 0f, 0f))), (_e523.xyz - vec3(1u)));
                    let _e529 = cell[0u];
                    let _e531 = dims[0u];
                    let _e533 = cell[1u];
                    let _e535 = dims[1u];
                    let _e537 = cell[2u];
                    index = (_e529 + (_e531 * (_e533 + (_e535 * _e537))));
                    let _e543 = h_1[0u];
                    let _e545 = index;
                    slot = ((_e543 + 3u) + (_e545 / 2u));
                    let _e548 = slot;
                    let _e549 = size;
                    if (_e548 >= (_e549 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e552 = slot;
                    let _e555 = unnamed_2.scene[_e552];
                    pair = _e555;
                    let _e556 = index;
                    if ((_e556 & 1u) == 0u) {
                        let _e559 = pair;
                        local_2 = _e559.xy;
                    } else {
                        let _e561 = pair;
                        local_2 = _e561.zw;
                    }
                    let _e563 = local_2;
                    info = _e563;
                    let _e564 = q;
                    let _e565 = cell;
                    f = (_e564 - vec3<f32>(_e565));
                    let _e568 = f;
                    let _e571 = width;
                    off = ((_e568 - vec3(0.5f)) * _e571);
                    let _e574 = info[0u];
                    let _e576 = width;
                    radius = max(0f, (abs(_e574) - (0.001f * _e576)));
                    let _e580 = d;
                    let _e581 = off;
                    along = dot(_e580, _e581);
                    let _e583 = radius;
                    let _e584 = radius;
                    let _e586 = off;
                    let _e587 = off;
                    inside = ((_e583 * _e584) - dot(_e586, _e587));
                    let _e590 = inside;
                    if (_e590 > 0f) {
                        let _e592 = inside;
                        let _e593 = norm2_;
                        let _e595 = along;
                        let _e596 = along;
                        let _e600 = along;
                        let _e602 = norm2_;
                        local_3 = ((sqrt(((_e592 * _e593) + (_e595 * _e596))) - _e600) * (0.999995f / _e602));
                    } else {
                        local_3 = 0f;
                    }
                    let _e605 = local_3;
                    safe = _e605;
                    let _e606 = safe;
                    let _e607 = width;
                    if (_e606 > _e607) {
                        let _e609 = safe;
                        let _e610 = t;
                        t = (_e610 + _e609);
                        continue;
                    }
                    let _e613 = info[1u];
                    tagged = bitcast<u32>(_e613);
                    let _e615 = tagged;
                    begin = (_e615 & 2147483647u);
                    let _e617 = index;
                    if ((_e617 & 1u) == 0u) {
                        let _e621 = pair[3u];
                        local_4 = _e621;
                    } else {
                        let _e622 = slot;
                        let _e627 = unnamed_2.scene[(_e622 + 1u)][1u];
                        local_4 = _e627;
                    }
                    let _e628 = local_4;
                    end = (bitcast<u32>(_e628) & 2147483647u);
                    let _e631 = begin;
                    let _e632 = end;
                    let _e633 = (_e631 > _e632);
                    phi_1780_ = _e633;
                    if !(_e633) {
                        let _e635 = end;
                        let _e636 = size;
                        let _e638 = h_1[2u];
                        phi_1780_ = (_e635 > (4u * (_e636 - _e638)));
                    }
                    let _e643 = phi_1780_;
                    if _e643 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e644 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e644);
                    let _e646 = tagged;
                    let _e647 = begin;
                    if (_e646 != _e647) {
                        let _e649 = end;
                        let _e650 = begin;
                        if ((_e649 - _e650) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e653 = lookup;
                        let _e654 = cell;
                        child = min(vec3<u32>(max(((_e653 - vec3<f32>(_e654)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e661 = begin;
                        let _e663 = child[0u];
                        let _e666 = child[1u];
                        let _e670 = child[2u];
                        j = (((_e661 + _e663) + (4u * _e666)) + (16u * _e670));
                        let _e674 = h_1[2u];
                        let _e675 = j;
                        let _e678 = j;
                        let _e683 = unnamed_2.scene[(_e674 + (_e675 / 4u))][(_e678 % 4u)];
                        range = bitcast<u32>(_e683);
                        let _e685 = range;
                        lo = (_e685 & 65535u);
                        let _e687 = range;
                        hi = (_e687 >> bitcast<u32>(16u));
                        let _e690 = lo;
                        let _e692 = lo;
                        let _e693 = hi;
                        let _e695 = ((_e690 < 64u) || (_e692 > _e693));
                        phi_1858_ = _e695;
                        if !(_e695) {
                            let _e697 = hi;
                            let _e698 = end;
                            let _e699 = begin;
                            phi_1858_ = (_e697 > (_e698 - _e699));
                        }
                        let _e703 = phi_1858_;
                        if _e703 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e704 = begin;
                        let _e705 = hi;
                        end = (_e704 + _e705);
                        let _e707 = lo;
                        let _e708 = begin;
                        begin = (_e708 + _e707);
                        let _e710 = child;
                        let _e712 = boundary;
                        boundary = ((vec3<f32>(_e710) + _e712) * 0.25f);
                    }
                    let _e715 = boundary;
                    let _e716 = f;
                    let _e718 = inv;
                    let _e720 = d;
                    paths = select(((_e715 - _e716) * _e718), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e720 == vec3<f32>(0f, 0f, 0f)));
                    let _e723 = t;
                    let _e725 = paths[0u];
                    let _e727 = paths[1u];
                    let _e729 = paths[2u];
                    let _e734 = width;
                    exitT = ((_e723 + max(0f, min(_e725, min(_e727, _e729)))) + (_e734 * 0.00025f));
                    let _e737 = begin;
                    j_1 = _e737;
                    loop {
                        let _e738 = j_1;
                        let _e739 = end;
                        if (_e738 < _e739) {
                            let _e742 = h_1[2u];
                            let _e743 = j_1;
                            let _e746 = j_1;
                            let _e751 = unnamed_2.scene[(_e742 + (_e743 / 4u))][(_e746 % 4u)];
                            id = bitcast<u32>(_e751);
                            let _e753 = id;
                            let _e755 = dims[3u];
                            let _e756 = (_e753 >= _e755);
                            phi_1937_ = _e756;
                            if !(_e756) {
                                let _e758 = id;
                                let _e759 = size;
                                let _e761 = h_1[3u];
                                phi_1937_ = (_e758 >= ((_e759 - _e761) / 3u));
                            }
                            let _e766 = phi_1937_;
                            if _e766 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e768 = h_1[3u];
                            let _e769 = id;
                            a_1 = (_e768 + (3u * _e769));
                            let _e772 = a_1;
                            let _e773 = a_1;
                            let _e775 = a_1;
                            let _e777 = p_1;
                            param_13 = _e777;
                            let _e778 = turn_2;
                            param_14 = _e778;
                            let _e779 = shear;
                            param_15 = _e779;
                            let _e781 = aligned[2u];
                            param_16 = _e781;
                            let _e784 = unnamed_2.scene[_e772];
                            param_17 = _e784.xyz;
                            let _e788 = unnamed_2.scene[(_e773 + 1u)];
                            param_18 = _e788.xyz;
                            let _e792 = unnamed_2.scene[(_e775 + 2u)];
                            param_19 = _e792.xyz;
                            let _e794 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e794;
                            let _e795 = distance_;
                            let _e796 = (*epsilon);
                            let _e797 = (_e795 >= _e796);
                            phi_1984_ = _e797;
                            if _e797 {
                                let _e798 = distance_;
                                let _e799 = (*best);
                                phi_1984_ = (_e798 < _e799);
                            }
                            let _e802 = phi_1984_;
                            if _e802 {
                                let _e803 = (*anyHit);
                                if _e803 {
                                    let _e804 = j_1;
                                    end = _e804;
                                    let _e805 = t;
                                    stop = _e805;
                                    let _e807 = footer[0u];
                                    instance = _e807;
                                }
                                let _e808 = distance_;
                                (*best) = _e808;
                                let _e810 = h_1[1u];
                                let _e811 = id;
                                found = bitcast<i32>((_e810 + _e811));
                                let _e814 = axes;
                                sdfNormal = _e814;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e815 = j_1;
                            j_1 = (_e815 + bitcast<u32>(1i));
                        }
                    }
                    let _e818 = stop;
                    let _e819 = (*best);
                    stop = min(_e818, _e819);
                    let _e821 = exitT;
                    let _e822 = t;
                    let _e823 = safe;
                    t = max(_e821, (_e822 + _e823));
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
            let _e826 = instance;
            instance = (_e826 + bitcast<u32>(1i));
        }
    }
    let _e829 = found;
    return _e829;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_5: vec3<f32>;
    var normal: vec3<f32>;
    var denom_1: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_2092_: bool;

    let _e112 = (*light).u;
    u_1 = _e112.xyz;
    let _e115 = (*light).v;
    v_5 = _e115.xyz;
    let _e117 = u_1;
    let _e118 = v_5;
    normal = cross(_e117, _e118);
    let _e120 = normal;
    let _e121 = (*d_1);
    denom_1 = dot(_e120, _e121);
    let _e123 = denom_1;
    if (_e123 == 0f) {
        let _e125 = (*limit_1);
        return _e125;
    }
    let _e126 = normal;
    let _e128 = (*light).center;
    let _e130 = (*p_2);
    let _e133 = denom_1;
    t_1 = (dot(_e126, (_e128.xyz - _e130)) / _e133);
    let _e135 = t_1;
    let _e138 = unnamed.originBias[3u];
    let _e141 = t_1;
    let _e142 = (*limit_1);
    if !(((_e135 > (_e138 * 0.004f)) && (_e141 < _e142))) {
        let _e146 = (*limit_1);
        return _e146;
    }
    let _e147 = (*p_2);
    let _e149 = (*light).center;
    let _e152 = t_1;
    let _e153 = (*d_1);
    q_1 = ((_e147 - _e149.xyz) + (_e153 * _e152));
    let _e156 = q_1;
    let _e157 = u_1;
    let _e160 = u_1;
    let _e161 = u_1;
    let _e163 = (abs(dot(_e156, _e157)) <= dot(_e160, _e161));
    phi_2092_ = _e163;
    if _e163 {
        let _e164 = q_1;
        let _e165 = v_5;
        let _e168 = v_5;
        let _e169 = v_5;
        phi_2092_ = (abs(dot(_e164, _e165)) <= dot(_e168, _e169));
    }
    let _e173 = phi_2092_;
    let _e174 = t_1;
    let _e175 = (*limit_1);
    return select(_e175, _e174, _e173);
}

fn panelCount_u0028_() -> u32 {
    let _e103 = unnamed.counts[3u];
    return min(_e103, 8u);
}

fn visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b(source: ptr<function, u32>, start_1: ptr<function, vec3<f32>>, d_2: ptr<function, vec3<f32>>, limit_2: ptr<function, f32>, eps: ptr<function, f32>) -> bool {
    var param_20: vec3<f32>;
    var param_21: vec3<f32>;
    var i: u32;
    var param_22: Panel;
    var param_23: vec3<f32>;
    var param_24: vec3<f32>;
    var param_25: f32;
    var t_2: f32;
    var param_26: vec3<f32>;
    var param_27: vec3<f32>;
    var param_28: f32;
    var param_29: f32;
    var param_30: bool;
    var param_31: f32;
    var phi_2109_: bool;
    var phi_2120_: bool;
    var phi_2161_: bool;

    let _e120 = (*start_1);
    param_20 = _e120;
    let _e121 = nanBits_u0028_vf3_u003b((&param_20));
    let _e122 = any(_e121);
    phi_2109_ = _e122;
    if !(_e122) {
        let _e124 = (*start_1);
        param_21 = _e124;
        let _e125 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_2109_ = any(_e125);
    }
    let _e128 = phi_2109_;
    phi_2120_ = _e128;
    if !(_e128) {
        let _e130 = (*eps);
        let _e132 = (*limit_2);
        let _e133 = (*eps);
        phi_2120_ = !(((_e130 > 0f) && (_e132 > _e133)));
    }
    let _e138 = phi_2120_;
    if _e138 {
        return false;
    }
    i = 0u;
    loop {
        let _e139 = i;
        let _e140 = panelCount_u0028_();
        if (_e139 < _e140) {
            let _e142 = i;
            let _e143 = (*source);
            let _e144 = (_e142 != _e143);
            phi_2161_ = _e144;
            if _e144 {
                let _e145 = i;
                let _e148 = unnamed.panels[_e145];
                param_22.center = _e148.center;
                param_22.u = _e148.u;
                param_22.v = _e148.v;
                param_22.radiance = _e148.radiance;
                let _e157 = (*start_1);
                param_23 = _e157;
                let _e158 = (*d_2);
                param_24 = _e158;
                let _e159 = (*limit_2);
                param_25 = _e159;
                let _e160 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_22), (&param_23), (&param_24), (&param_25));
                let _e161 = (*limit_2);
                phi_2161_ = (_e160 < _e161);
            }
            let _e164 = phi_2161_;
            if _e164 {
                return false;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e165 = i;
            i = (_e165 + bitcast<u32>(1i));
        }
    }
    let _e168 = (*start_1);
    param_26 = _e168;
    let _e169 = (*d_2);
    param_27 = _e169;
    let _e170 = (*limit_2);
    param_28 = _e170;
    let _e171 = (*eps);
    param_29 = _e171;
    param_30 = true;
    let _e172 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_26), (&param_27), (&param_28), (&param_29), (&param_30), (&param_31));
    let _e173 = param_31;
    t_2 = _e173;
    let _e175 = sdfUnknown;
    return ((_e172 < 0i) && !(_e175));
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e102 = (*x);
    return ((bitcast<u32>(_e102) & 2147483647u) == 2139095040u);
}

fn panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b(source_1: ptr<function, u32>, p_3: ptr<function, vec3<f32>>, n_1: ptr<function, vec3<f32>>, target_: ptr<function, vec3<f32>>) -> bool {
    var eps_1: f32;
    var start_2: vec3<f32>;
    var delta: vec3<f32>;
    var r: f32;
    var param_32: f32;
    var param_33: u32;
    var param_34: vec3<f32>;
    var param_35: vec3<f32>;
    var param_36: f32;
    var param_37: f32;
    var phi_2212_: bool;
    var phi_2220_: bool;

    let _e117 = unnamed.originBias[3u];
    eps_1 = (_e117 * 0.004f);
    let _e119 = (*p_3);
    let _e120 = (*n_1);
    let _e121 = eps_1;
    start_2 = (_e119 + (_e120 * (3f * _e121)));
    let _e125 = (*target_);
    let _e126 = start_2;
    delta = (_e125 - _e126);
    let _e128 = delta;
    r = length(_e128);
    let _e130 = eps_1;
    let _e131 = (_e130 > 0f);
    phi_2212_ = _e131;
    if _e131 {
        let _e132 = r;
        let _e133 = eps_1;
        phi_2212_ = (_e132 > (2f * _e133));
    }
    let _e137 = phi_2212_;
    let _e138 = !(_e137);
    phi_2220_ = _e138;
    if !(_e138) {
        let _e140 = r;
        param_32 = _e140;
        let _e141 = infiniteBits_u0028_f1_u003b((&param_32));
        phi_2220_ = _e141;
    }
    let _e143 = phi_2220_;
    if _e143 {
        return false;
    }
    let _e144 = delta;
    let _e145 = r;
    let _e148 = r;
    let _e149 = eps_1;
    let _e151 = (*source_1);
    param_33 = _e151;
    let _e152 = start_2;
    param_34 = _e152;
    param_35 = (_e144 / vec3(_e145));
    param_36 = (_e148 - _e149);
    let _e153 = eps_1;
    param_37 = _e153;
    let _e154 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_33), (&param_34), (&param_35), (&param_36), (&param_37));
    return _e154;
}

fn tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b(center: ptr<function, vec3<f32>>, u_2: ptr<function, vec3<f32>>, vEdge: ptr<function, vec3<f32>>, n_2: ptr<function, vec3<f32>>) -> f32 {
    var count: i32;
    var previous: vec3<f32>;
    var prevCos: f32;
    var i_1: i32;
    var v_6: vec3<f32>;
    var indexable: array<vec2<f32>, 4>;
    var indexable_1: array<vec2<f32>, 4>;
    var c_1: f32;
    var clipped: array<vec3<f32>, 8>;
    var a_2: vec3<f32>;
    var sum: f32;
    var i_2: i32;
    var b_1: vec3<f32>;
    var axis: vec3<f32>;
    var sine: f32;

    count = 0i;
    let _e120 = (*center);
    let _e121 = (*u_2);
    let _e123 = (*vEdge);
    previous = ((_e120 - _e121) + _e123);
    let _e125 = previous;
    let _e126 = (*n_2);
    prevCos = dot(_e125, _e126);
    i_1 = 0i;
    loop {
        let _e128 = i_1;
        if (_e128 < 4i) {
            let _e130 = (*center);
            let _e131 = i_1;
            indexable = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e134 = indexable[_e131][0u];
            let _e135 = (*u_2);
            let _e138 = i_1;
            indexable_1 = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e141 = indexable_1[_e138][1u];
            let _e142 = (*vEdge);
            v_6 = ((_e130 + (_e135 * _e134)) + (_e142 * _e141));
            let _e145 = v_6;
            let _e146 = (*n_2);
            c_1 = dot(_e145, _e146);
            let _e148 = prevCos;
            let _e150 = c_1;
            if ((_e148 > 0f) != (_e150 > 0f)) {
                let _e153 = count;
                count = (_e153 + 1i);
                let _e155 = previous;
                let _e156 = v_6;
                let _e157 = prevCos;
                let _e158 = prevCos;
                let _e159 = c_1;
                clipped[_e153] = normalize(mix(_e155, _e156, vec3((_e157 / (_e158 - _e159)))));
            }
            let _e166 = c_1;
            if (_e166 > 0f) {
                let _e168 = count;
                count = (_e168 + 1i);
                let _e170 = v_6;
                clipped[_e168] = normalize(_e170);
            }
            let _e173 = v_6;
            previous = _e173;
            let _e174 = c_1;
            prevCos = _e174;
            continue;
        } else {
            break;
        }
        continuing {
            let _e175 = i_1;
            i_1 = (_e175 + 1i);
        }
    }
    let _e177 = count;
    if (_e177 < 3i) {
        return 0f;
    }
    let _e179 = count;
    let _e182 = clipped[(_e179 - 1i)];
    a_2 = _e182;
    sum = 0f;
    i_2 = 0i;
    loop {
        let _e183 = i_2;
        let _e184 = count;
        if (_e183 < _e184) {
            let _e186 = i_2;
            let _e188 = clipped[_e186];
            b_1 = _e188;
            let _e189 = a_2;
            let _e190 = b_1;
            axis = cross(_e189, _e190);
            let _e192 = axis;
            sine = length(_e192);
            let _e194 = sine;
            if (_e194 > 0f) {
                let _e196 = (*n_2);
                let _e197 = axis;
                let _e199 = sine;
                let _e200 = a_2;
                let _e201 = b_1;
                let _e205 = sine;
                let _e207 = sum;
                sum = (_e207 + ((dot(_e196, _e197) * atan2(_e199, dot(_e200, _e201))) / _e205));
            }
            let _e209 = b_1;
            a_2 = _e209;
            continue;
        } else {
            break;
        }
        continuing {
            let _e210 = i_2;
            i_2 = (_e210 + 1i);
        }
    }
    let _e212 = sum;
    return clamp((abs(_e212) / 6.2831855f), 0f, 1f);
}

fn integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b(source_2: ptr<function, u32>, p_4: ptr<function, vec3<f32>>, n_3: ptr<function, vec3<f32>>, view: ptr<function, vec3<f32>>, material_1: ptr<function, vec4<f32>>, roughnessTag_1: ptr<function, f32>) -> vec3<f32> {
    var light_1: Panel;
    var u_3: vec3<f32>;
    var v_7: vec3<f32>;
    var total: vec3<f32>;
    var y: i32;
    var x_1: i32;
    var target_1: vec3<f32>;
    var weight: f32;
    var param_38: vec3<f32>;
    var param_39: vec3<f32>;
    var param_40: vec3<f32>;
    var param_41: vec3<f32>;
    var param_42: u32;
    var param_43: vec3<f32>;
    var param_44: vec3<f32>;
    var param_45: vec3<f32>;
    var param_46: vec4<f32>;
    var param_47: f32;
    var param_48: vec3<f32>;
    var param_49: vec3<f32>;
    var param_50: vec3<f32>;
    var phi_2615_: bool;

    let _e128 = (*source_2);
    let _e131 = unnamed.panels[_e128];
    light_1.center = _e131.center;
    light_1.u = _e131.u;
    light_1.v = _e131.v;
    light_1.radiance = _e131.radiance;
    let _e141 = light_1.u;
    u_3 = (_e141.xyz / vec3(4f));
    let _e146 = light_1.v;
    v_7 = (_e146.xyz / vec3(4f));
    let _e150 = u_3;
    let _e151 = v_7;
    let _e155 = light_1.center;
    let _e157 = (*p_4);
    let _e163 = unnamed.originBias[3u];
    if (abs(dot(normalize(cross(_e150, _e151)), (_e155.xyz - _e157))) < (_e163 * 0.00004f)) {
        return vec3<f32>(0f, 0f, 0f);
    }
    total = vec3<f32>(0f, 0f, 0f);
    y = 0i;
    loop {
        let _e166 = y;
        if (_e166 < 4i) {
            x_1 = 0i;
            loop {
                let _e168 = x_1;
                if (_e168 < 4i) {
                    let _e171 = light_1.center;
                    let _e173 = x_1;
                    let _e177 = u_3;
                    let _e180 = y;
                    let _e184 = v_7;
                    target_1 = ((_e171.xyz + (_e177 * f32(((2i * _e173) - 3i)))) + (_e184 * f32(((2i * _e180) - 3i))));
                    let _e187 = target_1;
                    let _e188 = (*p_4);
                    param_38 = (_e187 - _e188);
                    let _e190 = u_3;
                    param_39 = _e190;
                    let _e191 = v_7;
                    param_40 = _e191;
                    let _e192 = (*n_3);
                    param_41 = _e192;
                    let _e193 = tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_38), (&param_39), (&param_40), (&param_41));
                    weight = _e193;
                    let _e194 = weight;
                    let _e195 = (_e194 > 0f);
                    phi_2615_ = _e195;
                    if _e195 {
                        let _e196 = (*source_2);
                        param_42 = _e196;
                        let _e197 = (*p_4);
                        param_43 = _e197;
                        let _e198 = (*n_3);
                        param_44 = _e198;
                        let _e199 = target_1;
                        param_45 = _e199;
                        let _e200 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_42), (&param_43), (&param_44), (&param_45));
                        phi_2615_ = _e200;
                    }
                    let _e202 = phi_2615_;
                    if _e202 {
                        let _e203 = weight;
                        let _e204 = target_1;
                        let _e205 = (*p_4);
                        let _e208 = (*material_1);
                        param_46 = _e208;
                        let _e209 = (*roughnessTag_1);
                        param_47 = _e209;
                        let _e210 = (*n_3);
                        param_48 = _e210;
                        let _e211 = (*view);
                        param_49 = _e211;
                        param_50 = normalize((_e204 - _e205));
                        let _e212 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_46), (&param_47), (&param_48), (&param_49), (&param_50));
                        let _e214 = total;
                        total = (_e214 + (_e212 * _e203));
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e216 = x_1;
                    x_1 = (_e216 + 1i);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e218 = y;
            y = (_e218 + 1i);
        }
    }
    let _e220 = total;
    return _e220;
}

fn rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b(light_2: ptr<function, Panel>, p_5: ptr<function, vec3<f32>>) -> f32 {
    var u_4: vec3<f32>;
    var v_8: vec3<f32>;
    var q_2: vec3<f32>;
    var nearest: vec3<f32>;
    var radial: f32;
    var window: f32;

    let _e111 = (*light_2).center[3u];
    if (_e111 == 0f) {
        return 1f;
    }
    let _e114 = (*light_2).u;
    u_4 = _e114.xyz;
    let _e117 = (*light_2).v;
    v_8 = _e117.xyz;
    let _e119 = (*p_5);
    let _e121 = (*light_2).center;
    q_2 = (_e119 - _e121.xyz);
    let _e124 = q_2;
    let _e125 = u_4;
    let _e126 = v_8;
    if (dot(_e124, cross(_e125, _e126)) <= 0f) {
        return 0f;
    }
    let _e130 = q_2;
    let _e131 = u_4;
    let _e132 = q_2;
    let _e133 = u_4;
    let _e135 = u_4;
    let _e136 = u_4;
    let _e142 = v_8;
    let _e143 = q_2;
    let _e144 = v_8;
    let _e146 = v_8;
    let _e147 = v_8;
    nearest = ((_e130 - (_e131 * clamp((dot(_e132, _e133) / dot(_e135, _e136)), -1f, 1f))) - (_e142 * clamp((dot(_e143, _e144) / dot(_e146, _e147)), -1f, 1f)));
    let _e153 = nearest;
    let _e154 = nearest;
    let _e158 = (*light_2).center[3u];
    let _e161 = (*light_2).center[3u];
    radial = (dot(_e153, _e154) / (_e158 * _e161));
    let _e164 = radial;
    let _e165 = radial;
    window = max(0f, (1f - (_e164 * _e165)));
    let _e169 = window;
    let _e170 = window;
    return (_e169 * _e170);
}

fn analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b(p_6: ptr<function, vec3<f32>>, n_4: ptr<function, vec3<f32>>, view_1: ptr<function, vec3<f32>>, material_2: ptr<function, vec4<f32>>, roughnessTag_2: ptr<function, f32>) -> vec3<f32> {
    var result: vec3<f32>;
    var l_1: vec3<f32>;
    var nl_1: f32;
    var eps_2: f32;
    var param_51: u32;
    var param_52: vec3<f32>;
    var param_53: vec3<f32>;
    var param_54: f32;
    var param_55: f32;
    var param_56: vec4<f32>;
    var param_57: f32;
    var param_58: vec3<f32>;
    var param_59: vec3<f32>;
    var param_60: vec3<f32>;
    var count_1: u32;
    var i_3: u32;
    var light_3: Panel;
    var delta_1: vec3<f32>;
    var r2_1: f32;
    var radius_1: f32;
    var radial_1: f32;
    var window_1: f32;
    var weight_1: f32;
    var param_61: u32;
    var param_62: vec3<f32>;
    var param_63: vec3<f32>;
    var param_64: vec3<f32>;
    var param_65: vec4<f32>;
    var param_66: f32;
    var param_67: vec3<f32>;
    var param_68: vec3<f32>;
    var param_69: vec3<f32>;
    var phi_2748_: bool;
    var phi_2769_: bool;
    var phi_2845_: bool;
    var phi_2907_: bool;
    var phi_2920_: bool;

    result = vec3<f32>(0f, 0f, 0f);
    let _e139 = unnamed.sunDirection;
    l_1 = _e139.xyz;
    let _e141 = (*n_4);
    let _e142 = l_1;
    nl_1 = dot(_e141, _e142);
    let _e146 = unnamed.originBias[3u];
    eps_2 = (_e146 * 0.004f);
    let _e149 = unnamed.sunLuxCount;
    let _e153 = nl_1;
    let _e155 = (any((_e149.xyz > vec3<f32>(0f, 0f, 0f))) && (_e153 > 0f));
    phi_2748_ = _e155;
    if _e155 {
        let _e156 = l_1;
        let _e157 = l_1;
        phi_2748_ = (abs((dot(_e156, _e157) - 1f)) < 0.001f);
    }
    let _e163 = phi_2748_;
    let _e164 = eps_2;
    let _e166 = (_e163 && (_e164 > 0f));
    phi_2769_ = _e166;
    if _e166 {
        let _e167 = (*p_6);
        let _e168 = (*n_4);
        let _e169 = eps_2;
        param_51 = 8u;
        param_52 = (_e167 + (_e168 * (3f * _e169)));
        let _e173 = l_1;
        param_53 = _e173;
        param_54 = 0x1.fffffep+127f;
        let _e174 = eps_2;
        param_55 = _e174;
        let _e175 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_51), (&param_52), (&param_53), (&param_54), (&param_55));
        phi_2769_ = _e175;
    }
    let _e177 = phi_2769_;
    if _e177 {
        let _e179 = unnamed.sunLuxCount;
        let _e181 = nl_1;
        let _e184 = (*material_2);
        param_56 = _e184;
        let _e185 = (*roughnessTag_2);
        param_57 = _e185;
        let _e186 = (*n_4);
        param_58 = _e186;
        let _e187 = (*view_1);
        param_59 = _e187;
        let _e188 = l_1;
        param_60 = _e188;
        let _e189 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_56), (&param_57), (&param_58), (&param_59), (&param_60));
        let _e191 = result;
        result = (_e191 + ((_e179.xyz * (_e181 / 3.1415927f)) * _e189));
    }
    let _e195 = unnamed.sunLuxCount[3u];
    let _e197 = panelCount_u0028_();
    count_1 = min(bitcast<u32>(_e195), (8u - _e197));
    i_3 = 0u;
    loop {
        let _e200 = i_3;
        let _e201 = count_1;
        if (_e200 < _e201) {
            let _e203 = i_3;
            let _e207 = unnamed.panels[(7u - _e203)];
            light_3.center = _e207.center;
            light_3.u = _e207.u;
            light_3.v = _e207.v;
            light_3.radiance = _e207.radiance;
            let _e217 = light_3.center;
            let _e219 = (*p_6);
            delta_1 = (_e217.xyz - _e219);
            let _e221 = delta_1;
            let _e222 = delta_1;
            r2_1 = dot(_e221, _e222);
            let _e226 = light_3.center[3u];
            radius_1 = _e226;
            let _e227 = r2_1;
            let _e228 = (_e227 > 0f);
            phi_2845_ = _e228;
            if _e228 {
                let _e229 = r2_1;
                let _e230 = radius_1;
                let _e231 = radius_1;
                phi_2845_ = (_e229 < (_e230 * _e231));
            }
            let _e235 = phi_2845_;
            if !(_e235) {
                continue;
            }
            let _e237 = delta_1;
            let _e238 = r2_1;
            l_1 = (_e237 * inverseSqrt(_e238));
            let _e241 = (*n_4);
            let _e242 = l_1;
            nl_1 = max(dot(_e241, _e242), 0f);
            let _e245 = r2_1;
            let _e246 = radius_1;
            let _e247 = radius_1;
            radial_1 = (_e245 / (_e246 * _e247));
            let _e250 = radial_1;
            let _e251 = radial_1;
            window_1 = (1f - (_e250 * _e251));
            let _e254 = nl_1;
            let _e255 = window_1;
            let _e257 = window_1;
            let _e259 = r2_1;
            weight_1 = (((_e254 * _e255) * _e257) / (3.1415927f * max(_e259, 0.01f)));
            let _e265 = light_3.v[1u];
            if (_e265 != 0f) {
                let _e269 = light_3.v[0u];
                let _e272 = light_3.u[3u];
                let _e273 = l_1;
                let _e276 = light_3.u;
                let _e280 = weight_1;
                weight_1 = (_e280 * smoothstep(_e269, _e272, dot(-(_e273), _e276.xyz)));
            }
            let _e282 = weight_1;
            let _e283 = (_e282 > 0f);
            phi_2907_ = _e283;
            if _e283 {
                let _e285 = light_3.radiance;
                phi_2907_ = any((_e285.xyz > vec3<f32>(0f, 0f, 0f)));
            }
            let _e290 = phi_2907_;
            phi_2920_ = _e290;
            if _e290 {
                param_61 = 8u;
                let _e291 = (*p_6);
                param_62 = _e291;
                let _e292 = (*n_4);
                param_63 = _e292;
                let _e294 = light_3.center;
                param_64 = _e294.xyz;
                let _e296 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_61), (&param_62), (&param_63), (&param_64));
                phi_2920_ = _e296;
            }
            let _e298 = phi_2920_;
            if _e298 {
                let _e300 = light_3.radiance;
                let _e302 = weight_1;
                let _e304 = (*material_2);
                param_65 = _e304;
                let _e305 = (*roughnessTag_2);
                param_66 = _e305;
                let _e306 = (*n_4);
                param_67 = _e306;
                let _e307 = (*view_1);
                param_68 = _e307;
                let _e308 = l_1;
                param_69 = _e308;
                let _e309 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_65), (&param_66), (&param_67), (&param_68), (&param_69));
                let _e311 = result;
                result = (_e311 + ((_e300.xyz * _e302) * _e309));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e313 = i_3;
            i_3 = (_e313 + bitcast<u32>(1i));
        }
    }
    let _e316 = result;
    return _e316;
}

fn hitAmbient_u0028_() -> vec3<f32> {
    var local_5: vec3<f32>;

    let _e104 = unnamed.sky[3u];
    if (_e104 == 0f) {
        let _e107 = unnamed.sky;
        local_5 = _e107.xyz;
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e109 = local_5;
    return _e109;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e102 = unnamed.counts;
    return clamp(_e102.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e102 = gridSize_u0028_();
    s_1 = _e102;
    let _e104 = s_1[0u];
    let _e106 = s_1[1u];
    let _e109 = s_1[2u];
    return ((_e104 * _e106) * _e109);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_6: vec4<u32>;

    let _e103 = (*level);
    if (_e103 == 0u) {
        let _e106 = unnamed.nearRing;
        local_6 = _e106;
    } else {
        let _e108 = unnamed.farRing;
        local_6 = _e108;
    }
    let _e109 = local_6;
    let _e111 = gridSize_u0028_();
    return (_e109.xyz % _e111);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_2: vec3<u32>;
    var p_7: vec3<u32>;
    var param_70: u32;

    let _e106 = gridSize_u0028_();
    s_2 = _e106;
    let _e109 = unnamed.frame[3u];
    if (_e109 == 0u) {
        let _e112 = (*logical)[0u];
        let _e114 = s_2[0u];
        let _e116 = (*logical)[1u];
        let _e118 = s_2[1u];
        let _e120 = (*logical)[2u];
        return (_e112 + (_e114 * (_e116 + (_e118 * _e120))));
    }
    let _e125 = (*logical);
    let _e126 = (*level_1);
    param_70 = _e126;
    let _e127 = ring_u0028_u1_u003b((&param_70));
    let _e129 = s_2;
    p_7 = ((_e125 + _e127) % _e129);
    let _e131 = (*level_1);
    let _e132 = levelSize_u0028_();
    let _e135 = p_7[0u];
    let _e138 = s_2[0u];
    let _e140 = p_7[1u];
    let _e142 = s_2[1u];
    let _e144 = p_7[2u];
    return (((_e131 * _e132) + _e135) + (_e138 * (_e140 + (_e142 * _e144))));
}

fn nonzeroSign_u0028_vf2_u003b(v_9: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e102 = (*v_9);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e102 >= vec2<f32>(0f, 0f)));
}

fn octEncode_u0028_vf3_u003b(n_5: ptr<function, vec3<f32>>) -> vec2<f32> {
    var local_7: vec2<f32>;
    var param_71: vec2<f32>;

    let _e104 = (*n_5);
    let _e108 = (*n_5);
    (*n_5) = (_e108 / vec3(max(dot(abs(_e104), vec3<f32>(1f, 1f, 1f)), 0.0000000001f)));
    let _e112 = (*n_5)[2u];
    if (_e112 < 0f) {
        let _e114 = (*n_5);
        let _e119 = (*n_5);
        param_71 = _e119.xy;
        let _e121 = nonzeroSign_u0028_vf2_u003b((&param_71));
        local_7 = ((vec2(1f) - abs(_e114.yx)) * _e121);
    } else {
        let _e123 = (*n_5);
        local_7 = _e123.xy;
    }
    let _e125 = local_7;
    return _e125;
}

fn octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b(n_6: ptr<function, vec3<f32>>, size_1: ptr<function, u32>, ids: ptr<function, vec4<u32>>, weights: ptr<function, vec4<f32>>) {
    var p_8: vec2<f32>;
    var param_72: vec3<f32>;
    var lo_1: vec2<u32>;
    var f_1: vec2<f32>;
    var stride: u32;

    let _e110 = (*n_6);
    param_72 = _e110;
    let _e111 = octEncode_u0028_vf3_u003b((&param_72));
    let _e115 = (*size_1);
    p_8 = ((((_e111 * 0.5f) + vec2(0.5f)) * f32(_e115)) + vec2(0.5f));
    let _e120 = p_8;
    lo_1 = vec2<u32>(_e120);
    let _e122 = p_8;
    f_1 = fract(_e122);
    let _e124 = (*size_1);
    stride = (_e124 + 2u);
    let _e127 = lo_1[0u];
    let _e128 = stride;
    let _e130 = lo_1[1u];
    let _e133 = stride;
    let _e134 = stride;
    (*ids) = (vec4((_e127 + (_e128 * _e130))) + vec4<u32>(0u, 1u, _e133, (_e134 + 1u)));
    let _e140 = f_1[0u];
    let _e143 = f_1[1u];
    let _e147 = f_1[0u];
    let _e149 = f_1[1u];
    let _e153 = f_1[0u];
    let _e156 = f_1[1u];
    let _e159 = f_1[0u];
    let _e161 = f_1[1u];
    (*weights) = vec4<f32>(((1f - _e140) * (1f - _e143)), (_e147 * (1f - _e149)), ((1f - _e153) * _e156), (_e159 * _e161));
    return;
}

fn nanBits_u0028_vf4_u003b(v_10: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e102 = (*v_10);
    return ((bitcast<vec4<u32>>(_e102) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_11: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e102 = (*v_11);
    return ((bitcast<vec4<u32>>(_e102) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_73: vec4<f32>;
    var param_74: vec4<f32>;
    var param_75: vec4<f32>;
    var phi_504_: bool;
    var phi_510_: bool;
    var phi_519_: bool;
    var phi_528_: bool;
    var phi_538_: bool;

    let _e105 = unnamed.stepLimit;
    let _e107 = all((_e105 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_504_ = _e107;
    if _e107 {
        let _e109 = unnamed.stepLimit;
        param_73 = _e109;
        let _e110 = infiniteBits_u0028_vf4_u003b((&param_73));
        phi_504_ = !(any(_e110));
    }
    let _e114 = phi_504_;
    phi_510_ = _e114;
    if _e114 {
        let _e117 = unnamed.originBias[3u];
        phi_510_ = (_e117 > 0f);
    }
    let _e120 = phi_510_;
    phi_519_ = _e120;
    if _e120 {
        let _e122 = unnamed.originBias;
        param_74 = _e122;
        let _e123 = nanBits_u0028_vf4_u003b((&param_74));
        phi_519_ = !(any(_e123));
    }
    let _e127 = phi_519_;
    phi_528_ = _e127;
    if _e127 {
        let _e129 = unnamed.originBias;
        param_75 = _e129;
        let _e130 = infiniteBits_u0028_vf4_u003b((&param_75));
        phi_528_ = !(any(_e130));
    }
    let _e134 = phi_528_;
    phi_538_ = _e134;
    if _e134 {
        let _e137 = unnamed.stepLimit[3u];
        let _e140 = unnamed.originBias[3u];
        phi_538_ = (_e137 > (_e140 * 0.004f));
    }
    let _e144 = phi_538_;
    return _e144;
}

fn levelStep_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_8: vec4<f32>;

    let _e103 = (*level_2);
    if (_e103 == 0u) {
        let _e106 = unnamed.stepLimit;
        local_8 = _e106;
    } else {
        let _e108 = unnamed.farStepLimit;
        local_8 = _e108;
    }
    let _e109 = local_8;
    return _e109;
}

fn levelOrigin_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec4<f32> {
    var local_9: vec4<f32>;

    let _e103 = (*level_3);
    if (_e103 == 0u) {
        let _e106 = unnamed.originBias;
        local_9 = _e106;
    } else {
        let _e108 = unnamed.farOriginBias;
        local_9 = _e108;
    }
    let _e109 = local_9;
    return _e109;
}

fn gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b(p_9: ptr<function, vec3<f32>>, n_7: ptr<function, vec3<f32>>, surfaceBias: ptr<function, vec3<f32>>, level_4: ptr<function, u32>, edge: ptr<function, f32>) -> vec4<f32> {
    var origin_1: vec4<f32>;
    var param_76: u32;
    var stepM: vec4<f32>;
    var param_77: u32;
    var indirect: vec3<f32>;
    var weightSum: f32;
    var param_78: vec3<f32>;
    var param_79: vec3<f32>;
    var param_80: vec3<f32>;
    var param_81: vec3<f32>;
    var size_2: vec3<u32>;
    var local_10: vec3<f32>;
    var tolerance: vec3<f32>;
    var boundary_1: vec3<f32>;
    var biased: vec3<f32>;
    var cell_1: vec3<f32>;
    var base: vec3<i32>;
    var f_2: vec3<f32>;
    var lightIds: vec4<u32>;
    var lightWeights: vec4<f32>;
    var param_82: vec3<f32>;
    var param_83: u32;
    var param_84: vec4<u32>;
    var param_85: vec4<f32>;
    var i_4: u32;
    var offset: vec3<i32>;
    var ijk: vec3<i32>;
    var probe: u32;
    var param_86: vec3<u32>;
    var param_87: u32;
    var start_3: u32;
    var data: vec4<f32>;
    var probeLocal: vec3<f32>;
    var delta_2: vec3<f32>;
    var distanceToProbe: f32;
    var dir: vec3<f32>;
    var visIds: vec4<u32>;
    var visWeights: vec4<f32>;
    var param_88: vec3<f32>;
    var param_89: u32;
    var param_90: vec4<u32>;
    var param_91: vec4<f32>;
    var moments: vec2<f32>;
    var bounce: vec3<f32>;
    var j_2: u32;
    var variance: f32;
    var beyond: f32;
    var visibility_1: f32;
    var local_11: f32;
    var trilinear: vec3<f32>;
    var toProbe: vec3<f32>;
    var wrap: f32;
    var w_1: f32;
    var mean: vec3<f32>;
    var phi_562_: bool;
    var phi_570_: bool;
    var phi_578_: bool;
    var phi_614_: bool;
    var phi_634_: bool;

    let _e160 = (*level_4);
    param_76 = _e160;
    let _e161 = levelOrigin_u0028_u1_u003b((&param_76));
    origin_1 = _e161;
    let _e162 = (*level_4);
    param_77 = _e162;
    let _e163 = levelStep_u0028_u1_u003b((&param_77));
    stepM = _e163;
    (*edge) = 0f;
    indirect = vec3<f32>(0f, 0f, 0f);
    weightSum = 0f;
    let _e164 = (*p_9);
    param_78 = _e164;
    let _e165 = nanBits_u0028_vf3_u003b((&param_78));
    let _e166 = any(_e165);
    phi_562_ = _e166;
    if !(_e166) {
        let _e168 = (*p_9);
        param_79 = _e168;
        let _e169 = infiniteBits_u0028_vf3_u003b((&param_79));
        phi_562_ = any(_e169);
    }
    let _e172 = phi_562_;
    phi_570_ = _e172;
    if !(_e172) {
        let _e174 = (*n_7);
        param_80 = _e174;
        let _e175 = nanBits_u0028_vf3_u003b((&param_80));
        phi_570_ = any(_e175);
    }
    let _e178 = phi_570_;
    phi_578_ = _e178;
    if !(_e178) {
        let _e180 = (*n_7);
        param_81 = _e180;
        let _e181 = infiniteBits_u0028_vf3_u003b((&param_81));
        phi_578_ = any(_e181);
    }
    let _e184 = phi_578_;
    if _e184 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e185 = gridSize_u0028_();
    size_2 = _e185;
    let _e186 = (*p_9);
    let _e187 = origin_1;
    local_10 = (_e186 - _e187.xyz);
    let _e190 = stepM;
    let _e193 = origin_1;
    tolerance = max((_e190.xyz * 0.00001f), (abs(_e193.xyz) * 0.00000024f));
    let _e198 = validGrid_u0028_();
    let _e199 = !(_e198);
    phi_614_ = _e199;
    if !(_e199) {
        let _e201 = local_10;
        let _e203 = origin_1[3u];
        let _e206 = tolerance;
        phi_614_ = any((_e201 < (vec3(-(_e203)) - _e206)));
    }
    let _e211 = phi_614_;
    phi_634_ = _e211;
    if !(_e211) {
        let _e213 = local_10;
        let _e214 = stepM;
        let _e216 = size_2;
        let _e222 = origin_1[3u];
        let _e225 = tolerance;
        phi_634_ = any((_e213 > (((_e214.xyz * vec3<f32>((_e216 - vec3(1u)))) + vec3(_e222)) + _e225)));
    }
    let _e230 = phi_634_;
    if _e230 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e231 = local_10;
    let _e233 = origin_1[3u];
    let _e236 = stepM;
    let _e238 = size_2;
    let _e244 = origin_1[3u];
    let _e247 = local_10;
    let _e250 = stepM;
    boundary_1 = (min((_e231 + vec3(_e233)), (((_e236.xyz * vec3<f32>((_e238 - vec3(1u)))) + vec3(_e244)) - _e247)) / _e250.xyz);
    let _e254 = boundary_1[0u];
    let _e256 = boundary_1[1u];
    let _e258 = boundary_1[2u];
    (*edge) = clamp(min(_e254, min(_e256, _e258)), 0f, 1f);
    let _e262 = local_10;
    let _e263 = (*surfaceBias);
    let _e265 = origin_1[3u];
    biased = (_e262 + (_e263 * _e265));
    let _e268 = biased;
    let _e269 = stepM;
    let _e272 = size_2;
    cell_1 = clamp((_e268 / _e269.xyz), vec3<f32>(0f, 0f, 0f), vec3<f32>((_e272 - vec3(1u))));
    let _e277 = cell_1;
    let _e279 = size_2;
    base = min(vec3<i32>(_e277), bitcast<vec3<i32>>((_e279 - vec3(2u))));
    let _e284 = cell_1;
    let _e285 = base;
    f_2 = (_e284 - vec3<f32>(_e285));
    let _e288 = (*n_7);
    param_82 = _e288;
    param_83 = 6u;
    octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_82), (&param_83), (&param_84), (&param_85));
    let _e289 = param_84;
    lightIds = _e289;
    let _e290 = param_85;
    lightWeights = _e290;
    i_4 = 0u;
    loop {
        let _e291 = i_4;
        if (_e291 < 8u) {
            let _e293 = i_4;
            let _e296 = i_4;
            let _e301 = i_4;
            offset = vec3<i32>(bitcast<i32>((_e293 & 1u)), bitcast<i32>(((_e296 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e301 >> bitcast<u32>(2u))));
            let _e306 = base;
            let _e307 = offset;
            ijk = (_e306 + _e307);
            let _e309 = ijk;
            param_86 = bitcast<vec3<u32>>(_e309);
            let _e311 = (*level_4);
            param_87 = _e311;
            let _e312 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_86), (&param_87));
            probe = min(_e312, ((bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u) - 1u));
            let _e320 = probe;
            start_3 = (_e320 * 321u);
            let _e322 = start_3;
            let _e326 = unnamed_1.atlas[(_e322 + 320u)];
            data = _e326;
            let _e328 = data[3u];
            if (_e328 <= 0f) {
                continue;
            }
            let _e330 = ijk;
            let _e332 = stepM;
            let _e335 = data;
            probeLocal = ((vec3<f32>(_e330) * _e332.xyz) + _e335.xyz);
            let _e338 = biased;
            let _e339 = probeLocal;
            delta_2 = (_e338 - _e339);
            let _e341 = delta_2;
            distanceToProbe = length(_e341);
            let _e343 = delta_2;
            let _e344 = distanceToProbe;
            dir = (_e343 / vec3(max(_e344, 0.0000001f)));
            let _e348 = dir;
            param_88 = _e348;
            param_89 = 14u;
            octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_88), (&param_89), (&param_90), (&param_91));
            let _e349 = param_90;
            visIds = _e349;
            let _e350 = param_91;
            visWeights = _e350;
            moments = vec2<f32>(0f, 0f);
            bounce = vec3<f32>(0f, 0f, 0f);
            j_2 = 0u;
            loop {
                let _e351 = j_2;
                if (_e351 < 4u) {
                    let _e353 = j_2;
                    let _e355 = visWeights[_e353];
                    let _e356 = start_3;
                    let _e358 = j_2;
                    let _e360 = visIds[_e358];
                    let _e364 = unnamed_1.atlas[((_e356 + 64u) + _e360)];
                    let _e368 = moments;
                    moments = (_e368 + ((_e364.xy * 2f) * _e355));
                    let _e370 = j_2;
                    let _e372 = lightWeights[_e370];
                    let _e373 = start_3;
                    let _e374 = j_2;
                    let _e376 = lightIds[_e374];
                    let _e380 = unnamed_1.atlas[(_e373 + _e376)];
                    let _e383 = bounce;
                    bounce = (_e383 + (_e380.xyz * _e372));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e385 = j_2;
                    j_2 = (_e385 + bitcast<u32>(1i));
                }
            }
            let _e389 = moments[1u];
            let _e391 = moments[0u];
            let _e393 = moments[0u];
            variance = abs((_e389 - (_e391 * _e393)));
            let _e397 = distanceToProbe;
            let _e399 = moments[0u];
            beyond = max(0f, (_e397 - _e399));
            let _e402 = beyond;
            if (_e402 == 0f) {
                local_11 = 1f;
            } else {
                let _e404 = variance;
                let _e405 = variance;
                let _e406 = beyond;
                let _e407 = beyond;
                local_11 = pow((_e404 / (_e405 + (_e406 * _e407))), 3f);
            }
            let _e412 = local_11;
            visibility_1 = _e412;
            let _e413 = f_2;
            let _e416 = f_2;
            let _e417 = offset;
            trilinear = max(vec3<f32>(0.001f, 0.001f, 0.001f), mix((vec3(1f) - _e413), _e416, vec3<f32>(_e417)));
            let _e421 = probeLocal;
            let _e422 = local_10;
            toProbe = (_e421 - _e422);
            let _e424 = toProbe;
            let _e425 = toProbe;
            let _e430 = (*n_7);
            wrap = (0.5f + (0.5f * dot((_e424 / vec3(max(length(_e425), 0.00000001f))), _e430)));
            let _e434 = wrap;
            let _e435 = wrap;
            let _e438 = visibility_1;
            w_1 = max(0.000001f, (((_e434 * _e435) + 0.2f) * max(0.05f, _e438)));
            let _e442 = w_1;
            if (_e442 < 0.2f) {
                let _e444 = w_1;
                let _e445 = w_1;
                let _e448 = w_1;
                w_1 = (_e448 * ((_e444 * _e445) * 25f));
            }
            let _e451 = trilinear[0u];
            let _e453 = trilinear[1u];
            let _e456 = trilinear[2u];
            let _e458 = w_1;
            w_1 = (_e458 * ((_e451 * _e453) * _e456));
            let _e460 = w_1;
            let _e461 = bounce;
            let _e465 = indirect;
            indirect = (_e465 + (pow(max(_e461, vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.5f, 2.5f, 2.5f)) * _e460));
            let _e467 = w_1;
            let _e468 = weightSum;
            weightSum = (_e468 + _e467);
            continue;
        } else {
            break;
        }
        continuing {
            let _e470 = i_4;
            i_4 = (_e470 + bitcast<u32>(1i));
        }
    }
    let _e473 = weightSum;
    if (_e473 <= 0f) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e475 = indirect;
    let _e476 = weightSum;
    mean = (_e475 / vec3(_e476));
    let _e479 = mean;
    let _e481 = mean;
    let _e482 = ((_e479 * 2f) * _e481);
    return vec4<f32>(_e482.x, _e482.y, _e482.z, 1f);
}

fn irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b(p_10: ptr<function, vec3<f32>>, n_8: ptr<function, vec3<f32>>, surfaceBias_1: ptr<function, vec3<f32>>) -> vec3<f32> {
    var nearLight: vec4<f32>;
    var edge_1: f32;
    var param_92: vec3<f32>;
    var param_93: vec3<f32>;
    var param_94: vec3<f32>;
    var param_95: u32;
    var param_96: f32;
    var farLight: vec4<f32>;
    var unused: f32;
    var param_97: vec3<f32>;
    var param_98: vec3<f32>;
    var param_99: vec3<f32>;
    var param_100: u32;
    var param_101: f32;
    var local_12: vec3<f32>;
    var phi_1001_: bool;

    let _e119 = (*p_10);
    param_92 = _e119;
    let _e120 = (*n_8);
    param_93 = _e120;
    let _e121 = (*surfaceBias_1);
    param_94 = _e121;
    param_95 = 0u;
    let _e122 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_92), (&param_93), (&param_94), (&param_95), (&param_96));
    let _e123 = param_96;
    edge_1 = _e123;
    nearLight = _e122;
    let _e126 = unnamed.frame[3u];
    let _e127 = (_e126 != 2u);
    phi_1001_ = _e127;
    if !(_e127) {
        let _e130 = nearLight[3u];
        let _e132 = edge_1;
        phi_1001_ = ((_e130 > 0f) && (_e132 >= 1f));
    }
    let _e136 = phi_1001_;
    if _e136 {
        let _e137 = nearLight;
        return _e137.xyz;
    }
    let _e139 = (*p_10);
    param_97 = _e139;
    let _e140 = (*n_8);
    param_98 = _e140;
    let _e141 = (*surfaceBias_1);
    param_99 = _e141;
    param_100 = 1u;
    let _e142 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_97), (&param_98), (&param_99), (&param_100), (&param_101));
    let _e143 = param_101;
    unused = _e143;
    farLight = _e142;
    let _e145 = farLight[3u];
    if (_e145 > 0f) {
        let _e147 = farLight;
        let _e149 = nearLight;
        let _e152 = nearLight[3u];
        let _e153 = edge_1;
        local_12 = mix(_e147.xyz, _e149.xyz, vec3((_e152 * _e153)));
    } else {
        let _e157 = nearLight;
        local_12 = _e157.xyz;
    }
    let _e159 = local_12;
    return _e159;
}

fn main_1() {
    var i_5: u32;
    var p_11: vec3<f32>;
    var n_9: vec3<f32>;
    var indirect_1: vec3<f32>;
    var direct: vec3<f32>;
    var param_102: vec3<f32>;
    var param_103: vec3<f32>;
    var param_104: vec3<f32>;
    var param_105: vec3<f32>;
    var param_106: vec3<f32>;
    var param_107: vec3<f32>;
    var param_108: vec3<f32>;
    var param_109: vec3<f32>;
    var param_110: vec4<f32>;
    var param_111: f32;
    var j_3: u32;
    var param_112: Panel;
    var param_113: vec3<f32>;
    var param_114: u32;
    var param_115: vec3<f32>;
    var param_116: vec3<f32>;
    var param_117: vec3<f32>;
    var param_118: vec4<f32>;
    var param_119: f32;
    var phi_2980_: bool;
    var phi_2988_: bool;
    var phi_2997_: bool;

    sdfUnknown = false;
    let _e126 = gl_GlobalInvocationID_1[0u];
    i_5 = _e126;
    let _e127 = i_5;
    let _e131 = unnamed_3.points[(2u * _e127)];
    p_11 = _e131.xyz;
    let _e133 = i_5;
    let _e138 = unnamed_3.points[((2u * _e133) + 1u)];
    n_9 = _e138.xyz;
    indirect_1 = vec3<f32>(0f, 0f, 0f);
    direct = vec3<f32>(0f, 0f, 0f);
    let _e140 = validGrid_u0028_();
    phi_2980_ = _e140;
    if _e140 {
        let _e141 = p_11;
        param_102 = _e141;
        let _e142 = infiniteBits_u0028_vf3_u003b((&param_102));
        phi_2980_ = !(any(_e142));
    }
    let _e146 = phi_2980_;
    phi_2988_ = _e146;
    if _e146 {
        let _e147 = p_11;
        param_103 = _e147;
        let _e148 = nanBits_u0028_vf3_u003b((&param_103));
        phi_2988_ = !(any(_e148));
    }
    let _e152 = phi_2988_;
    phi_2997_ = _e152;
    if _e152 {
        let _e153 = n_9;
        let _e154 = n_9;
        phi_2997_ = (abs((dot(_e153, _e154) - 1f)) < 0.001f);
    }
    let _e160 = phi_2997_;
    if _e160 {
        let _e161 = p_11;
        param_104 = _e161;
        let _e162 = n_9;
        param_105 = _e162;
        let _e163 = n_9;
        param_106 = _e163;
        let _e164 = irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_104), (&param_105), (&param_106));
        indirect_1 = _e164;
        let _e165 = hitAmbient_u0028_();
        let _e166 = p_11;
        param_107 = _e166;
        let _e167 = n_9;
        param_108 = _e167;
        let _e168 = n_9;
        param_109 = _e168;
        param_110 = vec4<f32>(1f, 1f, 1f, 1f);
        param_111 = 0f;
        let _e169 = analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_107), (&param_108), (&param_109), (&param_110), (&param_111));
        direct = (_e165 + _e169);
        j_3 = 0u;
        loop {
            let _e171 = j_3;
            let _e172 = panelCount_u0028_();
            if (_e171 < _e172) {
                let _e174 = j_3;
                let _e178 = unnamed.panels[_e174].radiance;
                if any((_e178.xyz > vec3<f32>(0f, 0f, 0f))) {
                    let _e182 = j_3;
                    let _e186 = unnamed.panels[_e182].radiance;
                    let _e188 = j_3;
                    let _e191 = unnamed.panels[_e188];
                    param_112.center = _e191.center;
                    param_112.u = _e191.u;
                    param_112.v = _e191.v;
                    param_112.radiance = _e191.radiance;
                    let _e200 = p_11;
                    param_113 = _e200;
                    let _e201 = rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b((&param_112), (&param_113));
                    let _e203 = j_3;
                    param_114 = _e203;
                    let _e204 = p_11;
                    param_115 = _e204;
                    let _e205 = n_9;
                    param_116 = _e205;
                    let _e206 = n_9;
                    param_117 = _e206;
                    param_118 = vec4<f32>(1f, 1f, 1f, 1f);
                    param_119 = 0f;
                    let _e207 = integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_114), (&param_115), (&param_116), (&param_117), (&param_118), (&param_119));
                    let _e209 = direct;
                    direct = (_e209 + ((_e186.xyz * _e201) * _e207));
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e211 = j_3;
                j_3 = (_e211 + bitcast<u32>(1i));
            }
        }
    }
    let _e214 = i_5;
    let _e216 = indirect_1;
    unnamed_4.values[(2u * _e214)] = vec4<f32>(_e216.x, _e216.y, _e216.z, 0f);
    let _e223 = i_5;
    let _e226 = direct;
    unnamed_4.values[((2u * _e223) + 1u)] = vec4<f32>(_e226.x, _e226.y, _e226.z, 0f);
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
