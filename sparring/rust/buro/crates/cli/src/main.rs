mod airsea;
mod atlas;
mod ballistics;
mod blackout;
mod breach;
mod calibration;
mod campaign;
mod capacity;
mod chart;
mod colony;
mod combat;
mod construction;
mod disruption;
mod duck;
mod economy;
mod emergency;
mod evasion;
mod exchange;
mod execute;
mod extension;
mod fronts;
mod geography;
mod grand;
mod headcount;
mod infiltration;
mod intercept;
mod investment;
mod kiting;
mod knowledge;
mod launchers;
mod learn;
mod ledger;
mod lurker;
mod macro_budget;
mod memory;
mod navigation;
mod operations;
mod options;
mod outpost;
mod params;
mod playbook;
mod posture;
#[cfg(any(test, feature = "fixture"))]
mod prelude;
mod production;
mod provenance;
mod psychic;
mod raiders;
mod relay;
mod room;
mod rules;
mod salvage;
mod seats;
mod shelters;
mod skills;
mod skirmishes;
mod special;
mod strategic;
mod support;
mod swarm;
mod tactics;
mod takeover;
mod tap;
mod territory;
mod tower;
mod tracking;
mod trek;
mod valuation;
mod watch;
mod world;
mod zones;
use serde_json::Value;
use std::io::{self, Write};
use world::*;
#[derive(Default)]
struct Bot {
    clearance: extension::clearance::Manager,
    operations: operations::Commander,
    strategist: grand::development::Planner,
    fronts: fronts::Commander,
    layout: Option<serde_json::Value>,
    home: Option<Cell>,
    acquired: takeover::Manager,
    relay: relay::Relay,
    blackout: blackout::Blackout,
    salvage: salvage::Salvage,
    construction: construction::Construction,
    emergency: emergency::Emergency,
    support: support::Support,
    airsea: airsea::AirSea,
    navigation: navigation::Navigation,
    posture: posture::Posture,
    director: campaign::Director,
    playbook: playbook::Playbook,
    trade: grand::trade::Memory,
    evasion: evasion::Evasion,
    watch: watch::Watch,
    intercept: intercept::Controller,
    towers: tower::Defense,
    memory: memory::Memory,
    production: production::Production,
    skills: skills::Manager,
    swarm: swarm::Swarm,
    raiders: raiders::Raiders,
    special: special::Special,
    spies: infiltration::CellTeam,
    investment: investment::Investment,
    outpost: outpost::Outpost,
    resources: macro_budget::Ledger,
    territory: territory::Survey,
    zones: zones::Zones,
    lurker: lurker::Lurker,
    colony: colony::Colony,
    room: room::Room,
    mode_only: bool,
    registry: tracking::Registry,
    origins: provenance::Census,
    psychic: psychic::Command,
    descent: provenance::Descent,
    combat: combat::Combat,
    launchers: launchers::Launchers,
    book: rules::Book,
    policy: options::Policy,
    diagnostics: Option<std::fs::File>,
    clock: Option<(u32, u32)>,
    tactics: tactics::Tactics,
    map: geography::Geography,
    chart: chart::Chart,
    seats: seats::Seats,
    metrics: Option<std::fs::File>,
    learn_log: Option<learn::LearnLog>,
}

struct LearnGuard {
    active: bool,
}
impl LearnGuard {
    fn start(active: bool) -> Self {
        if active {
            options::start_module_trace();
            learn::start_ledger();
        }
        Self { active }
    }
    fn finish(mut self) -> (options::ModuleMask, learn::PredictionLedger) {
        self.active = false;
        (options::finish_module_trace(), learn::finish_ledger())
    }
}
impl Drop for LearnGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = options::finish_module_trace();
            let _ = learn::finish_ledger();
        }
    }
}
impl Bot {
    #[cfg(test)]
    fn decide(&mut self, v: &Value) -> io::Result<Vec<String>> {
        let start = std::time::Instant::now();
        self.play(World::read(v)?, start)
    }

