use crate::config::policy_books::{self,MANEUVER,SPECIAL};
#[cfg(test)]
use crate::config::policy_books::sortie_minimum;
use super::*;
use anyhow::{Context,ensure};
use std::{fs,sync::Arc,time::SystemTime};
pub(super) type Stamp=Option<(SystemTime,u64)>;
pub(super) fn stamp(path:&Path)->Result<Stamp>{
    match fs::metadata(path){
        Ok(m)=>Ok(Some((m.modified()?,m.len()))),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e.into())
    }
}
// The reference publishes these tables on file_mtime (seconds). The
// full stamp, including length, still guards the read on both sides.
fn same_publication(now:Stamp,previous:Stamp)->bool{
    let stamp=|q:Stamp|q.map(|(at,_)|match at.duration_since(SystemTime::UNIX_EPOCH){
        Ok(d)=>d.as_secs_f64(),
        Err(e)=>-e.duration().as_secs_f64(),
    });
    stamp(now)==stamp(previous)
}
#[test]
fn mode26_publication_and_read_guard(){
    let t=SystemTime::UNIX_EPOCH+std::time::Duration::from_secs(1800000000);
    let before=Some((t,17212));let pinned=Some((t,17083));
    assert_ne!(before,pinned);
    assert!(same_publication(before,pinned));
    assert!(!same_publication(before,Some((t+std::time::Duration::from_secs(1),17212))));
    assert!(!same_publication(None,before));assert!(same_publication(None,None));
}
// ConfigParser preserves the spelling and order of local keys and adds
// inherited keys afterwards. Normalize unit IDs only after validating every
// entry, including ones later shadowed by a differently cased spelling.
struct ParsedIni {
    table: Ini,
    sections: Vec<String>,
    keys: BTreeMap<String, Vec<String>>,
}

fn parse_ordered(source: &str) -> Result<ParsedIni> {
    let mut table = Ini::new();
    let mut sections = Vec::new();
    let mut keys = BTreeMap::<String, Vec<String>>::new();
    let text = source.strip_prefix('\u{feff}').unwrap_or(source)
        .replace("\r\n", "\n").replace('\r', "\n");
    let mut current = None;
    let mut last: Option<(&str, usize)> = None;
    for raw in text.lines() {
        let x = raw.trim();
        if x.starts_with([';', '#']) { continue }
        let indent = raw.chars().take_while(|c| c.is_whitespace()).count();
        if let (Some(name), Some((key, level))) = (current, last) {
            if x.is_empty() || indent > level {
                let value = table.get_mut(name).unwrap().get_mut(key).unwrap();
                value.push('\n');
                value.push_str(x);
                continue
            }
        }
        if x.is_empty() { continue }
        if let Some((name, _)) = x.strip_prefix('[').and_then(|v| v.rsplit_once(']')).filter(|(n, _)| !n.is_empty()) {
            if name != "DEFAULT" {
                ensure!(!table.contains_key(name), "duplicate section {name}");
                sections.push(name.to_owned());
            }
            table.entry(name.to_owned()).or_default();
            keys.entry(name.to_owned()).or_default();
            current = Some(name);
            last = None;
            continue
        }
        let name = current.context("key without section")?;
        let (k, val) = x.split_once(['=', ':']).context("missing separator")?;
        let key = k.trim();
        let options = table.get_mut(name).unwrap();
        ensure!(!key.is_empty() && !options.contains_key(key), "invalid or duplicate option {key}");
        options.insert(key.to_owned(), val.trim().to_owned());
        keys.get_mut(name).unwrap().push(key.to_owned());
        last = Some((key, indent));
    }
    for value in table.values_mut().flat_map(|r| r.values_mut()) {
        value.truncate(value.trim_end().len());
    }
    if let Some(base) = table.remove("DEFAULT") {
        let inherited = keys.remove("DEFAULT").unwrap();
        for (name, row) in &mut table {
            for key in &inherited {
                if !row.contains_key(key) {
                    keys.get_mut(name).unwrap().push(key.clone());
                    row.insert(key.clone(), base[key].clone());
                }
            }
        }
    }
    Ok(ParsedIni { table, sections, keys })
}

pub(super) fn ordered(path: &Path) -> Result<(Ini, Vec<String>)> {
    let file = parse_ordered(&fs::read_to_string(path)?)?;
    Ok((file.table, file.sections))
}

#[test]
fn ini_indentation_defaults_and_assignment_order() {
    let source = "\u{feff}[DEFAULT]\rbase: inherited\r[Settings]\rbase=local\r  # omit\r  second\r\r  fourth\rend=value\r[Settings.More]\r";
    let parsed = parse_ordered(source).unwrap();
    assert_eq!(parsed.sections, ["Settings", "Settings.More"]);
    assert_eq!(parsed.table["Settings"]["base"], "local\nsecond\n\nfourth");
    assert_eq!(parsed.table["Settings.More"]["base"], "inherited");
    assert!(parse_ordered("a=1").is_err());
    assert!(parse_ordered("[Settings]\nX=yes\nX=no").is_err());
    assert!(parse_ordered("\u{feff}\u{feff}[Settings]").is_err());
    for (source, expected) in [
        ("[Arabs]\nhtnk=NONE\nHTNK=T1TANK,\n  3", "T1TANK,3"),
        ("[Arabs]\nHTNK=T1TANK,7\nhtnk=NONE", "NONE"),
        ("[DEFAULT]\nHTNK=SPIDER\n[Arabs]\nhtnk=NONE", "SPIDER"),
    ] {
        let cfg = parse_policy(source).unwrap();
        assert_eq!(cfg["Arabs"]["HTNK"], expected);
    }
    assert_eq!(parse_policy("[Maneuver]\nBaseRadius:\n   2").unwrap()["Maneuver"]["BaseRadius"],"2");
    assert!(parse_policy("[Arabs]\nhtnk=UNKNOWN\nHTNK=NONE").is_err());
    assert!(parse_policy("[Arabs]\nHTNK=T1TANK,3\n  DOG=NONE").is_err());
    assert!(parse_policy("[Maneuver]\nEnabled=off\n  Enabled=yes").is_err());
}


