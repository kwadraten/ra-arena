use super::*;
use std::collections::VecDeque;

#[derive(Default,Debug)]
pub(super) struct Field {
    pub cells:Vec<Pos>,
    pub centroid:(f64,f64),
    pub total:i64,
    pub rich:i64,
    pub served:HashSet<u32>,
    pub assigned:Vec<u32>,
    pub refinery:HashMap<u32,(i32,Option<bool>)>,
    pub(super) nearest:Vec<u32>,
}
impl Field {
    // A common field can tie between multiple houses. The reference
    // scans this seat's own refineries first, then enemies, then allies.
    pub fn owner_for(&self,me:&House,s:&GameState)->Option<u32>{
        if self.nearest.len()<2{return self.nearest.first().copied()}
        if self.nearest.contains(&me.self_){return Some(me.self_)}
        self.nearest.iter().copied().find(|&ptr|s.houses.iter().any(|h|
            h.self_==ptr && situation::diplomatic_enemy(me,h)
        )).or_else(||self.nearest.first().copied())
    }
    pub fn rich(&self)->bool{self.total>0 && 4*i128::from(self.rich)>=i128::from(self.total)}
    pub fn unowned(&self)->bool{self.served.is_empty()}
    pub fn mine(&self,house:u32)->bool{self.served.contains(&house)}
    pub fn distance(&self,p:Pos,size:Size)->i32{
        self.cells.iter().map(|&(x,y)|(p.0-x).max(x-p.0-size.w+1).max(p.1-y).max(y-p.1-size.h+1).max(0)).min().unwrap_or(i32::MAX)
    }
    pub fn refinery_distance(&self,owner:u32)->f64{
        self.refinery.get(&owner).map_or(f64::INFINITY,|d|d.0 as f64)
    }
    pub fn access(&self,pos:Pos,size:Size,walk:&HashSet<Pos>,blocked:&HashSet<Pos>,extra:&HashSet<Pos>)->Option<bool>{
        self.access_budget(pos,size,walk,blocked,extra,2048)
    }
    fn access_budget(&self,pos:Pos,size:Size,walk:&HashSet<Pos>,blocked:&HashSet<Pos>,extra:&HashSet<Pos>,budget:i64)->Option<bool>{
        let (l,t)=pos;
        let (r,b)=(l+size.w-1,t+size.h-1);
        let mut seen=HashSet::new();
        let open=|p:Pos| walk.contains(&p)&&!blocked.contains(&p)&&!extra.contains(&p)
            && !(l<=p.0 && p.0<=r && t<=p.1 && p.1<=b);
        let mut queue=VecDeque::new();
        for x in l-1..=r+1 {for y in t-1..=b+1 {
            if open((x,y)){seen.insert((x,y));queue.push_back((x,y));}
        }}
        let goals:HashSet<_>=self.cells.iter().copied().collect();
        while !queue.is_empty() && (seen.len() as i64)<=budget {
            let (x,y)=queue.pop_front().unwrap();
            if goals.contains(&(x,y)){return Some(true)}
            for pt in [(x-1,y),(x+1,y),(x,y-1),(x,y+1)]{
                if open(pt)&&seen.insert(pt){queue.push_back(pt)}
            }
        }
        if queue.is_empty(){Some(false)}else{None}
    }
}
pub(super) fn cluster(ore:&BTreeMap<Pos,i32>,order:&[Pos])->Vec<Field>{
    let mut left:HashSet<_>=ore.keys().copied().collect();
    let mut result=vec![];
    for &start in order{
        if !left.remove(&start){continue}
        let mut f=Field::default();
        let mut stack=vec![start];
        let (mut sx,mut sy)=(0i64,0i64);
        while let Some((x,y))=stack.pop(){
            let v=ore[&(x,y)];
            f.total+=i64::from(v);
            if v>300 {f.rich+=i64::from(v)}
            sx+=x as i64;sy+=y as i64;
            f.cells.push((x,y));
            for dx in -3..=3 {for dy in -3..=3 {
                let (Some(a),Some(b))=(x.checked_add(dx),y.checked_add(dy))else{continue};
                let p=(a,b);
                if left.remove(&p){stack.push(p);}
            }}
        }
        let n=f.cells.len() as f64;
        f.centroid=(sx as f64*256./n,sy as f64*256./n);
        result.push(f);
    }
    result
}

