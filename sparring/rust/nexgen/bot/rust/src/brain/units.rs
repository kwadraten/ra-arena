use super::*;
use anyhow::ensure;
use serde_json::json;

fn player(h:&House)->bool{
    !matches!(h.name.as_str(),"Neutral"|"Special")&&!matches!(h.faction.as_str(),"Neutral"|"Special")
}
fn raw(o:&Object)->Pos{o.coordinates.map(|p|(p.x,p.y)).unwrap_or_default()}
fn close(a:&Object,b:&Object)->bool{
    let(x,y)=raw(a);let(u,v)=raw(b);
    let dx=x as i64-u as i64;let dy=y as i64-v as i64;
    dx.abs()<=1280&&dy.abs()<=1280&&dx*dx+dy*dy<=1280*1280
}
struct Forest(Vec<usize>);
impl Forest{
    fn new(n:usize)->Self{Self((0..n).collect())}
    fn root(&mut self,mut i:usize)->usize{
        while i!=self.0[i]{self.0[i]=self.0[self.0[i]];i=self.0[i];}i
    }
    fn join(&mut self,i:usize,j:usize){
        let a=self.root(i);let b=self.root(j);self.0[a.max(b)]=a.min(b);
    }
}
#[derive(Clone)]
pub(super) struct Troop{
    pub id:u32,pub owner:u32,pub domain:i32,pub members:Vec<u32>
}
#[derive(Default,Clone)]
pub(super) struct Groups{
    pub frame:Option<u32>,pub terrain:u32,pub list:Vec<Troop>,pub index:HashMap<u32,usize>,
    pub unknown:Vec<u32>,pub unavailable:Vec<u32>,
}
fn mobiles(s:&GameState)->Vec<&Object>{
    let owners:HashSet<_>=s.houses.iter().filter(|h|player(h)).map(|h|h.self_).collect();
    let mut seen=HashSet::new();
    s.objects.iter().filter(|o|live(o)&&matches!(o.object_type,1|2|15)&&owners.contains(&o.pointer_house)&&seen.insert(o.pointer_self)).collect()
}
impl Groups{
    // Only for old recordings without native link replies. Production never fabricates a link.
    #[cfg(test)]
    pub(super) fn upper_bound(s:&GameState)->Self{
        let all=mobiles(s);
        let mut q=TroopPathQuery{version:1,snapshot_frame:s.current_frame,..Default::default()};
        for(i,&a)in all.iter().enumerate(){
            for &b in &all[i+1..]{
                if a.pointer_house==b.pointer_house&&a.movement_domain==b.movement_domain&&close(a,b){
                    q.links.push(TroopPathLink{first:a.pointer_self,second:b.pointer_self});
                }
            }
        }
        Self::build(s.current_frame,&all,&q).unwrap()
    }
    pub(super) fn ready(&self,f:u32)->bool{self.frame==Some(f)&&self.unknown.is_empty()&&self.unavailable.is_empty()}
    fn detached(f:u32,all:&[&Object])->Self{
        let unavailable=all.iter().filter(|o|matches!(o.movement_domain,1|2)).map(|o|o.pointer_self).collect();
        Self::build(f,all,&TroopPathQuery{version:1,snapshot_frame:f,unavailable,..Default::default()}).unwrap()
    }
    fn build(frame:u32,all:&[&Object],ans:&TroopPathQuery)->Result<Self>{
        ensure!(ans.version==1&&ans.snapshot_frame==frame,"troop routes do not match snapshot");
        let missing:HashSet<_>=ans.unavailable.iter().copied().collect();
        let mut unknown=Vec::new();let mut forest=Forest::new(all.len());
        let mut ground=HashMap::new();
        let mut bins:HashMap<(u32,i32,i32),Vec<usize>>=HashMap::new();
        for (i,&o) in all.iter().enumerate(){
            match o.movement_domain{
                1|2=>{ground.insert(o.pointer_self,i);}
                3=>{
                    let(x,y)=raw(o);let key=(o.pointer_house,x.div_euclid(640),y.div_euclid(640));
                    let b=bins.entry(key).or_default();
                    if let Some(&j)=b.first(){forest.join(i,j);}
                    b.push(i);
                }
                _=>unknown.push(o.pointer_self),
            }
        }
        for (&(h,x,y),bucket) in &bins{
            for dx in -2..=0{for dy in -2..=2{
                if dx==0&&dy>=0{continue}
                let Some(other)=bins.get(&(h,x+dx,y+dy))else{continue};
                if forest.root(bucket[0])!=forest.root(other[0])&&bucket.iter().any(|&i|other.iter().any(|&j|close(all[i],all[j]))){
                    forest.join(bucket[0],other[0]);
                }
            }}
        }
        // The native result is a spanning forest. Never fill in missing ground edges by distance.
        for link in &ans.links{
            if missing.contains(&link.first)||missing.contains(&link.second){continue}
            let(Some(&i),Some(&j))=(ground.get(&link.first),ground.get(&link.second))else{continue};
            let(a,b)=(all[i],all[j]);
            if a.pointer_house==b.pointer_house&&a.movement_domain==b.movement_domain&&close(a,b){forest.join(i,j)}
        }
        let mut parts:HashMap<usize,Vec<u32>>=HashMap::new();
        for (i,o) in all.iter().enumerate(){
            if matches!(o.movement_domain,1..=3){parts.entry(forest.root(i)).or_default().push(o.pointer_self);}
        }
        let mut list:Vec<_>=parts.into_iter().map(|(i,mut members)|{
            members.sort_unstable();Troop{id:members[0],owner:all[i].pointer_house,domain:all[i].movement_domain,members}
        }).collect();
        list.sort_unstable_by_key(|t|(t.owner,t.domain,t.id));
        let index=list.iter().enumerate().flat_map(|(i,t)|t.members.iter().map(move|&p|(p,i))).collect();
        let mut unavailable:Vec<_>=missing.into_iter().collect();
        unknown.sort_unstable();unavailable.sort_unstable();
        Ok(Self{frame:Some(frame),terrain:ans.terrain_frame,list,index,unknown,unavailable})
    }
}
#[derive(Default)]
struct Starts{
    at:HashMap<u32,(i32,Pos)>,direct:Vec<(u32,u32)>,terrain:u32,
}
pub(super) fn allies(a:&House,b:&House)->bool{
    (0..32).contains(&a.array_index)&&(0..32).contains(&b.array_index)
    &&a.allies_mask&(1<<b.array_index)!=0&&b.allies_mask&(1<<a.array_index)!=0
}
impl Starts{
    fn read(s:&GameState,q:&StartingLandQuery)->Result<Self>{
        ensure!(q.snapshot_frame==s.current_frame&&q.terrain_frame>=s.current_frame&&q.version==1&&q.limit_cells==30.,"mismatched starting land");
        let mut at=HashMap::new();let mut seen=HashSet::new();
        for a in &q.starts{
            ensure!(seen.insert(a.owner),"duplicate opening identity");
            if a.known&&(0..8).contains(&a.spawn_index)&&(0..512).contains(&a.x)&&(0..512).contains(&a.y)
                &&s.houses.iter().any(|h|player(h)&&h.self_==a.owner&&h.array_index==a.array_index){
                at.insert(a.owner,(a.array_index,(a.x,a.y)));
            }
        }
        let mut direct=Vec::new();
        for l in &q.links{
            let (a,b)=(l.first.min(l.second),l.first.max(l.second));
            ensure!(a!=b&&at.contains_key(&a)&&at.contains_key(&b)&&dist(at[&a].1,at[&b].1)<=900,"invalid starting link");
            direct.push((a,b));
        }
        direct.sort_unstable();direct.dedup();
        Ok(Self{at,direct,terrain:q.terrain_frame})
    }
    fn teams(&self,s:&GameState)->Alliances{
        let mut houses:Vec<_>=s.houses.iter().filter(|h|player(h)).collect();
        houses.sort_unstable_by_key(|h|h.self_);
        let valid:HashMap<_,_>=houses.iter().enumerate().filter(|(_,h)|self.at.get(&h.self_).is_some_and(|a|a.0==h.array_index))
           .map(|(i,h)|(h.self_,i)).collect();
        let mut sets=Forest::new(houses.len());let mut direct=vec![];
        for &(a,b) in &self.direct{
            if let(Some(&i),Some(&j))=(valid.get(&a),valid.get(&b)){
                if allies(houses[i],houses[j]){sets.join(i,j);direct.push((a,b));}
            }
        }
        let mut teams=BTreeMap::<usize,Vec<u32>>::new();
        for (i,h) in houses.iter().enumerate(){teams.entry(sets.root(i)).or_default().push(h.self_);}
        Alliances{starts:valid.keys().map(|&p|(p,self.at[&p].1)).collect(),ready:valid.len()==houses.len(),direct,teams:teams.into_values().collect(),terrain:self.terrain}
    }
}
#[derive(Default,Clone)]
pub(super) struct Alliances{
    pub starts:HashMap<u32,Pos>,pub ready:bool,pub teams:Vec<Vec<u32>>,pub direct:Vec<(u32,u32)>,pub terrain:u32,
}
impl Alliances{
    // Diagnostic view. The reader receives an immutable borrow. Do not infer
    // known isolation or authorize a split from an incomplete set of starts.
    fn check_members(&self,s:&GameState,indices:impl Iterator<Item=i32>)->Result<()>{
        ensure!(self.ready,"Incomplete starting geography");
        for i in indices{
            ensure!(s.houses.iter().any(|h|player(h)&&h.array_index==i),"Controlled house missing from starting geography");
        }
        Ok(())
    }
    fn report(&self,s:&GameState,available:bool)->serde_json::Value{
        let labels:HashMap<_,_>=s.houses.iter().filter(|h|player(h)).map(|h|(h.self_,format!("h{}",h.array_index))).collect();
        let mut missing=labels.keys().copied().filter(|p|!self.starts.contains_key(p)).collect::<Vec<_>>();
        missing.sort_unstable();
        let names=|ps:&[u32]|ps.iter().map(|p|labels[p].as_str()).collect::<Vec<_>>().join(",");
        let mut summary=self.teams.iter().filter(|q|q.len()>1).map(|q|format!("[{}]",names(q))).collect::<Vec<_>>().join(" ");
        if summary.is_empty(){summary="无队邻".to_owned();}
        if !missing.is_empty(){summary=format!("待查={}; 已知={summary}",names(&missing));}
        let mut by_player=BTreeMap::new();
        for q in &self.teams{for &ptr in q{by_player.insert(ptr,q.iter().copied().filter(|&p|p!=ptr).collect::<Vec<_>>());}}
        json!({"frame":s.current_frame,"terrain_frame":if available{self.terrain as i64}else{-1},
            "ready":self.ready,"link_distance_cells":30.0,"groups":self.teams,"direct_links":self.direct,
            "by_player":by_player,"starts":self.starts,"unavailable":missing,"summary":summary})
    }

