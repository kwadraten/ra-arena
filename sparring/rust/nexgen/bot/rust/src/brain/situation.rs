//! Strategic observations. A production ledger counts living field objects,
//! whereas the army summary, base pressure and hostile threat meter each have
//! their own reference selection rules. None replaces tactical recognition.
use super::*;
use serde_json::{json,Value};

type Point=(f64,f64);
fn coord(o:&Object)->Point{o.coordinates.map(|c|(c.x as f64,c.y as f64)).unwrap_or_default()}
pub(super) fn grid(p:Point)->Pos{((p.0.round_ties_even()as i32).div_euclid(256),(p.1.round_ties_even()as i32).div_euclid(256))}
// Integer lepton deltas on a game map have exact squares and sum.
// For fractional army centroids accumulate the lost low bits of
// both products and the sum, then correct the square root once.
pub(super) fn cells(p:Point,q:Point)->f64{
    let (x,y)=((p.0-q.0).abs(),(p.1-q.1).abs());
    let (a,b)=if x>=y{(x,y)}else{(y,x)};
    let aa=a*a;
    let bb=b*b;
    let sum=aa+bb;
    let root=sum.sqrt();
    if a<33_554_432. && a.trunc()==a && b.trunc()==b{return root/256.}
    if root==0. || !root.is_finite(){return a.hypot(b)/256.}
    let lost=((aa-sum)+bb)+a.mul_add(a,-aa)+b.mul_add(b,-bb);
    (root+((-root).mul_add(root,sum)+lost)/(2.*root))/256.
}
fn mean(points:impl Iterator<Item=Point>)->Option<Point>{
    let (x,y,n)=points.fold((0.,0.,0.),|(x,y,n),(a,b)|(x+a,y+b,n+1.));
    (n>0.).then(||(x/n,y/n))
}
fn ally(a:&House,b:&House)->bool{a.allies_mask & 1u32.checked_shl(b.array_index as u32).unwrap_or(0)!=0}
pub(super) fn environment(h:&House)->bool{matches!(h.name.as_str(),"Neutral"|"Special")||matches!(h.faction.as_str(),"Neutral"|"Special")}
// WorldModel's diplomatic roster includes defeated countries. It is used
// for strategic country bonuses only, never to admit a combat target.
pub(super) fn diplomatic_enemy(me:&House,b:&House)->bool{
    me.self_!=b.self_&&!environment(b)&&!ally(me,b)&&!ally(b,me)
}
pub(super) fn economic_enemy(me:&House,b:&House)->bool{
    me.self_!=b.self_&&!b.defeated&&!environment(b)&&!ally(me,b)
}
// Battlefield.perceived is per firing owner. Keep economic counting
// separate, and use the current rules catalog for custom units.
pub(super) fn perceived(s:&Snap, h:&House, o:&Object)->bool {
    if o.recognition_telemetry_version==0 {return true}
    let bit=1u32 << h.array_index;
    if o.cloak_state==2 && (s.masks[2]|o.detected_houses)&bit==0 {return false}
    if !o.disguised || o.disguise_revealed || o.disguise_detected_houses&bit!=0 {return true}
    let catalog=&s.w.catalog;
    let reg=s.w.name(o);
    let feature=match o.object_type {
        15 if catalog.yes(reg,"CanDisguise")=>0,
        1 if catalog.yes(reg,"DisguiseWhenStill")=>1,
        _=>return true,
    };
    if s.masks[feature]&bit!=0 {return true}
    // The detector can appear after its target in the object array.
    s.s.objects.iter().any(|u| {
        if u.pointer_house!=h.self_ || u.object_type==6 || !live(u) ||
            !s.w.types.contains_key(&u.pointer_technotypeclass) {return false}
        if u.target_object==o.pointer_self {return true}
        let typ=s.w.name(u);
        catalog.yes(typ,"DetectDisguise") &&
            ground::gap(ground::raw(u),ground::raw(o))<=catalog.n(typ,"DetectDisguiseRange",
                catalog.n("General","DefaultDisguiseDetectionRange",0.))
    })
}
fn army(t:&Type)->bool{
    let name=t.name.to_ascii_lowercase();
    let parts:HashSet<_>=name.split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect();
    let has=|x:&str|parts.contains(x);
    !["miner","harvester","mcv","engineer","spy"].into_iter().any(has)
        &&!(has("construction")&&has("vehicle"))
        &&!((has("ore")||has("resource"))&&has("collector"))
        &&!(has("slave")&&parts.len()==1+has("yuri")as usize)
        &&!((has("hover")||has("amphibious"))&&has("transport"))
}
fn army_member(u:&Object,types:&HashSet<u32>)->bool{
    // A mod can register a harvester under a combat vehicle's display name.
    !u.is_harvester&&matches!(u.object_type,0|1|2|15)&&types.contains(&u.pointer_technotypeclass)
}
fn armed(t:&Type)->bool{
    t.cost>0&&!["Miner","Harvester","Construction Vehicle","MCV"].iter().any(|&s|t.name.contains(s))
}

