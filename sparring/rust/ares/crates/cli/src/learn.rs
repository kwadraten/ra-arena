//! Structured per-step learning log and prediction ledger (`--learn-log`).
use crate::{
    economy::TANK,
    options::Policy,
    params::Params,
    rules::{Book, Kind, Role},
    strategic::{Intel, building, price},
    world::{World, num},
};
use ares_strategy::{
    belief::{BeliefSummary, EconomyTier, Funding},
    director::StrategicPosture,
    lanchester::BattlePrediction,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::File,
    io::{self, Write},
    path::PathBuf,
};

pub const MAX_BYTES: u64 = 64 << 20;
const MAX_RECORDS_PER_STEP: usize = 16;
const TRUNCATED_SENTINEL: &[u8] = b"{\"schema\":1,\"truncated\":true}\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanchesterRecord {
    pub context: &'static str,
    pub win_prob_bps: u32,
    pub own_rem: i64,
    pub enemy_rem: i64,
    pub duration_frames: u32,
    pub own_val: i64,
    pub enemy_val: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldRaceRecord {
    pub eta: u32,
    pub enemy_eta: u32,
    pub opposition: i64,
    pub share: i64,
    pub score: i64,
}

#[derive(Debug, Default, Clone)]
pub struct PredictionLedger {
    pub active: bool,
    pub lanchester: Vec<LanchesterRecord>,
    pub field_race: Vec<FieldRaceRecord>,
}

impl PredictionLedger {
    pub fn new(active: bool) -> Self {
        Self {
            active,
            lanchester: Vec::new(),
            field_race: Vec::new(),
        }
    }

    pub fn record_lanchester(&mut self, record: LanchesterRecord) {
        if !self.active || self.lanchester.len() >= MAX_RECORDS_PER_STEP {
            return;
        }
        self.lanchester.push(record);
    }

    pub fn record_field_race(&mut self, record: FieldRaceRecord) {
        if !self.active || self.field_race.len() >= MAX_RECORDS_PER_STEP {
            return;
        }
        self.field_race.push(record);
    }
}

thread_local! {
    static LEDGER: RefCell<Option<PredictionLedger>> = const { RefCell::new(None) };
}

pub fn start_ledger() {
    LEDGER.with(|cell| {
        *cell.borrow_mut() = Some(PredictionLedger::new(true));
    });
}

pub fn finish_ledger() -> PredictionLedger {
    LEDGER.with(|cell| cell.borrow_mut().take().unwrap_or_default())
}

pub fn record_lanchester(
    context: &'static str,
    pred: &BattlePrediction,
    own_val: i64,
    enemy_val: i64,
) {
    LEDGER.with(|cell| {
        if let Some(ledger) = cell.borrow_mut().as_mut() {
            ledger.record_lanchester(LanchesterRecord {
                context,
                win_prob_bps: pred.win_prob_bps,
                own_rem: pred.own_remaining_value,
                enemy_rem: pred.enemy_remaining_value,
                duration_frames: pred.duration_frames,
                own_val,
                enemy_val,
            });
        }
    });
}

pub fn record_field_race(eta: u32, enemy_eta: u32, opposition: i64, share: i64, score: i64) {
    LEDGER.with(|cell| {
        if let Some(ledger) = cell.borrow_mut().as_mut() {
            ledger.record_field_race(FieldRaceRecord {
                eta,
                enemy_eta,
                opposition,
                share,
                score,
            });
        }
    });
}

pub struct LearnLog {
    file: File,
    written: u64,
    max_bytes: u64,
    truncated: bool,
    wrote_meta: bool,
}

