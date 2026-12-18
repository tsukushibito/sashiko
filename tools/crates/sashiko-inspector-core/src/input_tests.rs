use crate::protocol::{Operation, Request};
use sashiko_input::automation::VirtualInput;
use sashiko_input::{DeviceInput, key};
use sashiko_inspect::input::InputPort;
use serde_json::{Value, json};

#[test]
fn wire_commands_drive_the_same_binding_as_a_direct_action() {
    let mut port = VirtualInput::new(
        DeviceInput::new(&[(key::W, 1u8)]),
        60.try_into().unwrap(),
        8,
    );
    let send = |p: &mut VirtualInput<u8>, mut v: Value| {
        v["id"] = json!("qa");
        let request: Request = serde_json::from_value(v).unwrap();
        let Operation::Input(cmd) = request.operation else {
            panic!()
        };
        p.command(cmd)
    };
    assert_eq!(
        send(&mut port, json!({"op":"input.bindings"})).unwrap()["buttons"][0],
        json!([{"key":26},1])
    );
    assert_eq!(
        send(&mut port, json!({"op":"input.key","key":"bad","down":true})),
        Err("UNKNOWN_KEY")
    );
    assert_eq!(
        send(
            &mut port,
            json!({"op":"input.action","action":2,"down":true})
        ),
        Err("UNKNOWN_ACTION")
    );
    send(&mut port, json!({"op":"input.record"})).unwrap();
    send(&mut port, json!({"op":"input.key","key":"w","down":true})).unwrap();
    send(
        &mut port,
        json!({"op":"input.action","action":1,"down":true,"tick":2}),
    )
    .unwrap();
    send(
        &mut port,
        json!({"op":"input.key","key":26,"down":false,"tick":2}),
    )
    .unwrap();
    let advance = |p: &mut VirtualInput<u8>| {
        p.advance(|d| assert!(d.actions().pressed(1)));
        p.advance(|d| assert!(d.actions().held(1) && !d.actions().pressed(1)));
    };
    advance(&mut port);
    let tape = send(&mut port, json!({"op":"input.stop"})).unwrap();
    send(&mut port, json!({"op":"input.replay","tape":tape})).unwrap();
    advance(&mut port);
    assert!(
        serde_json::from_value::<Request>(
            json!({"id":"1","op":"input.action","action":1,"down":true,"extra":false})
        )
        .is_err()
    );
}
