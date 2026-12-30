//! Visible terrain dominates crowded observations. Project its scalar fields
//! while reading the JSON, so thousands of cells do not each own a map and
//! a zone vector. Knowledge, coordinates and visibility remain game concerns.
use serde_core::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

#[derive(Debug, Default, PartialEq)]
pub struct Sample {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub kind: Option<i32>,
    pub height: Option<i8>,
    pub ore: Option<i64>,
    pub site_flags: Option<i32>,
    pub gems: bool,
    pub object: String,
    pub overlay: String,
}

impl Sample {
    /// Decode the same representation from a local JSON scenario.
    pub fn from_view(view: &Value) -> serde_json::Result<Vec<Self>> {
        Vec::deserialize(&view["terrain"])
    }
}

struct Observation(Value, Vec<Sample>);

pub(crate) fn decode(buf: &[u8]) -> serde_json::Result<(Value, Vec<Sample>)> {
    // Ignored fields must also be legal UTF-8.
    let text = std::str::from_utf8(buf).map_err(<serde_json::Error as de::Error>::custom)?;
    let Observation(view, terrain) = serde_json::from_str(text)?;
    Ok((view, terrain))
}

impl<'de> Deserialize<'de> for Observation {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Frame;
        impl<'de> Visitor<'de> for Frame {
            type Value = Observation;

            fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
                out.write_str("an observation with a terrain array")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Observation, A::Error> {
                let mut rest = Map::new();
                let mut terrain = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key == "terrain" {
                        terrain = Some(map.next_value()?);
                    } else {
                        rest.insert(key, map.next_value()?);
                    }
                }
                let cells = terrain.ok_or_else(|| de::Error::missing_field("terrain"))?;
                Ok(Observation(Value::Object(rest), cells))
            }
        }
        d.deserialize_map(Frame)
    }
}

/// Identifier visitor accepts escaped keys without allocating for ordinary
/// ones. A future referee may add fields to individual rows.
enum Key {
    X,
    Y,
    Kind,
    Height,
    Ore,
    Gems,
    Object,
    Overlay,
    SiteFlags,
    Other,
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Name;
        impl Visitor<'_> for Name {
            type Value = Key;

            fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
                out.write_str("a terrain field name")
            }

            fn visit_str<E>(self, key: &str) -> Result<Key, E> {
                Ok(match key {
                    "x" => Key::X,
                    "y" => Key::Y,
                    "kind" => Key::Kind,
                    "height" => Key::Height,
                    "ore" => Key::Ore,
                    "siteFlags" => Key::SiteFlags,
                    "gems" => Key::Gems,
                    "object" => Key::Object,
                    "overlay" => Key::Overlay,
                    _ => Key::Other,
                })
            }
        }
        d.deserialize_identifier(Name)
    }
}

fn integer(v: Value) -> Option<i32> {
    v.as_i64().and_then(|n| n.try_into().ok())
}

fn label(v: Value) -> String {
    if let Value::String(s) = v {
        s
    } else {
        String::new()
    }
}

impl<'de> Deserialize<'de> for Sample {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Row;
        impl<'de> Visitor<'de> for Row {
            type Value = Sample;

            fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
                out.write_str("a terrain sample")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Sample, A::Error> {
                let mut row = Sample::default();
                while let Some(key) = map.next_key::<Key>()? {
                    match key {
                        Key::X => row.x = integer(map.next_value()?),
                        Key::Y => row.y = integer(map.next_value()?),
                        Key::Kind => row.kind = integer(map.next_value()?),
                        Key::Height => {
                            row.height = integer(map.next_value()?).and_then(|n| n.try_into().ok())
                        }
                        Key::SiteFlags => row.site_flags = integer(map.next_value()?),
                        Key::Gems => row.gems = map.next_value::<Value>()? == true,
                        Key::Ore => row.ore = map.next_value::<Value>()?.as_i64(),
                        Key::Object => row.object = label(map.next_value()?),
                        Key::Overlay => row.overlay = label(map.next_value()?),
                        Key::Other => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(row)
            }
        }
        d.deserialize_map(Row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Wishes, run_mode, run_observed};
    use serde_json::json;

    #[test]
    fn sampled_fields_ignore_order_and_preserve_unknown_values_outside_the_grid() {
        let raw = br#"{"tick":11,"terrain":[{"ore":-1,"y":511,"k\u0069nd":5,"gems":true,
            "zones":[0,1,[],{}],"height":6,"siteFlags":999,"object":"TREE","overlay":"BOX","x":0},
            {"x":512,"y":-1,"ore":5000000000,"height":256,"siteFlags":null,"kind":-2147483649,
            "gems":1,"object":false,"overlay":3},{}],"future":{"terrain":[1,2]}}"#;
        let (v, rows) = decode(raw).unwrap();
        assert_eq!(v, json!({"tick":11,"future":{"terrain":[1,2]}}));
        let expected = [
            Sample {
                x: Some(0),
                y: Some(511),
                kind: Some(5),
                height: Some(6),
                ore: Some(-1),
                gems: true,
                object: "TREE".into(),
                overlay: "BOX".into(),
                site_flags: Some(999),
            },
            Sample {
                x: Some(512),
                y: Some(-1),
                ore: Some(5_000_000_000),
                ..Sample::default()
            },
            Sample::default(),
        ];
        assert_eq!(rows, expected);
        let original: Value = serde_json::from_slice(raw).unwrap();
        assert_eq!(Sample::from_view(&original).unwrap(), expected);
    }

    #[test]
    fn malformed_grids_do_not_turn_into_empty_observations() {
        for raw in [
            &br#"{}"#[..],
            br#"{"terrain":null}"#,
            br#"{"terrain":{}}"#,
            br#"{"terrain":[{}"#,
            br#"{"terrain":[false]}"#,
            br#"{"terrain":[{"zones":[1,]}]}"#,
            br#"{"terrain":[]}{}"#,
            b"{\"terrain\":[{\"future\":\"\xff\"}]}",
        ] {
            assert!(decode(raw).is_err(), "{raw:?}");
        }
        let (v, rows) = decode(br#"{"terrain":[],"tick":55}"#).unwrap();
        assert_eq!(v["tick"], 55);
        assert!(rows.is_empty());
    }

    #[test]
    fn crowded_and_empty_steps_have_the_same_order_aliases_as_the_full_decoder() {
        let mut cells = vec![json!({"kind":2,"x":1,"y":0,"ore":0,"zones":[-1,1,-1]}); 4096];
        cells[4095] = json!({"x":511,"y":511,"kind":5,"ore":300,"gems":true});
        let mut frame = json!({"tick":7,"actions":[],"terrain":cells,
            "production":[{"type":"A","state":"ready"}],
            "placeable":[{"type":"A","category":"building","keys":[1027]}]});
        let mut data = format!("BOOT\r\n{frame}\n");
        frame["terrain"] = json!([]);
        frame["tick"] = json!(8);
        data.push_str(&format!("{frame}\n"));
        let wishes = Wishes {
            sites: true,
            match_info: true,
        };
        let mut original = vec![];
        let mut converted = vec![];
        let mut full = vec![];
        let mut projected = vec![];
        let decide = |view: &Value| Ok(vec![view["actions"][0]["id"].as_str().unwrap().to_owned()]);
        run_mode(data.as_bytes(), &mut original, wishes, |view| {
            let mut base = view.clone();
            base.as_object_mut().unwrap().remove("terrain");
            full.push(base);
            decide(view)
        })
        .unwrap();
        run_observed(data.as_bytes(), &mut converted, wishes, |view, rows| {
            projected.push(view.clone());
            if view["tick"] == 7 {
                assert_eq!(rows.len(), 4096);
                assert_eq!(rows[4095].ore, Some(300));
                assert!(rows[4095].gems);
            } else {
                assert!(rows.is_empty());
            }
            decide(view)
        })
        .unwrap();
        assert_eq!(original, converted);
        assert_eq!(full, projected);
        let answer = String::from_utf8(converted).unwrap();
        assert!(answer.contains("r:7:place:A:3:2"));
        assert!(answer.contains("r:8:place:A:3:2"));
    }
}
