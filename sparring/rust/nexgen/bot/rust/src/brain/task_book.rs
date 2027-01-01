use super::*;
use task_draw::{Count,Draw};
#[path="yuri_tasks.rs"]
mod yuri_tasks;
#[path="anti_rush.rs"]
mod anti_rush;
#[path="loadout.rs"]
mod loadout;
#[path="sortie.rs"]
mod sortie;
#[path="raid_orders.rs"]
mod raid_orders;
use raid_orders::RaidState;
pub(super) use raid_orders::{RaidLeg,SalePass};
pub(super) use sortie::{Sortie,Trip};
use indexmap::IndexMap;

pub(super) type Key=(u32,u32);
pub(super) fn id(o:&Object)->Key{(o.pointer_self,o.unique_id)}
pub(super) fn lookup<'a>(v:&View<'a>,key:Key)->Option<&'a Object>{
    v.snap.index.get(&key.0).copied().filter(|o|o.unique_id==key.1&&o.health>0)
}
pub(super) fn can_enter(v:&View,b:&Object)->Option<bool>{
    let state=v.snap.intel;
    if v.f.abs_diff(state.frame)>150{return None}
    state.buildings.get(&b.pointer_self).filter(|e|e.0==b.unique_id).map(|a|a.1>0)
}
// A missing option has a false fallback. A present invalid option fails
// SpecialTasks.refresh before the ordinary unit menu is evaluated.
pub(super) fn enabled_setting(v:&View)->Option<bool>{
    let Some(raw)=v.task_settings().get("Settings").and_then(|m|m.get("Enabled")) else{return Some(false)};
    match raw.to_ascii_lowercase().as_str(){
        "1"|"yes"|"true"|"on"=>Some(true),
        "0"|"no"|"false"|"off"=>Some(false),
        _=>None,
    }
}
fn enabled(v:&View)->bool{enabled_setting(v)==Some(true)}
type Row=BTreeMap<String,String>;
#[cfg(test)]
fn partitions<'a>(w:&'a World,country:&str)->IndexMap<String,&'a Row>{
    task_rows(w,country,&w.cfg.special,&w.listener.task_names)
}
fn task_rows<'a>(w:&World,country:&str,table_in:&'a Ini,names:&[String])->IndexMap<String,&'a Row>{
    let countries=&w.catalog.countries;
    let mut prefixes=vec!["Default"];
    if countries.names.contains_key(country){
        if let Some(side)=countries.side(country).filter(|&side|side!=country){prefixes.push(side);}
        prefixes.push(country);
    }
    let mut table=IndexMap::new();
    for prefix in prefixes{
        for name in names{
            if let Some((a,k))=name.split_once('.'){
                if a==prefix{table.insert(k.to_owned(),&table_in[name]);}
            }
        }
    }
    table
}

#[derive(Debug,Eq,PartialEq,Clone,Copy)]
pub(super) enum Stage{New,Scheduled,WaitingHarv,Active,Assault,Done}
#[derive(Debug,Eq,PartialEq,Clone,Copy)]
pub(super) enum State{Waiting,Ordered,Producing,Active,Done,Lost}
pub(super) struct Request{
    pub reg:String,pub target:Option<Key>,pub state:State,pub unit:Option<Key>,pub returning:bool,
    sent:u32,baseline:HashSet<Key>,missing:Option<u32>,retained:bool,
}
impl Request{
    fn new(name:&str,target:Option<Key>)->Self{
        Self{reg:name.into(),target,unit:None,state:State::Waiting,returning:false,sent:0,baseline:HashSet::new(),missing:None,retained:false}
    }
    fn held(&self)->bool{!self.terminal()||self.retained}
    pub(in crate::brain) fn detach_truck(&mut self){
        if self.state!=State::Lost{self.state=State::Done;}
        self.retained=false;self.baseline.clear();
    }
    pub fn terminal(&self)->bool{matches!(self.state,State::Lost|State::Done)}
}
pub(super) struct Task{
    pub name:String,pub row:Row,pub stage:Stage,pub due:Option<u32>,pub attempt:u32,pub requests:Vec<Request>,
    pub goal:Option<Pos>,pub rally:Option<Pos>,pub sortie:Sortie,pub raid:RaidState,pub trucks:Option<Box<Trucks>>,
    rush:Option<Box<anti_rush::Rush>>,
}
impl Task{
    fn new(name:String,row:Row)->Self{
        Self{name,row,stage:Stage::New,due:None,attempt:1,requests:vec![],goal:None,rally:None,sortie:Default::default(),raid:Default::default(),trucks:None,rush:None}
    }
    fn get(&self,k:&str)->&str{self.row.get(k).map_or("",String::as_str)}
    pub fn action(&self)->&str{self.get("Action")}
    fn integer_setting(&self,key:&str,default:i64)->Result<Count>{
        let Some(text)=self.row.get(key)else{return Ok(Count::Small(default))};
        let invalid=||anyhow::anyhow!("ValueError {}.{key}: expected an integer",self.name);
        let text=text.trim();
        if text.is_ascii()&&!text.contains('_'){return Count::parse(text).ok_or_else(invalid)}
        let mut normalized=String::with_capacity(text.len());
        let mut after_digit=false;
        for (i,c) in text.chars().enumerate(){
            if i==0&&matches!(c,'+'|'-'){normalized.push(c);continue}
            if c=='_'&&after_digit{after_digit=false;continue}
            let d=crate::config::decimal_digit(c).ok_or_else(invalid)?;
            normalized.push((b'0'+d as u8)as char);
            after_digit=true;
        }
        if !after_digit{return Err(invalid())}
        Count::parse(&normalized).ok_or_else(invalid)
    }
    fn iron_orders(&self)->Result<Vec<Request>>{
        // range(int(...)) produces no entries for non-positive values.
        // In that case even a missing Unit is never read.
        let count=match self.integer_setting("Count",9)?{
            Count::Small(n) if n<=0=>return Ok(vec![]),
            Count::Wide(true,_)=>return Ok(vec![]),
            Count::Small(n)=>usize::try_from(n).ok(),
            Count::Wide(false,_)=>None,
        };
        let unit=self.required("Unit")?;
        let capacity=||anyhow::anyhow!("MemoryError {}.Count: team does not fit",self.name);
        let n=count.ok_or_else(capacity)?;
        let mut orders=Vec::new();
        orders.try_reserve_exact(n).map_err(|_|capacity())?;
        orders.resize_with(n,||Request::new(unit,None));
        Ok(orders)
    }
    fn repeatable(&self)->bool{
        let text=self.get("Uses").trim();
        if text=="/"{return true}
        // Python tests isdecimal before int, so a sign or a separator
        // is not a retry count. Only the comparison with attempt matters.
        let mut n=0u64;
        for c in text.chars(){
            let Some(d)=crate::config::decimal_digit(c)else{return false};
            n=n.saturating_mul(10).saturating_add(u64::from(d));
        }
        n>u64::from(self.attempt)
    }
    fn setting(&self,key:&str,default:f64)->Result<f64>{
        self.row.get(key).map_or(Ok(default),|s|crate::config::setting_float(s)
            .map_err(|e|anyhow::anyhow!("ValueError {}.{key}: {e}",self.name)))
    }
    fn frames(&self,key:&str)->Result<f64>{
        let n=(self.setting(key,0.)?*1260.).round_ties_even();
        anyhow::ensure!(!n.is_infinite(),"OverflowError {}.{key}",self.name);
        anyhow::ensure!(!n.is_nan(),"ValueError {}.{key}",self.name);
        Ok(n)
    }
    fn start_ready(&self,v:&View,opening:Option<u32>)->Result<bool>{
        let mut start=self.frames("StartT")?;
        if self.get("StartTrigger")=="OpeningMode"{
            let Some(f)=opening else{return Ok(false)};
            start+=f as f64;
        }
        Ok(v.f as f64>=start)
    }
    fn required(&self,key:&str)->Result<&str>{
        self.row.get(key).map(String::as_str).ok_or_else(||anyhow::anyhow!("KeyError {}.{key}",self.name))
    }
    fn next_attempt(&mut self,v:&View)->bool{
        if self.stage==Stage::Done{
            if !self.repeatable()||self.due.is_some_and(|d|v.f<=d){return false}
            self.requests.clear();self.goal=None;self.rally=None;self.sortie=Default::default();self.raid=Default::default();self.trucks=None;self.attempt+=1;self.stage=Stage::New;self.due=None;
        }
        !matches!(self.stage,Stage::Active|Stage::Assault)
    }
    // Retry, opening time and action-specific triggers have already passed.
    fn due(&mut self,v:&View,neighbors:&[u32])->Result<bool>{
        if self.stage==Stage::New{
            let mut random=Draw::task(v.snap.s.economy_session_id,v.h.self_,neighbors,&self.name,self.action(),self.attempt);
            let skip=random.unit()>=self.setting("Probability",1.)?;
            let window=self.frames("WindowT")?;
            anyhow::ensure!(window>=0.,"ValueError {}.WindowT",self.name);
            self.due=Some(v.f.saturating_add(random.inclusive(window as u32)));
            self.stage=if skip{Stage::Done}else{Stage::Scheduled};
        }
        Ok(self.stage==Stage::Scheduled&&self.due.is_some_and(|d|d<=v.f))
    }
    pub fn close(&mut self){
        self.stage=Stage::Done;
        // A rejected order ends the task and detaches its queues. Keep
        // the request's last observed state for the record.
        for r in &mut self.requests{r.retained=false;r.baseline.clear();}
    }
}

