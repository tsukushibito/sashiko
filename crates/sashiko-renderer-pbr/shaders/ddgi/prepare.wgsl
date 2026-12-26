struct History {
    atlas: array<vec4<f32>>,
}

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

var<private> gl_GlobalInvocationID_1: vec3<u32>;
@group(0) @binding(1)
var<storage, read_write> unnamed: History;
@group(0) @binding(0)
var<storage> unnamed_1: Frame;
var<workgroup> ddgiDecision: u32;

fn main_1() {
    var p: u32;
    var i: u32;
    var phi_47_: bool;
    var phi_65_: bool;

    let _e24 = gl_GlobalInvocationID_1[0u];
    p = _e24;
    let _e25 = p;
    let _e31 = (_e25 >= (bitcast<u32>(bitcast<i32>(arrayLength((&unnamed.atlas)))) / 321u));
    phi_47_ = _e31;
    if !(_e31) {
        let _e33 = p;
        phi_47_ = (_e33 >= bitcast<u32>(bitcast<i32>(arrayLength((&unnamed_1.plan)))));
    }
    let _e40 = phi_47_;
    if _e40 {
        return;
    }
    let _e43 = unnamed_1.frame[0u];
    let _e44 = (_e43 != 0u);
    phi_65_ = _e44;
    if _e44 {
        let _e45 = p;
        let _e48 = unnamed_1.plan[_e45];
        phi_65_ = ((_e48 & 2147483648u) == 0u);
    }
    let _e52 = phi_65_;
    if _e52 {
        return;
    }
    i = 0u;
    loop {
        let _e53 = i;
        if (_e53 < 321u) {
            let _e55 = p;
            let _e57 = i;
            unnamed.atlas[((_e55 * 321u) + _e57)] = vec4<f32>(0f, 0f, 0f, 0f);
            continue;
        } else {
            break;
        }
        continuing {
            let _e61 = i;
            i = (_e61 + bitcast<u32>(1i));
        }
    }
    return;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gl_GlobalInvocationID: vec3<u32>) {
    gl_GlobalInvocationID_1 = gl_GlobalInvocationID;
    main_1();
}
