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
var<storage> unnamed: Frame;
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

    let _e133 = (*roughnessTag);
    if (_e133 < 1f) {
        let _e135 = (*material);
        return _e135.xyz;
    }
    let _e137 = (*roughnessTag);
    roughness = clamp((_e137 - 1f), 0f, 1f);
    let _e141 = (*material)[3u];
    metal = clamp(_e141, 0f, 1f);
    let _e143 = (*n);
    let _e144 = (*l);
    nl = max(dot(_e143, _e144), 0f);
    let _e147 = (*n);
    let _e148 = (*v);
    nv = max(dot(_e147, _e148), 0f);
    let _e151 = (*v);
    let _e152 = (*l);
    halfVector = (_e151 + _e152);
    let _e154 = halfVector;
    let _e155 = halfVector;
    let _e156 = halfVector;
    h = (_e154 * inverseSqrt(max(dot(_e155, _e156), 0.000000000001f)));
    let _e161 = (*n);
    let _e162 = h;
    nh = clamp(dot(_e161, _e162), 0f, 1f);
    let _e165 = (*v);
    let _e166 = h;
    vh = clamp(dot(_e165, _e166), 0f, 1f);
    let _e169 = (*material);
    let _e171 = metal;
    f0_ = mix(vec3<f32>(0.04f, 0.04f, 0.04f), _e169.xyz, vec3(_e171));
    let _e174 = f0_;
    let _e175 = f0_;
    let _e178 = vh;
    fresnel = (_e174 + ((vec3(1f) - _e175) * pow((1f - _e178), 5f)));
    let _e183 = roughness;
    let _e184 = roughness;
    alpha = max((_e183 * _e184), 0.41421357f);
    let _e187 = alpha;
    let _e188 = alpha;
    a2_ = (_e187 * _e188);
    let _e190 = a2_;
    let _e192 = nh;
    let _e194 = nh;
    denom = (1f + (((_e190 - 1f) * _e192) * _e194));
    let _e197 = nv;
    let _e198 = a2_;
    let _e199 = a2_;
    let _e201 = nl;
    let _e203 = nl;
    let _e208 = nl;
    let _e209 = a2_;
    let _e210 = a2_;
    let _e212 = nv;
    let _e214 = nv;
    visibility = (0.5f / max(((_e197 * sqrt((_e198 + (((1f - _e199) * _e201) * _e203)))) + (_e208 * sqrt((_e209 + (((1f - _e210) * _e212) * _e214))))), 0.000001f));
    let _e222 = fresnel;
    let _e225 = metal;
    let _e228 = (*material);
    let _e231 = fresnel;
    let _e232 = a2_;
    let _e233 = denom;
    let _e234 = denom;
    let _e238 = visibility;
    return ((((vec3(1f) - _e222) * (1f - _e225)) * _e228.xyz) + ((_e231 * (_e232 / (_e233 * _e234))) * _e238));
}

fn alignAxis_u0028_vf3_u003b_vb2_u003b(v_1: ptr<function, vec3<f32>>, turn: ptr<function, vec2<bool>>) -> vec3<f32> {
    var local: vec3<f32>;
    var local_1: vec3<f32>;

    let _e119 = (*turn)[0u];
    if _e119 {
        let _e120 = (*v_1);
        local = _e120.yzx;
    } else {
        let _e123 = (*turn)[1u];
        if _e123 {
            let _e124 = (*v_1);
            local_1 = _e124.zxy;
        } else {
            let _e126 = (*v_1);
            local_1 = _e126;
        }
        let _e127 = local_1;
        local = _e127;
    }
    let _e128 = local;
    return _e128;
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

    let _e132 = (*a);
    let _e133 = (*p);
    param = (_e132 - _e133);
    let _e135 = (*turn_1);
    param_1 = _e135;
    let _e136 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param), (&param_1));
    (*a) = _e136;
    let _e137 = (*b);
    let _e138 = (*p);
    param_2 = (_e137 - _e138);
    let _e140 = (*turn_1);
    param_3 = _e140;
    let _e141 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_2), (&param_3));
    (*b) = _e141;
    let _e142 = (*c);
    let _e143 = (*p);
    param_4 = (_e142 - _e143);
    let _e145 = (*turn_1);
    param_5 = _e145;
    let _e146 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_4), (&param_5));
    (*c) = _e146;
    let _e147 = (*a);
    let _e149 = (*s);
    let _e151 = (*a)[2u];
    u = (_e147.xy - (_e149 * _e151));
    let _e154 = (*b);
    let _e156 = (*s);
    let _e158 = (*b)[2u];
    v_2 = (_e154.xy - (_e156 * _e158));
    let _e161 = (*c);
    let _e163 = (*s);
    let _e165 = (*c)[2u];
    w = (_e161.xy - (_e163 * _e165));
    let _e169 = v_2[0u];
    let _e171 = w[1u];
    let _e174 = v_2[1u];
    let _e176 = w[0u];
    let _e180 = w[0u];
    let _e182 = u[1u];
    let _e185 = w[1u];
    let _e187 = u[0u];
    let _e191 = u[0u];
    let _e193 = v_2[1u];
    let _e196 = u[1u];
    let _e198 = v_2[0u];
    bary = vec3<f32>(((_e169 * _e171) - (_e174 * _e176)), ((_e180 * _e182) - (_e185 * _e187)), ((_e191 * _e193) - (_e196 * _e198)));
    let _e203 = bary[0u];
    let _e205 = bary[1u];
    let _e208 = bary[2u];
    det = ((_e203 + _e205) + _e208);
    let _e210 = det;
    let _e211 = (_e210 == 0f);
    phi_1287_ = _e211;
    if !(_e211) {
        let _e213 = bary;
        let _e215 = any((_e213 < vec3<f32>(0f, 0f, 0f)));
        phi_1286_ = _e215;
        if _e215 {
            let _e216 = bary;
            phi_1286_ = any((_e216 > vec3<f32>(0f, 0f, 0f)));
        }
        let _e220 = phi_1286_;
        phi_1287_ = _e220;
    }
    let _e222 = phi_1287_;
    if _e222 {
        return -1f;
    }
    let _e223 = bary;
    let _e225 = (*a)[2u];
    let _e227 = (*b)[2u];
    let _e229 = (*c)[2u];
    let _e232 = det;
    let _e233 = (*dz);
    return (dot(_e223, vec3<f32>(_e225, _e227, _e229)) / (_e232 * _e233));
}

fn infiniteBits_u0028_vf3_u003b(v_3: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e115 = (*v_3);
    return ((bitcast<vec3<u32>>(_e115) & vec3(2147483647u)) == vec3<u32>(2139095040u, 2139095040u, 2139095040u));
}