#[derive(Default)]
pub(super) struct Book{
    session:Option<(u64,u32)>,frame:Option<u32>,pub opening:Option<u32>,revision:u64,nation:String,
    survey:units::Alliances,origins:HashMap<u32,Pos>,pub tasks:IndexMap<String,Task>,
    home_groups:HashSet<Key>,
    rush_error:Option<String>,
    proposed:HashMap<u32,(usize,usize,HashSet<Key>)>,
    skipped_pass:HashSet<usize>,
    // Preserve the other queues from the same pass while the first one is in flight.
    follow:HashMap<usize,Vec<(usize,u32,Order,std::time::Instant,HashSet<Key>)>>,
    awaiting:HashMap<u32,(usize,usize,u32,std::time::Instant)>,
}
// WorldModel.houses_from_state excludes environmental houses, but keeps
// defeated opponents in the opening geography until the session changes.
fn opponent(me:&House,h:&House)->bool{
    me.self_!=h.self_&&!matches!(h.name.as_str(),"Neutral"|"Special")&&!matches!(h.faction.as_str(),"Neutral"|"Special")
    &&me.allies_mask&1u32.checked_shl(h.array_index as u32).unwrap_or(0)==0
    &&h.allies_mask&1u32.checked_shl(me.array_index as u32).unwrap_or(0)==0
}
fn claimable(v:&View,b:&Object,task:&Task)->Option<bool>{
    let owner=v.snap.s.houses.iter().find(|h|h.self_==b.pointer_house);
    let neutral=owner.is_none_or(|h|matches!(h.name.as_str(),"Neutral"|"Special"));
    let hostile=owner.is_some_and(|h|opponent(v.h,h));
    if !neutral&&(task.get("EnemyCloserReject")=="yes"||!hostile){return Some(false)}
    if task.action()=="Garrison"{
        Some(can_enter(v,b)?&&b.garrison_telemetry_version>0&&b.garrison_occupants.is_empty())
    }else{Some(task.get("Types").split(',').any(|n|v.w.name(b)==n))}
}

fn targets(v:&View,task:&Task,survey:&units::Alliances,bases:&mut HashMap<u32,Pos>,neighbors:&[u32])->Result<Option<Vec<Request>>>{
    if !survey.ready{return Ok(None)}
    let s=v.snap.s;
    let starts=&survey.starts;
    let capture=task.action()=="Capture";
    if capture&&starts.keys().any(|p|!bases.contains_key(p)){
        let mut yards=s.objects.iter().filter(|o|starts.contains_key(&o.pointer_house)&&live(o)&&o.object_type==6&&v.w.yard(v.w.name(o))).collect::<Vec<_>>();
        yards.sort_by_key(|b|(b.unique_id,b.pointer_self));
        for b in yards{
            let (x,y)=point(b);bases.entry(b.pointer_house).or_insert((x+1,y+1));
        }
    }
    let from=|p| {
        if !capture {return starts.get(&p)}
        if let Some(duel)=v.snap.duel.as_ref().filter(|d|d.enemy==p) {return duel.base.as_ref()}
        bases.get(&p).or_else(||starts.get(&p))
    };
    let team=|o|o==v.h.self_||neighbors.contains(&o);
    let land=&v.w.ground.survey;let nav=&v.w.nav;
    let mut candidates=vec![];
    for b in s.objects.iter().filter(|b|b.object_type==6&&live(b)){
        let Some(eligible)=claimable(v,b,task)else{return Ok(None)};
        if !eligible{continue}
        let pos=point(b);
        let route=|h:&House|from(h.self_).map(|&start|land.distance(nav,start,pos,false));
        let Some((d,_,owner))=s.houses.iter().filter(|h|!h.defeated&&team(h.self_))
            .filter_map(|h|route(h).map(|d|(d,h.array_index,h.self_))).min_by(|a,b|a.partial_cmp(b).unwrap())else{continue};
        // Radius is read only after an eligible site has a starting point.
        if d>task.setting("Radius",38.)?||owner!=v.h.self_{continue}
        if task.get("EnemyCloserReject")=="yes"&&s.houses.iter().any(|h|opponent(v.h,h)&&route(h).is_some_and(|x|x<d)){continue}
        if task.get("RequireClear")=="yes"&&s.objects.iter().any(|e|e.object_type!=6&&!e.in_limbo&&s.houses.iter().any(|h|h.self_==e.pointer_house&&opponent(v.h,h))&&ground::gap(ground::raw(e),ground::raw(b))<=6.){continue}
        candidates.push((d,id(b)));
    }
    candidates.sort_by(|x,y|x.partial_cmp(y).unwrap());
    let unit=if candidates.is_empty(){""}else{task.required("Unit")?};
    Ok(Some(candidates.into_iter().map(|(_,target)|Request::new(unit,Some(target))).collect()))
}

