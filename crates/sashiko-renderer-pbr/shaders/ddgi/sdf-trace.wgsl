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

struct Ray {
    directionDistance: vec4<f32>,
    indirect: vec4<f32>,
}

struct Result {
    rays: array<Ray>,
}

var<private> sdfUnknown: bool;
@group(0) @binding(1)
var<uniform> unnamed: Frame;
@group(0) @binding(2)
var<storage> unnamed_1: History;
@group(0) @binding(0)
var<storage> unnamed_2: World;
var<private> sdfNormal: mat3x3<f32>;
var<private> gl_WorkGroupID_1: vec3<u32>;
@group(0) @binding(3)
var<storage, read_write> unnamed_3: Result;
var<private> gl_LocalInvocationID_1: vec3<u32>;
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

    let _e132 = (*roughnessTag);
    if (_e132 < 1f) {
        let _e134 = (*material);
        return _e134.xyz;
    }
    let _e136 = (*roughnessTag);
    roughness = clamp((_e136 - 1f), 0f, 1f);
    let _e140 = (*material)[3u];
    metal = clamp(_e140, 0f, 1f);
    let _e142 = (*n);
    let _e143 = (*l);
    nl = max(dot(_e142, _e143), 0f);
    let _e146 = (*n);
    let _e147 = (*v);
    nv = max(dot(_e146, _e147), 0f);
    let _e150 = (*v);
    let _e151 = (*l);
    halfVector = (_e150 + _e151);
    let _e153 = halfVector;
    let _e154 = halfVector;
    let _e155 = halfVector;
    h = (_e153 * inverseSqrt(max(dot(_e154, _e155), 0.000000000001f)));
    let _e160 = (*n);
    let _e161 = h;
    nh = clamp(dot(_e160, _e161), 0f, 1f);
    let _e164 = (*v);
    let _e165 = h;
    vh = clamp(dot(_e164, _e165), 0f, 1f);
    let _e168 = (*material);
    let _e170 = metal;
    f0_ = mix(vec3<f32>(0.04f, 0.04f, 0.04f), _e168.xyz, vec3(_e170));
    let _e173 = f0_;
    let _e174 = f0_;
    let _e177 = vh;
    fresnel = (_e173 + ((vec3(1f) - _e174) * pow((1f - _e177), 5f)));
    let _e182 = roughness;
    let _e183 = roughness;
    alpha = max((_e182 * _e183), 0.41421357f);
    let _e186 = alpha;
    let _e187 = alpha;
    a2_ = (_e186 * _e187);
    let _e189 = a2_;
    let _e191 = nh;
    let _e193 = nh;
    denom = (1f + (((_e189 - 1f) * _e191) * _e193));
    let _e196 = nv;
    let _e197 = a2_;
    let _e198 = a2_;
    let _e200 = nl;
    let _e202 = nl;
    let _e207 = nl;
    let _e208 = a2_;
    let _e209 = a2_;
    let _e211 = nv;
    let _e213 = nv;
    visibility = (0.5f / max(((_e196 * sqrt((_e197 + (((1f - _e198) * _e200) * _e202)))) + (_e207 * sqrt((_e208 + (((1f - _e209) * _e211) * _e213))))), 0.000001f));
    let _e221 = fresnel;
    let _e224 = metal;
    let _e227 = (*material);
    let _e230 = fresnel;
    let _e231 = a2_;
    let _e232 = denom;
    let _e233 = denom;
    let _e237 = visibility;
    return ((((vec3(1f) - _e221) * (1f - _e224)) * _e227.xyz) + ((_e230 * (_e231 / (_e232 * _e233))) * _e237));
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v_1: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e118 = (*turn)[0u];
    if _e118 {
        let _e119 = (*v_1);
        local = _e119.yzx;
    } else {
        let _e122 = (*turn)[1u];
        if _e122 {
            let _e123 = (*v_1);
            local_1 = _e123.zxy;
        } else {
            let _e125 = (*v_1);
            local_1 = _e125;
        }
        let _e126 = local_1;
        local = _e126;
    }
    let _e127 = local;
    return _e127;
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
    var phi_1286_: bool;
    var phi_1287_: bool;

    let _e131 = (*a);
    let _e132 = (*p);
    param = (_e131 - _e132);
    let _e134 = (*turn_1);
    param_1 = _e134;
    let _e135 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e135;
    let _e136 = (*b);
    let _e137 = (*p);
    param_2 = (_e136 - _e137);
    let _e139 = (*turn_1);
    param_3 = _e139;
    let _e140 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e140;
    let _e141 = (*c);
    let _e142 = (*p);
    param_4 = (_e141 - _e142);
    let _e144 = (*turn_1);
    param_5 = _e144;
    let _e145 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c) = _e145;
    let _e146 = (*a);
    let _e148 = (*s);
    let _e150 = (*a)[2u];
    u = (_e146.xy - (_e148 * _e150));
    let _e153 = (*b);
    let _e155 = (*s);
    let _e157 = (*b)[2u];
    v_2 = (_e153.xy - (_e155 * _e157));
    let _e160 = (*c);
    let _e162 = (*s);
    let _e164 = (*c)[2u];
    w = (_e160.xy - (_e162 * _e164));
    let _e168 = v_2[0u];
    let _e170 = w[1u];
    let _e173 = v_2[1u];
    let _e175 = w[0u];
    let _e179 = w[0u];
    let _e181 = u[1u];
    let _e184 = w[1u];
    let _e186 = u[0u];
    let _e190 = u[0u];
    let _e192 = v_2[1u];
    let _e195 = u[1u];
    let _e197 = v_2[0u];
    bary = vec3<f32>(((_e168 * _e170) - (_e173 * _e175)), ((_e179 * _e181) - (_e184 * _e186)), ((_e190 * _e192) - (_e195 * _e197)));
    let _e202 = bary[0u];
    let _e204 = bary[1u];
    let _e207 = bary[2u];
    det = ((_e202 + _e204) + _e207);
    let _e209 = det;
    let _e210 = (_e209 == 0f);
    phi_1287_ = _e210;
    if !(_e210) {
        let _e212 = bary;
        let _e214 = any((_e212 < vec3<f32>(0f, 0f, 0f)));
        phi_1286_ = _e214;
        if _e214 {
            let _e215 = bary;
            phi_1286_ = any((_e215 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e219 = phi_1286_;
        phi_1287_ = _e219;
    }
    let _e221 = phi_1287_;
    if _e221 {
        return -1f;
    }
    let _e222 = bary;
    let _e224 = (*a)[2u];
    let _e226 = (*b)[2u];
    let _e228 = (*c)[2u];
    let _e231 = det;
    let _e232 = (*dz);
    return (dot(_e222, vec3<f32>(_e224, _e226, _e228)) / (_e231 * _e232));
}

fn infiniteBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e114 = (*v_3);
    return ((bitcast<vec3<u32>>(_e114) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_4: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e114 = (*v_4);
    return ((bitcast<vec3<u32>>(_e114) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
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
    var phi_1339_: bool;
    var phi_1348_: bool;
    var phi_1357_: bool;
    var phi_1365_: bool;
    var phi_1469_: bool;
    var phi_1477_: bool;
    var phi_1486_: bool;
    var phi_1525_: bool;
    var phi_1533_: bool;
    var phi_1541_: bool;
    var phi_1549_: bool;
    var phi_1558_: bool;
    var phi_1568_: bool;
    var phi_1580_: bool;
    var phi_1660_: bool;
    var phi_1673_: bool;
    var phi_1901_: bool;
    var phi_1979_: bool;
    var phi_2058_: bool;
    var phi_2105_: bool;

    let _e194 = (*limit);
    (*best) = _e194;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.scene))));
    let _e199 = size;
    if (_e199 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e201 = size;
    let _e205 = unnamed_2.scene[(_e201 - 1u)];
    footer = bitcast<vec4<u32>>(_e205);
    let _e208 = footer[0u];
    let _e209 = (_e208 == 0u);
    phi_1339_ = _e209;
    if !(_e209) {
        let _e212 = footer[0u];
        phi_1339_ = (_e212 > 64u);
    }
    let _e215 = phi_1339_;
    phi_1348_ = _e215;
    if !(_e215) {
        let _e217 = size;
        let _e219 = footer[0u];
        phi_1348_ = (_e217 <= (4u * _e219));
    }
    let _e223 = phi_1348_;
    phi_1357_ = _e223;
    if !(_e223) {
        let _e226 = footer[1u];
        let _e227 = size;
        phi_1357_ = (_e226 > (_e227 / 2u));
    }
    let _e231 = phi_1357_;
    phi_1365_ = _e231;
    if !(_e231) {
        let _e234 = footer[2u];
        phi_1365_ = (_e234 != 826688595u);
    }
    let _e237 = phi_1365_;
    if _e237 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e238 = size;
    let _e241 = footer[0u];
    table = ((_e238 - 1u) - (4u * _e241));
    instance = 0u;
    loop {
        let _e244 = instance;
        let _e246 = footer[0u];
        if (_e244 < _e246) {
            let _e248 = table;
            let _e249 = instance;
            row = (_e248 + (4u * _e249));
            let _e252 = row;
            let _e255 = unnamed_2.scene[_e252];
            h_1 = bitcast<vec4<u32>>(_e255);
            let _e257 = row;
            let _e261 = unnamed_2.scene[(_e257 + 1u)];
            r0_ = _e261;
            let _e262 = row;
            let _e266 = unnamed_2.scene[(_e262 + 2u)];
            r1_ = _e266;
            let _e267 = row;
            let _e271 = unnamed_2.scene[(_e267 + 3u)];
            r2_ = _e271;
            let _e272 = r0_;
            if all((_e272.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e276 = r0_;
            let _e277 = _e276.xyz;
            let _e278 = r1_;
            let _e279 = _e278.xyz;
            let _e280 = r2_;
            let _e281 = _e280.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e277.x, _e277.y, _e277.z), vec3<f32>(_e279.x, _e279.y, _e279.z), vec3<f32>(_e281.x, _e281.y, _e281.z));
            let _e295 = (*origin);
            let _e296 = axes;
            let _e299 = r0_[3u];
            let _e301 = r1_[3u];
            let _e303 = r2_[3u];
            p_1 = ((_e295 * _e296) + vec3<f32>(_e299, _e301, _e303));
            let _e306 = (*direction);
            let _e307 = axes;
            d = (_e306 * _e307);
            let _e310 = h_1[0u];
            let _e311 = size;
            let _e313 = (_e310 >= (_e311 - 3u));
            phi_1469_ = _e313;
            if !(_e313) {
                let _e316 = h_1[2u];
                let _e317 = size;
                phi_1469_ = (_e316 >= _e317);
            }
            let _e320 = phi_1469_;
            phi_1477_ = _e320;
            if !(_e320) {
                let _e323 = h_1[3u];
                let _e324 = size;
                phi_1477_ = (_e323 >= _e324);
            }
            let _e327 = phi_1477_;
            phi_1486_ = _e327;
            if !(_e327) {
                let _e330 = h_1[1u];
                let _e332 = footer[1u];
                phi_1486_ = (_e330 >= _e332);
            }
            let _e335 = phi_1486_;
            if _e335 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e337 = h_1[0u];
            let _e341 = unnamed_2.scene[(_e337 + 1u)];
            grid = _e341;
            let _e343 = h_1[0u];
            let _e347 = unnamed_2.scene[(_e343 + 2u)];
            dims = bitcast<vec4<u32>>(_e347);
            let _e350 = grid[3u];
            width = _e350;
            let _e351 = p_1;
            let _e352 = grid;
            let _e355 = width;
            start = ((_e351 - _e352.xyz) / vec3(_e355));
            let _e358 = width;
            let _e360 = !((_e358 > 0f));
            phi_1525_ = _e360;
            if !(_e360) {
                let _e362 = start;
                param_6 = _e362;
                let _e363 = nanBits_u0028_vf3_u003b((&param_6));
                phi_1525_ = any(_e363);
            }
            let _e366 = phi_1525_;
            phi_1533_ = _e366;
            if !(_e366) {
                let _e368 = start;
                param_7 = _e368;
                let _e369 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_1533_ = any(_e369);
            }
            let _e372 = phi_1533_;
            phi_1541_ = _e372;
            if !(_e372) {
                let _e374 = d;
                param_8 = _e374;
                let _e375 = nanBits_u0028_vf3_u003b((&param_8));
                phi_1541_ = any(_e375);
            }
            let _e378 = phi_1541_;
            phi_1549_ = _e378;
            if !(_e378) {
                let _e380 = d;
                param_9 = _e380;
                let _e381 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_1549_ = any(_e381);
            }
            let _e384 = phi_1549_;
            phi_1558_ = _e384;
            if !(_e384) {
                let _e386 = dims;
                phi_1558_ = any((_e386.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e391 = phi_1558_;
            phi_1568_ = _e391;
            if !(_e391) {
                let _e393 = dims;
                phi_1568_ = any((_e393.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e398 = phi_1568_;
            phi_1580_ = _e398;
            if !(_e398) {
                let _e401 = dims[3u];
                let _e403 = footer[1u];
                let _e405 = h_1[1u];
                phi_1580_ = (_e401 > (_e403 - _e405));
            }
            let _e409 = phi_1580_;
            if _e409 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e410 = width;
            let _e412 = d;
            let _e413 = d;
            inv = (vec3(_e410) / select(_e412, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e413 == vec3<f32>(0f, 0f, 0f))));
            let _e417 = start;
            let _e419 = inv;
            nearT = (-(_e417) * _e419);
            let _e421 = dims;
            let _e424 = start;
            let _e426 = inv;
            farT = ((vec3<f32>(_e421.xyz) - _e424) * _e426);
            let _e428 = nearT;
            let _e429 = farT;
            first = min(_e428, _e429);
            let _e431 = nearT;
            let _e432 = farT;
            last = max(_e431, _e432);
            let _e434 = (*epsilon);
            let _e436 = first[0u];
            let _e438 = first[1u];
            let _e440 = first[2u];
            t = max(_e434, max(_e436, max(_e438, _e440)));
            let _e444 = (*best);
            let _e446 = last[0u];
            let _e448 = last[1u];
            let _e450 = last[2u];
            stop = min(_e444, min(_e446, min(_e448, _e450)));
            let _e454 = t;
            let _e455 = stop;
            if (_e454 >= _e455) {
                continue;
            }
            let _e457 = d;
            ad = abs(_e457);
            let _e460 = ad[0u];
            let _e462 = ad[1u];
            let _e463 = (_e460 > _e462);
            phi_1660_ = _e463;
            if _e463 {
                let _e465 = ad[0u];
                let _e467 = ad[2u];
                phi_1660_ = (_e465 > _e467);
            }
            let _e470 = phi_1660_;
            let _e472 = ad[1u];
            let _e474 = ad[0u];
            let _e475 = (_e472 >= _e474);
            phi_1673_ = _e475;
            if _e475 {
                let _e477 = ad[1u];
                let _e479 = ad[2u];
                phi_1673_ = (_e477 > _e479);
            }
            let _e482 = phi_1673_;
            turn_2 = vec2<bool>(_e470, _e482);
            let _e484 = d;
            param_10 = _e484;
            let _e485 = turn_2;
            param_11 = _e485;
            let _e486 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e486;
            let _e487 = aligned;
            let _e490 = aligned[2u];
            shear = (_e487.xy / vec2(_e490));
            let _e493 = d;
            let _e494 = d;
            norm2_ = dot(_e493, _e494);
            let _e497 = dims[0u];
            let _e500 = dims[1u];
            let _e503 = dims[2u];
            budget = (4u * (((4u + _e497) + _e500) + _e503));
            loop {
                let _e506 = t;
                let _e507 = stop;
                if (_e506 < _e507) {
                    let _e509 = budget;
                    budget = (_e509 - bitcast<u32>(1i));
                    if (_e509 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e513 = start;
                    let _e514 = d;
                    let _e515 = t;
                    let _e516 = width;
                    let _e520 = dims;
                    q = clamp((_e513 + (_e514 * (_e515 / _e516))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e520.xyz));
                    let _e524 = q;
                    param_12 = _e524;
                    let _e525 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e525) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e527 = q;
                    let _e528 = d;
                    lookup = (_e527 + (sign(_e528) * 0.0005f));
                    let _e532 = lookup;
                    let _e535 = dims;
                    cell = min(vec3<u32>(max(_e532, vec3<f32>(0f, 0f, 0f))), (_e535.xyz - vec3(1u)));
                    let _e541 = cell[0u];
                    let _e543 = dims[0u];
                    let _e545 = cell[1u];
                    let _e547 = dims[1u];
                    let _e549 = cell[2u];
                    index = (_e541 + (_e543 * (_e545 + (_e547 * _e549))));
                    let _e555 = h_1[0u];
                    let _e557 = index;
                    slot = ((_e555 + 3u) + (_e557 / 2u));
                    let _e560 = slot;
                    let _e561 = size;
                    if (_e560 >= (_e561 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e564 = slot;
                    let _e567 = unnamed_2.scene[_e564];
                    pair = _e567;
                    let _e568 = index;
                    if ((_e568 & 1u) == 0u) {
                        let _e571 = pair;
                        local_2 = _e571.xy;
                    } else {
                        let _e573 = pair;
                        local_2 = _e573.zw;
                    }
                    let _e575 = local_2;
                    info = _e575;
                    let _e576 = q;
                    let _e577 = cell;
                    f = (_e576 - vec3<f32>(_e577));
                    let _e580 = f;
                    let _e583 = width;
                    off = ((_e580 - vec3(0.5f)) * _e583);
                    let _e586 = info[0u];
                    let _e588 = width;
                    radius = max(0f, (abs(_e586) - (0.001f * _e588)));
                    let _e592 = d;
                    let _e593 = off;
                    along = dot(_e592, _e593);
                    let _e595 = radius;
                    let _e596 = radius;
                    let _e598 = off;
                    let _e599 = off;
                    inside = ((_e595 * _e596) - dot(_e598, _e599));
                    let _e602 = inside;
                    if (_e602 > 0f) {
                        let _e604 = inside;
                        let _e605 = norm2_;
                        let _e607 = along;
                        let _e608 = along;
                        let _e612 = along;
                        let _e614 = norm2_;
                        local_3 = ((sqrt(((_e604 * _e605) + (_e607 * _e608))) - _e612) * (0.999995f / _e614));
                    } else {
                        local_3 = 0f;
                    }
                    let _e617 = local_3;
                    safe = _e617;
                    let _e618 = safe;
                    let _e619 = width;
                    if (_e618 > _e619) {
                        let _e621 = safe;
                        let _e622 = t;
                        t = (_e622 + _e621);
                        continue;
                    }
                    let _e625 = info[1u];
                    tagged = bitcast<u32>(_e625);
                    let _e627 = tagged;
                    begin = (_e627 & 2147483647u);
                    let _e629 = index;
                    if ((_e629 & 1u) == 0u) {
                        let _e633 = pair[3u];
                        local_4 = _e633;
                    } else {
                        let _e634 = slot;
                        let _e639 = unnamed_2.scene[(_e634 + 1u)][1u];
                        local_4 = _e639;
                    }
                    let _e640 = local_4;
                    end = (bitcast<u32>(_e640) & 2147483647u);
                    let _e643 = begin;
                    let _e644 = end;
                    let _e645 = (_e643 > _e644);
                    phi_1901_ = _e645;
                    if !(_e645) {
                        let _e647 = end;
                        let _e648 = size;
                        let _e650 = h_1[2u];
                        phi_1901_ = (_e647 > (4u * (_e648 - _e650)));
                    }
                    let _e655 = phi_1901_;
                    if _e655 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e656 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e656);
                    let _e658 = tagged;
                    let _e659 = begin;
                    if (_e658 != _e659) {
                        let _e661 = end;
                        let _e662 = begin;
                        if ((_e661 - _e662) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e665 = lookup;
                        let _e666 = cell;
                        child = min(vec3<u32>(max(((_e665 - vec3<f32>(_e666)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e673 = begin;
                        let _e675 = child[0u];
                        let _e678 = child[1u];
                        let _e682 = child[2u];
                        j = (((_e673 + _e675) + (4u * _e678)) + (16u * _e682));
                        let _e686 = h_1[2u];
                        let _e687 = j;
                        let _e690 = j;
                        let _e695 = unnamed_2.scene[(_e686 + (_e687 / 4u))][(_e690 % 4u)];
                        range = bitcast<u32>(_e695);
                        let _e697 = range;
                        lo = (_e697 & 65535u);
                        let _e699 = range;
                        hi = (_e699 >> bitcast<u32>(16u));
                        let _e702 = lo;
                        let _e704 = lo;
                        let _e705 = hi;
                        let _e707 = ((_e702 < 64u) || (_e704 > _e705));
                        phi_1979_ = _e707;
                        if !(_e707) {
                            let _e709 = hi;
                            let _e710 = end;
                            let _e711 = begin;
                            phi_1979_ = (_e709 > (_e710 - _e711));
                        }
                        let _e715 = phi_1979_;
                        if _e715 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e716 = begin;
                        let _e717 = hi;
                        end = (_e716 + _e717);
                        let _e719 = lo;
                        let _e720 = begin;
                        begin = (_e720 + _e719);
                        let _e722 = child;
                        let _e724 = boundary;
                        boundary = ((vec3<f32>(_e722) + _e724) * 0.25f);
                    }
                    let _e727 = boundary;
                    let _e728 = f;
                    let _e730 = inv;
                    let _e732 = d;
                    paths = select(((_e727 - _e728) * _e730), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e732 == vec3<f32>(0f, 0f, 0f)));
                    let _e735 = t;
                    let _e737 = paths[0u];
                    let _e739 = paths[1u];
                    let _e741 = paths[2u];
                    let _e746 = width;
                    exitT = ((_e735 + max(0f, min(_e737, min(_e739, _e741)))) + (_e746 * 0.00025f));
                    let _e749 = begin;
                    j_1 = _e749;
                    loop {
                        let _e750 = j_1;
                        let _e751 = end;
                        if (_e750 < _e751) {
                            let _e754 = h_1[2u];
                            let _e755 = j_1;
                            let _e758 = j_1;
                            let _e763 = unnamed_2.scene[(_e754 + (_e755 / 4u))][(_e758 % 4u)];
                            id = bitcast<u32>(_e763);
                            let _e765 = id;
                            let _e767 = dims[3u];
                            let _e768 = (_e765 >= _e767);
                            phi_2058_ = _e768;
                            if !(_e768) {
                                let _e770 = id;
                                let _e771 = size;
                                let _e773 = h_1[3u];
                                phi_2058_ = (_e770 >= ((_e771 - _e773) / 3u));
                            }
                            let _e778 = phi_2058_;
                            if _e778 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e780 = h_1[3u];
                            let _e781 = id;
                            a_1 = (_e780 + (3u * _e781));
                            let _e784 = a_1;
                            let _e785 = a_1;
                            let _e787 = a_1;
                            let _e789 = p_1;
                            param_13 = _e789;
                            let _e790 = turn_2;
                            param_14 = _e790;
                            let _e791 = shear;
                            param_15 = _e791;
                            let _e793 = aligned[2u];
                            param_16 = _e793;
                            let _e796 = unnamed_2.scene[_e784];
                            param_17 = _e796.xyz;
                            let _e800 = unnamed_2.scene[(_e785 + 1u)];
                            param_18 = _e800.xyz;
                            let _e804 = unnamed_2.scene[(_e787 + 2u)];
                            param_19 = _e804.xyz;
                            let _e806 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e806;
                            let _e807 = distance_;
                            let _e808 = (*epsilon);
                            let _e809 = (_e807 >= _e808);
                            phi_2105_ = _e809;
                            if _e809 {
                                let _e810 = distance_;
                                let _e811 = (*best);
                                phi_2105_ = (_e810 < _e811);
                            }
                            let _e814 = phi_2105_;
                            if _e814 {
                                let _e815 = (*anyHit);
                                if _e815 {
                                    let _e816 = j_1;
                                    end = _e816;
                                    let _e817 = t;
                                    stop = _e817;
                                    let _e819 = footer[0u];
                                    instance = _e819;
                                }
                                let _e820 = distance_;
                                (*best) = _e820;
                                let _e822 = h_1[1u];
                                let _e823 = id;
                                found = bitcast<i32>((_e822 + _e823));
                                let _e826 = axes;
                                sdfNormal = _e826;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e827 = j_1;
                            j_1 = (_e827 + bitcast<u32>(1i));
                        }
                    }
                    let _e830 = stop;
                    let _e831 = (*best);
                    stop = min(_e830, _e831);
                    let _e833 = exitT;
                    let _e834 = t;
                    let _e835 = safe;
                    t = max(_e833, (_e834 + _e835));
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
            let _e838 = instance;
            instance = (_e838 + bitcast<u32>(1i));
        }
    }
    let _e841 = found;
    return _e841;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_5: vec3<f32>;
    var normal: vec3<f32>;
    var denom_1: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_2213_: bool;

    let _e124 = (*light).u;
    u_1 = _e124.xyz;
    let _e127 = (*light).v;
    v_5 = _e127.xyz;
    let _e129 = u_1;
    let _e130 = v_5;
    normal = cross(_e129, _e130);
    let _e132 = normal;
    let _e133 = (*d_1);
    denom_1 = dot(_e132, _e133);
    let _e135 = denom_1;
    if (_e135 == 0f) {
        let _e137 = (*limit_1);
        return _e137;
    }
    let _e138 = normal;
    let _e140 = (*light).center;
    let _e142 = (*p_2);
    let _e145 = denom_1;
    t_1 = (dot(_e138, (_e140.xyz - _e142)) / _e145);
    let _e147 = t_1;
    let _e150 = unnamed.originBias[3u];
    let _e153 = t_1;
    let _e154 = (*limit_1);
    if !(((_e147 > (_e150 * 0.004f)) && (_e153 < _e154))) {
        let _e158 = (*limit_1);
        return _e158;
    }
    let _e159 = (*p_2);
    let _e161 = (*light).center;
    let _e164 = t_1;
    let _e165 = (*d_1);
    q_1 = ((_e159 - _e161.xyz) + (_e165 * _e164));
    let _e168 = q_1;
    let _e169 = u_1;
    let _e172 = u_1;
    let _e173 = u_1;
    let _e175 = (abs(dot(_e168, _e169)) <= dot(_e172, _e173));
    phi_2213_ = _e175;
    if _e175 {
        let _e176 = q_1;
        let _e177 = v_5;
        let _e180 = v_5;
        let _e181 = v_5;
        phi_2213_ = (abs(dot(_e176, _e177)) <= dot(_e180, _e181));
    }
    let _e185 = phi_2213_;
    let _e186 = t_1;
    let _e187 = (*limit_1);
    return select(_e187, _e186, _e185);
}

fn panelCount_u0028_() -> u32 {
    let _e115 = unnamed.counts[3u];
    return min(_e115, 8u);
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
    var phi_2230_: bool;
    var phi_2241_: bool;
    var phi_2282_: bool;

    let _e132 = (*start_1);
    param_20 = _e132;
    let _e133 = nanBits_u0028_vf3_u003b((&param_20));
    let _e134 = any(_e133);
    phi_2230_ = _e134;
    if !(_e134) {
        let _e136 = (*start_1);
        param_21 = _e136;
        let _e137 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_2230_ = any(_e137);
    }
    let _e140 = phi_2230_;
    phi_2241_ = _e140;
    if !(_e140) {
        let _e142 = (*eps);
        let _e144 = (*limit_2);
        let _e145 = (*eps);
        phi_2241_ = !(((_e142 > 0f) && (_e144 > _e145)));
    }
    let _e150 = phi_2241_;
    if _e150 {
        return false;
    }
    i = 0u;
    loop {
        let _e151 = i;
        let _e152 = panelCount_u0028_();
        if (_e151 < _e152) {
            let _e154 = i;
            let _e155 = (*source);
            let _e156 = (_e154 != _e155);
            phi_2282_ = _e156;
            if _e156 {
                let _e157 = i;
                let _e160 = unnamed.panels[_e157];
                param_22.center = _e160.center;
                param_22.u = _e160.u;
                param_22.v = _e160.v;
                param_22.radiance = _e160.radiance;
                let _e169 = (*start_1);
                param_23 = _e169;
                let _e170 = (*d_2);
                param_24 = _e170;
                let _e171 = (*limit_2);
                param_25 = _e171;
                let _e172 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_22), (&param_23), (&param_24), (&param_25));
                let _e173 = (*limit_2);
                phi_2282_ = (_e172 < _e173);
            }
            let _e176 = phi_2282_;
            if _e176 {
                return false;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e177 = i;
            i = (_e177 + bitcast<u32>(1i));
        }
    }
    let _e180 = (*start_1);
    param_26 = _e180;
    let _e181 = (*d_2);
    param_27 = _e181;
    let _e182 = (*limit_2);
    param_28 = _e182;
    let _e183 = (*eps);
    param_29 = _e183;
    param_30 = true;
    let _e184 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_26), (&param_27), (&param_28), (&param_29), (&param_30), (&param_31));
    let _e185 = param_31;
    t_2 = _e185;
    let _e187 = sdfUnknown;
    return ((_e184 < 0i) && !(_e187));
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e114 = (*x);
    return ((bitcast<u32>(_e114) & 2147483647u) == 2139095040u);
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
    var phi_2333_: bool;
    var phi_2341_: bool;

    let _e129 = unnamed.originBias[3u];
    eps_1 = (_e129 * 0.004f);
    let _e131 = (*p_3);
    let _e132 = (*n_1);
    let _e133 = eps_1;
    start_2 = (_e131 + (_e132 * (3f * _e133)));
    let _e137 = (*target_);
    let _e138 = start_2;
    delta = (_e137 - _e138);
    let _e140 = delta;
    r = length(_e140);
    let _e142 = eps_1;
    let _e143 = (_e142 > 0f);
    phi_2333_ = _e143;
    if _e143 {
        let _e144 = r;
        let _e145 = eps_1;
        phi_2333_ = (_e144 > (2f * _e145));
    }
    let _e149 = phi_2333_;
    let _e150 = !(_e149);
    phi_2341_ = _e150;
    if !(_e150) {
        let _e152 = r;
        param_32 = _e152;
        let _e153 = infiniteBits_u0028_f1_u003b((&param_32));
        phi_2341_ = _e153;
    }
    let _e155 = phi_2341_;
    if _e155 {
        return false;
    }
    let _e156 = delta;
    let _e157 = r;
    let _e160 = r;
    let _e161 = eps_1;
    let _e163 = (*source_1);
    param_33 = _e163;
    let _e164 = start_2;
    param_34 = _e164;
    param_35 = (_e156 / vec3(_e157));
    param_36 = (_e160 - _e161);
    let _e165 = eps_1;
    param_37 = _e165;
    let _e166 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_33), (&param_34), (&param_35), (&param_36), (&param_37));
    return _e166;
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
    let _e132 = (*center);
    let _e133 = (*u_2);
    let _e135 = (*vEdge);
    previous = ((_e132 - _e133) + _e135);
    let _e137 = previous;
    let _e138 = (*n_2);
    prevCos = dot(_e137, _e138);
    i_1 = 0i;
    loop {
        let _e140 = i_1;
        if (_e140 < 4i) {
            let _e142 = (*center);
            let _e143 = i_1;
            indexable = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e146 = indexable[_e143][0u];
            let _e147 = (*u_2);
            let _e150 = i_1;
            indexable_1 = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e153 = indexable_1[_e150][1u];
            let _e154 = (*vEdge);
            v_6 = ((_e142 + (_e147 * _e146)) + (_e154 * _e153));
            let _e157 = v_6;
            let _e158 = (*n_2);
            c_1 = dot(_e157, _e158);
            let _e160 = prevCos;
            let _e162 = c_1;
            if ((_e160 > 0f) != (_e162 > 0f)) {
                let _e165 = count;
                count = (_e165 + 1i);
                let _e167 = previous;
                let _e168 = v_6;
                let _e169 = prevCos;
                let _e170 = prevCos;
                let _e171 = c_1;
                clipped[_e165] = normalize(mix(_e167, _e168, vec3((_e169 / (_e170 - _e171)))));
            }
            let _e178 = c_1;
            if (_e178 > 0f) {
                let _e180 = count;
                count = (_e180 + 1i);
                let _e182 = v_6;
                clipped[_e180] = normalize(_e182);
            }
            let _e185 = v_6;
            previous = _e185;
            let _e186 = c_1;
            prevCos = _e186;
            continue;
        } else {
            break;
        }
        continuing {
            let _e187 = i_1;
            i_1 = (_e187 + 1i);
        }
    }
    let _e189 = count;
    if (_e189 < 3i) {
        return 0f;
    }
    let _e191 = count;
    let _e194 = clipped[(_e191 - 1i)];
    a_2 = _e194;
    sum = 0f;
    i_2 = 0i;
    loop {
        let _e195 = i_2;
        let _e196 = count;
        if (_e195 < _e196) {
            let _e198 = i_2;
            let _e200 = clipped[_e198];
            b_1 = _e200;
            let _e201 = a_2;
            let _e202 = b_1;
            axis = cross(_e201, _e202);
            let _e204 = axis;
            sine = length(_e204);
            let _e206 = sine;
            if (_e206 > 0f) {
                let _e208 = (*n_2);
                let _e209 = axis;
                let _e211 = sine;
                let _e212 = a_2;
                let _e213 = b_1;
                let _e217 = sine;
                let _e219 = sum;
                sum = (_e219 + ((dot(_e208, _e209) * atan2(_e211, dot(_e212, _e213))) / _e217));
            }
            let _e221 = b_1;
            a_2 = _e221;
            continue;
        } else {
            break;
        }
        continuing {
            let _e222 = i_2;
            i_2 = (_e222 + 1i);
        }
    }
    let _e224 = sum;
    return clamp((abs(_e224) / 6.2831855f), 0f, 1f);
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
    var phi_2736_: bool;

    let _e140 = (*source_2);
    let _e143 = unnamed.panels[_e140];
    light_1.center = _e143.center;
    light_1.u = _e143.u;
    light_1.v = _e143.v;
    light_1.radiance = _e143.radiance;
    let _e153 = light_1.u;
    u_3 = (_e153.xyz / vec3(4f));
    let _e158 = light_1.v;
    v_7 = (_e158.xyz / vec3(4f));
    let _e162 = u_3;
    let _e163 = v_7;
    let _e167 = light_1.center;
    let _e169 = (*p_4);
    let _e175 = unnamed.originBias[3u];
    if (abs(dot(normalize(cross(_e162, _e163)), (_e167.xyz - _e169))) < (_e175 * 0.00004f)) {
        return vec3<f32>(0f, 0f, 0f);
    }
    total = vec3<f32>(0f, 0f, 0f);
    y = 0i;
    loop {
        let _e178 = y;
        if (_e178 < 4i) {
            x_1 = 0i;
            loop {
                let _e180 = x_1;
                if (_e180 < 4i) {
                    let _e183 = light_1.center;
                    let _e185 = x_1;
                    let _e189 = u_3;
                    let _e192 = y;
                    let _e196 = v_7;
                    target_1 = ((_e183.xyz + (_e189 * f32(((2i * _e185) - 3i)))) + (_e196 * f32(((2i * _e192) - 3i))));
                    let _e199 = target_1;
                    let _e200 = (*p_4);
                    param_38 = (_e199 - _e200);
                    let _e202 = u_3;
                    param_39 = _e202;
                    let _e203 = v_7;
                    param_40 = _e203;
                    let _e204 = (*n_3);
                    param_41 = _e204;
                    let _e205 = tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_38), (&param_39), (&param_40), (&param_41));
                    weight = _e205;
                    let _e206 = weight;
                    let _e207 = (_e206 > 0f);
                    phi_2736_ = _e207;
                    if _e207 {
                        let _e208 = (*source_2);
                        param_42 = _e208;
                        let _e209 = (*p_4);
                        param_43 = _e209;
                        let _e210 = (*n_3);
                        param_44 = _e210;
                        let _e211 = target_1;
                        param_45 = _e211;
                        let _e212 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_42), (&param_43), (&param_44), (&param_45));
                        phi_2736_ = _e212;
                    }
                    let _e214 = phi_2736_;
                    if _e214 {
                        let _e215 = weight;
                        let _e216 = target_1;
                        let _e217 = (*p_4);
                        let _e220 = (*material_1);
                        param_46 = _e220;
                        let _e221 = (*roughnessTag_1);
                        param_47 = _e221;
                        let _e222 = (*n_3);
                        param_48 = _e222;
                        let _e223 = (*view);
                        param_49 = _e223;
                        param_50 = normalize((_e216 - _e217));
                        let _e224 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_46), (&param_47), (&param_48), (&param_49), (&param_50));
                        let _e226 = total;
                        total = (_e226 + (_e224 * _e215));
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e228 = x_1;
                    x_1 = (_e228 + 1i);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e230 = y;
            y = (_e230 + 1i);
        }
    }
    let _e232 = total;
    return _e232;
}

fn rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b(light_2: ptr<function, Panel>, p_5: ptr<function, vec3<f32>>) -> f32 {
    var u_4: vec3<f32>;
    var v_8: vec3<f32>;
    var q_2: vec3<f32>;
    var nearest: vec3<f32>;
    var radial: f32;
    var window: f32;

    let _e123 = (*light_2).center[3u];
    if (_e123 == 0f) {
        return 1f;
    }
    let _e126 = (*light_2).u;
    u_4 = _e126.xyz;
    let _e129 = (*light_2).v;
    v_8 = _e129.xyz;
    let _e131 = (*p_5);
    let _e133 = (*light_2).center;
    q_2 = (_e131 - _e133.xyz);
    let _e136 = q_2;
    let _e137 = u_4;
    let _e138 = v_8;
    if (dot(_e136, cross(_e137, _e138)) <= 0f) {
        return 0f;
    }
    let _e142 = q_2;
    let _e143 = u_4;
    let _e144 = q_2;
    let _e145 = u_4;
    let _e147 = u_4;
    let _e148 = u_4;
    let _e154 = v_8;
    let _e155 = q_2;
    let _e156 = v_8;
    let _e158 = v_8;
    let _e159 = v_8;
    nearest = ((_e142 - (_e143 * clamp((dot(_e144, _e145) / dot(_e147, _e148)), -1f, 1f))) - (_e154 * clamp((dot(_e155, _e156) / dot(_e158, _e159)), -1f, 1f)));
    let _e165 = nearest;
    let _e166 = nearest;
    let _e170 = (*light_2).center[3u];
    let _e173 = (*light_2).center[3u];
    radial = (dot(_e165, _e166) / (_e170 * _e173));
    let _e176 = radial;
    let _e177 = radial;
    window = max(0f, (1f - (_e176 * _e177)));
    let _e181 = window;
    let _e182 = window;
    return (_e181 * _e182);
}

fn hitPanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b_vf2_u003b(source_3: ptr<function, u32>, p_6: ptr<function, vec3<f32>>, n_4: ptr<function, vec3<f32>>, view_1: ptr<function, vec3<f32>>, material_2: ptr<function, vec4<f32>>, roughnessTag_2: ptr<function, f32>, random: ptr<function, vec2<f32>>) -> vec3<f32> {
    var panel: Panel;
    var window_1: f32;
    var param_51: Panel;
    var param_52: vec3<f32>;
    var u_5: vec3<f32>;
    var v_9: vec3<f32>;
    var center_1: vec3<f32>;
    var q_3: vec3<f32>;
    var nearest_1: vec3<f32>;
    var param_53: u32;
    var param_54: vec3<f32>;
    var param_55: vec3<f32>;
    var param_56: vec3<f32>;
    var param_57: vec4<f32>;
    var param_58: f32;
    var target_2: vec3<f32>;
    var delta_1: vec3<f32>;
    var r2_1: f32;
    var l_1: vec3<f32>;
    var weight_1: f32;
    var param_59: u32;
    var param_60: vec3<f32>;
    var param_61: vec3<f32>;
    var param_62: vec3<f32>;
    var local_5: vec3<f32>;
    var param_63: vec4<f32>;
    var param_64: f32;
    var param_65: vec3<f32>;
    var param_66: vec3<f32>;
    var param_67: vec3<f32>;
    var phi_3370_: bool;

    let _e150 = (*source_3);
    let _e153 = unnamed.panels[_e150];
    panel.center = _e153.center;
    panel.u = _e153.u;
    panel.v = _e153.v;
    panel.radiance = _e153.radiance;
    let _e162 = panel;
    param_51 = _e162;
    let _e163 = (*p_6);
    param_52 = _e163;
    let _e164 = rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b((&param_51), (&param_52));
    window_1 = _e164;
    let _e165 = window_1;
    if (_e165 == 0f) {
        return vec3<f32>(0f, 0f, 0f);
    }
    let _e168 = panel.u;
    u_5 = _e168.xyz;
    let _e171 = panel.v;
    v_9 = _e171.xyz;
    let _e174 = panel.center;
    center_1 = _e174.xyz;
    let _e176 = (*p_6);
    let _e177 = center_1;
    q_3 = (_e176 - _e177);
    let _e179 = q_3;
    let _e180 = u_5;
    let _e181 = q_3;
    let _e182 = u_5;
    let _e184 = u_5;
    let _e185 = u_5;
    let _e191 = v_9;
    let _e192 = q_3;
    let _e193 = v_9;
    let _e195 = v_9;
    let _e196 = v_9;
    nearest_1 = ((_e179 - (_e180 * clamp((dot(_e181, _e182) / dot(_e184, _e185)), -1f, 1f))) - (_e191 * clamp((dot(_e192, _e193) / dot(_e195, _e196)), -1f, 1f)));
    let _e202 = nearest_1;
    let _e203 = nearest_1;
    let _e205 = u_5;
    let _e206 = u_5;
    let _e208 = v_9;
    let _e209 = v_9;
    if (dot(_e202, _e203) < max(dot(_e205, _e206), dot(_e208, _e209))) {
        let _e213 = window_1;
        let _e214 = (*source_3);
        param_53 = _e214;
        let _e215 = (*p_6);
        param_54 = _e215;
        let _e216 = (*n_4);
        param_55 = _e216;
        let _e217 = (*view_1);
        param_56 = _e217;
        let _e218 = (*material_2);
        param_57 = _e218;
        let _e219 = (*roughnessTag_2);
        param_58 = _e219;
        let _e220 = integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_53), (&param_54), (&param_55), (&param_56), (&param_57), (&param_58));
        return (_e220 * _e213);
    }
    let _e222 = center_1;
    let _e224 = (*random)[0u];
    let _e227 = u_5;
    let _e231 = (*random)[1u];
    let _e234 = v_9;
    target_2 = ((_e222 + (_e227 * ((2f * _e224) - 1f))) + (_e234 * ((2f * _e231) - 1f)));
    let _e237 = target_2;
    let _e238 = (*p_6);
    delta_1 = (_e237 - _e238);
    let _e240 = delta_1;
    let _e241 = delta_1;
    r2_1 = dot(_e240, _e241);
    let _e243 = delta_1;
    let _e244 = r2_1;
    l_1 = (_e243 * inverseSqrt(_e244));
    let _e247 = (*n_4);
    let _e248 = l_1;
    let _e252 = l_1;
    let _e253 = u_5;
    let _e254 = v_9;
    let _e259 = r2_1;
    weight_1 = (((4f * max(dot(_e247, _e248), 0f)) * abs(dot(_e252, cross(_e253, _e254)))) / (3.1415927f * _e259));
    let _e262 = weight_1;
    let _e263 = (_e262 > 0f);
    phi_3370_ = _e263;
    if _e263 {
        let _e264 = (*source_3);
        param_59 = _e264;
        let _e265 = (*p_6);
        param_60 = _e265;
        let _e266 = (*n_4);
        param_61 = _e266;
        let _e267 = target_2;
        param_62 = _e267;
        let _e268 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_59), (&param_60), (&param_61), (&param_62));
        phi_3370_ = _e268;
    }
    let _e270 = phi_3370_;
    if _e270 {
        let _e271 = window_1;
        let _e272 = weight_1;
        let _e274 = (*material_2);
        param_63 = _e274;
        let _e275 = (*roughnessTag_2);
        param_64 = _e275;
        let _e276 = (*n_4);
        param_65 = _e276;
        let _e277 = (*view_1);
        param_66 = _e277;
        let _e278 = l_1;
        param_67 = _e278;
        let _e279 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_63), (&param_64), (&param_65), (&param_66), (&param_67));
        local_5 = (_e279 * (_e271 * _e272));
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e281 = local_5;
    return _e281;
}

fn hash_u0028_u1_u003b(v_10: ptr<function, u32>) -> u32 {
    let _e114 = (*v_10);
    let _e117 = (*v_10);
    (*v_10) = (_e117 ^ (_e114 >> bitcast<u32>(16i)));
    let _e119 = (*v_10);
    (*v_10) = (_e119 * 2146121005u);
    let _e121 = (*v_10);
    let _e124 = (*v_10);
    (*v_10) = (_e124 ^ (_e121 >> bitcast<u32>(15i)));
    let _e126 = (*v_10);
    (*v_10) = (_e126 * 2221713035u);
    let _e128 = (*v_10);
    let _e129 = (*v_10);
    return (_e128 ^ (_e129 >> bitcast<u32>(16i)));
}

fn rand_u0028_u1_u003b(v_11: ptr<function, u32>) -> f32 {
    var param_68: u32;

    let _e115 = (*v_11);
    param_68 = _e115;
    let _e116 = hash_u0028_u1_u003b((&param_68));
    return (f32((_e116 >> bitcast<u32>(8i))) * 0.000000059604645f);
}

fn analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b(p_7: ptr<function, vec3<f32>>, n_5: ptr<function, vec3<f32>>, view_2: ptr<function, vec3<f32>>, material_3: ptr<function, vec4<f32>>, roughnessTag_3: ptr<function, f32>) -> vec3<f32> {
    var result: vec3<f32>;
    var l_2: vec3<f32>;
    var nl_1: f32;
    var eps_2: f32;
    var param_69: u32;
    var param_70: vec3<f32>;
    var param_71: vec3<f32>;
    var param_72: f32;
    var param_73: f32;
    var param_74: vec4<f32>;
    var param_75: f32;
    var param_76: vec3<f32>;
    var param_77: vec3<f32>;
    var param_78: vec3<f32>;
    var count_1: u32;
    var i_3: u32;
    var light_3: Panel;
    var delta_2: vec3<f32>;
    var r2_2: f32;
    var radius_1: f32;
    var radial_1: f32;
    var window_2: f32;
    var weight_2: f32;
    var param_79: u32;
    var param_80: vec3<f32>;
    var param_81: vec3<f32>;
    var param_82: vec3<f32>;
    var param_83: vec4<f32>;
    var param_84: f32;
    var param_85: vec3<f32>;
    var param_86: vec3<f32>;
    var param_87: vec3<f32>;
    var phi_2869_: bool;
    var phi_2890_: bool;
    var phi_2966_: bool;
    var phi_3028_: bool;
    var phi_3041_: bool;

    result = vec3<f32>(0f, 0f, 0f);
    let _e151 = unnamed.sunDirection;
    l_2 = _e151.xyz;
    let _e153 = (*n_5);
    let _e154 = l_2;
    nl_1 = dot(_e153, _e154);
    let _e158 = unnamed.originBias[3u];
    eps_2 = (_e158 * 0.004f);
    let _e161 = unnamed.sunLuxCount;
    let _e165 = nl_1;
    let _e167 = (any((_e161.xyz > vec3<f32>(0f, 0f, 0f))) && (_e165 > 0f));
    phi_2869_ = _e167;
    if _e167 {
        let _e168 = l_2;
        let _e169 = l_2;
        phi_2869_ = (abs((dot(_e168, _e169) - 1f)) < 0.001f);
    }
    let _e175 = phi_2869_;
    let _e176 = eps_2;
    let _e178 = (_e175 && (_e176 > 0f));
    phi_2890_ = _e178;
    if _e178 {
        let _e179 = (*p_7);
        let _e180 = (*n_5);
        let _e181 = eps_2;
        param_69 = 8u;
        param_70 = (_e179 + (_e180 * (3f * _e181)));
        let _e185 = l_2;
        param_71 = _e185;
        param_72 = 0x1.fffffep+127f;
        let _e186 = eps_2;
        param_73 = _e186;
        let _e187 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_69), (&param_70), (&param_71), (&param_72), (&param_73));
        phi_2890_ = _e187;
    }
    let _e189 = phi_2890_;
    if _e189 {
        let _e191 = unnamed.sunLuxCount;
        let _e193 = nl_1;
        let _e196 = (*material_3);
        param_74 = _e196;
        let _e197 = (*roughnessTag_3);
        param_75 = _e197;
        let _e198 = (*n_5);
        param_76 = _e198;
        let _e199 = (*view_2);
        param_77 = _e199;
        let _e200 = l_2;
        param_78 = _e200;
        let _e201 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_74), (&param_75), (&param_76), (&param_77), (&param_78));
        let _e203 = result;
        result = (_e203 + ((_e191.xyz * (_e193 / 3.1415927f)) * _e201));
    }
    let _e207 = unnamed.sunLuxCount[3u];
    let _e209 = panelCount_u0028_();
    count_1 = min(bitcast<u32>(_e207), (8u - _e209));
    i_3 = 0u;
    loop {
        let _e212 = i_3;
        let _e213 = count_1;
        if (_e212 < _e213) {
            let _e215 = i_3;
            let _e219 = unnamed.panels[(7u - _e215)];
            light_3.center = _e219.center;
            light_3.u = _e219.u;
            light_3.v = _e219.v;
            light_3.radiance = _e219.radiance;
            let _e229 = light_3.center;
            let _e231 = (*p_7);
            delta_2 = (_e229.xyz - _e231);
            let _e233 = delta_2;
            let _e234 = delta_2;
            r2_2 = dot(_e233, _e234);
            let _e238 = light_3.center[3u];
            radius_1 = _e238;
            let _e239 = r2_2;
            let _e240 = (_e239 > 0f);
            phi_2966_ = _e240;
            if _e240 {
                let _e241 = r2_2;
                let _e242 = radius_1;
                let _e243 = radius_1;
                phi_2966_ = (_e241 < (_e242 * _e243));
            }
            let _e247 = phi_2966_;
            if !(_e247) {
                continue;
            }
            let _e249 = delta_2;
            let _e250 = r2_2;
            l_2 = (_e249 * inverseSqrt(_e250));
            let _e253 = (*n_5);
            let _e254 = l_2;
            nl_1 = max(dot(_e253, _e254), 0f);
            let _e257 = r2_2;
            let _e258 = radius_1;
            let _e259 = radius_1;
            radial_1 = (_e257 / (_e258 * _e259));
            let _e262 = radial_1;
            let _e263 = radial_1;
            window_2 = (1f - (_e262 * _e263));
            let _e266 = nl_1;
            let _e267 = window_2;
            let _e269 = window_2;
            let _e271 = r2_2;
            weight_2 = (((_e266 * _e267) * _e269) / (3.1415927f * max(_e271, 0.01f)));
            let _e277 = light_3.v[1u];
            if (_e277 != 0f) {
                let _e281 = light_3.v[0u];
                let _e284 = light_3.u[3u];
                let _e285 = l_2;
                let _e288 = light_3.u;
                let _e292 = weight_2;
                weight_2 = (_e292 * smoothstep(_e281, _e284, dot(-(_e285), _e288.xyz)));
            }
            let _e294 = weight_2;
            let _e295 = (_e294 > 0f);
            phi_3028_ = _e295;
            if _e295 {
                let _e297 = light_3.radiance;
                phi_3028_ = any((_e297.xyz > vec3<f32>(0f, 0f, 0f)));
            }
            let _e302 = phi_3028_;
            phi_3041_ = _e302;
            if _e302 {
                param_79 = 8u;
                let _e303 = (*p_7);
                param_80 = _e303;
                let _e304 = (*n_5);
                param_81 = _e304;
                let _e306 = light_3.center;
                param_82 = _e306.xyz;
                let _e308 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_79), (&param_80), (&param_81), (&param_82));
                phi_3041_ = _e308;
            }
            let _e310 = phi_3041_;
            if _e310 {
                let _e312 = light_3.radiance;
                let _e314 = weight_2;
                let _e316 = (*material_3);
                param_83 = _e316;
                let _e317 = (*roughnessTag_3);
                param_84 = _e317;
                let _e318 = (*n_5);
                param_85 = _e318;
                let _e319 = (*view_2);
                param_86 = _e319;
                let _e320 = l_2;
                param_87 = _e320;
                let _e321 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_83), (&param_84), (&param_85), (&param_86), (&param_87));
                let _e323 = result;
                result = (_e323 + ((_e312.xyz * _e314) * _e321));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e325 = i_3;
            i_3 = (_e325 + bitcast<u32>(1i));
        }
    }
    let _e328 = result;
    return _e328;
}

