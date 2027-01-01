use anyhow::{ensure, Context, Result};
use calamine::{open_workbook, Reader, Xlsx};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
};

#[path = "policy_books.rs"]
pub mod policy_books;
#[path="rules_layer.rs"] pub mod rules_layer;

pub type Ini = BTreeMap<String, BTreeMap<String, String>>;
pub fn ini(path: &Path) -> Result<Ini> {
    parse_ini(path, |_,_| {})
}
fn parse_ini(path: &Path, mut first: impl FnMut(&str, &str)) -> Result<Ini> {
    let raw = fs::read(path).with_context(|| path.display().to_string())?;
    let text = std::str::from_utf8(&raw)
        .map(|s| s.to_owned())
        .unwrap_or_else(|_| encoding_rs::GBK.decode(&raw).0.into_owned());
    let mut cfg = Ini::new();
    let mut name = String::new();
    for l in text.trim_start_matches('\u{feff}').lines() {
        let l = l.trim();
        if l.starts_with(';') || l.is_empty() {
            continue;
        }
        if l.starts_with('[') {
            if let Some((a, _)) = l.split_once(']') {
                name = a[1..].trim().to_string()
            }
            continue;
        }
        if let Some((a, b)) = l.split_once('=') {
            let b = if a.trim() == "Bonus" {
                b
            } else {
                b.split(';').next().unwrap_or("")
            };
            let section=cfg.entry(name.clone()).or_default();
            if section.insert(a.trim().to_string(),b.trim().to_string()).is_none() {
                first(&name,a.trim());
            }
        }
    }
    Ok(cfg)
}
pub fn get<'a>(c: &'a Ini, s: &str, key: &str) -> &'a str {
    c.get(s)
        .and_then(|r| r.get(key))
        .map(|x| x.as_str())
        .unwrap_or("")
}
pub fn yes(a: &str) -> bool {
    matches!(a.to_ascii_lowercase().as_str(), "yes" | "true" | "1" | "on")
}
// NexGen.ini is shared by several consumers. A bad role group must not
// suppress a valid change to the naval order, or the other way around.
fn placement_names(table:&Ini,rules:&Ini)->Option<[String;3]>{
    let mut assigned=BTreeMap::new();
    let mut out:[Vec<String>;3]=Default::default();
    for (i,key) in ROLE_KEYS.iter().enumerate(){
        for reg in get(table,"BuildingPlacement",key).split(',').map(str::trim).filter(|s|!s.is_empty()){
            let reg=reg.to_uppercase();
            let display=get(rules,&reg,"Name").trim();
            if display.is_empty()||assigned.insert(display,i).is_some_and(|prev|prev!=i){return None}
            if !out[i].contains(&reg){out[i].push(reg);}
        }
    }
    // Python stores overrides by display name. Include other registrations
    // of the same building without looking up display names per candidate.
    if !assigned.is_empty(){
        for (reg,row) in rules{
            if let Some(i)=row.get("Name").and_then(|v|assigned.get(v.trim())){
                if !out[*i].contains(reg){out[*i].push(reg.clone())}
            }
        }
    }
    Some(out.map(|items|items.join(",")))
}
const ROLE_KEYS:[&str;3]=["ExtendBuildings","OreBuildings","CenterBuildings"];
fn publish_nexgen(mut next:Ini,rules:&Ini,prior:&Ini)->Ini{
    let section="BuildingPlacement";
    let mode="NavalPlacementMode";
    let order=match next.get(section).and_then(|s|s.get(mode)){
        None=>"NearestSelf",
        Some(s) if s.trim().eq_ignore_ascii_case("NearestSelf")=>"NearestSelf",
        Some(s) if s.trim().eq_ignore_ascii_case("FarthestSelf")=>"FarthestSelf",
        _ if get(prior,section,mode).eq_ignore_ascii_case("FarthestSelf")=>"FarthestSelf",
        _=>"NearestSelf",
    };
    let names=placement_names(&next,rules).unwrap_or_else(||ROLE_KEYS.map(|key|get(prior,section,key).to_owned()));
    let row=next.entry(section.into()).or_default();
    row.insert(mode.into(),order.into());
    for (key,text) in ROLE_KEYS.into_iter().zip(names){row.insert(key.into(),text);}
    let value=|section:&str,key:&str,default:&str|{
        next.get(section).and_then(|s|s.get(key)).map_or(default,String::as_str).split('；').next().unwrap_or("").trim().to_owned()
    };
    let sell=yes(&value("SellMechanism","SellRedundantRefineries","no"));
    let enabled=yes(&value("AICoordination","Enabled","no"));
    let ratio=if !enabled{0.0}else{
        config_float(&value("AICoordination","Ratio","1")).ok().filter(|r|(0.0..=1.0).contains(r))
            .or_else(||config_float(get(prior,"AICoordination","Ratio")).ok()).unwrap_or(0.0)
    };
    next.entry("SellMechanism".into()).or_default().insert("SellRedundantRefineries".into(),sell.to_string());
    let coordination=next.entry("AICoordination".into()).or_default();
    coordination.insert("Enabled".into(),enabled.to_string());
    coordination.insert("Ratio".into(),ratio.to_string());
    next
}
pub(crate) fn nexgen(path:&Path,rules:&Ini,prior:&Ini)->Result<Ini>{
    let raw=fs::read(path)?;
    let text=if raw.starts_with(&[0xff,0xfe])||raw.starts_with(&[0xfe,0xff]){
        ensure!(raw.len()%2==0,"incomplete UTF-16 INI");
        let unit=if raw[0]==0xff{u16::from_le_bytes}else{u16::from_be_bytes};
        let units=raw[2..].chunks_exact(2).map(|x|unit([x[0],x[1]])).collect::<Vec<_>>();
        String::from_utf16(&units)?
    }else{
        std::str::from_utf8(&raw).map(str::to_owned).unwrap_or_else(|_|encoding_rs::GBK.decode(&raw).0.into_owned())
    };
    let mut table=Ini::new();
    let mut section=None;
    for raw in text.trim_start_matches('\u{feff}').split(['\r','\n']){
        let line=raw.trim();
        if line.is_empty()||line.starts_with(';'){continue}
        if let Some((name,_))=line.strip_prefix('[').and_then(|s|s.split_once(']')){
            section=Some(name.trim());
        }else if let (Some(name),Some((key,val)))=(section,line.split_once('=')){
            if !key.trim().is_empty(){
                table.entry(name.into()).or_default().insert(key.trim().into(),val.split(';').next().unwrap_or("").trim().into());
            }
        }
    }
    Ok(publish_nexgen(table,rules,prior))
}

