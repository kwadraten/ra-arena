pub use vera20k_core::{rules,map,util};
mod sim;
mod data;
use sim::{bot::{vanguard::Vanguard,Bot,BotView,chores},components::NavTargetRef,mission::MissionType as M,command::Command as C,combat::TargetKind as K};
use data::*;
use rules::{ruleset::RuleSet,native_processing::{RulesLayerStack,RulesLayerKind},ini_parser::IniFile};
use serde_json::{Value as V,json};
use std::io::{self, BufRead,Write};
use std::collections::BTreeSet;
use std::fs;

fn action(v:&BotView, tick:i32, cmd:&C, mem:&mut Track, busy:&mut BTreeSet<String>)->Option<String>{
 let o=v.actions;
 let mut actor=0;
 let mut key=None;
 let mut goal=None;
 let mut enemy=None;
 let mut mission=None;
 let mut mask=None;
 let offered=|id,k|o.verb.get(&(id,k)).map(|q|q.to_string());
 let aimed=|id,k,tid|o.aimed.get(&(id,k,tid)).map(|q|q.to_string());
 let point=|id,k,x,y|o.ground.get(&(id,k,(x,y))).map(|q|q.to_string());
 let request=|id,k:&str| o.caps.contains(&(id,k)).then(||format!("r:{tick}:{k}:{}",v.entity(id).unwrap().alias));
 let route=|id,attack,x,y| {
  let m=if attack{"attack_march"}else{"march"};
  if !v.in_playfield(x,y){return None}
  request(id,m).map(|s|format!("{s}:{x}:{y}")).or_else(||point(id,if attack{"attack_move"}else{"move"},x,y))
 };
 let tok=match *cmd{
  C::QueueProduction{type_id}|C::CancelProductionByType{type_id,..}|C::PlaceReadyBuilding{type_id,..}=>{
    let code=v.name(type_id);
    let k=if matches!(cmd,C::QueueProduction{..}){"produce"}else if matches!(cmd,C::CancelProductionByType{..}){"cancel"}else{"place"};
    let (selected,c)=*o.kind.get(&(k,code))?;
    key=Some(format!("lane:{c}"));
    if let C::PlaceReadyBuilding{rx,ry,..}=*cmd{(*o.place.get(&(code,(rx,ry)))?).to_string()}else{selected.to_string()}
  }
  C::Move{entity_id:id,target_rx:x,target_ry:y}|C::AttackMove{entity_id:id,destination:Some(K::Cell(x,y)),..}=>{
    actor=id;goal=Some(NavTargetRef::cell(x,y));mission=Some(M::Move);
    route(id,matches!(cmd,C::AttackMove{..}),x,y)?
  }
  C::Stop{entity_id:id}=>{actor=id;request(id,"stop")?}
  C::Guard{entity_id:id,target}=>{
    actor=id;mission=Some(M::Guard);
    match target{
     Some(K::Cell(x,y)) if v.in_sight(x,y) && v.in_playfield(x,y) && o.caps.contains(&(id,"guard_cell"))=>{
      goal=Some(NavTargetRef::cell(x,y));
      format!("{}:{x}:{y}",request(id,"guard_cell")?)
     }
     Some(K::Cell(x,y)) if v.entity(id)?.point!=(x,y)=>{goal=Some(NavTargetRef::cell(x,y)); route(id,false,x,y)?}
     _=>request(id,"guard")?
    }
  }
  C::MoveToObject{entity_id:id,target_id:t}=>{
    actor=id;goal=Some(NavTargetRef::Object{id:t});mission=Some(M::Move);
    aimed(id,"board",t).or_else(||aimed(id,"enter",t)).or_else(||{let p=v.entity(t)?.point;route(id,false,p.0,p.1)})?
  }
  C::Attack{attacker_id:id,target_id:t}|C::AttackMove{entity_id:id,target:Some(K::Entity(t)),..}=>{
    actor=id;
    if let Some(s)=aimed(id,"disguise",t){mask=Some(v.entity(t)?.side);s}
    else{enemy=Some(K::Entity(t));mission=Some(M::Attack);
    aimed(id,"attack",t).or_else(||aimed(id,"repair_vehicle",t))?}
  }
  C::CaptureBuilding{engineer_id:id,target_building_id:t}=>{
   actor=id;goal=Some(NavTargetRef::Object{id:t});mission=Some(M::Enter);
   ["capture","infiltrate","garrison","enter","engineer_repair","plant_c4"].iter().find_map(|&k|aimed(id,k,t))?
  }
  C::UndeployBuilding{entity_id:id}=>{actor=id;offered(id,"undeploy")?}
  C::SellBuilding{entity_id:id}=>{actor=id;offered(id,"sell")?}
  C::ToggleRepair{entity_id:id}=>{actor=id;offered(id,"repair")?}
  C::DeployMcv{entity_id:id}|C::ToggleInfantryDeploy{entity_id:id}=>{actor=id;offered(id,"deploy").or_else(||offered(id,"undeploy"))?}
  C::UnloadPassengers{transport_id:id} if v.mode.maritime=>{actor=id;offered(id,"unload")?}
  C::ForceAttackCell{attacker_id:id,target_rx:x,target_ry:y}=>{actor=id;point(id,"force_attack",x,y)?}
  C::MegaMission{entity_id:id,mission:M::Harvest,destination:Some(K::Cell(x,y)),..}=>{
    actor=id;goal=Some(NavTargetRef::cell(x,y));mission=Some(M::Harvest);
    point(id,"harvest",x,y).or_else(||{
      let (_,order)=o.ground.range((id,"harvest",(0,0))..=(id,"harvest",(511,511)))
      .filter(|((_,_,p),_)|crate::sim::bot::view::dist2(*p,(x,y))<=9)
      .min_by_key(|((_,_,p),_)|crate::sim::bot::view::dist2(*p,(x,y)))?;
      Some(order.to_string())
    })?
  }
  C::MegaMission{entity_id:id,mission:M::Enter,destination:Some(K::Entity(t)),..}=>{
    actor=id;if v.entity(t)?.relation!=0{return None}
    goal=Some(NavTargetRef::Object{id:t});mission=Some(M::Enter);
    aimed(id,"enter",t)?
  }
  C::SetRally{rx,ry,ref producer_ids}=>{
    let (&id,order)=producer_ids.iter().find_map(|a|point(*a,"set_rally",rx,ry).map(|tok|(a,tok)))?;
    actor=id;order
  }
  _=>return None
 };
 if !busy.insert(key.unwrap_or_else(||format!("unit:{actor}"))){return None}
 if actor!=0{
  if let Some(side)=mask{mem.masks.insert(actor,side);}
  if let Some(entity)=v.entity(actor){mem.nav.insert(actor,PathMemo{goal,enemy,mission,since:v.seq,location:entity.point});}
 }
 Some(tok)
}
fn main(){
 let args=std::env::args().collect::<Vec<_>>();
 let pr=|i:usize|fs::read(&args[i]).unwrap();
 let raw=pr(3);
 let mut rules=RulesLayerStack::new(IniFile::from_bytes(&pr(1)).unwrap());
 rules.push(RulesLayerKind::Scenario,IniFile::from_bytes(&raw).unwrap());
 let r=RuleSet::from_processed_rules(&rules.process_with_fixed_art(&IniFile::from_bytes(&pr(2)).unwrap()).unwrap()).unwrap();
 let mut land=Land::new(&String::from_utf8_lossy(&raw),args[4]=="1");
 let naval=std::env::var("VG_ADAPT_NAVAL").map_or(true, |v| v != "0");
 let wealth=std::env::var("VG_ADAPT_MW").map_or(true, |v| v != "0");
 let mut mode=Mode::default();
 let mut names=Names::default();
 let mut mem=Track::default();
 let mut bot=Vanguard::new(args[5].parse().unwrap());
 let mut range=chores::RangeKeep::default();
 let mut log=args.get(6).map(|s|io::BufWriter::new(fs::File::create(s).unwrap()));
 let mut out=io::stdout().lock();
 for x in io::stdin().lock().lines().map_while(Result::ok){
  if x.trim()=="BOOT"{
   writeln!(out,"{}",json!({"type":"ready","protocolVersion":2,"capability":"match-info-v1","name":"Vanguard","version":"arena-experimental-01"})).unwrap();
   out.flush().unwrap(); continue
  }
  let w:V=serde_json::from_str(&x).unwrap();
  let tick=n(&w,"tick");
  let frame=n(&w,"frame") as u32;
  if w["matchInfo"]["mode"].is_object(){
   mode=Mode::from_info(&w["matchInfo"],naval,wealth);
  }
  land.see(&w);
  let current=Public::read(&w,&r,&mut mem,&mut names);
  let view=BotView{mode,rules:&r,house:current.player,objects:&current.entities,names:&names,seq:frame,land:&land,actions:&current.actions,bank:current.bank,labs:&current.can,queues:&current.work};
  let mut orders=vec![];
  bot.think(&view,&mut orders);
  chores::detour(&view,&mut orders);
  let errands=bot.errand_units();
  if !orders.is_empty(){chores::engage(&view,&errands,&mut orders);}
  range.rewrite(&view,&mut orders);
  range.run(&view,&mut orders);
  chores::hold_back(&view,&errands,&mut orders);
  let mut busy=BTreeSet::new();
  let mut result=vec![];
  for c in &orders {
   if result.len()>=n(&w,"maxOrdersPerStep") as usize{break;}
   let act=action(&view,tick,c,&mut mem,&mut busy);
   if let Some(l)=log.as_mut(){let _=writeln!(l,"{}\t{}\t{:?}",frame,act.as_deref().unwrap_or("-"),c);}
   if let Some(a)=act{result.push(a);}
  }
  if let Some(l)=log.as_mut(){if tick%18==0{let _=writeln!(l,"{frame}\tstate\t{:?} {:?} {:?}",current.bank,view.own().map(|u|view.name(u.ty)).collect::<Vec<_>>(),bot.status());}let _=l.flush();}
  writeln!(out,"{}",json!({"type":"act","tick":tick,"actionIds":result})).unwrap();
  out.flush().unwrap();
 }
}