fn nanBits_u0028_vf3_u003b(v_4: ptr<function, vec3<f32>>) -> vec3<bool> {
    let _e115 = (*v_4);
    return ((bitcast<vec3<u32>>(_e115) & vec3(2147483647u)) > vec3<u32>(2139095040u, 2139095040u, 2139095040u));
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
    var phi_1900_: bool;
    var phi_1978_: bool;
    var phi_2057_: bool;
    var phi_2104_: bool;

    let _e195 = (*limit);
    (*best) = _e195;
    found = -1i;
    size = bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_2.scene))));
    let _e200 = size;
    if (_e200 < 6u) {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e202 = size;
    let _e206 = unnamed_2.scene[(_e202 - 1u)];
    footer = bitcast<vec4<u32>>(_e206);
    let _e209 = footer[0u];
    let _e210 = (_e209 == 0u);
    phi_1339_ = _e210;
    if !(_e210) {
        let _e213 = footer[0u];
        phi_1339_ = (_e213 > 64u);
    }
    let _e216 = phi_1339_;
    phi_1348_ = _e216;
    if !(_e216) {
        let _e218 = size;
        let _e220 = footer[0u];
        phi_1348_ = (_e218 <= (4u * _e220));
    }
    let _e224 = phi_1348_;
    phi_1357_ = _e224;
    if !(_e224) {
        let _e227 = footer[1u];
        let _e228 = size;
        phi_1357_ = (_e227 > (_e228 / 2u));
    }
    let _e232 = phi_1357_;
    phi_1365_ = _e232;
    if !(_e232) {
        let _e235 = footer[2u];
        phi_1365_ = (_e235 != 826688595u);
    }
    let _e238 = phi_1365_;
    if _e238 {
        sdfIncomplete_u0028_();
        return -1i;
    }
    let _e239 = size;
    let _e242 = footer[0u];
    table = ((_e239 - 1u) - (4u * _e242));
    instance = 0u;
    loop {
        let _e245 = instance;
        let _e247 = footer[0u];
        if (_e245 < _e247) {
            let _e249 = table;
            let _e250 = instance;
            row = (_e249 + (4u * _e250));
            let _e253 = row;
            let _e256 = unnamed_2.scene[_e253];
            h_1 = bitcast<vec4<u32>>(_e256);
            let _e258 = row;
            let _e262 = unnamed_2.scene[(_e258 + 1u)];
            r0_ = _e262;
            let _e263 = row;
            let _e267 = unnamed_2.scene[(_e263 + 2u)];
            r1_ = _e267;
            let _e268 = row;
            let _e272 = unnamed_2.scene[(_e268 + 3u)];
            r2_ = _e272;
            let _e273 = r0_;
            if all((_e273.xyz == vec3<f32>(0f, 0f, 0f))) {
                continue;
            }
            let _e277 = r0_;
            let _e278 = _e277.xyz;
            let _e279 = r1_;
            let _e280 = _e279.xyz;
            let _e281 = r2_;
            let _e282 = _e281.xyz;
            axes = mat3x3<f32>(vec3<f32>(_e278.x, _e278.y, _e278.z), vec3<f32>(_e280.x, _e280.y, _e280.z), vec3<f32>(_e282.x, _e282.y, _e282.z));
            let _e296 = (*origin);
            let _e297 = axes;
            let _e300 = r0_[3u];
            let _e302 = r1_[3u];
            let _e304 = r2_[3u];
            p_1 = ((_e296 * _e297) + vec3<f32>(_e300, _e302, _e304));
            let _e307 = (*direction);
            let _e308 = axes;
            d = (_e307 * _e308);
            let _e311 = h_1[0u];
            let _e312 = size;
            let _e314 = (_e311 >= (_e312 - 3u));
            phi_1469_ = _e314;
            if !(_e314) {
                let _e317 = h_1[2u];
                let _e318 = size;
                phi_1469_ = (_e317 >= _e318);
            }
            let _e321 = phi_1469_;
            phi_1477_ = _e321;
            if !(_e321) {
                let _e324 = h_1[3u];
                let _e325 = size;
                phi_1477_ = (_e324 >= _e325);
            }
            let _e328 = phi_1477_;
            phi_1486_ = _e328;
            if !(_e328) {
                let _e331 = h_1[1u];
                let _e333 = footer[1u];
                phi_1486_ = (_e331 >= _e333);
            }
            let _e336 = phi_1486_;
            if _e336 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e338 = h_1[0u];
            let _e342 = unnamed_2.scene[(_e338 + 1u)];
            grid = _e342;
            let _e344 = h_1[0u];
            let _e348 = unnamed_2.scene[(_e344 + 2u)];
            dims = bitcast<vec4<u32>>(_e348);
            let _e351 = grid[3u];
            width = _e351;
            let _e352 = p_1;
            let _e353 = grid;
            let _e356 = width;
            start = ((_e352 - _e353.xyz) / vec3(_e356));
            let _e359 = width;
            let _e361 = !((_e359 > 0f));
            phi_1525_ = _e361;
            if !(_e361) {
                let _e363 = start;
                param_6 = _e363;
                let _e364 = nanBits_u0028_vf3_u003b((&param_6));
                phi_1525_ = any(_e364);
            }
            let _e367 = phi_1525_;
            phi_1533_ = _e367;
            if !(_e367) {
                let _e369 = start;
                param_7 = _e369;
                let _e370 = infiniteBits_u0028_vf3_u003b((&param_7));
                phi_1533_ = any(_e370);
            }
            let _e373 = phi_1533_;
            phi_1541_ = _e373;
            if !(_e373) {
                let _e375 = d;
                param_8 = _e375;
                let _e376 = nanBits_u0028_vf3_u003b((&param_8));
                phi_1541_ = any(_e376);
            }
            let _e379 = phi_1541_;
            phi_1549_ = _e379;
            if !(_e379) {
                let _e381 = d;
                param_9 = _e381;
                let _e382 = infiniteBits_u0028_vf3_u003b((&param_9));
                phi_1549_ = any(_e382);
            }
            let _e385 = phi_1549_;
            phi_1558_ = _e385;
            if !(_e385) {
                let _e387 = dims;
                phi_1558_ = any((_e387.xyz == vec3<u32>(0u, 0u, 0u)));
            }
            let _e392 = phi_1558_;
            phi_1568_ = _e392;
            if !(_e392) {
                let _e394 = dims;
                phi_1568_ = any((_e394.xyz > vec3<u32>(4096u, 4096u, 4096u)));
            }
            let _e399 = phi_1568_;
            phi_1580_ = _e399;
            if !(_e399) {
                let _e402 = dims[3u];
                let _e404 = footer[1u];
                let _e406 = h_1[1u];
                phi_1580_ = (_e402 > (_e404 - _e406));
            }
            let _e410 = phi_1580_;
            if _e410 {
                sdfIncomplete_u0028_();
                return -1i;
            }
            let _e411 = width;
            let _e413 = d;
            let _e414 = d;
            inv = (vec3(_e411) / select(_e413, vec3<f32>(0.0000000000000000000000001f, 0.0000000000000000000000001f, 0.0000000000000000000000001f), (_e414 == vec3<f32>(0f, 0f, 0f))));
            let _e418 = start;
            let _e420 = inv;
            nearT = (-(_e418) * _e420);
            let _e422 = dims;
            let _e425 = start;
            let _e427 = inv;
            farT = ((vec3<f32>(_e422.xyz) - _e425) * _e427);
            let _e429 = nearT;
            let _e430 = farT;
            first = min(_e429, _e430);
            let _e432 = nearT;
            let _e433 = farT;
            last = max(_e432, _e433);
            let _e435 = (*epsilon);
            let _e437 = first[0u];
            let _e439 = first[1u];
            let _e441 = first[2u];
            t = max(_e435, max(_e437, max(_e439, _e441)));
            let _e445 = (*best);
            let _e447 = last[0u];
            let _e449 = last[1u];
            let _e451 = last[2u];
            stop = min(_e445, min(_e447, min(_e449, _e451)));
            let _e455 = t;
            let _e456 = stop;
            if (_e455 >= _e456) {
                continue;
            }
            let _e458 = d;
            ad = abs(_e458);
            let _e461 = ad[0u];
            let _e463 = ad[1u];
            let _e464 = (_e461 > _e463);
            phi_1660_ = _e464;
            if _e464 {
                let _e466 = ad[0u];
                let _e468 = ad[2u];
                phi_1660_ = (_e466 > _e468);
            }
            let _e471 = phi_1660_;
            let _e473 = ad[1u];
            let _e475 = ad[0u];
            let _e476 = (_e473 >= _e475);
            phi_1673_ = _e476;
            if _e476 {
                let _e478 = ad[1u];
                let _e480 = ad[2u];
                phi_1673_ = (_e478 > _e480);
            }
            let _e483 = phi_1673_;
            turn_2 = vec2<bool>(_e471, _e483);
            let _e485 = d;
            param_10 = _e485;
            let _e486 = turn_2;
            param_11 = _e486;
            let _e487 = alignAxis_u0028_vf3_u003b_vb2_u003b((&param_10), (&param_11));
            aligned = _e487;
            let _e488 = aligned;
            let _e491 = aligned[2u];
            shear = (_e488.xy / vec2(_e491));
            let _e494 = d;
            let _e495 = d;
            norm2_ = dot(_e494, _e495);
            let _e498 = dims[0u];
            let _e501 = dims[1u];
            let _e504 = dims[2u];
            budget = (4u * (((4u + _e498) + _e501) + _e504));
            loop {
                let _e507 = t;
                let _e508 = stop;
                if (_e507 < _e508) {
                    let _e510 = budget;
                    budget = (_e510 - bitcast<u32>(1i));
                    if (_e510 == 0u) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e514 = start;
                    let _e515 = d;
                    let _e516 = t;
                    let _e517 = width;
                    let _e521 = dims;
                    q = clamp((_e514 + (_e515 * (_e516 / _e517))), vec3<f32>(0f, 0f, 0f), vec3<f32>(_e521.xyz));
                    let _e525 = q;
                    param_12 = _e525;
                    let _e526 = nanBits_u0028_vf3_u003b((&param_12));
                    if any(_e526) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e528 = q;
                    let _e529 = d;
                    lookup = (_e528 + (sign(_e529) * 0.0005f));
                    let _e533 = lookup;
                    let _e536 = dims;
                    cell = min(vec3<u32>(max(_e533, vec3<f32>(0f, 0f, 0f))), (_e536.xyz - vec3(1u)));
                    let _e542 = cell[0u];
                    let _e544 = dims[0u];
                    let _e546 = cell[1u];
                    let _e548 = dims[1u];
                    let _e550 = cell[2u];
                    index = (_e542 + (_e544 * (_e546 + (_e548 * _e550))));
                    let _e556 = h_1[0u];
                    let _e558 = index;
                    slot = ((_e556 + 3u) + (_e558 / 2u));
                    let _e561 = slot;
                    let _e562 = size;
                    if (_e561 >= (_e562 - 1u)) {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e565 = slot;
                    let _e568 = unnamed_2.scene[_e565];
                    pair = _e568;
                    let _e569 = index;
                    if ((_e569 & 1u) == 0u) {
                        let _e572 = pair;
                        local_2 = _e572.xy;
                    } else {
                        let _e574 = pair;
                        local_2 = _e574.zw;
                    }
                    let _e576 = local_2;
                    info = _e576;
                    let _e577 = q;
                    let _e578 = cell;
                    f = (_e577 - vec3<f32>(_e578));
                    let _e581 = f;
                    let _e584 = width;
                    off = ((_e581 - vec3(0.5f)) * _e584);
                    let _e587 = info[0u];
                    let _e589 = width;
                    radius = max(0f, (abs(_e587) - (0.001f * _e589)));
                    let _e593 = d;
                    let _e594 = off;
                    along = dot(_e593, _e594);
                    let _e596 = radius;
                    let _e597 = radius;
                    let _e599 = off;
                    let _e600 = off;
                    inside = ((_e596 * _e597) - dot(_e599, _e600));
                    let _e603 = inside;
                    if (_e603 > 0f) {
                        let _e605 = inside;
                        let _e606 = norm2_;
                        let _e608 = along;
                        let _e609 = along;
                        let _e613 = along;
                        let _e615 = norm2_;
                        local_3 = ((sqrt(((_e605 * _e606) + (_e608 * _e609))) - _e613) * (0.999995f / _e615));
                    } else {
                        local_3 = 0f;
                    }
                    let _e618 = local_3;
                    safe = _e618;
                    let _e619 = safe;
                    let _e620 = width;
                    if (_e619 > _e620) {
                        let _e622 = safe;
                        let _e623 = t;
                        t = (_e623 + _e622);
                        continue;
                    }
                    let _e626 = info[1u];
                    tagged = bitcast<u32>(_e626);
                    let _e628 = tagged;
                    begin = (_e628 & 2147483647u);
                    let _e630 = index;
                    if ((_e630 & 1u) == 0u) {
                        let _e634 = pair[3u];
                        local_4 = _e634;
                    } else {
                        let _e635 = slot;
                        let _e640 = unnamed_2.scene[(_e635 + 1u)][1u];
                        local_4 = _e640;
                    }
                    let _e641 = local_4;
                    end = (bitcast<u32>(_e641) & 2147483647u);
                    let _e644 = begin;
                    let _e645 = end;
                    let _e646 = (_e644 > _e645);
                    phi_1900_ = _e646;
                    if !(_e646) {
                        let _e648 = end;
                        let _e649 = size;
                        let _e651 = h_1[2u];
                        phi_1900_ = (_e648 > (4u * (_e649 - _e651)));
                    }
                    let _e656 = phi_1900_;
                    if _e656 {
                        sdfIncomplete_u0028_();
                        return -1i;
                    }
                    let _e657 = d;
                    boundary = step(vec3<f32>(0f, 0f, 0f), _e657);
                    let _e659 = tagged;
                    let _e660 = begin;
                    if (_e659 != _e660) {
                        let _e662 = end;
                        let _e663 = begin;
                        if ((_e662 - _e663) < 64u) {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e666 = lookup;
                        let _e667 = cell;
                        child = min(vec3<u32>(max(((_e666 - vec3<f32>(_e667)) * 4f), vec3<f32>(0f, 0f, 0f))), vec3<u32>(3u, 3u, 3u));
                        let _e674 = begin;
                        let _e676 = child[0u];
                        let _e679 = child[1u];
                        let _e683 = child[2u];
                        j = (((_e674 + _e676) + (4u * _e679)) + (16u * _e683));
                        let _e687 = h_1[2u];
                        let _e688 = j;
                        let _e691 = j;
                        let _e696 = unnamed_2.scene[(_e687 + (_e688 / 4u))][(_e691 % 4u)];
                        range = bitcast<u32>(_e696);
                        let _e698 = range;
                        lo = (_e698 & 65535u);
                        let _e700 = range;
                        hi = (_e700 >> bitcast<u32>(16u));
                        let _e703 = lo;
                        let _e705 = lo;
                        let _e706 = hi;
                        let _e708 = ((_e703 < 64u) || (_e705 > _e706));
                        phi_1978_ = _e708;
                        if !(_e708) {
                            let _e710 = hi;
                            let _e711 = end;
                            let _e712 = begin;
                            phi_1978_ = (_e710 > (_e711 - _e712));
                        }
                        let _e716 = phi_1978_;
                        if _e716 {
                            sdfIncomplete_u0028_();
                            return -1i;
                        }
                        let _e717 = begin;
                        let _e718 = hi;
                        end = (_e717 + _e718);
                        let _e720 = lo;
                        let _e721 = begin;
                        begin = (_e721 + _e720);
                        let _e723 = child;
                        let _e725 = boundary;
                        boundary = ((vec3<f32>(_e723) + _e725) * 0.25f);
                    }
                    let _e728 = boundary;
                    let _e729 = f;
                    let _e731 = inv;
                    let _e733 = d;
                    paths = select(((_e728 - _e729) * _e731), vec3<f32>(1000000000000000000000000000000f, 1000000000000000000000000000000f, 1000000000000000000000000000000f), (_e733 == vec3<f32>(0f, 0f, 0f)));
                    let _e736 = t;
                    let _e738 = paths[0u];
                    let _e740 = paths[1u];
                    let _e742 = paths[2u];
                    let _e747 = width;
                    exitT = ((_e736 + max(0f, min(_e738, min(_e740, _e742)))) + (_e747 * 0.00025f));
                    let _e750 = begin;
                    j_1 = _e750;
                    loop {
                        let _e751 = j_1;
                        let _e752 = end;
                        if (_e751 < _e752) {
                            let _e755 = h_1[2u];
                            let _e756 = j_1;
                            let _e759 = j_1;
                            let _e764 = unnamed_2.scene[(_e755 + (_e756 / 4u))][(_e759 % 4u)];
                            id = bitcast<u32>(_e764);
                            let _e766 = id;
                            let _e768 = dims[3u];
                            let _e769 = (_e766 >= _e768);
                            phi_2057_ = _e769;
                            if !(_e769) {
                                let _e771 = id;
                                let _e772 = size;
                                let _e774 = h_1[3u];
                                phi_2057_ = (_e771 >= ((_e772 - _e774) / 3u));
                            }
                            let _e779 = phi_2057_;
                            if _e779 {
                                sdfIncomplete_u0028_();
                                return -1i;
                            }
                            let _e781 = h_1[3u];
                            let _e782 = id;
                            a_1 = (_e781 + (3u * _e782));
                            let _e785 = a_1;
                            let _e786 = a_1;
                            let _e788 = a_1;
                            let _e790 = p_1;
                            param_13 = _e790;
                            let _e791 = turn_2;
                            param_14 = _e791;
                            let _e792 = shear;
                            param_15 = _e792;
                            let _e794 = aligned[2u];
                            param_16 = _e794;
                            let _e797 = unnamed_2.scene[_e785];
                            param_17 = _e797.xyz;
                            let _e801 = unnamed_2.scene[(_e786 + 1u)];
                            param_18 = _e801.xyz;
                            let _e805 = unnamed_2.scene[(_e788 + 2u)];
                            param_19 = _e805.xyz;
                            let _e807 = sdfTriangle_u0028_vf3_u003b_vb2_u003b_vf2_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_13), (&param_14), (&param_15), (&param_16), (&param_17), (&param_18), (&param_19));
                            distance_ = _e807;
                            let _e808 = distance_;
                            let _e809 = (*epsilon);
                            let _e810 = (_e808 >= _e809);
                            phi_2104_ = _e810;
                            if _e810 {
                                let _e811 = distance_;
                                let _e812 = (*best);
                                phi_2104_ = (_e811 < _e812);
                            }
                            let _e815 = phi_2104_;
                            if _e815 {
                                let _e816 = (*anyHit);
                                if _e816 {
                                    let _e817 = j_1;
                                    end = _e817;
                                    let _e818 = t;
                                    stop = _e818;
                                    let _e820 = footer[0u];
                                    instance = _e820;
                                }
                                let _e821 = distance_;
                                (*best) = _e821;
                                let _e823 = h_1[1u];
                                let _e824 = id;
                                found = bitcast<i32>((_e823 + _e824));
                                let _e827 = axes;
                                sdfNormal = _e827;
                            }
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e828 = j_1;
                            j_1 = (_e828 + bitcast<u32>(1i));
                        }
                    }
                    let _e831 = stop;
                    let _e832 = (*best);
                    stop = min(_e831, _e832);
                    let _e834 = exitT;
                    let _e835 = t;
                    let _e836 = safe;
                    t = max(_e834, (_e835 + _e836));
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
            let _e839 = instance;
            instance = (_e839 + bitcast<u32>(1i));
        }
    }
    let _e842 = found;
    return _e842;
}

fn panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b(light: ptr<function, Panel>, p_2: ptr<function, vec3<f32>>, d_1: ptr<function, vec3<f32>>, limit_1: ptr<function, f32>) -> f32 {
    var u_1: vec3<f32>;
    var v_5: vec3<f32>;
    var normal: vec3<f32>;
    var denom_1: f32;
    var t_1: f32;
    var q_1: vec3<f32>;
    var phi_2212_: bool;

    let _e125 = (*light).u;
    u_1 = _e125.xyz;
    let _e128 = (*light).v;
    v_5 = _e128.xyz;
    let _e130 = u_1;
    let _e131 = v_5;
    normal = cross(_e130, _e131);
    let _e133 = normal;
    let _e134 = (*d_1);
    denom_1 = dot(_e133, _e134);
    let _e136 = denom_1;
    if (_e136 == 0f) {
        let _e138 = (*limit_1);
        return _e138;
    }
    let _e139 = normal;
    let _e141 = (*light).center;
    let _e143 = (*p_2);
    let _e146 = denom_1;
    t_1 = (dot(_e139, (_e141.xyz - _e143)) / _e146);
    let _e148 = t_1;
    let _e151 = unnamed.originBias[3u];
    let _e154 = t_1;
    let _e155 = (*limit_1);
    if !(((_e148 > (_e151 * 0.004f)) && (_e154 < _e155))) {
        let _e159 = (*limit_1);
        return _e159;
    }
    let _e160 = (*p_2);
    let _e162 = (*light).center;
    let _e165 = t_1;
    let _e166 = (*d_1);
    q_1 = ((_e160 - _e162.xyz) + (_e166 * _e165));
    let _e169 = q_1;
    let _e170 = u_1;
    let _e173 = u_1;
    let _e174 = u_1;
    let _e176 = (abs(dot(_e169, _e170)) <= dot(_e173, _e174));
    phi_2212_ = _e176;
    if _e176 {
        let _e177 = q_1;
        let _e178 = v_5;
        let _e181 = v_5;
        let _e182 = v_5;
        phi_2212_ = (abs(dot(_e177, _e178)) <= dot(_e181, _e182));
    }
    let _e186 = phi_2212_;
    let _e187 = t_1;
    let _e188 = (*limit_1);
    return select(_e188, _e187, _e186);
}

fn panelCount_u0028_() -> u32 {
    let _e116 = unnamed.counts[3u];
    return min(_e116, 8u);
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
    var phi_2229_: bool;
    var phi_2240_: bool;
    var phi_2281_: bool;

    let _e133 = (*start_1);
    param_20 = _e133;
    let _e134 = nanBits_u0028_vf3_u003b((&param_20));
    let _e135 = any(_e134);
    phi_2229_ = _e135;
    if !(_e135) {
        let _e137 = (*start_1);
        param_21 = _e137;
        let _e138 = infiniteBits_u0028_vf3_u003b((&param_21));
        phi_2229_ = any(_e138);
    }
    let _e141 = phi_2229_;
    phi_2240_ = _e141;
    if !(_e141) {
        let _e143 = (*eps);
        let _e145 = (*limit_2);
        let _e146 = (*eps);
        phi_2240_ = !(((_e143 > 0f) && (_e145 > _e146)));
    }
    let _e151 = phi_2240_;
    if _e151 {
        return false;
    }
    i = 0u;
    loop {
        let _e152 = i;
        let _e153 = panelCount_u0028_();
        if (_e152 < _e153) {
            let _e155 = i;
            let _e156 = (*source);
            let _e157 = (_e155 != _e156);
            phi_2281_ = _e157;
            if _e157 {
                let _e158 = i;
                let _e161 = unnamed.panels[_e158];
                param_22.center = _e161.center;
                param_22.u = _e161.u;
                param_22.v = _e161.v;
                param_22.radiance = _e161.radiance;
                let _e170 = (*start_1);
                param_23 = _e170;
                let _e171 = (*d_2);
                param_24 = _e171;
                let _e172 = (*limit_2);
                param_25 = _e172;
                let _e173 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_22), (&param_23), (&param_24), (&param_25));
                let _e174 = (*limit_2);
                phi_2281_ = (_e173 < _e174);
            }
            let _e177 = phi_2281_;
            if _e177 {
                return false;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e178 = i;
            i = (_e178 + bitcast<u32>(1i));
        }
    }
    let _e181 = (*start_1);
    param_26 = _e181;
    let _e182 = (*d_2);
    param_27 = _e182;
    let _e183 = (*limit_2);
    param_28 = _e183;
    let _e184 = (*eps);
    param_29 = _e184;
    param_30 = true;
    let _e185 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_26), (&param_27), (&param_28), (&param_29), (&param_30), (&param_31));
    let _e186 = param_31;
    t_2 = _e186;
    let _e188 = sdfUnknown;
    return ((_e185 < 0i) && !(_e188));
}

