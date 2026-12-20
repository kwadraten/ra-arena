//! External observation adapter. Only current RA Arena offers and our own
//! derived history are available here. No engine Simulation is constructed.
use crate::{map::entities::EntityCategory,rules::{object_type::ObjectType,ruleset::RuleSet},sim::{game_entity::GameEntity,intern::InternedId,production::{BuildOption,ProductionCategory}}};
use crate::sim::game_entity::Cell;
use crate::data::*;
use std::collections::BTreeMap;
pub struct BotView<'a>{
 pub mode:Mode,
 pub rules:&'a RuleSet, pub house:InternedId,pub objects:&'a [GameEntity],
 pub names:&'a Names,pub seq:u32,pub land:&'a Land,pub actions:&'a Offers<'a>,
 pub bank:(i32,i32,i32),pub labs:&'a [BuildOption],pub queues:&'a BTreeMap<String,FactoryView>
}
#[derive(Clone,Default)]
pub struct FactoryView {pub object:Option<Product>,pub queue:Vec<Product>,pub ready:bool}
#[derive(Copy,Clone)] pub struct Product{pub type_id:InternedId}
impl<'a> BotView<'a>{
pub fn frame(&self)->u32{self.seq}
pub fn entity(&self,id:u64)->Option<&'a GameEntity>{self.objects.iter().find(|u|u.id==id)}
pub fn own(&self)->impl Iterator<Item=&'a GameEntity>+'a{self.objects.iter().filter(|x|x.relation==0)}
pub fn allied_objects(&self)->impl Iterator<Item=&'a GameEntity>+'a{self.objects.iter().filter(|x|x.relation==3)}
pub fn enemy_objects(&self)->impl Iterator<Item=&'a GameEntity>+'a{self.objects.iter().filter(|x|x.relation==1)}
pub fn neutral_structures(&self)->impl Iterator<Item=&'a GameEntity>+'a{self.objects.iter().filter(|x|x.relation==2)}
pub fn visible_objects(&self)->impl Iterator<Item=&'a GameEntity>+'a{self.objects.iter()}
pub fn is_enemy(&self,owner:InternedId)->bool{self.enemy_objects().any(|u|u.side==owner)}
pub fn object_type(&self,id:InternedId)->Option<&'a ObjectType>{self.rules.object(self.name(id))}
pub fn name(&self,id:InternedId)->&'a str{self.names.get(id)}
pub fn build_options(&self)->Vec<BuildOption>{self.labs.to_vec()}
pub fn factory(&self,category:ProductionCategory)->Option<FactoryView>{self.queues.get(lane(category)).cloned()}
pub fn credits(&self)->i32{self.bank.0}
pub fn power(&self)->(i32,i32){(self.bank.1,self.bank.2)}
pub fn power_low(&self,id:InternedId)->bool{self.house==id && self.bank.1<self.bank.2}
pub fn crates(&self)->Vec<Cell>{self.land.boxes.clone()}
pub fn crates_enabled(&self)->bool{self.land.crates}
pub fn has_ore(&self,x:u16,y:u16)->bool{self.land.ore.contains(&(x,y))}
pub fn in_sight(&self,x:u16,y:u16)->bool{self.land.tile((x,y))>=16}
pub fn explored(&self,x:u16,y:u16)->bool{self.land.tile((x,y))!=15}
pub fn in_playfield(&self,x:u16,y:u16)->bool{self.land.valid((x,y))}
pub fn can_place(&self,k:&str,x:u16,y:u16)->bool{self.actions.place.contains_key(&(k,(x,y)))}
pub fn place_sites(&self,k:&str)->Vec<Cell>{
 self.actions.place.keys().filter_map(|&(name,pos)| (name==k).then_some(pos)).collect()
}
pub fn is_water(&self,x:u16,y:u16)->bool{self.land.valid((x,y)) && (self.land.tile((x,y))&15)==2}
pub fn can_unload(&self,id:u64)->bool{self.actions.verb.contains_key(&(id,"unload"))}
pub fn can_board(&self,rider:u64,transport:u64)->bool{self.actions.aimed.contains_key(&(rider,"board",transport))}
/// Checks whether `start` sits on an island separated from other starts / enemies by water.
/// Returns `(has_water_near, is_island)`.
pub fn island_check(&self,start:Cell)->(bool,bool){
 use std::collections::{BTreeSet,VecDeque};
 let mut q=VecDeque::from([start]);
 let mut seen=BTreeSet::from([start]);
 let mut water_border=BTreeSet::new();
 let mut frontier_count=0usize;
 let mut land_count=0usize;
 while let Some(p)=q.pop_front(){
  land_count+=1;
  if land_count>4500{return (!water_border.is_empty(),false);}
  for (dx,dy) in [(1i32,0),(-1,0),(0,1),(0,-1)]{
   let nx=i32::from(p.0)+dx;
   let ny=i32::from(p.1)+dy;
   if nx<0||ny<0||nx>=512||ny>=512{continue;}
   let n=(nx as u16,ny as u16);
   if !self.land.valid(n){continue;}
   let t=self.land.tile(n);
   if t==15{frontier_count+=1;continue;}
   let k=t&15;
   if k==2{water_border.insert(n);continue;}
   if matches!(k,0|1|5..=9) && seen.insert(n){q.push_back(n);}
  }
 }
 let enemy_on_land=self.enemy_objects().any(|e|{
  let p=cell(e);
  let airborne=self.object_type(e.ty).is_some_and(|t|t.considered_aircraft||t.jumpjet);
  let naval=self.object_type(e.ty).is_some_and(|t|t.naval);
  !airborne && !naval && seen.contains(&p)
 });
 let other_start_on_land=self.land.starts.iter().any(|&s|dist2(s,start)>144 && seen.contains(&s));
 let enemy_across_water=self.enemy_objects().any(|e|{
  let p=cell(e);
  let airborne=self.object_type(e.ty).is_some_and(|t|t.considered_aircraft||t.jumpjet);
  !airborne && is_structure(e) && !seen.contains(&p)
 });
 let has_water=water_border.len()>=10;
 let enclosed=frontier_count==0 || (land_count>=80 && frontier_count<=12 && water_border.len()>=frontier_count.saturating_mul(2).max(16));
 let is_island=!enemy_on_land && !other_start_on_land && water_border.len()>=12 && (enclosed || enemy_across_water);
 (has_water,is_island)
}
/// Nearest known open water (`3x3` water block) to `target` within `max_r`.
pub fn nearest_open_water(&self,target:Cell,max_r:i32)->Option<Cell>{
 let is_open=|x:u16,y:u16| -> bool {
  (-1i32..=1).all(|dx| (-1i32..=1).all(|dy| {
   let (nx,ny)=(i32::from(x)+dx,i32::from(y)+dy);
   nx>=1 && ny>=1 && nx<511 && ny<511 && self.is_water(nx as u16,ny as u16)
  }))
 };
 let mut best:Option<(i32,Cell)>=None;
 for r in 0..=max_r{
  for dx in -r..=r{
   for dy in -r..=r{
    if dx.abs()!=r && dy.abs()!=r{continue;}
    let x=i32::from(target.0)+dx;
    let y=i32::from(target.1)+dy;
    if x<2||y<2||x>=510||y>=510{continue;}
    let c=(x as u16,y as u16);
    if is_open(c.0,c.1){
     let d=dx*dx+dy*dy;
     if best.is_none_or(|b|d<b.0){best=Some((d,c));}
    }
   }
  }
  if best.is_some(){break;}
 }
 best.map(|b|b.1)
}
/// Nearest passable land cell reachable from `start` that borders unexplored shroud.
pub fn nearest_frontier(&self,start:Cell)->Option<Cell>{
 use std::collections::{BTreeSet,VecDeque};
 let mut q=VecDeque::from([start]);
 let mut seen=BTreeSet::from([start]);
 let mut count=0usize;
 let mut best_shore:Option<Cell>=None;
 let mut best_any:Option<Cell>=None;
 while let Some(p)=q.pop_front(){
  count+=1;
  if count>2500{break;}
  let mut touches_shroud=false;
  let mut touches_water=false;
  for (dx,dy) in [(1i32,0),(-1,0),(0,1),(0,-1)]{
   let nx=i32::from(p.0)+dx;
   let ny=i32::from(p.1)+dy;
   if nx<1||ny<1||nx>=511||ny>=511{continue;}
   let n=(nx as u16,ny as u16);
   if !self.land.valid(n){continue;}
   let t=self.land.tile(n);
   if t==15{touches_shroud=true;continue;}
   let k=t&15;
   if k==2{touches_water=true;continue;}
   if matches!(k,0|1|5..=9) && seen.insert(n){q.push_back(n);}
  }
  if touches_shroud {
   if best_any.is_none(){best_any=Some(p);}
   if touches_water && best_shore.is_none(){best_shore=Some(p);break;}
  }
 }
 best_shore.or(best_any)
}
/// Nearest known passable land/beach cell adjacent to water within `max_r`.
pub fn nearest_beach(&self,target:Cell,max_r:i32)->Option<Cell>{
 let is_beach=|x:u16,y:u16| -> bool {
  let c=(x,y);
  if !self.land.valid(c) || self.is_water(x,y) {return false;}
  let k=self.land.tile(c)&15;
  if !matches!(k,0|1|5..=9) {return false;}
  [(1i32,0),(-1,0),(0,1),(0,-1)].iter().any(|&(dx,dy)|{
   let (nx,ny)=(i32::from(x)+dx,i32::from(y)+dy);
   nx>=1 && ny>=1 && nx<511 && ny<511 && self.is_water(nx as u16,ny as u16)
  })
 };
 let mut best:Option<(i32,Cell)>=None;
 for r in 0..=max_r{
  for dx in -r..=r{
   for dy in -r..=r{
    if dx.abs()!=r && dy.abs()!=r{continue;}
    let x=i32::from(target.0)+dx;
    let y=i32::from(target.1)+dy;
    if x<2||y<2||x>=510||y>=510{continue;}
    if is_beach(x as u16,y as u16){
     let d=dx*dx+dy*dy;
     if best.is_none_or(|b|d<b.0){best=Some((d,(x as u16,y as u16)));}
    }
   }
  }
  if best.is_some(){break;}
 }
 best.map(|b|b.1)
}
/// Nearest known water cell to `target` within `max_r`.
pub fn nearest_water(&self,target:Cell,max_r:i32)->Option<Cell>{
 let mut best:Option<(i32,Cell)>=None;
 for r in 0..=max_r{
  for dx in -r..=r{
   for dy in -r..=r{
    if dx.abs()!=r && dy.abs()!=r{continue;}
    let x=i32::from(target.0)+dx;
    let y=i32::from(target.1)+dy;
    if x<1||y<1||x>=511||y>=511{continue;}
    let c=(x as u16,y as u16);
    if self.is_water(c.0,c.1){
     let d=dx*dx+dy*dy;
     if best.is_none_or(|b|d<b.0){best=Some((d,c));}
    }
   }
  }
  if best.is_some(){break;}
 }
 best.map(|b|b.1)
}
/// Bounded water BFS waypoint around islands from `from` toward `goal`.
pub fn water_step(&self,from:Cell,goal:Cell)->Option<Cell>{
 use std::collections::{BTreeMap,VecDeque};
 let target=if self.is_water(goal.0,goal.1){goal}else{self.nearest_water(goal,16).unwrap_or(goal)};
 let mut q=VecDeque::from([from]);
 let mut parent:BTreeMap<Cell,Cell>=BTreeMap::new();
 parent.insert(from,from);
 let mut best=(dist2(from,target),from);
 let mut expanded=0usize;
 while let Some(p)=q.pop_front(){
  let d=dist2(p,target);
  if d<best.0{best=(d,p);}
  if d<=9 || expanded>=2200{break;}
  expanded+=1;
  for (dx,dy) in [(2i32,0),(-2,0),(0,2),(0,-2),(2,2),(-2,2),(2,-2),(-2,-2)]{
   let nx=i32::from(p.0)+dx;
   let ny=i32::from(p.1)+dy;
   if nx<2||ny<2||nx>=510||ny>=510{continue;}
   let n=(nx as u16,ny as u16);
   if !self.land.valid(n) || parent.contains_key(&n){continue;}
   let t=self.land.tile(n);
   if t!=15 && (t&15)!=2{continue;}
   // Check midpoint too so we don't jump thin land strips.
   let mid=((i32::from(p.0)+dx/2) as u16,(i32::from(p.1)+dy/2) as u16);
   let mt=self.land.tile(mid);
   if mt!=15 && (mt&15)!=2{continue;}
   parent.insert(n,p);
   q.push_back(n);
  }
 }
 if best.1==from{return None;}
 let mut chain=Vec::new();
 let mut cur=best.1;
 while cur!=from{
  chain.push(cur);
  let Some(&prev)=parent.get(&cur) else{break};
  if prev==cur{break;}
  cur=prev;
 }
 chain.reverse();
 chain.get(5.min(chain.len().saturating_sub(1))).copied()
}
pub fn can_deploy_at(&self,m:&GameEntity,x:u16,y:u16)->bool{
 if m.point==(x,y){self.actions.verb.contains_key(&(m.id,"deploy"))}else{self.land.pass((x,y))}}
pub fn can_reach(&self,_z:crate::rules::locomotor_type::MovementZone,a:Cell,b:Cell)->bool{
 self.land.valid(b) && (a==b || self.land.pass(b) || self.objects.iter().any(|u|u.point==b))
}
pub fn in_range_from(&self,u:&GameEntity,v:&GameEntity,a:Cell)->bool{
 let Some(t)=self.object_type(u.ty) else{return false};
 t.weapon_list.iter().flatten().filter_map(|k| self.rules.weapon(k))
 .any(|q|q.range_leptons>0 && (q.range_leptons/256).pow(2)>=dist2(a,cell(v)))
}
pub fn own_wall_at(&self,x:u16,y:u16)->bool{self.own().any(|e|e.point==(x,y) && self.object_type(e.ty).is_some_and(|t|t.wall))}
pub fn repair_state(&self,id:u64)->Option<(bool,bool)>{self.entity(id).map(|_|(self.actions.verb.contains_key(&(id,"repair")),false))}
pub fn super_weapons(&self)->Option<&'a std::collections::BTreeMap<InternedId, crate::sim::superweapon::SuperWeaponInstance>>{None}
pub fn start_locations(&self)->Vec<Cell>{self.land.starts.clone()}
pub fn map_size(&self)->Cell{(self.land.max,self.land.max)}
}
impl FactoryView{pub fn complete_object(&self)->Option<&Product>{if self.ready{self.object.as_ref()}else{None}}}
pub fn cell(e:&GameEntity)->Cell{e.point}
pub fn is_structure(e:&GameEntity)->bool{e.class==EntityCategory::Structure}
pub fn dist2(a:Cell,b:Cell)->i32{let dx=i32::from(a.0)-i32::from(b.0);let dy=i32::from(a.1)-i32::from(b.1);dx*dx+dy*dy}

