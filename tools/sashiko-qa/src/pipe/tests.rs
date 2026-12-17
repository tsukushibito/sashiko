use super::*;
#[test]
fn rejects_paths_trailing_junk_and_oversized_requests() {
    for bad in ["", "a", "0123456789abcdef0123456789abcde/", "..\\case"] {
        assert!(path(bad).is_err());
    }
    assert!(receive(&mut &b"{}\n"[..], 2).is_err());
    assert!(receive(&mut &b"{}!\n"[..], 8).is_err());
    assert_eq!(receive(&mut &b"{}\n"[..], 3).unwrap(), json!({}));
}

#[test]
#[cfg(windows)]
fn owner_can_reattach_and_invalid_commands_do_not_terminate_the_host() {
    let token = id().unwrap();
    let server = token.clone();
    let worker = thread::spawn(move || {
        let mut ticks = 0;
        serve(
            server,
            |command| {
                match command {
                    Request::Step { ticks: n } => ticks += n,
                    Request::Status => (),
                    Request::Close => return Ok(json!({"closed":true})),
                    _ => return Err("rejected".into()),
                }
                Ok(json!({"ticks":ticks}))
            },
            || true,
        )
        .unwrap()
    });
    assert_eq!(client(&token, &Request::Status).unwrap()["ticks"], 0);
    client(&token, &Request::Step { ticks: 4 }).unwrap();
    assert!(client(&token, &Request::Resume).is_err());
    for _ in 0..16 {
        assert_eq!(client(&token, &Request::Status).unwrap()["ticks"], 4);
    }
    assert_eq!(client(&token, &Request::Close).unwrap()["closed"], true);
    worker.join().unwrap();
}