fn infiniteBits_u0028_f1_u003b(x: ptr<function, f32>) -> bool {
    let _e115 = (*x);
    return ((bitcast<u32>(_e115) & 2147483647u) == 2139095040u);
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
    var phi_2332_: bool;
    var phi_2340_: bool;

    let _e130 = unnamed.originBias[3u];
    eps_1 = (_e130 * 0.004f);
    let _e132 = (*p_3);
    let _e133 = (*n_1);
    let _e134 = eps_1;
    start_2 = (_e132 + (_e133 * (3f * _e134)));
    let _e138 = (*target_);
    let _e139 = start_2;
    delta = (_e138 - _e139);
    let _e141 = delta;
    r = length(_e141);
    let _e143 = eps_1;
    let _e144 = (_e143 > 0f);
    phi_2332_ = _e144;
    if _e144 {
        let _e145 = r;
        let _e146 = eps_1;
        phi_2332_ = (_e145 > (2f * _e146));
    }
    let _e150 = phi_2332_;
    let _e151 = !(_e150);
    phi_2340_ = _e151;
    if !(_e151) {
        let _e153 = r;
        param_32 = _e153;
        let _e154 = infiniteBits_u0028_f1_u003b((&param_32));
        phi_2340_ = _e154;
    }
    let _e156 = phi_2340_;
    if _e156 {
        return false;
    }
    let _e157 = delta;
    let _e158 = r;
    let _e161 = r;
    let _e162 = eps_1;
    let _e164 = (*source_1);
    param_33 = _e164;
    let _e165 = start_2;
    param_34 = _e165;
    param_35 = (_e157 / vec3(_e158));
    param_36 = (_e161 - _e162);
    let _e166 = eps_1;
    param_37 = _e166;
    let _e167 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_33), (&param_34), (&param_35), (&param_36), (&param_37));
    return _e167;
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
    let _e133 = (*center);
    let _e134 = (*u_2);
    let _e136 = (*vEdge);
    previous = ((_e133 - _e134) + _e136);
    let _e138 = previous;
    let _e139 = (*n_2);
    prevCos = dot(_e138, _e139);
    i_1 = 0i;
    loop {
        let _e141 = i_1;
        if (_e141 < 4i) {
            let _e143 = (*center);
            let _e144 = i_1;
            indexable = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e147 = indexable[_e144][0u];
            let _e148 = (*u_2);
            let _e151 = i_1;
            indexable_1 = array<vec2<f32>, 4>(vec2<f32>(-1f, -1f), vec2<f32>(1f, -1f), vec2<f32>(1f, 1f), vec2<f32>(-1f, 1f));
            let _e154 = indexable_1[_e151][1u];
            let _e155 = (*vEdge);
            v_6 = ((_e143 + (_e148 * _e147)) + (_e155 * _e154));
            let _e158 = v_6;
            let _e159 = (*n_2);
            c_1 = dot(_e158, _e159);
            let _e161 = prevCos;
            let _e163 = c_1;
            if ((_e161 > 0f) != (_e163 > 0f)) {
                let _e166 = count;
                count = (_e166 + 1i);
                let _e168 = previous;
                let _e169 = v_6;
                let _e170 = prevCos;
                let _e171 = prevCos;
                let _e172 = c_1;
                clipped[_e166] = normalize(mix(_e168, _e169, vec3((_e170 / (_e171 - _e172)))));
            }
            let _e179 = c_1;
            if (_e179 > 0f) {
                let _e181 = count;
                count = (_e181 + 1i);
                let _e183 = v_6;
                clipped[_e181] = normalize(_e183);
            }
            let _e186 = v_6;
            previous = _e186;
            let _e187 = c_1;
            prevCos = _e187;
            continue;
        } else {
            break;
        }
        continuing {
            let _e188 = i_1;
            i_1 = (_e188 + 1i);
        }
    }
    let _e190 = count;
    if (_e190 < 3i) {
        return 0f;
    }
    let _e192 = count;
    let _e195 = clipped[(_e192 - 1i)];
    a_2 = _e195;
    sum = 0f;
    i_2 = 0i;
    loop {
        let _e196 = i_2;
        let _e197 = count;
        if (_e196 < _e197) {
            let _e199 = i_2;
            let _e201 = clipped[_e199];
            b_1 = _e201;
            let _e202 = a_2;
            let _e203 = b_1;
            axis = cross(_e202, _e203);
            let _e205 = axis;
            sine = length(_e205);
            let _e207 = sine;
            if (_e207 > 0f) {
                let _e209 = (*n_2);
                let _e210 = axis;
                let _e212 = sine;
                let _e213 = a_2;
                let _e214 = b_1;
                let _e218 = sine;
                let _e220 = sum;
                sum = (_e220 + ((dot(_e209, _e210) * atan2(_e212, dot(_e213, _e214))) / _e218));
            }
            let _e222 = b_1;
            a_2 = _e222;
            continue;
        } else {
            break;
        }
        continuing {
            let _e223 = i_2;
            i_2 = (_e223 + 1i);
        }
    }
    let _e225 = sum;
    return clamp((abs(_e225) / 6.2831855f), 0f, 1f);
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
    var phi_2735_: bool;

    let _e141 = (*source_2);
    let _e144 = unnamed.panels[_e141];
    light_1.center = _e144.center;
    light_1.u = _e144.u;
    light_1.v = _e144.v;
    light_1.radiance = _e144.radiance;
    let _e154 = light_1.u;
    u_3 = (_e154.xyz / vec3(4f));
    let _e159 = light_1.v;
    v_7 = (_e159.xyz / vec3(4f));
    let _e163 = u_3;
    let _e164 = v_7;
    let _e168 = light_1.center;
    let _e170 = (*p_4);
    let _e176 = unnamed.originBias[3u];
    if (abs(dot(normalize(cross(_e163, _e164)), (_e168.xyz - _e170))) < (_e176 * 0.00004f)) {
        return vec3<f32>(0f, 0f, 0f);
    }
    total = vec3<f32>(0f, 0f, 0f);
    y = 0i;
    loop {
        let _e179 = y;
        if (_e179 < 4i) {
            x_1 = 0i;
            loop {
                let _e181 = x_1;
                if (_e181 < 4i) {
                    let _e184 = light_1.center;
                    let _e186 = x_1;
                    let _e190 = u_3;
                    let _e193 = y;
                    let _e197 = v_7;
                    target_1 = ((_e184.xyz + (_e190 * f32(((2i * _e186) - 3i)))) + (_e197 * f32(((2i * _e193) - 3i))));
                    let _e200 = target_1;
                    let _e201 = (*p_4);
                    param_38 = (_e200 - _e201);
                    let _e203 = u_3;
                    param_39 = _e203;
                    let _e204 = v_7;
                    param_40 = _e204;
                    let _e205 = (*n_3);
                    param_41 = _e205;
                    let _e206 = tileWeight_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_38), (&param_39), (&param_40), (&param_41));
                    weight = _e206;
                    let _e207 = weight;
                    let _e208 = (_e207 > 0f);
                    phi_2735_ = _e208;
                    if _e208 {
                        let _e209 = (*source_2);
                        param_42 = _e209;
                        let _e210 = (*p_4);
                        param_43 = _e210;
                        let _e211 = (*n_3);
                        param_44 = _e211;
                        let _e212 = target_1;
                        param_45 = _e212;
                        let _e213 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_42), (&param_43), (&param_44), (&param_45));
                        phi_2735_ = _e213;
                    }
                    let _e215 = phi_2735_;
                    if _e215 {
                        let _e216 = weight;
                        let _e217 = target_1;
                        let _e218 = (*p_4);
                        let _e221 = (*material_1);
                        param_46 = _e221;
                        let _e222 = (*roughnessTag_1);
                        param_47 = _e222;
                        let _e223 = (*n_3);
                        param_48 = _e223;
                        let _e224 = (*view);
                        param_49 = _e224;
                        param_50 = normalize((_e217 - _e218));
                        let _e225 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_46), (&param_47), (&param_48), (&param_49), (&param_50));
                        let _e227 = total;
                        total = (_e227 + (_e225 * _e216));
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e229 = x_1;
                    x_1 = (_e229 + 1i);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e231 = y;
            y = (_e231 + 1i);
        }
    }
    let _e233 = total;
    return _e233;
}

