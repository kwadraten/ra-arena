//! Stdio seat runner. One process per match, no engine memory or other-seat state.
use crate::{
    brain::*,
    bridge::{Order, Receipt},
    nav::Pos,
    wire::ra2yr::{GameState, Object},
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
};
mod bases;
pub(crate) mod catalog;
mod output;
mod recon;
mod services;
mod static_map;
mod terrain;
mod view;
use catalog::{Catalog, OWN};

// A step can carry thousands of visible cells. Decode those in one pass,
// skipping unused properties instead of building a JSON tree for every cell.
// Keep the rest of the view extensible for different referee versions.
#[derive(serde::Deserialize)]
struct Packet {
    #[serde(default)]
    terrain: Vec<VisibleTile>,
    #[serde(flatten)]
    data: Value,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct VisibleTile {
    x: i32,
    y: i32,
    #[serde(default)]
    kind: i32,
    gems: Option<bool>,
    height: Option<i32>,
    bridge_deck: Option<i32>,
    obstructed: Option<bool>,
    passable: Option<u32>,
    ore: Option<i32>,
    site_flags: Option<u32>,
}

#[cfg(test)]
fn packet(view: Value) -> Packet {
    serde_json::from_value(view).unwrap()
}

fn array<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
fn int(v: &Value) -> i32 {
    v.as_i64()
        .and_then(|x| i32::try_from(x).ok())
        .unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

mod dispatch;
mod feedback;
mod intel;
use crate::{
    brain::expansion::Engine,
    wire::commands::{ManeuverQuery, OreMapQuery},
};
use feedback::Pending;
use static_map::PublicMap;
use std::{fs::File, time::Instant};
use terrain::Terrain;

struct Options {
    game: PathBuf,
    atlas: Option<(PathBuf, String)>,
    tiles: Option<PathBuf>,
    session: u64,
    trace: Option<File>,
    roster: Option<File>,
    books: &'static str,
    identity: bool,
}
impl Options {
    fn parse() -> Result<Self> {
        let mut args = std::env::args().skip(1);
        let mut out = Self {
            game: std::env::current_exe()?
                .parent()
                .context("exe dir")?
                .join("YURI"),
            atlas: None,
            tiles: None,
            session: 1,
            books: "normal",
            identity: false,
            trace: None,
            roster: None,
        };
        while let Some(k) = args.next() {
            let mut get = || args.next().with_context(|| format!("missing {k} argument"));
            match k.as_str() {
                "--game-dir" => out.game = get()?.into(),
                "--atlas" => out.atlas = Some((get()?.into(), get()?)),
                "--terrain" => out.tiles = Some(get()?.into()),
                "--seed" => out.session = get()?.parse::<u64>()?.max(1),
                "--identity" => out.identity = true,
                "--books" => {
                    out.books = match get()?.as_str() {
                        "normal" => "normal",
                        "hard" => "hard",
                        "hard-legal" => "hard-legal",
                        _ => anyhow::bail!("expected --books normal, hard or hard-legal"),
                    }
                }
                "--trace" => out.trace = Some(File::create_new(get()?)?),
                "--roster" => out.roster = Some(File::create_new(get()?)?),
                _ => anyhow::bail!("unknown argument {k}"),
            }
        }
        ensure!(
            out.atlas.is_some() == out.tiles.is_some(),
            "--atlas file key and --terrain file must be used together"
        );
        out.game = out.game.canonicalize()?;
        Ok(out)
    }
}
struct Player {
    game: PathBuf,
    session: u64,
    trace: Option<File>,
    roster: Option<File>,
    catalog: Catalog,
    atlas: Option<PublicMap>,
    terrain: Terrain,
    world: World,
    tasks: TaskReaders,
    track: view::Track,
    recon: recon::Recon,
    brain: [Brain; 1],
    survey: MineralSurvey,
    pending: Vec<Pending>,
    movement: feedback::Movement,
    dispatch: dispatch::Dispatch,
    services: services::Services,
    last: Option<(i32, u32)>,
    credits: i32,
    tech: i32,
}
impl Player {
    fn start(mut o: Options, opening: Option<&Packet>) -> Result<Self> {
        let game = o.game;
        let mut catalog = Catalog::read(&game)?;
        let mut terrain = Terrain::default();
        let atlas = match (o.atlas, o.tiles) {
            (Some((p, k)), Some(t)) => Some(PublicMap::load(
                &p,
                &k,
                &t,
                &game,
                &mut terrain,
                &mut catalog,
            )?),
            _ => None,
        };
        if let Some(d) = opening {
            terrain.update(d, &catalog, &GameState::default())?;
        }
        let mut init = GameState {
            object_types: catalog.types.clone(),
            prerequisite_groups: Some(catalog.groups.clone()),
            ..Default::default()
        };
        init.economy_session_id = o.session;
        let (map, surface) = terrain.publish_map(0);
        let mut world = World::new(&game, &init, &map)?;
        world.init_terrain(&surface);
        let params = world.arena_books(&game, o.books, OWN)?;
        world.arena_specs(&catalog)?;
        let tasks = TaskReaders::new(&world, std::iter::once(OWN));
        if let Some(out) = &mut o.trace {
            writeln!(
                out,
                "{}",
                json!({"map":atlas.as_ref().map(|m|m.name.as_str()),"source":atlas.as_ref().map(|m|&m.source),
          "cells":terrain.cells(),"ore":terrain.minerals.len(),"starts":atlas.as_ref().map(|m|m.starts.len()),
          "tech":atlas.as_ref().map(|m|m.tech.len()),"types":catalog.types.len(),"books":params,"tier":o.books,"seed":o.session})
            )?;
        }
        let mut track = view::Track::default();
        if let Some(a) = &atlas {
            track.remember_sites(&a.tech, &catalog);
        }
        let mut brain = Brain::for_match(1, OWN, o.session);
        if o.books == "hard-legal" {
            brain.arena_order = Some(Vec::new());
        }
        Ok(Self {
            game,
            session: o.session,
            trace: o.trace,
            roster: o.roster,
            catalog,
            atlas,
            terrain,
            world,
            tasks,
            track,
            recon: Default::default(),
            brain: [brain],
            survey: MineralSurvey::default(),
            pending: vec![],
            movement: Default::default(),
            dispatch: Default::default(),
            services: services::Services::default(),
            last: None,
            credits: 10000,
            tech: 10,
        })
    }
    fn decide(&mut self, packet: &Packet) -> Result<Vec<String>> {
        let begin = Instant::now();
        let d = &packet.data;
        let tick = d["tick"]
            .as_i64()
            .and_then(|i| i32::try_from(i).ok())
            .context("invalid tick")?;
        let frame = d["frame"]
            .as_u64()
            .and_then(|i| u32::try_from(i).ok())
            .context("invalid frame")?;
        ensure!(
            tick >= 0
                && frame <= i32::MAX as u32
                && self.last.is_none_or(|(old, f)| old < tick && f <= frame),
            "stale observation"
        );
        let first = self.last.is_none();
        self.last = Some((tick, frame));
        if let Some(file) = &mut self.roster {
            // Optional own-seat evidence for protocol tests. Never read it
            // back into decisions. Excludes terrain, raw commands and costs.
            fn roster(row: &Value) -> serde_json::Map<String, Value> {
                [
                    "id",
                    "type",
                    "category",
                    "x",
                    "y",
                    "occupants",
                    "passengers",
                ]
                .into_iter()
                .filter_map(|k| row.get(k).map(|v| (k.to_string(), v.clone())))
                .collect()
            }
            let project = |key: &str| array(d, key).iter().map(roster).collect::<Vec<_>>();
            writeln!(
                file,
                "{}",
                json!({"frame":frame,"tick":tick,"units":project("units"),
                "buildings":project("buildings"),"enemies":project("enemies"),
                "neutralBuildings":project("neutralBuildings"),"production":array(d,"production"),
                "identityEvents":d.get("identityEvents"),"productionJobs":d.get("productionJobs"),
                "orderResults":array(d,"orderResults"),"matchInfo":{"map":{"name":d["matchInfo"]["map"]["name"]}}})
            )?;
        }
        let mi = &d["matchInfo"];
        if first {
            if let Some(a) = &self.atlas {
                a.check(&mi["map"])?
            }
            if let Some(v) = mi["initialOptions"]["startingCredits"].as_i64() {
                self.credits = v.clamp(0, 1_000_000) as i32
            }
        }
        if !mi.is_null() {
            self.catalog.update(d);
            if let Some(v) = mi["currentOptions"]["techLevel"].as_i64() {
                self.tech = v.clamp(0, 100) as i32;
            }
            for (key, setting) in [
                ("superWeapons", "Superweapons"),
                ("mcvRedeploy", "MCVRedeploy"),
                ("shortGame", "ShortGame"),
            ] {
                if let Some(v) = mi["currentOptions"][key].as_bool() {
                    self.world
                        .cfg
                        .spawn
                        .entry("Settings".into())
                        .or_default()
                        .insert(setting.into(), (if v { "yes" } else { "no" }).into());
                }
            }
            self.world.arena_specs(&self.catalog)?;
        }
        let c = &self.catalog;
        for ty in self.pending.iter().filter_map(|p| p.cancelled(d)) {
            self.track.cancelled(ty);
        }
        let (mut gs, seen) =
            self.track
                .frame(d, &packet.terrain, c, self.session, self.credits, self.tech)?;
        let w = &mut self.world;
        let t = &mut self.terrain;
        let brains = &mut self.brain;
        let mut counts = BTreeMap::new();
        // All submitted orders have a Pending entry. Its frame deadline also
        // releases missing task receipts via acknowledge(). The upstream
        // live client's independent wall timer can fire between two replies
        // in lockstep, causing duplicate production on a busy referee.
        self.pending.retain_mut(|p| {
            let Some(r) = p.finish(d, &gs, c, &mut counts) else {
                return true;
            };
            self.movement.receipt(p, r.status == 1);
            if r.order.op == 9 {
                self.dispatch.utility.receipt(&r);
                self.services.receipt(&r);
            }
            if !p.service {
                self.dispatch.acknowledge(r, &gs, &mut brains[0], w);
            }
            false
        });
        t.update(packet, c, &gs)?;
        t.domains(c, &mut gs);
        if first || t.due(frame) {
            let (map, surface) = t.publish_map(frame);
            self.services.graph.update(&map);
            w.arena_map(&self.game, &map, &surface)?;
        }
        self.survey.apply(
            w,
            frame,
            Ok(OreMapQuery {
                version: 1,
                frame,
                map_data: Some(t.ore()),
            }),
        )?;
        w.refresh_fields(&gs);
        w.contacts(&gs);
        let intel = intel::snapshot(d, &seen, c, &gs);
        let ore = t
            .minerals
            .iter()
            .map(|(&(x, y), &(_, g))| (x, y, g))
            .collect::<Vec<_>>();
        let mut snap = Snap::new(&intel, w, &gs, &ore, [0; 4], 3, vec![]);
        for o in &gs.objects {
            if o.on_map && o.pointer_house == OWN {
                if let Some(ammo) = seen
                    .raw
                    .get(&o.pointer_self)
                    .and_then(|r| r["ammo"].as_i64())
                    .filter(|&n| (0..=1024).contains(&n))
                {
                    snap.ammo
                        .push((o.pointer_self, o.unique_id, o.pointer_house, ammo as i32));
                }
            }
        }
        if let Some(a) = &self.atlas {
            a.resolve_starts(&mut self.track.starts, &gs, c);
        }
        snap.duel =
            self.track
                .base
                .observe(w, &gs, &self.track.starts, self.atlas.is_some(), |p| {
                    t.visible(p)
                });
        snap.arena_groups(&self.track.starts, |a, b| t.grouped(a, b))?;
        self.tasks.publish(&mut snap, &*brains);
        let mut io = output::Io::new(d, c, t, &snap.index, &seen, self.trace.is_some());
        io.world = Some(w);
        self.movement.observe(&snap.index, frame);
        io.movement = Some(&self.movement);
        if let Some(a) = &self.atlas {
            snap.scout = self.recon.step(&snap, &brains[0], &self.track, a, &io);
        }
        let mut errors = Vec::new();
        macro_rules! stage {
            ($k:literal,$call:expr) => {
                if let Err(e) = $call {
                    errors.push(format!("{}: {e:#}", $k));
                }
            };
        }
        stage!(
            "continuations",
            self.dispatch.resume(&mut brains[0], w, &snap, &mut io)
        );
        let early = io.orders.len();
        stage!("prepare", brains[0].prepare_expansion(&snap, &mut io));
        let clean = snap.combat_objects();
        let reduced = clean.as_ref().map(|s| snap.combat_snapshot(s));
        let combat = reduced.as_ref().unwrap_or(&snap);
        let mut plans = [(brains[0].plan(&snap, combat, &[OWN]), 0u64)];
        Brain::plan_teams(brains, combat, &mut plans);
        stage!(
            "early",
            Brain::finish_tactics(
                brains,
                combat,
                &mut plans,
                &mut io,
                |_| None,
                |io, team, i, p| Brain::maneuvers(team, i, combat, p, io, false)
            )
        );
        let [(mut plan, _)] = plans;
        for &q in &io.orders[early..] {
            if q.kind != 0x7e {
                brains[0].sent(q, frame);
            }
        }
        let sent = self
            .dispatch
            .independent(&mut brains[0], &plan.orders, &mut io);
        let start = io.orders.len();
        stage!("react", brains[0].react(&snap, &mut io, false));
        let earlier = io.orders.clone();
        stage!(
            "layout",
            brains[0].building_orders(&snap, &mut plan, &earlier, &mut io)
        );
        stage!(
            "expansion",
            brains[0].run_expansion(&snap, &mut plan, &mut io)
        );
        errors.extend(plan.schedule_error.take());
        errors.extend(plan.maneuver_error.take());
        if plan.unit_setting_error {
            errors.push("unit settings".into())
        }
        // NexGen's idle cannon slew (0x71) only changes facing. There is
        // no corresponding arena command. Skip its front-line search here:
        // turret_fire would issue an actual attack and interfere with aiming.
        stage!(
            "maneuver",
            Brain::maneuvers(brains, 0, combat, &mut plan, &mut io, false)
        );
        let b = &mut brains[0];
        for &q in &io.orders[start..] {
            if q.kind != 0x7e {
                b.sent(q, frame);
            }
        }
        self.dispatch.cancel(&plan.cancel_moves);
        for leg in plan.legs {
            let q = leg.order;
            let req = ManeuverQuery {
                probes: leg.probes,
                ..Default::default()
            };
            if let Some(pt) = io
                .query(req)?
                .probes
                .iter()
                .filter(|p| p.valid && p.unit == q.actor && p.unique_id == q.heap && p.reachable)
                .find_map(|p| p.waypoint)
            {
                self.dispatch.enqueue(q.pos(pt.x, pt.y), frame);
            }
        }
        if let Some(query) = plan.survey {
            let reply = io.place(query.placement())?;
            let legal = query.goals(&reply);
            let next = if legal.is_empty() {
                None
            } else {
                let probes = io.query(query.probes(&legal))?;
                query.reachable(&legal, &probes).first().copied()
            };
            b.survey_answer(&query, Ok(next), frame);
        }
        self.dispatch.publish(
            b,
            w,
            &snap,
            &gs,
            &mut io,
            plan.orders.into_iter().skip(sent),
            begin,
        );
        self.services.tick(&gs, w, &mut io);
        for (index, &q) in io.orders.iter().enumerate() {
            let mut pending = Pending::new(tick, index, frame, q, &snap);
            pending.service = io.service_orders.contains(&index);
            self.dispatch.published(q, frame);
            self.pending.push(pending);
        }
        if let Some(out) = &mut self.trace {
            let own = |k: &str| {
                array(d, k)
                    .iter()
                    .map(|r| {
                        [
                            string(&r["type"]).to_owned(),
                            format!("{},{}", int(&r["x"]), int(&r["y"])),
                        ]
                    })
                    .collect::<Vec<_>>()
            };
            let diag = if tick % 32 == 0 || frame < 160 {
                json!({"army":own("units"),"base":own("buildings"),"production":b.production_trace(frame),"situation":b.situation_log(&snap)})
            } else {
                Value::Null
            };
            writeln!(
                out,
                "{}",
                json!({"f":frame,"t":tick,"us":begin.elapsed().as_micros()as u64,"money":d["economy"]["credits"],
         "opening":b.arena_order.as_ref().map(|v|v.iter().map(|&p|io.c.name(p)).collect::<Vec<_>>()),
         "u":array(d,"units").len(),"b":array(d,"buildings").len(),"e":array(d,"enemies").len(),"queue":d["production"],
         "opponentBase":self.track.base.diagnostic(),"scout":self.recon.diagnostic(&snap,&io),
         "probe":io.probes,"place":io.sites,"orders":io.events,"skip":io.denied,"results":counts,"error":errors,"missing":self.track.missing,"detail":diag})
            )?;
        } else if !errors.is_empty() {
            eprintln!("NexGen f={frame} {errors:?}")
        }
        Ok(io.ids)
    }
}
fn line(reader: &mut impl BufRead, buf: &mut String, max: u64) -> Result<bool> {
    buf.clear();
    let n = reader.take(max + 2).read_line(buf)?;
    if n == 0 {
        return Ok(false);
    }
    ensure!(
        (n as u64) <= max + 1 && buf.ends_with('\n'),
        "line incomplete or too long"
    );
    Ok(true)
}
pub fn run() -> Result<()> {
    let args = Options::parse()?;
    // Protocol v2 starts with BOOT alone. Legacy referees reject unknown
    // extensions, so a launcher targeting the newer referee opts in.
    let extensions = if args.identity {
        "placeable-v1,command-events-v1,identity-v1"
    } else {
        "placeable-v1,command-events-v1"
    };
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut buf = String::new();
    ensure!(
        line(&mut input, &mut buf, 32)? && buf.trim_end() == "BOOT",
        "expected BOOT"
    );
    // With no offline terrain, the first frame supplies the initial graph.
    let mut args = Some(args);
    let mut player = if args.as_ref().unwrap().atlas.is_some() {
        Some(Player::start(args.take().unwrap(), None)?)
    } else {
        None
    };
    writeln!(
        out,
        "{}",
        json!({"type":"ready","protocolVersion":2,"name":"NexGen","version":env!("CARGO_PKG_VERSION"),
       "capability":"match-info-v1","extensions":extensions})
    )?;
    out.flush()?;
    while line(&mut input, &mut buf, 1048576)? {
        let d: Packet = serde_json::from_str(&buf)?;
        if let Some(o) = args.take() {
            player = Some(Player::start(o, Some(&d))?)
        }
        let ids = player.as_mut().context("missing seat")?.decide(&d)?;
        let reply =
            serde_json::to_string(&json!({"type":"act","tick":d.data["tick"],"actionIds":ids}))?;
        ensure!(reply.len() < 16384, "reply too large");
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