// The carrier and its rider are independent factory products. A request for
// the recipe itself can never produce a live transport.
type TruckMap=(u64,Vec<(u32,u32,u32,Pos)>);
#[derive(Default)]
pub(in crate::brain) struct Trucks{
    route:Option<(TruckMap,f64)>,
    pub trips:HashMap<usize,TruckTrip>,
}
impl Task{
    fn truck_trigger(&mut self,v:&View,survey:&units::Alliances)->Result<bool>{
        if !survey.ready||!v.w.defense_map_ready{return Ok(false)}
        let Some(&home)=survey.starts.get(&v.h.self_)else{return Ok(false)};
        let foes=v.snap.s.houses.iter().filter(|h|opponent(v.h,h)).map(|h|h.self_).collect::<HashSet<_>>();
        if foes.is_empty(){return Ok(false)}
        let mut teams=std::collections::BTreeSet::new();
        for &id in &foes{
            let mut group=survey.teams.iter().find(|g|g.contains(&id)).map(|g|g.iter().copied().filter(|p|foes.contains(p)).collect::<Vec<_>>()).unwrap_or_default();
            group.push(id);group.sort_unstable();group.dedup();
            if group.iter().any(|p|survey.starts.contains_key(p)){teams.insert(group);}
        }
        if teams.is_empty(){return Ok(false)}
        let mut own=vec![];let mut enemy=vec![];
        for obj in v.snap.s.objects.iter().filter(|b|b.object_type==6&&live(b)){
            if obj.pointer_house==v.h.self_{own.push(obj);}
            else if foes.contains(&obj.pointer_house){enemy.push(obj);}
        }
        if own.is_empty()||enemy.is_empty(){return Ok(false)}
        let survey_land=&v.w.ground.survey;let nav=&v.w.nav;
        let costs=survey_land.field(nav,home,true);
        let Some((dist,team))=teams.iter().map(|group|{
            let d=group.iter().filter_map(|p|survey.starts.get(p)).map(|&p|survey_land.at(nav,&costs,p,true)).fold(f64::INFINITY,f64::min);
            (d.to_bits(),group)
        }).min()else{return Ok(false)};
        if !f64::from_bits(dist).is_finite(){return Ok(false)}
        let eligible=v.snap.s.houses.iter().filter(|h|team.contains(&h.self_)).any(|h|match h.faction.as_str(){
            "YuriCountry"=>true,
            "Americans"|"Alliance"|"French"|"Germans"|"British"=>v.snap.s.objects.iter().any(|o|o.pointer_house==h.self_&&o.object_type!=6&&live(o)&&v.w.name(o)=="MGTK"),
            _=>false,
        });
        if !eligible{return Ok(false)}
        let key=(v.w.ground.revision,own.iter().chain(&enemy).map(|o|(o.pointer_house,o.pointer_self,o.unique_id,ground::raw(o))).collect::<Vec<_>>());
        let cache=&mut self.trucks.get_or_insert_with(Default::default).route;
        let length=if let Some((_,length))=cache.as_ref().filter(|(old,_)|*old==key){*length}else{
            let length=directions::fighter_routes(v,&own,&enemy).into_values().fold(f64::INFINITY,f64::min);
            *cache=Some((key,length));length
        };
        Ok(self.setting("MinRoute",68.)?<=length&&length.is_finite())
    }

    fn schedule_trucks(&mut self,v:&View,opening:Option<u32>,survey:&units::Alliances,waiting:bool)->Result<()>{
        if !self.next_attempt(v)||!self.start_ready(v,opening)?{return Ok(())}
        if self.stage==Stage::Scheduled&&self.due.is_some_and(|d|v.f<d){return Ok(())}
        if self.stage!=Stage::WaitingHarv{
            if !self.truck_trigger(v,survey)?{
                if self.stage==Stage::Scheduled{self.close();}
                return Ok(())
            }
            if !self.due(v,&[])?{return Ok(())}
        }
        if waiting{self.stage=Stage::WaitingHarv;return Ok(())}
        let product=self.required("Product")?;
        let valid=v.books.cfg.passengers.get(product).is_some_and(|r|r.vehicle=="HTK"&&r.crew==["DESO"])&&
            directions::truck_role(v,product);
        self.requests.clear();
        if valid{
            // Selection starts a fresh stream for this attempt after the miner wait.
            let mut draw=Draw::task(v.snap.s.economy_session_id,v.h.self_,&[],&self.name,"RadiationTruck",self.attempt);
            for _ in 0..=draw.inclusive(1){
                self.requests.push(Request::new("HTK",None));
                self.requests.push(Request::new("DESO",None));
            }
        }
        self.stage=if self.requests.is_empty(){Stage::Done}else{Stage::Active};
        Ok(())
    }
}
impl Brain{
    pub(in crate::brain) fn expire_trucks(&mut self,v:&View,p:&mut Plan){
        if !enabled(v){return}
        for t in self.tasks.tasks.values_mut().filter(|t|t.action()=="RadiationTruck"&&t.stage==Stage::Scheduled&&t.due.is_some_and(|d|v.f>=d)){
            match t.truck_trigger(v,&self.tasks.survey){
                Ok(false)=>t.close(),
                Ok(true)=>{},
                Err(e)=>{p.schedule_error=Some(e.to_string());return}
            }
        }
    }
    fn reserve_trucks(&mut self,v:&View,index:usize){
        if self.waiting_miner{return}
        let task=&self.tasks.tasks[index];
        if task.action()!="RadiationTruck"||task.stage!=Stage::Active||
            !task.requests.iter().skip(1).step_by(2).any(|r|r.state==State::Waiting){return}
        let mut pool=self.idle_riders(v,"DESO").into_iter();
        for rider in self.tasks.tasks[index].requests.iter_mut().skip(1).step_by(2).filter(|r|r.state==State::Waiting){
            let Some(key)=pool.next()else{break};
            rider.state=State::Active;rider.unit=Some(key);self.operations.members.insert(key);
        }
    }
}

