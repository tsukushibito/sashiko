//! One NDJSON session per editor. All paths are local to the launching user.
mod offline;
mod protocol;
mod session;
mod wave;
use serde_json::{Value, json};
use session::Studio;
use std::io::{self, BufRead};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn respond(studio: &mut Studio, line: &str) -> Value {
    match serde_json::from_str(line)
        .map_err(Into::into)
        .and_then(|q| studio.request(q))
    {
        Ok(v) => json!({"result":v}),
        Err(e) => json!({"error":e.to_string()}),
    }
}

fn main() -> Result<()> {
    let mut studio = Studio::new(Default::default())?;
    for line in io::stdin().lock().lines() {
        println!("{}", respond(&mut studio, &line?));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_operations_keep_the_last_accepted_graph() {
        let mut studio = Studio::new(Default::default()).unwrap();
        let query = r#"{"op":"graph"}"#;
        let mut graph = respond(&mut studio, query)["result"].take();
        graph[1]["name"] = json!("Score");
        let configure = |g: &Value| json!({"op": "configure", "graph": g}).to_string();
        assert_eq!(respond(&mut studio, &configure(&graph))["result"], true);

        let mut cyclic = graph.clone();
        cyclic[1]["parent"] = json!(1);
        assert!(respond(&mut studio, &configure(&cyclic))["error"].is_string());
        assert!(respond(&mut studio, r#"{"op":"stop","fade":"oops"}"#)["error"].is_string());
        assert_eq!(respond(&mut studio, query)["result"], graph);
    }
}