fn hitAmbient_u0028_() -> vec3<f32> {
    var local_6: vec3<f32>;

    let _e116 = unnamed.sky[3u];
    if (_e116 == 0f) {
        let _e119 = unnamed.sky;
        local_6 = _e119.xyz;
    } else {
        local_6 = vec3<f32>(0f, 0f, 0f);
    }
    let _e121 = local_6;
    return _e121;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e114 = unnamed.counts;
    return clamp(_e114.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e114 = gridSize_u0028_();
    s_1 = _e114;
    let _e116 = s_1[0u];
    let _e118 = s_1[1u];
    let _e121 = s_1[2u];
    return ((_e116 * _e118) * _e121);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_7: vec4<u32>;

    let _e115 = (*level);
    if (_e115 == 0u) {
        let _e118 = unnamed.nearRing;
        local_7 = _e118;
    } else {
        let _e120 = unnamed.farRing;
        local_7 = _e120;
    }
    let _e121 = local_7;
    let _e123 = gridSize_u0028_();
    return (_e121.xyz % _e123);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_2: vec3<u32>;
    var p_8: vec3<u32>;
    var param_88: u32;

    let _e118 = gridSize_u0028_();
    s_2 = _e118;
    let _e121 = unnamed.frame[3u];
    if (_e121 == 0u) {
        let _e124 = (*logical)[0u];
        let _e126 = s_2[0u];
        let _e128 = (*logical)[1u];
        let _e130 = s_2[1u];
        let _e132 = (*logical)[2u];
        return (_e124 + (_e126 * (_e128 + (_e130 * _e132))));
    }
    let _e137 = (*logical);
    let _e138 = (*level_1);
    param_88 = _e138;
    let _e139 = ring_u0028_u1_u003b((&param_88));
    let _e141 = s_2;
    p_8 = ((_e137 + _e139) % _e141);
    let _e143 = (*level_1);
    let _e144 = levelSize_u0028_();
    let _e147 = p_8[0u];
    let _e150 = s_2[0u];
    let _e152 = p_8[1u];
    let _e154 = s_2[1u];
    let _e156 = p_8[2u];
    return (((_e143 * _e144) + _e147) + (_e150 * (_e152 + (_e154 * _e156))));
}

fn nonzeroSign_u0028_vf2_u003b(v_12: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e114 = (*v_12);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e114 >= vec2<f32>(0f, 0f)));
}

