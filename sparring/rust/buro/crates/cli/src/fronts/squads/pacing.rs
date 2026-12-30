use super::*;
use crate::{
    execute::{Issued, dispatched, resolve},
    fronts::tests::{base, unit, with_map},
};

const POST: Cell = Cell(54, 19);

fn view() -> Value {
    let mut v = base();
    v["units"] = json!([
        unit(0, "APOC", 30, 19),
        unit(1, "APOC", 20, 19),
        unit(2, "APOC", 19, 19)
    ]);
    let lead = &mut v["units"][0];
    lead["capabilities"] = json!(["march", "stop"]);
    lead["mission"] = json!("Move");
    lead["moving"] = json!(true);
    lead["destinationX"] = json!(POST.0);
    lead["destinationY"] = json!(POST.1);
    v
}

fn assign(t: &Turn, c: &mut Commander, role: Role, lane: usize) -> (Actor, Activity) {
    let id = t.ids.id(t.w.units[0]);
    let mut a = Activity::default();
    let group = Member::ground(t, &a).collect::<Vec<_>>();
    let mut job = Assignment::new(role, POST, 0, lane);
    job.group = Some(2);
    for m in &group {
        a.assignments.insert(m.id, job);
    }
    let mut mission = job;
    mission.station = Some(POST);
    c.routes.insert(
        id,
        Route {
            mission,
            next: Some(POST),
            sent: 4784,
            progress: 4784,
            closest: 25 * 25,
        },
    );
    regulate(t, job, &group, &mut a);
    formation::place(c, t, &group, &mut a.assignments, POST);
    // Median x=20. The normal gathering step is eight cells behind.
    assert_eq!(a.assignments[&id].station, Some(Cell(22, 19)));
    (id, a)
}

fn send(t: &Turn, c: &mut Commander, a: &Activity) -> crate::execute::Dispatch {
    let mut plan = vec![];
    c.march(t, a, &mut Default::default(), &mut plan);
    dispatched(t, &resolve(t.w, plan))
}

#[test]
fn wait_in_place_only_for_an_owned_forward_leg_of_the_same_screen() {
    for case in [
        "blockade", "patrol", "escort", "turn", "route", "group", "role", "target", "stale",
        "door", "bank", "brace", "break", "missing",
    ] {
        let mut v = view();
        match case {
            "target" => v["units"][0]["targetInRange"] = json!(true),
            "bank" => v["exploredTerrain"] = json!([{"x":30,"y":20,"cells":"2"}]),
            "turn" => v["units"][0]["destinationX"] = json!(28),
            "missing" => v["units"][0]["capabilities"] = json!(["march"]),
            "door" => v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"door","category":"building","type":"NAWEAP","x":30,"y":16,"health":100})),
            _ => {}
        }
        with_map(&v, &[], |t| {
            let mut c = Commander::default();
            let role = if matches!(case, "patrol" | "escort") {
                Role::Patrol
            } else {
                Role::Blockade
            };
            let lane = if case == "escort" {
                expedition::ESCORT
            } else {
                1
            };
            let (id, mut a) = assign(t, &mut c, role, lane);
            let r = c.routes.get_mut(&id).unwrap();
            match case {
                "route" => r.next = Some(Cell(53, 19)),
                "turn" => r.next = Some(Cell(28, 19)),
                "group" => r.mission.group = Some(3),
                "role" => r.mission.role = Role::Patrol,
                "stale" => r.progress = 4672,
                "brace" => {
                    a.braced.insert(id);
                }
                "break" => {
                    a.breaking.insert(id);
                }
                _ => {}
            }
            let sent = send(t, &mut c, &a);
            assert_eq!(
                sent.get(&id) == Some(&Issued::Stop),
                matches!(case, "blockade" | "patrol"),
                "{case} {sent:?}"
            );
        });
    }
}

#[test]
fn the_pause_is_not_a_route_or_a_retreat_veto() {
    with_map(&view(), &[], |t| {
        let mut c = Commander::default();
        let (id, mut a) = assign(t, &mut c, Role::Blockade, 1);
        let sent = send(t, &mut c, &a);
        assert_eq!(sent[&id], Issued::Stop);
        c.submitted(t, &a, &Default::default());
        assert!(!c.paced.contains_key(&id));
        c.submitted(t, &a, &sent);
        assert!(!c.routes.contains_key(&id));
        assert!(!send(t, &mut c, &a).contains_key(&id));
        let mut expired = view();
        expired["frame"] = json!(4896);
        expired["tick"] = json!(306);
        with_map(&expired, &[], |later| {
            assert_eq!(
                send(later, &mut c, &a)[&id],
                Issued::March(Cell(22, 19), false)
            );
        });
        let home = Cell(10, 19);
        a.assignments
            .insert(id, Assignment::new(Role::Withdraw, home, 0, 1));
        assert_eq!(send(t, &mut c, &a)[&id], Issued::March(home, false));
    });
}
