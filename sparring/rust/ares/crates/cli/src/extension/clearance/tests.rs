use super::*;
use crate::{
    execute, geography::Geography, options::Policy, rules::tests::compile_art, strategic::Intel,
    tracking::Registry,
};

fn sample() -> Value {
    json!({"tick":0,"frame":0,"rally":[7,7],"maxOrdersPerStep":8,
        "units":[{"id":"u","type":"APOC","category":"vehicle","health":100,"x":8,"y":7,"capabilities":["stop"]}],
        "buildings":[{"id":"y","type":"NACNST","category":"building","x":3,"y":3,"health":100}],
        "actions":[{"id":"f","kind":"force_attack","unit":"u","x":11,"y":7}],
        "production":[{"category":"building","type":"NAPOWR","progress":80,"state":"building"}],
        "neutralBuildings":[],"enemies":[],"terrain":[{"x":11,"y":7,"kind":5}],
        "exploredTerrain":[{"x":0,"y":7,"cells":"gggggggggggggggg"}]})
}
fn site() -> Site {
    Site {
        goal: Cell(18, 7),
        footprint: Rect {
            at: Cell(11, 7),
            size: (1, 1),
        },
        cell: Cell(11, 7),
        score: 700,
        code: "NAPOWR",
        queued: true,
    }
}
#[derive(Default)]
struct Example {
    manager: Manager,
    reg: Registry,
}
impl Example {
    fn tick(
        &mut self,
        v: &mut Value,
        now: u32,
        proof: bool,
        run: impl FnOnce(&mut Manager, &Turn, &mut Activity),
    ) {
        let mut book = compile_art(
            "[BuildingTypes]\n3=NAPOWR\n4=NACNST\n[APOC]\nSpeed=5\n[WH]\nAnimList=One\n[NAPOWR]\nCost=400\n[NACNST]\nCost=3000\n",
            if proof { "[One]\nCrater=yes\n" } else { "" },
        );
        book.ore = 25;
        book.gems = 50;
        v["frame"] = now.into();
        v["tick"] = (now / 16).into();
        let w = World::read(v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = self.reg.advance(&w, &book);
        let policy = Policy::default();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            book: &book,
            map: &map,
            ids: &ids,
            intel: &intel,
            policy,
        };
        run(&mut self.manager, &t, &mut Activity::default());
    }
    fn start(&mut self, v: &mut Value) {
        self.tick(v, 16, true, |m, t, a| {
            let (work, action) = actor(t, a, site()).unwrap();
            assert!(matches!(work.task, Job::Fire { .. }));
            m.pending = Some(work);
            m.submitted(t, &[text(action, "id").to_owned()], a);
            assert!(m.job.is_some());
            assert!(a.events.contains(&"clearance_fire"));
        });
    }
}
fn plan(m: &mut Manager, t: &Turn, a: &mut Activity) -> Vec<String> {
    let mut out = vec![];
    m.plan(
        t,
        &Investment::default(),
        &Production::default(),
        a,
        &mut out,
    );
    execute::resolve(t.w, out)
}
#[test]
fn clear_stop_expire_then_place_never_infers_success_from_an_order() {
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    q.tick(&mut v, 32, true, |m, t, a| {
        assert!(plan(m, t, a).is_empty());
        assert!(a.occupied.contains(&m.job.unwrap().actor));
        assert!(m.job.unwrap().seen.is_none());
    });
    v["units"][0]["id"] = "new".into();
    v["terrain"] = json!([]);
    v["actions"] =
        json!([{"id":"p","kind":"place","category":"building","type":"NAPOWR","x":11,"y":7}]);
    for f in [48, 64, 80, 112] {
        q.tick(&mut v, f, true, |m, t, a| {
            let commands = plan(m, t, a);
            if f <= 64 {
                assert_eq!(commands, [format!("r:{}:stop:new", f / 16)]);
                if f == 64 {
                    m.submitted(t, &commands, a);
                }
            } else {
                assert!(commands.is_empty());
            }
            assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), f >= 112);
            assert_eq!(a.verified, 0);
            if f >= 112 {
                assert!(a.extension.bias("NAPOWR", Cell(11, 7)) < 0);
                m.submitted(t, &["p".into()], a);
            }
        });
    }
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p","x":11,"y":7,"type":"NAPOWR","health":100,"category":"building"}));
    q.tick(&mut v, 128, true, |m, t, a| {
        plan(m, t, a);
        assert_eq!(a.verified, 1);
        assert!(m.job.is_none());
    });
}