#[derive(Clone,Copy,Default)]
pub(super) struct Water{pub(super) size:usize,pub(super) fraction:f64,pub(super) interior:f64}
#[derive(Clone,Copy,Default)]
struct Verdict{
    kind:&'static str,water:Water,path:f64,divide:bool,permitted:bool,
    small:bool,near:bool,
}
fn classify(water:Water,path:f64,divide:bool,permitted:bool)->Verdict{
    let small=(1..8000).contains(&water.size);
    let near=path<=60.&&!divide;
    let kind=if water.size==0{"未知"}
        else if small||near{"刺刀"}else if water.fraction>=0.12&&water.interior>=0.30&&permitted{"海战"}else{"常规"};
    Verdict{kind,water,path,divide,permitted,small,near}
}
impl Verdict{
    fn describe(self)->Value{
        let w=self.water;
        let reason=match self.kind{
            "未知"=>"几何未就绪".to_owned(),
            "刺刀"=>if self.small{if self.near{"小图+近无天堑"}else{"小图"}}else{"近无天堑"}.to_owned(),
            "海战"=>format!("内海{:.2}够",w.interior),
            _=>"常规陆战".to_owned()
        };
        json!({"map_type":self.kind,"reason":reason,"size_cells":w.size,"enemy_path_cells":self.path,"has_divide":self.divide,"water_frac":w.fraction,"interior_water_frac":w.interior,"naval_allowed":self.permitted})
    }
}

#[derive(Default)]
struct Intent{
    seen:HashSet<(i32,i32,u32,u32)>,
    orders:HashMap<i32,Vec<(u32,Option<i32>,Value)>>,
}
impl Intent{
    fn observe(&mut self,s:&GameState,seat:i32){
        use event::Data;
        let f=s.current_frame;
        for e in s.do_list.iter().chain(&s.megamission_list){
            let k=e.house_index;
            if k<0||k==seat||!self.seen.insert((k,e.event_type,e.frame,e.timing)){continue}
            let (mission,order)=match e.data.as_ref(){
                Some(Data::MegaMission(m))=>{
                    let d=m.destination.unwrap_or_default();let a=m.target.unwrap_or_default();
                    (Some(m.mission),json!({"kind":"mega","frame":f,"mission":m.mission,"dest_id":d.m_id,"dest_rtti":d.m_rtti,"target_id":a.m_id,"target_rtti":a.m_rtti}))
                }
                Some(Data::Production(p))=>(None,json!({"kind":"produce","frame":f,"rtti":p.rtti_id,"heap":p.heap_id})),
                Some(Data::Place(p))=>{let q=p.location.unwrap_or_default();(None,json!({"kind":"place","frame":f,"x":q.x,"y":q.y}))}
                _=>continue
            };
            self.orders.entry(k).or_default().push((f,mission,order));
        }
        self.orders.retain(|_,items|{items.retain(|i|f.saturating_sub(i.0)<=150);!items.is_empty()});
        if self.seen.len()>8000{self.seen.clear()}
    }
    fn summary(&self)->Value{
        let mut out=json!({});
        for (seat,orders)in &self.orders{
            let strength=orders.iter().filter(|o|matches!(o.1,Some(1|15|29))).count().min(6)as f64/6.;
            out[seat.to_string()]=json!([orders.iter().map(|o|&o.2).collect::<Vec<_>>(),orders.iter().filter(|o|o.1.is_none()).map(|o|&o.2).collect::<Vec<_>>(),strength]);
        }
        out
    }
}