fn octEncode_u0028_vf3_u003b(n_6: ptr<function, vec3<f32>>) -> vec2<f32> {
    var local_8: vec2<f32>;
    var param_89: vec2<f32>;

    let _e116 = (*n_6);
    let _e120 = (*n_6);
    (*n_6) = (_e120 / vec3(max(dot(abs(_e116), vec3<f32>(1f, 1f, 1f)), 0.0000000001f)));
    let _e124 = (*n_6)[2u];
    if (_e124 < 0f) {
        let _e126 = (*n_6);
        let _e131 = (*n_6);
        param_89 = _e131.xy;
        let _e133 = nonzeroSign_u0028_vf2_u003b((&param_89));
        local_8 = ((vec2(1f) - abs(_e126.yx)) * _e133);
    } else {
        let _e135 = (*n_6);
        local_8 = _e135.xy;
    }
    let _e137 = local_8;
    return _e137;
}

fn octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b(n_7: ptr<function, vec3<f32>>, size_1: ptr<function, u32>, ids: ptr<function, vec4<u32>>, weights: ptr<function, vec4<f32>>) {
    var p_9: vec2<f32>;
    var param_90: vec3<f32>;
    var lo_1: vec2<u32>;
    var f_1: vec2<f32>;
    var stride: u32;

    let _e122 = (*n_7);
    param_90 = _e122;
    let _e123 = octEncode_u0028_vf3_u003b((&param_90));
    let _e127 = (*size_1);
    p_9 = ((((_e123 * 0.5f) + vec2(0.5f)) * f32(_e127)) + vec2(0.5f));
    let _e132 = p_9;
    lo_1 = vec2<u32>(_e132);
    let _e134 = p_9;
    f_1 = fract(_e134);
    let _e136 = (*size_1);
    stride = (_e136 + 2u);
    let _e139 = lo_1[0u];
    let _e140 = stride;
    let _e142 = lo_1[1u];
    let _e145 = stride;
    let _e146 = stride;
    (*ids) = (vec4((_e139 + (_e140 * _e142))) + vec4<u32>(0u, 1u, _e145, (_e146 + 1u)));
    let _e152 = f_1[0u];
    let _e155 = f_1[1u];
    let _e159 = f_1[0u];
    let _e161 = f_1[1u];
    let _e165 = f_1[0u];
    let _e168 = f_1[1u];
    let _e171 = f_1[0u];
    let _e173 = f_1[1u];
    (*weights) = vec4<f32>(((1f - _e152) * (1f - _e155)), (_e159 * (1f - _e161)), ((1f - _e165) * _e168), (_e171 * _e173));
    return;
}

