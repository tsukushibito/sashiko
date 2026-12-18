#![cfg(feature = "desktop")]

use sashiko_renderer::material::graph::MaterialGraph;
use serde_json::Value;

#[test]
fn boulder_levels_are_cooked_for_play_and_capture() {
    let profile = include_bytes!("../pipeline/materials.json");
    let graphs = MaterialGraph::named_from_json(profile).unwrap();
    let source = include_bytes!("../materials/boulder.material.json");
    let mut rock: Value = serde_json::from_slice(source).unwrap();
    // The fitted roughness is a uniform. Removing the normal map changes
    // the shader, even when the two levels share their base texture.
    let expected = ["boulder", "boulder_distant"];
    for name in expected {
        let graph = MaterialGraph::from_json(&serde_json::to_vec(&rock).unwrap()).unwrap();
        let key = graph.compile().unwrap().shader_key();
        assert_eq!(graphs[name].compile().unwrap().shader_key(), key);
        rock["nodes"][0]["material"]
            .as_object_mut()
            .unwrap()
            .remove("normal");
    }
    let plan: Value = serde_json::from_slice(profile).unwrap();
    for capture in [false, true] {
        for api in ["vulkan", "d3d12"] {
            assert!(
                plan["targets"].as_array().unwrap().iter().any(|target| {
                    let settings = &target["settings"];
                    settings["quality_capture"].as_bool().unwrap_or(false) == capture
                        && target["backends"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|b| b == api)
                        && target["materials"].as_array().is_some_and(|names| {
                            expected.iter().all(|&name| names.iter().any(|n| n == name))
                        })
                }),
                "{api} capture={capture}"
            );
        }
    }
}