#[derive(Default)]
struct Enemy{
    owner:u32,
    anchor:Option<Point>,
    structures:HashMap<String,usize>, troops:HashMap<String,usize>,
    buildings:usize,units:usize,value:i64,tech:i32,
    straight:f64,land:f64,production:Vec<(Option<String>,f64,Vec<String>)>
}
impl Enemy{
    fn read(v:&View,h:&House,group:&[&Object],origin:Point)->Self{
        let w=v.w;
        let mut a=Self{owner:h.self_,..Default::default()};
        for &u in group{
            let t=&w.types[&u.pointer_technotypeclass];
            if u.object_type==6{
                if let Some(n)=a.structures.get_mut(&t.name){*n+=1}else{a.structures.insert(t.name.clone(),1);}
                a.buildings+=1;
                a.tech=a.tech.max(t.tech_level);
            }else{
                a.units+=1;
                if army_member(u,&w.armies){
                    if let Some(n)=a.troops.get_mut(&t.name){*n+=1}else{a.troops.insert(t.name.clone(),1);}
                    a.value+=t.cost as i64;
                }
            }
        }
        a.anchor=anchor(group);
        a.straight=a.anchor.map_or(f64::INFINITY,|p|cells(origin,p));
        a.land=a.anchor.map(|p|v.w.ground.geo.capped(&v.w.nav,grid(origin),grid(p),60000).0).filter(|d|d.is_finite()).unwrap_or(a.straight);
        let name=|q:&u32|v.snap.index.get(q).and_then(|u|w.types.get(&u.pointer_technotypeclass)).map(|t|t.name.clone());
        for f in v.snap.s.factories.iter().filter(|f|f.owner==a.owner){
            a.production.push((name(&f.object),f.progress_timer as f64/54.,f.queued_objects.iter().filter_map(name).collect()));
        }
        a
    }
    fn describe(&self,h:&House)->Value{
        let mut keys=self.structures.keys().collect::<Vec<_>>();keys.sort_unstable();
        let production=self.production.iter().map(|(now,p,q)|json!({"now":now,"progress":p,"queue":q})).collect::<Vec<_>>();
        json!({"ptr":self.owner,"array_index":h.array_index,"name":h.name,"faction":h.faction,
               "is_human":h.is_human_player,"money":h.money,"start_credits":h.start_credits,
               "power_output":h.power_output,"power_drain":h.power_drain,"base_anchor":self.anchor,
               "building_counts":self.structures,"army_counts":self.troops,"army_value":self.value,
               "n_buildings":self.buildings,"n_units":self.units,"has_buildings":keys,"max_tech_level":self.tech,
               "dist_to_me_straight":self.straight,"dist_to_me_land":self.land,"production":production})
    }
}
pub(super) fn army_types(types:&HashMap<u32,Type>)->HashSet<u32>{
    types.iter().filter_map(|(&k,t)|army(t).then_some(k)).collect()
}
fn anchor(units:&[&Object])->Option<Point>{
    mean(units.iter().filter(|u|u.object_type==6).map(|u|coord(u)))
        .or_else(||mean(units.iter().map(|u|coord(u))))
}
fn threat(point:Point,foes:&[(Point,i32)])->f64{
    foes.iter().fold(0.,|total,&(q,cost)|total+(1.-cells(point,q)/6.).max(0.)*cost as f64)
}
#[cfg(test)]
#[test]
fn perception26_summary_roster(){
    use prost::Message;
    use std::{fs,path::{Path,PathBuf}};
    let Some(base)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(base).join("双对话续工_20261227/A");
    let dir=root.join("fields");let room=dir.join("room");
    let get=|k:&str|fs::read(room.join(k)).unwrap();
    let init=GameState::decode(&*get("initial.pb")).unwrap();
    let naval=NavalMapQuery::decode(&*get("map.pb")).unwrap();
    let intel=crate::special::Intel::default();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&naval).unwrap();
    let expected:Vec<Value>=serde_json::from_slice(&fs::read(root.join("summary/reference.json")).unwrap()).unwrap();
    let raw=fs::read(dir.join("states.bin")).unwrap();let mut bytes=&raw[..];let mut lines=vec![];
    for f in 7550..=7680u32{
        let len=u32::from_le_bytes(bytes[..4].try_into().unwrap())as usize;
        let s=GameState::decode(&bytes[4..4+len]).unwrap();bytes=&bytes[4+len..];
        assert_eq!(s.current_frame,f);
        if matches!(f,7550|7629){
            w.update_minerals(MapData::decode(&*get(if f==7550{"ore-7435.pb"}else{"ore-7629.pb"})).unwrap());
        }
        for mode in 0..if matches!(f,7550|7629|7680){3}else{1}{
            let mut t=s.clone();
            for h in &mut t.houses{
                if mode==1{h.allies_mask=(1<<30)-1;}
                if mode==2{
                    match h.array_index{
                        0=>{h.name="先手".into();h.faction="First".into();h.allies_mask=1;}
                        1|2=>{h.allies_mask=1<<h.array_index;h.name=format!("守方{}",h.array_index);}
                        _=>{}
                    }
                }
            }
            w.refresh_fields(&t);
            let snap=Snap::new(&intel,&w,&t,&[],[0;4],0,vec![]);
            for seat in [1,2]{
                let h=t.houses.iter().find(|h|h.array_index==seat).unwrap();
                let mut r=Reading::default();
                r.assess(&View::build(&snap,h));
                lines.push(json!([f,mode,seat,r.perception_summary(&snap,h)]));
            }
        }
    }
    assert!(bytes.is_empty());
    if let Some(path)=std::env::var_os("NX_SUMMARY26_ROSTER"){
        fs::write(path,serde_json::to_vec(&lines).unwrap()).unwrap();
    }
    assert_eq!((lines.len(),expected.len()),(274,274));
    for (x,y) in lines.iter().zip(expected.iter()){assert_eq!(x,y);}
}

