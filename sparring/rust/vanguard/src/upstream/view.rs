//! External observation adapter. Only current RA Arena offers and our own
//! derived history are available here. No engine Simulation is constructed.
use crate::{map::entities::EntityCategory,rules::{object_type::ObjectType,ruleset::RuleSet},sim::{game_entity::GameEntity,intern::InternedId,production::{BuildOption,ProductionCategory}}};
use crate::sim::game_entity::Cell;
use crate::data::*;
use std::collections::BTreeMap;
pub struct BotView<'a>{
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
pub fn can_deploy_at(&self,m:&GameEntity,x:u16,y:u16)->bool{
 if m.point==(x,y){self.actions.verb.contains_key(&(m.id,"deploy"))}else{self.land.pass((x,y))}}
pub fn can_reach(&self,z:crate::rules::locomotor_type::MovementZone,a:Cell,b:Cell)->bool{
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
