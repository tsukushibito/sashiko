use super::*;
use crate::jobs::Jobs;
use sashiko_inspect::{EventSchema, Field, Kind, Object, Schema};
use std::collections::BTreeMap;

struct Row {
    id: u64,
    hp: f64,
}

trait Storage {
    fn quality(&mut self) -> Option<&mut dyn sashiko_inspect::QualityPort> {
        None
    }
    fn new() -> Self;
    fn visit(&self, visit: &mut dyn FnMut(u64, f64));
    fn replace_first(&mut self);
}

struct Rows(Vec<Row>);
impl Storage for Rows {
    fn new() -> Self {
        Self(vec![Row { id: 1, hp: 10. }, Row { id: 2, hp: 20. }])
    }
    fn visit(&self, visit: &mut dyn FnMut(u64, f64)) {
        for r in &self.0 {
            visit(r.id, r.hp)
        }
    }
    fn replace_first(&mut self) {
        self.0.swap_remove(0);
        self.0.push(Row { id: 3, hp: 30. });
    }
}

// Separate component store; the entity's position in the query is not its identity.
struct Components {
    entities: Vec<u64>,
    health: BTreeMap<u64, f64>,
}
impl Storage for Components {
    fn new() -> Self {
        Self {
            entities: vec![1, 2],
            health: BTreeMap::from([(1, 10.), (2, 20.)]),
        }
    }
    fn visit(&self, visit: &mut dyn FnMut(u64, f64)) {
        for id in &self.entities {
            visit(*id, self.health[id])
        }
    }
    fn replace_first(&mut self) {
        self.entities = vec![3, 2];
        self.health.remove(&1);
        self.health.insert(3, 30.);
    }
}

struct Arena<S>(S);
impl<S: Storage> World for Arena<S> {
    type Facts = ();
    fn quality(&mut self) -> Option<&mut dyn sashiko_inspect::QualityPort> {
        self.0.quality()
    }
    fn audio(&self) -> Option<Value> {
        self.object_type(1).map(|_| json!({"stats":{"physical":2}}))
    }
    fn schemas(&self) -> &'static [Schema] {
        &[Schema {
            id: "Enemy",
            version: 1,
            description: "",
            fields: &[Field {
                id: "hp",
                kind: Kind::Number,
                unit: None,
                description: "Hit points",
            }],
            events: &[EventSchema {
                id: "removed",
                description: "",
                fields: &[],
            }],
        }]
    }
    fn find(
        &self,
        kind: Option<&str>,
        offset: usize,
        limit: usize,
        visit: &mut dyn FnMut(Object<'_>),
    ) {
        if kind.is_some_and(|k| k != "Enemy") {
            return;
        }
        let mut index = 0;
        self.0.visit(&mut |id, _| {
            if (offset..offset.saturating_add(limit)).contains(&index) {
                visit(Object {
                    id,
                    kind: "Enemy",
                    name: "Mob",
                })
            }
            index += 1;
        })
    }
    fn object_type(&self, id: u64) -> Option<&'static str> {
        self.read(id, "hp").map(|_| "Enemy")
    }
    fn read(&self, id: u64, field: &str) -> Option<FieldValue<'_>> {
        let mut hp = None;
        self.0.visit(&mut |entity, value| {
            if entity == id && field == "hp" {
                hp = Some(FieldValue::Number(value))
            }
        });
        hp
    }
    fn step(&mut self, events: &mut dyn Journal<()>) -> Result<()> {
        events.emit(Event {
            kind: "removed",
            subject: 1,
            actor: None,
            facts: (),
        });
        self.0.replace_first();
        Ok(())
    }
}

#[test]
fn quality_host_owns_steps_and_only_exposes_its_control_port() {
    struct Probe;
    impl Storage for Probe {
        fn new() -> Self {
            Self
        }
        fn visit(&self, _: &mut dyn FnMut(u64, f64)) {}
        fn replace_first(&mut self) {}
        fn quality(&mut self) -> Option<&mut dyn sashiko_inspect::QualityPort> {
            Some(self)
        }
    }
    impl sashiko_inspect::QualityPort for Probe {
        fn capabilities(&self) -> Value {
            json!({"version":1,"routes":["fixture"]})
        }
        fn command(&mut self, request: Value) -> Result<Value> {
            Ok(request)
        }
    }
    let mut session = Session::new(Arena(Probe));
    let now = Instant::now();
    let request = |value| serde_json::from_value(value).unwrap();
    let v = session
        .request(request(json!({"id":"1","op":"hello"})), now)
        .unwrap();
    assert_eq!(v["quality"]["routes"][0], "fixture");
    let pick = || request(json!({"id":"2","op":"quality","request":{"op":"pick","pixel":[5,6]}}));
    assert_eq!(
        session.request(pick(), now).unwrap()["pixel"],
        json!([5, 6])
    );
    assert_eq!(
        session.request(request(json!({"id":"3","op":"step","ticks":1})), now),
        Err("QA_EXCLUSIVE")
    );
    assert_eq!(session.tick(), 0);
    assert_eq!(
        Session::new(Arena(Rows::new())).request(pick(), now),
        Err("UNSUPPORTED")
    );
}

