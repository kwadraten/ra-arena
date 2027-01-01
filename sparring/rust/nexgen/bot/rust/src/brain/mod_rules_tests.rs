use super::*;
use std::{fs,io::Read,path::PathBuf};
use prost::Message;
fn cases()->GameState{
 let mut bytes=vec![];
 flate2::read::GzDecoder::new(&include_bytes!("profile_cases.pb.gz")[..]).read_to_end(&mut bytes).unwrap();
 GameState::decode(&*bytes).unwrap()
}
struct Case(PathBuf);
impl Case{
 fn new(name:&str,pack:bool)->Self{
    let src=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let dir=std::env::temp_dir().join(format!("nx-mod-{}-{name}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let game=dir.join("YURI");fs::create_dir(&game).unwrap();fs::create_dir(dir.join("data")).unwrap();
    for n in ["NexGen.ini","UnitRoles.ini","CombatEstimate.ini","spawn.ini","SuperWeapons.ini","Defense.xlsx","Maneuver.xlsx","SpecialTasks.xlsx","ModeSelect.xlsx","DevMode.xlsx","UnitScore.xlsx","CounterProduction.xlsx"]{fs::copy(src.join(n),game.join(n)).unwrap();}
    fs::create_dir_all(dir.join("bot/ai/combat")).unwrap();
    for name in ["path_kernel.so","terrain_kernel.so","combat_kernel.so"]{
        fs::copy(src.join("../bot/ai/combat").join(name),dir.join("bot/ai/combat").join(name)).unwrap();
    }
    let base=src.join(rules_layer::BASE);
    if pack{rules_layer::export(&base,&game.join(rules_layer::PACK)).unwrap();assert!(!game.join(rules_layer::BASE).exists())}
    else{fs::copy(&base,game.join(rules_layer::BASE)).unwrap();}
    Self(game)
 }
 fn write(&self,k:&str,v:&str){fs::write(self.0.join(k),v).unwrap()}
 fn world(&self)->World{
    let map=NavalMapQuery{width:32,height:32,cells:(0..32).flat_map(|x|(0..32).map(move|y|NavalTerrainCell{x,y,land:true,land_edges:255,..Default::default()})).collect(),..Default::default()};
    let mut init=cases();
    // The historical profile fixture has no costs or max HP. Only fill the
    // fields originally omitted from it. Predictions require nonzero values.
    let rows=rules_layer::Book::load(&self.0).unwrap().rows;
    for t in &mut init.object_types{
        if t.cost==0{t.cost=get(&rows,&t.reg_id,"Cost").parse().unwrap_or(0);}
        if t.strength==0{t.strength=get(&rows,&t.reg_id,"Strength").parse().unwrap_or(0);}
    }
    World::new(&self.0,&init,&map).unwrap()
 }
}
impl Drop for Case{fn drop(&mut self){
 let dir=self.0.parent().unwrap();
 if dir.parent()==Some(std::env::temp_dir().as_path())&&dir.file_name().unwrap().to_string_lossy().starts_with("nx-mod-"){let _=fs::remove_dir_all(dir);}
}}
fn obj(w:&World,n:&str,i:u32,owner:u32)->Object{
 let p=w.ids[n];let t=&w.types[&p];
 Object{pointer_self:i,unique_id:i,pointer_technotypeclass:p,pointer_house:owner,health:t.strength.max(1),on_map:true,movement_domain:1,coordinates:Some(ground::xy((2000+i as i32*40,2000))),object_type:match t.r#type{16=>15,7=>6,_=>1},..Default::default()}
}
fn aa(w:&World)->f64{
 let h=|id:u32,country:&str|House{array_index:id as i32,self_:id,faction:country.into(),..Default::default()};
 let s=GameState{houses:vec![h(1,"French"),h(2,"Arabs")],objects:vec![obj(w,"GACNST",11,1),obj(w,"NACNST",12,2),obj(w,"HTNK",13,2)],..Default::default()};
 let intel=crate::special::Intel::default();let snap=Snap::new(&intel,w,&s,&[],[0;4],0,vec![]);
 let v=View::build(&snap,&s.houses[0]);production::Inventory::observe(&v,&Brain::new(1,1),None).aa_for_test()
}
#[test]
fn production_and_combat_share_map(){
 let c=Case::new("aa",true);c.write("rulesmd.ini","[Cannon]\nAA=no\n");
 let mut w=c.world();let tank=obj(&w,"HTNK",5,2);
 let check=|w:&World,expected:bool|{
    assert_eq!(w.profile(&tank).unwrap().weapons[0].aa,expected);
    assert_eq!(w.aa_types.contains(&w.ids["HTNK"]),expected);
    assert_eq!(w.weapons[&w.ids["HTNK"]].aa,expected);
    println!("AA={} inventory={}",expected,aa(w));
    assert_eq!(w.by("HTNK").unwrap().cost,900);
    assert_eq!(aa(w),if expected{900.}else{0.});
 };
 check(&w,false);c.write("spawnmap.ini","[Cannon]\nAA=yes\n");
 w.refresh_combat(&c.0);check(&w,true);let rev=w.listener.model_rev;
 c.write("spawnmap.ini","[Cannon]\nAA=no\n[ArmorTypes]\nA=B\nB=A\n");
 w.refresh_combat(&c.0);assert!(w.listener.issue.is_some());assert_eq!(w.listener.model_rev,rev);check(&w,true);
 fs::remove_file(c.0.join("spawnmap.ini")).unwrap();w.refresh_combat(&c.0);assert!(w.listener.issue.is_none());check(&w,false);
}
#[test]
fn pack_matches_raw_catalog_and_domestic_roles(){
 let src=Case::new("src",false);let pack=Case::new("pack",true);
 let w=src.world();let p=pack.world();
 assert_eq!(w.cfg.type_order,p.cfg.type_order);assert_eq!(w.aa_types,p.aa_types);assert_eq!(w.flyers,p.flyers);
 assert_eq!(w.ident.mobile["YAREFN"],"SMIN");assert!(w.miner("YAREFN")&&w.miner("SMIN")&&w.refn("YAREFN"));
 for country in ["Americans","French","British","Germans","Alliance","Arabs","Russians","Africans","Confederation","YuriCountry"]{
    let want=match country{
      "YuriCountry"=>["YAPOWR","YABRCK","YAREFN","YAWEAP","NAPSIS","YATECH","SMIN","PCV","YAYARD","YACNST"],
      "Arabs"|"Russians"|"Africans"|"Confederation"=>["NAPOWR","NAHAND","NAREFN","NAWEAP","NARADR","NATECH","HARV","SMCV","NAYARD","NACNST"],
      _=>["GAPOWR","GAPILE","GAREFN","GAWEAP",if country=="Americans"{"AMRADR"}else{"GAAIRC"},"GATECH","CMIN","AMCV","GAYARD","GACNST"],
    };
    for (i,id)in want.into_iter().enumerate(){assert_eq!(w.ident.choice(country,i),id,"{country}/{i}");assert_eq!(p.ident.choice(country,i),id);}
 }
 let data=cases();assert_eq!(data.objects.len(),2384);
 for u in &data.objects{
    let t=&w.types[&u.pointer_technotypeclass];
    for tactical in [true,false]{assert_eq!(w.catalog.profile(t,u,tactical,None),p.catalog.profile(t,u,tactical,None),"{}",t.reg_id);}
 }
}
#[test]
fn mixed_known_unknown_and_bombs(){
 let case=Case::new("mixed",true);let w=case.world();
 let intel=crate::special::Intel::default();let s=GameState::default();
 let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
 let friend=obj(&w,"HTNK",1,98);let enemy=obj(&w,"MTNK",2,97);
 let test=|side:&[&Object]|battle::forecast::evaluate(&snap,[side,&[&enemy]],true,false,None);
 assert!(friend.health>100&&enemy.health>100);
 let base=test(&[&friend]).unwrap();
 for id in ["V3","IVAN","CIVAN","VIRUS","TELE","MIND"]{
    let mut more=obj(&w,id,3,98);
    let r=test(&[&friend,&more]).unwrap();
    assert!(r.grade.is_some()&&!r.status.contains("资料不足"),"{id}: {r:?}");
    let arm=&w.profile(&more).unwrap().weapons[0];
    if id=="V3"{assert_eq!(arm.damage,200.);more.combat_telemetry_version=1;more.veterancy=2.;assert_eq!(w.profile(&more).unwrap().weapons[0].damage,400.);}
    else if id.ends_with("IVAN"){assert_eq!((arm.damage,arm.fuse),(450.,450));}
    println!("HTNK plus {id} vs MTNK = {} {:?}",r.status,r.grade);
 }
 let missing=Object{pointer_self:77,pointer_technotypeclass:u32::MAX,..friend.clone()};
 let partial=test(&[&friend,&missing]).unwrap();
 assert!(partial.status.contains("部分单位"));assert_eq!(partial.grade,base.grade);
 assert!(test(&[&missing]).map_or(true,|x|x.grade.is_none()));
}
#[test]
fn mod_side_alias_and_local_choice(){
 let c=Case::new("roles",true);
 c.write("rulesmd.ini","[Countries]\n91=Example\n[Sides]\nMySide=Example\n[Example]\nSide=MySide\nMultiplay=yes\nAI.PowerPlants=PX\n[AI]\nBuildPower=PX\nBuildWeapons=FACTX\nBuildRefinery=OREX\n[General]\nHarvesterUnit=TRUCK\nBaseUnit=CARX\n[PX]\nOwner=Example\n[FACTX]\nOwner=Example\n[OREX]\nOwner=Example\n[TRUCK]\nOwner=Example\n[CARX]\nOwner=Example\nDeploysInto=YARDX\n[YARDX]\nOwner=Example\nConstructionYard=yes\n");
 c.write("UnitRoles.ini","[Aliases]\nNEWT=TELE\nNEWM=MIND\n[Roles.MySide]\nTech=LABX\nRadar=SHARED\n[Roles.Example]\nRadar=SPECIALRADAR\n[Control]\nPsychicCountries=Example\n");
 let w=c.world();
 for (i,id) in [(0,"PX"),(2,"OREX"),(3,"FACTX"),(4,"SPECIALRADAR"),(5,"LABX"),(6,"TRUCK"),(7,"CARX"),(9,"YARDX")]{assert_eq!(w.ident.choice("Example",i),id,"{i}");}
 assert!(w.playable(&House{array_index:5,self_:98,faction:"Example".into(),..Default::default()}));
 assert!(w.mcv("CARX")&&w.war("FACTX")&&w.miner("TRUCK")&&w.yard("YARDX")&&w.refn("OREX"));
 assert!(w.psychic_country("Example")&&!w.psychic_country("French"));
 assert_eq!(w.behavior("NEWT"),"TELE");assert_eq!(w.behavior("NEWM"),"MIND");
}
#[test]
fn ares_custom_armor_and_missiles(){
 let c=Case::new("ares",true);
 let common="[ArmorTypes]\nZinc=heavy\nCarbon=Zinc\nAura=15%\n[MTNK]\nArmor=Carbon\n[AP]\nVersus.Zinc=80%\nVersus.Carbon.ForceFire=no\nVersus.Carbon.Retaliate=yes\nVersus.Carbon.PassiveAcquire=no\n[V3]\nSpawns=Fireball\n[Fireball]\nMissile.Custom=yes\nMissile.Damage=137\nMissile.EliteDamage=289\nMissile.Warhead=AP\nMissile.EliteWarhead=AP\n";
 c.write("spawnmap.ini",common);let mut w=c.world();
 let target=obj(&w,"MTNK",35,1);let shooter=obj(&w,"HTNK",34,2);
 assert_eq!(w.profile(&target).unwrap().armor,12);
 let firing=w.profile(&shooter).unwrap();let a=&firing.weapons[0];
 assert_eq!(&a.verses[11..],&[0.8,0.8,0.15]);assert_eq!(a.access[12],armor::RETURN);
 assert!(w.eligible(&shooter,&target).is_empty());
 assert!(a.engages(12,&shooter,&Object{target_object:34,..target.clone()}));
 assert!(!a.engages(12,&Object{opportunity_fire:true,..shooter.clone()},&target));
 let mut v=obj(&w,"V3",37,2);assert_eq!(w.profile(&v).unwrap().weapons[0].damage,137.);
 v.combat_telemetry_version=1;v.veterancy=2.;assert_eq!(w.profile(&v).unwrap().weapons[0].damage,289.);
 c.write("spawnmap.ini",&format!("{common}Missile.Weapon=120mm\n"));
 w.refresh_combat(&c.0);assert_eq!(w.profile(&v).unwrap().weapons[0].damage,289.);
 v.veterancy=0.;assert_eq!(w.profile(&v).unwrap().weapons[0].damage,a.damage);
 c.write("spawnmap.ini",&format!("{common}Missile.EliteWeapon=120mm\n"));
 w.refresh_combat(&c.0);v.veterancy=2.;assert_eq!(w.profile(&v).unwrap().weapons[0].damage,a.damage);
}


#[test]
fn recorded_game_types(){

 let Some(dir)=std::env::var_os("NX_NEW_CASES").map(PathBuf::from)else{return};
 let case=Case::new("recorded",true);
 let initial=GameState::decode(&*fs::read(dir.join("frame.pb")).unwrap()).unwrap();
 let map=NavalMapQuery::decode(&*fs::read(dir.join("map.pb")).unwrap()).unwrap();
 let mut w=World::new(&case.0,&initial,&map).unwrap();
 assert!(w.by("HTNK").unwrap().cost>0);
 let old=aa(&w);
 case.write("spawnmap.ini","[Cannon]\nAA=yes\n");w.refresh_combat(&case.0);
 println!("recorded HTNK anti-air value {} to {}",old,aa(&w));
 assert_eq!(aa(&w)-old,w.by("HTNK").unwrap().cost as f64);
 let intel=crate::special::Intel::default();let s=GameState::default();
 let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
 let friend=obj(&w,"HTNK",1,98);let enemy=obj(&w,"MTNK",2,97);
 for id in ["V3","IVAN","CIVAN","TELE","MIND"]{
   let extra=obj(&w,id,3,98);
   let r=battle::forecast::evaluate(&snap,[&[&friend,&extra],&[&enemy]],true,false,None).unwrap();
   println!("real types, HTNK + {id}: {} {:?}",r.status,r.grade);
   assert!(r.grade.is_some()&&!r.status.contains("资料不足"));
 }
}

include!("difficulty_tests.rs");
