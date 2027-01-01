//! The two-player opening borrows the rifle rush's march and siege controller.
//! Two barracks bring GI training to the 54-frame floor.
//! A conscript cannot dig in. Use a small advance party to draw a defense
//! while the first refinery goes up, then leave the money for the factory.
use super::*;
use crate::{
    campaign::Country,
    economy::WaveGoal,
    geography::Geography,
    options::{Policy, Style},
    world::World,
};

/// A march can interrupt the stance change before the public deployed
/// flag appears. An anonymous group cannot inherit anyone's receipt, so
/// pace its toggles together at most once per animation. Direct shots
/// and confirmed newcomers stay eligible in every decision.
pub(super) fn wait(t: &Turn, id: Actor, u: Object, last: Option<u32>, step: Act) -> bool {
    if u.code != "E1" || t.intel.directive.volley.is_none() || !t.policy.knobs.on("volley-drill") {
        return false;
    }
    match step {
        Act::Walk | Act::Hunt => last.is_some_and(|f| f < TURN),
        Act::Toggle if !t.ids.previous.contains_key(&id) && !t.ids.fresh(id) => {
            t.w.frame % TURN >= t.ids.elapsed.clamp(1, TURN)
        }
        _ => false,
    }
}

/// A cluster of riflemen can lose several men to one shell. When a splash
/// gun or sentry is already under the deployed rifles, focus it before
/// approaching a second line. Never chase beyond the current firing arc.
pub(super) fn cover<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    armed: &[&Target<'a>],
    trek: &Trek,
) -> Option<crate::execute::blow::Blow<'a>> {
    use crate::{
        execute::blow::{Blow, blow},
        strategic::point,
    };
    if armed.is_empty()
        || u.code != "E1"
        || u.raw["deployed"] != true
        || t.intel.directive.volley.is_none()
        || !t.policy.knobs.on("volley-focus")
    {
        return None;
    }
    let rifle = t.book.profile(u);
    let gun = rifle.deployed;
    let e = armed
        .iter()
        .copied()
        .filter_map(|e| {
            let at = e.center();
            let d = point(u.pos).distance(point(at));
            if !e.enemy
                || !t.w.enemy(e.object.id)
                || !(gun.min..=gun.range).contains(&d)
                || gun.damage(&e.stats) <= 0
            {
                return None;
            }
            let hit = e.stats.hit(&rifle);
            if hit.damage <= 0 || hit.splash <= 0 && !e.stats.building || !trek.level(u.pos, at) {
                return None;
            }
            let key = (hit.splash == 0, e.object.hp.unwrap_or(100), at);
            Some((key, e))
        })
        .min_by_key(|p| p.0)?
        .1;
    if u.pursues(e.object.id) {
        return Some(Blow::Hold);
    }
    blow(t, u, e)
}

/// A late departure needs half of the original party. The campaign
/// uses the same minimum when reserving the survivors.
pub(super) fn late_launch(launch: usize, now: u32) -> Option<usize> {
    (now >= GO.1).then_some(launch / 2)
}

fn crossed(seat: Cell, party: &[Object]) -> bool {
    party
        .iter()
        .filter(|u| BASIC_INFANTRY_CODES.contains(&u.code) && near(u.pos, seat, 12))
        .take(REST)
        .count()
        == REST
}

/// No second deployment once the observed party has crossed the perimeter,
/// even if the campaign briefly held it for defense.
pub(super) fn inside(t: &Turn, seat: Cell, party: &[Object]) -> Option<Cell> {
    if !crossed(seat, party) {
        return None;
    }
    let houses = t
        .intel
        .targets
        .iter()
        .any(|e| e.enemy && e.stats.building && near(e.object.pos, seat, BASE));
    Some(if houses {
        seat
    } else {
        sweep(t.map, t.w.home, seat, t.w.frame).unwrap_or(seat)
    })
}

