use super::{
    bridge::*,
    wire::{commands::*, ra2yr::*},
};
use crate::{config::*, nav::*};
use anyhow::Result;
use std::collections::{BTreeMap, HashSet};
use std::{collections::HashMap, path::Path};
mod arena;
mod battle;
mod armor;
mod draws;
mod economy;
mod difficulty;
mod defenses;
mod counters;
mod formula;
mod mining;
mod production;
mod cash;
mod ground;
mod topology;
mod land;
mod task_draw;
mod task_book;
mod point_order;
mod power;
mod geometry;
mod road;
mod sites;
mod travel;
pub(crate) mod expansion;
mod fields;
mod opening;
mod clearance;
mod missions;
mod placement;
mod chain;
pub(crate) mod layout;
pub(crate) mod scan;
mod sea;
mod specs;
mod fronts;
mod directions;
pub(crate) use directions::Native as TacticalIO;
mod profiles;
mod reload;
pub(crate) use reload::TaskReaders;
mod fire;
pub(crate) mod units;
mod delivery;
mod teams;
mod strategy;
pub(crate) use strategy::MineralSurvey;
mod situation;
mod cannons;
mod tactics;
type Type = ObjectTypeClass;
fn point(o: &Object) -> Pos {
    o.coordinates
        .map(|p| (p.x / 256, p.y / 256))
        .unwrap_or_default()
}
mod identity;
fn defense(t: &Type) -> bool {
    t.r#type == 7 && t.build_category == 5
}
fn queue(t: &Type) -> usize {
    match t.r#type {
        7 => defense(t) as usize,
        16 => 2,
        40 if t.naval => 4,
        3 => 5,
        _ => 3,
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Hash)]
pub(crate) struct Size {
    w: i32,
    h: i32,
    adj: i32,
    base: bool,
}
struct Weapon {
    verses: Vec<f64>,
    range: i32,
    aa: bool,
    ag: bool,
    power: i32,
    rof: i32,
}

