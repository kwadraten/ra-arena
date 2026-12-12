#[path = "../../../../protocol/generated/rust/model.rs"]
mod model;

#[test]
fn json_preserves_public_view_with_extension_fields() {
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/protocol/view4.json")).unwrap();
    let mut extended = expected.clone();
    extended["future"] = serde_json::json!([1, 2]);
    let view: model::BotView = serde_json::from_value(extended).unwrap();
    assert_eq!(view.units[0].type_.as_deref(), Some("FV"));
    assert_eq!(view.allies.as_ref().unwrap()[0].veterancy, Some(1));
    assert_eq!(serde_json::to_value(view).unwrap(), expected);
}