fn check_storage<S: Storage>() {
    let mut session = Session::new(Arena(S::new()));
    let start = Instant::now();
    let first = session.key(1);
    let second = session.key(2);
    let hp = vec!["hp".to_owned()];
    let snap = session
        .snapshot(
            &BTreeMap::from([(first.clone(), hp.clone()), (second.clone(), hp.clone())]),
            10,
            start,
            false,
        )
        .unwrap();
    session.selected = Some((1, json!({"frame":"1","tick":"0"})));
    session.step().unwrap();
    assert_eq!(session.selection()["state"], "OBJECT_GONE");
    assert_eq!(session.selection()["object"], first);
    assert_eq!(session.read(&first, &hp, None, start), Err("OBJECT_GONE"));
    assert_eq!(
        session.read(&second, &hp, None, start).unwrap()["values"]["hp"],
        20.
    );
    let token = snap["id"].as_str();
    assert_eq!(
        session.read(&first, &hp, token, start).unwrap()["values"]["hp"],
        10.
    );
    assert_eq!(
        session.read(&first, &hp, token, start + Duration::from_millis(10)),
        Err("SNAPSHOT_EXPIRED")
    );
    assert_eq!(
        Session::new(Arena(S::new())).object_id(&first),
        Err("OBJECT_GONE")
    );
}

