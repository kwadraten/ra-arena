use super::*;
use serde_json::json;

fn view() -> Value {
    json!({"tick":4,"frame":64,"maxOrdersPerStep":64,"rally":[5,5],"enemies":[],"neutralBuildings":[],"production":[],
        "terrain":[],"exploredTerrain":[],
        "actions":[{"id":"hit","kind":"attack","unit":"a","target":"x"},
            {"id":"tank","kind":"produce","type":"MTNK","category":"vehicle"}],
        "units":[{"id":"a","type":"MTNK","category":"vehicle","x":5,"y":5,"health":100,"capabilities":["march","attack_march"]},
            {"id":"b","type":"MTNK","category":"vehicle","x":9,"y":5,"health":100,"capabilities":["march","attack_march"],"moving":true},
            {"id":"c","type":"MTNK","category":"vehicle","x":30,"y":5,"health":100,"capabilities":[]}],
        "buildings":[]})
}

fn table(l: &Ledger, w: &World, orders: &[String]) -> Vec<(&'static str, Fate)> {
    let v = l.settle(w, orders);
    l.list.iter().map(|p| p.author).zip(v.fates).collect()
}

#[test]
fn every_proposal_has_an_author_and_one_fate() {
    let v = view();
    let w = World::read(&v).unwrap();
    let (a, b, c) = (w.units[0], w.units[1], w.units[2]);
    let mut ledger = Ledger::default();
    let mut plan: Plan = vec![(100, Intent::Route(a, Cell(20, 5), false))];
    ledger.note(&plan, "fronts");
    plan.push((200, Intent::Route(a, Cell(1, 5), false)));
    plan.push((90, Intent::Route(a, Cell(1, 5), false)));
    plan.push((90, Intent::Route(c, Cell(1, 5), false)));
    ledger.note(&plan, "retreat");
    plan.push((80, Intent::Route(b, Cell(20, 5), false)));
    ledger.note(&plan, "fronts");
    let orders = resolve(&w, plan);
    assert_eq!(orders, ["r:4:march:a:1:5", "r:4:march:b:20:5"]);
    assert_eq!(
        table(&ledger, &w, &orders),
        [
            ("fronts", Fate::Outranked),
            ("retreat", Fate::Sent),
            ("retreat", Fate::Echo),
            ("retreat", Fate::Illegal),
            ("fronts", Fate::Sent),
        ]
    );
    let verdict = ledger.settle(&w, &orders);
    assert_eq!(ledger.census(&verdict)["retreat"], [1, 1, 0, 0, 1, 0]);
    assert_eq!(verdict.silence(a, a.pos), None);
    assert_eq!(verdict.silence(c, c.pos), Some(Silence::Posted));
    assert_eq!(verdict.silence(c, Cell(5, 5)), Some(Silence::Idle));
}

#[test]
fn a_shortened_list_keeps_the_authors_of_the_rest() {
    let v = view();
    let w = World::read(&v).unwrap();
    let (a, b) = (w.units[0], w.units[1]);
    let go = |u, x| (50, Intent::Route(u, Cell(x, 5), true));
    let mut ledger = Ledger::default();
    let mut plan: Plan = vec![go(a, 20), go(b, 20), go(b, 30)];
    ledger.note(&plan, "fronts");
    plan.remove(1);
    plan.push(go(b, 40));
    ledger.note(&plan, "combat");
    plan.remove(0);
    ledger.note(&plan, "screen");
    let orders = resolve(&w, plan);
    assert_eq!(
        table(&ledger, &w, &orders),
        [
            ("fronts", Fate::Withdrawn),
            ("fronts", Fate::Withdrawn),
            ("fronts", Fate::Sent),
            ("combat", Fate::Outranked),
        ]
    );
    // Nothing is left for the first tank, and it is not on its way.
    let verdict = ledger.settle(&w, &orders);
    assert_eq!(verdict.silence(a, a.pos), Some(Silence::Rejected));
}

#[test]
fn a_full_command_list_is_not_a_lost_arbitration() {
    let mut v = view();
    v["maxOrdersPerStep"] = json!(1);
    let w = World::read(&v).unwrap();
    let mut ledger = Ledger::default();
    let plan: Plan = vec![
        (90, Intent::Offered(&v["actions"][1])),
        (80, Intent::Offered(&v["actions"][0])),
    ];
    ledger.note(&plan, "economy");
    let orders = resolve(&w, plan);
    assert_eq!(orders, ["tank"]);
    assert_eq!(
        table(&ledger, &w, &orders),
        [("economy", Fate::Sent), ("economy", Fate::Unsent)]
    );
    // A unit that already drives needs no new command to go on.
    let empty = Ledger::default().settle(&w, &[]);
    assert_eq!(
        empty.silence(w.units[1], Cell(90, 90)),
        Some(Silence::Continuing)
    );
}