/// Seats can confirm the first factory, well short of the yard. Once the
/// wave is through that front and sees no building, look just beyond it.
pub(super) fn sweep(g: &Geography, from: Cell, seat: Cell, now: u32) -> Option<Cell> {
    let n = from.d(seat).isqrt().max(1);
    let beyond = Cell(
        seat.0 + (seat.0 - from.0) * 9 / n,
        seat.1 + (seat.1 - from.1) * 9 / n,
    );
    (-4..=4)
        .flat_map(|i| (-4..=4).map(move |j| Cell(seat.0 + i * 3, seat.1 + j * 3)))
        .filter(|p| g.surveyable(*p) && g.unscouted(*p, now, 1600))
        .min_by_key(|p| p.d(beyond) + p.d(seat) / 4)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Volley {
    pub(super) halls: usize,
    pub(crate) wave: WaveGoal,
    /// Set only on the final, restricted order from the director.
    pub(crate) hold: Option<Cell>,
}

/// An in-place shot requires a current lock. An attack offer alone could
/// send the soldier walking, and a stale target can survive an interrupted order.
pub(super) fn firing(u: Object, stats: &crate::rules::Stats, gun: &Target) -> bool {
    matches!(u.code, "E2" | "INIT")
        && u.hp.is_some_and(|hp| hp >= 30)
        && u.raw["moving"] != true
        && u.pursues(gun.object.id)
        && u.raw["targetInRange"] != false
        && (u.raw["canFireAtTarget"] == true || u.raw["targetInRange"] == true)
        && !(u.raw["canFireAtTarget"] == false && u.raw["weaponReady"] == true)
        && stats.body_known
        && stats.hit(&gun.stats).damage > 0
        && gun.stats.hit(stats).damage > 0
}

/// Damage history for the director's one fixed firing line. Never retain
/// a unit or target alias. A change of house or type starts a fresh sample.
pub(crate) struct Sentry {
    owner: String,
    code: String,
    hp: i32,
    falls: u8,
}

impl Sentry {
    pub(crate) fn observe(
        at: Cell,
        book: &crate::rules::Book,
        intel: &crate::strategic::Intel,
        own: &[(Object, crate::rules::Stats)],
        previous: Option<&Self>,
    ) -> Option<Self> {
        let mut sites = intel
            .targets
            .iter()
            .filter(|e| e.stats.building && e.center() == at);
        let gun = sites.next()?;
        let obj = gun.object;
        let owner = text(obj.raw, "owner");
        let hp = obj.hp?;
        if sites.next().is_some()
            || !gun.enemy
            || !gun.stats.body_known
            || !gun.acceptable_blast()
            || book.kind(obj.code) != Kind::Defense
            || hp == 0
            || obj.raw["underConstruction"] == true
            || owner.is_empty()
            || owner.len() > 96
            || own
                .iter()
                .filter(|(u, s)| firing(*u, s, gun))
                .take(REST)
                .count()
                < REST
        {
            return None;
        }
        let falls = previous
            .filter(|p| p.code == obj.code && p.owner == owner && hp < p.hp)
            .map_or(0, |p| p.falls.saturating_add(1));
        Some(Self {
            owner: owner.to_owned(),
            code: obj.code.to_owned(),
            hp,
            falls,
        })
    }

    pub(crate) fn finishing(&self, elapsed: u32) -> bool {
        self.hp <= 50 && self.falls >= 2 && elapsed <= SALVO
    }
}

impl Volley {
    /// Extra recruits keep the same departure floor. An additional
    /// barracks is useful only if it actually shortens the training clock.
    pub(crate) fn reinforce(&mut self, book: &crate::rules::Book) {
        self.wave.train = self.wave.train.max(WAVE);
        let rifle = book.get("E1", "infantry", 0, None);
        if let (Some(now), Some(next)) = (
            book.duration(rifle, self.halls),
            book.duration(rifle, HALLS),
        ) && next < now
        {
            self.halls = HALLS;
        }
    }
    /// At the bid this is an upper bound. Recheck after local tasks take
    /// their members. Only a party already inside can skip the rally.
    pub(super) fn viable(self, now: u32, seat: Cell, party: &[Object]) -> bool {
        late_launch(self.wave.launch, now).is_none_or(|minimum| {
            party
                .iter()
                .filter(|u| BASIC_INFANTRY_CODES.contains(&u.code))
                .take(minimum)
                .count()
                == minimum
                || crossed(seat, party)
        })
    }

    /// A probe can keep an existing shot but cannot delay a regroup.
    pub(crate) fn holds_after_losses(self) -> bool {
        self.wave.launch >= 2 * REST
    }

    /// A loss of one third normally calls for regrouping. A wave already
    /// fighting among visible buildings has no safe march back. Keep the
    /// window only for a coherent body with a close firing line. Current
    /// observations suffice, with no credit for a proposed shot or march.
    pub(crate) fn contact_at(
        self,
        w: &World,
        i: &crate::strategic::Intel,
        own: &[(Object, crate::rules::Stats)],
        objective: Option<Cell>,
        previous: Option<Cell>,
    ) -> Option<Cell> {
        let goal = objective?;
        if w.frame >= GO.1 {
            return None;
        }
        let front = i
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building && w.enemy(e.object.id))
            .map(|e| e.center())
            .filter(|&p| !near(p, w.home, BASE) && near(p, goal, BASE))
            // An additional sentry can draw close fire without ending
            // contact with the still visible building behind it.
            .min_by_key(|&p| (Some(p) != previous, p.d(w.home), p))?;
        let (mut support, mut close, mut engaged) = (0, 0, false);
        for (u, _) in own {
            if BASIC_INFANTRY_CODES.contains(&u.code)
                && u.hp.is_some_and(|v| v >= 30)
                && near(u.pos, front, BASE)
            {
                support += 1;
                close += usize::from(near(u.pos, front, 12));
                engaged |= near(u.pos, front, 6);
            }
        }
        (support >= self.wave.launch.div_ceil(2) && close >= REST && engaged).then_some(front)
    }

    /// Count only this rival's live guards at the settled destination.
    /// A scout elsewhere cannot veto the march. Give any queued recruits
    /// credit once, including the head under construction.
    pub(crate) fn screened(
        self,
        w: &World,
        g: &Geography,
        i: &crate::strategic::Intel,
        own: &[(Object, crate::rules::Stats)],
    ) -> bool {
        use crate::world::{list, production_count};
        if w.frame >= GO.1 || g.atlas.unsettled || i.targets.len() < self.wave.launch {
            return false;
        }
        let Some(seat) = g.atlas.opposite else {
            return false;
        };
        let Some(rival) = list(w.view, "players")
            .iter()
            .find(|r| Country::rival(r).is_some())
            .map(|r| text(r, "name"))
            .filter(|name| !name.is_empty())
        else {
            return false;
        };
        let pending = list(w.view, "production")
            .iter()
            .filter(|q| BASIC_INFANTRY_CODES.contains(&text(q, "type")))
            .map(production_count)
            .sum::<usize>();
        let planned = (w.count(BASIC_INFANTRY_CODES) + pending)
            .max(self.wave.train)
            .max(self.wave.launch);
        crate::fronts::probe_screened(&i.targets, seat, own, planned, |e| {
            text(e.object.raw, "owner") == rival
                && (!g.has_terrain() || g.land_reachable(e.center()))
        })
    }

    /// Propose before the campaign counts uncommitted troops. Any strategic
    /// veto in Director::commit releases both the men and their funding.
    pub(crate) fn offer(
        w: &World,
        g: &Geography,
        policy: Policy,
        country: Country,
    ) -> Option<Self> {
        let seat = g.atlas.opposite?;
        if w.frame >= 12_000
            || crate::campaign::land_rival(w, policy).is_none()
            || !matches!(policy.style, Style::Balanced | Style::Pressure)
            || g.atlas.oil_only
            || !policy.knobs.on("duel-volley")
            || !policy.knobs.on("rifle-rush")
            || !near(seat, w.home, SHORT)
        {
            return None;
        }
        let (halls, train, launch, until) = match country {
            c if c.allied() && !policy.knobs.on("volley-fund") => (2, 30, 18, SPAN),
            // Limit replacements to protect the budget for production
            // and a second mining crew. Men already paid for can rally.
            c if c.allied() || (c == Country::Yuri && policy.knobs.on("yuri-economy")) => {
                (2, 24, 18, 2608)
            }
            c if c.soviet() && w.frame < 5500 => (1, 14, 9, 1664),
            _ => return None,
        };
        let bid = Volley {
            halls,
            hold: None,
            wave: WaveGoal {
                train: if w.frame < until { train } else { 0 },
                launch,
                local: false,
            },
        };
        if w.frame >= until
            && (w.count(BASIC_INFANTRY_CODES) < REST || !bid.viable(w.frame, seat, &w.units))
        {
            return None;
        }
        Some(bid)
    }
}