fn rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b(light_2: ptr<function, Panel>, p_5: ptr<function, vec3<f32>>) -> f32 {
    var u_4: vec3<f32>;
    var v_8: vec3<f32>;
    var q_2: vec3<f32>;
    var nearest: vec3<f32>;
    var radial: f32;
    var window: f32;

    let _e124 = (*light_2).center[3u];
    if (_e124 == 0f) {
        return 1f;
    }
    let _e127 = (*light_2).u;
    u_4 = _e127.xyz;
    let _e130 = (*light_2).v;
    v_8 = _e130.xyz;
    let _e132 = (*p_5);
    let _e134 = (*light_2).center;
    q_2 = (_e132 - _e134.xyz);
    let _e137 = q_2;
    let _e138 = u_4;
    let _e139 = v_8;
    if (dot(_e137, cross(_e138, _e139)) <= 0f) {
        return 0f;
    }
    let _e143 = q_2;
    let _e144 = u_4;
    let _e145 = q_2;
    let _e146 = u_4;
    let _e148 = u_4;
    let _e149 = u_4;
    let _e155 = v_8;
    let _e156 = q_2;
    let _e157 = v_8;
    let _e159 = v_8;
    let _e160 = v_8;
    nearest = ((_e143 - (_e144 * clamp((dot(_e145, _e146) / dot(_e148, _e149)), -1f, 1f))) - (_e155 * clamp((dot(_e156, _e157) / dot(_e159, _e160)), -1f, 1f)));
    let _e166 = nearest;
    let _e167 = nearest;
    let _e171 = (*light_2).center[3u];
    let _e174 = (*light_2).center[3u];
    radial = (dot(_e166, _e167) / (_e171 * _e174));
    let _e177 = radial;
    let _e178 = radial;
    window = max(0f, (1f - (_e177 * _e178)));
    let _e182 = window;
    let _e183 = window;
    return (_e182 * _e183);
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
    var phi_3369_: bool;

    let _e151 = (*source_3);
    let _e154 = unnamed.panels[_e151];
    panel.center = _e154.center;
    panel.u = _e154.u;
    panel.v = _e154.v;
    panel.radiance = _e154.radiance;
    let _e163 = panel;
    param_51 = _e163;
    let _e164 = (*p_6);
    param_52 = _e164;
    let _e165 = rectWindow_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b((&param_51), (&param_52));
    window_1 = _e165;
    let _e166 = window_1;
    if (_e166 == 0f) {
        return vec3<f32>(0f, 0f, 0f);
    }
    let _e169 = panel.u;
    u_5 = _e169.xyz;
    let _e172 = panel.v;
    v_9 = _e172.xyz;
    let _e175 = panel.center;
    center_1 = _e175.xyz;
    let _e177 = (*p_6);
    let _e178 = center_1;
    q_3 = (_e177 - _e178);
    let _e180 = q_3;
    let _e181 = u_5;
    let _e182 = q_3;
    let _e183 = u_5;
    let _e185 = u_5;
    let _e186 = u_5;
    let _e192 = v_9;
    let _e193 = q_3;
    let _e194 = v_9;
    let _e196 = v_9;
    let _e197 = v_9;
    nearest_1 = ((_e180 - (_e181 * clamp((dot(_e182, _e183) / dot(_e185, _e186)), -1f, 1f))) - (_e192 * clamp((dot(_e193, _e194) / dot(_e196, _e197)), -1f, 1f)));
    let _e203 = nearest_1;
    let _e204 = nearest_1;
    let _e206 = u_5;
    let _e207 = u_5;
    let _e209 = v_9;
    let _e210 = v_9;
    if (dot(_e203, _e204) < max(dot(_e206, _e207), dot(_e209, _e210))) {
        let _e214 = window_1;
        let _e215 = (*source_3);
        param_53 = _e215;
        let _e216 = (*p_6);
        param_54 = _e216;
        let _e217 = (*n_4);
        param_55 = _e217;
        let _e218 = (*view_1);
        param_56 = _e218;
        let _e219 = (*material_2);
        param_57 = _e219;
        let _e220 = (*roughnessTag_2);
        param_58 = _e220;
        let _e221 = integratePanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_53), (&param_54), (&param_55), (&param_56), (&param_57), (&param_58));
        return (_e221 * _e214);
    }
    let _e223 = center_1;
    let _e225 = (*random)[0u];
    let _e228 = u_5;
    let _e232 = (*random)[1u];
    let _e235 = v_9;
    target_2 = ((_e223 + (_e228 * ((2f * _e225) - 1f))) + (_e235 * ((2f * _e232) - 1f)));
    let _e238 = target_2;
    let _e239 = (*p_6);
    delta_1 = (_e238 - _e239);
    let _e241 = delta_1;
    let _e242 = delta_1;
    r2_1 = dot(_e241, _e242);
    let _e244 = delta_1;
    let _e245 = r2_1;
    l_1 = (_e244 * inverseSqrt(_e245));
    let _e248 = (*n_4);
    let _e249 = l_1;
    let _e253 = l_1;
    let _e254 = u_5;
    let _e255 = v_9;
    let _e260 = r2_1;
    weight_1 = (((4f * max(dot(_e248, _e249), 0f)) * abs(dot(_e253, cross(_e254, _e255)))) / (3.1415927f * _e260));
    let _e263 = weight_1;
    let _e264 = (_e263 > 0f);
    phi_3369_ = _e264;
    if _e264 {
        let _e265 = (*source_3);
        param_59 = _e265;
        let _e266 = (*p_6);
        param_60 = _e266;
        let _e267 = (*n_4);
        param_61 = _e267;
        let _e268 = target_2;
        param_62 = _e268;
        let _e269 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_59), (&param_60), (&param_61), (&param_62));
        phi_3369_ = _e269;
    }
    let _e271 = phi_3369_;
    if _e271 {
        let _e272 = window_1;
        let _e273 = weight_1;
        let _e275 = (*material_2);
        param_63 = _e275;
        let _e276 = (*roughnessTag_2);
        param_64 = _e276;
        let _e277 = (*n_4);
        param_65 = _e277;
        let _e278 = (*view_1);
        param_66 = _e278;
        let _e279 = l_1;
        param_67 = _e279;
        let _e280 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_63), (&param_64), (&param_65), (&param_66), (&param_67));
        local_5 = (_e280 * (_e272 * _e273));
    } else {
        local_5 = vec3<f32>(0f, 0f, 0f);
    }
    let _e282 = local_5;
    return _e282;
}

fn hash_u0028_u1_u003b(v_10: ptr<function, u32>) -> u32 {
    let _e115 = (*v_10);
    let _e118 = (*v_10);
    (*v_10) = (_e118 ^ (_e115 >> bitcast<u32>(16i)));
    let _e120 = (*v_10);
    (*v_10) = (_e120 * 2146121005u);
    let _e122 = (*v_10);
    let _e125 = (*v_10);
    (*v_10) = (_e125 ^ (_e122 >> bitcast<u32>(15i)));
    let _e127 = (*v_10);
    (*v_10) = (_e127 * 2221713035u);
    let _e129 = (*v_10);
    let _e130 = (*v_10);
    return (_e129 ^ (_e130 >> bitcast<u32>(16i)));
}

