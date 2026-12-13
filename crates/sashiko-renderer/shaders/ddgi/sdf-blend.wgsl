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

struct Ray {
    directionDistance: vec4<f32>,
    indirect: vec4<f32>,
}

struct InputRays {
    rays: array<Ray>,
}

struct History {
    atlas: array<vec4<f32>>,
}

var<private> gl_LocalInvocationIndex_1: u32;
var<workgroup> ddgiDecision: u32;
@group(0) @binding(2)
var<uniform> unnamed: Frame;
@group(0) @binding(0)
var<storage> unnamed_1: InputRays;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;
var<workgroup> invalidClassification: atomic<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed_2: History;
var<workgroup> oldData: vec4<f32>;
var<workgroup> rayDirection: array<vec4<f32>, 256>;
var<workgroup> rayLight: array<vec4<f32>, 256>;

fn foldedIndex_u0028_vu2_u003b_u1_u003b(p: ptr<function, vec2<u32>>, size: ptr<function, u32>) -> u32 {
    var last: u32;
    var xBorder: bool;
    var yBorder: bool;
    var phi_168_: bool;
    var phi_180_: bool;

    let _e65 = (*size);
    last = (_e65 + 1u);
    let _e68 = (*p)[0u];
    let _e69 = (_e68 == 0u);
    phi_168_ = _e69;
    if !(_e69) {
        let _e72 = (*p)[0u];
        let _e73 = last;
        phi_168_ = (_e72 == _e73);
    }
    let _e76 = phi_168_;
    xBorder = _e76;
    let _e78 = (*p)[1u];
    let _e79 = (_e78 == 0u);
    phi_180_ = _e79;
    if !(_e79) {
        let _e82 = (*p)[1u];
        let _e83 = last;
        phi_180_ = (_e82 == _e83);
    }
    let _e86 = phi_180_;
    yBorder = _e86;
    let _e87 = xBorder;
    let _e88 = yBorder;
    if (_e87 && _e88) {
        let _e90 = last;
        let _e91 = (*p);
        let _e94 = (*size);
        (*p) = clamp((vec2(_e90) - _e91), vec2<u32>(1u, 1u), vec2(_e94));
    } else {
        let _e97 = xBorder;
        if _e97 {
            let _e99 = (*p)[0u];
            let _e100 = (*size);
            let _e102 = last;
            let _e104 = (*p)[1u];
            (*p) = vec2<u32>(clamp(_e99, 1u, _e100), (_e102 - _e104));
        } else {
            let _e107 = yBorder;
            if _e107 {
                let _e108 = last;
                let _e110 = (*p)[0u];
                let _e113 = (*p)[1u];
                let _e114 = (*size);
                (*p) = vec2<u32>((_e108 - _e110), clamp(_e113, 1u, _e114));
            }
        }
    }
    let _e118 = (*p)[0u];
    let _e119 = (*size);
    let _e122 = (*p)[1u];
    return (_e118 + ((_e119 + 2u) * _e122));
}

fn maximum_u0028_vf3_u003b(v: ptr<function, vec3<f32>>) -> f32 {
    let _e62 = (*v)[0u];
    let _e64 = (*v)[1u];
    let _e66 = (*v)[2u];
    return max(_e62, max(_e64, _e66));
}

fn nonzeroSign_u0028_vf2_u003b(v_1: ptr<function, vec2<f32>>) -> vec2<f32> {
    let _e61 = (*v_1);
    return select(vec2<f32>(-1f, -1f), vec2<f32>(1f, 1f), (_e61 >= vec2<f32>(0f, 0f)));
}

