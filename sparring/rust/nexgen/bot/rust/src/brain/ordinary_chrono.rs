//! Chronosphere utility. Observe the source, destination and weapons in one snapshot.
use super::*;
use crate::brain::{ground::mid,task_book::{Book,Stage},profiles::Effect,road};
use indexmap::IndexMap;
use std::cmp::Reverse;
type Volley=Vec<(Ptr,f64)>;
fn around((x,y):Pos,offsets:&[Pos],test:impl Fn(Pos)->bool)->bool{
    offsets.iter().all(|&(dx,dy)|test((x+dx,y+dy)))
}
fn source(o:&Object)->Pos{cell(raw(o))}
fn maximum(v:&View,o:&Object)->f64{v.w.profile(o).map_or(0.,|p|p.reach())}
fn first_volley(v:&View,shooters:&[&Object],tank:&Object,landing:Pos)->Volley{
    let mut projected=tank.clone();
    let (x,y)=mid(landing);
    let pos=projected.coordinates.get_or_insert_default();
    pos.x=x;pos.y=y;
    shooters.iter().filter_map(|&unit|{
        let d=gap(road::origin(v.w,unit),(x,y));
        if d>maximum(v,unit){return None}
        let mut options=contact::arms(v,unit,&projected,true);
        options.retain(|w|w.kind==Effect::Direct&&d<=w.range&&d>=v.w.catalog.get(&w.name,"MinimumRange").parse().unwrap_or(0.));
        let damage=contact::hp_damage(v.w,unit,&projected,&options);
        (damage>0.).then_some((unit.pointer_self,damage))
    }).collect()
}
fn lethal_group(mut demands:Vec<(i32,Volley)>)->bool{
    if demands.is_empty(){return false}
    let mut flexibility=HashMap::<Ptr,usize>::new();
    for (_,shots) in &demands{
        for &(p,_) in shots{*flexibility.entry(p).or_default()+=1;}
    }
    demands.sort_by_key(|(hp,shots)|(shots.len(),Reverse(*hp)));
    let mut used=HashSet::new();
    for (hp,mut shots) in demands{
        shots.sort_by_key(|&(p,d)|(flexibility[&p],Reverse(d.to_bits()),p));
        let mut remaining=hp as f64;
        for (p,d) in shots{
            if !used.insert(p){continue}
            remaining-=d;
            if remaining<=0.{break}
        }
        if remaining>0.{return false}
    }
    true
}
fn lethal(v:&View,src:Pos,dry:Pos,group:&[&Object],shooters:&[&Object],cache:&mut HashMap<(Ptr,Pos),Volley>)->bool{
    let mut demands=vec![];
    for &u in group{
        if u.object_type!=1||u.movement_domain!=1{continue}
        if v.snap.intel.shield_time.get(&id(u)).is_some_and(|&t|t>0){return false}
        let (x,y)=source(u);
        let landing=(dry.0+x-src.0,dry.1+y-src.1);
        let shots=cache.entry((u.pointer_self,landing)).or_insert_with(||first_volley(v,shooters,u,landing));
        if shots.iter().map(|q|q.1).sum::<f64>()<u.health as f64{return false}
        demands.push((u.health,shots.clone()));
    }
    lethal_group(demands)
}
// A water dump can score against a whole group even though the engine
// leaves every iron-curtained tank behind. Preserve the selected centre
// and the original ranking if at least one scoring unit can be moved.
fn protected_tank(v:&View,u:&Object)->bool{
    u.object_type==1 && u.movement_domain==1 &&
        v.snap.intel.shield_time.get(&id(u)).is_some_and(|&left|
            left>0 && (left as u32)>v.f.saturating_sub(v.snap.intel.frame))
}
fn water_value(v:&View,u:&Object,to_sea:bool)->bool{
    if u.object_type==15{return true}
    if u.object_type!=1||(u.movement_domain==1)!=to_sea{return false}
    let zone=v.w.catalog.get(v.w.name(u),"MovementZone").to_ascii_lowercase();
    !zone.contains("amphibious")&&!zone.contains("fly")
}
fn movable(v:&View,u:&Object)->bool{
    !(u.object_type==6||!matches!(u.movement_domain,1|2)||u.in_limbo||u.immobilized||
        u.object_type==1&&u.movement_domain==1&&v.w.seas.open_water.contains(&source(u))||
        v.w.catalog.get(v.w.name(u),"Warpable").eq_ignore_ascii_case("no"))
}
fn discharge_points(v:&View,radius:f64,selected:Option<(Pos,Pos)>)->Option<(Pos,Pos)>{
    let (src,dest)=selected?;
    if !v.w.seas.open_water.contains(&cell(dest))||v.snap.intel.shield_time.is_empty(){return selected}
    let (x,y)=cell(src);
    let mut immune=false;
    let offsets=chrono::disk(radius);
    for &u in &v.enemy{
        let (a,b)=source(u);
        if !offsets.contains(&(a-x,b-y))||!movable(v,u)||!water_value(v,u,true){continue}
        if !protected_tank(v,u){return selected}
        immune=true;
    }
    if !immune{return selected}
    // No useful victim survives this check. Keep all cluster centres in
    // discovery order, but only score movable victims in the second pass.
    rank_ordinary(v,radius,true)
}
fn ordinary(v:&View,radius:f64)->Option<(Pos,Pos)>{
    rank_ordinary(v,radius,false)
}