    pub fn cohort(&self,s:&GameState,h:&House)->Vec<u32>{
        let mut result=vec![h.self_];
        if self.ready&&controlled(h){
            if let Some(group)=self.teams.iter().find(|team|team.contains(&h.self_)){
                for peer in &s.houses{
                    if peer.self_!=h.self_&&group.contains(&peer.self_)&&controlled(peer)&&allies(h,peer){result.push(peer.self_);}
                }
            }
        }
        result.sort_unstable_by_key(|p|s.houses.iter().find(|h|h.self_==*p).map(|h|h.array_index));
        result
    }
}
#[derive(Default)]
pub(crate) struct Geography{
    current:Option<(u64,u32)>,land:Option<Starts>,
}
pub(crate) struct ForceRead<'s>{
    all:Vec<&'s Object>,
    request:Option<TroopPathQuery>,
    paired:Option<Result<TroopPathQuery>>,
}
impl<'s> ForceRead<'s>{
    pub(crate) fn prepare(s:&'s GameState)->Self{
        let all=mobiles(s);
        let units=all.iter().filter(|o|matches!(o.movement_domain,1|2)).map(|o|(**o).clone()).collect::<Vec<_>>();
        let request=(!units.is_empty()).then_some(TroopPathQuery{snapshot_frame:s.current_frame,units,..Default::default()});
        Self{all,request,paired:None}
    }

}
impl Geography{
    fn ready_for(&self,s:&GameState)->bool{
        self.land.is_some()&&self.current.is_some_and(|(id,last)|id==s.economy_session_id&&last<=s.current_frame)
    }
    fn update(&mut self,s:&GameState,query:impl FnOnce(StartingLandQuery)->Result<StartingLandQuery>)->Result<Alliances>{
        self.update_land(s,|q|Starts::read(s,&query(q)?))
    }
    // Wire data must always pass Starts::read before this point.
    fn update_land(&mut self,s:&GameState,read:impl FnOnce(StartingLandQuery)->Result<Starts>)->Result<Alliances>{
        let f=s.current_frame;
        if self.current.is_none_or(|(id,last)|id!=s.economy_session_id||last>f){self.land=None;}
        self.current=Some((s.economy_session_id,f));
        if let Some(ref land)=self.land{return Ok(land.teams(s))}
        let land=read(StartingLandQuery{snapshot_frame:f,..Default::default()})?;
        let view=land.teams(s);if view.ready{self.land=Some(land)}
        Ok(view)
    }
}