// Economic consumers and the placement frontier use different ordering rules.
// This is a seat's annotation of an ore field, not a target for construction.
pub(super) struct EconomicField<'a>{
    pub field:&'a Field,
    pub rich:bool,
    pub building:f64,
    pub refinery:f64,
    pub distance:f64,
    pub reachable:bool,
    pub planner:bool,
    pub chain:Option<bool>,
}
pub(super) fn served_at(distance:f64,cells:Option<f64>)->bool {
    distance<=cells.unwrap_or(8.)
}
impl EconomicField<'_>{
    fn accessible(&self,require_old:bool)->bool {
        if self.planner {self.chain!=Some(false)} else {!require_old||self.reachable}
    }
    fn distance_from(&self,anchor:(f64,f64))->f64 {
        if self.distance!=f64::INFINITY {self.distance}
        else {situation::cells(self.field.centroid,anchor)}
    }
}
pub(super) fn best_expansion(fields:&[EconomicField],anchor:(f64,f64),require_old:bool)->Option<(usize,f64)>{
    let opening=fields.iter().all(|f|f.refinery==f64::INFINITY);
    let mut best=None;
    for (i,f) in fields.iter().enumerate(){
        let served=served_at(f.building,None);
        if !(f.field.unowned()||served)||!f.accessible(require_old)||f.field.total<=1000{continue}
        let priority=if opening {f.rich} else {!served};
        let distance=f.distance_from(anchor);
        // Keep field order on equal priority and equal distance.
        if best.is_none_or(|(_,preferred,d)|priority>preferred||priority==preferred&&distance<d){
            best=Some((i,priority,distance));
        }
    }
    best.map(|(i,_,d)|(i,1./(1.+d)))
}
pub(super) fn nearest_field(fields:&[Field],point:(f64,f64))->Option<usize>{
    fields.iter().enumerate().min_by_key(|(_,f)|situation::cells(f.centroid,point).to_bits()).map(|(i,_)|i)
}
pub(super) fn matching_fields<'a>(fields:&'a [EconomicField<'a>],rich:Option<bool>,unowned:Option<bool>)->impl Iterator<Item=usize>+'a{
    fields.iter().enumerate().filter(move |(_,f)|rich.is_none_or(|r|f.rich==r)
        &&unowned.is_none_or(|u|f.field.unowned()==u)).map(|(i,_)|i)
}
pub(super) fn total_value(fields:&[Field])->i64{fields.iter().map(|f|f.total).sum()}
pub(super) fn fields_ready(fields:&[Field])->bool{!fields.is_empty()}
pub(super) fn field_of_refinery(fields:&[Field],ptr:u32)->Option<usize>{
    fields.iter().position(|f|f.assigned.contains(&ptr))
}
impl Field {
    pub fn rich_fraction(&self)->f64{if self.total==0{0.}else{self.rich as f64/self.total as f64}}
    pub fn lifetime(&self,miners:i32,rate:Option<f64>,regen:Option<f64>)->f64{
        if miners<=0{return f64::INFINITY}
        let net=miners as f64*rate.unwrap_or(1.5)-regen.unwrap_or(0.);
        if net<=0.{f64::INFINITY}else{self.total as f64/net}
    }
    pub fn closest_refinery(&self)->f64{
        self.refinery.values().map(|r|r.0 as f64*256.).fold(f64::INFINITY,f64::min)
    }
}

// Only the current live cells and absolute footprint determine geometric cost.
// During ownership changes the distance survives, while the owner set is rebuilt.
type Bounds=(i32,i32,i32,i32);
fn bounds(pts:&[Pos])->Bounds{
    let (x,y)=pts[0];
    pts.iter().fold((x,y,x,y),|(a,b,c,d),&(u,v)|(a.min(u),b.min(v),c.max(u),d.max(v)))
}
fn bound_distance(a:Bounds,b:Bounds)->i64{
    let dx=(a.0 as i64-b.2 as i64).max(b.0 as i64-a.2 as i64).max(0);
    let dy=(a.1 as i64-b.3 as i64).max(b.1 as i64-a.3 as i64).max(0);
    dx*dx+dy*dy
}
fn footprint_distances<'a>(ore:&'a [Pos],shapes:impl IntoIterator<Item=&'a [Pos]>+'a)->impl Iterator<Item=f64>+'a{
    shapes.into_iter().map(move |shape|{
        if shape.is_empty()||ore.is_empty(){return f64::INFINITY}
        let mut best=i64::MAX;
        for &(x,y) in shape {
            for &(u,v) in ore{
                let dx=x as i64-u as i64;let dy=y as i64-v as i64;
                best=best.min(dx*dx+dy*dy);
            }
            if best==0{break}
        }
        (best as f64).sqrt()
    })
}
#[derive(Default,Debug)]
pub(super) struct Coverage {
    ore:Vec<Pos>, pairs:HashMap<Vec<Pos>,f64>, nearest:HashMap<Option<u32>,f64>,
}
impl Coverage {
    pub fn closest(&self)->f64{self.nearest.values().copied().fold(f64::INFINITY,f64::min)}
    pub fn annotate(&mut self,ore:&[Pos],buildings:&[(Option<u32>,bool,Vec<Pos>)],owners:&mut HashSet<u32>){
        self.nearest.clear();
        owners.clear();
        if ore!=self.ore{self.pairs.clear();self.ore.clear();self.ore.extend_from_slice(ore);}
        if ore.is_empty()||buildings.is_empty(){self.pairs.clear();return}
        let field=bounds(ore);
        let mut ordered:Vec<_>=buildings.iter().filter_map(|(owner,own,body)|{
            if body.is_empty(){return None}
            let lower=bound_distance(bounds(body),field);
            (*own||lower<=64).then_some((lower,*owner,*own,body))
        }).collect();
        ordered.sort_unstable_by_key(|r|r.0);
        let mut current=HashMap::new();
        for (bound,owner,own,shape) in ordered {
            let best=self.nearest.entry(owner).or_insert(f64::INFINITY);
            if !own&&owner.is_some_and(|h|owners.contains(&h)){continue}
            if own&&(bound as f64)>=*best * *best{continue}
            let value=if let Some(&value)=current.get(shape){value}else{
                let (key,value)=self.pairs.remove_entry(shape).unwrap_or_else(||
                    (shape.clone(),footprint_distances(ore,[shape.as_slice()]).next().unwrap()));
                current.insert(key,value);
                value
            };
            if own&&value<*best{*best=value;}
            if served_at(value,None){if let Some(h)=owner{owners.insert(h);}}
        }
        self.pairs=current;
    }
}