#[test]
fn nx26_independent_live_groups(){
    let mut rules=Ini::new();
    for (k,name) in [("ONE","A"),("TWO","B"),("ALIAS","A")]{
        rules.entry(k.into()).or_default().insert("Name".into(),name.into());
    }
    let section="BuildingPlacement";
    let mode="NavalPlacementMode";
    let mut x=Ini::new();
    let row=x.entry(section.into()).or_default();
    row.insert(mode.into(),"farTHESTSelf".into());
    row.insert("ExtendBuildings".into()," one , ONE".into());
    let coord=x.entry("AICoordination".into()).or_default();
    coord.insert("Enabled".into(),"yes；ok".into());
    coord.insert("Ratio".into(),"０.５；ok".into());
    let first=publish_nexgen(x.clone(),&rules,&Ini::new());
    assert_eq!(get(&first,section,mode),"FarthestSelf");
    assert_eq!(get(&first,section,"ExtendBuildings"),"ONE,ALIAS");
    assert_eq!(get(&first,"AICoordination","Ratio"),"0.5");
    x.get_mut(section).unwrap().insert("OreBuildings".into(),"alias".into());
    x.get_mut(section).unwrap().insert(mode.into(),"nearestself".into());
    x.get_mut("AICoordination").unwrap().insert("Ratio".into(),"inf".into());
    let second=publish_nexgen(x.clone(),&rules,&first);
    assert_eq!(get(&second,section,mode),"NearestSelf");
    assert_eq!(get(&second,section,"OreBuildings"),"");
    assert_eq!(get(&second,"AICoordination","Ratio"),"0.5");
    x.get_mut(section).unwrap().insert("OreBuildings".into(),"TWO".into());
    x.get_mut(section).unwrap().insert(mode.into(),"".into());
    let invalid=publish_nexgen(x,&rules,&first);
    assert_eq!(get(&invalid,section,mode),"FarthestSelf");
    assert_eq!(get(&invalid,section,"OreBuildings"),"TWO");
    let missing=publish_nexgen(Ini::new(),&rules,&first);
    assert_eq!(get(&missing,section,mode),"NearestSelf");
    assert_eq!(get(&missing,section,"ExtendBuildings"),"");
    assert_eq!(get(&missing,"AICoordination","Ratio"),"0");
}
pub type Data = indexmap::IndexMap<String, Vec<Vec<String>>>;
fn load(path:&Path)->Result<Data>{read_sheets(path,|_|true)}