fn rand_u0028_u1_u003b(v_11: ptr<function, u32>) -> f32 {
    var param_68: u32;

    let _e116 = (*v_11);
    param_68 = _e116;
    let _e117 = hash_u0028_u1_u003b((&param_68));
    return (f32((_e117 >> bitcast<u32>(8i))) * 0.000000059604645f);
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
    var phi_2868_: bool;
    var phi_2889_: bool;
    var phi_2965_: bool;
    var phi_3027_: bool;
    var phi_3040_: bool;

    result = vec3<f32>(0f, 0f, 0f);
    let _e152 = unnamed.sunDirection;
    l_2 = _e152.xyz;
    let _e154 = (*n_5);
    let _e155 = l_2;
    nl_1 = dot(_e154, _e155);
    let _e159 = unnamed.originBias[3u];
    eps_2 = (_e159 * 0.004f);
    let _e162 = unnamed.sunLuxCount;
    let _e166 = nl_1;
    let _e168 = (any((_e162.xyz > vec3<f32>(0f, 0f, 0f))) && (_e166 > 0f));
    phi_2868_ = _e168;
    if _e168 {
        let _e169 = l_2;
        let _e170 = l_2;
        phi_2868_ = (abs((dot(_e169, _e170) - 1f)) < 0.001f);
    }
    let _e176 = phi_2868_;
    let _e177 = eps_2;
    let _e179 = (_e176 && (_e177 > 0f));
    phi_2889_ = _e179;
    if _e179 {
        let _e180 = (*p_7);
        let _e181 = (*n_5);
        let _e182 = eps_2;
        param_69 = 8u;
        param_70 = (_e180 + (_e181 * (3f * _e182)));
        let _e186 = l_2;
        param_71 = _e186;
        param_72 = 0x1.fffffep+127f;
        let _e187 = eps_2;
        param_73 = _e187;
        let _e188 = visibleRay_u0028_u1_u003b_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b((&param_69), (&param_70), (&param_71), (&param_72), (&param_73));
        phi_2889_ = _e188;
    }
    let _e190 = phi_2889_;
    if _e190 {
        let _e192 = unnamed.sunLuxCount;
        let _e194 = nl_1;
        let _e197 = (*material_3);
        param_74 = _e197;
        let _e198 = (*roughnessTag_3);
        param_75 = _e198;
        let _e199 = (*n_5);
        param_76 = _e199;
        let _e200 = (*view_2);
        param_77 = _e200;
        let _e201 = l_2;
        param_78 = _e201;
        let _e202 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_74), (&param_75), (&param_76), (&param_77), (&param_78));
        let _e204 = result;
        result = (_e204 + ((_e192.xyz * (_e194 / 3.1415927f)) * _e202));
    }
    let _e208 = unnamed.sunLuxCount[3u];
    let _e210 = panelCount_u0028_();
    count_1 = min(bitcast<u32>(_e208), (8u - _e210));
    i_3 = 0u;
    loop {
        let _e213 = i_3;
        let _e214 = count_1;
        if (_e213 < _e214) {
            let _e216 = i_3;
            let _e220 = unnamed.panels[(7u - _e216)];
            light_3.center = _e220.center;
            light_3.u = _e220.u;
            light_3.v = _e220.v;
            light_3.radiance = _e220.radiance;
            let _e230 = light_3.center;
            let _e232 = (*p_7);
            delta_2 = (_e230.xyz - _e232);
            let _e234 = delta_2;
            let _e235 = delta_2;
            r2_2 = dot(_e234, _e235);
            let _e239 = light_3.center[3u];
            radius_1 = _e239;
            let _e240 = r2_2;
            let _e241 = (_e240 > 0f);
            phi_2965_ = _e241;
            if _e241 {
                let _e242 = r2_2;
                let _e243 = radius_1;
                let _e244 = radius_1;
                phi_2965_ = (_e242 < (_e243 * _e244));
            }
            let _e248 = phi_2965_;
            if !(_e248) {
                continue;
            }
            let _e250 = delta_2;
            let _e251 = r2_2;
            l_2 = (_e250 * inverseSqrt(_e251));
            let _e254 = (*n_5);
            let _e255 = l_2;
            nl_1 = max(dot(_e254, _e255), 0f);
            let _e258 = r2_2;
            let _e259 = radius_1;
            let _e260 = radius_1;
            radial_1 = (_e258 / (_e259 * _e260));
            let _e263 = radial_1;
            let _e264 = radial_1;
            window_2 = (1f - (_e263 * _e264));
            let _e267 = nl_1;
            let _e268 = window_2;
            let _e270 = window_2;
            let _e272 = r2_2;
            weight_2 = (((_e267 * _e268) * _e270) / (3.1415927f * max(_e272, 0.01f)));
            let _e278 = light_3.v[1u];
            if (_e278 != 0f) {
                let _e282 = light_3.v[0u];
                let _e285 = light_3.u[3u];
                let _e286 = l_2;
                let _e289 = light_3.u;
                let _e293 = weight_2;
                weight_2 = (_e293 * smoothstep(_e282, _e285, dot(-(_e286), _e289.xyz)));
            }
            let _e295 = weight_2;
            let _e296 = (_e295 > 0f);
            phi_3027_ = _e296;
            if _e296 {
                let _e298 = light_3.radiance;
                phi_3027_ = any((_e298.xyz > vec3<f32>(0f, 0f, 0f)));
            }
            let _e303 = phi_3027_;
            phi_3040_ = _e303;
            if _e303 {
                param_79 = 8u;
                let _e304 = (*p_7);
                param_80 = _e304;
                let _e305 = (*n_5);
                param_81 = _e305;
                let _e307 = light_3.center;
                param_82 = _e307.xyz;
                let _e309 = panelVisible_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_79), (&param_80), (&param_81), (&param_82));
                phi_3040_ = _e309;
            }
            let _e311 = phi_3040_;
            if _e311 {
                let _e313 = light_3.radiance;
                let _e315 = weight_2;
                let _e317 = (*material_3);
                param_83 = _e317;
                let _e318 = (*roughnessTag_3);
                param_84 = _e318;
                let _e319 = (*n_5);
                param_85 = _e319;
                let _e320 = (*view_2);
                param_86 = _e320;
                let _e321 = l_2;
                param_87 = _e321;
                let _e322 = hitResponse_u0028_vf4_u003b_f1_u003b_vf3_u003b_vf3_u003b_vf3_u003b((&param_83), (&param_84), (&param_85), (&param_86), (&param_87));
                let _e324 = result;
                result = (_e324 + ((_e313.xyz * _e315) * _e322));
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e326 = i_3;
            i_3 = (_e326 + bitcast<u32>(1i));
        }
    }
    let _e329 = result;
    return _e329;
}

fn hitAmbient_u0028_() -> vec3<f32> {
    var local_6: vec3<f32>;

    let _e117 = unnamed.sky[3u];
    if (_e117 == 0f) {
        let _e120 = unnamed.sky;
        local_6 = _e120.xyz;
    } else {
        local_6 = vec3<f32>(0f, 0f, 0f);
    }
    let _e122 = local_6;
    return _e122;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e115 = unnamed.counts;
    return clamp(_e115.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s_1: vec3<u32>;

    let _e115 = gridSize_u0028_();
    s_1 = _e115;
    let _e117 = s_1[0u];
    let _e119 = s_1[1u];
    let _e122 = s_1[2u];
    return ((_e117 * _e119) * _e122);
}

fn ring_u0028_u1_u003b(level: ptr<function, u32>) -> vec3<u32> {
    var local_7: vec4<u32>;

    let _e116 = (*level);
    if (_e116 == 0u) {
        let _e119 = unnamed.nearRing;
        local_7 = _e119;
    } else {
        let _e121 = unnamed.farRing;
        local_7 = _e121;
    }
    let _e122 = local_7;
    let _e124 = gridSize_u0028_();
    return (_e122.xyz % _e124);
}

fn physicalSlot_u0028_vu3_u003b_u1_u003b(logical: ptr<function, vec3<u32>>, level_1: ptr<function, u32>) -> u32 {
    var s_2: vec3<u32>;
    var p_8: vec3<u32>;
    var param_88: u32;

    let _e119 = gridSize_u0028_();
    s_2 = _e119;
    let _e122 = unnamed.frame[3u];
    if (_e122 == 0u) {
        let _e125 = (*logical)[0u];
        let _e127 = s_2[0u];
        let _e129 = (*logical)[1u];
        let _e131 = s_2[1u];
        let _e133 = (*logical)[2u];
        return (_e125 + (_e127 * (_e129 + (_e131 * _e133))));
    }
    let _e138 = (*logical);
    let _e139 = (*level_1);
    param_88 = _e139;
    let _e140 = ring_u0028_u1_u003b((&param_88));
    let _e142 = s_2;
    p_8 = ((_e138 + _e140) % _e142);
    let _e144 = (*level_1);
    let _e145 = levelSize_u0028_();
    let _e148 = p_8[0u];
    let _e151 = s_2[0u];
    let _e153 = p_8[1u];
    let _e155 = s_2[1u];
    let _e157 = p_8[2u];
    return (((_e144 * _e145) + _e148) + (_e151 * (_e153 + (_e155 * _e157))));
}

fn nonzeroSign_u0028_vf2_u003b(v_12: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e115 = (*v_12);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e115 >= vec2<f32>(0f, 0f)));
}

fn octEncode_u0028_vf3_u003b(n_6: ptr<function, vec3<f32>>) -> vec2<f32> {
    var local_8: vec2<f32>;
    var param_89: vec2<f32>;

    let _e117 = (*n_6);
    let _e121 = (*n_6);
    (*n_6) = (_e121 / vec3(max(dot(abs(_e117), vec3<f32>(1f, 1f, 1f)), 0.0000000001f)));
    let _e125 = (*n_6)[2u];
    if (_e125 < 0f) {
        let _e127 = (*n_6);
        let _e132 = (*n_6);
        param_89 = _e132.xy;
        let _e134 = nonzeroSign_u0028_vf2_u003b((&param_89));
        local_8 = ((vec2(1f) - abs(_e127.yx)) * _e134);
    } else {
        let _e136 = (*n_6);
        local_8 = _e136.xy;
    }
    let _e138 = local_8;
    return _e138;
}

fn octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b(n_7: ptr<function, vec3<f32>>, size_1: ptr<function, u32>, ids: ptr<function, vec4<u32>>, weights: ptr<function, vec4<f32>>) {
    var p_9: vec2<f32>;
    var param_90: vec3<f32>;
    var lo_1: vec2<u32>;
    var f_1: vec2<f32>;
    var stride: u32;

    let _e123 = (*n_7);
    param_90 = _e123;
    let _e124 = octEncode_u0028_vf3_u003b((&param_90));
    let _e128 = (*size_1);
    p_9 = ((((_e124 * 0.5f) + vec2(0.5f)) * f32(_e128)) + vec2(0.5f));
    let _e133 = p_9;
    lo_1 = vec2<u32>(_e133);
    let _e135 = p_9;
    f_1 = fract(_e135);
    let _e137 = (*size_1);
    stride = (_e137 + 2u);
    let _e140 = lo_1[0u];
    let _e141 = stride;
    let _e143 = lo_1[1u];
    let _e146 = stride;
    let _e147 = stride;
    (*ids) = (vec4((_e140 + (_e141 * _e143))) + vec4<u32>(0u, 1u, _e146, (_e147 + 1u)));
    let _e153 = f_1[0u];
    let _e156 = f_1[1u];
    let _e160 = f_1[0u];
    let _e162 = f_1[1u];
    let _e166 = f_1[0u];
    let _e169 = f_1[1u];
    let _e172 = f_1[0u];
    let _e174 = f_1[1u];
    (*weights) = vec4<f32>(((1f - _e153) * (1f - _e156)), (_e160 * (1f - _e162)), ((1f - _e166) * _e169), (_e172 * _e174));
    return;
}

