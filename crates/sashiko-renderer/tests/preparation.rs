use std::num::NonZeroUsize;

use sashiko_renderer::{
    passes::output::{PreparedOutput, SdrOutput},
    techniques::unlit::{ForwardConfig, PreparedForward},
};
use sashiko_renderer_core::capacity::{GraphRequirements, Preparation};
use sashiko_renderer_core::graph::{
    GraphCapacity, GraphCapacityKind, GraphErrorKind, GraphPool, ImageDesc,
};
use sashiko_renderer_core::program::SamplerDescriptor;

#[test]
fn prepared_recipes_fit_their_declaration_budget_in_a_shared_graph() {
    for output in [SdrOutput::display(true), SdrOutput::display_f16(true)] {
        check_prepared_output(output);
    }
}

fn check_prepared_output(options: SdrOutput) {
    let mut preparation = Preparation::new(NonZeroUsize::MIN);
    let forward = PreparedForward::prepare(
        &mut preparation,
        "forward",
        ForwardConfig {
            color: ImageDesc::rgba16_float(4, 3),
            clear_color: [0.3, 0.6, 1.2, 1.0],
            depth: true,
        },
        0,
    )
    .unwrap();
    assert!(preparation.working_set().samplers.is_empty());
    let output = PreparedOutput::prepare_with_programs(
        &mut preparation,
        [4, 3],
        sashiko_renderer::passes::output::OutputPrograms::metadata(options),
    )
    .unwrap();
    let samplers = preparation.working_set().samplers;
    assert_eq!(samplers.len(), 2);
    assert!(samplers.contains(&SamplerDescriptor::NearestClamp));
    assert!(samplers.contains(&SamplerDescriptor::LinearClamp));
    preparation
        .add_graph_requirements(GraphRequirements {
            passes: 1,
            accesses: 1,
            name_bytes: "capture".len(),
            ..GraphRequirements::default()
        })
        .unwrap();
    let capacity = preparation
        .graph_capacity(GraphCapacity {
            resources: 0,
            passes: 0,
            accesses: 0,
            draws: 0,
            raster_constant_words: Some(0),
            bindings: 0,
            attachments: 0,
            name_bytes: 0,
            ..GraphCapacity::default()
        })
        .unwrap();
    let mut pool = GraphPool::new(capacity, 1).unwrap();
    let mut graph = pool.begin().unwrap();
    let scene = forward.add_passes(&mut graph, &[]).unwrap();
    let hdr = graph.image_view(scene.color, 0, 0).unwrap();
    let images = output.add_passes(&mut graph, hdr, 2.0).unwrap();
    assert_eq!(
        graph.image_desc(images.display_linear).unwrap(),
        ImageDesc::rgba16_float(4, 3)
    );
    let display = images.sdr.display().unwrap();
    assert!(images.sdr.capture().is_none());
    assert_eq!(
        graph.image_desc(display.raw_image()).unwrap(),
        options.image_desc([4, 3])
    );
    graph
        .readback_image("capture", display.raw_image())
        .unwrap();
    assert_eq!(
        graph
            .compile()
            .unwrap()
            .ordered_pass_names()
            .collect::<Vec<_>>(),
        ["forward", "tone_map", "write_sdr", "capture"]
    );

    let mut undersized = GraphPool::new(
        GraphCapacity {
            resources: 1,
            ..capacity
        },
        1,
    )
    .unwrap();
    let mut graph = undersized.begin().unwrap();
    let error = forward.add_passes(&mut graph, &[]).unwrap_err();
    assert_eq!(error.kind(), GraphErrorKind::CapacityExhausted);
    assert_eq!(error.capacity().unwrap().kind, GraphCapacityKind::Resources);
    drop(graph);
    assert!(undersized.begin().is_ok());
}
