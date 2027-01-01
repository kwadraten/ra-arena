// Both the game launcher and the AI use this reader. Excel is the sole
// runtime source. In particular a task's position comes from its column,
// never from a sorted map of task ids or the order of its parameters.
use super::{get, Ini};
use anyhow::{bail, ensure, Context, Result};
use calamine::{open_workbook, Data, Reader, Xlsx};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    time::SystemTime,
};

pub const MANEUVER: &str = "Maneuver.xlsx";
pub const SPECIAL: &str = "SpecialTasks.xlsx";
pub const TIERS: [&str; 3] = ["Hard", "Normal", "Easy"];
pub const BOOKS: [&str; 7] = ["ModeSelect.xlsx", "DevMode.xlsx", "UnitScore.xlsx",
    "CounterProduction.xlsx", MANEUVER, SPECIAL, DEFENSE];

pub fn variant(book: &str, tier: &str) -> String {
    format!("{}_{tier}.xlsx", book.trim_end_matches(".xlsx"))
}
pub fn is_book(path: &Path, book: &str) -> bool {
    path.ends_with(book) || TIERS.iter().any(|t| path.ends_with(variant(book,t)))
}
pub fn lobby_tier(spawn: &Ini, index: i32) -> Option<usize> {
    if !(0..24).contains(&index) { return None; }
    let slot = format!("Multi{}", index + 1);
    let level = get(spawn, "HouseHandicaps", &slot).parse::<usize>().ok()?;
    (level < TIERS.len()).then_some(level)
}
type Pages = Vec<(String, Vec<Vec<String>>)>;

fn pages(path: &Path) -> Result<Pages> {
    let mut book: Xlsx<_> = open_workbook(path).with_context(|| path.display().to_string())?;
    let mut pages = Vec::new();
    for name in book.sheet_names() {
        ensure!(
            !name.trim().is_empty()
                && name.trim() == name
                && !name.contains(['[', ']', '\r', '\n', ';', '=']),
            "invalid sheet {name}"
        );
        let formulas = book.worksheet_formula(&name)?;
        ensure!(
            !formulas.rows().flatten().any(|x| !x.is_empty()),
            "{name}: use literal values instead of formulas"
        );
        let range = book.worksheet_range(&name)?;
        let mut rows = Vec::new();
        for (i, row) in range.rows().enumerate() {
            let mut cells = Vec::new();
            for (j, v) in row.iter().enumerate() {
                let text = match v {
                    Data::Empty => String::new(),
                    Data::String(s) => s.trim().to_owned(),
                    Data::Float(n) if n.is_finite() => n.to_string(),
                    Data::Int(n) => n.to_string(),
                    Data::Bool(b) => {
                        if *b {
                            "yes".into()
                        } else {
                            "no".into()
                        }
                    }
                    _ => bail!(
                        "{name} row {} col {}: expected number or text",
                        i + 1,
                        j + 1
                    ),
                };
                cells.push(text);
            }
            if cells.iter().any(|x| !x.is_empty()) {
                rows.push(cells);
            }
        }
        let header = rows
            .first()
            .with_context(|| format!("{name}: empty sheet"))?;
        let mut seen = HashSet::new();
        for (j, h) in header.iter().enumerate() {
            if h.is_empty() {
                ensure!(
                    rows.iter().all(|r| r[j].is_empty()),
                    "{name}: column {} needs a header",
                    j + 1
                );
            } else {
                ensure!(seen.insert(h), "{name}: duplicate header {h}");
            }
        }
        pages.push((name, rows));
    }
    Ok(pages)
}
fn column(h: &[String], n: &str, sheet: &str) -> Result<usize> {
    h.iter()
        .position(|v| v == n)
        .with_context(|| format!("{sheet}: missing column {n}"))
}

