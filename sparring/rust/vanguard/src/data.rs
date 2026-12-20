use crate::{sim::{bot::view::*,game_entity::*,intern::InternedId,production::{ProductionCategory as Lane,BuildOption},components::NavTargetRef,mission::MissionType,combat::TargetKind},map::entities::EntityCategory as Class,rules::{object_type::ObjectCategory as Ty,ruleset::RuleSet}};
use serde_json::Value as V;
use std::collections::{BTreeSet,BTreeMap};
/// Only the referee's stock mode ID enables the additional strategies.
/// Megawealth can use the same island tactics without Naval War's unit restrictions.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Mode {
    pub naval_war: bool,
    pub megawealth: bool,
    pub maritime: bool,
}

impl Mode {
    pub fn from_info(info: &V, naval: bool, wealth: bool) -> Self {
        let mode = &info["mode"];
        let yr = mode["domain"] == "yr";
        let naval_war = yr && mode["id"] == "navalwar" && naval;
        let megawealth = yr && mode["id"] == "megawealth" && wealth;
        Self {
            naval_war,
            megawealth,
            maritime: naval && (naval_war || megawealth),
        }
    }
}

#[derive(Default)] pub struct Names {names:Vec<String>,by:BTreeMap<String,InternedId>}
impl Names{
 pub fn get(&self,id:InternedId)->&str{self.names.get(id.index() as usize).map_or("",String::as_str)}
 pub fn intern(&mut self,s:&str)->InternedId{
  if let Some(&n)=self.by.get(s){return n} let n=InternedId::from_index(self.names.len() as u32);
  self.names.push(s.to_string());self.by.insert(s.to_string(),n);n
 }
}
pub fn lane(c:Lane)->&'static str{match c{Lane::Vehicle=>"vehicle",Lane::Building=>"building",Lane::Infantry=>"infantry",Lane::Defense=>"defense",Lane::Aircraft=>"aircraft",Lane::Ship=>"naval"}}
pub fn queue(s:&str)->Option<(Lane,Ty)>{Some(match s{"building"=>(Lane::Building,Ty::Building),"defense"=>(Lane::Defense,Ty::Building),"vehicle"=>(Lane::Vehicle,Ty::Vehicle),"infantry"=>(Lane::Infantry,Ty::Infantry),"aircraft"=>(Lane::Aircraft,Ty::Aircraft),"naval"=>(Lane::Ship,Ty::Vehicle),_=>return None})}
pub fn st<'a>(v:&'a V,k:&str)->&'a str{v[k].as_str().unwrap_or("")}
pub fn n(v:&V,k:&str)->i32{v[k].as_i64().unwrap_or(0) as i32}
pub fn loc(v:&V)->Cell{(n(v,"x") as u16,n(v,"y") as u16)}
pub fn arr<'a>(v:&'a V,k:&str)->&'a [V]{v[k].as_array().map_or(&[],Vec::as_slice)}
fn num(s:&str)->u16{s.parse().unwrap_or(0)}
#[derive(Default)]
pub struct Land{
 pub cells:Vec<u8>,pub ore:BTreeSet<Cell>,pub boxes:Vec<Cell>,pub crates:bool,pub starts:Vec<Cell>,
 pub max:u16, pub height:i32, pub shape:[i32;5]
}
impl Land {
 pub fn new(raw:&str,crates:bool)->Self{
  let mut l=Self{cells:vec![15;512*512],crates,..Default::default()};
  let mut section="";
  for line in raw.lines().map(str::trim){
   if line.starts_with('['){section=line}
   let Some((k,val))=line.split_once('=') else{continue};
   if section.eq_ignore_ascii_case("[Waypoints]") && k.parse::<u16>().is_ok_and(|x|x<8) && let Ok(q)=val.parse::<u32>(){l.starts.push(((q%1000) as u16,(q/1000) as u16))}
   if section.eq_ignore_ascii_case("[Map]"){
    let sizes=val.split(',').map(|x|i32::from(num(x.trim()))).collect::<Vec<_>>();
    if sizes.len()==4 {
     if k.eq_ignore_ascii_case("LocalSize"){l.shape[1..].copy_from_slice(&sizes);}
     if k.eq_ignore_ascii_case("Size"){l.shape[0]=sizes[2];l.height=sizes[3];l.max=(sizes[2]+sizes[3]+2).min(511) as u16;}
    }
   }
  }
  assert!(l.shape[0]>0 && l.shape[3]>0);l
 }
 pub fn valid(&self,(x,y):Cell)->bool{
  let [b,l,t,w,h]=self.shape;
  let (l,t)=(l.max(2),t.max(2)); let (w,h)=(w.min(b-l-2),h.min(self.height-t-6)); let(x,y)=(x as i32,y as i32); x<512 && y<512 && x+y>b+2*t && x+y<=b+2*(h+t+1) && x-y<2*(w+l)-b && y-x<b-2*l
 }
 pub fn tile(&self,p:Cell)->u8{if p.0>=512 || p.1>=512{15}else{self.cells[p.1 as usize*512+p.0 as usize]}}
 pub fn pass(&self,p:Cell)->bool{self.valid(p)&&matches!(self.tile(p)&15,0|1|5..=9|15)}
 pub fn see(&mut self,v:&V){
  self.cells.fill(15);
  for r in arr(v,"exploredTerrain"){
   let (x,y)=loc(r);
   for (i,c)in st(r,"cells").bytes().enumerate(){
    let slot=y as usize*512+x as usize+i;
    if slot<self.cells.len(){self.cells[slot]=match c{b'0'..=b'9'=>c-b'0',b'a'..=b'b'=>10+c-b'a',b'g'..=b'r'=>16+c-b'g',_=>15};}
   }
  }
  self.boxes.clear();
  for t in arr(v,"terrain"){
   let p=loc(t);
   if n(t,"kind")==5{self.ore.insert(p);}else{self.ore.remove(&p);}
   if self.crates&&st(t,"overlay").to_uppercase().contains("CRATE"){self.boxes.push(p)}
  }
 }
}

