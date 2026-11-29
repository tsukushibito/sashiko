@group(0) @binding(0)
var scene: texture_2d<f32>;
@group(1) @binding(0)
var target_: texture_storage_2d<rgba16float,write>;
var<workgroup> counts: array<atomic<u32>, 64>;
var<workgroup> sums: array<atomic<u32>, 64>;
var<private> global: u32;

fn main_1() {
    var phi_74_: u32;
    var phi_108_: bool;
    var phi_138_: u32;
    var phi_141_: u32;
    var local: u32;
    var phi_151_: u32;
    var phi_154_: f32;
    var phi_156_: u32;
    var local_1: f32;
    var local_2: u32;

    let _e42 = global;
    atomicStore((&counts[_e42]), 0u);
    atomicStore((&sums[_e42]), 0u);
    workgroupBarrier();
    let _e45 = textureDimensions(scene, 0i);
    phi_74_ = _e42;
    loop {
        let _e49 = phi_74_;
        if (_e49 < 1024u) {
            let _e57 = ((vec2<f32>(f32((_e49 % 32u)), f32((_e49 / 32u))) + vec2<f32>(0.5f, 0.5f)) * vec2<f32>(0.03125f, 0.03125f));
            let _e64 = min(vec2<u32>((_e57 * vec2<f32>(_e45))), vec2<u32>((_e45.x - 1u), (_e45.y - 1u)));
            let _e71 = textureLoad(scene, vec3<i32>(bitcast<i32>(_e64.x), bitcast<i32>(_e64.y), 0i).xy, 0i);
            let _e73 = dot(_e71.xyz, vec3<f32>(0.2126f, 0.7152f, 0.0722f));
            phi_108_ = false;
            if (_e73 > 0f) {
                phi_108_ = (_e73 <= 65504f);
            }
            let _e77 = phi_108_;
            if _e77 {
                let _e80 = (clamp(log2(_e73), -20f, 16f) + 20f);
                let _e83 = min(63u, u32((_e80 * 1.7777778f)));
                let _e85 = ((_e57 * 2f) - vec2<f32>(1f, 1f));
                let _e92 = (1u + u32(((3f * clamp((1f - dot(_e85, _e85)), 0f, 1f)) + 0.5f)));
                let _e94 = atomicAdd((&counts[_e83]), _e92);
                let _e100 = atomicAdd((&sums[_e83]), (_e92 * u32(((_e80 * 1024f) + 0.5f))));
            }
            continue;
        } else {
            break;
        }
        continuing {
            phi_74_ = (_e49 + 64u);
        }
    }
    workgroupBarrier();
    if (_e42 == 0u) {
        phi_138_ = 0u;
        phi_141_ = 0u;
        loop {
            let _e104 = phi_138_;
            let _e106 = phi_141_;
            local = _e104;
            local_2 = _e104;
            if (_e106 < 64u) {
                continue;
            } else {
                break;
            }
            continuing {
                let _e109 = atomicLoad((&counts[_e106]));
                phi_138_ = (_e104 + _e109);
                phi_141_ = (_e106 + 1u);
            }
        }
        let _e113 = local;
        let _e114 = f32(_e113);
        let _e115 = (_e114 * 0.1f);
        let _e116 = (_e114 * 0.9f);
        phi_151_ = 0u;
        phi_154_ = 0f;
        phi_156_ = 0u;
        loop {
            let _e118 = phi_151_;
            let _e120 = phi_154_;
            let _e122 = phi_156_;
            local_1 = _e120;
            if (_e122 < 64u) {
                continue;
            } else {
                break;
            }
            continuing {
                let _e125 = atomicLoad((&counts[_e122]));
                let _e126 = (_e118 + _e125);
                let _e134 = atomicLoad((&sums[_e122]));
                let _e137 = atomicLoad((&counts[_e122]));
                phi_151_ = _e126;
                phi_154_ = (_e120 + ((max(0f, (min(_e116, f32(_e126)) - max(_e115, f32(_e118)))) * f32(_e134)) / f32(max(1u, _e137))));
                phi_156_ = (_e122 + 1u);
            }
        }
        let _e146 = local_1;
        let _e152 = local_2;
        textureStore(target_, vec2<u32>(0u, 0u), vec4<f32>(clamp((17.52607f - ((_e146 / max((_e116 - _e115), 0.0001f)) * 0.0009765625f)), -8f, 4f), select(0f, 1f, (_e152 > 0u)), 0f, 1f));
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(local_invocation_index) param: u32) {
    global = param;
    main_1();
}