const SEA_KEYS:[(&str,&str);6]=[
    ("ConnectionDistance","20"),("EnemyPoints","25"),("DisconnectedPoints","-100"),
    ("IslandPoints","100"),("BridgePoints","60"),("ResourceIslandPoints","10"),
];

// The workbook is the publication boundary. An invalid SeaScoring sheet
// retains the last complete group without blocking valid construction rows.
fn sea_parameters(table:&Data)->Option<Vec<Vec<String>>>{
    let mut seen=[None;6];
    for row in table.get("SeaScoring")? {
        let key=cell(row,0);
        let text=cell(row,1);
        if key.is_empty() && text.is_empty(){continue}
        let idx=SEA_KEYS.iter().position(|(name,_)|*name==key)?;
        let value=config_float(text).ok()?;
        if seen[idx].is_some() || (idx==0 && value<0.){return None}
        seen[idx]=Some(value);
    }
    SEA_KEYS.iter().zip(seen).map(|((key,_),n)|{
        Some(vec![(*key).to_owned(),n?.to_string()])
    }).collect()
}
fn install_sea(table:&mut Data,previous:Option<&Data>)->bool{
    let parsed=sea_parameters(table);
    let valid=parsed.is_some();
    let values=parsed.or_else(||previous.and_then(sea_parameters)).unwrap_or_else(||
        SEA_KEYS.iter().map(|(k,v)|vec![(*k).to_owned(),(*v).to_owned()]).collect());
    table.insert("SeaScoring".to_owned(),values);
    valid
}
pub(crate) fn development_book(path:&Path,previous:Option<&Data>)->Result<(Data,bool)>{
    let mut data=load(path)?;
    let valid=install_sea(&mut data,previous);
    Ok((data,valid))
}

