//! One attack, whether or not the view had room to offer it. Against a crowd
//! the first eight units use up all the room, and the others stand in front of
//! the enemy without a single order to shoot.
use crate::{
    combat::Turn,
    execute::Intent,
    strategic::Target,
    world::{Object, text},
};

pub(super) enum Blow<'a> {
    Give(Intent<'a>),
    /// It fires already. A new order would make it aim again.
    Hold,
}

/// The order that makes `u` attack `e`, if there is one.
pub(super) fn blow<'a>(t: &Turn<'_, 'a>, u: Object<'a>, e: &Target<'a>) -> Option<Blow<'a>> {
    let id = e.object.id;
    if let Some(a) =
        t.w.actions(u)
            .find(|a| text(a, "kind") == "attack" && text(a, "target") == id)
    {
        return Some(Blow::Give(Intent::Offered(a)));
    }
    if !t.policy.knobs.on("direct-attack") || !t.w.rationed || !u.can("attack_move_target") {
        return None;
    }
    let s = t.book.get(u.code, u.category, 0, None);
    if s.hit(&e.stats).damage <= 0 {
        return None;
    }
    let aims = t.w.enemy(text(u.raw, "target")) && u.raw["targetInRange"] == true;
    Some(if aims {
        Blow::Hold
    } else {
        Blow::Give(Intent::Interact(u, "attack_move_target", e.object))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Registry;
    use crate::{strategic::Intel, world::World};
    use serde_json::{Value, json};

    const RULES: &str = "[InfantryTypes]\n1=GHOST\n2=E2\n[AircraftTypes]\n1=ORCA\n\
        [GHOST]\nStrength=125\nPrimary=Gun\n[E2]\nStrength=125\n[ORCA]\nStrength=150\n\
        [Gun]\nDamage=125\nROF=10\nRange=6\nWarhead=Hollow\nProjectile=Shot\n\
        [Hollow]\nVerses=100%,100%,100%,1%,1%,1%,1%,1%,1%,100%,100%\n[Shot]\nAG=yes\nAA=no\n";

    /// A commando beside a rifleman, and a view with this many other targets.
    fn scene(others: usize, unit: Value) -> Value {
        let mut man = json!({"id":"g","type":"GHOST","category":"infantry","x":5,"y":5,"health":100,
            "capabilities":["attack_move_target"]});
        for (k, v) in unit.as_object().unwrap() {
            man[k] = v.clone();
        }
        let aims = |i| json!({"id":format!("o{i}"),"kind":"attack","unit":"z","target":"e"});
        json!({"tick":1,"frame":16,"rally":[5,5],"units":[man],"buildings":[],"terrain":[],
            "neutralBuildings":[],"production":[],"actions":(0..others).map(aims).collect::<Vec<_>>(),
            "enemies":[{"id":"e","type":"E2","category":"infantry","x":9,"y":5,"health":100}]})
    }

    /// What the first unit is told, on one line.
    fn told(v: &Value) -> String {
        told_with(v, Default::default())
    }

    fn told_with(v: &Value, policy: crate::options::Policy) -> String {
        let book = crate::rules::tests::compile(RULES);
        let w = World::read(v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        match blow(&t, w.units[0], &intel.targets[0]) {
            None => "nothing".into(),
            Some(Blow::Hold) => "hold".into(),
            Some(Blow::Give(Intent::Offered(a))) => text(a, "id").into(),
            Some(Blow::Give(Intent::Interact(_, k, o))) => format!("{k} {}", o.id),
            Some(Blow::Give(_)) => "other".into(),
        }
    }

    #[test]
    fn a_full_view_does_not_silence_anybody() {
        assert_eq!(told(&scene(379, json!({}))), "nothing", "it is not full");
        assert_eq!(told(&scene(384, json!({}))), "attack_move_target e");
        // An offered order says exactly the same and comes first.
        let mut v = scene(383, json!({}));
        let own = json!({"id":"own","kind":"attack","unit":"g","target":"e"});
        v["actions"].as_array_mut().unwrap().push(own);
        assert_eq!(told(&v), "own");
    }

    #[test]
    fn whoever_shoots_already_is_left_alone() {
        let aims = |hits: bool| scene(384, json!({"target":"e","targetInRange":hits}));
        assert_eq!(told(&aims(true)), "hold");
        assert_eq!(told(&aims(false)), "attack_move_target e", "still too far");
    }

    #[test]
    fn a_weapon_that_cannot_hit_gets_no_order() {
        let mut v = scene(384, json!({}));
        v["enemies"][0]["type"] = "ORCA".into();
        v["enemies"][0]["category"] = "aircraft".into();
        assert_eq!(told(&v), "nothing", "the gun does not reach the sky");
        let v = scene(384, json!({"capabilities":[]}));
        assert_eq!(told(&v), "nothing", "it cannot take the order");
        let args = ["--ablate", "direct-attack"].map(Into::into).to_vec();
        let policy = crate::options::Options::parse(args).unwrap().policy;
        assert_eq!(told_with(&scene(384, json!({})), policy), "nothing");
    }
}
