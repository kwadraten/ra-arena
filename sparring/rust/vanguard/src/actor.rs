use super::intern::InternedId;
use crate::map::entities::EntityCategory;
use super::components::NavTargetRef;
use super::mission::MissionType;
use super::combat::TargetKind;
pub type Cell=(u16,u16);
#[derive(Default)] pub struct Context {
    pub hp: i32,pub nav:Option<NavTargetRef>,pub infested:bool,pub garrison:Vec<u64>,
    pub target:Option<TargetKind>,pub mission:Option<MissionType>,pub disguise:Option<Mask>,
    pub mind_control:Control,
}
#[derive(Default)] pub struct Control;
pub struct Mask(pub InternedId);
impl Mask{pub fn house(&self)->Option<InternedId>{Some(self.0)} pub fn is_disguised(&self)->bool{true}}
pub struct Links{pub victims:Vec<u64>,pub limit:i32}
impl Links{
pub fn count(&self)->i32{self.victims.len() as i32}
pub fn max_control(&self)->i32{self.limit}
pub fn victims(&self)->impl Iterator<Item=u64>+'_ {self.victims.iter().copied()}
pub fn is_infinite(&self)->bool{true}
}
impl Control{pub fn is_mind_controlled(&self)->bool{false}}
impl Context {
 pub fn current(&self)->i32{self.hp}
 pub fn nav_com(&self)->Option<NavTargetRef>{self.nav}
 pub fn effective(&self)->&Self{self}
 pub fn known(&self)->Option<MissionType>{self.mission}
 pub fn target(&self)->Option<TargetKind>{self.target}
 pub fn is_infested(&self)->bool{self.infested}
 pub fn occupants(&self)->&Self{self}
pub fn ids(&self)->&[u64]{&self.garrison}
pub fn count(&self)->i32{self.garrison.len() as i32}
pub fn is_empty(&self)->bool{self.garrison.is_empty()}
pub fn eater(&self)->Option<u64>{None}
}
pub struct Drain;
impl Drain{pub fn target(&self)->Option<u64>{None}}
pub struct GameEntity {
 pub relation:u8, pub alias:String,pub id:u64,pub ty:InternedId,pub side:InternedId,pub class:EntityCategory,
 pub point:Cell,pub health:Context,pub mission:Context, pub navigation:Context,
 pub parasite:Context,pub attack_target:Context,pub seldom:Context,pub drain:Drain,
 pub invulnerability:Option<super::superweapon::invulnerability::InvulnerabilityState>,pub capture_manager:Option<Box<Links>>, pub deployed:bool,pub mill:bool,
}
impl GameEntity{
 pub fn type_ref(&self)->InternedId{self.ty}
 pub fn stable_id(&self)->u64{self.id}
 pub fn owner(&self)->InternedId{self.side}
 pub fn category(&self)->EntityCategory{self.class}
 pub fn passenger_role(&self)->&Context{&self.health}
 pub fn in_limbo(&self)->bool{false}
 pub fn is_deployed(&self)->bool{self.deployed}
 pub fn is_harvester(&self)->bool{self.mill}
}