#[test]
fn sortie_count_syntax_and_bounds(){
    for (s,n) in [("３","3"),("+٢_०","20"),("-０_0","0"),("0003","3"),
                  ("+4_294_967_296","4294967296"),("1_０","10")] {
        assert_eq!(sortie_minimum(s).unwrap(),n);
    }
    for s in ["","+","--2","-_0","-1","_2","2_","0__0","2.0","2e0","²","0x10","２ ２"] {
        assert!(sortie_minimum(s).is_err(),"{s}");
    }
    assert_eq!(sortie_minimum(&"９".repeat(4300)).unwrap(),"9".repeat(4300));
    assert!(sortie_minimum(&"0".repeat(4301)).is_err());
}

pub(super) fn policy(path:&Path)->Result<Ini>{
    #[cfg(test)]
    if path.extension().is_some_and(|x|x=="ini") {return parse_policy(&fs::read_to_string(path)?)}
    policy_books::maneuver(path)
}
#[cfg(test)]
fn parse_policy(text: &str) -> Result<Ini> {
    let ParsedIni { table, keys, .. } = parse_ordered(text)?;
    policy_books::validate_policy(table,keys)
}

fn book_path(game:&Path,file:&str)->std::path::PathBuf{
    let path=game.join(file);
    // Historical replay snapshots and legacy parser tests have no XLSX.
    // The production binary never falls back to editable INI files.
    #[cfg(test)]
    if !path.exists() && path.with_extension("ini").is_file(){return path.with_extension("ini")}
    path
}
fn defense_book(path:&Path)->Result<(Ini,Vec<String>)>{
    #[cfg(test)]
    if path.extension().is_some_and(|x|x=="ini"){return ordered(path)}
    policy_books::defense(path)
}
fn task_book(path:&Path)->Result<(Ini,Vec<String>)>{
    #[cfg(test)]
    if path.extension().is_some_and(|x|x=="ini"){return ordered(path)}
    policy_books::tasks(path)
}
// Parse a changed file once. Retain the last successful read for each
// controller separately. A later malformed file must not expose a change
// that only a different owner observed before the error.
pub(super) struct TaskSheet {
    table:Ini,
    order:Vec<String>,
    generation:u64,
}
impl TaskSheet {
    fn new(w:difficulty::Active)->Self{
        Self{table:w.cfg.special.clone(),order:w.listener.task_names.clone(),
            generation:w.listener.special_rev}
    }
}
pub(super) type OwnerSheets=Arc<HashMap<u32,(u64,Arc<TaskSheet>)>>;
pub(crate) struct TaskReaders {

    owners:OwnerSheets,
}
impl TaskReaders {
    pub(crate) fn new(w:&World,owners:impl Iterator<Item=u32>)->Self{
        let mut shared=HashMap::new();
        let entries=owners.map(|id|{
            let set=w.books(id);
            let sheet=shared.entry(set.listener.tier).or_insert_with(||Arc::new(TaskSheet::new(set)));
            (id,(sheet.generation,sheet.clone()))
        }).collect();
        Self{owners:Arc::new(entries)}
    }
    pub(crate) fn publish<'b>(&mut self,snap:&mut Snap,brains:impl IntoIterator<Item=&'b Brain>){
        let w=snap.w;
        let s=snap.s;
        if self.owners.iter().any(|(&id,(_,r))|r.generation!=w.books(id).listener.special_rev){
            let mut readers=HashSet::new();
            for brain in brains{
                if brain.local_task_input_due(s){readers.insert(brain.ptr);}
                if brain.task_battle_ready(snap){
                    if let Some(h)=s.houses.iter().find(|h|h.self_==brain.ptr&&h.array_index==brain.id){
                        // The allied planner also asks each controlled,
                        // connected peer for its own exclusions.
                        let mut peers=snap.allies.cohort(s,h);
                        peers.retain(|p|self.owners.contains_key(p));
                        // Followers return before planning. Match plan_teams:
                        // a follower's own combat timer cannot poll the leader.
                        if peers.first()==Some(&brain.ptr){readers.extend(peers);}
                    }
                }
            }
            let mut shared=HashMap::new();
            for ptr in readers{
                let set=w.books(ptr);
                if set.listener.bad_special.is_some(){continue}
                if let Some((rev,last))=Arc::make_mut(&mut self.owners).get_mut(&ptr){
                    if last.generation!=set.listener.special_rev{
                        *rev+=1;
                        *last=shared.entry(set.listener.tier).or_insert_with(||Arc::new(TaskSheet::new(set))).clone();
                    }
                }
            }
        }
        snap.task_sheets=Some(self.owners.clone());
    }
}
impl Snap<'_>{
    pub(super) fn tasks_for(&self,ptr:u32)->(&Ini,&[String],u64){
        if let Some((revision,sheet))=self.task_sheets.as_ref().and_then(|xs|xs.get(&ptr)){
            (&sheet.table,&sheet.order,*revision)
        }else{
            let set=self.w.books(ptr);
            (&set.cfg.special,&set.listener.task_names,set.listener.special_rev)
        }
    }
}
impl View<'_>{
    pub(in crate::brain) fn task_settings(&self)->&Ini{self.snap.tasks_for(self.h.self_).0}
}