#[test]
fn sea26_publish_complete_scoring_group(){
    let mut original=Data::new();
    assert!(!install_sea(&mut original,None));
    let mut good=original.clone();
    let rows=good.get_mut("SeaScoring").unwrap();
    rows[0][1]="０".into();rows[1][1]="３.２_５".into();
    rows.reverse();rows.push(vec![]);
    assert!(install_sea(&mut good,Some(&original)));
    assert_eq!(good["SeaScoring"][0][1],"0");
    assert_eq!(good["SeaScoring"][1][1],"3.25");
    for i in 0..7{
        let mut bad=original.clone();
        let rows=bad.get_mut("SeaScoring").unwrap();
        match i{
            0=>rows[0][1]="-1".into(),1=>rows[5][1]="NaN".into(),
            2=>rows[2][1]="true".into(),3=>rows[0][1]="Infinity".into(),
            4=>{rows.pop();},5=>rows.push(rows[0].clone()),_=>rows[2][0]="extra".into(),
        }
        assert!(!install_sea(&mut bad,Some(&good)));
        assert_eq!(bad,good);
    }
    let mut missing=Data::new();
    assert!(!install_sea(&mut missing,Some(&good)));
    assert_eq!(missing,good);
}
pub fn read_sheets(path: &Path, active:impl Fn(&str)->bool) -> Result<Data> {
    let counter=policy_books::is_book(path,"CounterProduction.xlsx");
    let unit=policy_books::is_book(path,"UnitScore.xlsx");
    let mut book: Xlsx<_> = open_workbook(path).with_context(|| path.display().to_string())?;
    let mut result = Data::new();
    for name in book.sheet_names() {
        if (counter||unit)&&!active(&name){continue}
        if counter||unit{
            let formulas=book.worksheet_formula(&name)?;
            ensure!(!formulas.rows().flatten().any(|f|!f.is_empty()),"{name}: Excel formula instead of text expression");
        }
        let sheet=book.worksheet_range(&name)?;
        let mut lines=sheet.rows();
        let headers:Vec<String>=lines.next().unwrap_or(&[]).iter().map(|a|a.to_string().trim().to_owned()).collect();
        if counter||unit{
            let (names,required):(&[&str],&[&str])=match (counter,name.as_str()){
                (true,"Miners")=>(&["Countries","ID","BaseCount","FieldLimit","FieldFeedback","Target","MinCount","MaxCount"],&["Countries","ID","BaseCount","Target"]),
                (true,"Rules")=>{let k=&["Name","Expression","MinDistance","MaxDistance","Points"];(k,k)},
                (false,"Passengers")=>{let k=&["ID","Vehicle","Infantry"];(k,k)},
                (true,_)=>(&["EnemyName","EnemyID","MinCount","MaxCount","CounterID","PerEnemy","Condition"],&["EnemyID","MinCount","MaxCount","CounterID","PerEnemy"]),
                (false,_)=>(&["Name","ID","BaseScore","Bonus","CountPenalty","CountLimit"],&["Name","ID","BaseScore","Bonus","CountPenalty"]),
            };
            ensure!(headers.iter().collect::<std::collections::HashSet<_>>().len()==headers.len(),"duplicate {name} column");
            ensure!(required.iter().all(|s|headers.iter().any(|h|h==s)),"missing {name} column");
            let columns=names.iter().map(|s|headers.iter().position(|h|h==s)).collect::<Vec<_>>();
            let rows=lines.filter(|row|row.iter().any(|v|!v.to_string().trim().is_empty()))
                .map(|row|columns.iter().map(|i|i.and_then(|i|row.get(i)).map(|v|v.to_string().trim().to_owned()).unwrap_or_default()).collect()).collect();
            result.insert(name,rows);continue
        }
        let rows = lines
            .map(|row| {
                row.iter()
                    .map(|v| v.to_string().trim().to_owned())
                    .collect()
            })
            .collect();
        result.insert(name, rows);
    }
    // MODs can have a single country or custom side names. Resolve the
    // active sheet against the selected rules when the house is known.
    Ok(result)
}
pub fn side(n: &str) -> &'static str {
    match n {
        "YuriCountry" => "YuriCountry",
        "Arabs" | "Confederation" | "Russians" | "Africans" => "Nod",
        _ => "GDI",
    }
}
#[cfg(test)]
pub fn rows<'a>(b: &'a Data, n: &str) -> &'a [Vec<String>] {
    b.get(n).or_else(||b.get(side(n))).map(Vec::as_slice).unwrap_or_default()
}
pub fn cell(r: &[String], k: usize) -> &str {
    r.get(k).map(String::as_str).unwrap_or("")
}
pub fn number(s: &str) -> f64 {
    s.parse().unwrap_or(0.)
}
#[derive(Clone,Debug,PartialEq)]
pub struct Recipe{pub vehicle:String,pub crew:Vec<String>}
// UnitConfig uses int(text) before checking the 1..=20 recipe limit.
// Unicode 15.0 decimal zeroes (the reference runtime is CPython 3.12).
// Each block has exactly ten decimal digits. Other numerics such as ² and ①
// are not decimal digits. '+' is already the recipe separator.
pub(crate) fn decimal_digit(c:char) -> Option<u32> {
    const ZEROES: &[u32] = &[
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6,
        0xc66, 0xce6, 0xd66, 0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0,
        0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50,
        0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10, 0x104a0,
        0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
        0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0,
        0x11f50, 0x16a60, 0x16ac0, 0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec,
        0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950, 0x1fbf0,
    ];
    let cp = c as u32;
    let block = ZEROES.partition_point(|&base| base <= cp);
    if block == 0 { return None }
    let digit = cp - ZEROES[block - 1];
    (digit < 10).then_some(digit)
}