// Economic lookup for one seat. Full distances outside the coverage radius
// are only needed for this caller's own buildings, not every other house.
impl World {
    pub(super) fn building_shapes(&self,s:&GameState,seat:u32)->Vec<(Option<u32>,bool,Vec<Pos>)>{
        s.objects.iter().filter(|b|b.object_type==6&&b.health>0&&!b.in_limbo&&
            self.types.contains_key(&b.pointer_technotypeclass)&&s.houses.iter().any(|h|{
                h.self_==b.pointer_house&&if h.name.is_empty()&&h.faction.is_empty(){
                    matches!(h.type_array_index,0..=9)
                }else{!situation::environment(h)}
            })).map(|b|{
            let body=self.shapes.get(&b.pointer_technotypeclass).map_or(&[(0,0)][..],|m|&m.body[..]);
            let (x,y)=point(b);
            (Some(b.pointer_house),b.pointer_house==seat,body.iter().map(|&(i,j)|(x+i,y+j)).collect())
        }).collect()
    }
}
impl World {
    pub fn refresh_fields(&mut self,s:&GameState){
        // Economic coverage and placement both use WorldModel's building
        // membership. Combat visibility is a separate filter.
        let buildings:Vec<_>=s.objects.iter().filter(|o|o.object_type==6 && o.health>0 && !o.in_limbo
            && self.types.contains_key(&o.pointer_technotypeclass)).collect();
        let key:Vec<_>=buildings.iter().map(|o|(o.pointer_self,o.unique_id,o.pointer_house,o.pointer_technotypeclass,point(o))).collect();
        if !self.fields_dirty && self.buildings==key{return}
        self.buildings=key;
        self.fields_dirty=false;
        let mut fallback=false;
        let mut blocked=HashSet::new();
        for b in &buildings{
            // Existing refinery access uses the same placement obstacles
            // as proposed buildings. Coverage below uses actual bodies.
            let size=if let Some(z)=self.specs.get(&b.pointer_technotypeclass){*z}
                else{fallback=true;self.placement_size(b.pointer_technotypeclass)};
            let (x,y)=point(b);
            for i in 0..size.w {for j in 0..size.h{blocked.insert((x+i,y+j));}}
        }
        let players:HashSet<_>=s.houses.iter().filter(|h|{
            // Older snapshots can identify the neutral house only by its type.
            if h.name.is_empty() && h.faction.is_empty(){matches!(h.type_array_index,0..=9)}
            else{!situation::environment(h)}
        }).map(|h|h.self_).collect();
        let mut coverage=HashMap::<Pos,Vec<usize>>::new();
        for (i,f) in self.fields.iter_mut().enumerate(){
            f.served.clear();f.refinery.clear();f.nearest.clear();f.assigned.clear();
            for &(x,y) in &f.cells{
                let ids=coverage.entry((x.div_euclid(8),y.div_euclid(8))).or_default();
                if ids.last()!=Some(&i){ids.push(i);}
            }
        }
        for b in buildings{
            let h=b.pointer_house;
            if !players.contains(&h){continue}
            let ptr=b.pointer_technotypeclass;
            let meta=self.shapes.get(&ptr);
            let (x,y)=point(b);
            let shape=meta.map_or(&[(0,0)][..],|m|&m.body[..]);
            let size=self.size(ptr);
            let refinery=match meta{
                Some(m)=>m.refinery || self.name(b)=="YAREFN",
                None=>self.types.get(&ptr).is_some_and(|t|t.name.contains("Refinery")),
            };
            let mut hits=HashSet::new();
            for &(dx,dy) in shape {
                let gx=(x+dx).div_euclid(8);let gy=(y+dy).div_euclid(8);
                for a in gx-1..=gx+1 {for b in gy-1..=gy+1{
                    if let Some(ids)=coverage.get(&(a,b)){hits.extend(ids.iter().copied());}
                }}
            }
            for i in hits {
                let field=&mut self.fields[i];
                if !field.mine(h) && field.cells.iter().any(|&c|shape.iter().any(|&(dx,dy)|dist(c,(x+dx,y+dy))<=64)){
                    field.served.insert(h);
                }
            }
            if !refinery{continue}
            let mut assigned=None;
            for (index,f) in self.fields.iter_mut().enumerate(){
                let d=f.distance((x,y),size);
                let path=if d<=12 && meta.is_some(){f.access((x,y),size,&self.ground.passable,&blocked,&HashSet::new())} else {None};
                if path==Some(false){continue}
                if d<=12{
                    if assigned.is_none_or(|(_,old)|d<old){assigned=Some((index,d));}
                    let best=f.nearest.first().map_or(i32::MAX,|p|f.refinery[p].0);
                    if d<best{f.nearest.clear();}
                    if d<=best && !f.nearest.contains(&h){f.nearest.push(h);}
                }
                let current=f.refinery.entry(h).or_insert((i32::MAX,None));
                if d<current.0{current.0=d}
                if d<=8 && path==Some(true){current.1=Some(true);}

            }
            if let Some((i,_))=assigned{self.fields[i].assigned.push(b.pointer_self);}
        }
        self.placement_mask=fallback.then_some(blocked);
    }
}
impl View<'_>{
    pub(super) fn eaten(&self)->i64{
        self.w.fields.iter().filter(|f|f.mine(self.h.self_)).map(|f|f.total).sum()
    }
    pub(super) fn army_ratio(&self)->f64{
        let price=|o:&Object|if o.object_type==6||self.w.mcv(self.w.name(o))||self.w.miner(self.w.name(o))||self.w.name(o)=="SLAV"{0}else{self.w.price(o)};
        let enemy=self.enemy.iter().map(|o|price(o)).sum::<i32>();
        if enemy==0 && side(&self.h.faction)=="Nod"{return 10.}
        let owners:HashSet<_>=self.snap.s.houses.iter().filter(|x|x.self_==self.h.self_ ||
            matches!(x.type_array_index,0..=9) && (0..24).contains(&x.array_index) && self.h.allies_mask&(1<<x.array_index)!=0).map(|x|x.self_).collect();
        let mine=self.snap.s.objects.iter().filter(|o|live(o)&&owners.contains(&o.pointer_house)).map(price).sum::<i32>();
        mine as f64/ enemy.max(1) as f64
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn membership_value_and_true_dock_access(){
        let order=[(9,5),(12,8),(16,8)];
        let data=BTreeMap::from([(order[0],300),(order[1],301),(order[2],200)]);
        let fields=cluster(&data,&order);
        assert_eq!(fields.len(),2);assert_eq!(fields[0].total,601);assert_eq!(fields[0].rich,301);
        let size=Size{w:4,h:3,base:true,adj:2};
        let walk=(0..15).flat_map(|x|(0..15).map(move|y|(x,y))).collect();
        let blocked=(0..15).map(|y|(8,y)).collect();
        assert_eq!(fields[0].distance((4,4),size),2);
        assert_eq!(fields[0].access((4,4),size,&walk,&blocked,&HashSet::new()),Some(false));
        assert_eq!(fields[0].access((4,4),size,&walk,&HashSet::new(),&HashSet::new()),Some(true));
    }
}