#[cfg(test)]
mod tests {
    mod bridge;
    mod sentry;
    use super::*;
    use crate::{
        campaign::{Director, Phase},
        grand::development::Decision,
        options::{Entry, MatchMode, Options},
        rules::tests::compile,
        strategic::Intel,
        tracking::Registry,
    };
    use buro_strategy::outlook::Goal;
    use serde_json::{Value, json};

    fn scenario(frame: u32, men: usize) -> Value {
        let units=(0..men).map(|i|json!({"id":format!("u{i}"),"type":"E2","category":"infantry","x":32+(i%3),"y":30+(i/3),"health":100,"capabilities":["march","attack_march"]})).collect::<Vec<_>>();
        json!({"tick":frame/16,"frame":frame,"rally":[20,30],"units":units,"buildings":[
            {"id":"yard","type":"NACNST","category":"building","x":20,"y":30},
            {"id":"power","type":"NAPOWR","category":"building","x":22,"y":34},
            {"id":"b","type":"NAHAND","category":"building","x":26,"y":32},
            {"id":"dock","type":"NAREFN","category":"building","x":22,"y":25}],
            "players":[{"own":true,"country":"Russians"},{"own":false,"country":"Arabs","human":true,"defeated":false}],"allies":[],
            "terrain":[],"exploredTerrain":[],"neutralBuildings":[],"enemies":[],"maxOrdersPerStep":32,"actions":[{"id":"recruit","type":"E2","category":"infantry","kind":"produce"}],"production":[],"economy":{"credits":5200}})
    }
    fn policy() -> Policy {
        Policy {
            short_game: Some(true),
            ..Default::default()
        }
    }
    fn board(distance: i32) -> Geography {
        let mut g = Geography::default();
        g.atlas.opposite = Some(Cell(20 + distance, 30));
        g
    }

    #[test]
    fn a_scout_can_open_the_short_march_against_either_controller() {
        let b = compile("[InfantryTypes]\n1=E1\n[E1]\nStrength=125\nCost=200\nSpeed=4");
        for human in [false, true] {
            for rival in ["French", "YuriCountry"] {
                let mut v = scenario(1200, 0);
                v["players"][0]["country"] = json!("Americans");
                v["players"][1] = json!({"name":"them","own":false,"country":rival,"human":human});
                v["exploredTerrain"] = json!([{"x":78,"y":30,"cells":"ggggg"}]);
                let w = World::read(&v).unwrap();
                let mut map = board(60);
                map.update(&w);
                let mut i = Intel::read(&w, &b, policy());
                let offer = |i: &Intel| {
                    crate::campaign::first_volley(&w, &map, policy(), Country::America, i, &b)
                };
                assert!(offer(&i).is_none(), "no survey {rival} {human}");
                for (guns, pressure, want) in [
                    (0, false, true),
                    (1, false, false),
                    (0, true, false),
                    (0, false, true),
                ] {
                    let e = i.knowledge.enemies.entry("them".to_owned()).or_default();
                    e.capital = Some(Cell(80, 30));
                    e.recruits = Some(0);
                    e.ground_guns = guns;
                    e.behavior.pressure = pressure;
                    let got = offer(&i);
                    assert_eq!(got.is_some(), want, "{rival} {human} {guns} {pressure}");
                    if let Some(v) = got {
                        assert_eq!((v.wave.train, v.wave.launch), (28, 18));
                    }
                }
            }
        }
    }