impl Book{
    pub fn refresh(&mut self,v:&View,ops:&mut missions::Operations){
        let session=Some((v.snap.s.economy_session_id,v.h.self_));
        if session!=self.session{*self=Self{session,..Default::default()};}
        if self.frame.is_some_and(|f|f>v.f){return}
        self.frame=Some(v.f);self.proposed.clear();self.skipped_pass.clear();
        if v.snap.allies.ready{self.survey=v.snap.allies.clone();}
        if !enabled(v){return}
        if (v.w.catalog.countries.side(&v.h.faction)==Some("GDI")||v.h.faction=="Arabs"||
            self.tasks.values().any(|t|t.action()=="RadiationTruck"&&t.stage!=Stage::Done))&&v.snap.troops.ready(v.f){
            self.home_groups.clear();
            let radius=get(&v.books.cfg.tactical,"Maneuver","BaseRadius").parse::<f64>().unwrap_or(6.);
            let owners=v.snap.allies.cohort(v.snap.s,v.h);
            let roots=v.snap.s.objects.iter().filter(|b|b.object_type==6&&live(b)&&owners.contains(&b.pointer_house)).collect::<Vec<_>>();
            for group in v.snap.troops.list.iter().filter(|g|g.owner==v.h.self_){
                let members=||group.members.iter().filter_map(|p|v.snap.index.get(p).copied());
                if members().any(|u|roots.iter().any(|b|clearance::bounds_distance(super::ground::raw(u),point(b),v.w.size(b.pointer_technotypeclass))<=radius)){
                    self.home_groups.extend(members().map(id));
                }
            }
        }
        let (settings,names,rev)=v.snap.tasks_for(v.h.self_);
        if self.revision!=rev||self.nation!=v.h.faction{
            for (name,row)in task_rows(v.w,&v.h.faction,settings,names){
                self.tasks.entry(name.clone()).or_insert_with(||Task::new(name,row.clone()));
            }
            self.nation.clone_from(&v.h.faction);self.revision=rev;
        }
        for t in self.tasks.values_mut(){
            if !matches!(t.stage,Stage::Active|Stage::Assault){continue}
            let mut copies=Vec::new();
            let preparing=t.action()=="PrepareBrutes";
            let boarding=matches!(t.action(),"Loadout"|"RadiationTruck"|"IslandCapture"|"AlliedTheft"|"ChronoTeam");
            for r in &mut t.requests{
                if !r.held(){continue}
                if r.state==State::Ordered{
                    let mut found=None;
                    for o in v.snap.s.objects.iter().filter(|o|o.pointer_house==v.h.self_&&o.health>0&&!r.baseline.contains(&id(o))&&v.w.name(o)==r.reg){
                        let blocked=!v.snap.s.factories.iter().any(|f|f.owner==v.h.self_&&f.object==o.pointer_self);
                        let candidate=(blocked,o.unique_id,o.pointer_self);
                        if found.is_none_or(|q|candidate<q){found=Some(candidate);}
                    }
                    if let Some((_,n,p))=found{
                        r.unit=Some((p,n));r.state=State::Producing;
                        if !preparing{r.baseline.clear();}
                    }else if v.f.saturating_sub(r.sent)>300{r.state=State::Waiting;}
                }
                if let Some(key)=r.unit{
                    if preparing&&r.state==State::Producing{
                        r.bind_clones(v,&ops.members,&mut copies);
                    }
                    if let Some(u)=lookup(v,key).filter(|u|u.pointer_house==v.h.self_){
                        r.missing=None;if live(u)&&r.state==State::Producing{r.state=State::Active;}
                    }else{
                        // Pending production and the membership lease are independent.
                        // A transport can hide a confirmed product for 90 frames.
                        if r.state==State::Producing{r.state=State::Lost;}
                        if !boarding||v.f.saturating_sub(*r.missing.get_or_insert(v.f))>=90{
                            r.state=State::Lost;r.retained=false;
                        }else if r.state==State::Lost{r.retained=true;}
                    }
                    if preparing && r.state!=State::Producing{r.baseline.clear();}
                }
            }
            t.requests.extend(copies);
        }
        self.rush_error=None;
        self.observe_rush(v);
        // Keep the submission timer through early identity binding. Otherwise a
        // lost receipt can keep Brain::producing busy forever after delivery.
        self.publish(ops);
    }
    pub fn publish(&self,ops:&mut missions::Operations){
        ops.members.clear();
        for t in self.tasks.values().filter(|t|matches!(t.stage,Stage::Active|Stage::Assault)){
            ops.members.extend(t.requests.iter().filter(|r|r.held()).filter_map(|r|r.unit));
        }
    }
    pub(super) fn request_power(&mut self,v:&View,blocked:bool,need:bool){
        let name="DefensePower";
        if let Some(t)=self.tasks.get_mut(name).filter(|t|t.stage==Stage::Active){
            // Never spend an infantry slot on a reactor that disappeared while
            // waiting for the queue. A paid product keeps its original receipt.
            if t.action()=="Power"{
                if let Some(r)=t.requests.first_mut().filter(|r|!r.terminal()){
                    if !r.target.and_then(|k|lookup(v,k)).is_some_and(|b|live(b)&&b.pointer_house==v.h.self_&&b.object_type==6){
                        if let Some(target)=need.then(||power::slot(v)).flatten(){
                            r.target=Some(target);
                        }else if r.state==State::Waiting{
                            t.close();
                        }
                    }
                }
            }
            return
        }
        if blocked||!need{return}
        let Some(target)=power::slot(v)else{return};
        let mut t=Task::new(name.into(),Row::from([("Action".into(),"Power".into()),("Unit".into(),"INIT".into())]));
        t.stage=Stage::Active;t.requests.push(Request::new("INIT",Some(target)));
        self.tasks.insert(name.into(),t);
    }
    fn iron_trigger(v:&View,survey:&units::Alliances,waiting:bool)->bool{
        if waiting||!survey.ready||!v.own.iter().any(|b|b.object_type==6&&v.w.name(b)=="NAIRON"){return false}
        let Some(&home)=survey.starts.get(&v.h.self_)else{return false};
        let mut groups=std::collections::BTreeSet::new();
        for h in v.snap.s.houses.iter().filter(|h|opponent(v.h,h)){
            let mut group=survey.teams.iter().find(|g|g.contains(&h.self_)).cloned().unwrap_or_else(||vec![h.self_]);
            group.sort_unstable();
            groups.insert(group);
        }
        if groups.is_empty(){return false}
        let land=&v.w.ground.survey;
        let nav=&v.w.nav;
        let field=land.field(nav,home,true);
        let nearest=groups.iter().min_by_key(|g|g.iter().filter_map(|p|survey.starts.get(p))
            .map(|&p|land.at(nav,&field,p,true).to_bits()).min().unwrap_or(f64::INFINITY.to_bits()));
        nearest.is_some_and(|owners|v.snap.s.houses.iter().any(|h|owners.contains(&h.self_)&&matches!(h.faction.as_str(),"French"|"YuriCountry")))
    }
    fn schedule(&mut self,v:&View,waiting:bool)->Result<()>{
        let neighbors=self.survey.teams.iter().find(|g|g.contains(&v.h.self_)).map(|g|g.iter().copied().filter(|&o|o!=v.h.self_).collect::<Vec<_>>()).unwrap_or_default();
        for (index,t) in self.tasks.values_mut().enumerate(){
            if t.stage==Stage::Done&&(self.follow.contains_key(&index)||self.awaiting.values().any(|x|x.0==index)||t.action().is_empty()){
                // _next_attempt checks the limit and clock first, then Action and
                // the raid deadline, before testing receipts or replacing the team.
                if !t.repeatable()||t.due.is_some_and(|d|v.f<=d){continue}
                if t.required("Action")?=="ChaosRaid"&&t.chaos_expired(v.f)?{continue}
                if self.follow.contains_key(&index)||self.awaiting.values().any(|x|x.0==index){continue}
            }
            if matches!(t.action(),"PrepareBrutes"|"ChaosRaid"){
                t.schedule_yuri(v,self.opening,&neighbors,waiting)?;continue
            }
            if matches!(t.action(),"ChronoTeam"|"AlliedTheft"|"Theft"){t.schedule_transport(v,self.opening,&neighbors,waiting)?;continue}
            if t.action()=="IslandCapture"{t.schedule_island(v,self.opening,&neighbors)?;continue}
            if t.action()=="Iron"{
                if !t.next_attempt(v)||!t.start_ready(v,self.opening)?{continue}
                if !Self::iron_trigger(v,&self.survey,waiting){
                    if t.stage==Stage::Scheduled&&t.due.is_some_and(|f|v.f>=f){t.close();}
                    continue
                }
                if t.due(v,&neighbors)?{
                    t.requests=t.iron_orders()?;
                    t.stage=if t.requests.is_empty(){Stage::Done}else{Stage::Active};
                }
                continue
            }
            if t.action()=="RadiationTruck"{
                t.schedule_trucks(v,self.opening,&self.survey,waiting)?;continue
            }
            if matches!(t.action(),"Loadout"|"Power"|"AntiRush"){continue}
            if !t.next_attempt(v)||!t.start_ready(v,self.opening)?{continue}
            // Absent and explicitly empty actions have different scheduling rules.
            if matches!(t.required("Action")?,"AssignBrutes"|"MastermindOverload"|"ControlledCaptives"){continue}
            if t.due(v,&neighbors)?{
                if matches!(t.action(),"Capture"|"Garrison"){
                    let Some(requests)=targets(v,t,&self.survey,&mut self.origins,&neighbors)? else{continue};
                    t.requests=requests;
                }
                t.stage=if t.requests.is_empty(){Stage::Done}else{Stage::Active};
            }
        }
        Ok(())
    }
    pub(super) fn partner_reserved(&self,w:&World,k:usize)->bool{
        self.follow.values().flatten().any(|(_,_,order,_,_)|
            w.types.get(&order.target).is_some_and(|other|queue(other)==k))
    }
    pub fn sent(&mut self,target:u32,f:u32){
        if let Some((i,j,baseline))=self.proposed.remove(&target){
            self.awaiting.insert(target,(i,j,f,std::time::Instant::now()));
            let t=&mut self.tasks[i];
            if t.action()=="RadiationTruck"&&t.requests[j].terminal(){return}
            let r=&mut t.requests[j];
            r.sent=f;r.baseline=baseline;r.state=State::Ordered;
        }
    }
    // A ring slot and a type pointer can both be reused. Only the receipt
    // from this submission can reject a still-unbound product.
    fn receipt(&mut self,target:u32,frame:u32,status:u8,code:i32)->Option<usize>{
        let &(i,j,at,_)=self.awaiting.get(&target)?;
        if at!=frame{return None}
        self.awaiting.remove(&target);
        // Retire a detached pair's ring slot without cancelling the surviving pair.
        if self.tasks[i].action()=="RadiationTruck"&&self.tasks[i].requests.get(j).is_none_or(|r|r.terminal()){return None}
        if status!=1{self.follow.remove(&i);}
        let t=&mut self.tasks[i];
        let r=t.requests.get_mut(j)?;
        // The engine can publish an object before the command collector sees
        // its reply. Withdraw this attempt's forecast on every failure. Keep
        // an actual product bound on transient failure so it is not reordered.
        if r.sent!=frame||t.stage!=Stage::Active||status==1{return None}
        if status==2&&code== -5{
            t.close();
        }else if r.state==State::Ordered{
            r.state=State::Waiting;
            r.baseline.clear();
        }
        Some(i)
    }
    #[cfg(test)]
    pub fn test_ack(&mut self,target:u32,ok:bool){
        let frame=self.awaiting[&target].2;
        self.receipt(target,frame,if ok{1}else{2},if ok{0}else{-5});
    }
}
impl Brain{
    fn withdraw_task_budget(&mut self,w:&World,i:usize){
        for r in &self.tasks.tasks[i].requests{
            let Some(t)=w.by(&r.reg)else{continue};
            let k=queue(t);
            if self.production.task_owner[k]==Some((i,self.tasks.tasks[i].attempt)){
                self.production.task_owner[k]=None;
                self.production.orders[k]=None;
                self.production.budget[k].clear();
            }
        }
    }
    pub(super) fn task_reply(&mut self,w:&World,r:&Receipt){
        if let Some(i)=self.tasks.receipt(r.order.target,r.frame,r.status,r.code){
            self.withdraw_task_budget(w,i);
        }
    }
    pub(crate) fn task_unpublished(&mut self,w:&World,target:u32){
        if let Some(&(i,_,_))=self.tasks.proposed.get(&target){
            self.tasks.skipped_pass.insert(i);
            self.tasks.follow.remove(&i);
            self.withdraw_task_budget(w,i);
        }
    }
    pub(crate) fn independent_start(&self,target:u32)->bool{
        !self.tasks.proposed.contains_key(&target)
    }
    pub(crate) fn task_deferred(&self,target:u32)->bool{
        self.tasks.proposed.get(&target).is_some_and(|&(i,_,_)|
            self.tasks.skipped_pass.contains(&i) || self.tasks.awaiting.values().any(|&(pending,_,_,_)|pending==i))
    }
    pub(crate) fn hold_partner(&mut self,q:Order,start:std::time::Instant){
        if let Some((i,j,known))=self.tasks.proposed.remove(&q.target) {
            if self.tasks.skipped_pass.contains(&i){return}
            let same=self.tasks.tasks[i].attempt;
            let wait=self.tasks.follow.entry(i).or_default();
            if !wait.iter().any(|&(other,a,_,_,_)|other==j&&a==same) {
                wait.push((j,same,q,start,known));
            }
        }
    }
    pub(crate) fn partner(&mut self,w:&World,r:&Receipt)->Option<(Order,std::time::Instant)>{
        if r.order.op!=1 || r.status!=1 || self.producing.get(&r.order.target)!=Some(&r.frame){return None}
        let &(i,_,at,_)=self.tasks.awaiting.get(&r.order.target)?;
        if at!=r.frame{return None}
        let wait=self.tasks.follow.get_mut(&i)?;
        let (j,attempt,q,when,known)=wait.remove(0);
        if wait.is_empty(){self.tasks.follow.remove(&i);}
        let t=&self.tasks.tasks[i];
        if t.stage!=Stage::Active || t.attempt!=attempt || !t.requests.get(j).is_some_and(|req|
            req.state==State::Waiting && w.producible(&req.reg).is_some_and(|ty|ty.pointer_self==q.target)) {
            self.tasks.follow.remove(&i);return None
        }
        self.tasks.proposed.insert(q.target,(i,j,known));
        Some((q,when))
    }
    // Only the upstream asynchronous transport tests have a wall-clock timeout.
    #[cfg(test)]
    pub(crate) fn expire_orders(&mut self,w:&World,now:std::time::Instant){
        if self.tasks.awaiting.is_empty(){return}
        let due=self.tasks.awaiting.iter().filter_map(|(&tp,&(_,_,at,start))|
            (now.saturating_duration_since(start)>=std::time::Duration::from_secs(2)).then_some((tp,at)))
            .collect::<Vec<_>>();
        for (target,frame) in due{
            if self.producing.get(&target)!=Some(&frame){continue}
            self.producing.remove(&target);
            if let Some(i)=self.tasks.receipt(target,frame,0,0){self.withdraw_task_budget(w,i);}
        }
    }
    pub(super) fn order_tasks(&mut self,v:&View,p:&mut Plan,busy:&mut [bool;6]){
        if !enabled(v){return}
        if let Some(e)=self.tasks.rush_error.take(){p.schedule_error=Some(e);return}
        self.tasks.request_power(v,busy[0],self.power.requested||self.defense_needs_power(v));
        if let Err(e)=self.tasks.schedule(v,self.waiting_miner){
            p.schedule_error=Some(e.to_string());
            return
        }
        self.bind_flight(v);
        self.queue_assembly(v);
        // Reservations belong to a particular task. A task whose remaining
        // team is no longer buildable releases its share before lower
        // priorities are considered. The factory and receipt guards in busy
        // stay independent of these logical reservations.
        let mut pending=[0usize;6];
        for waiting in self.tasks.follow.values(){
            for (_,_,q,_,_) in waiting{
                if let Some(ty)=v.w.types.get(&q.target){pending[queue(ty)]+=1;}
            }
        }
        for t in self.tasks.tasks.values().filter(|t|t.stage==Stage::Active){
            for r in t.requests.iter().filter(|r|matches!(r.state,State::Ordered|State::Producing)){
                if let Some(ty)=v.w.by(&r.reg){pending[queue(ty)]+=1;}
            }
        }
        let mut handled=[false;6];
        let mut priorities:Vec<_>=(0..self.tasks.tasks.len()).collect();
        priorities.sort_by_key(|&i|{
            let t=&self.tasks.tasks[i];
            (t.action()=="Loadout",t.action()!="Power",t.action()!="AntiRush",t.get("Counter").is_empty())
        });
        for i in priorities{
            self.reserve_trucks(v,i);
            let t=&mut self.tasks.tasks[i];
            if t.stage!=Stage::Active{continue}
            if matches!(t.action(),"PrepareBrutes"|"ChaosRaid"){
                match t.queue_yuri(v,self.waiting_miner,self.tasks.awaiting.values().any(|a|a.0==i)){
                    Ok(true)=>(),
                    Ok(false)=>continue,
                    Err(e)=>{p.schedule_error=Some(e.to_string());return}
                }
            }
            if self.waiting_miner&&matches!(t.action(),"Theft"|"AlliedTheft"|"ChronoTeam"|"RadiationTruck"){continue}
            let mut waiting=vec![];let mut missing=None;
            for (j,r)in t.requests.iter().enumerate().filter(|(_,r)|r.state==State::Waiting){
                let ty=v.w.producible(&r.reg);
                if !self.production.permits(&r.reg)||ty.is_none_or(|ty|!v.unit_eligible(ty)){
                    missing=Some(ty);break
                }
                let ty=ty.unwrap();let q=queue(ty);
                if !waiting.iter().any(|&(_,n,_)|n==q){waiting.push((j,q,ty));}
            }
            if let Some(ty)=missing{
                if matches!(t.action(),"Capture"|"Garrison")&&ty.is_some_and(|t|queue(t)==2)&&!v.own.iter().any(|b|matches!(v.w.name(b),"NAHAND"|"GAPILE"|"YABRCK")){continue}
                for r in t.requests.iter().filter(|r|matches!(r.state,State::Ordered|State::Producing)){
                    if let Some(ty)=v.w.by(&r.reg){pending[queue(ty)]-=1;}
                }
                if let Some(waiting)=self.tasks.follow.remove(&i){
                    for (_,_,q,_,_) in waiting{
                        if let Some(ty)=v.w.types.get(&q.target){pending[queue(ty)]-=1;}
                    }
                }
                t.close();continue
            }
            let attempt=t.attempt;let loadout=t.action()=="Loadout";let regular=t.get("Counter").is_empty();
            for (j,q,ty)in waiting{
                if handled[q]{continue}
                if loadout && (self.production.counter_queue[q] ||
                    self.production.miner_queue[q] && regular){continue}
                handled[q]=true;
                if pending[q]>0{
                    self.production.orders[q]=None;
                    continue
                }
                // The next forecast includes a chosen special order even if
                // a different product still occupies the factory this turn.
                let choice=production::Choice::one(&ty.reg_id,1.);
                self.production.orders[q]=Some(choice.clone());
                self.production.budget[q]=vec![choice];
                self.production.task_owner[q]=Some((i,attempt));
                if busy[q]{continue}
                if self.start_selected_unit(v,ty,p){
                    let ids=v.snap.s.objects.iter().filter(|o|o.pointer_house==self.ptr).map(id).collect();
                    self.tasks.proposed.insert(ty.pointer_self,(i,j,ids));
                }
            }
        }
        for (i,x)in pending.into_iter().enumerate(){busy[i]|=x>0 || handled[i];}
        self.tasks.publish(&mut self.operations);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::tests::replay_setup;
    #[test]
    fn scheduled_task_table(){
        let Some((mut world,dir))=replay_setup()else{return};
        let cases=land::cases().unwrap();
        let mut count=0;
        for pair in cases[2].as_array().unwrap(){
            let country=pair[0].as_str().unwrap();
            let mut table=partitions(&world,country);
            // land.json.gz predates the Soviet rush response. Keep checking
            // every historical row and its order, plus the full new row.
            let extra=table.shift_remove("AntiRush");
            if matches!(country,"Africans"|"Arabs"|"Confederation"|"Russians"|"Nod"){
                assert_eq!(serde_json::json!(extra),serde_json::json!({
                    "Action":"AntiRush","Uses":"/","Probability":"1","Unit":"DRON",
                    "Product":"NALASR","MinRoute":"60","Radius":"15","MaxValue":"5000",
                    "Types":"HTNK,MTNK,LTNK,MGTK,APOC,TTNK,TNKD,SREF,YTNK,TELE"
                }),"{country}");
            }else{assert!(extra.is_none(),"{country}");}
            let result=table.into_iter().collect::<Vec<_>>();
            assert_eq!(serde_json::json!(result),pair[1],"{country}");count+=result.len();
        }
        assert_eq!(count,73);
        use std::{fs,time::{SystemTime,UNIX_EPOCH}};
        let folder=dir.parent().unwrap().join("reload-receipts").join(format!("tasks-{}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&folder).unwrap();
        let file=folder.join("SpecialTasks.ini");
        let mut config=reload::Listener::default();
        let mut fresh=|data:&str,w:&mut World|{
            fs::write(&file,data).unwrap();
            config.update_tasks(&folder,&mut w.cfg);
            w.listener.task_names.clone_from(&config.task_names);config.special_rev
        };
        assert_eq!(fresh("[Settings]\nEnabled=yes\n[Default.One]\nA=1\nB=2\n[Nod.Two]\nPriority=0\n[Arabs.One]\nD=4",&mut world),1);
        let read=|w:&World|serde_json::json!(partitions(&w,"Arabs").into_iter().collect::<Vec<_>>());
        let expected=serde_json::json!([["One",{"D":"4"}],["Two",{"Priority":"0"}]]);
        assert_eq!(read(&world),expected);
        for raw in ["[Arabs.First]\nfoo\n","[Default.Bad]\n[Default.Bad]\n","[Settings]\nEnabled=yes\nEnabled=no\n"]{
            assert_eq!(fresh(raw,&mut world),1);assert_eq!(read(&world),expected);
        }
        assert_eq!(fresh("[Default.One]\nA=5\n[Arabs.Two]\nPriority=7\n",&mut world),2);
        assert_eq!(read(&world),serde_json::json!([["One",{"A":"5"}],["Two",{"Priority":"7"}]]));
    }
}


#[cfg(test)]
#[test]
fn scheduled_task_targets(){
    use crate::brain::directions::{tests::replay_setup,fixtures::{map,state}};
    use serde_json::{Value,json,from_value as dec};
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("task-targets.json")).unwrap()).unwrap();
    let mut issues=0;let mut total=0;
    for r in &cases{
        let mut s=state(&mut w,r);
        for h in &mut s.houses{h.name=dec(r["player_names"][h.self_ as usize-1].clone()).unwrap();}
        let mut intel=crate::special::Intel::default();
        intel.frame=dec(r["sensor"].clone()).unwrap();
        for (p,n,enabled,max,used,capture)in dec::<Vec<(u32,u32,i32,i32,i32,i32)>>(r["buildings"].clone()).unwrap(){
            intel.buildings.insert(p,(n,if enabled>0{max-used}else{0},capture>0));
        }
        for (p,version,num)in dec::<Vec<(u32,u32,usize)>>(r["terrain"].clone()).unwrap(){
            let b=s.objects.iter_mut().find(|o|o.pointer_self==p).unwrap();
            b.garrison_telemetry_version=version;b.garrison_occupants.resize(num,Default::default());
        }
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let starts=dec::<Vec<(u32,Pos)>>(r["starts"].clone()).unwrap().into_iter().collect();
        let survey=units::Alliances{ready:r["ready"]==true,starts,..Default::default()};
        let mut origins:HashMap<u32,Pos>=dec::<Vec<(u32,Pos)>>(r["initial"].clone()).unwrap().into_iter().collect();
        let t=Task::new(dec(r["name"].clone()).unwrap(),dec(r["row"].clone()).unwrap());
        if r==&cases[36]{
            let mut row=t.row.clone();
            row.insert("Radius".into(),"０".into());
            row.remove("Unit");
            let mut variant=Task::new(t.name.clone(),row);
            let mut scratch=origins.clone();
            assert!(targets(&v,&variant,&survey,&mut scratch,&[3]).unwrap().unwrap().is_empty());
            variant.row.insert("Radius".into(),"1_0".into());
            assert!(targets(&v,&variant,&survey,&mut scratch,&[3]).err().unwrap().to_string().contains("KeyError"));
            variant.row.insert("Unit".into(),"SENGINEER".into());
            assert_eq!(targets(&v,&variant,&survey,&mut scratch,&[3]).unwrap().unwrap().len(),2);
            variant.row.insert("Radius".into(),"oops".into());
            assert!(targets(&v,&variant,&units::Alliances::default(),&mut scratch,&[3]).unwrap().is_none());
            assert!(targets(&v,&variant,&survey,&mut scratch,&[3]).err().unwrap().to_string().contains("ValueError"));
        }
        let got=targets(&v,&t,&survey,&mut origins,&[3]).unwrap().map(|rows|rows.into_iter().map(|r|r.target.unwrap()).collect::<Vec<_>>());
        let mut bases=origins.into_iter().collect::<Vec<_>>();bases.sort_unstable();
        if json!(got)!=r["expected"]||json!(bases)!=r["after"]{
            issues+=1;eprintln!("{} {} {got:?} {bases:?} want {} {}",t.name,r["case"],r["expected"],r["after"]);
        }
        if let Some(list)=got{total+=list.len();}
    }
    eprintln!("{} target cases {total} requests {issues} differences",cases.len());
    assert_eq!((cases.len(),issues),(108,0));
}

#[cfg(test)]
pub(super) fn example(action:&str,reg:&str,unit:Key,target:Key)->Task{
    let mut t=Task::new(format!("{action}Example"),Row::from([("Action".into(),action.into())]));
    let mut r=Request::new(reg,Some(target));r.unit=Some(unit);r.state=State::Active;
    t.requests.push(r);t.stage=Stage::Active;t
}
#[cfg(test)]
#[path="cycle_tests.rs"]
mod cycles;

#[cfg(test)]
pub(super) fn try_raid_again(task:&mut Task,v:&View,miner:bool){
    task.schedule_yuri(v,None,&[],miner).unwrap();
}

#[cfg(test)]
#[test]
fn entry24_power_reactor_lost_before_order(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/valley-cash-aim70");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let read=|f:u32|GameState::decode(&*std::fs::read(root.join(format!("resume24/entry24/power{f}.pb"))).unwrap()).unwrap();
    let old=(523672752,1255703);let new=(515807312,1259980);
    let name="DefensePower";
    let mut assertions=0;
    for (f,age,condition) in [(11220,0,0),(12176,0,0),(12578,0,0),(12578,151,0),(12578,150,0),
                              (12578,0,1),(12578,0,2),(12578,0,3),(12578,0,4),(12578,0,5)]{
        let mut s=read(f);
        if f==12578{
            let b=s.objects.iter_mut().find(|o|id(o)==new).unwrap();
            match condition{1=>b.pointer_house=0,2=>b.unique_id+=1,3=>b.health=0,4=>b.in_limbo=true,_=>()}
        }
        let mut intel=crate::special::Intel::default();
        intel.frame=f-age;
        intel.reactors=vec![(old.0,old.1,6,2,5),(new.0,new.1,6,if condition==5{5}else{0},5)];
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==6).unwrap());
        let valid=f==12578&&age<=150&&condition==0;
        assert_eq!(power::slot(&v),if f==11220{Some(old)}else{valid.then_some(new)},"frame {f} condition={condition} age={age}");
        for blocked in [false,true]{
            for state in [State::Waiting,State::Ordered,State::Producing,State::Active]{
                let mut book=Book::default();
                let mut t=Task::new(name.into(),Row::from([("Action".into(),"Power".into())]));
                t.stage=Stage::Active;
                let mut r=Request::new("INIT",Some(old));
                r.state=state;r.sent=11382;
                if matches!(state,State::Producing|State::Active){r.unit=Some((515641072,1260536));}
                t.requests.push(r);book.tasks.insert(name.into(),t);
                book.request_power(&v,blocked,true);
                let t=&book.tasks[name];let q=&t.requests[0];
                if f==11220{assert_eq!(q.target,Some(old));assert_eq!(t.stage,Stage::Active);}
                else if valid{assert_eq!(q.target,Some(new));assert_eq!(t.stage,Stage::Active);}
                else if state==State::Waiting{assert_eq!(t.stage,Stage::Done,"stale waiting order f={f}");}
                else{assert_eq!(t.stage,Stage::Active);assert_eq!(q.target,Some(old));}
                assert_eq!(q.state,state);
                if state!=State::Waiting{assert_eq!(q.sent,11382);}
                if matches!(state,State::Producing|State::Active){assert_eq!(q.unit,Some((515641072,1260536)));}
                assertions+=1;
            }
        }
    }
    assert_eq!(assertions,80);
}