#[test]
fn an_ambiguous_alias_is_not_a_stop_and_only_the_exposed_site_stays_blocked() {
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    let unit = v["units"][0].clone();
    v["units"] = json!([unit, unit]);
    v["units"][0]["id"] = "a".into();
    v["units"][0]["y"] = 6.into();
    v["units"][1]["id"] = "b".into();
    v["units"][1]["y"] = 8.into();
    for f in [32, 224, 240, 272, 288] {
        if f == 240 {
            v["units"] = json!([]);
        }
        q.tick(&mut v, f, true, |m, t, a| {
            assert!(plan(m, t, a).is_empty());
            assert_eq!(a.events.contains(&"clearance_actor_lost"), f == 32);
            assert_eq!(a.extension.exclusion.is_some(), f < 288);
            assert!(a.extension.defer.is_none());
            assert!(m.job.is_none_or(|j| j.stopped.is_none()));
        });
    }
    assert!(q.manager.job.is_none());
}

#[test]
fn impossible_or_unassigned_attacks_cannot_begin_a_job() {
    for cause in [
        "art",
        "target",
        "unoccupied",
        "injured",
        "no-stop",
        "missing",
        "ally",
        "trade",
        "inexpensive",
        "gems",
        "unseen",
        "idle",
    ] {
        let mut v = sample();
        match cause {
            "target" => v["actions"][0]["target"] = "e".into(),
            "injured" => v["units"][0]["health"] = 20.into(),
            "no-stop" => v["units"][0]["capabilities"] = json!([]),
            "missing" => v["actions"] = json!([]),
            "ally" => v["allies"] = json!([{"x":11,"y":7}]),
            "gems" => v["terrain"][0]["gems"] = true.into(),
            "unseen" => v["exploredTerrain"] = json!([]),
            _ => {}
        }
        Example::default().tick(&mut v, 16, cause != "art", |m, t, a| {
            let mut s = site();
            if cause == "inexpensive" {
                s.score = 5;
            }
            if cause == "unoccupied" {
                a.occupied.insert(t.ids.id(t.w.units[0]));
            }
            if cause == "trade" {
                a.breaking.insert(t.ids.id(t.w.units[0]));
            }
            if cause == "gems" {
                s.score = 510;
            }
            let r = actor(t, a, s);
            if cause == "idle" {
                m.pending = Some(r.unwrap().0);
                m.submitted(t, &[], a);
                assert!(m.job.is_none());
            } else {
                assert!(r.is_none(), "{cause}");
            }
        })
    }
}
#[test]
fn interruption_requires_current_alias_and_fog_never_confirms_ore_removal() {
    let mut v = sample();
    let mut q = Example::default();
    q.start(&mut v);
    v["exploredTerrain"] = json!([]);
    v["terrain"] = json!([]);
    v["units"][0]["id"] = "other".into();
    v["units"][0]["capabilities"] = json!(["guard"]);
    q.tick(&mut v, 32, true, |m, t, a| {
        let orders = plan(m, t, a);
        assert_eq!(orders, ["r:2:guard:other"]);
        m.submitted(t, &orders, a);
        assert!(m.job.unwrap().seen.is_none());
    });
    q.tick(&mut v, 80, true, |m, t, a| {
        assert!(plan(m, t, a).is_empty());
        assert!(m.job.is_none());
        assert_eq!(a.interrupted, 1);
        assert_eq!(a.verified, 0);
    });
}