fn octDecode_u0028_vf2_u003b(uv: ptr<function, vec2<f32>>) -> vec3<f32> {
    var n: vec3<f32>;
    var param: vec2<f32>;

    let _e63 = (*uv);
    let _e65 = (*uv)[0u];
    let _e69 = (*uv)[1u];
    n = vec3<f32>(_e63.x, _e63.y, ((1f - abs(_e65)) - abs(_e69)));
    let _e76 = n[2u];
    if (_e76 < 0f) {
        let _e78 = n;
        let _e83 = n;
        param = _e83.xy;
        let _e85 = nonzeroSign_u0028_vf2_u003b((&param));
        let _e86 = ((vec2(1f) - abs(_e78.yx)) * _e85);
        n[0u] = _e86.x;
        n[1u] = _e86.y;
    }
    let _e91 = n;
    return normalize(_e91);
}

fn texelDirection_u0028_u1_u003b_u1_u003b(index: ptr<function, u32>, size_1: ptr<function, u32>) -> vec3<f32> {
    var param_1: vec2<f32>;

    let _e63 = (*index);
    let _e64 = (*size_1);
    let _e67 = (*index);
    let _e68 = (*size_1);
    let _e74 = (*size_1);
    param_1 = (((vec2<f32>(f32((_e63 % _e64)), f32((_e67 / _e68))) + vec2(0.5f)) * (2f / f32(_e74))) - vec2(1f));
    let _e80 = octDecode_u0028_vf2_u003b((&param_1));
    return _e80;
}

fn interiorIndex_u0028_u1_u003b_u1_u003b(index_1: ptr<function, u32>, size_2: ptr<function, u32>) -> u32 {
    let _e62 = (*index_1);
    let _e63 = (*size_2);
    let _e66 = (*size_2);
    let _e69 = (*index_1);
    let _e70 = (*size_2);
    return (((((_e62 / _e63) + 1u) * (_e66 + 2u)) + (_e69 % _e70)) + 1u);
}

fn classify_u0028_u1_u003b_vf3_u003b(source: ptr<function, u32>, spacing: ptr<function, vec3<f32>>) -> f32 {
    var backs: u32;
    var nearby: bool;
    var i: u32;
    var path: vec4<f32>;
    var phi_355_: bool;
    var phi_356_: bool;

    backs = 0u;
    nearby = false;
    i = 0u;
    loop {
        let _e66 = i;
        if (_e66 < 32u) {
            let _e68 = (*source);
            let _e69 = i;
            let _e74 = unnamed_1.rays[(_e68 + _e69)].directionDistance;
            path = _e74;
            let _e76 = path[3u];
            let _e79 = backs;
            backs = (_e79 + select(0u, 1u, (_e76 < 0f)));
            let _e81 = nearby;
            phi_356_ = _e81;
            if !(_e81) {
                let _e84 = path[3u];
                let _e85 = (_e84 >= 0f);
                phi_355_ = _e85;
                if _e85 {
                    let _e86 = path;
                    let _e90 = path[3u];
                    let _e92 = (*spacing);
                    phi_355_ = all(((abs(_e86.xyz) * _e90) <= _e92));
                }
                let _e96 = phi_355_;
                phi_356_ = _e96;
            }
            let _e98 = phi_356_;
            nearby = _e98;
            continue;
        } else {
            break;
        }
        continuing {
            let _e99 = i;
            i = (_e99 + bitcast<u32>(1i));
        }
    }
    let _e102 = backs;
    let _e104 = nearby;
    return select(-1f, 1f, ((_e102 < 8u) && _e104));
}

fn levelStep_u0028_u1_u003b(level: ptr<function, u32>) -> vec4<f32> {
    var local: vec4<f32>;

    let _e62 = (*level);
    if (_e62 == 0u) {
        let _e65 = unnamed.stepLimit;
        local = _e65;
    } else {
        let _e67 = unnamed.farStepLimit;
        local = _e67;
    }
    let _e68 = local;
    return _e68;
}

fn gridSize_u0028_() -> vec3<u32> {
    let _e61 = unnamed.counts;
    return clamp(_e61.xyz, vec3<u32>(2u, 2u, 2u), vec3<u32>(256u, 256u, 256u));
}

