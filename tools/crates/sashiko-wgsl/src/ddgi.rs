//! Recover uniform workgroup builtins through Naga's private entry wrapper.
use anyhow::{Context, Result, ensure};

pub(super) fn normalize(text: &str) -> Result<String> {
    let (head, rest) = text
        .split_once("fn main_1() {")
        .context("missing DDGI entry")?;
    let (body, wrapper) = rest
        .split_once("@compute")
        .context("missing compute wrapper")?;
    let mut body = body.to_owned();
    let mut params = Vec::new();
    let mut args = Vec::new();
    for name in ["gl_WorkGroupID", "gl_NumWorkGroups"] {
        let private = format!("{name}_1");
        if body.contains(&private) {
            body = body.replace(&private, &format!("{name}Arg"));
            params.push(format!("{name}Arg: vec3<u32>"));
            args.push(name);
        }
    }
    ensure!(
        wrapper.matches("main_1();").count() == 1,
        "unexpected DDGI wrapper"
    );
    let wrapper = wrapper.replace("main_1();", &format!("main_1({});", args.join(", ")));
    let mut source = format!(
        "{head}fn main_1({}) {{{body}@compute{wrapper}",
        params.join(", ")
    );
    if source.contains("fn ddgiUniform") {
        let re = regex::Regex::new(
            r"workgroupBarrier\(\);\s*let (\w+) = ddgiDecision;\s*(\w+ = (\w+);)\s*workgroupBarrier\(\);",
        )?;
        let mut matches = re.captures_iter(&source);
        let m = matches.next().context("missing DDGI decision")?;
        ensure!(
            m[1] == m[3] && matches.next().is_none(),
            "unexpected DDGI decision"
        );
        source = re
            .replace(&source, "let $1 = workgroupUniformLoad(&ddgiDecision); $2")
            .into_owned();
    }
    Ok(source.replace(
        "340282350000000000000000000000000000000f",
        "0x1.fffffep+127f",
    ))
}