#[cfg(test)]
#[test]
fn team27_count_deadline_and_pending_retry(){
    let mut t=Task::new("IronTeam".into(),Row::from([("Unit".into(),"DRON".into())]));
    assert_eq!(t.iron_orders().unwrap().len(),9);
    for (input,n) in [("０３",3),("0_2",2),("  +2 ",2),("-1",0),("0",0)]{
        t.row.insert("Count".into(),input.into());
        let orders=t.iron_orders().unwrap();
        assert_eq!(orders.len(),n);
        assert!(orders.iter().all(|r|r.reg=="DRON"&&r.state==State::Waiting));
    }
    for input in ["bad","1.0","1__2",""]{
        t.row.insert("Count".into(),input.into());
        assert!(t.iron_orders().err().unwrap().to_string().starts_with("ValueError"));
    }
    t.row.remove("Unit");
    t.row.insert("Count".into(),"-1".into());assert!(t.iron_orders().unwrap().is_empty());
    t.row.remove("Count");assert!(t.iron_orders().err().unwrap().to_string().starts_with("KeyError"));
    t.row.insert("Action".into(),"ChaosRaid".into());
    for (value,f) in [("０.５",630),("0.0_5",63)]{
        t.row.insert("BeforeT".into(),value.into());
        assert!(!t.chaos_expired(f-1).unwrap());assert!(t.chaos_expired(f).unwrap());
    }
    t.row.insert("BeforeT".into(),"bad".into());assert!(t.chaos_expired(630).is_err());
    t.row.insert("BeforeT".into(),"nan".into());assert!(!t.chaos_expired(6300).unwrap());
    let Some((mut w,_))=directions::tests::replay_setup()else{return};
    directions::fixtures::map(&mut w,false);
    let s=GameState{current_frame:64,houses:vec![House{self_:1,array_index:1,..Default::default()}],..Default::default()};
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let mut b=Book::default();t.stage=Stage::Done;t.due=Some(63);t.row.remove("Action");
    t.row.insert("Uses".into(),"2".into());b.tasks.insert(t.name.clone(),t);
    b.awaiting.insert(1,(0,0,63,std::time::Instant::now()));
    assert!(b.schedule(&v,false).unwrap_err().to_string().starts_with("KeyError"));
    assert_eq!(b.tasks[0].stage,Stage::Done);assert_eq!(b.tasks[0].attempt,1);
    b.tasks[0].row.insert("Action".into(),"ChaosRaid".into());
    b.tasks[0].row.insert("BeforeT".into(),"bad".into());b.tasks[0].due=Some(64);
    b.schedule(&v,false).unwrap();
    b.tasks[0].due=Some(63);
    assert!(b.schedule(&v,false).unwrap_err().to_string().starts_with("ValueError"));
    assert_eq!(b.tasks[0].attempt,1);
}

