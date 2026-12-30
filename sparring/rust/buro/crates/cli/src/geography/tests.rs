mod flood;
use super::*;
use serde_json::{Value, json};

fn view(frame: u32, cells: &str) -> Value {
    json!({"tick":frame/16,"frame":frame,"rally":[8,7],"units":[],"buildings":[],"actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
    "exploredTerrain":[{"x":8,"y":7,"cells":cells}]})
}

fn corridor() -> Geography {
    let mut g = Geography::default();
    g.atlas.map_hash = "geometry".into();
    g.atlas.rules_hash = "rules".into();
    g.import(&json!({"schema":1,"source":"geometry","rules":"rules","theater":"test","rows":[[7,8,12,3,0]]})).unwrap();
    g
}

#[test]
fn only_a_current_ground_sample_certifies_the_level_of_a_new_foundation() {
    let mut g = Geography::default();
    let p = Cell(8, 7);
    let q = Cell(9, 7);
    let row = |x: i32, h: i32| json!({"x":x,"y":7,"kind":0,"siteFlags":256,"height":h});
    for (frame, rows, known, same) in [
        (16, json!([row(8, 3), row(9, 4)]), Some(3), false),
        (32, json!([]), None, true),
        (48, json!([row(8, 3), row(9, 3)]), Some(3), true),
        (64, json!([row(8, 300), row(9, 3)]), None, false),
        (80, json!([row(8, 0), row(9, 0)]), Some(0), true),
    ] {
        let mut v = view(frame, "gg");
        v["terrain"] = rows;
        let w = World::read(&v).unwrap();
        g.update(&w);
        assert_eq!(g.foundation_level(p), known, "{frame}");
        assert_eq!(
            g.foundation_flags(p),
            (frame != 32).then_some(256),
            "{frame}"
        );
        assert_eq!(g.level_foundation(p, q), same, "{frame}");
        assert_eq!(g.buildable(&w, p, (2, 1)), same, "{frame}");
        assert!(
            !g.has_terrain(),
            "one observation must not enable static routing"
        );
    }
    let mut v = view(96, "gg");
    v["obstacles"] = json!([7 * 512 + 8, 256]);
    g.update(&World::read(&v).unwrap());
    assert_eq!(g.foundation_level(p), None);
    assert_eq!(g.foundation_flags(p), Some(256));
    assert_eq!(g.foundation_level(Cell(-1, 7)), None);
    g.surveyed = false;
    assert_eq!(g.foundation_flags(p), None);
    let mut atlas = corridor();
    v["terrain"] = json!([row(8, 6), row(9, 1)]);
    atlas.update(&World::read(&v).unwrap());
    assert_eq!(atlas.foundation_level(p), Some(0));
    assert!(atlas.level_foundation(p, q));
}

#[test]
fn static_geometry_allows_route_estimates_but_is_not_observation() {
    let mut g = corridor();
    let v = view(16, "gggggg");
    g.update(&World::read(&v).unwrap());
    assert_eq!(g.front, [Cell(13, 7)]);
    assert_eq!(g.dist[idx(Cell(19, 7)).unwrap()], 11);
    assert!(!g.visible(Cell(14, 7)));
    assert_eq!(g.age(Cell(14, 7), 16), None);
    let v = view(144, "000000gggggg");
    g.update(&World::read(&v).unwrap());
    assert!(g.front.is_empty());
    assert_eq!(g.age(Cell(13, 7), 144), Some(128));
}

#[test]
fn unscouted_requires_inside_hidden_and_stale() {
    let mut g = corridor();
    let v = view(16, "gggggg");
    g.update(&World::read(&v).unwrap());
    assert!(g.visible(Cell(13, 7)));
    assert!(!g.unscouted(Cell(13, 7), 16, 0));
    assert!(g.unscouted(Cell(14, 7), 16, 0));
    let v = view(144, "000000gggggg");
    g.update(&World::read(&v).unwrap());
    assert_eq!(g.age(Cell(13, 7), 144), Some(128));
    assert!(g.unscouted(Cell(13, 7), 144, 128));
    assert!(!g.unscouted(Cell(13, 7), 144, 129));
    assert!(!g.unscouted(Cell(-1, 0), 144, 0));
    assert!(!g.unscouted(Cell(512, 0), 144, 0));
}

#[test]
fn empty_frontier_is_cached_until_walkability_or_origin_changes() {
    let mut g = corridor();
    for f in (0..=640).step_by(16) {
        let v = view(f, "gggggggggggg");
        g.update(&World::read(&v).unwrap());
    }
    assert!(g.front.is_empty());
    assert_eq!(g.flood_origin, Some((Cell(8, 7), 0)));
    let v = view(656, "ggggiggggggg");
    g.update(&World::read(&v).unwrap());
    assert_eq!(g.flood_origin, Some((Cell(8, 7), 656)));
    assert_eq!(g.dist[idx(Cell(19, 7)).unwrap()], u16::MAX);
    let mut v = view(672, "ggggiggggggg");
    v["rally"] = json!([19, 7]);
    g.update(&World::read(&v).unwrap());
    assert_eq!(g.flood_origin, Some((Cell(19, 7), 672)));
    assert_eq!(g.dist[idx(Cell(8, 7)).unwrap()], u16::MAX);
}

#[test]
fn an_ore_sample_after_the_first_512_can_block_a_site_and_fund_a_harvest() {
    let mut v = view(0, "gggggggggggg");
    let mut rows: Vec<_> = (0..640)
        .map(|i| json!({"kind":5,"x":16+i%32,"y":30+i/32}))
        .collect();
    rows.push(json!({"kind":5,"x":11,"y":7,"gems":true}));
    v["terrain"] = Value::Array(rows);
    let mut g = corridor();
    for _ in 0..2 {
        let w = World::read(&v).unwrap();
        g.update(&w);
        assert_eq!(w.ore_at(Cell(11, 7)), Some(true));
        assert_eq!(w.ore_at(Cell(16, 30)), Some(false));
        assert_eq!(w.ore_at(Cell(12, 7)), None);
        assert_eq!(w.ores.len(), 641);
        assert!(!g.buildable(&w, Cell(10, 7), (2, 1)));
        assert!(g.buildable(&w, Cell(12, 7), (2, 1)));
        v["terrain"].as_array_mut().unwrap().reverse();
    }
}