#[derive(Default)]
pub struct Offers<'a> {
 pub verb:BTreeMap<(u64,&'a str),&'a str>,pub aimed:BTreeMap<(u64,&'a str,u64),&'a str>,
 pub place:BTreeMap<(&'a str,Cell),&'a str>, pub kind:BTreeMap<(&'a str,&'a str),(&'a str,&'a str)>,
 pub ground:BTreeMap<(u64,&'a str,Cell),&'a str>,pub caps:BTreeSet<(u64,&'a str)>
}

#[derive(Clone,Copy,Default)]
pub struct PathMemo{pub goal:Option<NavTargetRef>,pub enemy:Option<TargetKind>,pub mission:Option<MissionType>,pub location:Cell,pub since:u32}
#[derive(Default)]
pub struct Track{
 pub refs:BTreeMap<String,u64>,pub stamp:u64,pub nav:BTreeMap<u64,PathMemo>,pub masks:BTreeMap<u64,InternedId>
}
pub struct Public<'a>{
 pub entities:Vec<GameEntity>,pub actions:Offers<'a>,pub can:Vec<BuildOption>,pub work:BTreeMap<String,FactoryView>,
 pub player:InternedId,pub bank:(i32,i32,i32)
}
impl<'a> Public<'a>{
 pub fn read(w:&'a V, rules:&RuleSet, memory:&mut Track,ids:&mut Names)->Self{
  let mut entities=Vec::new(); let mut keys=BTreeMap::new();let mut actions=Offers::default();
  let mut can=Vec::new(); let mut work=BTreeMap::<String,FactoryView>::new();
  let time=n(w,"frame") as u32;
  let player=ids.intern(arr(w,"players").iter().find(|p|p["own"]==true).map_or("self",|p|st(p,"name")));
  for (set,relation) in [("buildings",0),("units",0),("enemies",1),("neutralBuildings",2),("allies",3)]{
   for u in arr(w,set){
    let a=st(u,"id");
    if a.is_empty(){continue;}
    let label=st(u,"type");let ty=ids.intern(label);let point=loc(u);let obj=rules.object(label);
    let side=if relation==0{player}else{ids.intern(st(u,"owner"))};
    let who=format!("{relation}/{a}/{label}/{}",side.index());
    let id=*memory.refs.entry(who).or_insert_with(||{memory.stamp+=1;memory.stamp});
    keys.insert(a,id);
    if relation==0 { for cap in arr(u,"capabilities").iter().filter_map(V::as_str){actions.caps.insert((id,cap));} }
    let class=match st(u,"category"){"aircraft"=>Class::Aircraft,"infantry"=>Class::Infantry,"building"=>Class::Structure,_=>Class::Unit};
    let hp=(obj.map_or(100,|t|t.strength)*n(u,"health")/100).max(1);
    let nav=memory.nav.entry(id).or_default();
    if nav.location!=point {nav.location=point;nav.since=time;if obj.is_some_and(|o|o.harvester)&&nav.mission.is_none(){nav.mission=Some(MissionType::Harvest);}}
    if nav.goal==Some(NavTargetRef::Cell{rx:point.0,ry:point.1}) && nav.mission==Some(MissionType::Harvest){nav.goal=None;}
    if nav.goal==Some(NavTargetRef::Cell{rx:point.0,ry:point.1})||time.saturating_sub(nav.since)>=210{
     *nav=PathMemo{location:point,since:time,..Default::default()};
    }
    entities.push(GameEntity{
      relation,id,alias:a.into(),ty,side,class,point,
      health:Context{hp,..Default::default()},
      mission:Context{mission:nav.mission,..Default::default()},
      navigation:Context{nav:nav.goal,..Default::default()},
      parasite:Context{infested:u["infested"]==true,..Default::default()},
      attack_target:Context{target:nav.enemy,..Default::default()},
      seldom:Context{garrison:vec![0;n(u,"occupants").clamp(0,200) as usize],disguise:memory.masks.get(&id).copied().map(Mask),..Default::default()},
      drain:Drain,invulnerability:None,capture_manager:None,deployed:u["deployed"]==true,mill:obj.is_some_and(|t|t.harvester)
    });
   }
  }
  for a in arr(w,"actions"){
   let k=st(a,"kind");let tok=st(a,"id");let t=st(a,"type");let c=st(a,"category");
   if k=="place"{actions.place.insert((t,loc(a)),tok);}
   if !t.is_empty()&&!c.is_empty(){actions.kind.insert((k,t),(tok,c));}
   if k=="produce" && let Some((queue_category,object_category))=queue(c) && let Some(obj)=rules.object(t){
    can.push(BuildOption{type_id:ids.intern(t),cost:obj.cost,object_category,queue_category,enabled:true,at_build_limit:false,reason:None});
   }
   let Some(&uid)=keys.get(st(a,"unit"))else{continue};
   if let Some(&tid)=keys.get(st(a,"target")){actions.aimed.insert((uid,k,tid),tok);}
   else if a["x"].is_number(){actions.ground.insert((uid,k,loc(a)),tok);}
   else {actions.verb.insert((uid,k),tok);}
  }
  for r in arr(w,"production"){
   let f=work.entry(st(r,"category").into()).or_default();
   let p=Product{type_id:ids.intern(st(r,"type"))};
   if st(r,"state")!="queued"{f.object=Some(p);f.ready=st(r,"state")=="ready";}
   f.queue.extend(std::iter::repeat_n(p,n(r,"queued").clamp(0,200) as usize));
  }
  let econ=&w["economy"];
  Self{entities,player,actions,can,work,bank:(n(econ,"credits"),n(econ,"powerOutput"),n(econ,"powerDrain"))}
 }
}

#[cfg(test)]
mod mode_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicit_stock_ids_enable_adaptations() {
        let info = |domain: &str, id: &str| json!({"mode":{"domain":domain,"id":id,"modeClass":"ManBattle"}});
        for row in [
            V::Null,
            json!({}),
            info("yr", "battle"),
            info("yr", "meatgrind"),
            info("yr", "duel"),
            info("custom", "navalwar"),
            info("custom", "megawealth"),
        ] {
            assert_eq!(Mode::from_info(&row, true, true), Mode::default(), "{row}");
        }
        let sea = info("yr", "navalwar");
        let mw = info("yr", "megawealth");
        assert_eq!(
            Mode::from_info(&sea, true, true),
            Mode {
                naval_war: true,
                megawealth: false,
                maritime: true
            }
        );
        assert_eq!(
            Mode::from_info(&mw, true, true),
            Mode {
                naval_war: false,
                megawealth: true,
                maritime: true
            }
        );
        assert_eq!(Mode::from_info(&sea, false, true), Mode::default());
        assert_eq!(Mode::from_info(&mw, true, false), Mode::default());
        assert_eq!(
            Mode::from_info(&mw, false, true),
            Mode {
                megawealth: true,
                ..Mode::default()
            }
        );
    }
}