impl LearnLog {
    pub fn create_new(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            file: File::create_new(path)?,
            written: 0,
            max_bytes: MAX_BYTES,
            truncated: false,
            wrote_meta: false,
        })
    }

    #[cfg(test)]
    fn with_max_bytes(file: File, max_bytes: u64) -> Self {
        Self {
            file,
            written: 0,
            max_bytes,
            truncated: false,
            wrote_meta: false,
        }
    }

    pub fn write_step(&mut self, value: &Value) -> io::Result<()> {
        if self.truncated {
            return Ok(());
        }
        let mut line = serde_json::to_vec(value).map_err(io::Error::other)?;
        line.push(b'\n');
        if self.written.saturating_add(line.len() as u64) > self.max_bytes {
            self.truncated = true;
            self.file.write_all(TRUNCATED_SENTINEL)?;
            self.file.flush()?;
            self.written = self.written.saturating_add(TRUNCATED_SENTINEL.len() as u64);
            return Ok(());
        }
        self.file.write_all(&line)?;
        self.file.flush()?;
        self.written += line.len() as u64;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_step(
        &mut self,
        w: &World,
        book: &Book,
        intel: &Intel,
        policy: Policy,
        orders: &[String],
        modules_mask: crate::options::ModuleMask,
        ledger: &PredictionLedger,
    ) -> io::Result<()> {
        let include_meta = w.tick == 0 && !self.wrote_meta;
        if include_meta {
            self.wrote_meta = true;
        }
        let row = build_step(
            w,
            book,
            intel,
            policy,
            orders,
            modules_mask,
            ledger,
            include_meta,
        );
        self.write_step(&row)
    }
}

fn tier_code(tier: EconomyTier) -> u8 {
    match tier {
        EconomyTier::Standard => 0,
        EconomyTier::Boosted => 1,
        EconomyTier::Abundant => 2,
    }
}