type Row = BTreeMap<String, String>;
fn settings(sheet: &str, rows: &[Vec<String>]) -> Result<Row> {
    let key = column(&rows[0], "Key", sheet)?;
    let value = column(&rows[0], "Value", sheet)?;
    let mut row = Row::new();
    for cells in &rows[1..] {
        let (k, v) = (&cells[key], &cells[value]);
        if k.is_empty() && v.is_empty() {
            continue;
        }
        ensure!(
            !k.is_empty() && !v.is_empty(),
            "{sheet}: missing key or value {k}"
        );
        ensure!(
            row.insert(k.clone(), v.clone()).is_none(),
            "{sheet}: duplicate {k}"
        );
    }
    Ok(row)
}

pub fn maneuver(path: &Path) -> Result<Ini> {
    let mut table = Ini::new();
    let mut keys = BTreeMap::new();
    let mut overrides = Vec::new();
    for (name, rows) in pages(path)? {
        if name == "Maneuver" {
            table.insert(name.clone(), settings(&name, &rows)?);
            continue;
        }
        let h = &rows[0];
        let id = column(h, "ID", &name)?;
        let role = column(h, "Role", &name)?;
        let min = column(h, "MinCount", &name)?;
        let nest = h.iter().position(|k| k == "NestRole");
        let mut row = Row::new();
        let mut order = Vec::new();
        for cells in &rows[1..] {
            let (reg, role, n) = (&cells[id], &cells[role], &cells[min]);
            let alt = nest.map_or("", |i| cells[i].as_str());
            if reg.is_empty() && role.is_empty() && n.is_empty() && alt.is_empty() {
                continue;
            }
            ensure!(
                !reg.is_empty() && !reg.contains(['\n', '\r']) && !role.contains(','),
                "{name}: invalid ID or Role {reg}"
            );
            let role = if role.is_empty() {
                "DUMMY"
            } else {
                role.as_str()
            };
            let value = if n.is_empty() {
                role.to_owned()
            } else {
                format!("{role},{n}")
            };
            let key = reg.to_uppercase();
            if !alt.is_empty() {
                let alt = alt.to_uppercase();
                ensure!(ROLES.split_whitespace().any(|s| s == alt),
                    "{name}: invalid NestRole {reg}={alt}");
                overrides.push((name.clone(), key.clone(), alt));
            }
            ensure!(
                row.insert(key.clone(), value).is_none(),
                "{name}: duplicate unit {reg}"
            );
            order.push(key);
        }
        table.insert(name.clone(), row);
        keys.insert(name, order);
    }
    ensure!(table.contains_key("Maneuver"), "Maneuver sheet missing");
    let mut table = validate_policy(table, keys)?;
    // Compile the two complete assignments once. Both borrow the same
    // validated minimum, even for numbers too large for a machine integer.
    for (sheet, id, mut alt) in overrides {
        let line = table.get_mut(&sheet).unwrap().get_mut(&id).unwrap();
        if let Some(pos) = line.find(',') {
            alt.push_str(&line[pos..]);
        }
        line.push('|');
        line.push_str(&alt);
    }
    Ok(table)
}

pub fn assignment(line: &str, together: bool) -> &str {
    match line.split_once('|') {
        Some((base, nest)) => if together { nest } else { base },
        None => line,
    }
}

pub fn tasks(path: &Path) -> Result<(Ini, Vec<String>)> {
    let mut table = Ini::new();
    let mut sequence = Vec::new();
    for (name, rows) in pages(path)? {
        if name == "Settings" {
            table.insert(name.clone(), settings(&name, &rows)?);
            sequence.push(name);
            continue;
        }
        let h = &rows[0];
        let key = column(h, "Key", &name)?;
        let mut fields = HashSet::new();
        for r in &rows[1..] {
            ensure!(
                !r[key].is_empty() && fields.insert(&r[key]),
                "{name}: empty or duplicate key {}",
                r[key]
            );
        }
        for (j, task) in h.iter().enumerate() {
            if j == key || task == "说明" || task.is_empty() {
                continue;
            }
            let full = format!("{name}.{task}");
            let mut row = Row::new();
            for r in &rows[1..] {
                // A missing parameter and an explicit numeric zero have
                // different meanings. Name is the display label only.
                if r[key] != "Name" && !r[j].is_empty() {
                    row.insert(r[key].clone(), r[j].clone());
                }
            }
            ensure!(row.contains_key("Action"), "{full}: missing Action");
            ensure!(
                table.insert(full.clone(), row).is_none(),
                "duplicate task {full}"
            );
            sequence.push(full);
        }
    }
    ensure!(table.contains_key("Settings"), "Settings sheet missing");
    Ok((table, sequence))
}