fn nanBits_u0028_vf4_u003b(v_13: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e115 = (*v_13);
    return ((bitcast<vec4<u32>>(_e115) & vec4(2147483647u)) > vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn infiniteBits_u0028_vf4_u003b(v_14: ptr<function, vec4<f32>>) -> vec4<bool> {
    let _e115 = (*v_14);
    return ((bitcast<vec4<u32>>(_e115) & vec4(2147483647u)) == vec4<u32>(2139095040u, 2139095040u, 2139095040u, 2139095040u));
}

fn validGrid_u0028_() -> bool {
    var param_91: vec4<f32>;
    var param_92: vec4<f32>;
    var param_93: vec4<f32>;
    var phi_626_: bool;
    var phi_632_: bool;
    var phi_641_: bool;
    var phi_650_: bool;
    var phi_660_: bool;

    let _e118 = unnamed.stepLimit;
    let _e120 = all((_e118 > vec4<f32>(0f, 0f, 0f, 0f)));
    phi_626_ = _e120;
    if _e120 {
        let _e122 = unnamed.stepLimit;
        param_91 = _e122;
        let _e123 = infiniteBits_u0028_vf4_u003b((&param_91));
        phi_626_ = !(any(_e123));
    }
    let _e127 = phi_626_;
    phi_632_ = _e127;
    if _e127 {
        let _e130 = unnamed.originBias[3u];
        phi_632_ = (_e130 > 0f);
    }
    let _e133 = phi_632_;
    phi_641_ = _e133;
    if _e133 {
        let _e135 = unnamed.originBias;
        param_92 = _e135;
        let _e136 = nanBits_u0028_vf4_u003b((&param_92));
        phi_641_ = !(any(_e136));
    }
    let _e140 = phi_641_;
    phi_650_ = _e140;
    if _e140 {
        let _e142 = unnamed.originBias;
        param_93 = _e142;
        let _e143 = infiniteBits_u0028_vf4_u003b((&param_93));
        phi_650_ = !(any(_e143));
    }
    let _e147 = phi_650_;
    phi_660_ = _e147;
    if _e147 {
        let _e150 = unnamed.stepLimit[3u];
        let _e153 = unnamed.originBias[3u];
        phi_660_ = (_e150 > (_e153 * 0.004f));
    }
    let _e157 = phi_660_;
    return _e157;
}

fn levelStep_u0028_u1_u003b(level_2: ptr<function, u32>) -> vec4<f32> {
    var local_9: vec4<f32>;

    let _e116 = (*level_2);
    if (_e116 == 0u) {
        let _e119 = unnamed.stepLimit;
        local_9 = _e119;
    } else {
        let _e121 = unnamed.farStepLimit;
        local_9 = _e121;
    }
    let _e122 = local_9;
    return _e122;
}

fn levelOrigin_u0028_u1_u003b(level_3: ptr<function, u32>) -> vec4<f32> {
    var local_10: vec4<f32>;

    let _e116 = (*level_3);
    if (_e116 == 0u) {
        let _e119 = unnamed.originBias;
        local_10 = _e119;
    } else {
        let _e121 = unnamed.farOriginBias;
        local_10 = _e121;
    }
    let _e122 = local_10;
    return _e122;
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
    var phi_684_: bool;
    var phi_692_: bool;
    var phi_700_: bool;
    var phi_736_: bool;
    var phi_756_: bool;

    let _e173 = (*level_4);
    param_94 = _e173;
    let _e174 = levelOrigin_u0028_u1_u003b((&param_94));
    origin_1 = _e174;
    let _e175 = (*level_4);
    param_95 = _e175;
    let _e176 = levelStep_u0028_u1_u003b((&param_95));
    stepM = _e176;
    (*edge) = 0f;
    indirect = vec3<f32>(0f, 0f, 0f);
    weightSum = 0f;
    let _e177 = (*p_10);
    param_96 = _e177;
    let _e178 = nanBits_u0028_vf3_u003b((&param_96));
    let _e179 = any(_e178);
    phi_684_ = _e179;
    if !(_e179) {
        let _e181 = (*p_10);
        param_97 = _e181;
        let _e182 = infiniteBits_u0028_vf3_u003b((&param_97));
        phi_684_ = any(_e182);
    }
    let _e185 = phi_684_;
    phi_692_ = _e185;
    if !(_e185) {
        let _e187 = (*n_8);
        param_98 = _e187;
        let _e188 = nanBits_u0028_vf3_u003b((&param_98));
        phi_692_ = any(_e188);
    }
    let _e191 = phi_692_;
    phi_700_ = _e191;
    if !(_e191) {
        let _e193 = (*n_8);
        param_99 = _e193;
        let _e194 = infiniteBits_u0028_vf3_u003b((&param_99));
        phi_700_ = any(_e194);
    }
    let _e197 = phi_700_;
    if _e197 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e198 = gridSize_u0028_();
    size_2 = _e198;
    let _e199 = (*p_10);
    let _e200 = origin_1;
    local_11 = (_e199 - _e200.xyz);
    let _e203 = stepM;
    let _e206 = origin_1;
    tolerance = max((_e203.xyz * 0.00001f), (abs(_e206.xyz) * 0.00000024f));
    let _e211 = validGrid_u0028_();
    let _e212 = !(_e211);
    phi_736_ = _e212;
    if !(_e212) {
        let _e214 = local_11;
        let _e216 = origin_1[3u];
        let _e219 = tolerance;
        phi_736_ = any((_e214 < (vec3(-(_e216)) - _e219)));
    }
    let _e224 = phi_736_;
    phi_756_ = _e224;
    if !(_e224) {
        let _e226 = local_11;
        let _e227 = stepM;
        let _e229 = size_2;
        let _e235 = origin_1[3u];
        let _e238 = tolerance;
        phi_756_ = any((_e226 > (((_e227.xyz * vec3<f32>((_e229 - vec3(1u)))) + vec3(_e235)) + _e238)));
    }
    let _e243 = phi_756_;
    if _e243 {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e244 = local_11;
    let _e246 = origin_1[3u];
    let _e249 = stepM;
    let _e251 = size_2;
    let _e257 = origin_1[3u];
    let _e260 = local_11;
    let _e263 = stepM;
    boundary_1 = (min((_e244 + vec3(_e246)), (((_e249.xyz * vec3<f32>((_e251 - vec3(1u)))) + vec3(_e257)) - _e260)) / _e263.xyz);
    let _e267 = boundary_1[0u];
    let _e269 = boundary_1[1u];
    let _e271 = boundary_1[2u];
    (*edge) = clamp(min(_e267, min(_e269, _e271)), 0f, 1f);
    let _e275 = local_11;
    let _e276 = (*surfaceBias);
    let _e278 = origin_1[3u];
    biased = (_e275 + (_e276 * _e278));
    let _e281 = biased;
    let _e282 = stepM;
    let _e285 = size_2;
    cell_1 = clamp((_e281 / _e282.xyz), vec3<f32>(0f, 0f, 0f), vec3<f32>((_e285 - vec3(1u))));
    let _e290 = cell_1;
    let _e292 = size_2;
    base = min(vec3<i32>(_e290), bitcast<vec3<i32>>((_e292 - vec3(2u))));
    let _e297 = cell_1;
    let _e298 = base;
    f_2 = (_e297 - vec3<f32>(_e298));
    let _e301 = (*n_8);
    param_100 = _e301;
    param_101 = 6u;
    octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_100), (&param_101), (&param_102), (&param_103));
    let _e302 = param_102;
    lightIds = _e302;
    let _e303 = param_103;
    lightWeights = _e303;
    i_4 = 0u;
    loop {
        let _e304 = i_4;
        if (_e304 < 8u) {
            let _e306 = i_4;
            let _e309 = i_4;
            let _e314 = i_4;
            offset = vec3<i32>(bitcast<i32>((_e306 & 1u)), bitcast<i32>(((_e309 >> bitcast<u32>(1u)) & 1u)), bitcast<i32>((_e314 >> bitcast<u32>(2u))));
            let _e319 = base;
            let _e320 = offset;
            ijk = (_e319 + _e320);
            let _e322 = ijk;
            param_104 = bitcast<vec3<u32>>(_e322);
            let _e324 = (*level_4);
            param_105 = _e324;
            let _e325 = physicalSlot_u0028_vu3_u003b_u1_u003b((&param_104), (&param_105));
            probe = min(_e325, ((bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u) - 1u));
            let _e333 = probe;
            start_3 = (_e333 * 321u);
            let _e335 = start_3;
            let _e339 = unnamed_1.atlas[(_e335 + 320u)];
            data = _e339;
            let _e341 = data[3u];
            if (_e341 <= 0f) {
                continue;
            }
            let _e343 = ijk;
            let _e345 = stepM;
            let _e348 = data;
            probeLocal = ((vec3<f32>(_e343) * _e345.xyz) + _e348.xyz);
            let _e351 = biased;
            let _e352 = probeLocal;
            delta_3 = (_e351 - _e352);
            let _e354 = delta_3;
            distanceToProbe = length(_e354);
            let _e356 = delta_3;
            let _e357 = distanceToProbe;
            dir = (_e356 / vec3(max(_e357, 0.0000001f)));
            let _e361 = dir;
            param_106 = _e361;
            param_107 = 14u;
            octWeights_u0028_vf3_u003b_u1_u003b_vu4_u003b_vf4_u003b((&param_106), (&param_107), (&param_108), (&param_109));
            let _e362 = param_108;
            visIds = _e362;
            let _e363 = param_109;
            visWeights = _e363;
            moments = vec2<f32>(0f, 0f);
            bounce = vec3<f32>(0f, 0f, 0f);
            j_2 = 0u;
            loop {
                let _e364 = j_2;
                if (_e364 < 4u) {
                    let _e366 = j_2;
                    let _e368 = visWeights[_e366];
                    let _e369 = start_3;
                    let _e371 = j_2;
                    let _e373 = visIds[_e371];
                    let _e377 = unnamed_1.atlas[((_e369 + 64u) + _e373)];
                    let _e381 = moments;
                    moments = (_e381 + ((_e377.xy * 2f) * _e368));
                    let _e383 = j_2;
                    let _e385 = lightWeights[_e383];
                    let _e386 = start_3;
                    let _e387 = j_2;
                    let _e389 = lightIds[_e387];
                    let _e393 = unnamed_1.atlas[(_e386 + _e389)];
                    let _e396 = bounce;
                    bounce = (_e396 + (_e393.xyz * _e385));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e398 = j_2;
                    j_2 = (_e398 + bitcast<u32>(1i));
                }
            }
            let _e402 = moments[1u];
            let _e404 = moments[0u];
            let _e406 = moments[0u];
            variance = abs((_e402 - (_e404 * _e406)));
            let _e410 = distanceToProbe;
            let _e412 = moments[0u];
            beyond = max(0f, (_e410 - _e412));
            let _e415 = beyond;
            if (_e415 == 0f) {
                local_12 = 1f;
            } else {
                let _e417 = variance;
                let _e418 = variance;
                let _e419 = beyond;
                let _e420 = beyond;
                local_12 = pow((_e417 / (_e418 + (_e419 * _e420))), 3f);
            }
            let _e425 = local_12;
            visibility_1 = _e425;
            let _e426 = f_2;
            let _e429 = f_2;
            let _e430 = offset;
            trilinear = max(vec3<f32>(0.001f, 0.001f, 0.001f), mix((vec3(1f) - _e426), _e429, vec3<f32>(_e430)));
            let _e434 = probeLocal;
            let _e435 = local_11;
            toProbe = (_e434 - _e435);
            let _e437 = toProbe;
            let _e438 = toProbe;
            let _e443 = (*n_8);
            wrap = (0.5f + (0.5f * dot((_e437 / vec3(max(length(_e438), 0.00000001f))), _e443)));
            let _e447 = wrap;
            let _e448 = wrap;
            let _e451 = visibility_1;
            w_1 = max(0.000001f, (((_e447 * _e448) + 0.2f) * max(0.05f, _e451)));
            let _e455 = w_1;
            if (_e455 < 0.2f) {
                let _e457 = w_1;
                let _e458 = w_1;
                let _e461 = w_1;
                w_1 = (_e461 * ((_e457 * _e458) * 25f));
            }
            let _e464 = trilinear[0u];
            let _e466 = trilinear[1u];
            let _e469 = trilinear[2u];
            let _e471 = w_1;
            w_1 = (_e471 * ((_e464 * _e466) * _e469));
            let _e473 = w_1;
            let _e474 = bounce;
            let _e478 = indirect;
            indirect = (_e478 + (pow(max(_e474, vec3<f32>(0f, 0f, 0f)), vec3<f32>(2.5f, 2.5f, 2.5f)) * _e473));
            let _e480 = w_1;
            let _e481 = weightSum;
            weightSum = (_e481 + _e480);
            continue;
        } else {
            break;
        }
        continuing {
            let _e483 = i_4;
            i_4 = (_e483 + bitcast<u32>(1i));
        }
    }
    let _e486 = weightSum;
    if (_e486 <= 0f) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e488 = indirect;
    let _e489 = weightSum;
    mean = (_e488 / vec3(_e489));
    let _e492 = mean;
    let _e494 = mean;
    let _e495 = ((_e492 * 2f) * _e494);
    return vec4<f32>(_e495.x, _e495.y, _e495.z, 1f);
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

    let _e132 = (*p_11);
    param_110 = _e132;
    let _e133 = (*n_9);
    param_111 = _e133;
    let _e134 = (*surfaceBias_1);
    param_112 = _e134;
    param_113 = 0u;
    let _e135 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_110), (&param_111), (&param_112), (&param_113), (&param_114));
    let _e136 = param_114;
    edge_1 = _e136;
    nearLight = _e135;
    let _e139 = unnamed.frame[3u];
    let _e140 = (_e139 != 2u);
    phi_1122_ = _e140;
    if !(_e140) {
        let _e143 = nearLight[3u];
        let _e145 = edge_1;
        phi_1122_ = ((_e143 > 0f) && (_e145 >= 1f));
    }
    let _e149 = phi_1122_;
    if _e149 {
        let _e150 = nearLight;
        return _e150.xyz;
    }
    let _e152 = (*p_11);
    param_115 = _e152;
    let _e153 = (*n_9);
    param_116 = _e153;
    let _e154 = (*surfaceBias_1);
    param_117 = _e154;
    param_118 = 1u;
    let _e155 = gatherLevel_u0028_vf3_u003b_vf3_u003b_vf3_u003b_u1_u003b_f1_u003b((&param_115), (&param_116), (&param_117), (&param_118), (&param_119));
    let _e156 = param_119;
    unused = _e156;
    farLight = _e155;
    let _e158 = farLight[3u];
    if (_e158 > 0f) {
        let _e160 = farLight;
        let _e162 = nearLight;
        let _e165 = nearLight[3u];
        let _e166 = edge_1;
        local_13 = mix(_e160.xyz, _e162.xyz, vec3((_e165 * _e166)));
    } else {
        let _e170 = nearLight;
        local_13 = _e170.xyz;
    }
    let _e172 = local_13;
    return _e172;
}