#[cfg(test)]
#[test]
fn ore_approach_and_coverage_vs_original(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let data=std::fs::read(std::path::Path::new(&root).join("ore23-cases.json")).unwrap();
    let cases:Vec<serde_json::Value>=serde_json::from_slice(&data).unwrap();
    let mut w=expansion::tests::fixture_world();
    let mut errors=vec![];
    for c in &cases{
        let tag=c["tag"].as_str().unwrap();
        let mut s=GameState::default();
        for h in [1,2,3,9]{
            s.houses.push(House{self_:h,array_index:h as i32,type_array_index:if h==9{13}else{1},allies_mask:if h==1{10}else{1<<h},..Default::default()});
        }
        let n=c["n"].as_i64().unwrap()as i32;
        let wall=c["wall"].as_i64().map(|x|x as i32);
        w.ground.passable=(-n..=n).flat_map(|x|(-n..=n).map(move|y|(x,y)))
            .filter(|&(x,y)|Some(x)!=wall && (c["corners"]==false || x==3 && y==1 || x>=4 && y==2)).collect();
        w.specs.clear();w.shapes.clear();
        for (i,b) in c["objects"].as_array().unwrap().iter().enumerate(){
            let ptr=101+i as u32;
            let reg=b[6].as_str().unwrap();
            let name=b[7].as_str().unwrap();
            let h=b[0].as_u64().unwrap()as u32;
            let num=|i:usize|b[i].as_i64().unwrap()as i32;
            w.types.insert(ptr,Type{r#type:7,pointer_self:ptr,name:name.into(),reg_id:reg.into(),..Default::default()});
            let s0=Size{w:num(3),h:num(4),adj:1,base:false};
            if s0.w>0{
                let body=if b[5].is_null(){(0..s0.w).flat_map(|x|(0..s0.h).map(move|y|(x,y))).collect()}else{serde_json::from_value(b[5].clone()).unwrap()};
                w.specs.insert(ptr,s0);
                w.shapes.insert(ptr,ground::Foundation{size:s0,body,placement:vec![],naval:false,
                    refinery:matches!(reg,"REF"|"NAREFN"|"GAREFN"),exit:(0,0,0)});
            }
            s.objects.push(Object{pointer_self:ptr,unique_id:ptr,pointer_house:h,pointer_technotypeclass:ptr,health:100,object_type:6,
                on_map:true,coordinates:Some(ground::xy((num(1)*256,num(2)*256))),..Default::default()});
        }
        w.fields=vec![Field{cells:serde_json::from_value(c["ore"].clone()).unwrap(),..Default::default()}];
        w.fields_dirty=true;
        w.refresh_fields(&s);
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let blocked=w.placement_mask.as_ref().unwrap_or(&snap.occupied);
        let f=&w.fields[0];
        let extra=serde_json::from_value(c["extra"].clone()).unwrap();
        let access=f.access((0,0),Size{w:3,h:2,adj:1,base:true},&w.ground.passable,blocked,&extra);
        let mut coverage=f.served.iter().copied().collect::<Vec<_>>();
        coverage.sort_unstable();
        let own=f.refinery.get(&1);
        let status=serde_json::json!({
            "mine":own.map(|x|x.0),"owner":f.owner_for(&s.houses[0],&s),"coverage":coverage,"access":access,
            "unknown":own.is_some_and(|&(d,x)|d<=8 && x.is_none())
        });
        for key in ["mine","owner","coverage","access","unknown"]{
            if status[key]!=c[key]{errors.push(format!("{tag}: {key} ours {} expected {}",status[key],c[key]));}
        }
    }
    assert_eq!(cases.len(),61);
    assert!(errors.is_empty(),"{}",errors.join("\n"));
}

// Recorded owner transitions and refinery perimeters from the reference tests.
#[cfg(test)]
#[test]
fn fields26_groups(){
 use prost::Message;
 use serde_json::json;
 use std::{fs,path::{Path,PathBuf}};
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("双对话续工_20261227/A/fields");
 let room=dir.join("room");
 let get=|k:&str|fs::read(room.join(k)).unwrap();
 let init=GameState::decode(&*get("initial.pb")).unwrap();
 let naval=NavalMapQuery::decode(&*get("map.pb")).unwrap();
 let intel=crate::special::Intel::default();
 let mut results=vec![];
 for isolated in [false,true]{
  let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&naval).unwrap();
  w.refresh_specs(&room,16988,&init);
  let raw=fs::read(dir.join("states.bin")).unwrap();let mut bytes=&raw[..];
  for f in 7550..=7680u32{
   let len=u32::from_le_bytes(bytes[..4].try_into().unwrap())as usize;
   let mut s=GameState::decode(&bytes[4..4+len]).unwrap();bytes=&bytes[4+len..];
   assert_eq!(s.current_frame,f);
   if isolated{
    s.objects.retain(|o|(o.pointer_self,o.unique_id)==(461483000,1039456));
    assert_eq!(s.objects.len(),1);
    if f==7550{ w.update_minerals(MapData::decode(&*fs::read(dir.join("one.pb")).unwrap()).unwrap()); }
   }else if f==7550||f==7629{
    w.update_minerals(MapData::decode(&*get(if f==7550{"ore-7435.pb"}else{"ore-7629.pb"})).unwrap());
   }
   w.refresh_fields(&s);
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   for seat in [1,2]{
    let h=s.houses.iter().find(|h|h.array_index==seat).unwrap();
    let v=View::build(&snap,h);
    let mut buildings=vec![];
    for (group,own) in [(&v.own,true),(&v.enemy,false)]{
     for o in group.iter().filter(|o|o.object_type==6){
      buildings.push((o.pointer_self,o.unique_id,o.pointer_house,own));
     }
    }
    buildings.sort_unstable();
    let mut allied=vec![];
    for ally in &s.houses{
     if ally.self_==h.self_||situation::diplomatic_enemy(h,ally)||
        matches!(ally.name.as_str(), "Neutral"|"Special")||matches!(ally.faction.as_str(),"Neutral"|"Special"){continue}
     for o in s.objects.iter().filter(|o|o.pointer_house==ally.self_&&o.object_type==6&&live(o)&&w.types.contains_key(&o.pointer_technotypeclass)){
      allied.push([o.pointer_self,o.unique_id,o.pointer_house]);
     }
    }
    allied.sort_unstable();
    let fields=w.fields.iter().map(|u|{
      let mut owners=u.served.iter().copied().collect::<Vec<_>>();owners.sort_unstable();
      json!([u.total,u.rich,u.cells.len(),[u.centroid.0.to_bits(),u.centroid.1.to_bits()],owners,u.mine(h.self_),u.rich()&&u.unowned()])
    }).collect::<Vec<_>>();
    results.push(json!({"iso":isolated,"f":f,"seat":seat,"h":h.self_,"allied":allied,"buildings":buildings,"fields":fields,"eaten":v.eaten()}));
   }
  }
  assert!(bytes.is_empty());
 }
 let expected:Vec<serde_json::Value>=serde_json::from_slice(&fs::read(dir.join("reference.json")).unwrap()).unwrap();
 assert_eq!(results.len(),524);
 let mut count=[0usize;2];
 for (i,(a,b)) in results.iter().zip(&expected).enumerate(){
   if a["iso"]==false{for (k,n)in ["buildings","allied"].iter().enumerate(){count[k]+=a[*n].as_array().unwrap().len();}}
   for k in ["f","seat","h","iso","buildings","allied","fields","eaten"]{assert_eq!(a[k],b[k],"{i} {k}");}
 }
 assert_eq!(count,[14238,524]);
 eprintln!("fields26 {} observations by side {:?}",results.len(),count);
 if let Some(path)=std::env::var_os("NX_FIELDS26_RESULTS"){serde_json::to_writer(fs::File::create_new(path).unwrap(),&results).unwrap();}
}

#[cfg(test)]
#[test]
fn fields26_access(){
 use std::{fs,path::PathBuf};
 use serde_json::{Value,json,from_value};
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("双对话续工_20261227/A/fields");
 let mut source=vec![];
 let mut limited=0usize;
 let mut batches=vec![];
 for file in ["original_inputs.json","further.json"]{
  let data:Value=serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap();
  let maps=data["maps"].as_array().unwrap().iter().map(|z|{
   (from_value::<HashSet<Pos>>(z["walk"].clone()).unwrap(),from_value::<HashSet<Pos>>(z["blocked"].clone()).unwrap())
  }).collect::<Vec<_>>();
  let mut rows=vec![];
  for x in data["calls"].as_array().unwrap(){
   let k=x["id"].as_u64().unwrap() as usize;
   let (walk,blocked)=&maps[k];
   let extra=from_value(x["extra"].clone()).unwrap();
   let at=from_value(x["pos"].clone()).unwrap();
   let (w,h)=from_value(x["size"].clone()).unwrap();
   let size=Size{w,h,adj:1,base:true};
   let f=Field{cells:from_value(x["cells"].clone()).unwrap(),..Default::default()};
   let value=f.access(at,size,walk,blocked,&extra);
   if file=="original_inputs.json"{
    let n=x["budget"].as_i64().unwrap();
    let bounded=f.access_budget(at,size,walk,blocked,&extra,n);
    assert_eq!(json!(bounded),x["actual"],"original {} test {} budget {}",source.len(),x["test"],n);
    assert_eq!(json!(bounded.is_none()),x["limited"]);
    limited+=bounded.is_none()as usize;
    source.push(json!([bounded,bounded.is_none()]));
   }
   if file=="further.json"{
    assert_eq!(json!(value),x["actual"]);
    assert_eq!(json!(value.is_none()),x["limited"]);
   }
   rows.push(json!([value,value.is_none()]));
  }
  batches.push(rows);
 }
 let expected:Value=serde_json::from_slice(&fs::read(dir.join("snapshot-out.json")).unwrap()).unwrap();
 assert_eq!((source.len(),limited,batches[0].len(),batches[1].len()),(2110,1427,2110,2655));
 assert_eq!(&batches[0][..],&batches[1][..2110]);
 for (i,items)in batches.iter().enumerate(){
  assert_eq!(expected[i].as_array().unwrap().len(),items.len());
  for(j,answer)in items.iter().enumerate(){assert_eq!(*answer,expected[i][j],"{i} {j}");}
 }
 eprintln!("fields26 original {} limited {} fixed 2655",source.len(),limited);
 if let Some(path)=std::env::var_os("NX_ACCESS26_RESULTS"){serde_json::to_writer(fs::File::create_new(path).unwrap(),&json!({"original":source,"fixed":batches})).unwrap();}
}

#[cfg(test)]
#[test]
fn fields26_ownership(){
    use serde_json::{json,Value,from_value};
    use std::{fs,path::PathBuf};
    let Some((mut w,_))=directions::tests::replay_setup()else{return};
    let dir=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("双对话续工_20261227/A/fields");
    let rows:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("owner-edge.json")).unwrap()).unwrap();
    let mut evidence=vec![];let mut diff=vec![];
    let size=Size{w:2,h:2,adj:1,base:false};
    let body=vec![(0,0),(0,1),(1,0),(1,1)];
    let ty=0x70000001;
    w.types.insert(ty,Type{r#type:7,pointer_self:ty,name:"Power".into(),reg_id:"NAPOWR".into(),..Default::default()});
    w.specs.insert(ty,size);
    for x in -3..30{for y in -4..8{w.ground.passable.insert((x,y));}}
    for (index,r)in rows.iter().enumerate(){
        let mut s=GameState{current_frame:100+index as u32,..Default::default()};
        for (n,mask)in r["masks"].as_array().unwrap().iter().enumerate(){
            let neutral=n==3;
            s.houses.push(House{self_:n as u32+1,array_index:n as i32,type_array_index:if neutral{11}else{1},
                name:if neutral{"Neutral".into()}else{format!("Team{n}")},faction:if neutral{"Neutral"}else{"Arabs"}.into(),
                allies_mask:mask.as_u64().unwrap()as u32,..Default::default()});
        }
        if !r["house"].is_null(){
            let (idx,name,faction)=from_value::<(i32,String,String)>(r["house"].clone()).unwrap();
            s.houses[1].type_array_index=idx;s.houses[1].name=name;s.houses[1].faction=faction;
        }
        let refinery=r["ref"].as_bool().unwrap();
        w.shapes.insert(ty,ground::Foundation{size,body:body.clone(),placement:vec![],naval:false,refinery,exit:(0,0,0)});
        for (j,b)in r["objects"].as_array().unwrap().iter().enumerate(){
            let (owner,x,on_map,in_limbo,health):(u32,i32,bool,bool,i32)=from_value(b.clone()).unwrap();
            let id=5001+j as u32;
            s.objects.push(Object{pointer_self:id,unique_id:id,pointer_house:owner,pointer_technotypeclass:ty,health,object_type:6,
                on_map,in_limbo,coordinates:Some(ground::xy((x*256,0))),..Default::default()});
        }
        let cells=from_value::<Vec<i32>>(r["ore"].clone()).unwrap().into_iter().map(|x|(x,0)).collect();
        if index==1{assert_eq!(w.fields[0].cells,cells);}
        else{w.fields=vec![Field{cells,..Default::default()}];w.fields_dirty=true;}
        w.refresh_fields(&s);
        let field=&w.fields[0];
        let mut owners=field.served.iter().copied().collect::<Vec<_>>();owners.sort_unstable();
        let actual=json!({"owners":owners,"access":field.mine(1),"unowned":field.unowned(),"ref_owner":field.owner_for(&s.houses[0],&s)});
        for k in ["owners","access","unowned","ref_owner"]{
            if actual[k]!=r[k]{diff.push(json!([index,r["kind"],k,r[k],actual[k]]));}
        }
        evidence.push(actual);
    }
    if let Some(path)=std::env::var_os("NX_OWN26_RESULTS"){serde_json::to_writer(fs::File::create_new(path).unwrap(),&json!({"actual":evidence,"diff":diff})).unwrap();}
    assert_eq!(rows.len(),72);
    assert!(diff.is_empty(),"{diff:?}");
}



#[cfg(test)]
#[test]
fn late_terrain_updates_refinery_access_without_a_building_change(){
    let mut w=expansion::tests::fixture_world();
    let mut s=GameState::default();
    s.houses.push(House{self_:1,array_index:1,type_array_index:6,faction:"Arabs".into(),..Default::default()});
    let size=Size{w:3,h:2,adj:1,base:true};
    let body=(0..3).flat_map(|x|(0..2).map(move|y|(x,y))).collect();
    let tp=71;
    w.types.insert(tp,Type{r#type:7,pointer_self:tp,name:"Soviet Ore Refinery".into(),reg_id:"NAREFN".into(),..Default::default()});
    w.specs.insert(tp,size);
    w.shapes.insert(tp,ground::Foundation{size,body,placement:vec![],naval:false,refinery:true,exit:(0,0,0)});
    s.objects.push(Object{pointer_self:5,unique_id:9,pointer_house:1,pointer_technotypeclass:tp,health:100,
        object_type:6,on_map:true,coordinates:Some(ground::xy((8*256+128,6*256+128))),..Default::default()});
    w.fields=vec![Field{cells:vec![(14,6)],total:500,..Default::default()}];
    w.ground.passable.clear();
    w.refresh_fields(&s);
    assert!(!w.fields[0].refinery_distance(1).is_finite());
    w.init_terrain(&MapData::default());
    assert!(!w.fields_dirty);
    let mut terrain=MapData{width:32,height:16,..Default::default()};
    terrain.cells.resize_with(512,Default::default);
    for (i,c) in terrain.cells.iter_mut().enumerate(){c.index=i as i32;c.land_type=1;}
    w.init_terrain(&terrain);
    assert!(w.fields_dirty);
    w.refresh_fields(&s);
    assert_eq!(w.fields[0].refinery_distance(1),4.);
    assert!(!w.fields_dirty);
    for c in &mut terrain.cells{if c.index%32==12{c.land_type=2;}}
    w.init_terrain(&terrain);
    w.refresh_fields(&s);
    assert!(!w.fields[0].refinery_distance(1).is_finite());
    assert!(!w.fields_dirty);
}