// TaskConfig.number and ConfigParser.getfloat accept decimal Unicode
// digits. A separator must sit between two digits, including in an exponent.
pub(crate) fn config_float(text:&str)->Result<f64> {
    let n=setting_float(text)?;
    ensure!(n.is_finite(),"expected finite setting, got {text}");
    Ok(n)
}
pub(crate) fn setting_float(text:&str)->Result<f64> {
    let text=text.trim();
    let n=if text.is_ascii()&&!text.contains('_') {
        text.parse::<f64>()?
    }else{
        let mut normalized=String::with_capacity(text.len());
        let mut digits=text.chars().peekable();
        let mut after_digit=false;
        while let Some(c)=digits.next(){
            if c=='_'{
                ensure!(after_digit && digits.peek().copied().and_then(decimal_digit).is_some(),"invalid separator in {text}");
                after_digit=false;
            }else if let Some(d)=decimal_digit(c){
                normalized.push((b'0'+d as u8) as char);
                after_digit=true;
            }else{
                normalized.push(c);
                after_digit=false;
            }
        }
        normalized.parse::<f64>()?
    };
    Ok(n)
}
fn passenger_quantity(text: &str) -> Result<usize> {
    if text.is_empty() {
        return Ok(1);
    }
    let mut value = 0;
    let mut digits = 0;
    let mut after_digit = false;
    for c in text.trim().chars() {
        if c == '_' && after_digit {
            after_digit = false;
            continue;
        }
        let d=decimal_digit(c).with_context(||format!("invalid passenger count {text}"))?;
        digits += 1;
        value = value * 10 + d as usize;
        ensure!(digits <= 4300 && value <= 20, "invalid passenger count {text}");
        after_digit = true;
    }
    ensure!(after_digit && value > 0, "invalid passenger count {text}");
    Ok(value)
}
pub fn passengers(data:&Data)->Result<BTreeMap<String,Recipe>>{
    let mut rules=BTreeMap::new();
    for row in data.get("Passengers").into_iter().flatten(){
        let id=cell(row,0);let vehicle=cell(row,1);
        ensure!(!id.is_empty()&&!vehicle.is_empty()&&!rules.contains_key(id),"invalid passenger recipe {id}");
        let mut crew=vec![];
        for part in cell(row,2).split('+'){
            let (name,count)=part.trim().split_once('*').unwrap_or((part.trim(),""));
            let n=passenger_quantity(count)?;
            ensure!(!name.is_empty()&&(1..=20).contains(&n)&&crew.len()+n<=20,"invalid passenger quantity {part}");
            crew.extend((0..n).map(|_|name.to_owned()));
        }
        rules.insert(id.to_owned(),Recipe{vehicle:vehicle.to_owned(),crew});
    }
    Ok(rules)
}