fn nanBits_u0028_vf4_u003b(v_13: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e114 = (*v_13);
    return ((bitcast<vec4<u32>>(_e114) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_14: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e114 = (*v_14);
    return ((bitcast<vec4<u32>>(_e114) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_91: vec4<f32>;
    var param_92: vec4<f32>;
    var param_93: vec4<f32>;
    var phi_625_: bool;
    var phi_631_: bool;
    var phi_640_: bool;
    var phi_649_: bool;
    var phi_659_: bool;

    let _e117 = unnamed.stepLimit;
    let _e119 = all((_e117 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_625_ = _e119;
    if _e119 {
        let _e121 = unnamed.stepLimit;
        param_91 = _e121;
        let _e122 = infiniteBits_u0028_vf4_u003b((&param_91));
        phi_625_ = !(any(_e122));
    }
    let _e126 = phi_625_;
    phi_631_ = _e126;
    if _e126 {
        let _e129 = unnamed.originBias[3u];
        phi_631_ = (_e129 > 0f);
    }
    let _e132 = phi_631_;
    phi_640_ = _e132;
    if _e132 {
        let _e134 = unnamed.originBias;
        param_92 = _e134;
        let _e135 = nanBits_u0028_vf4_u003b((&param_92));
        phi_640_ = !(any(_e135));
    }
    let _e139 = phi_640_;
    phi_649_ = _e139;
    if _e139 {
        let _e141 = unnamed.originBias;
        param_93 = _e141;
        let _e142 = infiniteBits_u0028_vf4_u003b((&param_93));
        phi_649_ = !(any(_e142));
    }
    let _e146 = phi_649_;
    phi_659_ = _e146;
    if _e146 {
        let _e149 = unnamed.stepLimit[3u];
        let _e152 = unnamed.originBias[3u];
        phi_659_ = (_e149 > (_e152 * 0.004f));
    }
    let _e156 = phi_659_;
    return _e156;
}

fn levelStep_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_9: vec4<f32>;

    let _e115 = (*level_2);
    if (_e115 == 0u) {
        let _e118 = unnamed.stepLimit;
        local_9 = _e118;
    } else {
        let _e120 = unnamed.farStepLimit;
        local_9 = _e120;
    }
    let _e121 = local_9;
    return _e121;
}

fn levelOrigin_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec4<f32> {
    var local_10: vec4<f32>;

    let _e115 = (*level_3);
    if (_e115 == 0u) {
        let _e118 = unnamed.originBias;
        local_10 = _e118;
    } else {
        let _e120 = unnamed.farOriginBias;
        local_10 = _e120;
    }
    let _e121 = local_10;
    return _e121;
}

fn gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b(p_10: ptr<function, vec3<f32>>, n_8: ptr<function, vec3<f32>>, surfaceBias: ptr<function, vec3<f32>>, level_4: ptr<function, u32>, edge: ptr<function, f32>) -> vec4<f32> {
    var origin_1: vec4<f32>;
    var param_94: u32;
    var stepM: vec4<f32>;
    var param_95: u32;
    var indirect: vec3<f32>;
    var weightSum: f32;
    var param_96: vec3<f32>;
    var param_97: vec3<f32>;
    var param_98: vec3<f32>;
    var param_99: vec3<f32>;
    var size_2: vec3<u32>;
    var local_11: vec3<f32>;
    var tolerance: vec3<f32>;
    var boundary_1: vec3<f32>;
    var biased: vec3<f32>;
    var cell_1: vec3<f32>;
    var base: vec3<i32>;
    var f_2: vec3<f32>;
    var lightIds: vec4<u32>;
    var lightWeights: vec4<f32>;
    var param_100: vec3<f32>;
    var param_101: u32;
    var param_102: vec4<u32>;
    var param_103: vec4<f32>;
    var i_4: u32;
    var offset: vec3<i32>;
    var ijk: vec3<i32>;
    var probe: u32;
    var param_104: vec3<u32>;
    var param_105: u32;
    var start_3: u32;
    var data: vec4<f32>;
    var probeLocal: vec3<f32>;
    var delta_3: vec3<f32>;
    var distanceToProbe: f32;
    var dir: vec3<f32>;
    var visIds: vec4<u32>;
    var visWeights: vec4<f32>;
    var param_106: vec3<f32>;
    var param_107: u32;
    var param_108: vec4<u32>;
    var param_109: vec4<f32>;
    var moments: vec2<f32>;
    var bounce: vec3<f32>;
    var j_2: u32;
    var variance: f32;
    var beyond: f32;
    var visibility_1: f32;
    var local_12: f32;
    var trilinear: vec3<f32>;
    var toProbe: vec3<f32>;
    var wrap: f32;
    var w_1: f32;
    var mean: vec3<f32>;
    var phi_683_: bool;
    var phi_691_: bool;
    var phi_699_: bool;
    var phi_735_: bool;
    var phi_755_: bool;

    let _e172 = (*level_4);
    param_94 = _e172;
    let _e173 = levelOrigin_u0028_u1_u003b((&param_94));
    origin_1 = _e173;
    let _e174 = (*level_4);
    param_95 = _e174;
    let _e175 = levelStep_u0028_u1_u003b((&param_95));
    stepM = _e175;
    (*edge) = 0f;
    indirect = vec3<f32>(0f, 0f, 0f);
    weightSum = 0f;
    let _e176 = (*p_10);
    param_96 = _e176;
    let _e177 = nanBits_u0028_vf3_u003b((&param_96));
    let _e178 = any(_e177);
    phi_683_ = _e178;
    if !(_e178) {
        let _e180 = (*p_10);
        param_97 = _e180;
        let _e181 = infiniteBits_u0028_vf3_u003b((&param_97));
        phi_683_ = any(_e181);
    }
    let _e184 = phi_683_;
    phi_691_ = _e184;
    if !(_e184) {
        let _e186 = (*n_8);
        param_98 = _e186;
        let _e187 = nanBits_u0028_vf3_u003b((&param_98));
        phi_691_ = any(_e187);
    }
    let _e190 = phi_691_;
    phi_699_ = _e190;
    if !(_e190) {
        let _e192 = (*n_8);
        param_99 = _e192;
        let _e193 = infiniteBits_u0028_vf3_u003b((&param_99));
        phi_699_ = any(_e193);
    }
    let _e196 = phi_699_;
    if _e196 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e197 = gridSize_u0028_();
    size_2 = _e197;
    let _e198 = (*p_10);
    let _e199 = origin_1;
    local_11 = (_e198 - _e199.xyz);
    let _e202 = stepM;
    let _e205 = origin_1;
    tolerance = max((_e202.xyz * 0.00001f), (abs(_e205.xyz) * 0.00000024f));
    let _e210 = validGrid_u0028_();
    let _e211 = !(_e210);
    phi_735_ = _e211;
    if !(_e211) {
        let _e213 = local_11;
        let _e215 = origin_1[3u];
        let _e218 = tolerance;
        phi_735_ = any((_e213 < (vec3(-(_e215)) - _e218)));
    }
    let _e223 = phi_735_;
    phi_755_ = _e223;
    if !(_e223) {
        let _e225 = local_11;
        let _e226 = stepM;
        let _e228 = size_2;
        let _e234 = origin_1[3u];
        let _e237 = tolerance;
        phi_755_ = any((_e225 > (((_e226.xyz * vec3<f32>((_e228 - vec3(1u)))) + vec3(_e234)) + _e237)));
    }
    let _e242 = phi_755_;
    if _e242 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e243 = local_11;
    let _e245 = origin_1[3u];
    let _e248 = stepM;
    let _e250 = size_2;
    let _e256 = origin_1[3u];
    let _e259 = local_11;
    let _e262 = stepM;
    boundary_1 = (min((_e243 + vec3(_e245)), (((_e248.xyz * vec3<f32>((_e250 - vec3(1u)))) + vec3(_e256)) - _e259)) / _e262.xyz);
    let _e266 = boundary_1[0u];
    let _e268 = boundary_1[1u];
    let _e270 = boundary_1[2u];
    (*edge) = clamp(min(_e266, min(_e268, _e270)), 0f, 1f);
    let _e274 = local_11;
    let _e275 = (*surfaceBias);
    let _e277 = origin_1[3u];
    biased = (_e274 + (_e275 * _e277));
    let _e280 = biased;
    let _e281 = stepM;
    let _e284 = size_2;
    cell_1 = clamp((_e280 / _e281.xyz), vec3<f32>(0f, 0f, 0f), vec3<f32>((_e284 - vec3(1u))));
    let _e289 = cell_1;
    let _e291 = size_2;
    base = min(vec3<i32>(_e289), bitcast<vec3<i32>>((_e291 - vec3(2u))));
    let _e296 = cell_1;
    let _e297 = base;
    f_2 = (_e296 - vec3<f32>(_e297));
    let _e300 = (*n_8);
    param_100 = _e300;
    param_101 = 6u;
    octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_100), (&param_101), (&param_102), (&param_103));
    let _e301 = param_102;
    lightIds = _e301;
    let _e302 = param_103;
    lightWeights = _e302;
    i_4 = 0u;
    loop {
        let _e303 = i_4;
        if (_e303 < 8u) {
            let _e305 = i_4;
            let _e308 = i_4;
            let _e313 = i_4;
            offset = vec3<i32>(bitcast<i32>((_e305 & 1u)), bitcast<i32>(((_e308 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e313 >> bitcast<u32>(2u))));
            let _e318 = base;
            let _e319 = offset;
            ijk = (_e318 + _e319);
            let _e321 = ijk;
            param_104 = bitcast<vec3<u32>>(_e321);
            let _e323 = (*level_4);
            param_105 = _e323;
            let _e324 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_104), (&param_105));
            probe = min(_e324, ((bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u) - 1u));
            let _e332 = probe;
            start_3 = (_e332 * 321u);
            let _e334 = start_3;
            let _e338 = unnamed_1.atlas[(_e334 + 320u)];
            data = _e338;
            let _e340 = data[3u];
            if (_e340 <= 0f) {
                continue;
            }
            let _e342 = ijk;
            let _e344 = stepM;
            let _e347 = data;
            probeLocal = ((vec3<f32>(_e342) * _e344.xyz) + _e347.xyz);
            let _e350 = biased;
            let _e351 = probeLocal;
            delta_3 = (_e350 - _e351);
            let _e353 = delta_3;
            distanceToProbe = length(_e353);
            let _e355 = delta_3;
            let _e356 = distanceToProbe;
            dir = (_e355 / vec3(max(_e356, 0.0000001f)));
            let _e360 = dir;
            param_106 = _e360;
            param_107 = 14u;
            octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_106), (&param_107), (&param_108), (&param_109));
            let _e361 = param_108;
            visIds = _e361;
            let _e362 = param_109;
            visWeights = _e362;
            moments = vec2<f32>(0f, 0f);
            bounce = vec3<f32>(0f, 0f, 0f);
            j_2 = 0u;
            loop {
                let _e363 = j_2;
                if (_e363 < 4u) {
                    let _e365 = j_2;
                    let _e367 = visWeights[_e365];
                    let _e368 = start_3;
                    let _e370 = j_2;
                    let _e372 = visIds[_e370];
                    let _e376 = unnamed_1.atlas[((_e368 + 64u) + _e372)];
                    let _e380 = moments;
                    moments = (_e380 + ((_e376.xy * 2f) * _e367));
                    let _e382 = j_2;
                    let _e384 = lightWeights[_e382];
                    let _e385 = start_3;
                    let _e386 = j_2;
                    let _e388 = lightIds[_e386];
                    let _e392 = unnamed_1.atlas[(_e385 + _e388)];
                    let _e395 = bounce;
                    bounce = (_e395 + (_e392.xyz * _e384));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e397 = j_2;
                    j_2 = (_e397 + bitcast<u32>(1i));
                }
            }
            let _e401 = moments[1u];
            let _e403 = moments[0u];
            let _e405 = moments[0u];
            variance = abs((_e401 - (_e403 * _e405)));
            let _e409 = distanceToProbe;
            let _e411 = moments[0u];
            beyond = max(0f, (_e409 - _e411));
            let _e414 = beyond;
            if (_e414 == 0f) {
                local_12 = 1f;
            } else {
                let _e416 = variance;
                let _e417 = variance;
                let _e418 = beyond;
                let _e419 = beyond;
                local_12 = pow((_e416 / (_e417 + (_e418 * _e419))), 3f);
            }
            let _e424 = local_12;
            visibility_1 = _e424;
            let _e425 = f_2;
            let _e428 = f_2;
            let _e429 = offset;
            trilinear = max(vec3<f32>(0.001f, 0.001f, 0.001f), mix((vec3(1f) - _e425), _e428, vec3<f32>(_e429)));
            let _e433 = probeLocal;
            let _e434 = local_11;
            toProbe = (_e433 - _e434);
            let _e436 = toProbe;
            let _e437 = toProbe;
            let _e442 = (*n_8);
            wrap = (0.5f + (0.5f * dot((_e436 / vec3(max(length(_e437), 0.00000001f))), _e442)));
            let _e446 = wrap;
            let _e447 = wrap;
            let _e450 = visibility_1;
            w_1 = max(0.000001f, (((_e446 * _e447) + 0.2f) * max(0.05f, _e450)));
            let _e454 = w_1;
            if (_e454 < 0.2f) {
                let _e456 = w_1;
                let _e457 = w_1;
                let _e460 = w_1;
                w_1 = (_e460 * ((_e456 * _e457) * 25f));
            }
            let _e463 = trilinear[0u];
            let _e465 = trilinear[1u];
            let _e468 = trilinear[2u];
            let _e470 = w_1;
            w_1 = (_e470 * ((_e463 * _e465) * _e468));
            let _e472 = w_1;
            let _e473 = bounce;
            let _e477 = indirect;
            indirect = (_e477 + (pow(max(_e473, vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.5f, 2.5f, 2.5f)) * _e472));
            let _e479 = w_1;
            let _e480 = weightSum;
            weightSum = (_e480 + _e479);
            continue;
        } else {
            break;
        }
        continuing {
            let _e482 = i_4;
            i_4 = (_e482 + bitcast<u32>(1i));
        }
    }
    let _e485 = weightSum;
    if (_e485 <= 0f) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e487 = indirect;
    let _e488 = weightSum;
    mean = (_e487 / vec3(_e488));
    let _e491 = mean;
    let _e493 = mean;
    let _e494 = ((_e491 * 2f) * _e493);
    return vec4<f32>(_e494.x, _e494.y, _e494.z, 1f);
}

