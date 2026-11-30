use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::Path,
};

use ra_arena_lua::{
    observation::{
        ActionDto, EconomyDto, EntityDto, ObservationSource, PlayerDto, ProductionDto,
        SuperWeaponDto, TerrainDto, parameter_shape,
    },
    payload::BotPayload,
    runtime::{BotError, ErrorCategory, LuaBot},
};

use crate::{
    actions::{Kind, Order, lane_name},
    contacts::health5,
    view::{ContactDetail, StructuredView, View},
};

#[derive(Default)]
struct EnemyAliases {
    live: HashMap<u64, String>,
    next_enemy: usize,
    next_neutral: usize,
}

impl EnemyAliases {
    fn refresh(&mut self, enemies: &[ContactDetail], neutral: &[ContactDetail]) {
        let visible: HashSet<u64> = enemies
            .iter()
            .chain(neutral.iter())
            .map(|c| c.id)
            .collect();
        self.live.retain(|id, _| visible.contains(id));
        for e in enemies {
            let needs_new = !self
                .live
                .get(&e.id)
                .is_some_and(|a| a.starts_with('e'));
            if needs_new {
                self.next_enemy += 1;
                self.live.insert(e.id, format!("e{}", self.next_enemy));
            }
        }
        for n in neutral {
            let needs_new = !self
                .live
                .get(&n.id)
                .is_some_and(|a| a.starts_with('n'));
            if needs_new {
                self.next_neutral += 1;
                self.live.insert(n.id, format!("n{}", self.next_neutral));
            }
        }
    }

    fn get(&self, id: u64) -> Option<&str> {
        self.live.get(&id).map(String::as_str)
    }
}

pub struct EmbeddedSeat {
    bot: LuaBot,
    own_aliases: HashMap<u64, String>,
    enemy_aliases: EnemyAliases,
}

impl EmbeddedSeat {
    pub fn load(bot_dir: &Path, entry_override: Option<&str>) -> Result<Self, BotError> {
        let payload = BotPayload::load_dir(bot_dir, entry_override)
            .map_err(|e| BotError::new(ErrorCategory::ProtocolError, e.to_string()))?;
        let bot = LuaBot::load(&payload, false)?;
        Ok(Self {
            bot,
            own_aliases: HashMap::new(),
            enemy_aliases: EnemyAliases::default(),
        })
    }

    pub fn decide(
        &mut self,
        tick: i32,
        frame: i32,
        rally: [i32; 2],
        max_orders_per_step: usize,
        view: &View<'_>,
    ) -> Result<Vec<Order>, BotError> {
        let structured = view.structured.as_ref().expect("embedded seat requires structured view");
        let obs = self.build_observation(tick, frame, rally, max_orders_per_step, structured, &view.orders);
        let chosen = self.bot.decide(&obs)?.actions;
        resolve_chosen_orders(&chosen, &obs, &view.orders)
    }