#[derive(Clone, Default)]
pub struct Config {
    pub passengers:BTreeMap<String,Recipe>,
    pub dev: Data,
    pub unit: Data,
    pub counter: Data,
    pub mode: Data,
    pub nx: Ini,
    pub defense: Ini,
    pub rules: Ini,
    pub type_order: Vec<(i32,String)> ,
    pub spawn: Ini,
    pub tactical: Ini,
    pub special: Ini,
    pub supers: Ini,
}
#[cfg(test)]
pub(crate) struct DevPaths {
    pub mode: std::path::PathBuf,
    pub dev: std::path::PathBuf,
}
#[cfg(test)]
impl DevPaths {
    pub fn game(game: &Path) -> Self {
        Self { mode: game.join("ModeSelect.xlsx"), dev: game.join("DevMode.xlsx") }
    }
}
impl Config {
    #[cfg(test)]
    pub fn read(game: &Path)->Result<Self>{
        let mut config=Self::base(game)?;
        let books=DevPaths::game(game);
        // Offline fixtures predate the two workbooks.
        config.defense=if game.join(policy_books::DEFENSE).exists(){
            policy_books::defense(&game.join(policy_books::DEFENSE))?.0
        }else{ini(&game.join("Defense.ini"))?};
        config.tactical=if game.join(policy_books::MANEUVER).exists(){
            policy_books::maneuver(&game.join(policy_books::MANEUVER))?
        }else{ini(&game.join("Maneuver.ini")).unwrap_or_default()};
        config.special=if game.join(policy_books::SPECIAL).exists(){
            policy_books::tasks(&game.join(policy_books::SPECIAL))?.0
        }else{ini(&game.join("SpecialTasks.ini")).unwrap_or_default()};
        config.mode=load(&books.mode)?;
        config.dev=development_book(&books.dev,None)?.0;
        config.unit=load(&game.join("UnitScore.xlsx"))?;
        config.passengers=passengers(&config.unit)?;
        config.counter=load(&game.join("CounterProduction.xlsx"))?;
        Ok(config)
    }
    pub fn base(game:&Path)->Result<Self>{
        let loaded=rules_layer::Book::load(game)?;
        let rules=loaded.rows;
        let type_order=loaded.types;
        Ok(Self {
            // Listener::open reads each live policy independently through
            // the same checked publication path as subsequent refreshes.
            dev: Data::new(),
            passengers:Default::default(),unit:Data::new(),counter:Data::new(),
            mode: Data::new(),
            nx: nexgen(&game.join("NexGen.ini"),&rules,&Ini::new())
                .unwrap_or_else(|_|publish_nexgen(Ini::new(),&rules,&Ini::new())),
            defense: Ini::new(),
            rules, type_order,
            spawn: ini(&game.join("spawn.ini"))?,
            tactical: Ini::new(),
            special: Ini::new(),
            supers: ini(&game.join("SuperWeapons.ini"))?,
        })
    }
}
#[derive(Default)]
pub struct Facts<'a> {
    pub refinery_distances: Vec<f64>,
    pub own: HashMap<&'a str, i32>,
    pub enemy: HashMap<&'a str, i32>,
    pub countries: Vec<&'a str>,
    pub vars: HashMap<&'static str, f64>,
}
impl<'a> Facts<'a> {
    pub fn count(&self, n: &str) -> i32 {
        self.own.get(n).copied().unwrap_or(0)
    }
    pub fn hostile(&self, n: &str) -> i32 {
        self.enemy.get(n).copied().unwrap_or(0)
    }
    pub fn var(&self, n: &str) -> f64 {
        self.vars.get(n).copied().unwrap_or(0.)
    }
    fn func(&self, op: &str, args: &str) -> Option<f64> {
        let key = args.trim().trim_matches('"');
        let count = self
            .countries
            .iter()
            .filter(|n| key.split(',').any(|k| k.trim() == **n))
            .count() as f64;
        let total = self.countries.len().max(1) as f64;
        let a = || args.split_once(',');
        Some(match op {
            "floor" => self.eval(args)?.floor(),
            "perStep" => {
                let (x, y) = a()?;
                (self.eval(x)? / self.eval(y)?.max(1.)).floor().max(0.)
            }
            "EnemyPlayers" => count,
            "EnemyPlayerRatio" => count / total,
            "EnemySideRatio" => {
                self.countries.iter().filter(|n| side(n) == key).count() as f64 / total
            }
            "OwnCount" => self.count(key) as f64,
            "EnemyCount" => self.hostile(key) as f64,
            "EnemyBuildingsWithinLand" => (self.var("EnemyDistance") <= number(key)) as u8 as f64,
            "ServedFieldNoRefinery" => self.refinery_distances.iter().any(|&d|d>key.parse().unwrap_or(8.)) as u8 as f64,
            "EnemyArmyNearMain" => {
                let (_r, v) = a()?;
                (self.var("NearArmy") >= number(v.trim())) as u8 as f64
            }
            "NearbyVulnerableInfantryHouse" => {
                let (_r, v) = a()?;
                (self.var("NearbyInfantry") >= number(v.trim())) as u8 as f64
            }
            "EnemyNearBuildings" => self.var("NearBrutes"),
            _ => return None,
        })
    }
    // The workbooks allow chained comparisons and a small set of numeric functions. No code execution.
    pub fn eval(&self, raw: &str) -> Option<f64> {
        let s = raw.trim();
        if s.is_empty() || s == "/" {
            return None;
        }
        if let Ok(n) = s.parse::<f64>() {
            return Some(n);
        }
        if let Some((l, r)) = s.split_once(" and ") {
            return Some((self.eval(l)? != 0. && self.eval(r)? != 0.) as u8 as f64);
        }
        let mut depth = 0;
        let mut quote = false;
        let mut add = None;
        let mut mul = None;
        let mut comparisons = vec![];
        for (i, c) in s.char_indices() {
            if c == '"' {
                quote = !quote;
                continue;
            }
            if quote {
                continue;
            }
            if c == '(' {
                depth += 1;
                continue;
            }
            if c == ')' {
                depth -= 1;
                continue;
            }
            if depth != 0 || i == 0 {
                continue;
            }
            match c {
                '+' | '-' => add = Some((i, c)),
                '*' | '/' => mul = Some((i, c)),
                '<' | '>' | '=' if !matches!(s.as_bytes()[i - 1], b'<' | b'>' | b'=') => {
                    comparisons.push((i, if s[i + 1..].starts_with('=') { 2 } else { 1 }))
                }
                _ => {}
            }
        }
        if !comparisons.is_empty() {
            let mut a = self.eval(&s[..comparisons[0].0])?;
            for (idx, &(pos, len)) in comparisons.iter().enumerate() {
                let end = comparisons.get(idx + 1).map(|v| v.0).unwrap_or(s.len());
                let b = self.eval(&s[pos + len..end])?;
                if !match &s[pos..pos + len] {
                    "<" => a < b,
                    ">" => a > b,
                    "<=" => a <= b,
                    ">=" => a >= b,
                    _ => a == b,
                } {
                    return Some(0.);
                }
                a = b;
            }
            return Some(1.);
        }
        if let Some((i, c)) = add.or(mul) {
            let a = self.eval(&s[..i])?;
            let b = self.eval(&s[i + 1..])?;
            return Some(match c {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                _ if b != 0. => a / b,
                _ => return None,
            });
        }
        if let Some((op, args)) = s.strip_suffix(')').and_then(|s| s.split_once('(')) {
            if op.is_empty() {
                return self.eval(args);
            }
            return self.func(op, args);
        }
        match s {
            "True" => Some(1.),
            "False" => Some(0.),
            _ => self.vars.get(s).copied(),
        }
    }
    #[cfg(test)]
    pub fn score(&self, base: &str, bonus: &str, fb: f64, count: i32) -> f64 {
        self.development_score(base,bonus,fb,count,|radius|self.var("EnemyDistance")<=radius)
    }
    pub fn development_score(&self,base:&str,bonus:&str,fb:f64,count:i32,mut nearby:impl FnMut(f64)->bool)->f64{
        // Bare numbers and assignment values have a narrower syntax
        // than signed deltas. Invalid clauses never override an earlier one.
        let number=|s:&str|->Option<f64>{
            let raw=s.trim();
            let digits=raw.strip_prefix('-').unwrap_or(raw);
            if !digits.starts_with(|c:char|c.is_ascii_digit())||
                !digits.bytes().all(|c|c.is_ascii_digit()||c==b'.'){return None}
            raw.parse::<f64>().ok().filter(|n|n.is_finite())
        };
        let mut clause=|item:&str|{
            let Some((expr,delta))=item.rsplit_once(':')else{
                return (false,number(item).unwrap_or(0.))
            };
            let expr=expr.trim();
            let raw=delta.trim();
            let set=raw.starts_with('=');
            let n=if let Some(value)=raw.strip_prefix('='){
                if expr.is_empty(){return (false,0.)}
                number(value)
            }else{
                raw.strip_prefix('+').unwrap_or(raw).trim().parse::<f64>().ok().filter(|n|n.is_finite())
            };
            let Some(n)=n else{return (false,0.)};
            let call=expr.strip_suffix(')').and_then(|s|s.split_once('(')).map(|(k,args)|(k.trim(),args.trim()));
            let active=match call{
                Some(("EnemyBuildingsWithinLand",arg))=>number(arg).is_some_and(&mut nearby) as u8 as f64,
                Some((k,args)) if k.eq_ignore_ascii_case("perStep")=>{
                    if set{return (false,0.)}
                    let Some((value,step))=args.rsplit_once(',')else{return (false,0.)};
                    let value=self.eval(value).unwrap_or(0.);
                    let step=number(step).unwrap_or(0.);
                    if step>0.&&value>0.{(value/step).floor()}else{0.}
                }
                Some((k,args)) if !k.contains(['<','>','='])=>{
                    self.func(k,args).or_else(||self.eval(expr)).is_some_and(|a|a!=0.) as u8 as f64
                }
                _=>{
                    let result=if expr.is_empty(){true}else if let Some(q)=self.eval(expr){q!=0.}
                    else{
                        // The score DSL reads an unavailable term as zero.
                        ["!=","<=",">=","==","<",">"].into_iter().find_map(|op|{
                            let (a,b)=expr.split_once(op)?;
                            if a.trim().is_empty()||b.trim().is_empty(){return None}
                            let (l,r)=(self.eval(a).unwrap_or(0.),self.eval(b).unwrap_or(0.));
                            Some(match op{"!="=>l!=r,"<="=>l<=r,">="=>l>=r,"=="=>l==r,"<"=>l<r,_=>l>r})
                        }).unwrap_or(false)
                    };
                    result as u8 as f64
                }
            };
            (set&&active!=0.,active*n)
        };
        let mut score=if base.contains(':'){clause(base).1}else{self.eval(base).unwrap_or(0.)};
        score+=fb*count as f64;
        let mut fixed=None;
        for item in bonus.lines().map(str::trim).filter(|l|!l.is_empty()&&!l.starts_with(';')&&*l!="/"){
            let (over,delta)=clause(item);
            if over{fixed=Some(delta)}else{score+=delta;}
        }
        fixed.unwrap_or(score)
    }
}
#[test]
fn expressions() {
    let mut f = Facts::default();
    f.countries = vec!["Arabs", "French"];
    f.vars.insert("CashAfterT", 4600.);
    assert_eq!(
        f.score(
            "10",
            "0.5 <= EnemySideRatio(\"Nod\") < 1 : -25\nperStep(CashAfterT - 2000, 1000) : +10",
            -1.,
            2
        ),
        3.
    );
    assert_eq!(f.eval("40 * floor(CashAfterT / 5000 - 1)"), Some(-40.));
}