fn skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b(d_3: ptr<function, vec3<f32>>, t_3: ptr<function, f32>, limit_3: ptr<function, f32>) -> vec3<f32> {
    var local_14: vec3<f32>;
    var phi_419_: bool;

    let _e120 = unnamed.sky[3u];
    let _e121 = (_e120 > 0f);
    phi_419_ = _e121;
    if _e121 {
        let _e123 = (*d_3)[1u];
        phi_419_ = (_e123 > 0f);
    }
    let _e126 = phi_419_;
    let _e127 = (*t_3);
    let _e128 = (*limit_3);
    if (_e126 && (_e127 == _e128)) {
        let _e132 = unnamed.sky;
        local_14 = _e132.xyz;
    } else {
        local_14 = vec3<f32>(0f, 0f, 0f);
    }
    let _e134 = local_14;
    return _e134;
}

fn intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b(p_12: ptr<function, vec3<f32>>, d_4: ptr<function, vec3<f32>>, limit_4: ptr<function, f32>, epsilon_1: ptr<function, f32>, distance_1: ptr<function, f32>) -> i32 {
    var param_120: vec3<f32>;
    var param_121: vec3<f32>;
    var param_122: f32;
    var param_123: f32;
    var param_124: bool;
    var param_125: f32;

    let _e125 = (*p_12);
    param_120 = _e125;
    let _e126 = (*d_4);
    param_121 = _e126;
    let _e127 = (*limit_4);
    param_122 = _e127;
    let _e128 = (*epsilon_1);
    param_123 = _e128;
    param_124 = false;
    let _e129 = sdfTrace_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_b1_u003b_f1_u003b((&param_120), (&param_121), (&param_122), (&param_123), (&param_124), (&param_125));
    let _e130 = param_125;
    (*distance_1) = _e130;
    return _e129;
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

    let _e131 = (*index_1);
    let _e135 = (*count_2);
    z = (1f - (((2f * f32(_e131)) + 1f) / f32(_e135)));
    let _e139 = (*index_1);
    angle = (6.2831855f * fract((f32(_e139) * 0.618034f)));
    let _e144 = z;
    let _e145 = z;
    let _e150 = angle;
    let _e152 = angle;
    let _e155 = (vec2<f32>(cos(_e150), sin(_e152)) * sqrt(max(0f, (1f - (_e144 * _e145)))));
    let _e156 = z;
    d_5 = vec3<f32>(_e155.x, _e155.y, _e156);
    let _e160 = (*fixedRay);
    if _e160 {
        let _e161 = d_5;
        return _e161;
    }
    let _e164 = unnamed.frame[0u];
    let _e167 = unnamed.frame[2u];
    param_126 = _e167;
    let _e168 = hash_u0028_u1_u003b((&param_126));
    let _e170 = (*salt);
    param_127 = ((_e164 ^ _e168) ^ _e170);
    let _e172 = hash_u0028_u1_u003b((&param_127));
    seed = _e172;
    let _e173 = seed;
    param_128 = _e173;
    let _e174 = rand_u0028_u1_u003b((&param_128));
    u_6 = _e174;
    let _e175 = seed;
    param_129 = (_e175 + 1u);
    let _e177 = rand_u0028_u1_u003b((&param_129));
    a_3 = (6.2831855f * _e177);
    let _e179 = seed;
    param_130 = (_e179 + 2u);
    let _e181 = rand_u0028_u1_u003b((&param_130));
    b_2 = (6.2831855f * _e181);
    let _e183 = u_6;
    let _e186 = a_3;
    let _e188 = a_3;
    let _e191 = (vec2<f32>(sin(_e186), cos(_e188)) * sqrt((1f - _e183)));
    let _e192 = u_6;
    let _e194 = b_2;
    let _e196 = b_2;
    let _e199 = (vec2<f32>(sin(_e194), cos(_e196)) * sqrt(_e192));
    q_4 = vec4<f32>(_e191.x, _e191.y, _e199.x, _e199.y);
    let _e205 = d_5;
    let _e206 = q_4;
    let _e208 = q_4;
    let _e210 = d_5;
    let _e213 = q_4[3u];
    let _e214 = d_5;
    return normalize((_e205 + (cross(_e206.xyz, (cross(_e208.xyz, _e210) - (_e214 * _e213))) * 2f)));
}

fn gridPosition_u0028_u1_u003b(slot_1: ptr<function, u32>) -> vec3<f32> {
    var level_5: u32;
    var s_3: vec3<u32>;
    var p_13: vec3<u32>;
    var param_131: u32;
    var param_132: u32;
    var param_133: u32;

    let _e121 = (*slot_1);
    let _e122 = levelSize_u0028_();
    level_5 = (_e121 / _e122);
    let _e124 = gridSize_u0028_();
    s_3 = _e124;
    let _e125 = (*slot_1);
    let _e127 = s_3[0u];
    let _e129 = (*slot_1);
    let _e131 = s_3[0u];
    let _e134 = s_3[1u];
    let _e136 = (*slot_1);
    let _e138 = s_3[0u];
    let _e140 = s_3[1u];
    let _e144 = s_3[2u];
    p_13 = vec3<u32>((_e125 % _e127), ((_e129 / _e131) % _e134), ((_e136 / (_e138 * _e140)) % _e144));
    let _e147 = level_5;
    param_131 = _e147;
    let _e148 = levelOrigin_u0028_u1_u003b((&param_131));
    let _e150 = level_5;
    param_132 = _e150;
    let _e151 = levelStep_u0028_u1_u003b((&param_132));
    let _e153 = p_13;
    let _e154 = s_3;
    let _e156 = level_5;
    param_133 = _e156;
    let _e157 = ring_u0028_u1_u003b((&param_133));
    let _e159 = s_3;
    return (_e148.xyz + (_e151.xyz * vec3<f32>((((_e153 + _e154) - _e157) % _e159))));
}

