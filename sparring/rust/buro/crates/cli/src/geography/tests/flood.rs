//! Compare every scheduled result with the same walk run unconditionally.
use super::*;

#[derive(Default)]
struct Pair {
    actual: Geography,
    reference: Geography,
}

impl Pair {
    fn advance(&mut self, v: &Value, searched: bool, origin: u32) {
        let w = World::read(v).unwrap();
        let before = self.actual.delta.searches;
        self.reference.delta.rebuild = true;
        self.reference.update(&w);
        self.actual.update(&w);
        let a = &self.actual;
        let b = &self.reference;
        assert_eq!(a.delta.searches - before, usize::from(searched), "{v}");
        assert_eq!(a.flood_origin, Some((w.home, origin)), "{v}");
        assert_eq!(a.flood_origin, b.flood_origin, "{v}");
        assert_eq!(a.dirty, b.dirty, "{v}");
        assert_eq!(a.front, b.front, "{v}");
        assert!(a.dist == b.dist, "reach or distance changed at {v}");
        assert!(
            a.land == b.land && a.last_seen == b.last_seen && a.visible_at == b.visible_at,
            "observation changed at {v}"
        );
    }
}

fn covered(frame: u32, ground: &str) -> Value {
    let mut v = view(frame, ground);
    v["terrain"] = json!([{"x":12,"y":7,"kind":3}]);
    v
}

#[test]
fn repeated_clear_or_rough_ground_under_the_same_obstacle_keeps_the_refresh_clock() {
    for row in ["gggggggggggg", "nnnnnnnnnnnn"] {
        let mut p = Pair::default();
        p.advance(&covered(16, row), true, 16);
        p.advance(&covered(32, row), false, 16);
        p.advance(&covered(144, row), false, 144);
        assert!(!p.actual.land_reachable(Cell(19, 7)));
        p.advance(&view(160, row), false, 144);
        p.advance(&view(256, row), false, 144);
        p.advance(&view(272, row), true, 272);
        assert!(p.actual.land_reachable(Cell(19, 7)));
        p.advance(&covered(288, row), false, 272);
        p.advance(&view(304, row), false, 272);
        p.advance(&view(400, row), false, 400);
        assert!(p.actual.land_reachable(Cell(19, 7)));
    }
}

#[test]
fn different_cells_cannot_cancel_each_other_and_new_discoveries_force_a_search() {
    let row = "gggggggggggg";
    let mut p = Pair::default();
    p.advance(&covered(16, row), true, 16);
    let mut v = covered(144, row);
    v["terrain"][0]["x"] = 15.into();
    p.advance(&v, true, 144);
    assert!(p.actual.land_reachable(Cell(14, 7)) && !p.actual.land_reachable(Cell(15, 7)));
    v["frame"] = 272.into();
    v["exploredTerrain"][0]["cells"] = "ggggggggggggg".into();
    p.advance(&v, true, 272);
    assert!(p.actual.visible(Cell(20, 7)));
}

#[test]
fn static_terrain_new_home_clock_rewind_and_a_changed_rim_force_the_old_search() {
    let row = "gggggggggggg";
    let mut p = Pair {
        actual: corridor(),
        reference: corridor(),
    };
    p.advance(&covered(16, row), true, 16);
    p.advance(&covered(144, row), true, 144);

    let mut p = Pair::default();
    p.advance(&covered(16, row), true, 16);
    p.actual.atlas.rim = Some((80, 80));
    p.reference.atlas.rim = p.actual.atlas.rim;
    p.advance(&covered(144, row), true, 144);
    p.advance(&covered(272, row), false, 272);
    p.advance(&covered(208, row), true, 208);
    let mut moved = covered(224, row);
    moved["rally"] = json!([16, 7]);
    p.advance(&moved, true, 224);
    assert!(p.actual.land_reachable(Cell(19, 7)) && !p.actual.land_reachable(Cell(8, 7)));
}

#[test]
fn too_many_flips_fall_back_to_the_exact_walk() {
    let mut p = Pair::default();
    for frame in [16, 144] {
        let mut v = view(frame, &"g".repeat(128));
        v["terrain"] = Value::Array((12..112).map(|x| json!({"x":x,"y":7,"kind":3})).collect());
        p.advance(&v, true, frame);
    }
}

#[test]
fn passable_repaint_does_not_reset_the_clock_and_a_reachable_move_waits() {
    let mut p = Pair::default();
    p.advance(&view(16, "gggggggggggg"), true, 16);
    p.advance(&view(144, "nnnnnnnnnnnn"), false, 16);
    p.advance(&covered(160, "nnnnnnnnnnnn"), true, 160);
    let mut v = covered(176, "nnnnnnnnnnnn");
    v["rally"] = json!([10, 7]);
    let w = World::read(&v).unwrap();
    for m in [&mut p.actual, &mut p.reference] {
        m.update(&w);
        assert_eq!(m.flood_origin, Some((Cell(8, 7), 160)));
    }
    v["frame"] = 288.into();
    p.advance(&v, true, 288);
    assert_eq!(p.actual.dist[idx(Cell(8, 7)).unwrap()], 2);
}