    fn play(&mut self, mut w: World, start: std::time::Instant) -> io::Result<Vec<String>> {
        let v = w.view;
        // Wall time is diagnostic only. No budget, action or tie break can
        // consult these marks. Store small deltas before formatting the log.
        let mut timings = self.diagnostics.as_ref().map(|_| Vec::with_capacity(28));
        let mut previous = start;
        let mut mark = |name: &'static str| {
            if let Some(samples) = &mut timings {
                let now = std::time::Instant::now();
                samples.push((name, now.duration_since(previous).as_micros()));
                previous = now;
            }
        };
        if self.clock.is_some_and(|(t, f)| w.tick <= t || w.frame < f) {
            return Ok(vec![]);
        }
        let learn_guard = LearnGuard::start(self.learn_log.is_some());
        self.map.atlas.shells = self.airsea.shells();
        self.map.atlas.finale = self.airsea.finale();
        self.map.atlas.barred = self.airsea.barred(w.frame);
        if let Some(update) = v.get("matchInfo").filter(|v| !v.is_null()) {
            // Without --match-info retain the previous local rules and economy inputs.
            if !self.mode_only {
                self.room
                    .apply(update, w.frame, &mut self.book, &mut self.policy)?;
            }
            self.seats.announce(update);
            self.playbook.announce(update);
            if update.get("mode").is_some() || update["baseRevision"].is_null() {
                self.policy.mode = options::MatchMode::from_info(update);
            }
            if self.policy.knobs.on("map-book") && w.frame < 96 {
                self.map.atlas.camp = self.playbook.camp(w.home);
                self.playbook.brief = self.policy.knobs.on("short-haul");
                self.playbook.halfway = self.policy.knobs.on("half-way");
                self.map.atlas.heart =
                    campaign::field_route(&w, &self.map, self.policy, &self.playbook);
                self.map.atlas.islets = self
                    .playbook
                    .islets(w.home, self.policy.knobs.on("seat-boats"));
                self.map.atlas.wells = self.playbook.wells(w.home);
                self.map.atlas.lodes = self.playbook.lodes();
                for p in self.playbook.wells(w.home) {
                    if self.policy.knobs.on("oil-page")
                        && !self.map.atlas.sites.iter().any(|s| s.1 == p)
                    {
                        let code = crate::knowledge::OIL_DEFAULT.to_owned();
                        self.map.atlas.sites.push((code, p));
                    }
                }
            }
            if self.policy.knobs.on("map-book") && self.policy.knobs.on("tech-page") && w.frame < 96
            {
                for (code, p) in self.playbook.tech(w.home) {
                    if !self.map.atlas.sites.iter().any(|s| s.1 == p) {
                        self.map.atlas.sites.push((code.to_owned(), p));
                    }
                    if !self.map.atlas.tech.contains(&p) {
                        self.map.atlas.tech.push(p);
                    }
                }
            }
        }
        if self.policy.knobs.on("packed-factory") {
            w.unpack(|o| self.book.profile(o).air);
        }
        if self.clock.is_none() {
            let start = w
                .units
                .iter()
                .find(|u| {
                    self.book.yard_for(u.code).is_some() && self.map.atlas.starts.contains(&u.pos)
                })
                .map_or(w.home, |u| u.pos);
            self.map.atlas.bind(start)?;
            self.home = Some(start);
        }
        // The first building in a fresh view can be a captured satellite.
        // Keep the established yard while it survives, including alias churn.
        if let Some(anchor) = self.home
            && let Some(base) = w
                .bases
                .iter()
                .filter(|u| self.book.kind(u.code) == rules::Kind::ConYard)
                .min_by_key(|u| (anchor.d(u.pos), u.pos))
        {
            self.home = Some(base.pos);
            w.home = base.pos;
        } else if let Some(mcv) = w
            .units
            .iter()
            .filter(|u| self.book.yard_for(u.code).is_some())
            .min_by_key(|u| (u.pos.d(self.home.unwrap_or(w.home)), u.pos))
        {
            w.home = mcv.pos;
        }
        if let Some(other) = self.map.atlas.opposite {
            w.rally = Cell((w.home.0 + other.0) / 2, (w.home.1 + other.1) / 2);
        } else if !w.bases.is_empty() && !self.map.walk(w.rally) && w.ore_at(w.rally).is_none() {
            w.rally = w.home;
        }
        self.clock = Some((w.tick, w.frame));
        let mut plan = vec![];
        let mut ledger = execute::ledger::Ledger::default();
        mark("observation");
        self.map.surveyed = self.policy.knobs.on("site-flags");
        self.map.edged = self.policy.knobs.on("map-edge");
        self.map.update(&w);
        mark("map");
        if self.policy.knobs.on("live-survey") {
            self.chart.observe(&w, &self.book, &mut self.map.atlas);
        }
        mark("deposits");
        self.map.atlas.oil_only = self.policy.knobs.on("map-book")
            && self
                .playbook
                .oil_only(!w.ores.is_empty() || !self.map.atlas.fields.is_empty());
        if self.policy.knobs.on("seat-belief") {
            let knobs = self.policy.knobs;
            let mut known = seats::Known::default();
            if knobs.on("seat-list") && knobs.on("map-book") {
                known.starts = self.playbook.starts(w.home);
                known.sea = self.playbook.sea();
                if knobs.on("usual-duel") {
                    known.rival = self.playbook.rival(w.home);
                }
            }
            self.seats.observe(&w, &self.book, &mut self.map, &known);
        }
        self.registry.disable_motion = !self.policy.knobs.on("motion-track");
        self.registry.stable_units = self.policy.knobs.on("stable-units");
        mark("view");
        let tracks = self.registry.advance(&w, &self.book);
        mark("tracking");
        let mut intel = strategic::Intel::read(&w, &self.book, self.policy);
        self.memory
            .observe(&w, &self.map, &self.book, &mut intel, self.policy);
        mark("intel");
        let mut tasks = combat::Activity::default();
        self.posture.mark_fields(w.frame, &mut tasks.radiation);
        let observation = combat::Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &tracks,
            intel: &intel,
            policy: self.policy,
        };
        construction::protect_products(&observation, &mut tasks);
        self.construction.observe(&observation, &mut tasks);
        if self.policy.knobs.on("superweapons") {
            self.support.observe_flight(&observation, &mut tasks);
            if self.policy.knobs.on("descent") {
                self.descent.observe(
                    &observation,
                    self.support.landing(w.frame),
                    self.support.landing_count(w.frame),
                    &mut tasks,
                );
            }
        }
        let links = self
            .policy
            .knobs
            .on("mind")
            .then(|| self.psychic.observe(&observation));
        intel.knowledge.provenance =
            self.origins
                .observe(&observation, self.support.landing(w.frame), |id| {
                    self.fronts.assigned(id)
                });
        if let Some(links) = links {
            intel.knowledge.links = links;
        }
        if self.policy.knobs.on("disruption") && self.policy.knobs.on("opponent") {
            disruption::apply(&w, &self.book, &mut intel, self.policy);
        }
        intel.technology(&w, &self.book, self.policy);
        intel.finish(&w, &self.map, &self.book, self.policy);
        intel.directive = self
            .director
            .decide(&w, &self.map, &self.book, &intel, self.policy);
        intel.directive.position = self.territory.update(
            &combat::Turn {
                w: &w,
                map: &self.map,
                book: &self.book,
                ids: &tracks,
                intel: &intel,
                policy: self.policy,
            },
            &self.investment,
            &self.fronts.network,
        );
        let raw_trade = grand::trade::search(&combat::Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &tracks,
            intel: &intel,
            policy: self.policy,
        });
        intel.directive.trade = self.trade.update(
            &combat::Turn {
                w: &w,
                map: &self.map,
                book: &self.book,
                ids: &tracks,
                intel: &intel,
                policy: self.policy,
            },
            raw_trade,
        );
        if intel.directive.trade.active() {
            intel.directive.objective = intel.directive.trade.goal;
            intel.directive.raids = 0;
        }
        if !self.policy.knobs.on("projectiles") {
            intel.projectiles.clear();
        }
        intel.lurker =
            self.lurker
                .observe(&w, &self.book, &intel, self.policy.knobs.on("known-graves"));
        intel.repelled = self.policy.knobs.on("landing-memory") && self.airsea.repelled();
        intel.shore = self.airsea.shore();
        intel.becalmed = self.airsea.becalmed();
        if self.policy.knobs.on("seal-wave") {
            intel.crowd = self.airsea.crowd(w.frame);
        }
        let turn = combat::Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &tracks,
            intel: &intel,
            policy: self.policy,
        };
        if self.policy.knobs.on("timing") {
            self.combat.calibration.observe(&turn);
        }
        mark("strategy");
        self.navigation.update(&turn);
        self.director.island = self.navigation.report.island;
        if self.policy.knobs.on("map-book") && self.playbook.sea() {
            self.director.island = Some(true);
        }
        self.policy.sealed = self.policy.knobs.on("sea-land") && self.director.island == Some(true);
        mark("navigation");
        self.production.observe(&turn);
        let grid = if self.policy.knobs.on("security") {
            self.blackout.observe(&turn, &mut tasks)
        } else {
            Default::default()
        };
        self.outpost
            .observe(&turn, &self.investment, &mut tasks, &mut plan);
        ledger.note(&plan, "outpost");
        self.investment.observe(&turn, &mut tasks);
        if self.policy.knobs.on("map-budget") {
            tasks.outlook = self
                .resources
                .estimate(&turn, &self.investment, &self.production);
        }
        mark("outlook");
        intel.influence = self.navigation.influence();
        let turn = combat::Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &tracks,
            intel: &intel,
            policy: self.policy,
        };
        // Declare this turn's field demand before the campaign splits its force.
        self.investment.prepare(
            &turn,
            &mut tasks,
            &mut plan,
            &self.production,
            &mut self.navigation,
        );
        ledger.note(&plan, "investment");
        let (operation, development) = self.operations.coordinate(
            &turn,
            &self.investment,
            &tasks,
            &mut self.strategist,
            &self.production,
        );
        self.director
            .commit(w.frame, &mut intel.directive, operation, development);
        if self.policy.knobs.on("amphibious") && intel.directive.operation.cut_off() {
            self.director.island = Some(true);
            intel.directive.opening = campaign::Opening::Island;
        }
        let mut turn = combat::Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &tracks,
            intel: &intel,
            policy: self.policy,
        };
        mark("campaign");
        self.colony
            .plan(&turn, &self.production, &mut tasks, &mut plan);
        ledger.note(&plan, colony::AUTHOR);
        self.investment.plan(
            &turn,
            &mut tasks,
            &mut plan,
            &self.production,
            &mut self.navigation,
        );
        ledger.note(&plan, "investment");
        mark("investment");
        tasks.expansion = self.investment.destination.or(self.investment.next_field);
        tasks.bridgehead = self.investment.bridgehead();
        self.construction.plan(&turn, &mut tasks, &mut plan);
        ledger.note(&plan, "construction");
        mark("construction");
        // Evaluate exposure once, after the opening and home claims are known.
        turn.policy.gains = self
            .spies
            .assess(&turn, &self.production.deliveries, &mut tasks);
        // These planners run later. Only their existing assignments are
        // protected here. New bids still go through the normal arbitration.
        let mut booked = std::collections::BTreeSet::new();
        self.relay.commitments(&turn, &mut booked);
        self.skills.commitments(&mut booked);
        self.emergency.commitments(&mut booked);
        self.tactics.commitments(&mut booked);
        turn.policy.raid = self
            .raiders
            .assess(&turn, &tasks, &self.investment, &booked);
        self.raiders
            .plan(&turn, &self.fronts.network, &mut tasks, &mut plan);
        ledger.note(&plan, "raiders");
        turn.policy.breach = self.swarm.plan(&turn, &mut tasks, &mut plan);
        ledger.note(&plan, "swarm");
        self.acquired.plan(&turn, &mut tasks, &mut plan);
        ledger.note(&plan, "takeover");
        if self.policy.knobs.on("specials") && self.policy.knobs.on("emergency") {
            self.emergency.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "emergency");
        }
        if self.policy.knobs.on("security") {
            self.watch.protect_posts(&turn, &mut tasks);
        }
        mark("raids");
        // Give the local claim the first pick only before a relay starts.
        // The normal oil checks still protect a nearby yard capture.
        let home_first = self.policy.entry == options::Entry::Adaptive
            && self.relay.unstarted()
            && tactics::home_oil_opening(&turn, &tasks).is_some();
        if home_first {
            let lift = self.airsea.oil_lift(&turn, &tasks, &plan);
            self.tactics.plan_income(&turn, &mut tasks, &mut plan, lift);
            ledger.note(&plan, "tactics");
        }
        self.relay.guide(&turn, &self.fronts.network);
        let relay = self.relay.plan(
            &turn,
            &mut tasks,
            &self.production,
            &mut self.navigation,
            &mut plan,
        );
        ledger.note(&plan, "relay");
        self.intercept.plan(&turn, &mut tasks, &mut plan);
        ledger.note(&plan, "intercept");
        mark("relay");
        tasks.extension = extension::assess(&turn, &self.investment, &self.production);
        self.investment.prefer_chain(&turn, &mut tasks);
        tasks.zones = self.zones.plan(&turn, &mut tasks.events);
        tasks.colony = self.colony.advise(&turn, |p| tasks.zones.risk(p));
        mark("sites");
        self.clearance.plan(
            &turn,
            &self.investment,
            &self.production,
            &mut tasks,
            &mut plan,
        );
        ledger.note(&plan, "clearance");
        tasks.raid_rest |= self.spies.resting(&turn);
        if !home_first {
            let lift = self.airsea.oil_lift(&turn, &tasks, &plan);
            self.tactics.plan_income(&turn, &mut tasks, &mut plan, lift);
            ledger.note(&plan, "tactics");
        }
        mark("income");
        tasks.assess_drones(&turn, |u, e| self.tactics.drone_free_for(&turn, u, e));
        if self.policy.knobs.on("specials") {
            self.skills.observe_crew(&turn, &mut tasks);
        }
        let capacity = economy::plan(
            &turn,
            &self.investment,
            &self.production,
            grid,
            &relay,
            &mut tasks,
            &mut plan,
        );
        ledger.note(&plan, "economy");
        mark("economy");
        let mut crew = crate::outpost::fortify::Crew::default();
        if self.policy.knobs.on("specials") {
            self.skills.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "skills");
            self.airsea.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "airsea");
            crew = crate::outpost::fortify::Crew::select(&turn, &tasks);
            self.special.plan(&turn, &mut tasks, &mut plan, &crew);
            ledger.note(&plan, "special");
        }
        mark("skills");
        if self.policy.knobs.on("towers") {
            self.towers.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "towers");
        }
        if self.policy.knobs.on("security") {
            self.watch.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "watch");
        }
        if self.policy.knobs.on("crates") {
            self.salvage.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "salvage");
        }
        if self.policy.knobs.on("specials") && self.policy.knobs.on("infiltration") {
            self.spies.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "spies");
        }
        self.tactics
            .plan_with_roads(&turn, &mut tasks, &mut plan, &self.fronts.network);
        ledger.note(&plan, "tactics");
        mark("tactics");
        if self.policy.knobs.on("superweapons") {
            self.support.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "support");
        }
        if self.policy.knobs.on("projectiles") {
            self.evasion.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "evasion");
        }
        if self.policy.knobs.on("mind") {
            self.psychic.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "psychic");
        }
        if self.policy.knobs.on("fronts") {
            self.fronts.hound(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "hound");
            self.fronts.dig_in(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "trench");
            // A field is a stance commitment. Reserve the actor before
            // ordinary posture, routing and local fire can bid for it.
            self.fronts.eruption(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "fronts");
        }
        if self.policy.knobs.on("micro") {
            self.posture.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "posture");
        }
        crew.station(&turn, &mut tasks);
        // Preserve current guards, local orders and the crew of each post.
        if self.policy.knobs.on("specials") && self.policy.knobs.on("emergency") {
            self.skills.restore_power(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "skills");
        }
        if self.policy.knobs.on("spawn-control") {
            self.launchers.plan(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "launchers");
        }
        mark("support");
        let coordinated = self.policy.knobs.on("fronts");
        if coordinated {
            self.fronts.share(&self.tactics.desk);
            self.fronts.plan(&turn, &mut tasks);
            self.investment.launch_race(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "investment");
            self.investment.steer_haul(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, investment::HAUL_AUTHOR);
        }
        mark("fronts");
        let mut r = self.combat.plan(&turn, &mut tasks, &mut plan);
        ledger.note(&plan, "combat");
        mark("combat");
        if coordinated {
            self.fronts
                .follow(&turn, &tasks, &self.navigation, &mut plan);
            ledger.note(&plan, "fronts");
            self.fronts.charge(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "fronts");
            self.fronts.storm(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "fronts");
            self.fronts.firing(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "fronts");
            self.fronts.trample(&turn, &mut tasks, &mut plan);
            ledger.note(&plan, "fronts");
            self.fronts
                .march(&turn, &tasks, &mut self.navigation, &mut plan);
            ledger.note(&plan, "fronts");
        } else {
            self.tactics.march(&turn, &tasks, &mut plan);
            ledger.note(&plan, "tactics");
        }
        construction::preserve_unload(&turn, &mut plan);
        ledger.note(&plan, "construction");
        mark("march");
        let candidates = execute::paths::Candidates::default();
        watch::screen(&turn, &mut tasks, &mut plan);
        // Diagnostic intervention on the last step only. A legacy tactics
        // fallback can still propose entry when the raid planner is disabled.
        if !turn.policy.knobs.on("spy-entry") {
            execute::withhold_entry(&mut plan);
        }
        ledger.note(&plan, "screen");
        self.watch.routed(&turn, &plan);
        self.intercept.routed(&turn, &plan);
        mark("routes");
        // Removing an incomplete pair can admit a different sale or site.
        // Only the final pass owns costs and reports conflicts.
        let mut delivery = extension::Delivery::default();
        let mut orders = r.resolve_by(&w, plan, |trial| {
            delivery = extension::Delivery::begin(&tasks.deploying.departures);
            execute::resolve_if(&w, trial, |i| delivery.admit(&turn, i))
        });
        tasks.events.extend(delivery.conflicts);
        let verdict = ledger.settle(&w, &orders);
        tasks.authors = ledger.authors(&turn, &verdict);
        let paths = candidates.apply(&turn, &mut orders);
        let dispatched = execute::dispatched(&turn, &orders);
        self.swarm.submitted(w.frame, &tasks, &dispatched);
        self.investment
            .traffic_receipts(&turn, &tasks, &dispatched, &paths);
        mark("resolve");
        self.intercept.submitted(&turn, &orders);
        if coordinated {
            self.fronts.submitted(&turn, &tasks, &dispatched);
            self.fronts
                .remember(&turn, &tasks, &dispatched, &paths, &self.navigation);
            self.operations.submitted(&turn, &tasks, &dispatched);
        }
        self.blackout.submitted(&turn, &orders);
        self.raiders
            .submitted(&turn, &orders, &dispatched, &mut tasks);
        self.relay
            .submitted(&turn, &orders, &dispatched, &mut tasks);
        self.acquired.submitted(&turn, &orders, &mut tasks);
        if self.policy.knobs.on("mind") {
            self.psychic.submitted(&turn, &orders);
        }
        if self.policy.knobs.on("timing") {
            self.combat.calibration.submitted(&turn, &orders);
        }
        self.support.submitted(&turn, &orders);
        self.emergency.submitted(&turn, &orders);
        self.airsea.submitted(&turn, &orders, &dispatched);
        self.posture.submitted(&turn, &dispatched);
        self.evasion.submitted(&turn, &orders);
        self.watch.submitted(&w, &orders);
        self.towers.submitted(&orders, &mut tasks);
        self.launchers.submitted(&orders, &mut tasks);
        self.clearance.submitted(&turn, &orders, &mut tasks);
        self.production.submitted(&turn, &orders);
        self.colony
            .submitted(&turn, &self.production, &self.investment, &mut tasks);
        let project = self.strategist.submitted(&turn, &self.production);
        self.production.assigned(&dispatched);
        self.combat
            .record_orders(&turn, &orders, &dispatched, &mut r);
        self.outpost
            .submitted(&turn, &self.investment, &orders, &mut tasks);
        self.investment
            .submitted(&turn, &tasks, &orders, &dispatched);
        self.construction.submitted(&turn, &dispatched, &orders);
        self.salvage.submitted(&turn, &orders);
        self.tactics.submitted(&turn, &orders, &dispatched);
        self.spies.submitted(&turn, &orders, &dispatched);
        self.skills.submitted(&turn, &orders, &dispatched);
        self.special.submitted(&turn, &orders);
        mark("receipts");
        if let Some(file) = &mut self.diagnostics {
            let forecast = self.production.forecast(&turn, 384);
            let n = &self.navigation.report;
            let mut data = serde_json::json!({"frame":w.frame,"response":economy::response(&turn).label(),"micros":start.elapsed().as_micros(),
             "production":self.production.counts(),"forecast":{"committed":forecast.committed,"due":forecast.due,"income":forecast.income,
             "free":forecast.free,"shortfall":forecast.shortfall,"stalled":forecast.stalled},
             "visibleProjectiles":intel.projectiles.len(),"stableTrajectories":tasks.paths.len(),"publicTimers":intel.timers,
             "selected":r.selected,"fallback":r.fallback,"scene":r.scene,"scenes":r.scenes,"free":r.free,"nodes":r.nodes,"responses":r.responses,"expanded":r.expanded,
             "changed":r.changed,"gain":r.gain,"improved":usize::from(r.gain>0),"reason":r.reason,
             "submitted":r.actions.len(),"combat":r.actions,"skills":tasks.events,
             "opportunities":tasks.opportunities,"interrupted":tasks.interrupted,"verified":tasks.verified});
            if self.policy.record_economy {
                data["forecast"]["arrivals"] = serde_json::json!(self.production.arrivals());
                data["deployment"] =
                    fronts::Commander::deployment(&turn, &tasks, &dispatched, &verdict);
                data["proposals"] = serde_json::json!(ledger.census(&verdict));
                if let Some(report) = posture::field_audit(&turn, &tasks, &dispatched) {
                    data["fieldAudit"] = report;
                }
                data["continuity"] =
                    self.fronts
                        .journey_report(&turn, orders.len(), &dispatched, &paths);
            }
            if let Some(detail) = r.forecast.diagnostic() {
                data["planning"] = detail;
            }
            let periodic = w.frame.is_multiple_of(128);
            if periodic || intel.directive.change {
                data["position"] = intel.directive.position.diagnostic();
            }
            if (periodic
                || self.policy.record_economy
                || intel.directive.operation.allocation.now.assault)
                && let Some(detail) = intel.directive.operation.diagnostic()
            {
                data["operation"] = detail;
            }
            if let Some(work) = self.clearance.report.take() {
                data["clearance"] = work;
            }
            let development = &intel.directive.development;
            if (periodic
                || development.pomcp.trigger.is_some()
                || development.changed
                || development.order.is_some()
                || development.admission
                || development.completed
                || development.failed)
                && let Some(detail) = development.diagnostic(project)
            {
                data["strategicSearch"] = detail;
                if (w.frame.is_multiple_of(256) || development.changed)
                    && self.policy.knobs.on("strategy-simulation")
                    && let Some(comparison) = development.comparison()
                {
                    data["strategySimulation"] = comparison;
                }
            }
            if intel.directive.trade.trials > 0 {
                data["baseTrade"] = intel.directive.trade.diagnostic();
            }
            if periodic || intel.directive.trade.active() || self.trade.flips > 0 {
                data["tradeMemory"] = self.trade.diagnostic();
            }
            if let Some(layout) = tasks.layout.take() {
                self.layout = Some(layout);
            }
            if let Some(layout) = &self.layout {
                data["layout"] = layout.clone();
            }
            if let Some(table) = tasks.procurement.take() {
                data["procurement"] = table;
            }
            if let Some(travel) = tasks.travel.take() {
                data["travel"] = travel;
            }
            if !r.breach.is_empty() {
                data["breach"] = serde_json::Value::Array(r.breach);
            }
            if !self.towers.log.is_empty() {
                data["towers"] = serde_json::Value::Array(std::mem::take(&mut self.towers.log));
            }
            if !r.volleys.is_empty() {
                data["volley"] = serde_json::Value::Array(r.volleys);
            }
            if coordinated
                && (periodic || self.fronts.stats.replanned || self.policy.record_economy)
            {
                data["fronts"] = self.fronts.diagnostic(self.policy.record_economy);
                if self.policy.knobs.on("squads") && self.policy.record_economy {
                    data["squads"] = self.fronts.groups();
                }
            }
            if r.kite_orders > 0 {
                data["kiteOrders"] = r.kite_orders.into();
                data["kites"] = serde_json::Value::Array(r.kites);
            }
            if w.frame == 0 {
                data["focus"] = format!("{:?}", self.policy.focus).into();
                data["terrain"] = serde_json::json!({"island":n.island,"bridges":n.bridges,"chokes":n.chokes,"high":n.high});
                data["roster"] = serde_json::json!(
                    list(v, "players")
                        .iter()
                        .map(|p| (text(p, "country"), p["own"] == true))
                        .collect::<Vec<_>>()
                );
                data["publicTypes"] = self.book.live.len().into();
                data["room"] = serde_json::json!({"super":self.policy.superweapons,"redeploy":self.policy.redeploy,"short":self.policy.short_game,"crates":self.policy.crates});
                data["rules"] = self.book.digest.clone().into();
                data["settings"] = format!(
                    "{:?} {:?} {:?}",
                    self.policy.style, self.policy.budget, self.policy.knobs
                )
                .into();
                data["params"] = serde_json::json!({
                    "registry": params::Params::registry_digest(),
                    "digest": self.policy.knobs.params.digest(),
                    "explicit": self.policy.knobs.params.explicit().collect::<std::collections::BTreeMap<_,_>>(),
                });
            }
            if self.policy.record_economy {
                if let Some(report) = tasks.screen.report() {
                    data["interception"] = report;
                }
                data["technology"] = serde_json::json!(
                    intel
                        .targets
                        .iter()
                        .filter(|e| e.technology > 0)
                        .take(64)
                        .map(|e| (
                            e.object.code,
                            e.center().0,
                            e.center().1,
                            e.technology,
                            e.value
                        ))
                        .collect::<Vec<_>>()
                );
                data["acquired"] = serde_json::json!(self.acquired.records);
                data["sources"] = intel.knowledge.provenance.diagnostic();
                if let Some(info) = self.spies.diagnostic() {
                    data["espionage"] = info;
                }
                data["mind"] = intel.knowledge.links.diagnostic();
                data["dropStatus"] = tasks.drops.diagnostic();
                data["association"] = serde_json::json!([
                    intel.knowledge.linked,
                    intel.knowledge.ambiguous,
                    intel.knowledge.regained,
                    intel.knowledge.contacts.len(),
                    intel.knowledge.hazards.len()
                ]);
                data["entry"] = format!("{:?}", self.policy.entry).into();
                data["ledger"] = ledger::snapshot(&turn, &orders);
                if let Some(rescue) = self.investment.restoration() {
                    data["recovery"] = rescue.clone();
                }
                if !data["reserveFields"].is_object() {
                    data["reserveFields"] = self.investment.diagnostic();
                }
                data["matching"] = serde_json::json!(self.registry.matching);
                data["capacity"] = capacity.diagnostic();
                if let Some(mut search) = capacity.schedule {
                    for entry in search["picks"].as_array_mut().into_iter().flatten() {
                        entry["submitted"] = orders.iter().any(|s| entry["id"] == *s).into();
                    }
                    data["productionSearch"] = search;
                }
                data["extension"] = tasks.extension.diagnostic();
                data["zones"] = tasks.zones.diagnostic();
                data["colony"] = tasks.colony.diagnostic();
            }
            data["calibration"] = self.combat.calibration.diagnostics();
            if w.frame % 256 < 16 {
                data["inference"] = intel.knowledge.diagnostic();
                data["impact"] = serde_json::json!(
                    intel
                        .targets
                        .iter()
                        .filter(|t| t.disruption.confidence > 0)
                        .map(|t| (
                            t.object.code,
                            t.center().0,
                            t.center().1,
                            t.disruption.scenario,
                            t.disruption.confidence,
                            t.disruption.adjustment,
                            t.disruption.eta,
                            t.disruption.sources,
                            t.disruption.denial,
                            t.disruption.switch
                        ))
                        .collect::<Vec<_>>()
                );
                data["own"] = serde_json::json!(
                    w.units
                        .iter()
                        .chain(&w.bases)
                        .map(|o| (
                            o.code,
                            o.pos.0,
                            o.pos.1,
                            o.hp,
                            num(o.raw, "cargo"),
                            num(o.raw, "veterancy")
                        ))
                        .collect::<Vec<_>>()
                );
                data["visible"] = serde_json::json!(
                    intel
                        .targets
                        .iter()
                        .map(|t| (
                            t.object.code,
                            t.center().0,
                            t.center().1,
                            t.object.hp,
                            t.enemy,
                            t.value,
                            t.chain,
                            t.would_cut_power
                        ))
                        .collect::<Vec<_>>()
                );
                data["power"] = w.surplus.into();
                data["expansion"] = self.investment.extension_gain.into();
                if !self.policy.record_economy {
                    data["reserveFields"] = self.investment.diagnostic();
                }
                data["mapBudget"] = tasks.outlook.diagnostic();
                data["miners"] = self.investment.desired.into();
            }
            if intel.directive.change || w.frame % 256 < 16 {
                data["strategy"] = intel.directive.diagnostic();
            }
            if n.calls > 0 {
                data["navigation"] = serde_json::json!({"calls":n.calls,"expanded":n.expanded,"found":n.found,"partial":n.partial,"blocked":n.blocked,"unknown":n.unknown,"exhausted":n.exhausted});
            }
            data["requests"] = serde_json::json!(
                orders
                    .iter()
                    .filter(|s| s.starts_with("r:"))
                    .collect::<Vec<_>>()
            );
            mark("diagnostics");
            data["phaseUs"] = serde_json::json!(timings);
            write_diagnostic(file, &data)?;
        }
        if let Some(file) = &mut self.metrics {
            let keys = |objs: &[Object]| objs.iter().map(|o| o.code).collect::<Vec<_>>().join(" ");
            let selected = list(v, "actions")
                .iter()
                .filter(|a| orders.iter().any(|s| a["id"] == *s))
                .map(|a| format!("{}-{}", text(a, "kind"), text(a, "type")))
                .collect::<Vec<_>>();
            writeln!(
                file,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                w.frame,
                w.cash.unwrap_or(-1),
                keys(&w.bases),
                keys(&w.units),
                selected.join(" "),
                orders.len(),
                list(v, "enemies").len(),
                w.ores.len(),
                list(v, "production")
                    .iter()
                    .map(|q| format!("{}-{}", text(q, "type"), q["progress"]))
                    .collect::<Vec<_>>()
                    .join(" "),
                self.tactics.captures
            )?;
        }
        if let Some(log) = &mut self.learn_log {
            let (modules_mask, ledger) = learn_guard.finish();
            log.record_step(
                &w,
                &self.book,
                &intel,
                self.policy,
                &orders,
                modules_mask,
                &ledger,
            )?;
        }
        Ok(orders)
    }
}
fn write_diagnostic(file: &mut impl Write, data: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(data)?;
    line.push(b'\n');
    file.write_all(&line)
}

