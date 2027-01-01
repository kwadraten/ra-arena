//! Translate an authorized local rulebook plus per-seat rule disclosures.
//! Synthetic keys for types and objects live in disjoint spaces.
use super::*;
use crate::config::rules_layer::Book;
use crate::config::{self, get, yes, Ini};
use crate::wire::ra2yr::{ObjectTypeClass as Type, PrerequisiteGroups};

pub const NATIONS: [&str; 10] = [
    "Americans",
    "Alliance",
    "French",
    "Germans",
    "British",
    "Africans",
    "Arabs",
    "Confederation",
    "Russians",
    "YuriCountry",
];
pub const QUEUES: [&str; 6] = [
    "building", "defense", "infantry", "vehicle", "naval", "aircraft",
];
pub const OWN: u32 = 1;
pub const NEUTRAL: u32 = 30;

pub fn country(s: &str) -> i32 {
    NATIONS
        .iter()
        .position(|&c| s == c)
        .map_or(-1, |x| x as i32)
}
fn mask(s: &str, absent: i32) -> i32 {
    if s.is_empty() {
        return absent;
    }
    s.split(',')
        .filter_map(|n| match country(n.trim()) {
            -1 => None,
            i => Some(1i32 << i),
        })
        .fold(0, |a, b| a | b)
}
fn armor(s: &str) -> i32 {
    [
        "none",
        "flak",
        "plate",
        "light",
        "medium",
        "heavy",
        "wood",
        "steel",
        "concrete",
        "special_1",
        "special_2",
    ]
    .iter()
    .position(|t| s.eq_ignore_ascii_case(t))
    .unwrap_or(0) as i32
}
fn parts(s: &str) -> impl Iterator<Item = &str> {
    s.split(',').map(str::trim).filter(|v| !v.is_empty())
}
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub body: Vec<Pos>,
    pub w: i32,
    pub h: i32,
    pub adj: i32,
    pub provider: bool,
    pub naval: bool,
    pub refines: bool,
    pub exit: (i32, i32, i32),
}
impl Shape {
    pub fn cells(&self, at: Pos) -> impl Iterator<Item = Pos> + '_ {
        self.body.iter().map(move |&(x, y)| (at.0 + x, at.1 + y))
    }
    fn from_ini(r: &Ini, art: &Ini, id: &str) -> Self {
        let image = match get(r, id, "Image") {
            "" => id,
            s => s,
        };
        let (w, h) = get(art, image, "Foundation")
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?)))
            .filter(|(w, h)| (1..=32).contains(w) && (1..=32).contains(h))
            .unwrap_or((1, 1));
        let mut exit = parts(get(r, id, "ExitCoord")).map(|s| s.parse::<i32>().unwrap_or_default());
        Self {
            body: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).collect(),
            w,
            h,
            adj: get(r, id, "Adjacent")
                .parse::<i32>()
                .unwrap_or(2)
                .clamp(0, 32),
            provider: !matches!(
                get(r, id, "BaseNormal").to_ascii_lowercase().as_str(),
                "no" | "false" | "0"
            ),
            naval: yes(get(r, id, "Naval")),
            refines: yes(get(r, id, "Refinery")),
            exit: (
                exit.next().unwrap_or(0),
                exit.next().unwrap_or(0),
                exit.next().unwrap_or(0),
            ),
        }
    }
    fn disclosed(&mut self, row: &Value) {
        if let Some(a) = row["foundation"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 512 && a.len() % 2 == 0)
        {
            let points: Vec<_> = a
                .chunks_exact(2)
                .map(|xy| (int(&xy[0]), int(&xy[1])))
                .collect();
            if points
                .iter()
                .all(|&(x, y)| (-32..32).contains(&x) && (-32..32).contains(&y))
            {
                self.w = points.iter().map(|p| p.0).max().unwrap().max(0) + 1;
                self.h = points.iter().map(|p| p.1).max().unwrap().max(0) + 1;
                self.body = points;
            }
        }
        if let Some(n) = row["adjacent"].as_i64() {
            self.adj = n.clamp(0, 32) as i32;
        }
        if let Some(y) = row["baseProvider"].as_bool() {
            self.provider = y;
        }
    }
}