fn levelSize_u0028_() -> u32 {
    var s: vec3<u32>;

    let _e61 = gridSize_u0028_();
    s = _e61;
    let _e63 = s[0u];
    let _e65 = s[1u];
    let _e68 = s[2u];
    return ((_e63 * _e65) * _e68);
}

fn ddgiUniform_u0028_u1_u003b(value: ptr<function, u32>) -> u32 {
    var result: u32;

    let _e62 = gl_LocalInvocationIndex_1;
    if (_e62 == 0u) {
        let _e64 = (*value);
        ddgiDecision = _e64;
    }
    let _e65 = workgroupUniformLoad(&ddgiDecision); result = _e65;
    let _e66 = result;
    return _e66;
}

fn main_1(gl_WorkGroupIDArg: vec3<u32>) {
    var probe: u32;
    var bin: u32;
    var lane: u32;
    var base: u32;
    var source_1: u32;
    var i_1: u32;
    var param_2: u32;
    var spacing_1: vec3<f32>;
    var param_3: u32;
    var activeStatus: f32;
    var param_4: u32;
    var param_5: vec3<f32>;
    var param_6: u32;
    var i_2: u32;
    var ray: Ray;
    var backs_1: u32;
    var i_3: u32;
    var lit: bool;
    var maxDistance: f32;
    var tile: u32;
    var light: bool;
    var size_3: u32;
    var limit: u32;
    var start: u32;
    var i_4: u32;
    var where_: u32;
    var param_7: u32;
    var param_8: u32;
    var previous: vec3<f32>;
    var local_1: vec3<f32>;
    var next: vec3<f32>;
    var cv: f32;
    var n_1: vec3<f32>;
    var param_9: u32;
    var param_10: u32;
    var sum: vec3<f32>;
    var weightSum: f32;
    var r: u32;
    var path_1: vec4<f32>;
    var cosine: f32;
    var w: f32;
    var local_2: f32;
    var t: f32;
    var local_3: vec3<f32>;
    var sampleValue: vec3<f32>;
    var keep: f32;
    var delta: vec3<f32>;
    var param_11: vec3<f32>;
    var stepValue: vec3<f32>;
    var param_12: vec3<f32>;
    var param_13: vec3<f32>;
    var tile_1: u32;
    var size_4: u32;
    var stride: u32;
    var start_1: u32;
    var i_5: u32;
    var src: u32;
    var param_14: vec2<u32>;
    var param_15: u32;
    var phi_401_: bool;
    var phi_655_: bool;
    var phi_668_: bool;

    let _e120 = gl_WorkGroupIDArg[0u];
    probe = _e120;
    let _e122 = gl_LocalInvocationID_1[0u];
    bin = _e122;
    let _e123 = probe;
    lane = _e123;
    let _e124 = probe;
    base = (_e124 * 321u);
    let _e126 = lane;
    source_1 = (_e126 * 256u);
    let _e128 = bin;
    if (_e128 == 0u) {
        atomicStore((&invalidClassification), 0u);
    }
    workgroupBarrier();
    let _e130 = bin;
    let _e131 = (_e130 < 32u);
    phi_401_ = _e131;
    if _e131 {
        let _e132 = source_1;
        let _e133 = bin;
        let _e139 = unnamed_1.rays[(_e132 + _e133)].indirect[3u];
        phi_401_ = (_e139 < 0f);
    }
    let _e142 = phi_401_;
    if _e142 {
        let _e143 = atomicOr((&invalidClassification), 1u);
    }
    let _e144 = base;
    let _e149 = unnamed_2.atlas[(_e144 + 320u)][3u];
    if (_e149 == 0f) {
        let _e151 = bin;
        i_1 = (32u + _e151);
        loop {
            let _e153 = i_1;
            if (_e153 < 256u) {
                let _e155 = source_1;
                let _e156 = i_1;
                let _e162 = unnamed_1.rays[(_e155 + _e156)].indirect[3u];
                if (_e162 <= 0f) {
                    let _e164 = atomicOr((&invalidClassification), 1u);
                }
                continue;
            } else {
                break;
            }
            continuing {
                let _e165 = i_1;
                i_1 = (_e165 + 64u);
            }
        }
    }
    workgroupBarrier();
    let _e167 = atomicLoad((&invalidClassification));
    param_2 = _e167;
    let _e168 = ddgiUniform_u0028_u1_u003b((&param_2));
    if (_e168 != 0u) {
        return;
    }
    let _e170 = probe;
    let _e171 = levelSize_u0028_();
    param_3 = (_e170 / _e171);
    let _e173 = levelStep_u0028_u1_u003b((&param_3));
    spacing_1 = _e173.xyz;
    let _e175 = bin;
    if (_e175 == 0u) {
        let _e177 = base;
        let _e181 = unnamed_2.atlas[(_e177 + 320u)];
        oldData = _e181;
        let _e182 = source_1;
        param_4 = _e182;
        let _e183 = spacing_1;
        param_5 = _e183;
        let _e184 = classify_u0028_u1_u003b_vf3_u003b((&param_4), (&param_5));
        activeStatus = _e184;
        let _e185 = base;
        let _e188 = oldData[3u];
        let _e190 = activeStatus;
        let _e193 = activeStatus;
        unnamed_2.atlas[(_e185 + 320u)][3u] = select(_e193, 0f, ((_e188 < 0f) && (_e190 > 0f)));
    }
    workgroupBarrier();
    let _e199 = oldData[3u];
    param_6 = select(0u, 1u, (_e199 < 0f));
    let _e202 = ddgiUniform_u0028_u1_u003b((&param_6));
    if (_e202 != 0u) {
        return;
    }
    let _e204 = bin;
    i_2 = (_e204 + 32u);
    loop {
        let _e206 = i_2;
        if (_e206 < 256u) {
            let _e208 = source_1;
            let _e209 = i_2;
            let _e213 = unnamed_1.rays[(_e208 + _e209)];
            ray.directionDistance = _e213.directionDistance;
            ray.indirect = _e213.indirect;
            let _e218 = i_2;
            let _e220 = ray.directionDistance;
            rayDirection[_e218] = _e220;
            let _e222 = i_2;
            let _e224 = ray.indirect;
            rayLight[_e222] = _e224;
            continue;
        } else {
            break;
        }
        continuing {
            let _e226 = i_2;
            i_2 = (_e226 + 64u);
        }
    }
    workgroupBarrier();
    backs_1 = 0u;
    i_3 = 32u;
    loop {
        let _e228 = i_3;
        if (_e228 < 256u) {
            let _e230 = i_3;
            let _e233 = rayDirection[_e230][3u];
            let _e236 = backs_1;
            backs_1 = (_e236 + select(0u, 1u, (_e233 < 0f)));
            continue;
        } else {
            break;
        }
        continuing {
            let _e238 = i_3;
            i_3 = (_e238 + bitcast<u32>(1i));
        }
    }
    let _e241 = backs_1;
    lit = (_e241 < 22u);
    let _e243 = spacing_1;
    maxDistance = (length(_e243) * 1.5f);
    tile = 0u;
    loop {
        let _e246 = tile;
        if (_e246 < 2u) {
            let _e248 = tile;
            light = (_e248 == 0u);
            let _e250 = light;
            size_3 = select(14u, 6u, _e250);
            limit = 256u;
            let _e252 = base;
            let _e253 = light;
            start = (_e252 + select(64u, 0u, _e253));
            let _e256 = bin;
            i_4 = _e256;
            loop {
                let _e257 = i_4;
                let _e258 = size_3;
                let _e259 = size_3;
                if (_e257 < (_e258 * _e259)) {
                    let _e262 = start;
                    let _e263 = i_4;
                    param_7 = _e263;
                    let _e264 = size_3;
                    param_8 = _e264;
                    let _e265 = interiorIndex_u0028_u1_u003b_u1_u003b((&param_7), (&param_8));
                    where_ = (_e262 + _e265);
                    let _e269 = unnamed.frame[0u];
                    if (_e269 == 0u) {
                        local_1 = vec3<f32>(0f, 0f, 0f);
                    } else {
                        let _e271 = where_;
                        let _e274 = unnamed_2.atlas[_e271];
                        local_1 = _e274.xyz;
                    }
                    let _e276 = local_1;
                    previous = _e276;
                    let _e277 = previous;
                    next = _e277;
                    cv = 0f;
                    let _e278 = light;
                    let _e280 = lit;
                    if (!(_e278) || _e280) {
                        let _e282 = i_4;
                        param_9 = _e282;
                        let _e283 = size_3;
                        param_10 = _e283;
                        let _e284 = texelDirection_u0028_u1_u003b_u1_u003b((&param_9), (&param_10));
                        n_1 = _e284;
                        sum = vec3<f32>(0f, 0f, 0f);
                        weightSum = 0f;
                        r = 32u;
                        loop {
                            let _e285 = r;
                            let _e286 = limit;
                            if (_e285 < _e286) {
                                let _e288 = r;
                                let _e290 = rayDirection[_e288];
                                path_1 = _e290;
                                let _e291 = n_1;
                                let _e292 = path_1;
                                cosine = max(0f, dot(_e291, _e292.xyz));
                                let _e296 = light;
                                phi_655_ = _e296;
                                if _e296 {
                                    let _e297 = r;
                                    let _e300 = rayLight[_e297][3u];
                                    phi_655_ = (_e300 <= 0f);
                                }
                                let _e303 = phi_655_;
                                let _e304 = cosine;
                                if (_e303 && (_e304 > 0f)) {
                                    weightSum = 0f;
                                    break;
                                }
                                let _e307 = light;
                                phi_668_ = _e307;
                                if _e307 {
                                    let _e309 = path_1[3u];
                                    phi_668_ = (_e309 < 0f);
                                }
                                let _e312 = phi_668_;
                                if _e312 {
                                    continue;
                                }
                                let _e313 = r;
                                let _e316 = rayLight[_e313][3u];
                                let _e318 = light;
                                if _e318 {
                                    let _e319 = cosine;
                                    local_2 = _e319;
                                } else {
                                    let _e320 = cosine;
                                    local_2 = pow(_e320, 50f);
                                }
                                let _e322 = local_2;
                                w = (abs(_e316) * _e322);
                                let _e325 = path_1[3u];
                                let _e327 = maxDistance;
                                t = min(abs(_e325), _e327);
                                let _e329 = w;
                                let _e330 = light;
                                if _e330 {
                                    let _e331 = r;
                                    let _e333 = rayLight[_e331];
                                    local_3 = _e333.xyz;
                                } else {
                                    let _e335 = t;
                                    let _e336 = t;
                                    let _e337 = t;
                                    local_3 = vec3<f32>(_e335, (_e336 * _e337), 0f);
                                }
                                let _e340 = local_3;
                                let _e342 = sum;
                                sum = (_e342 + (_e340 * _e329));
                                let _e344 = w;
                                let _e345 = weightSum;
                                weightSum = (_e345 + _e344);
                                continue;
                            } else {
                                break;
                            }
                            continuing {
                                let _e347 = r;
                                r = (_e347 + bitcast<u32>(1i));
                            }
                        }
                        let _e350 = sum;
                        let _e351 = weightSum;
                        let _e352 = limit;
                        sampleValue = (_e350 * (0.5f / max(_e351, (f32((_e352 - 32u)) * 0.000000001f))));
                        let _e359 = weightSum;
                        if (_e359 > 0f) {
                            let _e361 = previous;
                            let _e362 = previous;
                            keep = select(0.97f, 0f, (dot(_e361, _e362) == 0f));
                            let _e366 = light;
                            if _e366 {
                                let _e367 = sampleValue;
                                sampleValue = pow(max(_e367, vec3<f32>(0f, 0f, 0f)), vec3<f32>(0.2f, 0.2f, 0.2f));
                                let _e370 = sampleValue;
                                let _e371 = previous;
                                delta = (_e370 - _e371);
                                let _e373 = delta;
                                param_11 = -(_e373);
                                let _e375 = maximum_u0028_vf3_u003b((&param_11));
                                if (_e375 > 0.25f) {
                                    let _e377 = keep;
                                    keep = max(0f, (_e377 - 0.75f));
                                }
                                let _e380 = delta;
                                if (dot(_e380, vec3<f32>(0.2126f, 0.7152f, 0.0722f)) > 0.1f) {
                                    let _e383 = delta;
                                    delta = (_e383 * 0.25f);
                                }
                                let _e385 = delta;
                                let _e386 = keep;
                                stepValue = (_e385 * (1f - _e386));
                                let _e389 = sampleValue;
                                param_12 = _e389;
                                let _e390 = maximum_u0028_vf3_u003b((&param_12));
                                let _e391 = previous;
                                param_13 = _e391;
                                let _e392 = maximum_u0028_vf3_u003b((&param_13));
                                if (_e390 < _e392) {
                                    let _e394 = delta;
                                    let _e396 = delta;
                                    let _e398 = stepValue;
                                    stepValue = (sign(_e394) * min(abs(_e396), max(abs(_e398), vec3<f32>(0.0009765625f, 0.0009765625f, 0.0009765625f))));
                                }
                                let _e403 = previous;
                                let _e404 = stepValue;
                                next = (_e403 + _e404);
                            } else {
                                let _e406 = sampleValue;
                                let _e407 = previous;
                                let _e408 = keep;
                                next = mix(_e406, _e407, vec3(_e408));
                            }
                        }
                    }
                    let _e411 = where_;
                    let _e412 = next;
                    unnamed_2.atlas[_e411] = vec4<f32>(_e412.x, _e412.y, _e412.z, 1f);
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e419 = i_4;
                    i_4 = (_e419 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e421 = tile;
            tile = (_e421 + bitcast<u32>(1i));
        }
    }
    storageBarrier();
    workgroupBarrier();
    tile_1 = 0u;
    loop {
        let _e424 = tile_1;
        if (_e424 < 2u) {
            let _e426 = tile_1;
            size_4 = select(14u, 6u, (_e426 == 0u));
            let _e429 = size_4;
            stride = (_e429 + 2u);
            let _e431 = base;
            let _e432 = tile_1;
            start_1 = (_e431 + select(64u, 0u, (_e432 == 0u)));
            let _e436 = bin;
            i_5 = _e436;
            loop {
                let _e437 = i_5;
                let _e438 = stride;
                let _e439 = stride;
                if (_e437 < (_e438 * _e439)) {
                    let _e442 = i_5;
                    let _e443 = stride;
                    let _e445 = i_5;
                    let _e446 = stride;
                    param_14 = vec2<u32>((_e442 % _e443), (_e445 / _e446));
                    let _e449 = size_4;
                    param_15 = _e449;
                    let _e450 = foldedIndex_u0028_vu2_u003b_u1_u003b((&param_14), (&param_15));
                    src = _e450;
                    let _e451 = src;
                    let _e452 = i_5;
                    if (_e451 != _e452) {
                        let _e454 = start_1;
                        let _e455 = i_5;
                        let _e457 = start_1;
                        let _e458 = src;
                        let _e462 = unnamed_2.atlas[(_e457 + _e458)];
                        unnamed_2.atlas[(_e454 + _e455)] = _e462;
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e465 = i_5;
                    i_5 = (_e465 + 64u);
                }
            }
            continue;
        } else {
            break;
        }
        continuing {
            let _e467 = tile_1;
            tile_1 = (_e467 + bitcast<u32>(1i));
        }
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