fn irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b(p_11: ptr<function, vec3<f32>>, n_9: ptr<function, vec3<f32>>, surfaceBias_1: ptr<function, vec3<f32>>) -> vec3<f32> {
    var nearLight: vec4<f32>;
    var edge_1: f32;
    var param_110: vec3<f32>;
    var param_111: vec3<f32>;
    var param_112: vec3<f32>;
    var param_113: u32;
    var param_114: f32;
    var farLight: vec4<f32>;
    var unused: f32;
    var param_115: vec3<f32>;
    var param_116: vec3<f32>;
    var param_117: vec3<f32>;
    var param_118: u32;
    var param_119: f32;
    var local_13: vec3<f32>;
    var phi_1122_: bool;

    let _e131 = (*p_11);
    param_110 = _e131;
    let _e132 = (*n_9);
    param_111 = _e132;
    let _e133 = (*surfaceBias_1);
    param_112 = _e133;
    param_113 = 0u;
    let _e134 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_110), (&param_111), (&param_112), (&param_113), (&param_114));
    let _e135 = param_114;
    edge_1 = _e135;
    nearLight = _e134;
    let _e138 = unnamed.frame[3u];
    let _e139 = (_e138 != 2u);
    phi_1122_ = _e139;
    if !(_e139) {
        let _e142 = nearLight[3u];
        let _e144 = edge_1;
        phi_1122_ = ((_e142 > 0f) && (_e144 >= 1f));
    }
    let _e148 = phi_1122_;
    if _e148 {
        let _e149 = nearLight;
        return _e149.xyz;
    }
    let _e151 = (*p_11);
    param_115 = _e151;
    let _e152 = (*n_9);
    param_116 = _e152;
    let _e153 = (*surfaceBias_1);
    param_117 = _e153;
    param_118 = 1u;
    let _e154 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_115), (&param_116), (&param_117), (&param_118), (&param_119));
    let _e155 = param_119;
    unused = _e155;
    farLight = _e154;
    let _e157 = farLight[3u];
    if (_e157 > 0f) {
        let _e159 = farLight;
        let _e161 = nearLight;
        let _e164 = nearLight[3u];
        let _e165 = edge_1;
        local_13 = mix(_e159.xyz, _e161.xyz, vec3((_e164 * _e165)));
    } else {
        let _e169 = nearLight;
        local_13 = _e169.xyz;
    }
    let _e171 = local_13;
    return _e171;
}

