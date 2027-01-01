//! Fill the public portion of the upstream Intel snapshot. Candidates for an
//! engineer or spy may exist only after that unit was trained. A missing
//! order cannot be used as a permanent veto for the production planner.
use super::{view::Seen, *};
use crate::special::Intel;

pub(super) fn snapshot(d: &Value, seen: &Seen, c: &Catalog, s: &GameState) -> Intel {
    let mut intel = Intel {
        frame: s.current_frame,
        supers: c.charged_and_charging(d),
        ..Default::default()
    };
    let mut offered = HashSet::new();
    for a in array(d, "actions") {
        let kind = string(&a["kind"]);
        if !matches!(kind, "capture" | "infiltrate") {
            continue;
        }
        if let Some(&id) = seen.id.get(string(&a["target"])) {
            offered.insert((kind, id));
        }
    }
    let mut reactors = Vec::new();
    let mut power = 0_i32;
    for b in s
        .objects
        .iter()
        .filter(|o| o.object_type == 6 && o.on_map && o.health > 0)
    {
        let ptr = b.pointer_self;
        let Some(m) = c.model(b.pointer_technotypeclass) else {
            continue;
        };
        let Some(&row) = seen.raw.get(&ptr) else {
            // Planning geometry, never live occupation or ownership.
            intel.buildings.insert(ptr, (b.unique_id, 0, m.capturable));
            continue;
        };
        let complete = !matches!(b.current_mission, 18 | 19);
        let capacity = int(&row["capacity"]).clamp(0, 128);
        let room =
            if complete && (b.pointer_house == catalog::NEUTRAL || row["occupants"].is_number()) {
                (capacity - int(&row["occupants"]).max(0)).max(0)
            } else {
                0
            };
        let capture = offered.contains(&("capture", ptr)) || (complete && m.capturable);
        intel.buildings.insert(ptr, (b.unique_id, room, capture));
        intel.infiltration.insert(
            (ptr, b.unique_id),
            (
                complete && m.can_c4,
                offered.contains(&("infiltrate", ptr)) || (complete && m.spyable),
            ),
        );
        if b.pointer_house != OWN || !complete || row["online"] == false {
            continue;
        }
        if let Some(t) = c.template(m.ptr) {
            power = power.saturating_add(t.power_bonus.max(0));
        }
        if let Some((slots, extra)) = m.reactor {
            reactors.push((ptr, b.unique_id, slots, extra));
        }
    }
    // VERA publishes aggregate output, not a roster of infantry absorbed
    // by a reactor. Only use an integral, unambiguous single-reactor count.
    if let [(ptr, id, slots, extra)] = reactors[..] {
        if let Some(actual) = d["economy"]["powerOutput"].as_i64() {
            let delta = actual.saturating_sub(power as i64);
            if delta >= 0
                && extra > 0
                && delta <= slots as i64 * extra as i64
                && delta % extra as i64 == 0
            {
                intel
                    .reactors
                    .push((ptr, id, OWN as i32, (delta / extra as i64) as i32, slots));
            }
        }
    }
    intel
}