fn rank_ordinary(v:&View,radius:f64,usable:bool)->Option<(Pos,Pos)>{
    let land=&v.w.ground.passable;
    if land.is_empty(){return None}
    let water=&v.w.seas.open_water;
    let offsets=chrono::disk(radius);
    let mut groups:IndexMap<Pos,Vec<&Object>>=IndexMap::new();
    for &u in &v.enemy{
        if !movable(v,u){continue}
        let (x,y)=source(u);
        for &(i,j) in &offsets{groups.entry((x-i,y-j)).or_default().push(u);}
    }
    if groups.is_empty(){return None}
    let mut protected=HashSet::new();
    let mut occupied=HashSet::new();
    for u in v.snap.s.objects.iter().filter(|o|live(o)){
        if u.object_type==6{
            if !v.snap.s.houses.iter().any(|h|h.self_==u.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special")){continue}
            let (x,y)=source(u);
            let s=v.w.size(u.pointer_technotypeclass);
            for i in x..x+s.w{for j in y..y+s.h{occupied.insert((i,j));}}
        }else if task_motion::friendly(v,u)&&(u.movement_domain!=3||u.coordinates.is_none_or(|p|p.z==0)){
            protected.insert(source(u));
        }
    }
    occupied.extend(&protected);
    let clear=|p,tiles:&HashSet<Pos>|around(p,&offsets,|q|tiles.contains(&q)&&!occupied.contains(&q));
    let sea=v.w.seas.open_order.iter().copied().find(|&p|clear(p,water));
    let mut density=HashMap::<Pos,usize>::new();
    let mut shooters=vec![];
    let dry=if sea.is_some(){
        v.w.ground.land_order.iter().copied().find(|&p|clear(p,land))
    }else{
        let mut own=v.own.iter().copied().filter(|u|u.object_type!=6&&u.movement_domain==1).collect::<Vec<_>>();
        own.extend(v.own.iter().copied().filter(|u|u.object_type==6&&v.w.types.get(&u.pointer_technotypeclass).is_some_and(defense)&&maximum(v,u)>0.));
        let area=chrono::disk(5.);
        for &u in &own{
            let (x,y)=source(u);
            for &(i,j) in &area{*density.entry((x-i,y-j)).or_default()+=1;}
        }
        let p=density.keys().copied().filter(|&p|clear(p,land)).min_by_key(|p|(Reverse(density[p]),*p))?;
        for u in own{
            if u.health<=0||matches!(u.current_mission,18|19)||u.in_limbo||u.immobilized||
                u.transporter!=0||u.has_locomotor_attack||maximum(v,u)<=0.{continue}
            if u.object_type==6&&v.h.power_drain>v.h.power_output&&yes(v.w.catalog.get(v.w.name(u),"Powered")){continue}
            shooters.push(u);
        }
        if shooters.is_empty(){return None}
        Some(p)
    };
    let mut cache=HashMap::new();
    let mut best=None;
    let mut score=0i64;
    for (src,group) in groups{
        if !land.contains(&src)&&!water.contains(&src)||!around(src,&offsets,|p|!protected.contains(&p)){continue}
        for dest in [sea,dry].into_iter().flatten(){
            if src==dest{continue}
            if sea.is_none()&&(src.0.abs_diff(dest.0).max(src.1.abs_diff(dest.1))<=3||
                density.get(&src).copied().unwrap_or(0)>=density[&dest]){continue}
            let value=group.iter().copied().filter(|u|{
                if sea.is_none(){return u.object_type==1&&u.movement_domain==1}
                water_value(v,u,sea==Some(dest))&&(!usable||!protected_tank(v,u))
            }).map(|u|v.w.price(u)as i64).sum();
            if value>score&&(sea.is_some()||lethal(v,src,dest,&group,&shooters,&mut cache)){
                best=Some((mid(src),mid(dest)));score=value;
            }
        }
    }
    best
}
// A whole battle pass can separate the decision frame and the two
// clicks. Check a single current board for both ends of a water dump.
fn water_launch(v:&View,radius:f64,chosen:(Pos,Pos),state:Option<&GameState>)->Result<Option<(Pos,Pos)>>{
    let Some(s)=state else{return Ok(discharge_points(v,radius,Some(chosen)))};
    anyhow::ensure!(s.economy_session_id==v.snap.s.economy_session_id,"new game before chronosphere");
    if s.current_frame<=v.f{return Ok(discharge_points(v,radius,Some(chosen)))}
    let Some(h)=s.houses.iter().find(|a|a.self_==v.h.self_&&a.array_index==v.h.array_index&&!a.defeated)
        else{return Ok(None)};
    let snap=v.snap.combat_snapshot(s);
    let recent=View::build(&snap,h);
    let points=ordinary(&recent,radius);
    Ok(discharge_points(&recent,radius,points))
}

impl Reaction{
    pub(super) fn ordinary_chrono(&mut self,v:&View,book:&Book,io:&mut impl Native,testing:bool)->Result<()>{
        if v.w.catalog.countries.side(&v.h.faction)!=Some("GDI"){return Ok(())}
        let Some((index,radius))=chrono::ready(v)else{return Ok(())};
        if self.last_chrono.is_some_and(|f|v.f.saturating_sub(f)<60)||
            book.tasks.values().any(|t|t.action()=="ChronoTeam"&&t.stage==Stage::Active&&t.raid.sent.is_none()){return Ok(())}
        self.last_chrono=Some(v.f);
        let selected=ordinary(v,radius);
        let points=if let Some(plan)=selected.filter(|p|v.w.seas.open_water.contains(&cell(p.1))){
            let recent=io.chrono_snapshot()?;
            if testing{io.observe(serde_json::json!({"chrono_initial":plan,"launch_frame":recent.as_ref().map(|s|s.current_frame)}));}
            water_launch(v,radius,plan,recent.as_ref())?
        }else{selected};
        if testing{io.observe(serde_json::json!({"ordinary_chrono":points,"index":index,"radius":radius}));}
        if let Some((src,dest))=points{chrono::send(v,index,src,dest,io);}
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::{directions::{campaign::fixtures::{map,state},tests::replay_setup},point_order};
    use serde_json::{json,Value,from_value};
    use crate::special::Intel;
    #[test]
    fn ordinary23_water_bridge_and_volley(){
        let Some((mut w,dir))=replay_setup()else{return};map(&mut w,false);
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("ordinary23.json")).unwrap()).unwrap();
        let mut errors=[0usize;5];
        let mut count=[0;5];
        let mut before=None;
        assert_eq!(rows.len(),1080);
        for row in &rows{
            let shape:usize=from_value(row["shape"].clone()).unwrap();
            if Some(shape)!=before{
                w.ground.land_order=point_order::frozen((0..45).flat_map(|y|(if shape==4{11}else{0}..75).map(move|x|(x,y))));
                w.ground.passable=w.ground.land_order.iter().copied().collect();
                w.seas.open_order=point_order::ordered((31..if shape==2{34}else{67}).flat_map(|x|(45..if shape==2{48}else{60}).map(move|y|(x,y)))
                    .filter(|&p|matches!(shape,1..=3)&&(shape!=2||p!=(32,46))));
                w.seas.open_water=w.seas.open_order.iter().copied().collect();
                before=Some(shape);
            }
            let mut s=state(&mut w,row);
            s.houses[0].power_drain=if row["low"]==true{50}else{0};
            for (i,u) in s.objects.iter_mut().enumerate(){
                let o=&row["units"][i];
                u.transporter=from_value(o[13].clone()).unwrap();
                u.immobilized=o[14]==true;
                u.has_locomotor_attack=o[15]==true;
            }
            let mut intel=Intel::default();
            for o in row["shield"].as_array().unwrap(){intel.shield_time.insert(from_value(o.clone()).unwrap(),100);}
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let got=ordinary(&v,row["radius"].as_f64().unwrap());
            if got.is_some(){count[shape]+=1;}
            if json!(got)!=row["expected"]{
                if errors[shape]<4{eprintln!("shape {shape} seed {} radius {} got {:?} expected {}",row["seed"],row["radius"],got,row["expected"]);}
                errors[shape]+=1;
            }
        }
        eprintln!("ordinary 1080: plans {count:?}, discrepancies {errors:?}");
        assert_eq!(errors,[0;5]);
        assert_eq!(count,[96,204,128,201,89]);
    }

    #[test]
    fn water_drop_keeps_charge_for_immune_group_and_rechecks_other_centres(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        w.ground.land_order=point_order::frozen((0..45).flat_map(|y|(0..75).map(move|x|(x,y))));
        w.ground.passable=w.ground.land_order.iter().copied().collect();
        w.seas.open_order=point_order::ordered((31..67).flat_map(|x|(45..60).map(move|y|(x,y))));
        w.seas.open_water=w.seas.open_order.iter().copied().collect();
        let mut base=json!({"frame":210,"houses":[[1,1,false,8],[2,2,false,0],[3,3,false,2]],"units":[]});
        let keys=[(102,1102),(103,1103),(104,1104),(105,1105)];
        for (n,(x,y,name,cost))in [(13,14,"APOC",1750),(14,13,"HTNK",900),(14,14,"HTNK",900),
                                  (49,33,"HTNK",900)].into_iter().enumerate(){
            let (p,uid)=keys[n];
            base["units"].as_array_mut().unwrap().push(json!([p,uid,2,name,1,x*256+128,y*256+128,400,cost,5,0,false,false,0,false,false]));
        }
        let mut check=|count:usize,shield:usize,left:i32,reused:bool|{
            let mut row=base.clone();
            row["units"].as_array_mut().unwrap().truncate(count);
            let s=state(&mut w,&row);
            let mut intel=Intel{frame:200,..Default::default()};
            for &(p,uid) in keys.iter().take(shield){intel.shield_time.insert((p,uid+u32::from(reused)),left);}
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let plan=ordinary(&v,1.4);
            assert!(plan.is_some()&&v.w.seas.open_water.contains(&cell(plan.unwrap().1)));
            (plan,discharge_points(&v,1.4,plan))
        };
        let a=check(3,0,0,false).0;
        for n in 0..3{assert_eq!(check(3,n,50,false),(a,a));}
        assert_eq!(check(3,3,11,false),(a,None));
        for left in [-1,0,1,10]{assert_eq!(check(3,3,left,false),(a,a));}
        assert_eq!(check(3,3,50,true),(a,a));
        let (preferred,alternate)=check(4,3,50,false);
        assert_eq!(preferred,a);
        let (from,to)=alternate.unwrap();
        let (x,y)=cell(from);
        assert!((x-49).abs()<=1&&(y-33).abs()<=1);
        assert_eq!(to,a.unwrap().1);
        assert_eq!(check(4,4,50,false),(a,None));
    }

    #[test]
    fn water_drop_uses_current_source_and_cancels_on_defeat(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        w.ground.land_order=point_order::frozen((0..45).flat_map(|y|(0..75).map(move|x|(x,y))));
        w.ground.passable=w.ground.land_order.iter().copied().collect();
        w.seas.open_order=point_order::ordered((31..67).flat_map(|x|(45..60).map(move|y|(x,y))));
        w.seas.open_water=w.seas.open_order.iter().copied().collect();
        let row=json!({"frame":120,"houses":[[1,1,false,8],[2,2,false,0],[3,3,false,2]],
            "units":[[304,830,2,"HTNK",1,2688,2688,400,900,2,0,false,false]]});
        let s=state(&mut w,&row);
        let intel=Intel{frame:120,..Default::default()};
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let plan=ordinary(&v,1.4).unwrap();
        let mut now=s.clone();
        now.objects[0].coordinates=Some(ground::xy(mid((45,32))));
        let update=|s:&GameState|water_launch(&v,1.4,plan,Some(s));
        assert_eq!(update(&now).unwrap(),Some(plan));
        now.current_frame+=45;
        let revised=update(&now).unwrap().unwrap();
        assert_ne!(revised.0,plan.0);
        let (x,y)=cell(revised.0);
        assert!((x-45).abs()<=1&&(y-32).abs()<=1);
        now.objects[0].in_limbo=true;
        assert_eq!(update(&now).unwrap(),None);
        now.objects[0].in_limbo=false;
        now.houses[0].defeated=true;
        assert_eq!(update(&now).unwrap(),None);
        now.houses[0].defeated=false;
        now.economy_session_id+=1;
        assert!(update(&now).is_err());
    }
}