#[cfg(test)]
#[test]
fn perception26_assess_bits(){
 use std::{fs,path::PathBuf};
 use prost::Message;
 use serde_json::{Value,json};
 let home=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("sense26_cases");

 let (mut w,dir)=directions::tests::replay_setup().unwrap();
 let empty=crate::special::Intel::default();
 let cases:Vec<Value>=serde_json::from_slice(&fs::read(home.join("edge.json")).unwrap()).unwrap();
 let bytes=fs::read(home.join("cases.bin")).unwrap();let mut buf=&bytes[..];
 let mut last="";let mut out=vec![];let mut wrong=vec![];let mut summaries=vec![];
 for (i,x)in cases.iter().enumerate(){
  let m=x["map"].as_str().unwrap();
  if last!=m{
   if m=="unready"{assert_eq!(w.ground.water.size,0);}
   else{
    let map=MapData::decode(&*fs::read(home.join(format!("{m}.pb"))).unwrap()).unwrap();
    w.init_terrain(&map);
   }
   last=m;
  }
  let n=u32::from_le_bytes(buf[..4].try_into().unwrap())as usize;
  let s=GameState::decode(&buf[4..4+n]).unwrap();buf=&buf[n+4..];
  let snap=Snap::new(&empty,&w,&s,&[],[0;4],0,vec![]);
  let v=View::build(&snap,&s.houses[1]);
  let mut result=Reading::default();result.assess(&v);
  summaries.push(result.perception_summary(&snap,v.h));
  let view=result.describe(&v);
  let [rush,eco,naval,army]=result.values;
  let bits=[result.distance,result.rush,result.base_threat,rush,eco,naval,army].map(f64::to_bits);
  let first=result.assets.first().map(|(tag,pt,amt)|json!([tag,pt,amt.to_bits()]));
  let got=json!({"bits":bits,"anchors":[result.origin,result.goal],"big":result.big,"under":view["threat"]["is_under_pressure"],"strongest":result.strongest,"asset":first});
  // Reference coordinates can be JSON integers or means. Compare
  // the exact double values, keeping the integer bit fields intact.
  fn point_bits(point:&mut Value){
    if let Some(pair)=point.as_array_mut(){
      assert_eq!(pair.len(),2);
      for n in pair{*n=json!(n.as_f64().unwrap().to_bits());}
    }else{assert!(point.is_null())}
  }
  fn measured(mut row:Value)->Value{
    for p in row["anchors"].as_array_mut().unwrap(){point_bits(p)}
    if !row["asset"].is_null(){point_bits(&mut row["asset"][1]);}
    row
  }
  if measured(got.clone())!=measured(x["expect"].clone()){wrong.push(i);}
  out.push(got);
 }
 assert!(buf.is_empty());
 if let Some(path)=std::env::var_os("NX_SUMMARY26_EDGES"){
  fs::write(path,serde_json::to_vec(&summaries).unwrap()).unwrap();
 }
 for (x,y) in summaries.iter().zip(&cases){assert_eq!(Some(x.as_str()),y["summary"].as_str());}
 let mut distances=vec![];
 let map=MapData::decode(&*fs::read(dir.parent().unwrap().join("rooms/heck-terrain/terrain.pb")).unwrap()).unwrap();
 w.init_terrain(&map);
 let mut group=None;let mut reading=Reading::default();let mut history=vec![];
 for row in directions::tests::march_data(&dir,"situation"){
  let s=GameState::decode(&*fs::read(dir.join(row[1].as_str().unwrap())).unwrap()).unwrap();
  if group!=row[0].as_u64(){reading=Reading::default();group=row[0].as_u64();}
  let snap=Snap::new(&empty,&w,&s,&[],[0;4],0,vec![]);
  let h=s.houses.iter().find(|h|h.array_index==row[2]["seat"]).unwrap();
  let v=View::build(&snap,h);reading.assess(&v);
  distances.push(reading.opponents.iter().map(|e|e.straight.to_bits()).collect::<Vec<_>>());
  history.push(reading.describe(&v));
 }
 if let Some(p)=std::env::var_os("NX_SENSE26_RESULTS"){
   fs::write(p,serde_json::to_vec(&(out,&history,&distances)).unwrap()).unwrap();
 }
 let expected:Vec<Vec<u64>>=serde_json::from_slice(&fs::read(home.join("history.json")).unwrap()).unwrap();
 let delta=distances.iter().zip(&expected).filter(|(x,y)|x!=y).count();
 eprintln!("distance differences {delta}");
 assert_eq!((expected.len(),distances.len(),delta),(219,219,0));
 eprintln!("{} historic and {} stress snapshots. {} raw JSON differences {:?}",history.len(),cases.len(),wrong.len(),wrong.iter().take(8).collect::<Vec<_>>());
 assert_eq!((history.len(),cases.len()),(219,1028));
 assert!(wrong.is_empty());
}

