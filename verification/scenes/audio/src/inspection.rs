//! Optional live inspection while the device independently advances the music.
use sashiko_audio_demo::Scene;
use sashiko_inspect::{Field, Journal, Kind, Object, ObjectId, Schema, Value, World};

pub struct Performance {
    scene: Scene,
    error: Option<String>,
}
impl Performance {
    pub fn new(scene: Scene) -> Self {
        Self { scene, error: None }
    }
}
impl World for Performance {
    type Facts = ();
    fn audio(&self) -> Option<serde_json::Value> {
        let mut report = sashiko_inspector_core::audio::report(&self.scene.audio);
        report["scene_error"] = serde_json::json!(self.error);
        Some(report)
    }
    fn schemas(&self) -> &'static [Schema] {
        &[Schema {
            id: "Score",
            version: 1,
            description: "Moving emitter and adaptive score",
            fields: &[Field {
                id: "section",
                kind: Kind::Number,
                unit: None,
                description: "Scheduled bar",
            }],
            events: &[],
        }]
    }
    fn find(
        &self,
        kind: Option<&str>,
        offset: usize,
        limit: usize,
        visit: &mut dyn FnMut(Object<'_>),
    ) {
        if offset == 0 && limit > 0 && kind.is_none_or(|k| k == "Score") {
            visit(Object {
                id: 1,
                kind: "Score",
                name: "Demo",
            });
        }
    }
    fn object_type(&self, id: ObjectId) -> Option<&'static str> {
        (id == 1).then_some("Score")
    }
    fn read(&self, id: ObjectId, field: &str) -> Option<Value<'_>> {
        (id == 1 && field == "section").then(|| Value::Number(self.scene.section() as f64))
    }
    fn step(&mut self, _: &mut dyn Journal<()>) -> Result<(), &'static str> {
        if self.error.is_none()
            && let Err(err) = self.scene.update()
        {
            self.error = Some(err.to_string());
        }
        // The scene error is part of the audio report for this observation.
        Ok(())
    }
}