    fn build_observation<'a>(
        &mut self,
        tick: i32,
        frame: i32,
        rally: [i32; 2],
        max_orders_per_step: usize,
        s: &'a StructuredView,
        orders: &'a [Order],
    ) -> EmbeddedObservation<'a> {
        let mut units = Vec::new();
        let mut buildings = Vec::new();
        let mut own_by_id: HashMap<u64, EntitySnapshot> = HashMap::with_capacity(s.own.len());
        let mut alias_to_id: HashMap<String, u64> = HashMap::with_capacity(s.own.len() + s.enemies.len() + s.neutral.len());

        for u in &s.own {
            let alias = if let Some(existing) = self.own_aliases.get(&u.id) {
                existing.clone()
            } else {
                let next = format!("u{}", self.own_aliases.len() + 1);
                self.own_aliases.insert(u.id, next.clone());
                next
            };
            let health = i32::from(health5(u.hp, u.max_hp));
            let caps = (!u.capabilities.is_empty()).then(|| {
                u.capabilities.iter().map(|&c| c.to_string()).collect()
            });
            let dto = EntityDto {
                id: Some(alias.clone()),
                x: u.x,
                y: u.y,
                category: Some(u.category.to_string()),
                unit_type: Some(u.code.clone()),
                health: Some(health),
                mode: u.mode.map(str::to_string),
                cargo: u.cargo,
                occupants: u.occupants,
                capacity: u.capacity,
                capabilities: caps,
                owner: None,
            };
            own_by_id.insert(
                u.id,
                EntitySnapshot {
                    alias: alias.clone(),
                    x: u.x,
                    y: u.y,
                    code: u.code.clone(),
                    category: u.category,
                },
            );
            alias_to_id.insert(alias, u.id);
            if u.category == "building" {
                buildings.push(dto);
            } else {
                units.push(dto);
            }
        }

        self.enemy_aliases.refresh(&s.enemies, &s.neutral);
        let mut enemies = Vec::with_capacity(s.enemies.len());
        let mut neutral_buildings = Vec::with_capacity(s.neutral.len());
        let mut contacts_by_id: HashMap<u64, EntitySnapshot> =
            HashMap::with_capacity(s.enemies.len() + s.neutral.len());

        for e in &s.enemies {
            let alias = self.enemy_aliases.get(e.id).unwrap_or("").to_string();
            alias_to_id.insert(alias.clone(), e.id);
            contacts_by_id.insert(
                e.id,
                EntitySnapshot {
                    alias: alias.clone(),
                    x: e.x,
                    y: e.y,
                    code: e.code.clone(),
                    category: e.category,
                },
            );
            enemies.push(EntityDto {
                id: Some(alias),
                x: e.x,
                y: e.y,
                category: Some(e.category.to_string()),
                unit_type: Some(e.code.clone()),
                health: Some(e.health),
                mode: None,
                cargo: None,
                occupants: None,
                capacity: e.capacity,
                capabilities: None,
                owner: e.owner.clone(),
            });
        }

        for n in &s.neutral {
            let alias = self.enemy_aliases.get(n.id).unwrap_or("").to_string();
            alias_to_id.insert(alias.clone(), n.id);
            contacts_by_id.insert(
                n.id,
                EntitySnapshot {
                    alias: alias.clone(),
                    x: n.x,
                    y: n.y,
                    code: n.code.clone(),
                    category: n.category,
                },
            );
            neutral_buildings.push(EntityDto {
                id: Some(alias),
                x: n.x,
                y: n.y,
                category: Some(n.category.to_string()),
                unit_type: Some(n.code.clone()),
                health: Some(n.health),
                mode: None,
                cargo: None,
                occupants: None,
                capacity: n.capacity,
                capabilities: None,
                owner: n.owner.clone(),
            });
        }

        EmbeddedObservation {
            tick,
            frame,
            rally,
            max_orders_per_step,
            economy: s.economy,
            units,
            buildings,
            enemies,
            neutral_buildings,
            players: &s.players,
            production: &s.production,
            superweapons: &s.superweapons,
            terrain: &s.terrain,
            orders,
            own_by_id,
            contacts_by_id,
            alias_to_id,
        }
    }
}

struct EntitySnapshot {
    alias: String,
    x: i32,
    y: i32,
    code: String,
    category: &'static str,
}

struct EmbeddedObservation<'a> {
    tick: i32,
    frame: i32,
    rally: [i32; 2],
    max_orders_per_step: usize,
    economy: Option<EconomyDto>,
    units: Vec<EntityDto>,
    buildings: Vec<EntityDto>,
    enemies: Vec<EntityDto>,
    neutral_buildings: Vec<EntityDto>,
    players: &'a [PlayerDto],
    production: &'a [ProductionDto],
    superweapons: &'a [SuperWeaponDto],
    terrain: &'a [TerrainDto],
    orders: &'a [Order],
    own_by_id: HashMap<u64, EntitySnapshot>,
    contacts_by_id: HashMap<u64, EntitySnapshot>,
    alias_to_id: HashMap<String, u64>,
}