#[derive(Default)]
pub(crate) struct Listener{
    pub(super) tier: Option<&'static str>,
    overrides: [bool; 7],
    pub(super) mining:mining::Policy,
    pub(super) production:production::Policy,
    books:Option<([Stamp;2],u64)>,bad_units:Option<String>,pub(super) unit_rev:u64,
    development:Stamp,dev_error:Option<String>,
    modes:Stamp,mode_error:Option<String>,mode_rev:u64,invalid_modes:HashSet<String>,
    nexgen:Stamp,nexgen_error:Option<String>,
    defense:Stamp,pub(super) defense_rev:u64,pub(super) defense_names:Vec<String>,bad_defense:Option<String>,
    tactical:Stamp,special:Stamp,bad_special:Option<String>,
    pub(super) special_rev:u64,pub(super) task_names:Vec<String>,
    estimate:Option<[Stamp;5]>,
    pub(crate) issue:Option<String>,bad_policy:Option<String>,
    pub(crate) model_rev:u64,pub(crate) policy_rev:u64,
}
// Workbook data is shared. Its validity after a country switch belongs to
// one commander. A failed reload can keep a previous sheet for that country,
// never one from before a switch. The two books reload independently.
#[derive(Default)]
pub(super) struct HouseBooks{
    country:String,
    mode:bool,
    last_mode:Option<Arc<ModePage>>,
    dev:bool,
}

pub(super) struct ModePage{
    revision:u64,source:Option<String>,
    pub(super) table:Vec<Vec<String>>,pub(super) order:Vec<usize>,
}
fn policy_name<'a>(table:&'a Data,nations:&profiles::Countries,country:&str)->Option<&'a str>{
    let side=nations.names.get(country)?;
    let sheet=|title:&str|{
        if matches!(title,"Rules"|"SeaScoring"|"Dictionary"){None}
        else{table.get_key_value(title).map(|(k,_)|k.as_str())}
    };
    sheet(country).or_else(||side.as_deref().and_then(sheet)).or_else(||sheet("Default"))
}
pub(super) fn policy_sheet<'a>(table:&'a Data,nations:&profiles::Countries,country:&str)->Option<&'a [Vec<String>]>{
    policy_name(table,nations,country).map(|k|table[k].as_slice())
}
impl HouseBooks{
    fn observe(&mut self,listener:&Listener,country:&str){
        if self.country!=country{
            self.country.clear();
            self.country.push_str(country);
            self.mode=false;
            self.last_mode=None;
            self.dev=false;
        }
        self.mode|=listener.mode_error.is_none();
        self.dev|=listener.dev_error.is_none();
    }
    // Retain a policy only for a house that actually saw that country
    // succeed. Another house can switch to the same country mid-failure.
    fn refresh_mode<'a>(&mut self,w:difficulty::Active<'a>,country:&str)->Option<&'a [Vec<String>]>{
        self.observe(w.listener,country);
        let l=w.listener;
        if !self.mode||l.mode_error.is_some(){return None}
        let name=policy_name(&w.cfg.mode,w.nations,country);
        if name.is_some_and(|key|l.invalid_modes.contains(key)){return None}
        let table=name.map(|key|w.cfg.mode[key].as_slice()).unwrap_or_default();
        if self.last_mode.as_ref().is_none_or(|p|p.revision!=l.mode_rev||p.source.as_deref()!=name){
            self.last_mode=Some(Arc::new(ModePage{
                revision:l.mode_rev,source:name.map(str::to_owned),
                order:strategy::mode_order(table),table:table.to_vec(),
            }));
        }
        Some(table)
    }
    pub(super) fn modes<'a>(&'a mut self,w:difficulty::Active<'a>,country:&str)->&'a [Vec<String>]{
        if let Some(rows)=self.refresh_mode(w,country){return rows}
        self.last_mode.as_ref().map(|p|p.table.as_slice()).unwrap_or_default()
    }
    pub(super) fn mode_page(&mut self,w:difficulty::Active<'_>,country:&str)->Option<Arc<ModePage>>{
        self.refresh_mode(w,country);
        self.last_mode.clone()
    }
    pub(super) fn development<'a>(&mut self,w:difficulty::Active<'a>,country:&str)->Option<&'a [Vec<String>]>{
        self.observe(w.listener,country);
        if !self.dev{return None}
        policy_sheet(&w.cfg.dev,w.nations,country)
    }
    // Inspect the same resolved, last-good pages as the two build policies.
    // A missing page is not an explicit no-mining policy.
    pub(super) fn omits_refineries(&mut self,v:&View)->bool{
        let country=&v.h.faction;
        let Some(dev)=self.development(v.books,country)else{return false};
        let is_refinery=|id:&str|v.w.refn(id)||v.w.ident.deployed(id).is_some_and(|b|v.w.refn(b))
            ||v.w.ids.get(id).is_some_and(|t|v.w.shapes.get(t).is_some_and(|s|s.refinery));
        let includes=|rows:&[Vec<String>]|rows.iter().any(|r|is_refinery(cell(r,1)));
        if includes(dev){return false}
        // IgnoreTechTree makes other registered development sheets eligible too.
        if production::all_tech(v)&&v.books.cfg.dev.iter().any(|(key,rows)|
            v.books.nations.registered(key)&&!std::ptr::eq(rows.as_slice(),dev)&&includes(rows)){return false}
        let Some(page)=self.mode_page(v.books,country)else{return false};
        page.source.is_some()&&!page.table.iter().any(|row|{
            let action=cell(row,3);
            strategy::mode_action(action)=="FixedOrder"&&["OrderRich","OrderPoor"].iter().any(|key|
                strategy::parameter(action,key).is_some_and(|order|
                    order.split(',').map(str::trim).any(|id|id=="refinery"||is_refinery(id))))
        })
    }
}