#[derive(Default)]
pub(super) struct Reading{
    pub(super) frame:Option<u32>,updates:u32,
    known:bool,verdict:Verdict,origin:Option<Point>,goal:Option<Point>,
    distance:f64,rush:f64,big:bool,values:[f64;4],
    hostiles:usize,enemy_value:i64,centre:Option<Point>,base_threat:f64,
    assets:Vec<(&'static str,Point,f64)>,pub(super) level:f64,
    strongest:Option<u32>,opponents:Vec<Enemy>,history:Intent,active:bool
}
impl Reading{
    // The first diplomatic enemy supplies the matchup. The strongest enemy
    // supplies the display name, while the range uses all enemy anchors.
    fn perception_summary(&self,s:&Snap,me:&House)->String{
        use std::fmt::Write;
        let frame=s.s.current_frame;
        let houses=&s.s.houses;
        let enemy=houses.iter().find(|h|diplomatic_enemy(me,h)).map_or("None",|h|h.faction.as_str());
        let size=if self.big{"大"}else{"小"};
        let pressure=if self.base_threat>=500.{"True"}else{"False"};
        let fields=&s.w.fields;
        let rich=fields.iter().filter(|x|x.rich()).count();
        let mut line=format!("f={frame} 图{size} rush{:.2} 矿田{}(富{rich}) 对位{}vs{enemy} 敌军值{} 受压{pressure}",
            self.rush,fields.len(),me.faction,self.enemy_value);
        if let Some(h)=self.strongest.and_then(|id|houses.iter().find(|h|h.self_==id)){
            write!(line," 主敌{}陆距{:.0}",h.name,self.distance).unwrap();
        }
        line
    }
    pub(super) fn poll(&mut self,v:&View){
        // Same clock as IraqCommander.decide. This never gates a combat,
        // economic, placement or delivery tick.
        if self.frame.is_some_and(|f|v.f>=f&&v.f-f<30){return}
        self.assess(v);
    }
    fn assess(&mut self,v:&View){
        if self.frame.is_some_and(|f|f>v.f){*self=Self::default()}
        self.frame=Some(v.f);self.updates+=1;
        let w=v.w;let me=v.h;
        let mut ours=vec![];let mut theirs=vec![];let mut foes=vec![];
        let enemies=v.snap.s.houses.iter().filter(|h|h.self_!=me.self_&&!environment(h)&&!ally(me,h)&&!ally(h,me)).collect::<Vec<_>>();
        let mut groups=enemies.iter().map(|h|(h.self_,vec![])).collect::<HashMap<_,_>>();
        let hostile=v.snap.s.houses.iter().filter(|h|!me.defeated&&!h.defeated&&me.self_!=h.self_&&!ally(me,h)&&!ally(h,me)).map(|h|h.self_).collect::<HashSet<_>>();
        let mut nearby=vec![];
        for o in &v.snap.s.objects{
            let Some(t)=w.types.get(&o.pointer_technotypeclass)else{continue};
            if o.health>0&&o.object_type!=6&&t.cost>0&&hostile.contains(&o.pointer_house){nearby.push(coord(o));}
            if o.in_limbo{continue}
            if o.pointer_house==me.self_{ours.push(o)}
            if let Some(g)=groups.get_mut(&o.pointer_house){
                g.push(o);theirs.push(o);
                if o.object_type!=6&&armed(t){foes.push((coord(o),t.cost))}
            }
        }
        let name=|o:&Object|w.types[&o.pointer_technotypeclass].name.as_str();
        let cy=ours.iter().find(|o|o.object_type==6&&name(o).contains("Construction Yard")).map(|o|coord(o));
        self.origin=cy.or_else(||anchor(&ours));self.goal=anchor(&theirs);
        let source=cy.or_else(||ours.iter().find(|o|o.object_type!=6&&name(o).contains("Construction Vehicle")).map(|o|coord(o))).unwrap_or_default();
        self.opponents.clear();
        for h in &enemies{self.opponents.push(Enemy::read(v,h,&groups[&h.self_],source));}
        self.strongest=self.opponents.iter().rev().max_by_key(|e|(e.value,e.buildings)).map(|e|e.owner);
        self.history.observe(v.snap.s,v.h.array_index);
        self.active=!self.history.orders.is_empty()&&enemies.iter().any(|h|h.is_human_player);
        self.enemy_value=foes.iter().map(|x|x.1 as i64).sum();
        self.centre=mean(foes.iter().map(|e|e.0));
        self.assets.clear();
        self.base_threat=self.origin.map_or(0.,|p|threat(p,&foes));
        self.hostiles=self.origin.map_or(0,|p|foes.iter().filter(|(x,_)|cells(p,*x)<=30.).count());
        self.level=self.origin.map_or(0.,|p|nearby.iter().filter(|&&x|cells(p,x)<=30.).count()as f64/3.);
        if let Some(p)=self.origin{if self.base_threat>0.{self.assets.push(("基地",p,self.base_threat))}}
        if !foes.is_empty(){
            for structure in [true,false]{
                for o in ours.iter().filter(|o|(o.object_type==6)==structure){
                    let n=name(o);
                    let label=if structure{
                        if n.contains("Refinery"){"矿厂"}else if n.contains("War Factory"){"重工"}else{continue}
                    }else if n.contains("Miner")||n.contains("Harvester"){"矿车"}else{continue};
                    let point=coord(o);
                    let score=threat(point,&foes);
                    if score>0.{self.assets.push((label,point,score))}
                }
            }
            self.assets.sort_by(|a,b|b.2.total_cmp(&a.2));
        }
        let water=w.ground.water;
        // Arena can deduce both starts on a two-slot map before contact.
        // This fallback affects geometric distance only, never recognition,
        // enemy assets, orders, or the observed anchor.
        let inferred=||{
            if enemies.len()!=1 || !v.snap.allies.ready{return None}
            let &(x,y)=v.snap.allies.starts.get(&enemies[0].self_)?;
            Some(((x*256+128)as f64,(y*256+128)as f64))
        };
        let both=self.origin.zip(self.goal.or_else(inferred));
        let (d,divide)=both.filter(|_|water.size>0).map(|(a,b)|{
            w.ground.geo.capped(&w.nav,grid(a),grid(b),60000)
        }).unwrap_or((f64::INFINITY,false));
        self.big=water.size>=20000;
        if !self.known{
            self.verdict=classify(water,d,divide,true);
            self.known=water.size>0&&both.is_some();
        }
        self.distance=if d.is_finite(){d}else{both.map_or(f64::INFINITY,|(a,b)|cells(a,b))};
        self.rush=if water.size==0||both.is_none(){-1.}else if divide||!d.is_finite(){0.}else{((110.-d)/70.).clamp(0.,1.)};
        let rush=self.rush.max(0.);let pressure=(self.base_threat/500.).clamp(0.,1.);
        self.values=[rush,(1.-rush)*(1.-pressure),divide as u8 as f64,rush.max(pressure)];
    }

fn describe(&self,v:&View)->Value{
        let assets=self.assets.iter().map(|&(k,q,t)|json!({"name":k,"pos":q,"threat":t})).collect::<Vec<_>>();
        let [rush,safety,naval,urgency]=self.values;
        let threat=json!({"enemy_army_value":self.enemy_value,"enemy_army_centroid":self.centre,
                 "threat_to_base":self.base_threat,"n_hostiles_near_base":self.hostiles,
                 "most_threatened":assets.first(),"asset_threats":assets,"is_under_pressure":self.base_threat>=500.});
        let sit=json!({"rush_pressure":rush,"eco_safety":safety,"naval_need":naval,"army_urgency":urgency});
        let opponents=self.opponents.iter().map(|e|e.describe(v.snap.s.houses.iter().find(|h|h.self_==e.owner).unwrap())).collect::<Vec<_>>();
        json!({"f":self.frame,"seat":v.h.array_index,"geo":self.verdict.describe(),"cached":self.known,
            "anchors":[self.origin,self.goal],"range":[self.distance,self.rush,self.big],
            "threat":threat,"situation":sit,"level":self.level,"strongest":self.strongest,
            "total":self.opponents.iter().map(|e|e.value).sum::<i64>(),"active":self.active,
            "opponents":opponents,"orders":self.history.summary(),"counts":v.facts.enemy})
    }
}
impl Brain{
    pub(crate) fn observation(&self,s:&Snap)->Option<Value>{
        if self.reading.frame!=Some(s.s.current_frame){return None}
        let h=s.s.houses.iter().find(|h|h.self_==self.ptr)?;
        Some(self.reading.describe(&View::build(s,h)))
    }
    pub(crate) fn situation_log(&self,s:&Snap)->Option<String>{
        let f=s.s.current_frame;
        let r=&self.reading;
        if r.frame!=Some(f)||r.updates%10!=1{return None}
        let [rush,safe,sea,urgency]=r.values;
        let me=s.s.houses.iter().find(|h|h.self_==self.ptr)?;
        let summary=r.perception_summary(s,me);
        Some(format!("h{} f{f} 地图={} 敌军值={} 威胁={:.0} rush={rush:.2} 安全={safe:.2} 海军={sea:.2} 造兵={urgency:.2} 最强敌={:?} 指令流={}\n感知快照: {summary}",
            self.id,r.verdict.kind,r.enemy_value,r.base_threat,r.strongest,r.active))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use prost::Message;
    fn difference(a:&Value,b:&Value)->Option<String>{
        if a==b{return None}
        if let (Some(x),Some(y))=(a.as_f64(),b.as_f64()){if (x-y).abs()<=1e-9{return None}}
        if let (Some(a),Some(b))=(a.as_object(),b.as_object()){
            if a.len()==b.len(){
                for (k,v)in a{
                    let Some(w)=b.get(k)else{return Some(format!("missing {k}"))};
                    if let Some(d)=difference(v,w){return Some(format!("{k}.{d}"))}
                }
                return None
            }
        }
        if let (Some(a),Some(b))=(a.as_array(),b.as_array()){
            if a.len()==b.len(){
                for (i,(q,t))in a.iter().zip(b).enumerate(){if let Some(d)=difference(q,t){return Some(format!("[{i}].{d}"))}}
                return None
            }
        }
        Some(format!("got {a} expected {b}").chars().take(260).collect())
    }
    #[test]
    fn both_perspectives_and_events(){
        let Some((mut w,dir))=directions::tests::replay_setup()else{return};
        let map=MapData::decode(&*std::fs::read(dir.parent().unwrap().join("rooms/heck-terrain/terrain.pb")).unwrap()).unwrap();
        w.init_terrain(&map);
        let mut last=None;let mut reading=Reading::default();
        let empty=crate::special::Intel::default();
        let mut checks=[0;4];let mut errors=BTreeMap::new();
        for row in directions::tests::march_data(&dir,"situation"){
            let s=GameState::decode(&*std::fs::read(dir.join(row[1].as_str().unwrap())).unwrap()).unwrap();
            if last!=row[0].as_u64(){reading=Reading::default();last=row[0].as_u64();}
            let snap=Snap::new(&empty,&w,&s,&[],[0;4],0,vec![]);
            let h=s.houses.iter().find(|h|h.array_index==row[2]["seat"]).unwrap();
            let v=View::build(&snap,h);
            reading.assess(&v);
            let result=reading.describe(&v);
            checks[0]+=1;checks[1]+=reading.active as usize;checks[2]+=(reading.base_threat>=500.)as usize;
            checks[3]+=reading.opponents.iter().map(|a|a.production.len()).sum::<usize>();
            for (k,val) in row[2].as_object().unwrap(){
                if let Some(diff)=difference(&result[k],val){
                    let n=errors.entry(k.clone()).or_insert(0);
                    if *n<2{println!("s{} f{} {k} {diff}",h.array_index,v.f);}
                    *n+=1;
                }
            }
        }
        println!("views, active, pressure, production {checks:?} {errors:?}");
        assert!(checks[0]>=219&&checks[1]>=11&&checks[2]>=11);
        assert!(errors.is_empty());
    }
    #[test]
    fn raw_harvester_and_negative_mission(){
        let mut u=Object{object_type:1,pointer_technotypeclass:7,..Default::default()};
        let types=HashSet::from([7]);
        assert!(army_member(&u,&types));
        u.is_harvester=true;
        assert!(!army_member(&u,&types));
        let mut history=Intent::default();
        let mut state=GameState{current_frame:10,..Default::default()};
        for (i,data) in [
            event::Data::MegaMission(event::MegaMission{mission:-1,..Default::default()}),
            event::Data::Production(Default::default()),
            event::Data::Place(Default::default())
        ].into_iter().enumerate(){
            state.do_list.push(Event{house_index:2,timing:i as u32,data:Some(data),..Default::default()});
        }
        history.observe(&state,1);
        state.current_frame+=150;
        history.observe(&state,1);
        let o=&history.summary()["2"];
        assert_eq!(o[0].as_array().unwrap().len(),3);
        assert_eq!(o[1].as_array().unwrap().len(),2);
        assert_eq!(o[1][0]["kind"],"produce");
        assert_eq!(o[1][1]["kind"],"place");
        assert_eq!(o[2],0.);
        state.current_frame+=1;
        history.observe(&state,1);
        assert!(history.orders.is_empty());
    }
    #[test]
    fn map_arbitration(){
        let w=Water{size:8000,fraction:0.12,interior:0.3};
        assert_eq!(classify(w,60.,false,true).kind,"刺刀");
        assert_eq!(classify(w,60.,true,true).kind,"海战");
        assert_eq!(classify(w,61.,false,false).kind,"常规");
        assert_eq!(classify(Water{size:7999,..w},f64::INFINITY,true,true).kind,"刺刀");
        assert_eq!(classify(Water{interior:0.2999,..w},61.,false,true).kind,"常规");
        assert_eq!(classify(Water{fraction:0.1199,..w},61.,false,true).kind,"常规");
        assert_eq!(classify(Water::default(),f64::INFINITY,false,true).kind,"未知");
    }
}
