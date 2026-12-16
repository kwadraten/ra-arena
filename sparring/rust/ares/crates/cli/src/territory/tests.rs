use super::*;
use crate::{
    geography::Geography, memory::Estimate, rules::Book, strategic::Intel, tracking::Registry,
};
fn board() -> Geography {
    let mut g = Geography::default();
    g.atlas.starts = vec![Cell(10, 10), Cell(60, 10), Cell(60, 60), Cell(10, 60)];
    for p in [Cell(35, 35), Cell(18, 10), Cell(40, 12), Cell(51, 24)] {
        g.atlas.fields.push(Field {
            pos: p,
            cells: 32,
            gems: 12,
        });
    }
    g
}
fn view() -> Value {
    json!({"tick":0,"frame":0,"maxOrdersPerStep":4,"rally":[30,30],"actions":[],"units":[],
        "buildings":[{"id":"y","type":"NACNST","category":"building","x":10,"y":10}],
        "enemies":[],"production":[],"terrain":[],"neutralBuildings":[],"exploredTerrain":[],"players":[{"name":"us","own":true},{"name":"a","own":false},
          {"name":"b","own":false},{"name":"c","own":false}]})
}
fn snapshot(s: &mut Survey, g: &Geography, v: &Value, known: bool) -> Rc<Picture> {
    let w = World::read(v).unwrap();
    let b = Book::default();
    let ids = Registry::default().advance(&w, &b);
    let mut intel = Intel::read(&w, &b, Default::default());
    if known {
        intel.knowledge.enemies.insert(
            "a".into(),
            Estimate {
                capital: Some(Cell(60, 10)),
                ..Default::default()
            },
        );
    }
    let t = Turn {
        w: &w,
        map: g,
        ids: &ids,
        book: &b,
        intel: &intel,
        policy: Default::default(),
    };
    s.update(&t, &Default::default(), &Default::default())
}
#[test]
fn roster_removes_allies_and_defeated_rivals_without_waiting_for_cache_expiry() {
    let mut s = Survey::default();
    let mut v = view();
    let g = board();
    let four = snapshot(&mut s, &g, &v, false);
    let center = Cell(35, 35);
    assert_eq!((four.rivals, four.located, four.approaches), (3, 0, 3));
    assert!(four.ratings[&center].rating.exposure > 0);
    v["allies"] = json!([{"type":"GACNST","owner":"b","x":60,"y":60}]);
    v["players"][3]["defeated"] = json!(true);
    v["frame"] = json!(16);
    let team = snapshot(&mut s, &g, &v, false);
    assert_eq!((team.rivals, team.approaches), (1, 2));
    assert_eq!(team.ratings[&center].rating.exposure, 0);
    assert!(team.ratings[&center].rating.control > four.ratings[&center].rating.control);
    v["allies"] = json!([]);
    v["frame"] = json!(32);
    let seen = snapshot(&mut s, &g, &v, true);
    assert_eq!((seen.rivals, seen.located, seen.approaches), (1, 1, 1));
    assert!(seen.ratings[&Cell(40, 12)].rating.share < team.ratings[&Cell(40, 12)].rating.share);
    v["frame"] = json!(48);
    assert!(Rc::ptr_eq(&seen, &snapshot(&mut s, &g, &v, true)));
}
#[test]
fn dead_ends_do_not_turn_a_loss_into_a_profitable_move() {
    let mut s = Survey::default();
    let g = board();
    let v = view();
    let pic = snapshot(&mut s, &g, &v, true);
    assert_eq!(pic.expansion(Cell(18, 10), -270), -270);
    assert_eq!(pic.control(Cell(500, 500), 700), 700);
    assert!(pic.ratings[&Cell(18, 10)].next >= 1);
    assert!(pic.ratings[&Cell(40, 12)].rating.settle < pic.ratings[&Cell(18, 10)].rating.settle);
}

#[test]
fn buffer_flips_settlement_and_unknown_seats_are_neutral() {
    use crate::navigation::corridors::Lane;
    let home = Cell(40, 40);
    let front = Cell(54, 40);
    let rear = Cell(26, 40);
    let far = Cell(140, 40);
    let mut n = Network::default();
    n.lanes.push(Lane {
        cells: vec![home, front, far],
        length: 1000,
        bridges: 0,
        entry: None,
    });
    assert_eq!(direction(home, front, &[], &n), (0, None));
    assert!(direction(home, front, &[far], &n).0 > direction(home, rear, &[far], &n).0);
    assert_eq!(direction(home, front, &[far], &n).1, Some(front));
    for rivals in [&[Cell(60, 40)][..], &[far, Cell(60, 40)][..]] {
        assert!(direction(home, front, rivals, &n).0 < 0);
        assert!(direction(home, rear, rivals, &n).0 > 0);
        assert_eq!(direction(home, front, rivals, &n).1, None);
    }
    assert_eq!(direction(home, front, &[Cell(40, 145)], &n).1, None);
}