    #[test]
    fn one_budget_tracks_the_training_floor_and_the_departure_minimum() {
        let v = scenario(1200, 0);
        let w = World::read(&v).unwrap();
        let g = board(85);
        for (country, expected) in [
            (Country::Iraq, (1, 14, 9)),
            (Country::America, (2, 24, 18)),
            (Country::Yuri, (2, 24, 18)),
        ] {
            let f = Volley::offer(&w, &g, policy(), country).unwrap();
            assert_eq!(
                (f.halls, f.wave.train, f.wave.launch),
                expected,
                "{country:?}"
            );
        }
        let offer = |p: Policy, g: &Geography, c| Volley::offer(&w, g, p, c).is_some();
        assert!(!offer(policy(), &board(86), Country::Iraq), "too far");
        assert!(!offer(policy(), &g, Country::Unknown));
        let disabled = Options::parse(["--ablate", "yuri-economy"].map(Into::into).to_vec())
            .unwrap()
            .policy;
        let no_crews = Policy {
            short_game: Some(true),
            ..disabled
        };
        assert!(!offer(no_crews, &g, Country::Yuri));
        assert!(offer(no_crews, &g, Country::America));
        assert!(
            !offer(policy(), &Geography::default(), Country::Iraq),
            "no destination"
        );
        assert!(!offer(
            Policy {
                mode: MatchMode::NavalWar,
                ..policy()
            },
            &g,
            Country::Iraq
        ));
        assert!(!offer(
            Policy {
                entry: Entry::Ride,
                ..policy()
            },
            &g,
            Country::Iraq
        ));
        assert!(!offer(
            Policy {
                sealed: true,
                ..policy()
            },
            &g,
            Country::Iraq
        ));
        assert!(!offer(Policy::default(), &g, Country::Iraq));
        for knob in ["duel-volley", "rifle-rush", "campaign-search", "fronts"] {
            let disabled = Options::parse(["--ablate", knob].map(Into::into).to_vec())
                .unwrap()
                .policy;
            assert!(
                !offer(
                    Policy {
                        short_game: Some(true),
                        ..disabled
                    },
                    &g,
                    Country::Iraq
                ),
                "{knob}"
            );
        }
    }