// The 32-bit DLL needs two radiation values and the magnetic release policy.
// Write a private snapshot before starting the game, also on multiplayer
// peers without a bot. A partial Excel save must not replace a good snapshot.
pub struct NativeSnapshot {
    files: Vec<NativeFile>,
    aliases: Ini,
    countries: super::rules_layer::Countries,
}
struct NativeFile {
    tier: Option<&'static str>,
    stamp: Option<(bool,SystemTime,u64)>,
    previous: String,
}
fn stamp(path: &Path) -> Result<(SystemTime, u64)> {
    let m = fs::metadata(path)?;
    Ok((m.modified()?, m.len()))
}
fn native_text(table: &Ini, aliases:&Ini) -> String {
    let mut text = String::from("[Maneuver]\r\n");
    for key in ["RadiationStep", "RadiationAvoidRadius"] {
        text.push_str(&format!("{key}={}\r\n", get(table, "Maneuver", key)));
    }
    for (name, roles) in table {
        if name == "Maneuver" {
            continue;
        }
        let mut header=false;
        // Write TELE first for legacy readers. An unaliased MOD vehicle
        // can also mount an IsLocomotor weapon. Include explicit overrides
        // of Default even when they disable the release policy.
        for (id,role) in roles.get_key_value("TELE").into_iter()
            .chain(roles.iter().filter(|(id,_)|id.as_str()!="TELE")){
            let base=assignment(role,false).split(',').next().unwrap_or("");
            let nest=assignment(role,true).split(',').next().unwrap_or("");
            let enabled=|r:&str|matches!(r,"YURITANK"|"NESTMOV");
            if id!="TELE" && get(aliases,"Aliases",id)!="TELE" &&
                !enabled(base) && !enabled(nest) && get(table,"Default",id).is_empty(){continue}
            if !header{text.push_str(&format!("[{name}]\r\n"));header=true;}
            let value=match (enabled(base),enabled(nest)){
                (false,true)=>"NEST_ONLY", (true,false)=>"SOLO_ONLY", _=>base,
            };
            text.push_str(&format!("{id}={value}\r\n"));
        }
    }
    text
}
impl NativeSnapshot {
    pub fn start(game: &Path) -> Result<Self> {
        let spawn=super::ini(&game.join("spawn.ini")).unwrap_or_default();
        let mut files=vec![NativeFile{tier:None,stamp:None,previous:String::new()}];
        for (i,tier) in TIERS.into_iter().enumerate() {
            if (0..24).any(|n|lobby_tier(&spawn,n)==Some(i)) {
                files.push(NativeFile{tier:Some(tier),stamp:None,previous:String::new()});
            }
        }
        let mut instance=Self {
            files,
            aliases: if game.join("UnitRoles.ini").is_file(){super::ini(&game.join("UnitRoles.ini"))?}else{Ini::new()},
            countries: super::rules_layer::Book::load(game)
                .map(|b|super::rules_layer::Countries::layer(&b.nations)).unwrap_or_default(),
        };
        instance.refresh(game)?;
        Ok(instance)
    }
    pub fn refresh(&mut self, game: &Path) -> Result<()> {
        let mut result=Ok(());
        for file in &mut self.files {
            if let Err(e)=file.refresh(game,&self.aliases,&self.countries){result=Err(e);}
        }
        result
    }
}
impl NativeFile {
    fn refresh(&mut self,game:&Path,aliases:&Ini,countries:&super::rules_layer::Countries)->Result<()> {
        let output=self.tier.map_or_else(||MANEUVER.to_owned(),|t|variant(MANEUVER,t));
        let mut path=game.join(&output);
        let custom=self.tier.is_some() && path.try_exists()?;
        if !custom {path=game.join(MANEUVER);}
        let (time,len)=stamp(&path)?;
        if self.stamp==Some((custom,time,len)){return Ok(())}
        let mut table=maneuver(&path)?;
        // The engine looks up the owning country directly. Only inherit
        // its side when it has no country sheet, then try Default in the DLL.
        for (country,side) in &countries.names {
            if table.contains_key(country){continue}
            if let Some(section)=side.as_ref().and_then(|s|table.get(s)).cloned(){
                table.insert(country.clone(),section);
            }
        }
        let text=native_text(&table,aliases);
        ensure!((time,len)==stamp(&path)?,"{} changed while reading",path.display());
        if text!=self.previous {
            let dir=game.join("Client/RA2AI");
            fs::create_dir_all(&dir)?;
            let dst=dir.join(output).with_extension("native");
            let tmp=dst.with_extension(format!("{}.tmp",std::process::id()));
            fs::write(&tmp,text.as_bytes())?;
            if let Err(e)=fs::rename(&tmp,dst){let _=fs::remove_file(tmp);return Err(e.into())}
            self.previous=text;
        }
        self.stamp=Some((custom,time,len));
        Ok(())
    }
}