#[test]
fn diagnostic_preserves_json_lines() {
    let data = serde_json::json!({"frame": 2048, "events": ["换行\n引号\"", null, 7]});
    let mut output = Vec::new();
    write_diagnostic(&mut output, &data).unwrap();
    write_diagnostic(&mut output, &Value::Null).unwrap();
    assert_eq!(output, format!("{data}\nnull\n").as_bytes());
}

fn main() -> io::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if matches!(args.as_slice(),[flag] if flag=="--wait") {
        return buro_protocol::run_waiting(io::stdin().lock(), io::stdout().lock());
    }
    let o = options::Options::parse(args)?;
    if o.describe {
        writeln!(io::stdout().lock(), "{}", options::describe())?;
        return Ok(());
    }
    let (atlas, book) = o.load()?;
    if let Some(path) = o.exchange_audit {
        return exchange::export(&book, &path);
    }
    if let Some(code) = o.inspect {
        let (code, rider) = code
            .split_once('/')
            .map_or((code.as_str(), None), |(k, r)| (k, Some(r)));
        if !book.known(code) || rider.is_some_and(|k| !book.known(k)) {
            return Err(bad("inspect requires a known type from --rules"));
        }
        let s = book.get(code, "", 0, rider);
        let slot = |p: rules::Slot| serde_json::json!({"damage":p.base,"burst":p.burst,"range256":p.range,"rof":p.reload,"effect":format!("{:?}",p.effect),"fireWhileMoving":p.while_moving,"movingLocked":s.mobile(p,true),"movingAuto":s.mobile(p,false),"aa":p.air,"ag":p.ground});
        let data = serde_json::json!({"type":code,"passenger":rider,"source":book.source,"model":book.digest,
            "hp":s.full,"cost":s.cost_known.then_some(s.price),"speed256":s.speed,"power":s.power,"foundation":s.footprint,
            "mobileFire":s.mobile_fire,"opportunityFire":s.opportunity,"passive":s.passive,"primary":slot(s.primary),"secondary":slot(s.secondary),
            "deathDamage":s.death.base,"explodes":s.explodes,"buildSpeed1000":book.build_speed,"veteranRatio1000":book.veteran_ratio});
        writeln!(io::stdout().lock(), "{data}")?;
        return Ok(());
    }
    let mut bot = Bot {
        book,
        policy: o.policy,
        mode_only: !o.match_info,
        metrics: o.metrics.map(std::fs::File::create_new).transpose()?,
        diagnostics: o.diagnostics.map(std::fs::File::create_new).transpose()?,
        learn_log: o.learn_log.map(learn::LearnLog::create_new).transpose()?,
        ..Default::default()
    };
    bot.map.atlas = atlas;
    if let Some(path) = o.terrain {
        bot.map.load_terrain(&path)?;
    }
    #[cfg(feature = "fixture")]
    let setup = o.prelude;
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Some(prefix) = &o.tap {
        let (tap, output) = tap::open(prefix, stdin.lock(), stdout.lock())?;
        return run(
            bot,
            io::BufReader::new(tap),
            output,
            #[cfg(feature = "fixture")]
            setup,
        );
    }
    run(
        bot,
        stdin.lock(),
        stdout.lock(),
        #[cfg(feature = "fixture")]
        setup,
    )
}

fn run(
    mut bot: Bot,
    input: impl io::BufRead,
    output: impl io::Write,
    #[cfg(feature = "fixture")] mut setup: Option<prelude::Prelude>,
) -> io::Result<()> {
    let wishes = buro_protocol::Wishes {
        match_info: true,
        sites: bot.policy.knobs.on("full-sites"),
    };
    buro_protocol::run_observed(input, output, wishes, |v, terrain| {
        let start = std::time::Instant::now();
        let w = World::from_observation(v, terrain)?;
        #[cfg(feature = "fixture")]
        if let Some(p) = &mut setup {
            if let Some(orders) = p.step(&w)? {
                return Ok(orders);
            }
            setup = None;
        }
        bot.play(w, start)
    })
}

#[cfg(test)]
mod tests;