#[test]
fn country_workbooks_registry_precedence_and_empty_sheet(){
    let mut nations=profiles::Countries::default();
    let mut table=Data::new();
    for key in ["Coast","Island","Hill","SeaScoring"]{
        nations.names.insert(key.to_owned(),Some(if key=="Hill"{"GDI"}else{"Maritime"}.to_owned()));
    }
    for name in ["Maritime","coast","SeaScoring"]{
        table.insert(name.into(),vec![vec![name.into()]]);
    }
    table.insert("Coast".into(),Vec::new());
    assert!(policy_sheet(&table,&nations,"Coast").unwrap().is_empty());
    assert_eq!(policy_sheet(&table,&nations,"Island").unwrap()[0][0],"Maritime");
    assert_eq!(policy_sheet(&table,&nations,"SeaScoring").unwrap()[0][0],"Maritime");
    for name in ["Hill","coast","Maritime"]{assert!(policy_sheet(&table,&nations,name).is_none());}
}

#[test]
fn country_workbooks_error_is_local_to_house_and_book(){
    let mut l=Listener::default();
    let mut a=HouseBooks::default();
    let mut b=HouseBooks::default();
    a.observe(&l,"Coast");
    b.observe(&l,"Island");
    l.dev_error=Some("busy".into());
    a.observe(&l,"Coast");
    assert!(a.mode&&a.dev);
    a.observe(&l,"Island");
    b.observe(&l,"Island");
    assert!(a.mode&&!a.dev&&b.mode&&b.dev);
    l.mode_error=Some("busy".into());
    l.dev_error=None;
    a.observe(&l,"Coast");
    assert!(!a.mode&&a.dev);
    l.mode_error=None;
    a.observe(&l,"Coast");
    assert!(a.mode&&a.dev);
}