#[cfg(test)]
mod tests {
 use super::*;
 fn test_land(starts: Vec<Cell>) -> Land {
  let mut land = Land {
   cells: vec![15; 512 * 512],
   ore: Default::default(),
   boxes: Vec::new(),
   crates: false,
   starts,
   max: 140,
   height: 140,
   shape: [70, 2, 2, 65, 130],
  };
  // Fill playable diamond around (50..90, 50..90) with water (2) by default.
  for y in 40..100u16 {
   for x in 40..100u16 {
    if land.valid((x, y)) {
     land.cells[y as usize * 512 + x as usize] = 2;
    }
   }
  }
  land
 }
 fn view_for<'a>(rules: &'a RuleSet, names: &'a Names, land: &'a Land, actions: &'a Offers<'a>, queues: &'a BTreeMap<String, FactoryView>) -> BotView<'a> {
  BotView {
   mode: Mode::default(),
   rules,
   house: InternedId::from_index(0),
   objects: &[],
   names,
   seq: 100,
   land,
   actions,
   bank: (10000, 200, 0),
   labs: &[],
   queues,
  }
 }
 fn empty_rules() -> RuleSet {
  let ini = crate::rules::ini_parser::IniFile::from_bytes(b"[General]\n").unwrap();
  RuleSet::from_ini(&ini).unwrap()
 }
 #[test]
 fn island_check_detects_beach_ringed_island() {
  let rules = empty_rules();
  let names = Names::default();
  let actions = Offers::default();
  let queues = BTreeMap::new();
  let mut land = test_land(vec![(60, 60), (85, 85)]);
  // Island (55..=65, 55..=65) with beach (6) border and clear (0) core, surrounded by water (2).
  for y in 55..=65u16 {
   for x in 55..=65u16 {
    let border = x == 55 || x == 65 || y == 55 || y == 65;
    land.cells[y as usize * 512 + x as usize] = if border { 6 } else { 0 };
   }
  }
  let v = view_for(&rules, &names, &land, &actions, &queues);
  assert_eq!(v.island_check((60, 60)), (true, true));
 }
 #[test]
 fn island_check_rejects_connected_land_with_lake() {
  let rules = empty_rules();
  let names = Names::default();
  let actions = Offers::default();
  let queues = BTreeMap::new();
  let mut land = test_land(vec![(60, 60), (80, 60)]);
  // Connected land covering both starts, with a water lake along the south edge.
  for y in 55..=70u16 {
   for x in 55..=85u16 {
    land.cells[y as usize * 512 + x as usize] = 0;
   }
  }
  let v = view_for(&rules, &names, &land, &actions, &queues);
  let (has_water, is_island) = v.island_check((60, 60));
  assert!(has_water);
  assert!(!is_island, "connected starts must never trigger island mode");
 }
 #[test]
 fn nearest_open_water_skips_puddle_and_water_step_avoids_land() {
  let rules = empty_rules();
  let names = Names::default();
  let actions = Offers::default();
  let queues = BTreeMap::new();
  let mut land = test_land(vec![(60, 60)]);
  // Make everything land first.
  for y in 45..95u16 {
   for x in 45..95u16 {
    land.cells[y as usize * 512 + x as usize] = 0;
   }
  }
  // 1-cell puddle at (62, 60) should be ignored by nearest_open_water.
  land.cells[60 * 512 + 62] = 2;
  // Open water corridor around a land peninsula.
  for y in 68..=78u16 {
   for x in 56..=78u16 {
    land.cells[y as usize * 512 + x as usize] = 2;
   }
  }
  // Land peninsula jutting into the water at x=66..=68, y=68..=74.
  for y in 68..=74u16 {
   for x in 66..=68u16 {
    land.cells[y as usize * 512 + x as usize] = 0;
   }
  }
  let v = view_for(&rules, &names, &land, &actions, &queues);
  let open = v.nearest_open_water((60, 60), 20).expect("open water");
  assert_ne!(open, (62, 60));
  assert!(v.is_water(open.0, open.1));
  let step = v.water_step((60, 70), (74, 70)).expect("water route");
  assert!(v.is_water(step.0, step.1));
 }
}