fn skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b(d_3: ptr<function, vec3<f32>>, t_3: ptr<function, f32>, limit_3: ptr<function, f32>) -> vec3<f32> {
    var local_14: vec3<f32>;
    var phi_418_: bool;

    let _e119 = unnamed.sky[3u];
    let _e120 = (_e119 > 0f);
    phi_418_ = _e120;
    if _e120 {
        let _e122 = (*d_3)[1u];
        phi_418_ = (_e122 > 0f);
    }
    let _e125 = phi_418_;
    let _e126 = (*t_3);
    let _e127 = (*limit_3);
    if (_e125 && (_e126 == _e127)) {
        let _e131 = unnamed.sky;
        local_14 = _e131.xyz;
    } else {
        local_14 = vec3<f32>(0f, 0f, 0f);
    }
    let _e133 = local_14;
    return _e133;
}

fn intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b(p_12: ptr<function, vec3<f32>>, d_4: ptr<function, vec3<f32>>, limit_4: ptr<function, f32>, epsilon_1: ptr<function, f32>, distance_1: ptr<function, f32>) -> i32 {
    var param_120: vec3<f32>;
    var param_121: vec3<f32>;
    var param_122: f32;
    var param_123: f32;
    var param_124: bool;
    var param_125: f32;

    let _e124 = (*p_12);
    param_120 = _e124;
    let _e125 = (*d_4);
    param_121 = _e125;
    let _e126 = (*limit_4);
    param_122 = _e126;
    let _e127 = (*epsilon_1);
    param_123 = _e127;
    param_124 = false;
    let _e128 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_120), (&param_121), (&param_122), (&param_123), (&param_124), (&param_125));
    let _e129 = param_125;
    (*distance_1) = _e129;
    return _e128;
}