impl Listener{
    // The filename is part of the publication identity. Adding or removing
    // a suffix must also work when the replacement has the same mtime.
    pub(super) fn resolve(&mut self, game:&Path, book:&str)->std::path::PathBuf {
        if let Some(tier)=self.tier {
            let i=policy_books::BOOKS.iter().position(|&b|b==book).unwrap();
            let path=game.join(policy_books::variant(book,tier));
            let found=path.try_exists().unwrap_or(true);
            if self.overrides[i]!=found {
                self.overrides[i]=found;
                match book {
                    "ModeSelect.xlsx"=>self.modes=None,
                    "DevMode.xlsx"=>self.development=None,
                    MANEUVER=>self.tactical=None,
                    SPECIAL=>self.special=None,
                    policy_books::DEFENSE=>self.defense=None,
                    _=>self.books=None,
                }
            }
            if found {return path}
        }
        book_path(game,book)
    }
    pub(super) fn sources(&self)->String {
        policy_books::BOOKS.into_iter().enumerate().map(|(i,n)|
            if self.overrides[i]{policy_books::variant(n,self.tier.unwrap())}else{n.to_owned()}
        ).collect::<Vec<_>>().join(",")
    }
    pub(super) fn revisions(&self)->([u64;4],[bool;4]) {
        ([self.unit_rev,self.policy_rev,self.special_rev,self.defense_rev],
         [self.bad_units.is_some(),self.bad_policy.is_some(),self.bad_special.is_some(),self.bad_defense.is_some()])
    }
    pub(super) fn status(&self)->String {
        format!("units={} error={:?} maneuver={} error={:?} special={} error={:?} defense={} error={:?}",
            self.unit_rev,self.bad_units,self.policy_rev,self.bad_policy,self.special_rev,self.bad_special,self.defense_rev,self.bad_defense)
    }
    fn signature(game:&Path)->Result<[Stamp;5]>{
        Ok([stamp(&game.join(rules_layer::BASE))?,stamp(&game.join(rules_layer::PACK))?,stamp(&game.join("rulesmd.ini"))?,stamp(&game.join("spawnmap.ini"))?,stamp(&game.join("CombatEstimate.ini"))?])
    }
    pub(super) fn open(game:&Path,cfg:&mut Config)->Result<(Self,Arc<profiles::Catalog>)>{
        let mut l=Self::default();
        cfg.tactical=Ini::new();
        let (mode,dev)=(game.join("ModeSelect.xlsx"),game.join("DevMode.xlsx"));
        l.update_modes(&mode,cfg);
        l.update_development(&dev,cfg);
        for (path,error) in [(&mode,&l.mode_error),(&dev,&l.dev_error)]{
            if let Some(e)=error{eprintln!("initial workbook {} unavailable: {e}",path.display());}
        }
        l.update_nexgen(game,cfg);
        l.update_policy(game,cfg);
        cfg.defense.clear();
        l.update_defense(game,cfg);
        cfg.special.clear();
        l.update_tasks(game,cfg);
        let signature=Self::signature(game)?;
        let book=rules_layer::Book::load(game)?;
        let cat=match profiles::Catalog::with_book(game,true,&book){
            Ok(c)=>{l.model_rev=1;l.estimate=Some(signature);c}
            Err(e)=>{l.issue=Some(format!("{e:#}"));profiles::Catalog::with_book(game,false,&book)?}
        };
        ensure!(Self::signature(game)?==signature,"rules changed at startup");
        cfg.rules=book.rows;cfg.type_order=book.types;
        l.update_units(game,cfg,&cat.countries);
        Ok((l,Arc::new(cat)))
    }
    fn update_nexgen(&mut self,game:&Path,cfg:&mut Config)->Option<String>{
        let path=game.join("NexGen.ini");
        let attempted=(||->Result<bool>{
            let now=stamp(&path)?;
            if same_publication(now,self.nexgen){return Ok(false)}
            ensure!(now.is_some(),"NexGen.ini unavailable");
            let fresh=crate::config::nexgen(&path,&cfg.rules,&cfg.nx)?;
            ensure!(stamp(&path)?==now,"NexGen.ini changed while reading");
            cfg.nx=fresh;
            self.nexgen=now;
            Ok(true)
        })();
        match attempted{
            Ok(changed)=>{
                self.nexgen_error=None;
                changed.then(||"NexGen.ini refreshed".to_owned())
            }
            Err(e)=>{
                let message=format!("{e:#}");
                if self.nexgen_error.as_ref()==Some(&message){return None}
                self.nexgen_error=Some(message.clone());
                Some(format!("NexGen.ini retained {message}"))
            }
        }
    }
    pub(super) fn update_modes(&mut self,path:&Path,cfg:&mut Config)->Option<String>{
        let attempted=(||->Result<bool>{
            let now=stamp(path)?;
            if self.mode_error.is_none()&&self.invalid_modes.is_empty()&&self.modes.is_some()&&same_publication(now,self.modes){return Ok(false)}
            ensure!(now.is_some(),"ModeSelect.xlsx unavailable");
            let mut next=crate::config::read_sheets(path,|_|true)?;
            ensure!(stamp(path)?==now,"ModeSelect.xlsx changed while reading");
            let mut invalid=HashSet::new();
            for (key,sheet) in &mut next{
                if !matches!(key.as_str(),"Rules"|"SeaScoring"|"Dictionary")&&!strategy::prepare_modes(sheet){
                    invalid.insert(key.clone());
                }
            }
            if invalid==self.invalid_modes&&self.modes==now&&cfg.mode==next{return Ok(false)}
            self.invalid_modes=invalid;
            self.mode_rev=self.mode_rev.wrapping_add(1);
            cfg.mode=next;
            self.modes=now;
            Ok(true)
        })();
        match attempted{
            Ok(changed)=>{
                self.mode_error=None;
                changed.then(||if self.invalid_modes.is_empty(){"ModeSelect.xlsx refreshed".to_owned()}else{
                    let mut names=self.invalid_modes.iter().collect::<Vec<_>>();
                    names.sort();
                    format!("ModeSelect.xlsx priority overflow, retaining previous rows for {names:?}")
                })
            }
            Err(e)=>{
                let issue=format!("{e:#}");
                if self.mode_error.as_ref()==Some(&issue){return None}
                self.mode_error=Some(issue.clone());
                Some(format!("ModeSelect.xlsx retained {issue}"))
            }
        }
    }
    pub(super) fn update_development(&mut self,path:&Path,cfg:&mut Config)->Option<String>{
        let attempted=(||->Result<Option<bool>>{
            let when=stamp(path)?;
            if self.dev_error.is_none()&&self.development.is_some()&&same_publication(when,self.development){return Ok(None)}
            ensure!(when.is_some(),"DevMode.xlsx unavailable");
            let (next,valid_sea)=crate::config::development_book(path,Some(&cfg.dev))?;
            ensure!(stamp(path)?==when,"DevMode.xlsx changed while reading");
            cfg.dev=next;
            self.development=when;
            Ok(Some(valid_sea))
        })();
        match attempted{
            Ok(None)=>{self.dev_error=None;None}
            Ok(Some(valid))=>{
                self.dev_error=None;
                Some(format!("development refreshed sea={}",if valid{"updated"}else{"retained"}))
            }
            Err(e)=>{
                let issue=format!("{e:#}");
                if self.dev_error.as_ref()==Some(&issue){return None}
                self.dev_error=Some(issue.clone());Some(format!("development retained {issue}"))
            }
        }
    }
    pub(super) fn update_units(&mut self,game:&Path,cfg:&mut Config,nations:&profiles::Countries){
        let score=self.resolve(game,"UnitScore.xlsx");let counter=self.resolve(game,"CounterProduction.xlsx");
        let signature=||->Result<_>{Ok([stamp(&score)?,stamp(&counter)?])};
        let attempt=(||->Result<bool>{
            let when=signature()?;
            if self.books==Some((when,self.model_rev)){return Ok(false)}
            self.books=Some((when,self.model_rev));
            let unit=read_sheets(&score,|s|matches!(s,"Passengers"|"Default")||nations.registered(s))?;
            let counter=read_sheets(&counter,|s|matches!(s,"Rules"|"Miners"|"Default")||nations.registered(s))?;
            let mut mining=mining::Policy::read(&counter)?;
            mining.validate(nations)?;
            let production=production::Policy::read(&unit,&counter)?;
            let recipes=passengers(&unit)?;
            ensure!(signature()?==when,"unit workbooks changed while reading");
            cfg.unit=unit;cfg.counter=counter;cfg.passengers=recipes;
            self.mining=mining;self.production=production;self.unit_rev+=1;
            Ok(true)
        })();
        match attempt{Ok(false)=>{},Ok(true)=>self.bad_units=None,Err(e)=>self.bad_units=Some(format!("{e:#}"))}
    }
    pub(super) fn update_defense(&mut self,game:&Path,cfg:&mut Config){
        let target=self.resolve(game,policy_books::DEFENSE);
        let parsed=(||->Result<()>{
            let serial=stamp(&target)?;
            if serial==self.defense&&serial.is_some(){return Ok(())}
            let (table,sequence)=defense_book(&target)?;
            ensure!(stamp(&target)?==serial,"Defense.xlsx changed while reading");
            cfg.defense=table;self.defense_names=sequence;
            self.defense=serial;self.defense_rev+=1;Ok(())
        })();
        self.bad_defense=parsed.err().map(|e|format!("{e:#}"));
    }
    pub(super) fn poll_special(&mut self,game:&Path,cfg:&mut Config,read:bool){
        if read{self.update_tasks(game,cfg);}
    }
    pub(super) fn update_tasks(&mut self,game:&Path,cfg:&mut Config){
        let target=self.resolve(game,SPECIAL);
        let parsed=(||->Result<()>{
            let serial=stamp(&target)?;
            if serial==self.special&&serial.is_some(){return Ok(())}
            let (table,sequence)=task_book(&target)?;
            ensure!(stamp(&target)?==serial,"{SPECIAL} changed while reading");
            cfg.special=table;self.task_names=sequence;
            self.special=serial;self.special_rev+=1;Ok(())
        })();
        self.bad_special=parsed.err().map(|e|format!("{e:#}"));
    }
    #[cfg(test)]
    pub(in crate::brain) fn test_apply_policy(&mut self,game:&Path,cfg:&mut Config){self.update_policy(game,cfg)}
    pub(super) fn update_policy(&mut self,game:&Path,cfg:&mut Config){
        let target=self.resolve(game,MANEUVER);
        let fetched=(||->Result<()>{
            let when=stamp(&target)?;
            if when==self.tactical&&when.is_some(){return Ok(())}
            let proposed=policy(&target)?;
            ensure!(stamp(&target)?==when,"{MANEUVER} changed while reading");
            cfg.tactical=proposed;
            self.tactical=when;self.policy_rev+=1;Ok(())
        })();
        self.bad_policy=fetched.err().map(|e|format!("{e:#}"));
    }
    fn update_model(&mut self,game:&Path,cfg:&mut Config,catalog:&mut Arc<profiles::Catalog>)->Result<()>{
        let stamp=Self::signature(game)?;
        if self.estimate==Some(stamp){return Ok(())}
        let book=rules_layer::Book::load(game)?;
        let mut candidate=profiles::Catalog::with_book(game,true,&book)?;
        candidate.roles=catalog.roles.clone();
        ensure!(Self::signature(game)?==stamp,"model changed while reading");
        cfg.rules=book.rows;cfg.type_order=book.types;
        *catalog=Arc::new(candidate);self.estimate=Some(stamp);self.model_rev+=1;Ok(())
    }
}
impl World{
    pub(crate) fn refresh_combat(&mut self,game:&Path)->Option<String>{
        self.refresh_consumers(game,true)
    }
    pub(crate) fn refresh_consumers(&mut self,game:&Path,read_tasks:bool)->Option<String>{
        let l=&mut self.listener;
        let before=(l.policy_rev,l.model_rev,l.bad_policy.clone(),l.issue.clone(),l.special_rev,l.bad_special.clone(),l.unit_rev,l.bad_units.clone(),l.defense_rev,l.bad_defense.clone());
        let (mode,dev)=(game.join("ModeSelect.xlsx"),game.join("DevMode.xlsx"));
        let development=[l.update_modes(&mode,&mut self.cfg),l.update_development(&dev,&mut self.cfg),
            l.update_nexgen(game,&mut self.cfg)].into_iter().flatten().reduce(|a,b|a+" "+&b);
        l.update_policy(game,&mut self.cfg);
        l.poll_special(game,&mut self.cfg,read_tasks);
        l.update_defense(game,&mut self.cfg);
        l.issue=l.update_model(game,&mut self.cfg,&mut self.catalog).err().map(|e|format!("{e:#}"));
        l.update_units(game,&mut self.cfg,&self.catalog.countries);
        let current=(l.policy_rev,l.model_rev,l.bad_policy.clone(),l.issue.clone(),l.special_rev,l.bad_special.clone(),l.unit_rev,l.bad_units.clone(),l.defense_rev,l.bad_defense.clone());
        let levels=self.refresh_levels(game,read_tasks);
        let development=[development,levels].into_iter().flatten().reduce(|a,b|a+" "+&b);
        if before==current{return development}
        let l=&self.listener;
        let msg=Some(development.map_or_else(String::new,|s|s+" ")+&format!("maneuver={} combat={} policy_error={:?} combat_error={:?}",l.policy_rev,l.model_rev,l.bad_policy,l.issue)+&format!(" special={} special_error={:?} units={} unit_error={:?}",l.special_rev,l.bad_special,l.unit_rev,l.bad_units)+&format!(" defense={} defense_error={:?}",l.defense_rev,l.bad_defense));
        if before.1!=current.1 {
            self.rebind_rules();
        }
        msg
    }
}