#[cfg(test)]
#[test]
fn passenger_counts_match_decimal_and_separator_rules() {
    let recipe = |part: &str| {
        let table = Data::from([("Passengers".into(), vec![vec!["X".into(), "FV".into(), part.into()]])]);
        passengers(&table).map(|r| r["X"].crew.clone())
    };
    for (s,n) in [("GGI",1), ("GGI*",1), ("GGI*２",2), ("GGI*1_0",10),
                  ("GGI* ٠_２",2), ("GGI*𝟐𝟎",20), ("GGI*0_0_9",9)] {
        assert_eq!(recipe(s).unwrap(), vec!["GGI".to_owned(); n], "{s}");
    }
    assert_eq!(recipe("E1*२ + GGI*1_0 + ENGINEER").unwrap(),
               [vec!["E1";2], vec!["GGI";10], vec!["ENGINEER"]].concat());
    for s in ["GGI*０", "GGI*2_1", "GGI*1__0", "GGI*_1", "GGI*1_", "GGI*1_ 2",
              "GGI*①", "GGI*²", "GGI*−1", "GGI*-1", "GGI*1.0", "GGI*1+",
              "GGI*20+E1", "GGI*2*3", "GGI*１＿０", "*３"] {
        assert!(recipe(s).is_err(), "{s}");
    }
    assert!(recipe(&format!("GGI*{}1","0".repeat(4299))).is_ok());
    assert!(recipe(&format!("GGI*{}1","0".repeat(4300))).is_err());
}