fn direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b(index_1: ptr<function, u32>, fixedRay: ptr<function, bool>, count_2: ptr<function, u32>, salt: ptr<function, u32>) -> vec3<f32> {
    var z: f32;
    var angle: f32;
    var d_5: vec3<f32>;
    var seed: u32;
    var param_126: u32;
    var param_127: u32;
    var u_6: f32;
    var param_128: u32;
    var a_3: f32;
    var param_129: u32;
    var b_2: f32;
    var param_130: u32;
    var q_4: vec4<f32>;

    let _e130 = (*index_1);
    let _e134 = (*count_2);
    z = (1f - (((2f * f32(_e130)) + 1f) / f32(_e134)));
    let _e138 = (*index_1);
    angle = (6.2831855f * fract((f32(_e138) * 0.618034f)));
    let _e143 = z;
    let _e144 = z;
    let _e149 = angle;
    let _e151 = angle;
    let _e154 = (vec2<f32>(cos(_e149), sin(_e151)) * sqrt(max(0f, (1f - (_e143 * _e144)))));
    let _e155 = z;
    d_5 = vec3<f32>(_e154.x, _e154.y, _e155);
    let _e159 = (*fixedRay);
    if _e159 {
        let _e160 = d_5;
        return _e160;
    }
    let _e163 = unnamed.frame[0u];
    let _e166 = unnamed.frame[2u];
    param_126 = _e166;
    let _e167 = hash_u0028_u1_u003b((&param_126));
    let _e169 = (*salt);
    param_127 = ((_e163 ^ _e167) ^ _e169);
    let _e171 = hash_u0028_u1_u003b((&param_127));
    seed = _e171;
    let _e172 = seed;
    param_128 = _e172;
    let _e173 = rand_u0028_u1_u003b((&param_128));
    u_6 = _e173;
    let _e174 = seed;
    param_129 = (_e174 + 1u);
    let _e176 = rand_u0028_u1_u003b((&param_129));
    a_3 = (6.2831855f * _e176);
    let _e178 = seed;
    param_130 = (_e178 + 2u);
    let _e180 = rand_u0028_u1_u003b((&param_130));
    b_2 = (6.2831855f * _e180);
    let _e182 = u_6;
    let _e185 = a_3;
    let _e187 = a_3;
    let _e190 = (vec2<f32>(sin(_e185), cos(_e187)) * sqrt((1f - _e182)));
    let _e191 = u_6;
    let _e193 = b_2;
    let _e195 = b_2;
    let _e198 = (vec2<f32>(sin(_e193), cos(_e195)) * sqrt(_e191));
    q_4 = vec4<f32>(_e190.x, _e190.y, _e198.x, _e198.y);
    let _e204 = d_5;
    let _e205 = q_4;
    let _e207 = q_4;
    let _e209 = d_5;
    let _e212 = q_4[3u];
    let _e213 = d_5;
    return normalize((_e204 + (cross(_e205.xyz, (cross(_e207.xyz, _e209) - (_e213 * _e212))) * 2f)));
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_5: u32;
    var s_3: vec3<u32>;
    var p_13: vec3<u32>;
    var param_131: u32;
    var param_132: u32;
    var param_133: u32;

    let _e120 = (*slot_1);
    let _e121 = levelSize_u0028_();
    level_5 = (_e120 / _e121);
    let _e123 = gridSize_u0028_();
    s_3 = _e123;
    let _e124 = (*slot_1);
    let _e126 = s_3[0u];
    let _e128 = (*slot_1);
    let _e130 = s_3[0u];
    let _e133 = s_3[1u];
    let _e135 = (*slot_1);
    let _e137 = s_3[0u];
    let _e139 = s_3[1u];
    let _e143 = s_3[2u];
    p_13 = vec3<u32>((_e124 % _e126), ((_e128 / _e130) % _e133), ((_e135 / (_e137 * _e139)) % _e143));
    let _e146 = level_5;
    param_131 = _e146;
    let _e147 = levelOrigin_u0028_u1_u003b((&param_131));
    let _e149 = level_5;
    param_132 = _e149;
    let _e150 = levelStep_u0028_u1_u003b((&param_132));
    let _e152 = p_13;
    let _e153 = s_3;
    let _e155 = level_5;
    param_133 = _e155;
    let _e156 = ring_u0028_u1_u003b((&param_133));
    let _e158 = s_3;
    return (_e147.xyz + (_e150.xyz * vec3<f32>((((_e152 + _e153) - _e156) % _e158))));
}