    #[test]
    fn one_early_scout_needs_a_useful_lead_and_a_funded_wave() {
        use crate::fronts::ScoutBid;
        for (country, dog, basic) in [
            (Country::Cuba, "DOG", "E2"),
            (Country::America, "ADOG", "E1"),
        ] {
            let mut b = compile(&format!(
                "[General]\nBuildSpeed=.7\nMultipleFactory=.8\n[InfantryTypes]\n1={dog}\n2={basic}\n\
                [{dog}]\nCost=200\nSpeed=8\nSight=9\nStrength=100\nDetectDisguise=yes\n\
                [{basic}]\nCost=100\nSpeed=4\nStrength=125\nPrimary=Rifle\n\
                [Rifle]\nDamage=25\nRange=5\nROF=30\n[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAPOWR\n4=NAREFN\n\
                [NACNST]\nConstructionYard=yes\nFactory=BuildingType\n[NAHAND]\nFactory=InfantryType\n[NAPOWR]\nPower=150\n[NAREFN]\nDockUnload=yes"
            ));
            b.build_speed = 700;
            b.multi = 800;
            for case in [
                "first", "short", "busy", "known", "recall", "imminent", "poor", "fielded",
                "no bid", "disabled",
            ] {
                let mut v = scenario(800, 0);
                v["actions"][0]["type"] = basic.into();
                if case != "no bid" {
                    v["actions"].as_array_mut().unwrap().push(
                        json!({"id":"look","kind":"produce","type":dog,"category":"infantry"}),
                    );
                }
                v["economy"]["powerOutput"] = 150.into();
                v["economy"]["powerDrain"] = 50.into();
                let mut p = policy();
                let g = board(if case == "short" { 12 } else { 70 });
                match case {
                    "busy" => {
                        v["production"] = json!([{"type":basic,"category":"infantry","state":"building","progress":16}])
                    }
                    "known" => {
                        v["enemies"] = json!([{"id":"foe","owner":"P2","type":basic,"category":"infantry","x":40,"y":30,"health":100}])
                    }
                    "poor" => v["economy"]["credits"] = 850.into(),
                    "fielded" => {
                        v["units"] = json!([{"type":basic,"id":"soldier","x":27,"y":32,"category":"infantry","health":100}])
                    }
                    "disabled" => {
                        p.knobs = Options::parse(["--ablate", "first-look"].map(Into::into))
                            .unwrap()
                            .policy
                            .knobs
                    }
                    _ => {}
                }
                let w = World::read(&v).unwrap();
                let ids = Registry::default().advance(&w, &b);
                let mut intel = Intel::read(&w, &b, p);
                intel.directive.country = country;
                intel.directive.volley = Volley::offer(&w, &g, p, country);
                intel.directive.operation.recall = case == "recall";
                let t = Turn {
                    w: &w,
                    book: &b,
                    ids: &ids,
                    map: &g,
                    intel: &intel,
                    policy: p,
                };
                assert!(active(&t));
                let mut a = Activity::default();
                let production = Default::default();
                let advance = crate::fronts::request(&t, &a, &production, case == "imminent")
                    .is_some_and(|r| r.kind == ScoutBid::Advance && r.bid.1 == dog);
                assert_eq!(advance, case == "first", "{country:?} {case}");
                if matches!(case, "first" | "short" | "disabled" | "no bid") {
                    let mut out = vec![];
                    crate::economy::plan(
                        &t,
                        &Default::default(),
                        &production,
                        Default::default(),
                        &Default::default(),
                        &mut a,
                        &mut out,
                    );
                    let ids = crate::execute::resolve(&w, out);
                    assert_eq!(
                        ids,
                        [if advance { "look" } else { "recruit" }],
                        "{country:?} {case}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_early_wage_cap_releases_the_queue_but_keeps_the_party() {
        let g = board(75);
        for (case, frame, count, expected) in [
            ("below", 2592, 20, Some(24)),
            ("ready", 2592, 24, Some(24)),
            ("last", 2608, 22, Some(0)),
            ("casualties", 3648, 9, Some(0)),
            ("still waiting", 6999, 8, Some(0)),
            ("not enough", 7000, 8, None),
            ("enough", 7000, 9, Some(0)),
            ("released", 3648, 4, None),
            ("late", 12000, 18, None),
            ("disabled", 3600, 12, Some(30)),
            ("disabled late", 4000, 12, Some(0)),
        ] {
            let v = scenario(frame, count);
            let w = World::read(&v).unwrap();
            let mut p = policy();
            if case.starts_with("disabled") {
                p.knobs = Options::parse(["--ablate", "volley-fund"].map(Into::into))
                    .unwrap()
                    .policy
                    .knobs;
            }
            let Some(bid) = Volley::offer(&w, &g, p, Country::Germany) else {
                assert_eq!(expected, None, "{case}");
                continue;
            };
            assert_eq!(Some(bid.wave.train), expected, "{case}");
            assert_eq!(bid.wave.launch, 18, "{case}");
            assert_eq!(bid.halls, 2, "{case}");
        }
    }

    #[test]
    fn the_search_moves_past_a_factory_and_respects_recent_sight() {
        let mut g = Geography::default();
        let from = Cell(124, 62);
        let seat = Cell(78, 106);
        assert_eq!(sweep(&g, from, seat, 4000), Some(Cell(72, 112)));
        let mut v = scenario(4096, 1);
        v["exploredTerrain"] = json!([{"x":72,"y":112,"cells":"g"}]);
        let w = World::read(&v).unwrap();
        g.update(&w);
        assert_eq!(sweep(&g, from, seat, w.frame), Some(Cell(72, 109)));
    }

    #[test]
    fn a_party_searches_the_rear_only_after_entering_a_vacant_front() {
        let b = compile("[BuildingTypes]\n1=NACNST\n[NACNST]\nConstructionYard=yes\n");
        let g = board(18);
        let mut registry = Registry::default();
        for (i, (name, count, visible, aim)) in [
            ("scout", 4, false, None),
            ("party", 5, false, Some(Cell(44, 30))),
            ("found", 5, true, Some(Cell(38, 30))),
            ("lost", 5, false, Some(Cell(44, 30))),
        ]
        .into_iter()
        .enumerate()
        {
            let mut v = scenario(4464 + i as u32 * 16, count);
            if visible {
                v["enemies"] = json!([{"id":"them","type":"NACNST","category":"building","x":42,"y":31,"owner":"red","health":100}]);
            }
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &b);
            let intel = Intel::read(&w, &b, policy());
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &b,
                intel: &intel,
                policy: policy(),
            };
            assert_eq!(
                inside(&t, Cell(38, 30), &w.units),
                aim,
                "{name}: {count} men"
            );
        }
    }

    #[test]
    fn no_renewal_after_casualties_or_a_time_jump() {
        for (f, n, expected) in [
            (1663, 4, Some(14)),
            (1664, 4, None),
            (1664, 5, Some(0)),
            (5499, 9, Some(0)),
            (5500, 30, None),
        ] {
            let v = scenario(f, n);
            let w = World::read(&v).unwrap();
            assert_eq!(
                Volley::offer(&w, &board(80), policy(), Country::Russia).map(|x| x.wave.train),
                expected,
                "frame {f}, troops {n}"
            );
        }
    }

    #[test]
    fn a_wall_only_reserves_money_for_the_current_party_and_offer() {
        let b = compile(
            "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n[InfantryTypes]\n1=E1\n2=GGI\n[NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n[E1]\nStrength=125\nSpeed=4\nCost=200\n",
        );
        let mut d = Director::default();
        let mut swarm = Swarm {
            stormed: Some(3700),
            ..Default::default()
        };
        let mut g = board(18);
        let mut registry = Registry::default();
        let mut previous = false;
        for (i, (name, want)) in [
            ("wall", true),
            ("no offer", false),
            ("offer again", true),
            ("empty", false),
            ("veto", false),
            ("disabled", false),
        ]
        .into_iter()
        .enumerate()
        {
            let frame = 4304 + i as u32 * 16;
            let mut v = scenario(frame, 12);
            v["players"][0]["country"] = json!("Americans");
            for u in v["units"].as_array_mut().unwrap() {
                u["type"] = json!("E1");
            }
            v["terrain"] = json!([{"x":37,"y":30,"kind":1,"siteFlags":2097152}]);
            v["enemies"] = json!([{"id":"them","type":"NACNST","category":"building","x":38,"y":30,"owner":"red","health":100}]);
            if name != "no offer" {
                v["actions"] =
                    json!([{"id":"missile","type":"GGI","category":"infantry","kind":"produce"}]);
            }
            let mut p = policy();
            if name == "disabled" {
                p.knobs = Options::parse(["--ablate", "rifle-rush"].map(Into::into).to_vec())
                    .unwrap()
                    .policy
                    .knobs;
            }
            let w = World::read(&v).unwrap();
            g.update(&w);
            let ids = registry.advance(&w, &b);
            let mut intel = Intel::read(&w, &b, p);
            intel.directive.volley = Volley::offer(&w, &g, p, Country::America);
            let mut op = crate::operations::Directive::default();
            op.recall = name == "veto";
            d.commit(w.frame, &mut intel.directive, op, Decision::default());
            let mut t = Turn {
                w: &w,
                map: &g,
                book: &b,
                ids: &ids,
                intel: &intel,
                policy: p,
            };
            t.policy.breach = previous;
            let mut a = Activity::default();
            if name == "empty" {
                a.occupied.extend(ids.units.keys().copied());
            }
            t.policy.breach = swarm.plan(&t, &mut a, &mut vec![]);
            assert_eq!(t.policy.breach, want, "{name}");
            assert_eq!(defers(&t, "GAWEAP"), want, "{name} funding");
            assert_eq!(
                requests(&t).contains(&(249, "GGI".to_owned())),
                want,
                "{name} demand"
            );
            previous = t.policy.breach;
        }
    }

    #[test]
    fn a_dug_in_squad_uses_the_deployed_range_on_a_visible_splash_gun() {
        let b = compile(
            "[InfantryTypes]\n1=E1\n2=E2\n[VehicleTypes]\n1=HTK\n\
            [E1]\nStrength=125\nSpeed=4\nPrimary=Base\nSecondary=Strong\nDeployFire=yes\nDeployer=yes\n\
            [E2]\nStrength=125\nSpeed=4\nPrimary=Base\n\
            [HTK]\nStrength=180\nArmor=heavy\nSpeed=8\nPrimary=Splash\n\
            [Base]\nDamage=15\nRange=4\nROF=20\n[Strong]\nDamage=25\nRange=5\nROF=15\n\
            [Splash]\nDamage=25\nRange=5\nROF=25\nWarhead=AA\n[AA]\nCellSpread=1\n",
        );
        let g = board(48);
        for (why, wants) in [
            ("near", true),
            ("far", false),
            ("unavailable", false),
            ("occupied", false),
            ("disabled", false),
            ("aims", false),
            ("mobile", false),
            ("recall", false),
        ] {
            let mut v = scenario(3600, 10);
            v["players"][0]["country"] = "Americans".into();
            for u in v["units"].as_array_mut().unwrap() {
                u["type"] = "E1".into();
            }
            v["units"][0]["deployed"] = (why != "mobile").into();
            if why == "aims" {
                v["units"][0]["target"] = "car".into();
                v["units"][0]["targetInRange"] = true.into();
            }
            v["enemies"] = json!([
                {"id":"soldier","type":"E2","category":"infantry","owner":"red","health":100,"x":35,"y":30},
                {"id":"car","type":"HTK","category":"vehicle","owner":"red","health":100,"x":if why=="far" {38} else {37},"y":30}
            ]);
            v["actions"] = json!([{"id":"close","kind":"attack","unit":"u0","target":"soldier"}]);
            if why != "unavailable" {
                v["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"shot","kind":"attack","unit":"u0","target":"car"}));
            }
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &b);
            let mut p = policy();
            if why == "disabled" {
                p.knobs = Options::parse(["--ablate", "volley-focus"].map(Into::into))
                    .unwrap()
                    .policy
                    .knobs;
            }
            let mut intel = Intel::read(&w, &b, p);
            intel.directive.volley = Volley::offer(&w, &g, p, Country::America);
            if why == "recall" {
                intel.directive.volley = None;
            }
            let t = Turn {
                w: &w,
                book: &b,
                map: &g,
                ids: &ids,
                intel: &intel,
                policy: p,
            };
            let mut tasks = Activity::default();
            if why == "occupied" {
                tasks.occupied.insert(ids.id(w.units[0]));
            }
            let mut out = vec![];
            Swarm::default().plan(&t, &mut tasks, &mut out);
            let orders = crate::execute::resolve(&w, out);
            assert_eq!(
                orders.iter().any(|s| s == "shot"),
                wants,
                "{why} {orders:?}"
            );
            assert_eq!(tasks.verified, 0);
        }
    }

    #[test]
    fn riflemen_can_finish_deploying_even_when_their_aliases_overlap() {
        use crate::execute::{self, Issued};
        let book = compile(
            "[InfantryTypes]\n1=E1\n2=E2\n\
            [E1]\nStrength=125\nSpeed=4\nPrimary=Gun\nSecondary=Gun\nDeployFire=yes\nDeployer=yes\n\
            [E2]\nStrength=125\nSpeed=4\nPrimary=Gun\n[Gun]\nDamage=15\nRange=4\nROF=20\n",
        );
        let g = board(60);
        for (case, men) in [("known", 1), ("lost", 1), ("crowd", 2), ("disabled", 2)] {
            let mut swarm = Swarm::default();
            let mut tracks = Registry::default();
            let mut p = policy();
            if case == "disabled" {
                p.knobs = Options::parse(["--ablate", "volley-drill"].map(Into::into))
                    .unwrap()
                    .policy
                    .knobs;
            }
            for f in [2240, 2256, 2272, 2288, 2304] {
                let mut v = scenario(f, men);
                v["players"][0]["country"] = "Americans".into();
                v["actions"] = json!([]);
                for i in 0..men {
                    let alias = format!("new-{f}-{i}");
                    let u = &mut v["units"][i];
                    u["id"] = json!(alias);
                    u["type"] = "E1".into();
                    u["x"] = 32.into();
                    u["deployed"] = false.into();
                    v["actions"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"id":format!("dig-{i}"),"unit":alias,"kind":"deploy"}));
                }
                if f != 2304 || men > 1 {
                    v["enemies"] = json!([{"id":"threat","type":"E2","category":"infantry",
                        "owner":"red","health":100,"x":35,"y":30}]);
                }
                let w = World::read(&v).unwrap();
                let ids = tracks.advance(&w, &book);
                let mut intel = Intel::read(&w, &book, p);
                intel.directive.volley = Volley::offer(&w, &g, p, Country::America);
                let t = Turn {
                    w: &w,
                    book: &book,
                    map: &g,
                    ids: &ids,
                    intel: &intel,
                    policy: p,
                };
                let mut tasks = Activity::default();
                let mut out = vec![];
                swarm.plan(&t, &mut tasks, &mut out);
                for &id in ids.units.keys() {
                    tasks.authors.insert(id, "swarm");
                    if f > 2240 {
                        assert_eq!(ids.slot_only(id), men > 1, "{case} {f}");
                    }
                }
                let orders = execute::resolve(&w, out);
                let sent = execute::dispatched(&t, &orders);
                match (case, f) {
                    ("known", 2304) => {
                        assert!(
                            matches!(sent.values().next(), Some(Issued::March(..))),
                            "{orders:?}"
                        );
                    }
                    ("disabled", _) | (_, 2240) | ("lost", 2256) | ("crowd", 2304) => {
                        assert_eq!(
                            sent.values().filter(|&&j| j == Issued::Deploy).count(),
                            men,
                            "{case} {f} {orders:?}"
                        );
                    }
                    _ => assert!(orders.is_empty(), "{case} {f} {orders:?}"),
                }
                if case == "lost" && f == 2240 {
                    swarm.submitted(f, &tasks, &Dispatch::default());
                } else {
                    swarm.submitted(f, &tasks, &sent);
                }
                if men > 1 && f == 2256 && case != "disabled" {
                    assert!(
                        swarm.turned.is_empty(),
                        "no personal receipt survives a tie"
                    );
                }
            }
        }
    }