#[derive(Clone, Default)]
pub struct Model {
    pub ptr: u32,
    pub kind: i32,
    pub movement: i32,
    pub mineral: bool,
    pub max_hp: i32,
    pub infantry: bool,
    pub speed: i32,
    pub capacity: i32,
    pub crusher: bool,
    pub crushable: bool,
    pub psi: bool,
    pub rad: bool,
    pub fire_on_move: bool,
    pub gunner: bool,
    pub ifv_mode: i32,
    pub amphibious: bool,
    pub controller: bool,
    pub magnet: bool,
    pub capturable: bool,
    pub spyable: bool,
    pub can_c4: bool,
    pub grinding: bool,
    pub reactor: Option<(i32, i32)>,
    pub frames: i32,
    pub hits: [(i32, bool, bool); 2],
}
#[derive(Default)]
pub struct Catalog {
    pub value: [i32; 2],
    pub grants: HashMap<String, (u32, f64)>,
    pub types: Vec<Type>,
    pub groups: PrerequisiteGroups,
    pub names: HashMap<u32, String>,
    pub models: HashMap<String, Model>,
    pub shapes: HashMap<u32, Shape>,
    pub allowed: HashMap<u32, bool>,
    pub revision: u64,
}
impl Catalog {
    pub fn read(game: &Path) -> Result<Self> {
        let book = Book::load(game)?;
        let r = &book.rows;
        let art = config::ini(&game.join("../data/artmd.ini"))?;
        let mut types = Vec::new();
        let mut seq = [0i32; 41];
        let mut models = HashMap::new();
        let mut names = HashMap::new();
        let mut shapes = HashMap::new();
        let mut buildings = HashMap::<String, i32>::new();
        for (kind, code) in &book.types {
            let i = seq[*kind as usize];
            seq[*kind as usize] += 1;
            if models.contains_key(code) || code.is_empty() || code == "<none>" {
                continue;
            }
            let id = code.as_str();
            let prop = |key: &str| get(r, id, key);
            let flag = |key| yes(prop(key));
            let number = |key, d: i32| prop(key).parse::<i32>().unwrap_or(d);
            let ptr = 0x1_0000 + types.len() as u32;
            let category = match prop("BuildCat").to_ascii_lowercase().as_str() {
                "combat" => 5,
                "resource" => 2,
                "power" => 3,
                "infrastructure" => 4,
                _ if flag("IsBaseDefense") || flag("Wall") => 5,
                _ => 1,
            };
            let power = number("Power", 0).clamp(-100000, 100000);
            let strength = number("Strength", 1).clamp(1, 1_000_000);
            let cost = number("Cost", 0).clamp(0, 1_000_000);
            let ty = Type {
                name: prop("Name").into(),
                reg_id: id.into(),
                cost,
                soylent: number("Soylent", cost / 2),
                armor_type: armor(prop("Armor")),
                array_index: i,
                pointer_self: ptr,
                r#type: *kind,
                power_drain: (-power).max(0),
                power_bonus: power.max(0),
                required_houses: mask(prop("RequiredHouses"), -1),
                forbidden_houses: mask(prop("ForbiddenHouses"), -1),
                owner_flags: mask(prop("Owner"), -1) as u32,
                tech_level: number("TechLevel", -1),
                is_base_defense: flag("IsBaseDefense"),
                wall: flag("Wall"),
                build_category: category,
                build_limit: number("BuildLimit", i32::MAX),
                naval: flag("Naval"),
                requires_stolen_allied_tech: flag("RequiresStolenAlliedTech"),
                requires_stolen_soviet_tech: flag("RequiresStolenSovietTech"),
                requires_stolen_third_tech: flag("RequiresStolenThirdTech"),
                strength,
                ..Default::default()
            };
            if *kind == 7 {
                buildings.insert(code.clone(), i);
                shapes.insert(ptr, Shape::from_ini(r, &art, id));
            }
            let air = *kind == 3
                || flag("ConsideredAircraft")
                || flag("JumpJet")
                || matches!(prop("MovementZone"), "Fly" | "FlyAvoidsTrees")
                || matches!(prop("SpeedType"), "Winged");
            let movement = if *kind == 7 {
                0
            } else if air {
                3
            } else if ty.naval {
                2
            } else {
                1
            };
            let weapon = |k| {
                let w = prop(k);
                let p = get(r, w, "Projectile");
                let cells = get(r, w, "Range")
                    .parse::<f64>()
                    .unwrap_or(0.)
                    .clamp(0., 256.);
                let ag = !matches!(
                    get(r, p, "AG").to_ascii_lowercase().as_str(),
                    "no" | "0" | "false"
                );
                ((cells * 256.).round() as i32, ag, yes(get(r, p, "AA")))
            };
            let model = Model {
                ptr,
                kind: match *kind {
                    7 => 6,
                    16 => 15,
                    3 => 2,
                    _ => 1,
                },
                movement,
                max_hp: strength,
                infantry: *kind == 16,
                mineral: flag("Harvester")
                    || flag("Weeder")
                    || flag("Enslaves")
                    || matches!(id, "HARV" | "CMIN" | "SMIN"),
                capacity: number("Storage", 0).max(0),
                speed: number("Speed", 0).clamp(0, 300),
                crusher: flag("Crusher"),
                crushable: flag("Crushable") || (*kind == 16 && prop("Crushable").is_empty()),
                psi: flag("ImmuneToPsionics"),
                rad: flag("ImmuneToRadiation"),
                fire_on_move: flag("OpportunityFire"),
                gunner: flag("Gunner"),
                ifv_mode: number("IFVMode", 0).clamp(0, 63),
                amphibious: matches!(
                    prop("MovementZone"),
                    "Amphibious"
                        | "AmphibiousDestroyer"
                        | "AmphibiousCrusher"
                        | "Hover"
                        | "AmphibiousDestroyerCrusher"
                ) || matches!(prop("SpeedType"), "Hover" | "Amphibious"),
                controller: ["Primary", "Secondary"]
                    .iter()
                    .any(|k| yes(get(r, get(r, prop(k), "Warhead"), "MindControl"))),
                magnet: ["Primary", "Secondary"]
                    .iter()
                    .any(|k| yes(get(r, get(r, prop(k), "Warhead"), "IsLocomotor"))),
                capturable: flag("Capturable") && !flag("BridgeRepairHut"),
                spyable: flag("Spyable") && !flag("BridgeRepairHut"),
                can_c4: prop("CanC4").is_empty() || flag("CanC4"),
                grinding: flag("Grinding"),
                reactor: if *kind == 7
                    && flag("InfantryAbsorb")
                    && number("ExtraPower", 0) > 0
                    && number("Passengers", 0) > 0
                {
                    Some((
                        number("Passengers", 0).clamp(1, 128),
                        number("ExtraPower", 0),
                    ))
                } else {
                    None
                },

                frames: (cost * 63 / 100).max(1),
                hits: [weapon("Primary"), weapon("Secondary")],
            };
            names.insert(ptr, code.clone());
            models.insert(code.clone(), model);
            types.push(ty);
        }
        let group = |k| {
            parts(get(r, "General", k))
                .filter_map(|id| buildings.get(id).copied())
                .collect::<Vec<_>>()
        };
        let groups = PrerequisiteGroups {
            power: group("PrerequisitePower"),
            factory: group("PrerequisiteFactory"),
            barracks: group("PrerequisiteBarracks"),
            radar: group("PrerequisiteRadar"),
            tech: group("PrerequisiteTech"),
            proc: group("PrerequisiteProc"),
        };
        for t in &mut types {
            t.prerequisites = parts(get(r, &t.reg_id, "Prerequisite"))
                .map(|s| match s.to_ascii_uppercase().as_str() {
                    "POWER" => -1,
                    "FACTORY" => -2,
                    "BARRACKS" => -3,
                    "RADAR" => -4,
                    "TECH" => -5,
                    "PROC" => -6,
                    _ => buildings.get(s).copied().unwrap_or(-99),
                })
                .collect();
        }
        ensure!(
            !types.is_empty() && !buildings.is_empty() && types.len() < 8192,
            "incomplete or oversized type book"
        );
        let worth = |name| {
            config::get(r, name, "Value")
                .parse::<i32>()
                .unwrap_or(0)
                .clamp(0, 100000)
        };
        let value = [worth("Riparius"), worth("Cruentus")];
        // The stock controller chooses targets using the same NUKE,
        // Lightning, Dominator, mutation and Iron Team radius definitions.
        let settings = config::ini(&game.join("SuperWeapons.ini"))?;
        let grants = super::services::grants(r, &settings);
        Ok(Self {
            value,
            grants,
            types,
            names,
            models,
            shapes,
            groups,
            allowed: HashMap::new(),
            revision: 1,
        })
    }
    // Map overrides in the public Atlas v1 layer. Apply only to stock types.
    // The player's live matchInfo (below) always wins over these boot defaults.
    pub fn load_layer(&mut self, layer: &Value) -> Result<()> {
        if layer.is_null() {
            return Ok(());
        }
        for (name, section) in layer.as_object().context("map layer")? {
            let Some(m) = self.models.get(name) else {
                continue;
            };
            let t = &mut self.types[(m.ptr - 0x1_0000) as usize];
            for (key, entry) in section.as_object().context("map type")? {
                let parse = || {
                    entry
                        .as_str()
                        .context("invalid map value")?
                        .split(';')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .parse::<i32>()
                        .with_context(|| format!("bad {name}.{key}"))
                };
                match key.to_ascii_lowercase().as_str() {
                    "techlevel" => t.tech_level = parse()?.clamp(-1, 100),
                    "cost" => t.cost = parse()?.clamp(0, 1_000_000),
                    "buildlimit" => t.build_limit = parse()?.max(i32::MIN + 1),
                    "power" => {
                        let power = parse()?.clamp(-100000, 100000);
                        t.power_bonus = power.max(0);
                        t.power_drain = (-power).max(0);
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
    pub fn update(&mut self, d: &Value) {
        for entry in array(&d["matchInfo"], "typeRules") {
            let Some(m) = self.models.get_mut(string(&entry["code"])) else {
                continue;
            };
            if let Some(v) = entry["buildFrames"].as_i64() {
                m.frames = v.clamp(1, 1000000) as i32;
            }
            if let Some(v) = entry["speed"].as_i64() {
                m.speed = v.clamp(0, 300) as i32;
            }
            for (i, key) in ["primaryRange", "secondaryRange"].into_iter().enumerate() {
                if let Some(n) = entry[key].as_i64() {
                    m.hits[i].0 = n.clamp(0, 65536) as i32;
                }
            }
            if let Some(sh) = self.shapes.get_mut(&m.ptr) {
                let old = sh.clone();
                sh.disclosed(entry);
                if *sh != old {
                    self.revision += 1;
                }
            }
            let t = &mut self.types[(m.ptr - 0x1_0000) as usize];
            if let Some(price) = entry["price"].as_i64() {
                t.cost = price.clamp(0, 1000000) as i32
            }
            if let Some(level) = entry["techLevel"].as_i64() {
                t.tech_level = level.clamp(-1, 100) as i32
            }
            if let Some(cap) = entry["buildLimit"].as_i64() {
                t.build_limit = cap.clamp(i32::MIN as i64 + 1, i32::MAX as i64) as i32;
            }
            if let Some(power) = entry["power"].as_i64() {
                t.power_bonus = power.clamp(0, 100000) as i32;
                t.power_drain = (-power.clamp(-100000, 0)) as i32;
            }
            match string(&entry["access"]) {
                "banned" => {
                    self.allowed.insert(m.ptr, false);
                }
                "allowed" => {
                    self.allowed.insert(m.ptr, true);
                }
                _ => {}
            }
        }
    }
    pub fn name(&self, ptr: u32) -> &str {
        self.names.get(&ptr).map(String::as_str).unwrap_or("")
    }
    pub fn model(&self, ptr: u32) -> Option<&Model> {
        self.models.get(self.name(ptr))
    }
    pub fn utilities<'a>(
        &'a self,
        d: &'a Value,
    ) -> impl Iterator<Item = (&'a str, crate::special::Super)> + 'a {
        array(d, "superweapons")
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                if v["target"] != "cell" {
                    return None;
                }
                let name = string(&v["type"]);
                let &(kind, radius) = self.grants.get(name)?;
                Some((
                    name,
                    crate::special::Super {
                        seat: OWN as i32,
                        index: 1 + i as u32,
                        kind,
                        ready: true,
                        radius,
                    },
                ))
            })
    }
    pub fn charged_and_charging(&self, d: &Value) -> Vec<crate::special::Super> {
        let mut rows = self
            .utilities(d)
            .filter(|(_, s)| s.kind != 10)
            .map(|(_, s)| s)
            .collect::<Vec<_>>();
        for (i, v) in array(d, "superweaponTimers").iter().enumerate() {
            let name = string(&v["type"]);
            let Some(&(kind, radius)) = self.grants.get(name) else {
                continue;
            };
            if kind == 10 || rows.iter().any(|row| row.kind == kind) {
                continue;
            }
            rows.push(crate::special::Super {
                seat: OWN as i32,
                index: 0x1000 + i as u32,
                kind,
                radius,
                ready: false,
            });
        }
        rows
    }
    pub fn template(&self, ptr: u32) -> Option<&Type> {
        self.types.get(ptr.checked_sub(0x1_0000)? as usize)
    }
}