pub fn controlled(h: &House) -> bool {
    (1..24).contains(&h.array_index)
        && h.self_ != 0
        && !h.is_human_player
        && !h.current_player
        && !h.is_game_over
        && !h.is_loser
        && !h.is_winner
        && !h.defeated
        && !matches!(h.faction.as_str(),""|"Neutral"|"Special"|"Civilian"|"Observer"|"Spectator")
}
pub struct World {
    ident:identity::Registry,
    deposits: BTreeMap<Pos, i32>,
    ore_margin:HashSet<Pos>,
    battle: battle::Battle,
    catalog: std::sync::Arc<profiles::Catalog>,listener:reload::Listener,
    armies:HashSet<u32>,
    flyers:HashSet<u32>,aa_types:HashSet<u32>,
    types: HashMap<u32, Type>,
    ids: HashMap<String, u32>,
    registrations: specs::Registrations,
    groups: PrerequisiteGroups,
    specs: HashMap<u32, Size>,
    entry_sizes:HashMap<u32,Size>,
    shapes:HashMap<u32,ground::Foundation>,
    source:specs::Source,spec_revision:u64,
    ground:ground::Ground,
    map_failed:bool,
    defense_map_ready:bool,
    seas:sea::Seas,
    ore_ready:bool,
    trees:HashSet<Pos>,tree_objects:Vec<ManeuverTree>,
    radiation:Vec<ManeuverRadiationSite>,rad_frame:u32,contacts:HashMap<(u32,u32),(u32,Pos)>,
    fields:Vec<fields::Field>,
    fields_dirty:bool,
    placement_mask:Option<HashSet<Pos>>,
    buildings:Vec<(u32,u32,u32,u32,Pos)>,
    difficulties: difficulty::Difficulties,
    pub(crate) cfg: Config,
    nav: Nav,
    weapons: HashMap<u32, Weapon>,
}
fn discard_rejected_trees(objects:&mut Vec<ManeuverTree>,cells:&mut HashSet<Pos>,missing:&[(u32,u32)]){
    if missing.is_empty(){return}
    let before=objects.len();
    objects.retain(|t|!missing.contains(&(t.pointer,t.unique_id)));
    if before==objects.len(){return}
    // Another tree in this cell can still obstruct the route.
    cells.clear();
    cells.extend(objects.iter().map(|t|(t.x/256,t.y/256)));
}
#[test]
fn rejected_tree_preserves_reused_addresses_and_shared_cells(){
    let tree=|pointer,unique_id,x|ManeuverTree{pointer,unique_id,x:x*256+128,y:128,..Default::default()};
    let mut objects=vec![tree(400,123,1),tree(401,124,1),tree(402,126,2)];
    let mut cells=HashSet::from([(1,0),(2,0)]);
    discard_rejected_trees(&mut objects,&mut cells,&[(402,125),(400,123),(400,123)]);
    assert_eq!(objects.iter().map(|t|t.unique_id).collect::<Vec<_>>(),vec![124,126]);
    assert_eq!(cells,HashSet::from([(1,0),(2,0)]));
    discard_rejected_trees(&mut objects,&mut cells,&[(401,124),(402,126)]);
    assert!(cells.is_empty()&&objects.is_empty());
    objects.push(tree(400,321,2));cells.insert((2,0));
    discard_rejected_trees(&mut objects,&mut cells,&[(400,123)]);
    assert_eq!(cells,HashSet::from([(2,0)]));assert_eq!(objects[0].unique_id,321);
}
impl World {
    pub(crate) fn playable(&self,h:&House)->bool{
        controlled(h)&&self.catalog.countries.names.contains_key(&h.faction)&&
            !matches!(get(&self.cfg.rules,&h.faction,"Multiplay").to_ascii_lowercase().as_str(),"no"|"false"|"0")
    }
    pub fn discard_trees(&mut self,missing:&[(u32,u32)]){
        discard_rejected_trees(&mut self.tree_objects,&mut self.trees,missing);
    }
    pub fn new(game: &Path, t: &GameState, map: &NavalMapQuery) -> Result<Self> {
        let mut cfg = Config::base(game)?;
        let (listener,catalog)=reload::Listener::open(game,&mut cfg)?;
        Self::with_policy(game,t,map,cfg,listener,catalog)
    }
    fn with_policy(game:&Path,t:&GameState,map:&NavalMapQuery,cfg:Config,listener:reload::Listener,catalog:std::sync::Arc<profiles::Catalog>)->Result<Self>{
        let nav = Nav::new(game, map)?;
        let (registrations,types,ids)=specs::resolve(&cfg,&t.object_types);
        let weapons=types.iter().map(|(&ptr,t)|(ptr,tactics::weapon(&cfg,&t.reg_id))).collect();
        let specs=HashMap::new();
        let shapes=HashMap::new();
        let ground=ground::Ground::new(map,&nav);
        let groups=t.prerequisite_groups.clone().unwrap_or_default();
        let ident=identity::Registry::new(&cfg,&catalog,&types,&groups);
        let mut world=Self{
            source:Default::default(),spec_revision:0,map_failed:false,
            defense_map_ready:map.version==1&&!map.cells.is_empty(),
            deposits: Default::default(),ore_margin:Default::default(),
            battle: battle::Battle::open(game)?,catalog,listener,
            flyers:types.values().filter(|t|production::air_types(&cfg.rules,t)).map(|t|t.pointer_self).collect(),
            aa_types:types.values().filter(|t|production::anti_air(&cfg.rules,&t.reg_id)).map(|t|t.pointer_self).collect(),
            armies:situation::army_types(&types),types,
            ids,registrations,
            specs,entry_sizes:HashMap::new(),shapes,ground,seas:sea::Seas::new(map),ore_ready:false,trees:Default::default(),tree_objects:vec![],radiation:vec![],rad_frame:0,contacts:Default::default(),fields:vec![],fields_dirty:false,placement_mask:None,buildings:vec![],
            groups,ident,
            difficulties: Default::default(), cfg,
            nav,
            weapons,
        };
        world.refresh_specs(game,0,t);
        Ok(world)
    }
    pub fn radiation(&mut self,f:u32,q:ManeuverQuery,trees_requested:bool){
        if trees_requested{self.trees=q.trees.iter().map(|t|(t.x/256,t.y/256)).collect();self.tree_objects=q.trees;}
        if q.radiation_known{self.radiation=q.radiation_sites;self.rad_frame=if q.frame>0{q.frame}else{f};}
    }
    pub fn contacts(&mut self,s:&GameState){
        let f=s.current_frame;
        self.contacts.retain(|_,(t,_)|f.abs_diff(*t)<=600);
        for o in s.objects.iter().filter(|o|live(o)&&self.name(o)=="DESO").collect::<Vec<_>>(){
            self.contacts.insert((o.pointer_self,o.unique_id),(f,ground::raw(o)));
        }
    }
    pub fn init_terrain(&mut self,map:&MapData){
        let before=self.ground.revision;
        self.ground.geometry(map);
        // A late publication can change refinery access even when all
        // ore indices and every building identity and position are stable.
        if self.ground.revision!=before{self.fields_dirty=true;}
    }
    fn by(&self, name: &str) -> Option<&Type> {
        self.ids.get(name).and_then(|p| self.types.get(p))
    }
    fn producible(&self,reg:&str)->Option<&Type>{
        // c.T gets only the primary registration for a pointer. by_reg may contain aliases.
        self.by(reg).filter(|t| t.reg_id==reg && matches!(t.r#type,16|40|3))
    }
    fn size(&self, ptr: u32) -> Size {
        self.specs.get(&ptr).copied().unwrap_or(Size {
            w: 1,
            h: 1,
            adj: 1,
            base: false,
        })
    }
    fn price(&self, o: &Object) -> i32 {
        self.types
            .get(&o.pointer_technotypeclass)
            .map_or(0, |t| t.cost.max(0))
    }
    pub(crate) fn name(&self, o: &Object) -> &str {
        self.types
            .get(&o.pointer_technotypeclass)
            .map(|t| t.reg_id.as_str())
            .or_else(||self.registrations.other(o.pointer_technotypeclass))
            .unwrap_or("?")
    }
}
pub fn summary(w: &World, s: &GameState) -> String {
    s.houses
        .iter()
        .filter(|h| w.playable(h))
        .map(|h| {
            let mut v = std::collections::BTreeMap::new();
            for o in s
                .objects
                .iter()
                .filter(|o| o.pointer_house == h.self_ && live(o))
            {
                *v.entry(w.name(o)).or_insert(0) += 1
            }
            format!("#{} cash={} {:?} ", h.array_index, h.available_money, v)
        })
        .collect()
}
fn live(o: &Object) -> bool {
    o.health > 0 && o.on_map && !o.in_limbo
}
// A position is evidence for routing, never an object or an action alias.
#[derive(Clone, Copy)]
pub(crate) struct DuelGeometry {
    pub enemy: u32,
    pub base: Option<Pos>,
    pub full_map: bool,
}
// Seat-local scouting proposes a single job. The usual production and
// maneuver owners remain responsible for eligibility and issuing orders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScoutTask {
    Request(&'static str),
    Move { actor: u32, serial: u32, goal: Pos, urgent: bool },
}
pub struct Snap<'a> {
    pub(crate) scout: Option<ScoutTask>,
    pub(crate) duel: Option<DuelGeometry>,
    task_sheets:Option<reload::OwnerSheets>,
    crews:HashMap<u32,Vec<&'a Object>>,
    troops:units::Groups,allies:units::Alliances,
    intel: &'a crate::special::Intel,
    pub(crate) w: &'a World,
    pub(crate) s: &'a GameState,
    ore: &'a [(i32, i32, bool)],
    masks: [u32; 4],
    pub(crate) index: HashMap<u32, &'a Object>,
    // Formation filtering must never unlock a Magnetron. These records
    // participate only in beam validation, never targeting or grouping.
    filtered_lifts: Vec<(u32,u32,&'a Object)>,
    blocked: Vec<i32>,
    occupied: HashSet<Pos>,
    // Battlefield excludes neutral houses. Macro placement and MCV driving
    // still require the physical foundation, including neutral structures.
    combat_grid: Option<Box<(HashSet<Pos>,Vec<i32>)>>,
    min_ore: u32,
    markers: Vec<crate::bridge::Marker>,
    pub(crate) ammo: Vec<crate::bridge::FlightAmmo>,
    pub(crate) marker_frame:Option<u32>,
}
impl<'a> Snap<'a> {
    fn footprint(&self)->&HashSet<Pos>{self.combat_grid.as_ref().map_or(&self.occupied,|g|&g.0)}
    fn obstacles(&self)->&[i32]{self.combat_grid.as_ref().map_or(&self.blocked[..],|g|&g.1[..])}
    pub fn new(
        intel: &'a crate::special::Intel,
        w: &'a World,
        s: &'a GameState,
        ore: &'a [(i32, i32, bool)],
        masks: [u32; 4],
        min_ore: u32,
        markers: Vec<(i32, u32, i32, i32, u32)>,
    ) -> Self {
        let mut index = HashMap::new();
        let mut blocked = vec![];
        let mut occupied = HashSet::new();
        let mut combat_grid=None;
        let mut crews:HashMap<_,Vec<_>>=HashMap::new();
        for o in &s.objects {
            if o.transporter!=0&&o.health>0{crews.entry(o.transporter).or_default().push(o);}
            index.insert(o.pointer_self, o);
            if !live(o) || o.object_type != 6 {
                continue;
            }
            let (x, y) = point(o);
            let sz = w.size(o.pointer_technotypeclass);
            let player=s.houses.iter().any(|h|h.self_==o.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special"));
            if !player&&combat_grid.is_none(){combat_grid=Some(Box::new((occupied.clone(),blocked.clone())));}
            for a in x..x + sz.w {
                for b in y..y + sz.h {
                    occupied.insert((a, b));
                    if player{
                        if let Some(cells)=combat_grid.as_mut(){
                            cells.0.insert((a,b));
                            if let Some(&i)=w.nav.idx.get(&(a,b)){cells.1.push(i);}
                        }
                    }
                    if let Some(&i) = w.nav.idx.get(&(a, b)) {
                        blocked.push(i)
                    }
                }
            }
        }
        Self {
            duel:None,scout:None,task_sheets:None,crews,troops:Default::default(),allies:Default::default(),filtered_lifts:vec![],
            intel,
            w,
            s,
            ore,
            masks,
            index,
            blocked,
            occupied,combat_grid,
            min_ore,
            marker_frame:Some(s.current_frame),markers,ammo:vec![],
        }
    }
}
// Shared across all priority yields and the final dispatch of one maneuver turn.
// Only positions are keyed by address. Orders still require the live unique ID.
#[derive(Default,Clone)]
struct ManeuverContacts {
    owners:Vec<u32>,
    previous:HashMap<u32,(u32,Pos)>,
}
type AirNearest=HashMap<(u32,Pos),(f64,Vec<usize>)>;
type AirAssetMemo=HashMap<Vec<u32>,AirNearest>;
type PreviousObservation=Option<(u32,Pos)>;
struct View<'a> {
    books: difficulty::Active<'a>,
    // The submitting house gets a private observation view, but must
    // retain the maneuver assignment made by the joint director.
    nest: Vec<u32>,
    air_assets:std::cell::RefCell<Option<Box<AirAssetMemo>>>,
    warning_pairs:std::cell::RefCell<HashMap<(u32,u32),(PreviousObservation,PreviousObservation,f64)>>,
    maneuver_contacts:std::cell::RefCell<Option<std::sync::Arc<ManeuverContacts>>>,
    weapon_pairs:std::cell::RefCell<HashMap<(usize,usize),Vec<profiles::Arm>>>,
    snap: &'a Snap<'a>,
    w: &'a World,
    h: &'a House,
    f: u32,
    home: Pos,
    home_membership:std::cell::RefCell<HashMap<(u32,Pos,u64),bool>>,
    goal: Pos,
    own: Vec<&'a Object>,
    enemy: Vec<&'a Object>,
    unrecognized:HashSet<(u32,u32)>,
    sea_enemies:Vec<u32>,
    air_islands:HashSet<usize>,
    factories: Vec<(&'a Factory, &'a Object, &'a Type)>,
    facts: Facts<'a>,
    paths: std::cell::RefCell<directions::Paths>,
    opening_pairs:std::cell::RefCell<directions::OpeningMemo>,
    defense_goals:std::cell::RefCell<directions::DefenseGoals>,
    firing_cells:std::cell::RefCell<Option<Box<directions::OrdinaryGoals>>>,
    // The map, tree list and defended buildings are fixed for this house view.
    guard_trees:std::cell::OnceCell<Vec<usize>>,
}
impl<'a> View<'a> {
    fn build(s: &'a Snap, h: &'a House) -> Self {
        Self::team(s,h,&[])
    }
    fn team(s: &'a Snap, h: &'a House, peers:&[u32]) -> Self {
        let mut unrecognized=HashSet::new();
        let w = s.w;
        let mut facts = Facts::default();
        let mut enemies = HashSet::new();
        let mut counted = HashSet::new();
        for e in &s.s.houses {
            if situation::economic_enemy(h,e){counted.insert(e.self_);}
            if !matches!(e.name.as_str(),"Neutral"|"Special")&&directions::hostile(h,e){
                enemies.insert(e.self_);
            }
            // Development and wall rules use the full diplomatic roster, including defeated houses.
            if situation::diplomatic_enemy(h,e) {
                facts.countries.push(&e.faction);
            }
        }
        let mut own = vec![];
        let mut enemy = vec![];
        for o in &s.s.objects {
            if o.health <= 0 || o.in_limbo || !w.types.contains_key(&o.pointer_technotypeclass) {
                continue;
            }
            let n = w.name(o);
            // UnitFacts uses on-field health and limbo. Disguise and detection
            // apply to shot selection, not to the economic counter workbook.
            if counted.contains(&o.pointer_house){*facts.enemy.entry(n).or_default()+=1;}
            if !o.on_map{continue}
            if o.pointer_house == h.self_ {
                own.push(o);
                *facts.own.entry(n).or_default() += 1;
            } else if enemies.contains(&o.pointer_house) {
                // A shared formation sees the union of its members' observations.
                // Only an owner who sees this particular target may aim at it.
                if o.recognition_telemetry_version==0 || o.cloak_state!=2 && !o.disguised {
                    enemy.push(o);
                    continue
                }
                let mut known=situation::perceived(s,h,o);
                if !known {unrecognized.insert((h.self_,o.pointer_self));}
                if peers.len()>1 {
                    for peer in s.s.houses.iter().filter(|a|a.self_!=h.self_ && peers.contains(&a.self_)){
                        if situation::perceived(s,peer,o){known=true}
                        else{unrecognized.insert((peer.self_,o.pointer_self));}
                    }
                }
                if known {enemy.push(o);}
            }
        }
        let home = own
            .iter()
            .find(|o| w.yard(w.name(o)))
            .or_else(|| own.iter().find(|o| w.mcv(w.name(o))))
            .or_else(|| own.iter().find(|o| o.object_type == 6))
            .or_else(|| own.first())
            .map(|o| point(o))
            .unwrap_or_default();
        let goal = enemy
            .iter()
            .filter(|o| o.object_type == 6 || w.mcv(w.name(o)))
            .min_by_key(|o| dist(home, point(o)))
            .or_else(|| enemy.first())
            .map(|o| point(o))
            .unwrap_or(home);
        let factories =
            s.s.factories
                .iter()
                .filter(|f| f.owner == h.self_ && f.object != 0)
                .filter_map(|f| {
                    let o = *s.index.get(&f.object)?;
                    Some((f, o, w.types.get(&o.pointer_technotypeclass)?))
                })
                .collect();
        let nest = if peers.is_empty() { s.allies.cohort(s.s,h) } else { peers.to_vec() };
        Self {
            snap: s, nest,
            books: w.books(h.self_),
            w,
            h,
            f: s.s.current_frame,
            home_membership:Default::default(),
            home,
            goal,
            own,
            enemy,
            factories,unrecognized,sea_enemies:vec![],air_islands:Default::default(),
            paths:Default::default(),opening_pairs:Default::default(),defense_goals:Default::default(),firing_cells:Default::default(),
            warning_pairs:Default::default(),
            air_assets:Default::default(),guard_trees:Default::default(),maneuver_contacts:Default::default(),weapon_pairs:Default::default(),
            facts,
        }
    }
}
#[derive(Default)]
pub struct Plan {
    peers:Vec<u32>,
    resumed:bool,
    committed:HashSet<u32>,
    early:Vec<directions::Actions>,
    maneuver:Option<directions::Commands>,
    reserved:HashSet<u32>,
    pub maneuver_error:Option<String>,
    pub unit_setting_error:bool,
    pub schedule_error:Option<String>,
    pub orders: Vec<Order>,
    pub legs:Vec<clearance::Leg>,
    pub cancel_moves:Vec<u32>,
    pub survey: Option<opening::Survey>,
    pub buildings:Vec<(u32,u32,u32)>,
    pub(crate) placement_groups:bool,
}
impl Plan {
    // Deferred moves are indexed by seat and address. A lingering task must
    // never cancel a replacement unit's move after that address is reused.
    fn cancel_existing(&mut self,v:&View,(ptr,uid):(u32,u32)){
        if v.snap.index.get(&ptr).is_some_and(|u|u.unique_id==uid&&u.pointer_house==v.h.self_&&live(u)){
            self.cancel_moves.push(ptr);
        }
    }
}
#[derive(Default)]
pub struct Brain {
    pub(crate) arena_order: Option<Vec<u32>>,
    pub id: i32,
    pub ptr: u32,
    timers: HashMap<(u8, u32), u32>,
    unavailable: HashMap<u32, u32>,
    producing:HashMap<u32,u32>,
    // The map can be sampled before the game executes a production event.
    // Acknowledging it afterwards must not free the same physical queue in
    // that observation. A new observation decides from the factory again.
    accepted_queue: [Option<u32>; 6],
    sale_pending:HashMap<(u32,u32),u32>,
    reading:situation::Reading,
    cannons:cannons::Cannons,
    layout:layout::Layout,
    active_books: reload::HouseBooks,
    deliveries:delivery::Deliveries,
    pub(crate) last: HashMap<u32, (Order, u32)>,
    route: Vec<f64>,
    route_revision:u64,
    origin: Pos,
    opened: bool,
    building_policy: economy::BuildPolicy,
    mining:mining::Observations,
    cash:cash::Model,
    power:power::Supply,
    defenses:defenses::Director,
    rng: economy::BuildingDraw,
    jumpjet:production::Admissions,
    production:production::Selection,
    fighters:production::fighters::Fighters,
    waiting_miner:bool,
    counter_targets:indexmap::IndexMap<String,i32>,
    sale: Option<(u32, u32, u32)>,
    recover_by_grinding:bool,
    rescue:strategy::Rescue,
    opening: opening::Opening,
    expansion:expansion::Expansion,
    director:directions::Director,
    drain:directions::Drain,
    reaction:directions::Reaction,
    dispatch:directions::Dispatch,
    exits:clearance::Exits,
    external: HashMap<(u32,u32),u32>,
    initial_cash: Option<i32>,
    settled: bool,
    tasks:task_book::Book,
    operations: missions::Operations,
}
impl Brain {
    #[cfg(test)]
    pub fn new(id: i32, ptr: u32) -> Self {
        Self::for_match(id,ptr,0)
    }
    pub fn for_match(id: i32, ptr: u32, session:u64) -> Self {
        Self {
            id,
            ptr,
            rng: economy::BuildingDraw::new(session,id),
            ..Default::default()
        }
    }
    fn random(&mut self) -> f64 {
        self.rng.sample()
    }
    pub fn ack(&mut self, f: u32, r: &Receipt, _w: &World) {
        let q = r.order;
        if q.op==7 && q.kind==0x77 && q.z==crate::bridge::YARD_EXIT {
            self.exits.yard_reply(q,r.frame,f,r.status==1);
        }
        if q.drain.is_some(){self.drain.reply(q,r.status==1);return}
        if q.op==5&&q.seat==self.id{self.layout.sale_reply(q,r.frame);}
        if q.op==1{
            if self.producing.get(&q.target)!=Some(&r.frame){return}
            self.producing.remove(&q.target);
            if q.kind==7 {
                if let Some(t)=_w.types.get(&q.target).filter(|t|t.r#type==7) {
                    self.building_receipt(t,r,f);
                }
            }
            if r.status==1 {
                if let Some(ty)=_w.types.get(&q.target) {
                    self.accepted_queue[queue(ty)]=Some(f);
                }
            }
            self.defense_received(q.target,r.status==1);
            self.task_reply(_w,r);
            // Success consumes a deferred pick. A definitive CanBuild
            // denial releases it for rescoring. Transport errors keep it.
            self.power.ack(q.target,r.status==1 || (r.status==2 && r.code== -5));
        }
        if q.op==3 && q.seat==self.id && q.kind!=0{
            if r.status==1{self.dispatch.posture_ack(q,r.frame,f);}
            else if r.status==2 && matches!(r.code,-14|-15){self.dispatch.retry_posture(q,r.frame);}
        }
        if q.op==8{self.cancel_received(r);}
        if q.op==5&&q.kind==0{
            self.raid_sale_reply(r);
            if r.status!=1 && self.sale==Some((q.actor,q.x as u32,r.frame)){
                self.sale=None;
                self.timers.remove(&(5,q.actor));
            }
        }
        if q.op==5&&q.kind==2&&q.seat==self.id&&self.defenses.pending_idle==Some(((q.actor,q.x as u32),r.frame)){
            self.defenses.pending_idle=None;
        }
        if q.op==5&&q.kind==1&&self.sale_pending.get(&(q.actor,q.x as u32))==Some(&r.frame){
            self.sale_pending.remove(&(q.actor,q.x as u32));
        }
        if q.op==4{self.deliveries.reply(q.target,r.frame,f,r.status==1);}
        // A later command for this unit has already succeeded on both
        // peers. Retire the older receipt without erasing that command
        // or applying the failure retry delay to the current order.
        if q.op==7 && (matches!(q.kind,0x7e|ORE_ESCAPE_END) || r.status==2 && r.code== -33){return}
        self.opening.ack(q,f);
        self.expansion.ack(q,r.status);
        if r.status != 1 {
            if q.op == 7 {
                self.last.remove(&q.actor);
                self.timers.insert((7, q.actor), f + 16);
            }
        } else if q.op == 1 {
            if _w.types.get(&q.target).is_some_and(|t|t.reg_id=="JUMPJET"){self.jumpjet.admitted();}
        }
    }
    pub(crate) fn take_drain_retry(&mut self,q:Order)->Option<Order>{self.drain.take_retry(q)}
    pub fn sent(&mut self, q: Order, f: u32) {
        // Ending an escape is a conditional handoff, not a new route.
        if q.op==7 && q.kind==ORE_ESCAPE_END{return}
        if q.op==7 && q.kind==0x77 && q.z==crate::bridge::YARD_EXIT {
            self.exits.yard_sent(q,f);
        }
        if q.drain.is_some(){self.drain.sent(q);return}
        if q.op==5&&q.seat==self.id{self.layout.sale_sent(q,f);}
        if q.op==4{self.deliveries.sent(q.target,f);return}
        if q.op==1 {
            self.producing.insert(q.target,f);
            self.tasks.sent(q.target,f);
            if q.kind==7{return}
        }
        self.opening.sent(q,f);
        if q.op==2{self.layout.sent(q,f);}
        if q.op==8{
            self.cancel_sent(q,f);
            self.rescue.sent(q,f);
        }
        if q.op==5&&q.kind==1{self.sale_pending.insert((q.actor,q.x as u32),f);}
        if q.op==5&&q.kind==2&&q.seat==self.id{self.defenses.pending_idle=Some(((q.actor,q.x as u32),f));}
        if q.op == 1 {
            // Unit production records a submission for this observation only.
            // The producing map owns the longer wait for a matching receipt.
            // A later free snapshot may retry even after immediate rejection.
            self.timers.insert((14, (q.kind as u32) * 2 + q.flag), f + 1);
            return;
        }
        if q.op == 7 {
            self.last.insert(q.actor, (q, f));
            return;
        }
        self.timers.insert(
            (q.op, if q.actor != 0 { q.actor } else { q.target }),
            f + match q.op {
                1 | 2 => 12,
                5 => 60,
                _ => 45,
            },
        );
    }
    fn due(&self, op: u8, ptr: u32, f: u32) -> bool {
        self.timers.get(&(op, ptr)).copied().unwrap_or(0) <= f
    }
    pub fn plan(&mut self, s: &Snap, combat:&Snap,registered:&[u32]) -> Plan {
        let mut p = Plan::default();
        let Some(h) =
            s.s.houses
                .iter()
                .find(|h| h.array_index == self.id && h.self_ == self.ptr && controlled(h))
        else {
            return p;
        };
        self.expire_external(s);
        let mut v = View::build(s, h);
        self.captive_session(&v);
        if v.own.is_empty() {
            return p;
        }
        self.reaction.begin_economy(&v);
        self.update_task_clocks(&v,registered);
        self.operations.expire(v.f);
        self.mining.observe(&v);
        self.tasks.refresh(&v,&mut self.operations);
        if v.w.listener.issue.is_none(){self.reserve_new_mutants(&v,&mut p);}
        self.reading.poll(&v);
        if self.origin != v.home || self.route.is_empty() || self.route_revision!=v.w.ground.revision {
            self.route_revision=v.w.ground.revision;
            self.origin = v.home;
            self.route = v.w.nav.route(v.home, &[]);
        }
        if !self.settle(&v, &mut p) {
            self.economy(&mut v, &mut p);
        }
        // SpecialTasks waits for the first economic policy. Initial MCV
        // placement can take several plans. Keep tactical updates independent
        // and do not move the reaction clock until the first economic pass.
        if self.timers.contains_key(&(12,0)) && v.w.listener.issue.is_none(){
            self.reaction.plan(&v,&self.operations,&mut self.drain,&mut p);
            self.reaction.repair_miners(&v,&self.last,&mut p);
            self.reaction.handoff(&v,&mut self.exits);
            self.prepare_captives(&v,&mut p);
            self.prepare_mutants(&v,&mut p);
        }
        if std::ptr::eq(s,combat){self.tactics(&v,&mut p,registered);}
        else if let Some(h)=combat.s.houses.iter().find(|t|t.self_==self.ptr){
            self.tactics(&View::build(combat,h),&mut p,registered);
        }
        self.rank(&mut p);
        p
    }
    fn rank(&self,p:&mut Plan){
        p.orders.sort_by_key(|o| {
            let priority = match (o.op, o.kind) {
                (7, 7) => 0,
                (7, 1 | 120 | 118) => 1,
                (7, _) => 2,
                _ => 0,
            };
            (priority, self.last.get(&o.actor).map_or(0, |x| x.1))
        });
    }
}

#[cfg(test)] mod mod_rules_tests;