fn traceSample_u0028_u1_u003b(rayIndex: ptr<function, u32>) {
    var lane: u32;
    var probe_1: u32;
    var id_1: u32;
    var fixedRay_1: bool;
    var solidAngleWeight: f32;
    var level_6: u32;
    var stepM_1: vec4<f32>;
    var param_134: u32;
    var pos: vec3<f32>;
    var param_135: u32;
    var data_1: vec4<f32>;
    var d_6: vec3<f32>;
    var param_136: u32;
    var param_137: bool;
    var param_138: u32;
    var param_139: u32;
    var param_140: u32;
    var param_141: bool;
    var param_142: u32;
    var param_143: u32;
    var param_144: vec3<f32>;
    var param_145: vec3<f32>;
    var param_146: f32;
    var param_147: u32;
    var param_148: u32;
    var tri: i32;
    var param_149: u32;
    var distance_2: f32;
    var param_150: vec3<f32>;
    var param_151: vec3<f32>;
    var param_152: f32;
    var param_153: f32;
    var param_154: f32;
    var i_5: u32;
    var t_4: f32;
    var param_155: Panel;
    var param_156: vec3<f32>;
    var param_157: vec3<f32>;
    var param_158: f32;
    var t_5: f32;
    var indirect_1: vec3<f32>;
    var param_159: vec3<f32>;
    var param_160: f32;
    var param_161: f32;
    var base_1: u32;
    var n_10: vec3<f32>;
    var roughnessTag_4: f32;
    var material_4: vec4<f32>;
    var metal_1: f32;
    var local_15: f32;
    var diffuse: vec3<f32>;
    var hit: vec3<f32>;
    var back: bool;
    var bounce_1: vec3<f32>;
    var local_16: vec3<f32>;
    var param_162: vec3<f32>;
    var param_163: vec3<f32>;
    var param_164: vec3<f32>;
    var param_165: vec3<f32>;
    var param_166: vec3<f32>;
    var param_167: vec3<f32>;
    var param_168: vec4<f32>;
    var param_169: f32;
    var i_6: u32;
    var seed_1: u32;
    var param_170: u32;
    var param_171: u32;
    var param_172: u32;
    var param_173: u32;
    var param_174: u32;
    var param_175: u32;
    var param_176: vec3<f32>;
    var param_177: vec3<f32>;
    var param_178: vec3<f32>;
    var param_179: vec4<f32>;
    var param_180: f32;
    var param_181: vec2<f32>;
    var phi_3436_: bool;
    var phi_3472_: bool;
    var phi_3480_: bool;
    var phi_3491_: bool;
    var phi_3499_: bool;
    var phi_3507_: bool;
    var phi_3527_: bool;
    var phi_3529_: bool;
    var phi_3635_: bool;
    var phi_3654_: bool;

    sdfUnknown = false;
    let _e192 = gl_WorkGroupID_1[0u];
    lane = _e192;
    let _e193 = lane;
    probe_1 = _e193;
    let _e194 = lane;
    let _e196 = (*rayIndex);
    id_1 = ((_e194 * 256u) + _e196);
    let _e198 = (*rayIndex);
    fixedRay_1 = (_e198 < 32u);
    solidAngleWeight = 1f;
    let _e200 = probe_1;
    let _e201 = levelSize_u0028_();
    level_6 = (_e200 / _e201);
    let _e203 = level_6;
    param_134 = _e203;
    let _e204 = levelStep_u0028_u1_u003b((&param_134));
    stepM_1 = _e204;
    let _e205 = probe_1;
    param_135 = _e205;
    let _e206 = gridPosition_u0028_u1_u003b((&param_135));
    pos = _e206;
    let _e207 = probe_1;
    let _e212 = unnamed_1.atlas[((_e207 * 321u) + 320u)];
    data_1 = _e212;
    let _e213 = fixedRay_1;
    let _e214 = !(_e213);
    phi_3436_ = _e214;
    if _e214 {
        let _e216 = data_1[3u];
        phi_3436_ = (_e216 < 0f);
    }
    let _e219 = phi_3436_;
    if _e219 {
        return;
    }
    let _e220 = data_1;
    let _e222 = pos;
    pos = (_e222 + _e220.xyz);
    let _e224 = fixedRay_1;
    if _e224 {
        let _e225 = (*rayIndex);
        param_136 = _e225;
        param_137 = true;
        param_138 = 32u;
        param_139 = 0u;
        let _e226 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_136), (&param_137), (&param_138), (&param_139));
        d_6 = _e226;
    } else {
        let _e227 = (*rayIndex);
        param_140 = (_e227 - 32u);
        param_141 = false;
        param_142 = 224u;
        param_143 = 0u;
        let _e229 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_140), (&param_141), (&param_142), (&param_143));
        d_6 = _e229;
    }
    let _e230 = validGrid_u0028_();
    let _e231 = !(_e230);
    phi_3472_ = _e231;
    if !(_e231) {
        let _e233 = pos;
        param_144 = _e233;
        let _e234 = nanBits_u0028_vf3_u003b((&param_144));
        phi_3472_ = any(_e234);
    }
    let _e237 = phi_3472_;
    phi_3480_ = _e237;
    if !(_e237) {
        let _e239 = pos;
        param_145 = _e239;
        let _e240 = infiniteBits_u0028_vf3_u003b((&param_145));
        phi_3480_ = any(_e240);
    }
    let _e243 = phi_3480_;
    phi_3491_ = _e243;
    if !(_e243) {
        let _e245 = d_6;
        let _e246 = d_6;
        phi_3491_ = !((abs((dot(_e245, _e246) - 1f)) < 0.001f));
    }
    let _e253 = phi_3491_;
    phi_3499_ = _e253;
    if !(_e253) {
        let _e256 = stepM_1[3u];
        phi_3499_ = !((_e256 > 0f));
    }
    let _e260 = phi_3499_;
    phi_3507_ = _e260;
    if !(_e260) {
        let _e263 = stepM_1[3u];
        param_146 = _e263;
        let _e264 = infiniteBits_u0028_f1_u003b((&param_146));
        phi_3507_ = _e264;
    }
    let _e266 = phi_3507_;
    phi_3529_ = _e266;
    if !(_e266) {
        let _e268 = level_6;
        param_147 = _e268;
        let _e269 = levelOrigin_u0028_u1_u003b((&param_147));
        let _e272 = ((_e269.w * 0.004f) >= 0f);
        phi_3527_ = _e272;
        if _e272 {
            let _e273 = level_6;
            param_148 = _e273;
            let _e274 = levelOrigin_u0028_u1_u003b((&param_148));
            let _e278 = stepM_1[3u];
            phi_3527_ = ((_e274.w * 0.004f) < _e278);
        }
        let _e281 = phi_3527_;
        phi_3529_ = !(_e281);
    }
    let _e284 = phi_3529_;
    if _e284 {
        let _e285 = id_1;
        unnamed_3.rays[_e285].directionDistance = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).directionDistance;
        unnamed_3.rays[_e285].indirect = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).indirect;
        return;
    }
    let _e292 = level_6;
    param_149 = _e292;
    let _e293 = levelOrigin_u0028_u1_u003b((&param_149));
    let _e296 = pos;
    param_150 = _e296;
    let _e297 = d_6;
    param_151 = _e297;
    let _e299 = stepM_1[3u];
    param_152 = _e299;
    param_153 = (_e293.w * 0.004f);
    let _e300 = intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b((&param_150), (&param_151), (&param_152), (&param_153), (&param_154));
    let _e301 = param_154;
    distance_2 = _e301;
    tri = _e300;
    i_5 = 0u;
    loop {
        let _e302 = i_5;
        let _e303 = panelCount_u0028_();
        if (_e302 < _e303) {
            let _e305 = i_5;
            let _e308 = unnamed.panels[_e305];
            param_155.center = _e308.center;
            param_155.u = _e308.u;
            param_155.v = _e308.v;
            param_155.radiance = _e308.radiance;
            let _e317 = pos;
            param_156 = _e317;
            let _e318 = d_6;
            param_157 = _e318;
            let _e319 = distance_2;
            param_158 = _e319;
            let _e320 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_155), (&param_156), (&param_157), (&param_158));
            t_4 = _e320;
            let _e321 = t_4;
            let _e322 = distance_2;
            if (_e321 < _e322) {
                let _e324 = t_4;
                distance_2 = _e324;
                tri = -1i;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e325 = i_5;
            i_5 = (_e325 + bitcast<u32>(1i));
        }
    }
    let _e328 = sdfUnknown;
    if _e328 {
        let _e329 = id_1;
        let _e330 = d_6;
        let _e335 = fixedRay_1;
        let _e338 = Ray(vec4<f32>(_e330.x, _e330.y, _e330.z, 0f), vec4<f32>(0f, 0f, 0f, select(0f, -1f, _e335)));
        unnamed_3.rays[_e329].directionDistance = _e338.directionDistance;
        unnamed_3.rays[_e329].indirect = _e338.indirect;
        return;
    }
    let _e345 = fixedRay_1;
    if _e345 {
        let _e346 = tri;
        let _e347 = (_e346 < 0i);
        phi_3635_ = _e347;
        if _e347 {
            let _e348 = distance_2;
            let _e350 = stepM_1[3u];
            phi_3635_ = (_e348 == _e350);
        }
        let _e353 = phi_3635_;
        let _e354 = distance_2;
        t_5 = select(_e354, 1000000000000000000000000000f, _e353);
        let _e356 = tri;
        let _e357 = (_e356 >= 0i);
        phi_3654_ = _e357;
        if _e357 {
            let _e358 = sdfNormal;
            let _e359 = tri;
            let _e364 = unnamed_2.scene[(2u * bitcast<u32>(_e359))];
            let _e367 = d_6;
            phi_3654_ = (dot((_e358 * _e364.xyz), _e367) > 0f);
        }
        let _e371 = phi_3654_;
        if _e371 {
            let _e372 = t_5;
            t_5 = (_e372 * -0.2f);
        }
        let _e374 = id_1;
        let _e375 = d_6;
        let _e376 = t_5;
        let _e381 = Ray(vec4<f32>(_e375.x, _e375.y, _e375.z, _e376), vec4<f32>(0f, 0f, 0f, 0f));
        unnamed_3.rays[_e374].directionDistance = _e381.directionDistance;
        unnamed_3.rays[_e374].indirect = _e381.indirect;
        return;
    }
    let _e388 = d_6;
    param_159 = _e388;
    let _e389 = distance_2;
    param_160 = _e389;
    let _e391 = stepM_1[3u];
    param_161 = _e391;
    let _e392 = skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b((&param_159), (&param_160), (&param_161));
    indirect_1 = _e392;
    let _e393 = tri;
    if (_e393 >= 0i) {
        let _e395 = tri;
        base_1 = (2u * bitcast<u32>(_e395));
        let _e398 = base_1;
        let _e401 = unnamed_2.scene[_e398];
        n_10 = _e401.xyz;
        let _e403 = sdfNormal;
        let _e404 = n_10;
        n_10 = (_e403 * _e404);
        let _e406 = base_1;
        let _e410 = unnamed_2.scene[_e406][3u];
        roughnessTag_4 = _e410;
        let _e411 = base_1;
        let _e415 = unnamed_2.scene[(_e411 + 1u)];
        material_4 = _e415;
        let _e416 = roughnessTag_4;
        if (_e416 >= 1f) {
            let _e419 = material_4[3u];
            local_15 = clamp(_e419, 0f, 1f);
        } else {
            local_15 = 0f;
        }
        let _e421 = local_15;
        metal_1 = _e421;
        let _e422 = material_4;
        let _e424 = metal_1;
        diffuse = (_e422.xyz * (1f - _e424));
        let _e427 = pos;
        let _e428 = d_6;
        let _e429 = distance_2;
        hit = (_e427 + (_e428 * _e429));
        let _e432 = n_10;
        let _e433 = d_6;
        back = (dot(_e432, _e433) > 0f);
        let _e436 = back;
        if _e436 {
            let _e437 = n_10;
            n_10 = -(_e437);
        }
        let _e441 = unnamed.frame[0u];
        if (_e441 == 0u) {
            local_16 = vec3<f32>(0f, 0f, 0f);
        } else {
            let _e443 = n_10;
            let _e444 = d_6;
            let _e446 = hit;
            param_162 = _e446;
            let _e447 = n_10;
            param_163 = _e447;
            param_164 = (_e443 - _e444);
            let _e448 = irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_162), (&param_163), (&param_164));
            local_16 = _e448;
        }
        let _e449 = local_16;
        bounce_1 = _e449;
        let _e450 = diffuse;
        let _e451 = hitAmbient_u0028_();
        let _e452 = bounce_1;
        indirect_1 = (_e450 * (_e451 + _e452));
        let _e455 = n_10;
        let _e456 = n_10;
        if (abs((dot(_e455, _e456) - 1f)) < 0.001f) {
            let _e461 = d_6;
            let _e463 = hit;
            param_165 = _e463;
            let _e464 = n_10;
            param_166 = _e464;
            param_167 = -(_e461);
            let _e465 = material_4;
            param_168 = _e465;
            let _e466 = roughnessTag_4;
            param_169 = _e466;
            let _e467 = analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_165), (&param_166), (&param_167), (&param_168), (&param_169));
            let _e468 = indirect_1;
            indirect_1 = (_e468 + _e467);
            i_6 = 0u;
            loop {
                let _e470 = i_6;
                let _e471 = panelCount_u0028_();
                if (_e470 < _e471) {
                    let _e473 = i_6;
                    let _e477 = unnamed.panels[_e473].radiance;
                    if !(any((_e477.xyz > vec3<f32>(0f, 0f, 0f)))) {
                        continue;
                    }
                    let _e482 = probe_1;
                    let _e484 = (*rayIndex);
                    let _e488 = unnamed.frame[0u];
                    let _e493 = unnamed.frame[2u];
                    param_170 = _e493;
                    let _e494 = hash_u0028_u1_u003b((&param_170));
                    let _e496 = i_6;
                    param_171 = _e496;
                    let _e497 = hash_u0028_u1_u003b((&param_171));
                    param_172 = (((((_e482 * 256u) + _e484) + (_e488 * 32768u)) ^ _e494) ^ _e497);
                    let _e499 = hash_u0028_u1_u003b((&param_172));
                    seed_1 = _e499;
                    let _e500 = i_6;
                    let _e504 = unnamed.panels[_e500].radiance;
                    let _e506 = d_6;
                    let _e508 = seed_1;
                    param_173 = _e508;
                    let _e509 = rand_u0028_u1_u003b((&param_173));
                    let _e510 = seed_1;
                    param_174 = (_e510 + 1u);
                    let _e512 = rand_u0028_u1_u003b((&param_174));
                    let _e514 = i_6;
                    param_175 = _e514;
                    let _e515 = hit;
                    param_176 = _e515;
                    let _e516 = n_10;
                    param_177 = _e516;
                    param_178 = -(_e506);
                    let _e517 = material_4;
                    param_179 = _e517;
                    let _e518 = roughnessTag_4;
                    param_180 = _e518;
                    param_181 = vec2<f32>(_e509, _e512);
                    let _e519 = hitPanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b_vf2_u003b((&param_175), (&param_176), (&param_177), (&param_178), (&param_179), (&param_180), (&param_181));
                    let _e521 = indirect_1;
                    indirect_1 = (_e521 + (_e504.xyz * _e519));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e523 = i_6;
                    i_6 = (_e523 + bitcast<u32>(1i));
                }
            }
        }
        let _e526 = back;
        if _e526 {
            let _e527 = distance_2;
            distance_2 = (_e527 * -0.2f);
        }
    }
    let _e529 = sdfUnknown;
    if _e529 {
        let _e530 = solidAngleWeight;
        solidAngleWeight = -(_e530);
    }
    let _e532 = id_1;
    let _e533 = d_6;
    let _e534 = distance_2;
    let _e539 = indirect_1;
    let _e540 = solidAngleWeight;
    let _e545 = Ray(vec4<f32>(_e533.x, _e533.y, _e533.z, _e534), vec4<f32>(_e539.x, _e539.y, _e539.z, _e540));
    unnamed_3.rays[_e532].directionDistance = _e545.directionDistance;
    unnamed_3.rays[_e532].indirect = _e545.indirect;
    return;
}

fn main_1() {
    var i_7: u32;
    var param_182: u32;

    sdfUnknown = false;
    let _e116 = gl_LocalInvocationID_1[0u];
    i_7 = _e116;
    loop {
        let _e117 = i_7;
        if (_e117 < 256u) {
            let _e119 = i_7;
            param_182 = _e119;
            traceSample_u0028_u1_u003b((&param_182));
            continue;
        } else {
            break;
        }
        continuing {
            let _e120 = i_7;
            i_7 = (_e120 + 64u);
        }
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>) {
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    main_1();
}