impl Brain{
    pub(crate) fn maneuvers_due(&self,s:&GameState)->bool{
        self.due(15,0,s.current_frame)&&s.houses.iter().any(|h|h.self_==self.ptr&&controlled(h))
    }
}
impl Snap<'_>{
    // RA Arena provides no native path link RPC. Only a validated
    // public-terrain path can connect two nearby ground objects.
    pub(crate) fn arena_groups(&mut self, starts: &HashMap<u32, Pos>,
           connected: impl Fn(&Object, &Object)->bool) -> Result<()> {
        let s = self.s;
        let all = mobiles(s);
        let mut q = TroopPathQuery { version:1, snapshot_frame:s.current_frame,
            terrain_frame:s.current_frame, ..Default::default() };
        for (i, &a) in all.iter().enumerate() {
            if !matches!(a.movement_domain, 1|2) {continue}
            for &b in &all[i+1..] {
                if a.pointer_house == b.pointer_house && a.movement_domain == b.movement_domain
                    && close(a,b) && connected(a,b) {
                    q.links.push(TroopPathLink {first:a.pointer_self, second:b.pointer_self});
                }
            }
        }
        self.troops=Groups::build(s.current_frame,&all,&q)?;
        let mut land=Starts::default();
        for h in &s.houses {
            if let Some(&p)=starts.get(&h.self_) {land.at.insert(h.self_,(h.array_index,p));}
        }
        self.allies=land.teams(s);
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::{Value,from_value};
    fn players(c:&Value)->GameState{
        let mut s=GameState::default();
        for r in c["players"].as_array().unwrap(){
            let (self_,array_index,name,faction,allies_mask,defeated)=from_value::<(u32,i32,String,String,u32,bool)>(r.clone()).unwrap();
            s.houses.push(House{self_,array_index,name,faction,allies_mask,defeated,..Default::default()});
        }
        s
    }
    fn cases()->Value{
        serde_json::from_reader(flate2::read::GzDecoder::new(&include_bytes!("unit_scenarios.json.gz")[..])).unwrap()
    }
    #[test]
    fn troop_groups_with_native_certificates(){
        let data=cases();let scenarios=data["troops"].as_array().unwrap();
        assert_eq!(scenarios.len(),186);
        for c in scenarios{
            let mut s=players(c);let name=c["name"].as_str().unwrap();let f=c["f"].as_u64().unwrap() as u32;
            for r in c["units"].as_array().unwrap(){
                let (pointer_self,pointer_house,movement_domain,object_type,x,y,health,in_limbo,on_map)=from_value::<(u32,u32,i32,i32,i32,i32,i32,bool,bool)>(r.clone()).unwrap();
                s.objects.push(Object{pointer_house,pointer_self,movement_domain,object_type,coordinates:Some(ground::xy((x,y))),health,in_limbo,on_map,..Default::default()});
            }
            let all=mobiles(&s);
            let mut q=TroopPathQuery{version:1,snapshot_frame:c["stamp"].as_u64().unwrap_or(u32::MAX as u64)as u32,
                unavailable:from_value(c["unavailable"].clone()).unwrap(),..Default::default()};
            for(first,second)in from_value::<Vec<(u32,u32)>>(c["pairs"].clone()).unwrap(){q.links.push(TroopPathLink{first,second})}
            let g=Groups::build(f,&all,&q).unwrap_or_else(|_|Groups::detached(f,&all));
            assert_eq!(json!(g.list.iter().map(|t|(t.id,t.owner,t.domain,&t.members)).collect::<Vec<_>>()),c["wanted"],"{name}");
            assert_eq!(json!(g.unknown),c["unknown"],"{name}");
            assert_eq!(json!(g.unavailable),c["missing"],"{name}");
            assert_eq!(g.ready(f),c["ready"],"{name}");
            for t in &g.list{for ptr in &t.members{assert_eq!(g.list[g.index[ptr]].id,t.id)}}
            q.version=2;assert!(Groups::build(f,&all,&q).is_err());
        }
    }
    #[test]
    fn allied_graph_transitive_direct_and_missing(){
        let data=cases();let scenarios=data["teams"].as_array().unwrap();
        assert_eq!(scenarios.len(),111);
        for c in scenarios{
            let s=players(c);let mut land=Starts::default();
            for(h,i,x,y)in from_value::<Vec<(u32,i32,i32,i32)>>(c["starts"].clone()).unwrap(){land.at.insert(h,(i,(x,y)));}
            land.direct=from_value(c["links"].clone()).unwrap();land.direct.sort_unstable();
            let view=land.teams(&s);let name=c["name"].as_str().unwrap();
            assert_eq!(json!(view.teams),c["wanted"],"{name}");
            assert_eq!(json!(view.direct),c["direct"],"{name}");
            assert_eq!(view.ready,c["ready"],"{name}");
        }
    }
    #[test]
    fn starting_land_validation_and_lifecycle(){
        let mut g=Geography::default();let mut s=GameState{current_frame:30,economy_session_id:1,..Default::default()};
        for i in 1..=3{s.houses.push(House{self_:i,array_index:i as i32,allies_mask:14,faction:"Arabs".into(),..Default::default()});}
        let reply=|ask:StartingLandQuery|StartingLandQuery{snapshot_frame:ask.snapshot_frame,version:1,terrain_frame:ask.snapshot_frame+1,limit_cells:30.,
          starts:(1..=3).map(|i|PlayerStart{owner:i,array_index:i as i32,spawn_index:i as i32,x:30*i as i32,y:10,known:true}).collect(),
          links:vec![TroopPathLink{first:1,second:2},TroopPathLink{first:2,second:3}]};
        let base=reply(StartingLandQuery{snapshot_frame:30,..Default::default()});
        for i in 0..7{
            let mut q=base.clone();
            match i{0=>q.limit_cells=29.,1=>q.snapshot_frame+=1,2=>q.version+=1,3=>q.terrain_frame=28,4=>q.starts.push(q.starts[0]),5=>q.links[0].second=3,_=>q.starts[0].array_index=5}
            assert!(g.update(&s,|_|Ok(q)).is_err());assert!(g.land.is_none());
        }
        assert!(!g.update(&s,|r|{let mut q=reply(r);q.starts.pop();q.links.pop();Ok(q)}).unwrap().ready);
        let a=g.update(&s,|r|Ok(reply(r))).unwrap();
        assert_eq!(a.cohort(&s,&s.houses[0]),vec![1,2,3]);assert_eq!(a.terrain,31);
        s.houses[1].defeated=true;s.current_frame=60;
        assert_eq!(g.update(&s,|_|panic!()).unwrap().cohort(&s,&s.houses[0]),vec![1,3]);
        s.houses[2].is_human_player=true;
        assert_eq!(g.update(&s,|_|panic!()).unwrap().cohort(&s,&s.houses[0]),vec![1]);
        s.houses[2].allies_mask=0;
        assert_eq!(g.update(&s,|_|panic!()).unwrap().teams,vec![vec![1,2],vec![3]]);
        s.current_frame=6;assert_eq!(g.update(&s,|r|Ok(reply(r))).unwrap().terrain,7);
        s.current_frame=60;s.economy_session_id=2;assert_eq!(g.update(&s,|r|Ok(reply(r))).unwrap().terrain,61);
    }
}