#[cfg(test)]
#[test]
fn assignment26_schedule_settings(){
    let mut t=Task::new("opening".into(),Row::new());
    assert!(t.required("Action").unwrap_err().to_string().starts_with("KeyError"));
    t.row.insert("Action".into(),"".into());
    assert_eq!(t.required("Action").unwrap(),"");
    for (value,kind) in [("inf","OverflowError"),("-1e400","OverflowError"),("1e308","OverflowError"),("NaN","ValueError")]{
        t.row.insert("WindowT".into(),value.into());
        assert!(t.frames("WindowT").unwrap_err().to_string().starts_with(kind));
    }
}

#[derive(Default)]
pub(in crate::brain) struct TruckTrip{
    pub parked:Option<u32>,
    pub loaded:bool,
    pub target:Option<(Key,u32)>,
    pub idle:Option<u32>,
}
impl Brain{
    // Only an existing pair may bypass scheduling. Preloaded recognition
    // checks the claim address even when a previous identity held it.
    pub(in crate::brain) fn recognize_trucks(&mut self,v:&View){
        if !matches!(v.h.faction.as_str(),"Arabs"|"Russians"|"Confederation"|"Africans")||
            !directions::truck_role(v,"DESOHTK"){return}
        let mut aboard=HashMap::new();
        for u in v.snap.s.objects.iter().filter(|u|u.transporter!=0&&u.pointer_house==v.h.self_&&u.health>0){
            aboard.entry(u.transporter).and_modify(|r|*r=None).or_insert(Some(u));
        }
        if aboard.is_empty(){return}
        for &truck in &v.own{
            let Some(&Some(rider))=aboard.get(&truck.pointer_self)else{continue};
            if !live(truck)||truck.object_type==6||v.w.name(truck)!="HTK"||v.w.name(rider)!="DESO"{continue}
            let pair=[truck,rider];
            if pair.iter().any(|u|self.reaction.reserved_for_other_task(u)||
                self.operations.claimed(u,v.f)||self.operations.claim_address(u.pointer_self)){continue}
            let active=||{
                let mut t=Task::new("DESOHTKMOV".into(),Row::from([
                    ("Action".into(),"RadiationTruck".into()),("Product".into(),"DESOHTK".into())]));
                t.stage=Stage::Active;t
            };
            let t=self.tasks.tasks.entry("DESOHTKMOV".to_owned()).or_insert_with(active);
            if t.stage==Stage::Done{*t=active();}
            for u in pair{
                let mut r=Request::new(v.w.name(u),None);
                r.state=State::Active;r.unit=Some(id(u));t.requests.push(r);
                self.operations.members.insert(id(u));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn radiation_pairs_keep_their_own_receipts(){
    let mut book=Book::default();
    let mut t=Task::new("RadiationTruck".into(),Row::from([("Action".into(),"RadiationTruck".into())]));
    t.stage=Stage::Active;
    for name in ["HTK","DESO","HTK","DESO"]{t.requests.push(Request::new(name,None));}
    book.tasks.insert(t.name.clone(),t);
    book.proposed.insert(700,(0,0,Default::default()));
    book.sent(700,135);
    book.tasks[0].requests[0].detach_truck();
    assert!(book.receipt(700,135,2,-5).is_none());
    assert!(book.awaiting.is_empty());
    assert_eq!(book.tasks[0].stage,Stage::Active);
    assert_eq!(book.tasks[0].requests[2].state,State::Waiting);
    book.proposed.insert(701,(0,1,Default::default()));
    book.tasks[0].requests[1].detach_truck();
    book.sent(701,136);
    assert_eq!(book.tasks[0].requests[1].state,State::Done);
    assert!(book.receipt(701,136,2,-5).is_none());
    assert_eq!(book.tasks[0].stage,Stage::Active);
}
#[cfg(test)]
#[test]
fn radiation_station_wait_resumes_the_first_draw(){
    use crate::brain::directions::{tests::replay_setup,fixtures::{map,state}};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);w.defense_map_ready=true;
    let site=json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],
        "units":[[100,1100,1,"NACNST",1,640,640,1000,3000,5,0,false,false],
                 [101,1101,2,"YACNST",1,18816,640,1000,3000,5,0,false,false]]});
    let mut s=state(&mut w,&site);s.economy_session_id=2;
    let mut t=Task::new("RadiationTruck".into(),Row::from([
        ("Action".into(),"RadiationTruck".into()),("Uses".into(),"/".into()),
        ("Product".into(),"DESOHTK".into()),("MinRoute".into(),"6_8".into()),
        ("WindowT".into(),"5".into()),("Probability".into(),"0.8".into())]));
    let survey=units::Alliances{ready:true,starts:HashMap::from([(1,(10,10)),(2,(65,10))]),..Default::default()};
    let intel=crate::special::Intel::default();
    for (f,nation,miner,stage) in [(30,"YuriCountry",false,Stage::Scheduled),(2278,"YuriCountry",true,Stage::WaitingHarv),
        (2279,"French",true,Stage::WaitingHarv),(2280,"French",false,Stage::Active)]{
        s.current_frame=f;s.houses[1].faction=nation.into();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        t.schedule_trucks(&v,None,&survey,miner).unwrap();
        assert_eq!(t.due,Some(2278));assert_eq!(t.stage,stage);
        if stage!=Stage::Active{assert!(t.requests.is_empty());}
    }
    assert_eq!(t.requests.iter().map(|r|r.reg.as_str()).collect::<Vec<_>>(),["HTK","DESO","HTK","DESO"]);
}