pub const DEFENSE: &str = "Defense.xlsx";

// Keep the full registration (including the trailing * of a reserve).
// Lookup order is by sheet scope, then by the original row order in that scope.
pub fn defense(path: &Path) -> Result<(Ini, Vec<String>)> {
    let mut table = Ini::new();
    let mut sequence = Vec::new();
    for (name, rows) in pages(path)? {
        if name == "Settings" {
            table.insert(name.clone(), settings(&name, &rows)?);
            sequence.push(name);
            continue;
        }
        let h = &rows[0];
        let id = column(h, "ID", &name)?;
        column(h, "Base", &name)?;
        for cells in &rows[1..] {
            let reg = &cells[id];
            let mut row = Row::new();
            for (key, value) in h.iter().zip(cells) {
                if !matches!(key.as_str(), "" | "ID" | "Name" | "说明") && !value.is_empty() {
                    row.insert(key.clone(), value.clone());
                }
            }
            if reg.is_empty() && row.is_empty() {
                continue;
            }
            ensure!(
                !reg.trim_end_matches('*').is_empty(),
                "{name}: missing defense ID"
            );
            let full = format!("{name}.{reg}");
            ensure!(
                table.insert(full.clone(), row).is_none(),
                "duplicate defense {full}"
            );
            sequence.push(full);
        }
    }
    ensure!(table.contains_key("Settings"), "Settings sheet missing");
    Ok((table, sequence))
}

// Defaults and accepted roles from ManeuverConfig.Settings.
const ROLES:&str="DUMMY T1TANK JJ DOGTANK SPIDER MEIQIU1 MEIQIU2 FUSHE HAIXIE T1NAVI YOUYU WUWEI WUZHI HUANGGUA NONE COUNTER_AA YURITANK SHOUREN LEIMING GANKDESO GI YAOKONG HAITUN YAOSAI MCVMOV DESOHTKMOV SNIPEFVMOV FRMOV FRYAOKONG FRYAOSAI FTRMOV NESTMOV NESTDOGMOV";
const NUMERIC: &[(&str, f64)] = &[
    ("BaseRadius", 6.0),
    ("EncounterRadius", 12.0),
    ("EncounterRecheckFrames", 12.0),
    ("ReinforcementRadius", 12.0),
    ("EncounterReleaseRadius", 22.0),
    ("EncounterReleaseFrames", 150.0),
    ("RetreatDistance", 8.0),
    ("SortieRetreatDistance", 16.0),
    ("AvoidMargin", 3.0),
    ("GuardRadius", 6.0),
    ("FollowDistance", 3.0),
    ("ScreenDistance", 2.0),
    ("DogScreenDistance", 1.0),
    ("SpiderStandoff", 10.0),
    ("SpiderPatrolRadius", 14.0),
    ("RadiationAvoidRadius", 30.0),
    ("RadiationBuildingDistance", 68.0),
    ("RadiationStep", 0.5),
    ("FlankDistance", 8.0),
    ("FieldDistance", 68.0),
    ("TankPressureDistance", 68.0),
    ("RadiationMoveCost", 12.0),
    ("RadiationInfantryMoveCost", 24.0),
    ("TowerMoveCost", 8.0),
    ("DetourRatio", 2.0),
    ("DetourExtra", 40.0),
    ("AirInterceptLeadFrames", 30.0),
    ("AirDefenseValueRatio", 0.25),
    ("HelicopterMoveDistance", 16.0),
    ("OrderRefreshFrames", 90.0),
    ("AssemblyRadius", 5.0),
    ("FormationRadius", 8.0),
    ("FormationTriggerMargin", 6.0),
    ("FormationWaitFrames", 90.0),
    ("FormationCooldownFrames", 180.0),
    ("TankFormationMinUnits", 5.0),
    ("TankSupportWaitFrames", 45.0),
    ("LogIntervalFrames", 300.0),
    ("DirectionSupport", 12.0),
];
const SWITCHES: &[(&str, bool)] = &[
    ("Enabled", true),
    ("UseDirections", false),
    ("DirectionCannons", false),
    ("StageJumpjets", false),
];