#[cfg(test)]
#[test]
fn cold_policy_books_fail_independently_and_can_recover(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let source=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let root=Path::new(&root).join("reload-receipts").join(format!("books-{}-{}",std::process::id(),
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir_all(root.join("data")).unwrap();
    fs::copy(source.join("../data/rulesmd.ini"),root.join("data/rulesmd.ini")).unwrap();
    for (n,broken,valid) in [
        (0,"DevMode.xlsx","ModeSelect.xlsx"),
        (1,"ModeSelect.xlsx","DevMode.xlsx"),
    ]{
        let game=root.join(n.to_string());
        fs::create_dir_all(&game).unwrap();
        for name in [policy_books::DEFENSE,"SuperWeapons.ini","spawn.ini",valid]{
            fs::copy(source.join(name),game.join(name)).unwrap();
        }
        if n==0{fs::write(game.join(broken),b"truncated").unwrap();}
        let mut cfg=Config::base(&game).unwrap();
        let (mut listener,catalog)=Listener::open(&game,&mut cfg).unwrap();
        assert_eq!(listener.mode_error.is_some(),n==1);
        assert_eq!(listener.dev_error.is_some(),n==0);
        let read=|data:&Data|policy_sheet(data,&catalog.countries,"Arabs").is_some_and(|r|!r.is_empty());
        assert_eq!(read(&cfg.mode),n==0);
        assert_eq!(read(&cfg.dev),n==1);
        fs::copy(source.join(broken),game.join(broken)).unwrap();
        let (mode,dev)=(game.join("ModeSelect.xlsx"),game.join("DevMode.xlsx"));
        assert_eq!(listener.update_modes(&mode,&mut cfg).is_some(),n==1);
        assert_eq!(listener.update_development(&dev,&mut cfg).is_some(),n==0);
        assert!(listener.mode_error.is_none()&&listener.dev_error.is_none());
        assert!(read(&cfg.mode)&&read(&cfg.dev));
    }
}

#[test]
fn configuration_reload_and_isolation(){
    use crate::brain::directions::{assignment,role,tests::replay_setup};
    use serde_json::Value;
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let base=root.join("reload-receipts").join(format!("{}-{}",std::process::id(),SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
    let game=base.join("YURI");let data=base.join("data");
    fs::create_dir_all(&game).unwrap();fs::create_dir_all(&data).unwrap();
    fs::copy(root.join("reference/data/rulesmd.ini"),data.join("rulesmd.ini")).unwrap();
    fs::copy(root.join("reference/YURI/Maneuver.ini"),game.join("Maneuver.ini")).unwrap();
    let [changes,rules]:[Vec<Value>;2]=serde_json::from_slice(&fs::read(root.join("reload.json")).unwrap()).unwrap();
    let (listener,original)=Listener::open(&game,&mut w.cfg).unwrap();
    w.listener=listener;w.catalog=original.clone();
    assert_eq!(w.listener.policy_rev,1);
    let mut s=GameState::default();
    s.houses.push(House{self_:1,array_index:1,faction:"Arabs".into(),type_array_index:6,..Default::default()});
    let make=|name:&str,ty|Object{pointer_technotypeclass:w.ids[name],pointer_house:1,object_type:ty,health:100,on_map:true,..Default::default()};
    let tank=make("HTNK",1);let dog=make("DOG",15);
    let empty=crate::special::Intel::default();
    // As in the reference input generator, give each simulated save a
    // distinct last-write instant, even on filesystems with coarse clocks.
    let save=|path:&Path,text:&str,seq:usize|{
        fs::write(path,text).unwrap();
        let at=SystemTime::UNIX_EPOCH+std::time::Duration::from_secs(1700000000+2*seq as u64);
        fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(at).unwrap();
    };
    for (i,r)in changes.iter().enumerate(){
        let text=r[0].as_str().unwrap();
        save(&game.join("Maneuver.ini"),text,i);
        let prev=w.listener.policy_rev;
        w.refresh_combat(&game);
        assert_eq!(w.listener.policy_rev>prev,r[1].as_bool().unwrap(),"scenario {i} text={text} {:?}",w.listener.bad_policy);
        assert_eq!(yes(get(&w.cfg.tactical,"Maneuver","Enabled")),r[2],"scenario {i}");
        for (k,val)in r[3].as_object().unwrap(){
            let got=get(&w.cfg.tactical,"Maneuver",k);
            if let Some(b)=val.as_bool(){assert_eq!(yes(got),b,"{i} {k}")}
            else{assert_eq!(got.parse::<f64>().unwrap(),val.as_f64().unwrap(),"{i} {k}")}
        }
        let snap=Snap::new(&empty,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        assert_eq!(role(&v,&tank),r[4][0],"scenario {i}");
        let n=assignment(&v,&tank).split(',').nth(1).map_or(0,|s|s.parse::<u32>().unwrap());
        assert_eq!(r[4][1],n,"scenario {i}");
    }
    let mut rejected=0;
    for (i,r)in rules.iter().enumerate(){
        for (j,key) in ["rulesmd.ini","spawnmap.ini","CombatEstimate.ini"].into_iter().enumerate(){
            if let Some(x)=r[j].as_str(){save(&game.join(key),x,i);}
        }
        let old=w.catalog.clone();
        w.refresh_combat(&game);
        assert_eq!(r[3],w.listener.issue.is_some(),"scenario {i} {r}");
        if w.listener.issue.is_some(){rejected+=1;assert!(Arc::ptr_eq(&old,&w.catalog));}
        let s=&w.catalog.settings;
        let settings=[s.high,s.screen,s.splash,s.max_frames as f64,s.close,s.strong,s.hold as f64,s.crush,s.controls as f64,s.weight];
        for (j,val)in settings.iter().enumerate(){assert_eq!(*val,r[4][j].as_f64().unwrap(),"{i} setting {j}");}
        let actual=w.profile(&tank).unwrap();
        assert_eq!(actual.weapons[0].damage,r[5].as_f64().unwrap(),"scenario {i}");
        assert_eq!(w.profile(&dog).unwrap().receive,r[6].as_f64().unwrap(),"scenario {i}");
        assert_eq!(original.get("120mm","Damage"),"90");
        let rev=w.listener.model_rev;
        assert_eq!(w.refresh_combat(&game),None);
        assert_eq!(w.listener.model_rev,rev);
    }
    println!("{} revisions accepted of {} policies, {} model settings incl {rejected} rejected",w.listener.policy_rev-1,changes.len(),rules.len());
}


#[cfg(test)]
#[test]
fn workbook_reloads_match_legacy_and_keep_last_valid_generation() {
    let Some(dir) = std::env::var_os("NX_XLSX_FIXTURES").map(std::path::PathBuf::from) else {return};
    let game=dir.join("runtime");
    let mut cfg=Config::base(&game).unwrap();
    let mut l=Listener::default();
    let legacy=dir.join("legacy");
    let (old_def,old_names)=ordered(&legacy.join("Defense.ini")).unwrap();
    let original=policy(&legacy.join("Maneuver.ini")).unwrap();
    let (special,order)=ordered(&legacy.join("SpecialTasks.ini")).unwrap();
    let update=|key:&str,from:&str| {
        fs::copy(dir.join(from).join(key),game.join(key)).unwrap();
    };
    for k in [MANEUVER,SPECIAL]{update(k,"original")}
    let defense=policy_books::DEFENSE;
    update(defense,"original");
    l.update_defense(&game,&mut cfg);
    assert_eq!(l.bad_defense,None);
    assert_eq!(cfg.defense,old_def);
    for country in ["Arabs","Nod","YuriCountry","French","GDI"]{
        let scoped=|names:&[String]|names.iter().filter(|k|k.starts_with(&format!("{country}."))).cloned().collect::<Vec<_>>();
        assert_eq!(scoped(&l.defense_names),scoped(&old_names));
    }
    update(defense,"changed");
    l.update_defense(&game,&mut cfg);
    assert_eq!(l.defense_rev,2);
    assert_eq!(cfg.defense["French.GTGCAN"]["Base"],"17");
    assert_eq!(cfg.defense["YuriCountry.YAGGUN*"]["Release"],"HomeLosingWithoutSensor,UnhandledIntruder");
    assert_eq!(cfg.defense["YuriCountry.YAGGUN"]["Feedback"],"-20");
    update(defense,"bad");
    l.update_defense(&game,&mut cfg);
    assert!(l.bad_defense.is_some());
    assert_eq!(l.defense_rev,2);
    assert_eq!(cfg.defense["French.GTGCAN"]["Base"],"17");
    update(defense,"original");
    l.update_defense(&game,&mut cfg);
    assert_eq!(l.defense_rev,3);
    assert_eq!(cfg.defense,old_def);
    l.update_policy(&game,&mut cfg);
    l.update_tasks(&game,&mut cfg);
    assert_eq!(l.bad_policy,None);
    assert_eq!(l.bad_special,None);
    assert_eq!(cfg.tactical,original);
    assert_eq!(cfg.special,special);
    assert_eq!(l.task_names,order);
    assert_eq!((l.policy_rev,l.special_rev),(1,1));
    let cache=game.join("Client/RA2AI/Maneuver.native");
    let mut mirror=policy_books::NativeSnapshot::start(&game).unwrap();
    let snapshot=||fs::read_to_string(&cache).unwrap();
    let first=snapshot();
    assert!(first.contains("RadiationStep=0.5\r\n")&&first.contains("RadiationAvoidRadius=30\r\n"));
    assert!(first.contains("[YuriCountry]\r\nTELE=YURITANK\r\n"));
    l.update_policy(&game,&mut cfg);
    l.update_tasks(&game,&mut cfg);
    assert_eq!((l.policy_rev,l.special_rev),(1,1));
    update(MANEUVER,"changed");
    fs::write(game.join(SPECIAL),b"incomplete zip").unwrap();
    l.update_policy(&game,&mut cfg);
    l.update_tasks(&game,&mut cfg);
    assert_eq!(l.bad_policy,None);
    assert!(l.bad_special.is_some());
    assert_eq!((l.policy_rev,l.special_rev),(2,1));
    assert_eq!(cfg.tactical["Arabs"]["HTNK"],"T1TANK,7");
    assert_eq!(cfg.tactical["Nod"]["HTNK"],"T1TANK,3");
    assert_eq!(cfg.tactical["Arabs"]["V3"],"DUMMY");
    assert_eq!(cfg.special,special);
    assert_eq!(l.task_names,order);
    mirror.refresh(&game).unwrap();
    let second=snapshot();
    assert!(second.contains("RadiationStep=0.75\r\n")&&second.contains("RadiationAvoidRadius=18\r\n"));
    assert!(second.contains("[YuriCountry]\r\nTELE=DUMMY\r\n"));
    update(MANEUVER,"bad");
    update(SPECIAL,"changed");
    l.update_policy(&game,&mut cfg);
    l.update_tasks(&game,&mut cfg);
    assert!(l.bad_policy.is_some());
    assert_eq!(l.bad_special,None);
    assert!(mirror.refresh(&game).is_err());
    assert_eq!(snapshot(),second);
    assert_eq!((l.policy_rev,l.special_rev),(2,2));
    assert_eq!(cfg.special["Arabs.CaptureOpening"]["Probability"],"0");
    assert!(!cfg.special["Arabs.CaptureOpening"].contains_key("Uses"));
    assert_eq!(cfg.special["Arabs.IronTeam"]["Uses"],"/");
    assert_eq!(cfg.special["Arabs.CaptureAgain"]["Uses"],"8");
    assert_eq!(cfg.special["Arabs.CaptureOpening"]["StartT"],"0");
    assert_eq!(l.task_names,order);
    let saved=cfg.special.clone();
    update(SPECIAL,"bad");
    l.update_tasks(&game,&mut cfg);
    assert!(l.bad_special.is_some());
    assert_eq!(cfg.special,saved);
    assert_eq!(l.special_rev,2);
    for k in [MANEUVER,SPECIAL]{update(k,"original")}
    l.update_policy(&game,&mut cfg);
    l.update_tasks(&game,&mut cfg);
    mirror.refresh(&game).unwrap();
    assert_eq!(snapshot(),first);
    assert_eq!((l.policy_rev,l.special_rev),(3,3));
    assert_eq!(cfg.tactical,original);
    assert_eq!(cfg.special,special);
    assert_eq!(l.task_names,order);
}
#[cfg(test)]
#[test]
fn xlsx_runtime_readers_use_the_installed_books(){
    let dir=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let (defense,defense_order)=policy_books::defense(&dir.join(policy_books::DEFENSE)).unwrap();
    assert_eq!(defense_order.len(),defense.len());
    assert!(defense.contains_key("Settings"));
    let roles=policy_books::maneuver(&dir.join(MANEUVER)).unwrap();
    let (tasks,order)=policy_books::tasks(&dir.join(SPECIAL)).unwrap();
    assert!(roles.contains_key("Maneuver")&&tasks.contains_key("Settings"));
    assert_eq!(order.len(),tasks.len());
    assert!(order.iter().all(|id|tasks.contains_key(id)));
}