// A native path read can outlive one of the objects in the snapshot. Drop
// only those identities for this combat turn. Keep strategic accounting intact.
impl Snap<'_>{
    pub(crate) fn combat_objects(&self)->Option<GameState>{
        let denied=&self.troops.unavailable;
        if denied.is_empty()||self.troops.frame!=Some(self.s.current_frame){return None}
        let mut state=self.s.clone();state.objects.retain(|o|denied.binary_search(&o.pointer_self).is_err());
        Some(state)
    }
    pub(crate) fn combat_snapshot<'a>(&'a self,state:&'a GameState)->Snap<'a>{
        let mut view=Snap::new(self.intel,self.w,state,self.ore,self.masks,self.min_ore,self.markers.clone());
        view.marker_frame=self.marker_frame;
        if state.current_frame==self.s.current_frame && state.economy_session_id==self.s.economy_session_id{
            view.filtered_lifts.extend(self.filtered_lifts.iter().copied()
                .filter(|(_,_,t)|!view.index.contains_key(&t.pointer_self)));
            if self.troops.frame==Some(state.current_frame){
                for p in &self.troops.unavailable{
                    if view.index.contains_key(p){continue}
                    let Some(&t)=self.index.get(p).filter(|t|t.magnetic_motion)else{continue};
                    let Some(&source)=self.index.get(&t.locomotor_source)else{continue};
                    if source.locomotor_target==*p && fire::beam_active(self,source){
                        view.filtered_lifts.push((source.unique_id,source.pointer_house,t));
                    }
                }
            }
        }
        view.allies=self.allies.clone();
        view.duel=self.duel;
        view.scout=self.scout;
        view.task_sheets=self.task_sheets.clone();
        let mut g=self.troops.clone();
        g.list.retain_mut(|t|{
            t.members.retain(|p|view.index.contains_key(p));
            if let Some(&p)=t.members.first(){t.id=p;true}else{false}
        });
        g.index=g.list.iter().enumerate().flat_map(|(i,t)|t.members.iter().map(move |&p|(p,i))).collect();
        g.unknown.retain(|p|view.index.contains_key(p));g.unavailable.clear();
        view.troops=g;view
    }
}