// Match int() on the isolated reference, including its decimal digit
// limit. Keep the canonical digits so that large valid values stay exact.
pub(crate) fn sortie_minimum(text: &str) -> Result<String> {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let mut digits = String::new();
    let mut after_digit = false;
    for c in body.chars() {
        if c == '_' && after_digit {
            after_digit = false;
            continue;
        }
        let n = crate::config::decimal_digit(c).context("invalid sortie minimum")?;
        ensure!(digits.len() < 4300, "too many digits in sortie minimum");
        digits.push((b'0' + n as u8) as char);
        after_digit = true;
    }
    ensure!(after_digit, "missing digit in sortie minimum");
    let n = digits.trim_start_matches('0');
    ensure!(
        n.is_empty() || !text.starts_with('-'),
        "negative sortie minimum"
    );
    Ok(if n.is_empty() { "0".into() } else { n.into() })
}

pub(crate) fn validate_policy(mut data: Ini, keys: BTreeMap<String, Vec<String>>) -> Result<Ini> {
    let options = data.entry("Maneuver".into()).or_default();
    for &(key, default) in SWITCHES {
        let entry = options
            .entry(key.to_owned())
            .or_insert_with(|| default.to_string());
        ensure!(
            matches!(
                entry.to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on" | "false" | "no" | "off" | "0"
            ),
            "invalid switch {key}"
        );
    }
    for &(key, default) in NUMERIC {
        let value = options
            .entry(key.to_owned())
            .or_insert_with(|| default.to_string());
        let n = crate::config::config_float(value)?;
        // Downstream consumers use Rust's standard float parser.
        if !value.is_ascii() || value.contains('_') || value.trim() != value {
            *value = n.to_string();
        }
        ensure!(n > 0. && n <= 10000., "invalid {key}={value}");
    }
    ensure!(
        options["EncounterReleaseRadius"].parse::<f64>()? > options["EncounterRadius"].parse()?,
        "EncounterReleaseRadius must exceed EncounterRadius"
    );
    for (name, row) in data.iter_mut().filter(|(s, _)| s.as_str() != "Maneuver") {
        let original = std::mem::take(row);
        for reg in &keys[name] {
            let rule = &original[reg];
            let mut pieces = rule.split(',').map(str::trim);
            let role = pieces.next().unwrap().to_uppercase();
            let min = pieces.next().map(sortie_minimum).transpose()?;
            ensure!(
                ROLES.split_whitespace().any(|x| x == role) && pieces.next().is_none(),
                "invalid assignment {name}/{reg}={rule}"
            );
            row.insert(
                reg.to_uppercase(),
                if let Some(n) = min {
                    format!("{role},{n}")
                } else {
                    role
                },
            );
        }
    }
    Ok(data)
}
