//! Which output the dock lives on.

use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub priority: i64,
    /// Logical position and size.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The enabled outputs, primary first. KDE's order of outputs is not part of
/// what gpui knows about a display.
pub fn outputs() -> Vec<Output> {
    let run = Command::new("kscreen-doctor").arg("-j").output();
    let text = run.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    parse(&text)
}

fn parse(text: &str) -> Vec<Output> {
    let json: serde_json::Value = text
        .find('{')
        .and_then(|at| serde_json::from_str(&text[at..]).ok())
        .unwrap_or_default();
    let mut list: Vec<Output> = json["outputs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["enabled"] == true && o["connected"] == true)
        .map(|o| {
            let scale = o["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
            let int = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
            Output {
                name: o["name"].as_str().unwrap_or_default().into(),
                priority: o["priority"].as_i64().unwrap_or(i64::MAX),
                x: int(&o["pos"]["x"]) as i32,
                y: int(&o["pos"]["y"]) as i32,
                width: (int(&o["size"]["width"]) / scale).round() as i32,
                height: (int(&o["size"]["height"]) / scale).round() as i32,
            }
        })
        .collect();
    list.sort_by_key(|o| o.priority);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_the_primary_output_first() {
        let list = parse(
            r#"{"outputs":[
            {"name":"B","enabled":true,"connected":true,"priority":2,"scale":1.5,"pos":{"x":10,"y":0},"size":{"width":3000,"height":1500}},
            {"name":"A","enabled":true,"connected":true,"priority":1,"scale":1,"pos":{"x":0,"y":0},"size":{"width":100,"height":50}},
            {"name":"C","enabled":false,"connected":true,"priority":0}]}"#,
        );
        assert_eq!(list.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!((list[1].width, list[1].height), (2000, 1000));
    }
}
