use anynote_editor::board::{ElementKind, Scene};
use serde_json::{Value, json};

const INPUT: &str = include_str!("../../../tests/fixtures/rust-migration/corpus/scene-input.json");
const READBACK: &str =
    include_str!("../../../tests/fixtures/rust-migration/corpus/scene-readback.json");

#[test]
fn scenes_preserve_json_and_expose_resource_fields() {
    for source in [INPUT, READBACK] {
        let scene = Scene::parse(source).unwrap();
        assert_eq!(
            scene.to_json(),
            serde_json::from_str::<Value>(source).unwrap()
        );
        assert_eq!(scene.elements().len(), 11);
        assert_eq!(
            scene.element("element-3").unwrap().kind(),
            ElementKind::Text
        );
        assert_eq!(
            scene.element("element-7").unwrap().field("fileId"),
            Some(&json!("sample"))
        );
    }
}

#[test]
fn unknown_scene_fields_survive_roundtrip() {
    let mut value: Value = serde_json::from_str(INPUT).unwrap();
    value["future"] = json!({"nested":[null,9007199254740993_u64,{"opaque":"原文"}]});
    value["elements"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"future","type":"future-shape","opaque":[1,2]}));
    assert_eq!(Scene::from_json(value.clone()).unwrap().to_json(), value);
}

#[test]
fn malformed_scenes_are_rejected() {
    for value in [
        json!({}),
        json!({"elements":{}}),
        json!({"elements":[],"files":[]}),
        json!({"elements":[],"appState":[]}),
    ] {
        assert!(Scene::from_json(value).is_err());
    }
    let mut value: Value = serde_json::from_str(INPUT).unwrap();
    value["elements"][1]["id"] = json!("element-0");
    assert!(Scene::from_json(value).is_err());
    for invalid in [json!(-1), json!("1"), Value::Null] {
        let mut value: Value = serde_json::from_str(INPUT).unwrap();
        value["elements"][0]["width"] = invalid;
        assert!(Scene::from_json(value).is_err());
    }
}