fn traceSample_u0028_u1_u003b(rayIndex: ptr<function, u32>) {
    var lane: u32;
    var probe_1: u32;
    var id_1: u32;
    var fixedRay_1: bool;
    var slots: u32;
    var at: u32;
    var local_15: u32;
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
    var local_16: f32;
    var diffuse: vec3<f32>;
    var hit: vec3<f32>;
    var back: bool;
    var bounce_1: vec3<f32>;
    var local_17: vec3<f32>;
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
    var phi_3461_: bool;
    var phi_3497_: bool;
    var phi_3505_: bool;
    var phi_3516_: bool;
    var phi_3524_: bool;
    var phi_3532_: bool;
    var phi_3552_: bool;
    var phi_3554_: bool;
    var phi_3660_: bool;
    var phi_3679_: bool;

    sdfUnknown = false;
    let _e196 = gl_WorkGroupID_1[0u];
    lane = _e196;
    let _e197 = lane;
    probe_1 = _e197;
    let _e198 = lane;
    let _e200 = (*rayIndex);
    id_1 = ((_e198 * 256u) + _e200);
    let _e202 = (*rayIndex);
    fixedRay_1 = (_e202 < 32u);
    slots = (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.atlas)))) / 321u);
    let _e209 = slots;
    let _e210 = probe_1;
    at = (_e209 + _e210);
    let _e212 = at;
    if (_e212 < bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.plan))))) {
        let _e218 = at;
        let _e221 = unnamed.plan[_e218];
        let _e222 = slots;
        local_15 = min(_e221, (_e222 - 1u));
    } else {
        local_15 = 0u;
    }
    let _e225 = local_15;
    probe_1 = _e225;
    solidAngleWeight = 1f;
    let _e226 = probe_1;
    let _e227 = levelSize_u0028_();
    level_6 = (_e226 / _e227);
    let _e229 = level_6;
    param_134 = _e229;
    let _e230 = levelStep_u0028_u1_u003b((&param_134));
    stepM_1 = _e230;
    let _e231 = probe_1;
    param_135 = _e231;
    let _e232 = gridPosition_u0028_u1_u003b((&param_135));
    pos = _e232;
    let _e233 = probe_1;
    let _e238 = unnamed_1.atlas[((_e233 * 321u) + 320u)];
    data_1 = _e238;
    let _e239 = fixedRay_1;
    let _e240 = !(_e239);
    phi_3461_ = _e240;
    if _e240 {
        let _e242 = data_1[3u];
        phi_3461_ = (_e242 < 0f);
    }
    let _e245 = phi_3461_;
    if _e245 {
        return;
    }
    let _e246 = data_1;
    let _e248 = pos;
    pos = (_e248 + _e246.xyz);
    let _e250 = fixedRay_1;
    if _e250 {
        let _e251 = (*rayIndex);
        param_136 = _e251;
        param_137 = true;
        param_138 = 32u;
        param_139 = 0u;
        let _e252 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_136), (&param_137), (&param_138), (&param_139));
        d_6 = _e252;
    } else {
        let _e253 = (*rayIndex);
        param_140 = (_e253 - 32u);
        param_141 = false;
        param_142 = 224u;
        param_143 = 0u;
        let _e255 = direction_u0028_u1_u003b_b1_u003b_u1_u003b_u1_u003b((&param_140), (&param_141), (&param_142), (&param_143));
        d_6 = _e255;
    }
    let _e256 = validGrid_u0028_();
    let _e257 = !(_e256);
    phi_3497_ = _e257;
    if !(_e257) {
        let _e259 = pos;
        param_144 = _e259;
        let _e260 = nanBits_u0028_vf3_u003b((&param_144));
        phi_3497_ = any(_e260);
    }
    let _e263 = phi_3497_;
    phi_3505_ = _e263;
    if !(_e263) {
        let _e265 = pos;
        param_145 = _e265;
        let _e266 = infiniteBits_u0028_vf3_u003b((&param_145));
        phi_3505_ = any(_e266);
    }
    let _e269 = phi_3505_;
    phi_3516_ = _e269;
    if !(_e269) {
        let _e271 = d_6;
        let _e272 = d_6;
        phi_3516_ = !((abs((dot(_e271, _e272) - 1f)) < 0.001f));
    }
    let _e279 = phi_3516_;
    phi_3524_ = _e279;
    if !(_e279) {
        let _e282 = stepM_1[3u];
        phi_3524_ = !((_e282 > 0f));
    }
    let _e286 = phi_3524_;
    phi_3532_ = _e286;
    if !(_e286) {
        let _e289 = stepM_1[3u];
        param_146 = _e289;
        let _e290 = infiniteBits_u0028_f1_u003b((&param_146));
        phi_3532_ = _e290;
    }
    let _e292 = phi_3532_;
    phi_3554_ = _e292;
    if !(_e292) {
        let _e294 = level_6;
        param_147 = _e294;
        let _e295 = levelOrigin_u0028_u1_u003b((&param_147));
        let _e298 = ((_e295.w * 0.004f) >= 0f);
        phi_3552_ = _e298;
        if _e298 {
            let _e299 = level_6;
            param_148 = _e299;
            let _e300 = levelOrigin_u0028_u1_u003b((&param_148));
            let _e304 = stepM_1[3u];
            phi_3552_ = ((_e300.w * 0.004f) < _e304);
        }
        let _e307 = phi_3552_;
        phi_3554_ = !(_e307);
    }
    let _e310 = phi_3554_;
    if _e310 {
        let _e311 = id_1;
        unnamed_3.rays[_e311].directionDistance = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).directionDistance;
        unnamed_3.rays[_e311].indirect = Ray(vec4<f32>(0f, 1f, 0f, 0f), vec4<f32>(0f, 0f, 0f, 1f)).indirect;
        return;
    }
    let _e318 = level_6;
    param_149 = _e318;
    let _e319 = levelOrigin_u0028_u1_u003b((&param_149));
    let _e322 = pos;
    param_150 = _e322;
    let _e323 = d_6;
    param_151 = _e323;
    let _e325 = stepM_1[3u];
    param_152 = _e325;
    param_153 = (_e319.w * 0.004f);
    let _e326 = intersect_u0028_vf3_u003b_vf3_u003b_f1_u003b_f1_u003b_f1_u003b((&param_150), (&param_151), (&param_152), (&param_153), (&param_154));
    let _e327 = param_154;
    distance_2 = _e327;
    tri = _e326;
    i_5 = 0u;
    loop {
        let _e328 = i_5;
        let _e329 = panelCount_u0028_();
        if (_e328 < _e329) {
            let _e331 = i_5;
            let _e334 = unnamed.panels[_e331];
            param_155.center = _e334.center;
            param_155.u = _e334.u;
            param_155.v = _e334.v;
            param_155.radiance = _e334.radiance;
            let _e343 = pos;
            param_156 = _e343;
            let _e344 = d_6;
            param_157 = _e344;
            let _e345 = distance_2;
            param_158 = _e345;
            let _e346 = panelDistance_u0028_struct_u002d_Panel_u002d_vf4_u002d_vf4_u002d_vf4_u002d_vf41_u003b_vf3_u003b_vf3_u003b_f1_u003b((&param_155), (&param_156), (&param_157), (&param_158));
            t_4 = _e346;
            let _e347 = t_4;
            let _e348 = distance_2;
            if (_e347 < _e348) {
                let _e350 = t_4;
                distance_2 = _e350;
                tri = -1i;
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e351 = i_5;
            i_5 = (_e351 + bitcast<u32>(1i));
        }
    }
    let _e354 = sdfUnknown;
    if _e354 {
        let _e355 = id_1;
        let _e356 = d_6;
        let _e361 = fixedRay_1;
        let _e364 = Ray(vec4<f32>(_e356.x, _e356.y, _e356.z, 0f), vec4<f32>(0f, 0f, 0f, select(0f, -1f, _e361)));
        unnamed_3.rays[_e355].directionDistance = _e364.directionDistance;
        unnamed_3.rays[_e355].indirect = _e364.indirect;
        return;
    }
    let _e371 = fixedRay_1;
    if _e371 {
        let _e372 = tri;
        let _e373 = (_e372 < 0i);
        phi_3660_ = _e373;
        if _e373 {
            let _e374 = distance_2;
            let _e376 = stepM_1[3u];
            phi_3660_ = (_e374 == _e376);
        }
        let _e379 = phi_3660_;
        let _e380 = distance_2;
        t_5 = select(_e380, 1000000000000000000000000000f, _e379);
        let _e382 = tri;
        let _e383 = (_e382 >= 0i);
        phi_3679_ = _e383;
        if _e383 {
            let _e384 = sdfNormal;
            let _e385 = tri;
            let _e390 = unnamed_2.scene[(2u * bitcast<u32>(_e385))];
            let _e393 = d_6;
            phi_3679_ = (dot((_e384 * _e390.xyz), _e393) > 0f);
        }
        let _e397 = phi_3679_;
        if _e397 {
            let _e398 = t_5;
            t_5 = (_e398 * -0.2f);
        }
        let _e400 = id_1;
        let _e401 = d_6;
        let _e402 = t_5;
        let _e407 = Ray(vec4<f32>(_e401.x, _e401.y, _e401.z, _e402), vec4<f32>(0f, 0f, 0f, 0f));
        unnamed_3.rays[_e400].directionDistance = _e407.directionDistance;
        unnamed_3.rays[_e400].indirect = _e407.indirect;
        return;
    }
    let _e414 = d_6;
    param_159 = _e414;
    let _e415 = distance_2;
    param_160 = _e415;
    let _e417 = stepM_1[3u];
    param_161 = _e417;
    let _e418 = skyMiss_u0028_vf3_u003b_f1_u003b_f1_u003b((&param_159), (&param_160), (&param_161));
    indirect_1 = _e418;
    let _e419 = tri;
    if (_e419 >= 0i) {
        let _e421 = tri;
        base_1 = (2u * bitcast<u32>(_e421));
        let _e424 = base_1;
        let _e427 = unnamed_2.scene[_e424];
        n_10 = _e427.xyz;
        let _e429 = sdfNormal;
        let _e430 = n_10;
        n_10 = (_e429 * _e430);
        let _e432 = base_1;
        let _e436 = unnamed_2.scene[_e432][3u];
        roughnessTag_4 = _e436;
        let _e437 = base_1;
        let _e441 = unnamed_2.scene[(_e437 + 1u)];
        material_4 = _e441;
        let _e442 = roughnessTag_4;
        if (_e442 >= 1f) {
            let _e445 = material_4[3u];
            local_16 = clamp(_e445, 0f, 1f);
        } else {
            local_16 = 0f;
        }
        let _e447 = local_16;
        metal_1 = _e447;
        let _e448 = material_4;
        let _e450 = metal_1;
        diffuse = (_e448.xyz * (1f - _e450));
        let _e453 = pos;
        let _e454 = d_6;
        let _e455 = distance_2;
        hit = (_e453 + (_e454 * _e455));
        let _e458 = n_10;
        let _e459 = d_6;
        back = (dot(_e458, _e459) > 0f);
        let _e462 = back;
        if _e462 {
            let _e463 = n_10;
            n_10 = -(_e463);
        }
        let _e467 = unnamed.frame[0u];
        if (_e467 == 0u) {
            local_17 = vec3<f32>(0f, 0f, 0f);
        } else {
            let _e469 = n_10;
            let _e470 = d_6;
            let _e472 = hit;
            param_162 = _e472;
            let _e473 = n_10;
            param_163 = _e473;
            param_164 = (_e469 - _e470);
            let _e474 = irradiance_u0028_vf3_u003b_vf3_u003b_vf3_u003b((&param_162), (&param_163), (&param_164));
            local_17 = _e474;
        }
        let _e475 = local_17;
        bounce_1 = _e475;
        let _e476 = diffuse;
        let _e477 = hitAmbient_u0028_();
        let _e478 = bounce_1;
        indirect_1 = (_e476 * (_e477 + _e478));
        let _e481 = n_10;
        let _e482 = n_10;
        if (abs((dot(_e481, _e482) - 1f)) < 0.001f) {
            let _e487 = d_6;
            let _e489 = hit;
            param_165 = _e489;
            let _e490 = n_10;
            param_166 = _e490;
            param_167 = -(_e487);
            let _e491 = material_4;
            param_168 = _e491;
            let _e492 = roughnessTag_4;
            param_169 = _e492;
            let _e493 = analyticLighting_u0028_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b((&param_165), (&param_166), (&param_167), (&param_168), (&param_169));
            let _e494 = indirect_1;
            indirect_1 = (_e494 + _e493);
            i_6 = 0u;
            loop {
                let _e496 = i_6;
                let _e497 = panelCount_u0028_();
                if (_e496 < _e497) {
                    let _e499 = i_6;
                    let _e503 = unnamed.panels[_e499].radiance;
                    if !(any((_e503.xyz > vec3<f32>(0f, 0f, 0f)))) {
                        continue;
                    }
                    let _e508 = probe_1;
                    let _e510 = (*rayIndex);
                    let _e514 = unnamed.frame[0u];
                    let _e519 = unnamed.frame[2u];
                    param_170 = _e519;
                    let _e520 = hash_u0028_u1_u003b((&param_170));
                    let _e522 = i_6;
                    param_171 = _e522;
                    let _e523 = hash_u0028_u1_u003b((&param_171));
                    param_172 = (((((_e508 * 256u) + _e510) + (_e514 * 32768u)) ^ _e520) ^ _e523);
                    let _e525 = hash_u0028_u1_u003b((&param_172));
                    seed_1 = _e525;
                    let _e526 = i_6;
                    let _e530 = unnamed.panels[_e526].radiance;
                    let _e532 = d_6;
                    let _e534 = seed_1;
                    param_173 = _e534;
                    let _e535 = rand_u0028_u1_u003b((&param_173));
                    let _e536 = seed_1;
                    param_174 = (_e536 + 1u);
                    let _e538 = rand_u0028_u1_u003b((&param_174));
                    let _e540 = i_6;
                    param_175 = _e540;
                    let _e541 = hit;
                    param_176 = _e541;
                    let _e542 = n_10;
                    param_177 = _e542;
                    param_178 = -(_e532);
                    let _e543 = material_4;
                    param_179 = _e543;
                    let _e544 = roughnessTag_4;
                    param_180 = _e544;
                    param_181 = vec2<f32>(_e535, _e538);
                    let _e545 = hitPanel_u0028_u1_u003b_vf3_u003b_vf3_u003b_vf3_u003b_vf4_u003b_f1_u003b_vf2_u003b((&param_175), (&param_176), (&param_177), (&param_178), (&param_179), (&param_180), (&param_181));
                    let _e547 = indirect_1;
                    indirect_1 = (_e547 + (_e530.xyz * _e545));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e549 = i_6;
                    i_6 = (_e549 + bitcast<u32>(1i));
                }
            }
        }
        let _e552 = back;
        if _e552 {
            let _e553 = distance_2;
            distance_2 = (_e553 * -0.2f);
        }
    }
    let _e555 = sdfUnknown;
    if _e555 {
        let _e556 = solidAngleWeight;
        solidAngleWeight = -(_e556);
    }
    let _e558 = id_1;
    let _e559 = d_6;
    let _e560 = distance_2;
    let _e565 = indirect_1;
    let _e566 = solidAngleWeight;
    let _e571 = Ray(vec4<f32>(_e559.x, _e559.y, _e559.z, _e560), vec4<f32>(_e565.x, _e565.y, _e565.z, _e566));
    unnamed_3.rays[_e558].directionDistance = _e571.directionDistance;
    unnamed_3.rays[_e558].indirect = _e571.indirect;
    return;
}

fn main_1() {
    var i_7: u32;
    var param_182: u32;

    sdfUnknown = false;
    let _e117 = gl_LocalInvocationID_1[0u];
    i_7 = _e117;
    loop {
        let _e118 = i_7;
        if (_e118 < 256u) {
            let _e120 = i_7;
            param_182 = _e120;
            traceSample_u0028_u1_u003b((&param_182));
            continue;
        } else {
            break;
        }
        continuing {
            let _e121 = i_7;
            i_7 = (_e121 + 64u);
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