fn funding_code(funding: Funding) -> u8 {
    match funding {
        Funding::Standard => 0,
        Funding::Grant => 1,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_step(
    w: &World,
    book: &Book,
    intel: &Intel,
    policy: Policy,
    orders: &[String],
    modules_mask: crate::options::ModuleMask,
    ledger: &PredictionLedger,
    include_meta: bool,
) -> Value {
    let own_unit_value: i64 = w
        .units
        .iter()
        .map(|&u| i64::from(price(book.profile(u))) * i64::from(u.hp.unwrap_or(100)) / 100)
        .sum();
    let own_building_value: i64 = w
        .bases
        .iter()
        .map(|&b| i64::from(price(book.profile(b))) * i64::from(b.hp.unwrap_or(100)) / 100)
        .sum();

    let mut vis_enemy_units = 0usize;
    let mut vis_enemy_buildings = 0usize;
    let mut vis_enemy_value = 0i64;
    for t in &intel.targets {
        if !t.enemy {
            continue;
        }
        if building(t.object) || t.stats.building {
            vis_enemy_buildings += 1;
        } else {
            vis_enemy_units += 1;
        }
        vis_enemy_value += i64::from(price(t.stats)) * i64::from(t.object.hp.unwrap_or(100)) / 100;
    }

    let gems_visible = w.ores.iter().filter(|(_, gems)| *gems).count();
    let ores_visible = w.ores.len() - gems_visible;

    let dev = &intel.directive.development;
    let alloc = &dev.allocation;
    let chosen_idx = StrategicPosture::ALL
        .iter()
        .position(|&p| p == alloc.posture)
        .unwrap_or(5);
    let active = alloc.scores.len() == 7;
    let postures = [
        "Attack",
        "Harass",
        "Expand",
        "Develop",
        "Defend",
        "Wait",
        "BaseTrade",
    ];
    let di = &dev.director_input;
    let propensity = if active { dev.propensity } else { 1.0 };

    let default_belief = BeliefSummary::default();
    let belief = intel
        .knowledge
        .primary()
        .map(|e| &e.belief)
        .unwrap_or(&default_belief);
    let timing = &intel.directive.operation.timing;

    let mut obj = serde_json::Map::new();
    obj.insert("schema".into(), json!(1));
    obj.insert("tick".into(), json!(w.tick));
    obj.insert("frame".into(), json!(w.frame));
    if include_meta {
        obj.insert(
            "meta".into(),
            json!({
                "registry_digest": Params::registry_digest(),
                "params_digest": policy.knobs.params.digest(),
                "params_explicit": policy.knobs.params.explicit().collect::<BTreeMap<_, _>>(),
                "disabled_modules": policy.knobs.disabled_modules(),
                "director_tau": policy.director_tau,
                "director_seed": policy.director_seed,
            }),
        );
    }
    obj.insert(
        "state".into(),
        json!({
            "cash": w.cash.unwrap_or(0),
            "power_gen": num(&w.view["economy"], "powerOutput").unwrap_or(0),
            "power_use": num(&w.view["economy"], "powerDrain").unwrap_or(0),
            "own_units": w.units.len(),
            "own_buildings": w.bases.len(),
            "own_harvesters": w.units.iter().filter(|u| book.has_role(u.code, Role::Miner)).count(),
            "own_tanks": w.units.iter().filter(|u| TANK.contains(&u.code)).count(),
            "own_infantry": w.units.iter().filter(|u| u.category == "infantry").count(),
            "own_aircraft": w.units.iter().filter(|u| u.category == "aircraft" || book.profile(**u).aircraft).count(),
            "own_unit_value": own_unit_value,
            "own_building_value": own_building_value,
            "own_bases": w.count_codes(book.codes_of_kind(Kind::ConYard)),
            "vis_enemy_units": vis_enemy_units,
            "vis_enemy_buildings": vis_enemy_buildings,
            "vis_enemy_value": vis_enemy_value,
            "ores_visible": ores_visible,
            "gems_visible": gems_visible,
            "orders_count": orders.len(),
        }),
    );
    obj.insert("modules_mask".into(), json!(modules_mask));
    let mut director_obj = serde_json::Map::new();
    director_obj.insert("active".into(), json!(active));
    director_obj.insert("posture".into(), json!(format!("{:?}", alloc.posture)));
    director_obj.insert("chosen_idx".into(), json!(chosen_idx));
    director_obj.insert("tau".into(), json!(policy.director_tau));
    director_obj.insert("propensity".into(), json!(propensity));
    if active {
        let scores: [i64; 7] = std::array::from_fn(|i| alloc.scores[i].score);
        director_obj.insert("scores".into(), json!(scores));
        director_obj.insert("postures".into(), json!(postures));
        director_obj.insert(
            "input".into(),
            json!({
                "can_attack": i32::from(di.campaign.can_attack),
                "can_harass": i32::from(di.campaign.can_harass),
                "can_base_trade": i32::from(di.campaign.can_base_trade),
                "available_force": di.campaign.available_force,
                "home_threat": di.campaign.home_threat,
                "home_defense": di.campaign.home_defense,
                "target_value": di.campaign.target_value,
                "can_expand": i32::from(di.economy.can_expand),
                "expand_cost": di.economy.expand_cost,
                "expand_income_gain": di.economy.expand_income_gain,
                "can_develop_tech": i32::from(di.economy.can_develop_tech),
                "tech_cost": di.economy.tech_cost,
                "tech_counter_gain": di.economy.tech_counter_gain,
                "win_prob_bps": di.prediction.win_prob_bps,
                "outcome": format!("{:?}", di.prediction.outcome),
                "anti_air_gap": di.prediction.deficits.anti_air_gap,
                "siege_gap": di.prediction.deficits.siege_gap,
                "net_growth_delta_900": di.timing.net_growth_delta_900,
                "urgency_bps": di.timing.urgency_bps,
                "wait_cost_per_900": di.timing.wait_cost_per_900,
                "inferred_expansion_bps": di.belief.inferred_expansion_bps,
                "inferred_aggression_bps": di.belief.inferred_aggression_bps,
                "inferred_tech_bps": di.belief.inferred_tech_bps,
            }),
        );
    }
    obj.insert("director".into(), Value::Object(director_obj));
    obj.insert(
        "predictions".into(),
        json!({
            "belief": {
                "expected_hidden_army": belief.expected_hidden_army,
                "p90_hidden_army": belief.p90_hidden_army,
                "expected_income900": belief.expected_income900,
                "expected_capacity900": belief.expected_capacity900,
                "expected_cash": belief.expected_cash,
                "expected_unspent": belief.expected_unspent,
                "dominant_tier": tier_code(belief.dominant_tier),
                "dominant_funding": funding_code(belief.dominant_funding),
                "dominant_posture": format!("{:?}", belief.dominant_posture),
                "economy_scale_bps": belief.economy_scale_bps,
                "entropy_bps": belief.entropy_bps,
            },
            "lanchester": ledger.lanchester.iter().map(|r| json!({
                "context": r.context,
                "win_prob_bps": r.win_prob_bps,
                "own_rem": r.own_rem,
                "enemy_rem": r.enemy_rem,
                "duration_frames": r.duration_frames,
                "own_val": r.own_val,
                "enemy_val": r.enemy_val,
            })).collect::<Vec<_>>(),
            "timing": {
                "net_growth_delta_900": timing.net_growth_delta_900,
                "earliest_close_frame": timing.earliest_close_frame,
                "windows": timing.windows.iter().map(|win| json!({
                    "kind": format!("{:?}", win.kind),
                    "closes_at_frame": win.closes_at_frame,
                    "latest_departure_frame": win.latest_departure_frame,
                    "wait_cost_per_900": win.wait_cost_per_900,
                    "urgency_bps": win.urgency_bps,
                    "gate_discount_bps": win.gate_discount_bps,
                })).collect::<Vec<_>>(),
            },
            "field_race": ledger.field_race.iter().map(|r| json!({
                "eta": r.eta,
                "enemy_eta": r.enemy_eta,
                "opposition": r.opposition,
                "share": r.share,
                "score": r.score,
            })).collect::<Vec<_>>(),
        }),
    );
    Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ares-learn-{tag}-{}-{:?}.jsonl",
            std::process::id(),
            std::thread::current().id()
        ))
    }

    /// A mask in which one word is set, whatever the number of switches.
    fn mask(word: usize, value: u64) -> crate::options::ModuleMask {
        let mut m = crate::options::ModuleMask::default();
        m[word] = value;
        m
    }

    #[test]
    fn inactive_ledger_is_noop_and_active_caps_at_limit() {
        let mut inactive = PredictionLedger::new(false);
        assert_eq!(inactive.lanchester.capacity(), 0);
        assert_eq!(inactive.field_race.capacity(), 0);
        inactive.record_lanchester(LanchesterRecord {
            context: "noop",
            win_prob_bps: 5000,
            own_rem: 100,
            enemy_rem: 100,
            duration_frames: 64,
            own_val: 1000,
            enemy_val: 1000,
        });
        inactive.record_field_race(FieldRaceRecord {
            eta: 100,
            enemy_eta: 200,
            opposition: 300,
            share: 2500,
            score: 800,
        });
        assert!(inactive.lanchester.is_empty());
        assert!(inactive.field_race.is_empty());
        assert_eq!(inactive.lanchester.capacity(), 0);
        assert_eq!(inactive.field_race.capacity(), 0);

        // Thread-local inactive calls are also no-ops.
        record_lanchester("noop", &BattlePrediction::default(), 10, 20);
        record_field_race(10, 20, 30, 40, 50);
        assert!(!finish_ledger().active);

        start_ledger();
        for i in 0..32 {
            record_lanchester(
                "op",
                &BattlePrediction {
                    win_prob_bps: i,
                    ..Default::default()
                },
                100,
                200,
            );
            record_field_race(i, i + 10, 0, 2000, 100);
        }
        let filled = finish_ledger();
        assert!(filled.active);
        assert_eq!(filled.lanchester.len(), MAX_RECORDS_PER_STEP);
        assert_eq!(filled.field_race.len(), MAX_RECORDS_PER_STEP);
    }

    #[test]
    fn learn_log_writes_valid_jsonl_meta_and_truncation_sentinel() {
        let path = temp_path("schema");
        let _ = std::fs::remove_file(&path);
        let book = Book::default();
        let policy = Policy::default();
        let raw_v0 = json!({
            "tick": 0, "frame": 0, "rally": [10, 10],
            "units": [{"id": "u1", "type": "HTNK", "category": "vehicle", "x": 10, "y": 10, "health": 100}],
            "buildings": [{"id": "b1", "type": "NACNST", "category": "building", "x": 10, "y": 12, "health": 100}],
            "enemies": [], "neutralBuildings": [], "production": [], "terrain": [],
            "actions": [], "economy": {"credits": 10000, "powerOutput": 100, "powerDrain": 20}
        });
        let raw_v1 = json!({
            "tick": 1, "frame": 16, "rally": [10, 10],
            "units": [], "buildings": [],
            "enemies": [], "neutralBuildings": [], "production": [], "terrain": [],
            "actions": [], "economy": {"credits": 9500, "powerOutput": 100, "powerDrain": 20}
        });
        let w0 = World::read(&raw_v0).unwrap();
        let intel0 = Intel::read(&w0, &book, policy);
        let w1 = World::read(&raw_v1).unwrap();
        let intel1 = Intel::read(&w1, &book, policy);

        let mut log = LearnLog::create_new(path.clone()).unwrap();
        let ledger = PredictionLedger::new(true);
        log.record_step(&w0, &book, &intel0, policy, &[], mask(0, 1), &ledger)
            .unwrap();
        log.record_step(
            &w1,
            &book,
            &intel1,
            policy,
            &["act1".to_owned()],
            mask(1, 2),
            &ledger,
        )
        .unwrap();
        drop(log);

        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["schema"], 1);
        assert_eq!(lines[0]["tick"], 0);
        assert!(lines[0]["meta"].is_object());
        assert_eq!(lines[0]["meta"]["director_tau"], 0);
        assert_eq!(lines[0]["state"]["cash"], 10000);
        assert_eq!(lines[0]["state"]["power_gen"], 100);
        assert_eq!(lines[0]["state"]["power_use"], 20);
        assert_eq!(lines[0]["state"]["own_tanks"], 1);
        assert_eq!(lines[0]["state"]["own_bases"], 1);
        assert_eq!(lines[0]["modules_mask"], json!(mask(0, 1)));
        assert_eq!(lines[0]["director"]["active"], false);
        assert_eq!(lines[0]["director"]["chosen_idx"], 5);
        assert_eq!(lines[0]["director"]["propensity"], 1.0);
        assert!(lines[0]["director"].get("input").is_none());
        assert!(lines[0]["director"].get("scores").is_none());
        assert!(lines[0]["predictions"]["belief"].is_object());
        assert!(lines[0]["predictions"]["timing"].is_object());

        assert_eq!(lines[1]["tick"], 1);
        assert!(lines[1].get("meta").is_none());
        assert_eq!(lines[1]["state"]["orders_count"], 1);
        std::fs::remove_file(&path).ok();

        // Truncation sentinel when exceeding byte limit.
        let cap_path = temp_path("cap");
        let _ = std::fs::remove_file(&cap_path);
        let file = File::create_new(&cap_path).unwrap();
        let mut capped = LearnLog::with_max_bytes(file, 40);
        capped.write_step(&json!({"schema": 1, "tick": 0})).unwrap();
        capped
            .write_step(&json!({"schema": 1, "tick": 1, "pad": "01234567890123456789"}))
            .unwrap();
        capped.write_step(&json!({"schema": 1, "tick": 2})).unwrap();
        drop(capped);

        let cap_lines: Vec<Value> = std::fs::read_to_string(&cap_path)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(cap_lines.len(), 2);
        assert_eq!(cap_lines[0]["tick"], 0);
        assert_eq!(cap_lines[1], json!({"schema": 1, "truncated": true}));
        std::fs::remove_file(&cap_path).ok();
    }

    #[test]
    fn learn_log_includes_director_input_and_scores_when_active() {
        use ares_strategy::director::{DirectorInput, Weights, decide_with_exploration};

        let book = Book::default();
        let policy = Policy {
            director_tau: 500,
            director_seed: 42,
            ..Policy::default()
        };
        let raw_v0 = json!({
            "tick": 10, "frame": 3200, "rally": [10, 10],
            "units": [{"id": "u1", "type": "HTNK", "category": "vehicle", "x": 10, "y": 10, "health": 100}],
            "buildings": [{"id": "b1", "type": "NACNST", "category": "building", "x": 10, "y": 12, "health": 100}],
            "enemies": [], "neutralBuildings": [], "production": [], "terrain": [],
            "actions": [], "economy": {"credits": 10000, "powerOutput": 100, "powerDrain": 20}
        });
        let w = World::read(&raw_v0).unwrap();
        let mut intel = Intel::read(&w, &book, policy);
        let di = DirectorInput::default();
        let (alloc, prop) = decide_with_exploration(&di, &Weights::default(), 500, 42);
        intel.directive.development.allocation = alloc;
        intel.directive.development.propensity = prop;
        intel.directive.development.director_input = di;

        let ledger = PredictionLedger::new(true);
        let step = build_step(&w, &book, &intel, policy, &[], mask(0, 1), &ledger, false);
        assert_eq!(step["director"]["active"], true);
        assert!(step["director"]["input"].is_object());
        assert_eq!(
            step["director"]["scores"],
            json!([-50000, -40000, -40000, -40000, -1500, 900, -60000])
        );
    }
}