impl EmbeddedObservation<'_> {
    fn lua_kind(order: &Order) -> &'static str {
        match order.kind {
            Kind::ForceTarget => "force_attack",
            other => other.name(),
        }
    }

    fn project_order(&self, idx: usize, o: &Order) -> ActionDto {
        let id = format!("a{}_{idx}", self.tick);
        let kind = Self::lua_kind(o);
        match o.kind {
            Kind::Produce | Kind::Hold | Kind::Resume | Kind::Cancel => {
                let (ty, cat) = o
                    .product
                    .as_ref()
                    .map(|(t, l)| (Some(t.clone()), Some(lane_name(*l).to_string())))
                    .unwrap_or((None, None));
                ActionDto {
                    id: Some(id),
                    kind: Some(kind.to_string()),
                    unit: None,
                    x: None,
                    y: None,
                    action_type: ty,
                    category: cat,
                    target: None,
                }
            }
            Kind::Place => {
                let (ty, cat) = o
                    .product
                    .as_ref()
                    .map(|(t, l)| (Some(t.clone()), Some(lane_name(*l).to_string())))
                    .unwrap_or((None, None));
                ActionDto {
                    id: Some(id),
                    kind: Some(kind.to_string()),
                    unit: None,
                    x: Some(o.arg1 as i32),
                    y: Some(o.arg2 as i32),
                    action_type: ty,
                    category: cat,
                    target: None,
                }
            }
            Kind::SellWall => ActionDto {
                id: Some(id),
                kind: Some(kind.to_string()),
                unit: None,
                x: Some(o.arg1 as i32),
                y: Some(o.arg2 as i32),
                action_type: None,
                category: None,
                target: None,
            },
            Kind::Attack
            | Kind::Capture
            | Kind::RepairVehicle
            | Kind::Board
            | Kind::ForceTarget
            | Kind::Detonate
            | Kind::MoveTarget
            | Kind::AttackMoveTarget
            | Kind::GuardTarget
            | Kind::Enter
            | Kind::Garrison
            | Kind::PlantC4
            | Kind::Recycle
            | Kind::SetArchive => {
                let target = self
                    .own_by_id
                    .get(&o.arg1)
                    .or_else(|| self.contacts_by_id.get(&o.arg1));
                let unit = if o.subject == 0 {
                    None
                } else {
                    self.own_by_id.get(&o.subject).map(|u| u.alias.clone())
                };
                ActionDto {
                    id: Some(id),
                    kind: Some(kind.to_string()),
                    unit,
                    x: target.map(|t| t.x),
                    y: target.map(|t| t.y),
                    action_type: None,
                    category: None,
                    target: target.map(|t| t.alias.clone()),
                }
            }
            Kind::Deploy | Kind::Unload | Kind::Repair | Kind::Sell => {
                let own = self.own_by_id.get(&o.subject);
                ActionDto {
                    id: Some(id),
                    kind: Some(kind.to_string()),
                    unit: own.map(|u| u.alias.clone()),
                    x: None,
                    y: None,
                    action_type: own.map(|u| u.code.clone()),
                    category: own.map(|u| u.category.to_string()),
                    target: None,
                }
            }
            _ => ActionDto {
                id: Some(id),
                kind: Some(kind.to_string()),
                unit: self.own_by_id.get(&o.subject).map(|u| u.alias.clone()),
                x: Some(o.arg1 as i32),
                y: Some(o.arg2 as i32),
                action_type: None,
                category: None,
                target: None,
            },
        }
    }
}

fn wait_action() -> ActionDto {
    ActionDto {
        id: Some("wait".to_string()),
        kind: Some("wait".to_string()),
        unit: None,
        x: None,
        y: None,
        action_type: None,
        category: None,
        target: None,
    }
}

impl ObservationSource for EmbeddedObservation<'_> {
    fn tick(&self) -> i32 {
        self.tick
    }

    fn frame(&self) -> i32 {
        self.frame
    }

    fn max_orders_per_step(&self) -> usize {
        self.max_orders_per_step
    }

    fn rally(&self) -> Option<[i32; 2]> {
        Some(self.rally)
    }

    fn economy(&self) -> Option<EconomyDto> {
        self.economy
    }

    fn superweapons(&self) -> &[SuperWeaponDto] {
        self.superweapons
    }

    fn units(&self) -> &[EntityDto] {
        &self.units
    }

    fn buildings(&self) -> &[EntityDto] {
        &self.buildings
    }

    fn enemies(&self) -> &[EntityDto] {
        &self.enemies
    }

    fn neutral_buildings(&self) -> &[EntityDto] {
        &self.neutral_buildings
    }

    fn players(&self) -> &[PlayerDto] {
        self.players
    }

    fn production(&self) -> &[ProductionDto] {
        self.production
    }

    fn terrain(&self) -> &[TerrainDto] {
        self.terrain
    }

    fn actions_all(&self) -> Cow<'_, [ActionDto]> {
        let mut out = Vec::with_capacity(self.orders.len() + 1);
        out.push(wait_action());
        for (i, o) in self.orders.iter().enumerate() {
            out.push(self.project_order(i, o));
        }
        Cow::Owned(out)
    }

    fn actions_by_kind(&self, kind: &str) -> Cow<'_, [ActionDto]> {
        let mut out = Vec::new();
        if kind == "wait" {
            out.push(wait_action());
            return Cow::Owned(out);
        }
        for (i, o) in self.orders.iter().enumerate() {
            if Self::lua_kind(o) == kind {
                out.push(self.project_order(i, o));
            }
        }
        Cow::Owned(out)
    }

    fn is_allowed_action(&self, id: &str) -> bool {
        if id == "wait" {
            return true;
        }
        parse_offer_index(id, self.tick).is_some_and(|idx| idx < self.orders.len())
    }
}

