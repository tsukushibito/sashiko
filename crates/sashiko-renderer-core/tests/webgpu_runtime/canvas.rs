//! A single SDR allocation must cover both recording and presentation.
use super::*;

#[wasm_bindgen_test]
#[ignore = "requires browser WebGPU"]
async fn combined_canvas_submission_keeps_one_lease_and_recovers_from_rejection() {
    let canvas = new_canvas();
    canvas.set_width(0);
    canvas.set_height(2);
    let mut screen = CanvasTarget::attach(
        canvas.clone(),
        Default::default(),
        Default::default(),
        Default::default(),
    )
    .await
    .unwrap();
    assert!(screen.begin_frame().unwrap().is_none());
    let image = ImageDesc::rgba8(3, 2);
    let mut rt = runtime(
        &screen,
        WorkingSet {
            resources: &[ResourceClass::Image {
                desc: image,
                count: 1,
            }],
            ..Default::default()
        },
    )
    .await;
    let mut pool = GraphPool::new(rt.limits().graph, 1).unwrap();
    let pixels = [91; 24];
    canvas.set_width(4);
    {
        let mut graph = pool.begin().unwrap();
        graph
            .upload_texture_for_export("no selected output", image, &pixels)
            .unwrap();
        let frame = screen.begin_frame().unwrap().unwrap();
        let err = rt
            .submit_to_canvas(&graph.compile().unwrap(), frame)
            .err()
            .unwrap();
        assert_eq!(err.kind(), ExecutionErrorKind::InvalidInput);
    }
    let mut graph = pool.begin().unwrap();
    let tex = graph
        .upload_texture_for_export("SDR", image, &pixels)
        .unwrap();
    graph.export_frame_image(tex).unwrap();
    let read = graph.readback_image("check bytes", tex).unwrap();
    let plan = graph.compile().unwrap();
    let wrong_size = screen.begin_frame().unwrap().unwrap();
    assert_eq!(
        rt.submit_to_canvas(&plan, wrong_size).err().unwrap().kind(),
        ExecutionErrorKind::InvalidInput
    );
    let mut foreign = target().await;
    let wrong_device = foreign.begin_frame().unwrap().unwrap();
    assert_eq!(
        rt.submit_to_canvas(&plan, wrong_device)
            .err()
            .unwrap()
            .kind(),
        ExecutionErrorKind::WrongOwner
    );
    foreign.dispose();
    assert_eq!(rt.pending_frames(), 0);

    canvas.set_width(3);
    for _ in 0..3 {
        let frame = screen.begin_frame().unwrap().unwrap();
        let mut sent = rt.submit_to_canvas(&plan, frame).unwrap();
        assert!(
            sent.take_frame_image()
                .unwrap()
                .snapshot()
                .is_mip_initialized(0)
        );
        let id = sent.id();
        drop(sent);
        // Releasing the owner cannot allow the in-flight storage to be reused.
        assert_eq!(
            rt.submit(&plan).err().unwrap().capacity().unwrap().resource,
            RuntimeCapacityKind::Resources
        );
        let mut done = rt.wait_for_webgpu_frame(id).await.unwrap();
        let mut bytes = [0; 24];
        done.readback_into(read, &mut bytes).unwrap();
        assert_eq!(bytes, pixels);
    }
    assert_eq!(rt.pending_frames(), 0);
    // Separately presenting an export remains available for delayed consumers.
    let mut sent = rt.submit(&plan).unwrap();
    let source = sent.take_frame_image().unwrap();
    assert!(screen.present(&rt, source.snapshot()).unwrap());
    drop(source);
    drop(rt.wait_for_webgpu_frame(sent.id()).await.unwrap());
    next_turn().await;
    screen.check_device().unwrap();
    screen.dispose();
}