    #[test]
    fn a_late_half_wave_rechecks_the_actual_roster_after_a_time_jump() {
        let b = compile("[InfantryTypes]\n1=E1\n[E1]\nStrength=125\nSpeed=4\nCost=200\n");
        let mut swarm = Swarm::default();
        let mut registry = Registry::default();
        let g = board(60);
        let p = policy();
        for (case, frame, count, inside, busy, bid, admitted, started) in [
            ("early", 6400, 8, 0, false, true, 8, false),
            ("jump", 7056, 8, 0, false, false, 0, false),
            ("rally", 7072, 9, 0, false, true, 9, true),
            ("escort", 7088, 9, 0, true, true, 0, false),
            ("returned", 7104, 9, 0, false, true, 9, true),
            ("outside", 7120, 8, 4, false, false, 0, false),
            ("entered", 7136, 8, 5, false, true, 8, true),
            ("diverted", 7152, 8, 5, true, true, 0, false),
            ("expired", 12000, 9, 9, false, false, 0, false),
        ] {
            let mut v = scenario(frame, count);
            v["players"][0]["country"] = "Americans".into();
            for i in 0..count {
                v["units"][i]["type"] = "E1".into();
                v["units"][i]["x"] = json!(if i < inside { 75 } else { 48 });
            }
            // The scout in the base is not a member of the rifle party.
            v["units"].as_array_mut().unwrap().push(json!({
                "id":"scout","type":"FV","category":"vehicle","x":78,"y":30,"health":100
            }));
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &b);
            let mut intel = Intel::read(&w, &b, p);
            intel.directive.volley = Volley::offer(&w, &g, p, Country::America);
            assert_eq!(intel.directive.volley.is_some(), bid, "{case}");
            let turn = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &b,
                intel: &intel,
                policy: p,
            };
            let mut tasks = Activity::default();
            let escort = ids.id(w.units[0]);
            if busy {
                tasks.occupied.insert(escort);
            }
            let mut out = vec![];
            swarm.plan(&turn, &mut tasks, &mut out);
            assert_eq!(tasks.daring.len(), admitted, "{case}");
            assert_eq!(swarm.stormed.is_some(), started, "{case}");
            if busy {
                assert!(!tasks.daring.contains(&escort), "{case}");
            }
            if admitted == 0 {
                assert!(out.is_empty(), "{case}");
            }
        }
    }

    #[test]
    fn departure_counts_observed_troops_at_rally_only() {
        let b = compile(
            "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n[InfantryTypes]\n1=E1\n[NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n[E1]\nStrength=125\nSpeed=4\nCost=100\n",
        );
        let mut d = Director::default();
        let mut swarm = Swarm::default();
        let mut registry = Registry::default();
        let g = board(80);
        let p = policy();
        let rally = Cell(67, 30);
        for (f, present, blocked, starts) in [
            (3200, 17, false, false),
            (3216, 18, true, false),
            (3232, 17, false, false),
            (3248, 18, false, true),
        ] {
            let mut v = scenario(f, 20);
            v["players"][0]["country"] = json!("Americans");
            for u in v["units"].as_array_mut().unwrap() {
                u["type"] = json!("E1");
            }
            for i in 0usize..present {
                v["units"][i]["x"] = json!(rally.0 + i as i32 % 4);
                v["units"][i]["y"] = json!(rally.1 + i as i32 / 4);
            }
            // The leader is moving through the outer edge of the rally.
            // A denied stop is not a departure. Count the next observation.
            v["units"][0]["moving"] = true.into();
            v["units"][0]["capabilities"] = json!(["march", "attack_march", "stop"]);
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &b);
            let mut intel = Intel::read(&w, &b, p);
            intel.directive = d.decide(&w, &g, &b, &intel, p);
            let mut op = crate::operations::Directive::default();
            op.blocked = blocked;
            d.commit(w.frame, &mut intel.directive, op, Decision::default());
            let t = Turn {
                w: &w,
                map: &g,
                book: &b,
                ids: &ids,
                intel: &intel,
                policy: p,
            };
            let mut a = Activity::default();
            let mut orders = vec![];
            swarm.plan(&t, &mut a, &mut orders);
            let halt = orders
                .iter()
                .any(|(_, intent)| matches!(intent,Intent::Stance(u,"stop") if u.id=="u0"));
            assert_eq!(halt, !blocked && !starts, "frame {f}");
            assert_eq!(swarm.stormed, starts.then_some(f), "frame {f}");
            assert_eq!(a.daring.is_empty(), blocked, "frame {f}");
            assert_eq!(a.verified, 0);
        }
    }

    #[test]
    fn a_loss_window_tracks_surviving_rifles_and_the_current_enemy_building() {
        let b = compile(
            "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n[InfantryTypes]\n1=E1\n2=E2\n\
            [NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\nStrength=500\nCost=500\n\
            [NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n[E1]\nStrength=125\nSpeed=4\nCost=200\nPrimary=Rifle\n\
            [E2]\nStrength=125\nSpeed=4\nCost=100\nPrimary=Rifle\n[Rifle]\nDamage=20\nRange=4\nROF=20\n",
        );
        let g = board(60);
        for (label, keep) in [
            ("in contact", true),
            ("thin line", false),
            ("half lost", false),
            ("retreat route", false),
            ("stragglers", false),
            ("no aim", false),
            ("base hit", false),
            ("outdated", false),
            ("disabled", false),
            ("probe", false),
            ("veto", true),
        ] {
            let mut d = Director::default();
            let mut p = policy();
            if label == "base hit" {
                // With the default zero threshold the earlier containment
                // branch would preempt the loss window under examination.
                p.knobs =
                    Options::parse(["--tune", "campaign.contain_pressure=1000"].map(Into::into))
                        .unwrap()
                        .policy
                        .knobs;
            }
            if label == "disabled" {
                p.knobs = Options::parse(["--ablate", "volley-contact"].map(Into::into))
                    .unwrap()
                    .policy
                    .knobs;
            }
            let now = if label == "outdated" { 7000 } else { 4000 };
            let survivors = if label == "half lost" { 15 } else { 19 };
            // A conscript costs half a GI. Make the cheap column cross
            // the same economic loss threshold without losing half its men.
            let initial = if label == "probe" { 35 } else { 30 };
            for (frame, men) in [
                (now - 16, initial),
                (now, survivors),
                (now + 16, survivors),
                (now + 784, survivors),
            ] {
                let mut v = scenario(frame, men);
                let probe = label == "probe";
                if !probe {
                    v["players"][0]["country"] = "Americans".into();
                }
                for (j, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
                    if !probe {
                        u["type"] = "E1".into();
                    }
                    let meeting = match label {
                        "stragglers" if j >= 8 => 35,
                        "thin line" if j >= 4 => 60,
                        "no aim" => 73,
                        _ => 75,
                    };
                    u["x"] = meeting.into();
                    u["y"] = (30 + j % 3).into();
                }
                if label == "base hit" {
                    v["buildings"][0]["health"] = 50.into();
                }
                if label != "retreat route" && frame == now {
                    v["enemies"] = json!([{"id":"hall","type":"NAHAND","category":"building","owner":"red","health":65,"x":80,"y":30}]);
                }
                let w = World::read(&v).unwrap();
                let mut i = Intel::read(&w, &b, p);
                i.objective = Some(Cell(80, 30));
                let mut order = d.decide(&w, &g, &b, &i, p);
                if frame == now {
                    assert!(
                        order.losses >= 1500 && order.losses > order.field / 2,
                        "{label}: {}",
                        order.losses
                    );
                    assert_eq!(order.phase == Phase::Regroup, !keep, "{label} at {frame}");
                    assert_eq!(order.volley.is_some(), keep, "{label} at {frame}");
                    if label == "veto" {
                        let mut op = crate::operations::Directive::default();
                        op.blocked = true;
                        d.commit(frame, &mut order, op, Decision::default());
                        assert!(order.volley.is_none(), "{label} at {frame}");
                    }
                } else if frame == now + 16 {
                    assert_eq!(order.phase, Phase::Regroup, "lost contact: {label}");
                    assert!(order.volley.is_none(), "lost contact: {label}");
                } else if frame > now {
                    assert_eq!(order.losses, 0, "expired: {label}");
                    assert_ne!(order.phase, Phase::Regroup, "expired: {label}");
                }
            }
        }
    }

    #[test]
    fn strategy_can_veto_the_order_and_restore_it_without_taking_an_escort() {
        let v = scenario(1408, 12);
        let w = World::read(&v).unwrap();
        let g = board(80);
        let p = policy();
        let b = compile(
            "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n[InfantryTypes]\n1=E2\n[NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n[E2]\nStrength=125\nSpeed=4\nCost=100\n",
        );
        let tracks = Registry::default().advance(&w, &b);
        let escort = tracks.id(w.units[0]);
        let mut d = Director::default();
        let mut swarm = Swarm::default();
        for (name, blocked, goal, approved) in [
            ("opening", false, None, true),
            ("cut", true, None, false),
            ("secure", false, Some(Goal::Secure), false),
            ("resume", false, Some(Goal::Attack), true),
        ] {
            let mut intel = Intel::read(&w, &b, p);
            intel.directive = d.decide(&w, &g, &b, &intel, p);
            assert_eq!(intel.directive.phase, Phase::Establish, "{name}");
            let mut op = crate::operations::Directive::default();
            op.blocked = blocked;
            d.commit(
                w.frame,
                &mut intel.directive,
                op,
                Decision {
                    goal,
                    ..Default::default()
                },
            );
            let t = Turn {
                w: &w,
                map: &g,
                book: &b,
                ids: &tracks,
                intel: &intel,
                policy: p,
            };
            let mut tasks = Activity::default();
            tasks.occupied.insert(escort);
            let mut proposals = vec![];
            swarm.plan(&t, &mut tasks, &mut proposals);
            assert_eq!(charging(&t, "E2"), approved, "{name} admission");
            assert_eq!(
                requests(&t).contains(&(248, "E2".into())),
                approved,
                "{name} requests"
            );
            assert_eq!(
                tasks.daring.len(),
                if approved { 11 } else { 0 },
                "{name} assignment"
            );
            assert!(!tasks.daring.contains(&escort), "{name} escort");
            assert_eq!(tasks.verified, 0, "{name} no receipt");
            assert_eq!(
                !crate::execute::resolve(&w, proposals).is_empty(),
                approved,
                "{name} orders"
            );
        }
    }
}