fn parse_offer_index(id: &str, tick: i32) -> Option<usize> {
    let rest = id.strip_prefix('a')?;
    let (t, idx) = rest.split_once('_')?;
    if t.parse::<i32>().ok()? != tick {
        return None;
    }
    idx.parse::<usize>().ok()
}

fn resolve_chosen_orders(
    chosen: &[String],
    obs: &EmbeddedObservation<'_>,
    offered: &[Order],
) -> Result<Vec<Order>, BotError> {
    if chosen.len() > obs.max_orders_per_step {
        return Err(BotError::new(
            ErrorCategory::InvalidAction,
            "Exceeded maxOrdersPerStep",
        ));
    }
    if chosen.len() == 1 && chosen[0] == "wait" {
        return Ok(Vec::new());
    }
    let mut keys = HashSet::new();
    let mut out = Vec::with_capacity(chosen.len());
    for id in chosen {
        let order = if let Some(idx) = parse_offer_index(id, obs.tick) {
            offered.get(idx).cloned()
        } else {
            resolve_request_order(id, obs)
        }
        .ok_or_else(|| {
            BotError::new(
                ErrorCategory::InvalidAction,
                "Unoffered or malformed action",
            )
        })?;
        let key = dedup_key(&order);
        if !keys.insert(key) {
            return Err(BotError::new(
                ErrorCategory::InvalidAction,
                "Duplicate actor or queue in decision",
            ));
        }
        out.push(order);
    }
    Ok(out)
}

fn dedup_key(o: &Order) -> String {
    match o.kind {
        Kind::SellWall => format!("wall:{}:{}", o.arg1, o.arg2),
        Kind::Detonate => format!("object:{}", o.arg1),
        Kind::SuperWeapon => "superweapon".to_string(),
        Kind::Produce | Kind::Hold | Kind::Resume | Kind::Cancel | Kind::Place => {
            let cat = o
                .product
                .as_ref()
                .map(|(_, l)| lane_name(*l))
                .unwrap_or("");
            format!("production:{cat}")
        }
        _ => format!("object:{}", o.subject),
    }
}

fn resolve_request_order(id: &str, obs: &EmbeddedObservation<'_>) -> Option<Order> {
    if id.len() > 96 || !id.starts_with("r:") {
        return None;
    }
    let parts: Vec<&str> = id.split(':').collect();
    if parts.len() < 4 || parts[0] != "r" {
        return None;
    }
    if parts[1].parse::<i32>().ok()? != obs.tick {
        return None;
    }
    let kind_name = parts[2];
    let actor = parts[3];
    if kind_name == "superweapon" {
        let sw = obs.superweapons.iter().find(|w| w.kind_type == actor)?;
        return match (sw.target.as_str(), parts.len()) {
            ("none", 4) => Some(Order {
                kind: Kind::SuperWeapon,
                subject: 0,
                arg1: 0,
                arg2: 0,
                product: None,
                superweapon: Some(actor.to_string()),
            }),
            ("cell", 6) => {
                let x: u16 = parts[4].parse().ok()?;
                let y: u16 = parts[5].parse().ok()?;
                if x <= 511 && y <= 511 {
                    Some(Order {
                        kind: Kind::SuperWeapon,
                        subject: 0,
                        arg1: u64::from(x),
                        arg2: u64::from(y),
                        product: None,
                        superweapon: Some(actor.to_string()),
                    })
                } else {
                    None
                }
            }
            _ => None,
        };
    }

    let shape = parameter_shape(kind_name)?;
    let kind = Kind::from_name(kind_name)?;
    let &subject_id = obs.alias_to_id.get(actor)?;
    let owned = obs
        .units
        .iter()
        .chain(obs.buildings.iter())
        .find(|e| e.id.as_deref() == Some(actor))?;
    if !owned
        .capabilities
        .as_deref()
        .is_some_and(|caps| caps.iter().any(|c| c == kind_name))
    {
        return None;
    }

    match (shape, parts.len()) {
        ("self", 4) => Some(Order::actor(kind, subject_id, 0, 0)),
        ("cell", 6) => {
            let x: u64 = parts[4].parse().ok()?;
            let y: u64 = parts[5].parse().ok()?;
            if x <= 511 && y <= 511 {
                Some(Order::actor(kind, subject_id, x, y))
            } else {
                None
            }
        }
        ("object", 5) => {
            let &target_id = obs.alias_to_id.get(parts[4])?;
            if target_id == subject_id {
                return None;
            }
            Some(Order::actor(kind, subject_id, target_id, 0))
        }
        _ => None,
    }
}