#[cfg(test)]
#[test]
fn disconnected_objects_are_local_to_combat(){
    use prost::Message;
    use serde_json::{from_value,json};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=std::path::PathBuf::from(root).join("rooms/heck-contact-loop");
    let types=GameState::decode(&*std::fs::read(dir.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(dir.join("map.pb")).unwrap()).unwrap();
    let world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    let records:Vec<serde_json::Value>=serde_json::from_reader(flate2::read::GzDecoder::new(std::fs::File::open(dir.join("partial.json.gz")).unwrap())).unwrap();
    assert_eq!(records.len(),7);
    for r in &records{
        let f=from_value(r["f"].clone()).unwrap();
        let state=GameState::decode(&*std::fs::read(dir.join(format!("partial/{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let mut q=TroopPathQuery{version:1,snapshot_frame:f,unavailable:from_value(r["unavailable"].clone()).unwrap(),..Default::default()};
        for (first,second) in from_value::<Vec<(u32,u32)>>(r["links"].clone()).unwrap(){q.links.push(TroopPathLink{first,second});}
        snap.troops=Groups::build(f,&mobiles(&state),&q).unwrap();
        let subset=snap.combat_objects().unwrap();
        let filtered=snap.combat_snapshot(&subset);
        assert!(filtered.troops.ready(f)&&!snap.troops.ready(f));
        for p in q.unavailable{assert!(snap.index.contains_key(&p)&&!filtered.index.contains_key(&p));}
        assert_eq!(json!(filtered.troops.list.iter().map(|g|(g.id,g.owner,g.domain,&g.members)).collect::<Vec<_>>()),r["expected"],"{f}");
    }
}

#[test]
fn paired24_full_request_same_snapshot_and_session(){
    use prost::Message;
    let Some(dir)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    for tag in ["lan24-gi68","lan24-gi69cr3","lan24-gi64r2"]{
        let bytes=std::fs::read(dir.join("resume24/stance-exit").join(format!("{tag}.pb"))).unwrap();
        let mut s=GameState::decode(&*bytes).unwrap();
        let f=s.current_frame;
        assert!(f>0);
        let geo=Geography{current:Some((s.economy_session_id,f-1)),land:Some(Starts::default())};
        assert!(geo.ready_for(&s)&&!Geography::default().ready_for(&s));
        let all=mobiles(&s);
        let expected=TroopPathQuery{snapshot_frame:f,units:all.iter().filter(|o|matches!(o.movement_domain,1|2)).map(|o|(**o).clone()).collect(),..Default::default()};
        let prepared=ForceRead::prepare(&s);
        assert!(!expected.units.is_empty());
        assert_eq!(prepared.all,all);
        assert_eq!(prepared.request.unwrap().encode_to_vec(),expected.encode_to_vec());
        s.current_frame=0;
        assert!(!geo.ready_for(&s));
        s.current_frame=f;s.economy_session_id^=1;
        assert!(!geo.ready_for(&s));
        s.objects.retain(|o|o.movement_domain==3);
        assert!(ForceRead::prepare(&s).request.is_none());
    }
}

#[test]
fn beam24_unavailable_target_still_protects_source(){
    use prost::Message;
    let Some(dir)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=dir.join("rooms/anchor24a-magescort-r2");
    let dir=dir.join("resume24/beam24a");
    let types=GameState::decode(&*std::fs::read(base.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(base.join("map.pb")).unwrap()).unwrap();
    let world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    let intel=crate::special::Intel::default();
    let s=GameState::decode(&*std::fs::read(dir.join("decision.pb")).unwrap()).unwrap();
    let trigger:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join("trigger.json")).unwrap()).unwrap();
    let ptr=trigger["p"].as_u64().unwrap()as u32;
    let target=trigger["target"].as_u64().unwrap()as u32;
    let mut snap=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
    snap.troops.frame=Some(s.current_frame);
    snap.troops.unavailable=serde_json::from_value(trigger["unavailable"].clone()).unwrap();
    assert!(fire::magnetic_lock(&snap,snap.index[&ptr]));
    let subset=snap.combat_objects().unwrap();
    let reduced=snap.combat_snapshot(&subset);
    assert!(!reduced.index.contains_key(&target));
    assert!(fire::magnetic_lock(&reduced,reduced.index[&ptr]));
    let nav=reduced.combat_snapshot(reduced.s);
    assert!(fire::magnetic_lock(&nav,nav.index[&ptr]));
    for i in 0..6{
        let mut changed=subset.clone();
        let unit=changed.objects.iter_mut().find(|o|o.pointer_self==ptr).unwrap();
        match i{
            0=>unit.unique_id+=1,
            1=>unit.locomotor_target=0,
            2=>unit.pointer_house=snap.index[&target].pointer_house,
            3=>changed.current_frame+=1,
            4=>changed.economy_session_id+=1,
            _=>{
                let mut restored=snap.index[&target].clone();
                restored.locomotor_source=0;restored.magnetic_motion=false;
                changed.objects.push(restored);
            }
        }
        let check=reduced.combat_snapshot(&changed);
        assert!(!fire::magnetic_lock(&check,check.index[&ptr]),"case {i}");
    }
}
