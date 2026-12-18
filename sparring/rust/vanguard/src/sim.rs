pub use vera20k_core::sim::{command,production,intern,mission,components,superweapon};
#[path="upstream/mod.rs"] pub mod bot;
#[path="actor.rs"] pub mod game_entity;

pub mod combat {
 pub use vera20k_core::sim::combat::TargetKind;
 pub mod parasite{
  pub fn type_allocates_parasite(rules:&crate::rules::ruleset::RuleSet, ty:&crate::rules::object_type::ObjectType,cat:crate::map::entities::EntityCategory,_level:u16)->bool{
   cat!=crate::map::entities::EntityCategory::Structure && ty.weapon_list.first().and_then(|w|w.as_ref()).and_then(|w|rules.weapon(w)).and_then(|w|rules.weapon_warhead(w)).is_some_and(|h|h.parasite)
  }
 }
}