#[test]
fn audio_is_discovered_only_while_the_host_provides_it() {
    let mut session = Session::new(Arena(Rows::new()));
    let op = |name: &str| serde_json::from_value(json!({"id":"audio-test","op":name})).unwrap();
    let now = Instant::now();
    let hello = session.request(op("hello"), now).unwrap();
    assert!(
        hello["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("audio"))
    );
    assert_eq!(
        session.request(op("audio"), now).unwrap()["stats"]["physical"],
        2
    );
    session.step().unwrap();
    let hello = session.request(op("hello"), now).unwrap();
    assert!(
        !hello["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("audio"))
    );
    assert_eq!(session.request(op("audio"), now), Err("AUDIO_UNAVAILABLE"));
}

#[test]
fn same_handles_and_projections_for_rows_and_components() {
    check_storage::<Rows>();
    check_storage::<Components>();
}

#[test]
fn cancelling_and_reusing_a_watch_preserves_the_world_and_journal() {
    let mut session = Session::new(Arena(Rows::new()));
    for _ in 0..=SUBSCRIPTIONS {
        session.watch("observer", "removed").unwrap();
        session.step().unwrap();
        session.cancel("observer").unwrap();
        let ended = session.poll().unwrap().into_json();
        assert_eq!(ended["id"], "observer");
        assert_eq!(
            ended["result"],
            json!({"state":"ended","reason":"cancelled"})
        );
        assert_eq!(session.cancel("observer"), Err("UNKNOWN_SUBSCRIPTION"));
    }
    assert_eq!(session.tick(), SUBSCRIPTIONS as u64 + 1);
    assert_eq!(session.world().object_type(3), Some("Enemy"));
    let replay =
        serde_json::from_value(json!({"op":"watch","id":"replay","event":"removed","since":"0"}))
            .unwrap();
    session.request(replay, Instant::now()).unwrap();
    assert_eq!(
        session.poll().unwrap().into_json()["result"]["event"]["tick"],
        "1"
    );
}

#[test]
fn live_snapshots_are_not_evicted_to_make_room() {
    let mut session = Session::new(Arena(Rows::new()));
    let now = Instant::now();
    let projection = BTreeMap::from([(session.key(1), vec!["hp".to_owned()])]);
    for _ in 0..SNAPSHOTS {
        session.snapshot(&projection, 10, now, false).unwrap();
    }
    assert_eq!(
        session.snapshot(&projection, 10, now, false),
        Err("CAPACITY")
    );
    assert!(
        session
            .snapshot(&projection, 10, now + Duration::from_millis(10), false)
            .is_ok()
    );
}

#[test]
fn armed_wait_pins_a_transient_event_before_the_ring_wraps() {
    let mut s = Session::new(Arena(Rows::new()));
    let request = serde_json::from_value(
        json!({"id":"condition","op":"wait","event":"removed","pause":true}),
    )
    .unwrap();
    s.request(request, Instant::now()).unwrap();
    let mut journal = Recorder {
        history: &mut s.journal,
        subscriptions: &mut s.subscriptions,
    };
    for id in 0..=HISTORY as u64 {
        journal.emit(Event {
            kind: "removed",
            subject: id,
            actor: None,
            facts: (),
        });
    }
    let terminal = s.poll().unwrap().into_json();
    assert_eq!(terminal["result"]["event"]["sequence"], "1");
    assert_eq!(terminal["result"]["event"]["self"], s.key(0));
}

#[test]
fn batch_stops_at_wait_boundary_and_unregistered_hosts_reject_input() {
    let mut s = Session::new(Arena(Rows::new()));
    let op = |v| serde_json::from_value(v).unwrap();
    let now = Instant::now();
    assert_eq!(
        s.request(op(json!({"id":"a","op":"input.reset"})), now),
        Err("UNSUPPORTED")
    );
    for ticks in [0, 601] {
        assert_eq!(
            s.request(op(json!({"id":"s","op":"step","ticks":ticks})), now),
            Err("BAD_TICKS")
        );
    }
    s.request(
        op(json!({"id":"sub","op":"wait","event":"removed","pause":true})),
        now,
    )
    .unwrap();
    let batch = || op(json!({"id":"s","op":"step","ticks":5}));
    assert_eq!(s.request(batch(), now).unwrap()["tick"], "1");
    assert!(s.is_paused());
    assert_eq!(
        s.poll().unwrap().into_json()["result"]["event"]["tick"],
        "1"
    );
    assert_eq!(s.request(batch(), now).unwrap()["tick"], "6");
    s.set_paused(false).unwrap();
    assert_eq!(s.request(batch(), now), Err("RUNNING"));
}

fn capture_jobs() -> Jobs {
    use crate::jobs::Capabilities;
    Jobs::new(
        Capabilities {
            actions: vec![Action::Screenshot, Action::Sequence],
            views: vec!["main".into()],
            stages: vec!["final_srgb_ui".into()],
            layers: vec![],
            depth_limit: None,
            video_unavailable: None,
            clip_unavailable: None,
        },
        std::num::NonZeroUsize::MIN,
    )
}

#[test]
fn a_screenshot_pins_the_requested_tick_until_the_host_finishes() {
    use crate::jobs::Status;
    let mut s = Session::new(Arena(Rows::new())).with_jobs(capture_jobs());
    let op = |v| serde_json::from_value(v).unwrap();
    let now = Instant::now();
    let capture = || {
        op(
            json!({"id":"q","op":"capture","request":{"action":"screenshot","view":"main","stage":"final_srgb_ui"}}),
        )
    };
    s.set_paused(false).unwrap();
    assert_eq!(s.request(capture(), now), Err("RUNNING"));
    s.set_paused(true).unwrap();
    assert_eq!(s.request(capture(), now).unwrap()["requested_tick"], "0");
    assert_eq!(s.step(), Err("CAPTURE_PENDING"));
    let ticket = s.jobs().unwrap().take().unwrap();
    assert_eq!(s.set_paused(false), Err("CAPTURE_PENDING"));
    assert!(s.is_paused());
    assert_eq!(s.tick(), ticket.requested_tick);
    for name in ["step", "resume"] {
        assert_eq!(
            s.request(op(json!({"id":"s","op":name})), now),
            Err("CAPTURE_PENDING")
        );
    }
    s.jobs()
        .unwrap()
        .update(
            ticket.id,
            Status::Failed {
                reason: "disk".into(),
            },
        )
        .unwrap();
    assert_eq!(
        s.request(op(json!({"id":"s","op":"step"})), now).unwrap()["tick"],
        "1"
    );
}

#[test]
fn only_the_running_sequence_can_advance_and_only_as_far_as_requested() {
    use crate::jobs::{CaptureRequest, Status};
    let mut s = Session::new(Arena(Rows::new())).with_jobs(capture_jobs());
    let now = Instant::now();
    let mut request = CaptureRequest::new(Action::Sequence);
    request.fps = Some(30);
    request.ticks = Some(2);
    let id = s.jobs().unwrap().submit(0, request.clone()).unwrap();
    assert_eq!(s.step_sequence(id), Err("BAD_JOB_STATE"));
    assert_eq!(
        s.jobs().unwrap().submit(0, request.clone()),
        Err("CAPTURE_PENDING")
    );
    assert_eq!(s.jobs().unwrap().take().unwrap().id, id);
    for commands in [
        json!({"op":"input.reset","id":"r"}),
        json!({"op":"wait","pause":true,"event":"removed","id":"w"}),
        json!({"op":"resume","id":"c"}),
        json!({"op":"step","id":"s"}),
    ] {
        assert_eq!(
            s.request(serde_json::from_value(commands).unwrap(), now),
            Err("CAPTURE_PENDING")
        );
    }
    assert_eq!(s.step_sequence(id + 1), Err("BAD_JOB_STATE"));
    s.step_sequence(id).unwrap();
    s.step_sequence(id).unwrap();
    assert_eq!(s.step_sequence(id), Err("BAD_JOB_STATE"));
    assert_eq!(s.tick(), 2);
    assert!(s.is_paused());
    s.jobs()
        .unwrap()
        .update(
            id,
            Status::Recorded {
                first_frame: "0".into(),
                frames: 1,
                end_tick: "2".into(),
                fps: 30,
            },
        )
        .unwrap();
    s.step().unwrap();
    request.ticks = Some(0);
    let still = s.jobs().unwrap().submit(3, request).unwrap();
    s.jobs().unwrap().take().unwrap();
    assert_eq!(s.step_sequence(still), Err("BAD_JOB_STATE"));
}
