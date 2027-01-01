use super::*;
use super::chain::{Rect,EngineMap,Rejected,Options,Status};
use super::expansion::Engine;
use super::fields::Field;
use super::ground::xy;
use std::collections::VecDeque;
use serde_json::json;

type Token=(u32,u32,u32);
pub(super) type Signature=Vec<(u32,u32,u32,u32,Pos)>;

#[derive(Clone,Copy,Debug,PartialEq)]
enum Role{Extend,Ore,Center,Guard,Naval}
// The unconfigured roles in rules_config.py are case-sensitive display
// name patterns. In particular, an Allied refinery needs its INI override.
fn default_role(name:&str)->Role{
    let mut words=name.split_whitespace();
    while let Some(word)=words.next(){
        if !word.ends_with("Soviet"){continue}
        let mut next=words.clone();
        let kind=next.next().unwrap_or("");
        let qualifier=next.next().unwrap_or("");
        match kind{
            "Ore" if qualifier.starts_with("Refinery")=>return Role::Ore,
            "Sentry" if qualifier.starts_with("Gun")=>return Role::Guard,
            "Battle" if qualifier.starts_with("Lab")=>return Role::Center,
            "Industrial" if qualifier.starts_with("Plant")=>return Role::Center,
            "Iron" if qualifier=="Curtain"&&next.next().is_some_and(|v|v.starts_with("Device"))=>return Role::Center,
            _ if kind.starts_with("Shipyard")=>return Role::Naval,
            _=>{}
        }
    }
    Role::Extend
}
fn role(w:&World,ty:u32)->Role{
    let t=&w.types[&ty];
    if t.naval||w.shapes.get(&ty).is_some_and(|m|m.naval){return Role::Naval}
    // Config expands known registrations sharing a Name. A runtime-only
    // alias can still have that Name without a section in rulesmd.ini.
    let by_name=!t.name.is_empty()&&get(&w.cfg.rules,&t.reg_id,"Name").trim()!=t.name;
    for (key,r) in [("ExtendBuildings",Role::Extend),("OreBuildings",Role::Ore),("CenterBuildings",Role::Center)]{
        let ids=get(&w.cfg.nx,"BuildingPlacement",key);
        if ids.split(',').map(str::trim).filter(|s|!s.is_empty()).any(|id|{
            if by_name{get(&w.cfg.rules,id,"Name").trim()==t.name}
            else{id.eq_ignore_ascii_case(&t.reg_id)}
        }){return r}
    }
    default_role(&t.name)
}
fn future(v:&View)->Vec<u32>{
    let roles=v.roles();
    let mut names=roles[..6].to_vec();
    names.push(v.w.ident.choice(&v.h.faction,10));
    match v.w.catalog.countries.side(&v.h.faction){
        Some("Nod")=>names.extend(["NANRCT","NAINDP","NAIRON","NALASR"]),
        Some("ThirdSide")=>names.push("YAGGUN"),
        Some("GDI")=>names.push("GAPILL"),
        _=>{}
    }
    let mut out:Vec<_>=names.iter().filter_map(|n|v.w.ids.get(*n).copied())
        .filter(|&t|v.w.shapes.get(&t).is_some_and(|m|m.size.base&&!m.naval)&&role(v.w,t)==Role::Extend).collect();
    out.sort_by_key(|t|&v.w.types[t].reg_id);out.dedup();out
}
#[derive(Default)]
struct Attempt{
    cached:Option<(u32,Vec<Pos>)>,
    rejected:HashMap<Pos,u32>,
    offered:Option<Pos>,
    pending:Option<(u32,Pos)>,
    // Planner exclusions reset with any building. The producer keeps its own
    // retry history until its own layout or placement roles change.
    excluded:HashMap<Pos,u32>,
    page:u32,
    last:Option<u32>,
    checked:u32,
    batch:VecDeque<Pos>,
}
#[derive(Default)]
struct FullScan{
    map:(u64,u64),
    scores:Vec<sea::Area>,
    generation:u64,
    keys:Vec<u32>,
    start:u32,
    done:Option<u32>,
    allowed:EngineMap,
    backlog:VecDeque<(u32,Vec<Pos>)>,
    pending:Option<scan::Results>,
}
#[derive(Default)]
pub(super) struct Layout{
    skip_first_refinery:bool,
    map:(u64,u64),
    generation:u64,
    front_pressure:bool,
    rush_target:Option<task_book::Key>,
    defense_target:Option<(u32,u32)>,
    signature:Signature,
    producer:Vec<(u32,u32,i32,i32,i32)>,
    roles:Vec<String>,
    last_frame:u32,
    revision:u64,
    anchors:Vec<Rect>,
    // A captured refinery may be sold by the tactics pass before placement
    // runs on the very same snapshot. Keep its footprint occupied until it
    // disappears, but don't rely on it to grant construction range.
    sales:HashMap<(u32,u32),u32>,
    leaving:Vec<(u32,u32)>,
    target:HashSet<Pos>,
    reserved:HashSet<Pos>,
    path:Vec<Rect>,
    ready:HashMap<Vec<Pos>,Option<bool>>,
    published:Vec<Option<bool>>,
    spots:HashMap<Vec<Pos>,Vec<Pos>>,
    delayed:HashMap<Vec<Pos>,u32>,
    forbidden:Rejected,
    attempts:HashMap<Token,Attempt>,
    active:HashMap<u32,Token>,
    flight:HashMap<u32,(Token,Pos)>,
    refresh:u32,
    pub grinders:HashSet<Pos>,
    pub walls:HashSet<Pos>,
    scan:Option<FullScan>,
    previous:Option<FullScan>,
}
fn key(field:&Field)->Vec<Pos>{let mut k=field.cells.clone();k.sort_unstable();k}
fn at(w:&World,ty:u32,p:Pos)->Rect{Rect::new(ty,w.size(ty),p)}
impl FullScan{
    fn covers(&self,keys:&[u32])->bool{
        self.done.is_some()&&keys.iter().all(|k|self.allowed.contains_key(k))
    }
    fn needs_refresh(&self,frame:u32,map:(u64,u64),keys:&[u32])->bool{
        self.map!=map||self.keys!=keys||!self.covers(keys)||
            self.done.is_none_or(|done|frame<done||frame-done>=1800)
    }
    // Scores affect a negative conclusion but do not change the terrain oracle.
    fn current(&self,v:&View,generation:u64,keys:&[u32])->bool{
        self.map==v.w.placement_map()&&self.keys==keys&&self.generation==generation&&
            self.start<=v.f&&v.f-self.start<90&&self.done.is_some_and(|d|self.start<=d&&d<=v.f)&&
            self.covers(keys)&&self.scores==v.w.seas.rank(v).areas
    }
}
impl View<'_>{
    pub(super) fn placement_cells(&self)->&HashSet<Pos>{
        self.w.placement_mask.as_ref().unwrap_or(&self.snap.occupied)
    }
}
impl World{
    fn placement_map(&self)->(u64,u64){(self.ground.revision,self.seas.topology)}
    // The planner treats an unknown building as an obstacle only. Its
    // fallback rectangle never grants adjacency or changes unit routes.
    pub(super) fn placement_size(&self,ptr:u32)->Size{
        if let Some(&s)=self.specs.get(&ptr){return s}
        let name=self.types.get(&ptr).map_or("",|t|t.name.as_str());
        let normalized=name.split_whitespace().collect::<Vec<_>>().join(" ");
        let (w,h)= [
            ("Construction Yard",(3,3)),("Tesla Reactor",(2,2)),
            ("Ore Refinery",(3,3)),("Barracks",(2,3)),("War Factory",(4,3)),
            ("Radar Tower",(2,2)),("Battle Lab",(2,3)),("Sentry Gun",(1,1)),
            ("Industrial Plant",(3,2)),("Nuclear Reactor",(3,2)),
            ("Iron Curtain Device",(2,3)),("Service Depot",(3,3))
        ].into_iter().find_map(|(suffix,size)|normalized.split("Soviet ").skip(1)
            .any(|part|part.starts_with(suffix)).then_some(size)).unwrap_or((2,2));
        Size{w,h,base:false,adj:1}
    }
}
fn valid(v:&View,r:Rect)->bool{r.fits(&v.w.ground.terrain,v.placement_cells())}
fn covered(f:&Field,h:u32)->bool{f.refinery_distance(h)<=8.}
fn near(r:Rect,f:&Field)->bool{(1..=2).contains(&f.distance(r.at,r.s))}
fn query(v:&View,io:&mut impl Engine,ty:u32,cells:Vec<Pos>)->Result<Vec<Pos>>{
    requests(v,io,ty,cells,true)
}
fn current(v:&View,io:&mut impl Engine,ty:u32,cells:Vec<Pos>)->Result<Vec<Pos>>{
    let terrain_only=!v.h.current_player&&!io.requires_placeable();
    requests(v,io,ty,cells,terrain_only)
}
// Each group contains probes for one building type on a single tentative
// chain. All probes are due even if another type in this chain is rejected.
fn check_chain(io:&mut impl Engine,house:u32,probes:&[(u32,Vec<Pos>)])->Result<Vec<HashSet<Pos>>>{
    let mut requests=Vec::new();let mut parts=Vec::new();
    for (i,(ty,cells))in probes.iter().enumerate(){
        for part in cells.chunks(900){
            requests.push(PlaceQuery{type_class:*ty,house_class:house,terrain_only:true,
                coordinates:part.iter().map(|&(x,y)|xy((x*256,y*256))).collect()});
            parts.push((i,part));
        }
    }
    let mut out=vec![HashSet::new();probes.len()];
    if requests.is_empty(){return Ok(out)}
    let responses=io.terrain_batch(requests)?;
    anyhow::ensure!(parts.len()==responses.len(),"incomplete chain replies");
    for ((i,part),response) in parts.into_iter().zip(responses){
        anyhow::ensure!(response.terrain_only&&response.type_class==probes[i].0&&response.house_class==house,"invalid placement reply");
        for pos in response.coordinates{
            let c=(pos.x/256,pos.y/256);
            anyhow::ensure!(pos.x%256==0&&pos.y%256==0&&part.binary_search(&c).is_ok(),"placement returned an unrequested point");
            out[i].insert(c);
        }
    }
    Ok(out)
}
fn requests(v:&View,io:&mut impl Engine,ty:u32,mut cells:Vec<Pos>,terrain_only:bool)->Result<Vec<Pos>>{
    cells.sort_unstable();cells.dedup();
    let mut out=Vec::new();
    for part in cells.chunks(900){
        let req=PlaceQuery{type_class:ty,house_class:v.h.self_,terrain_only,
            coordinates:part.iter().map(|&(x,y)|xy((x*256,y*256))).collect()};
        let response=io.place(req)?;
        anyhow::ensure!(response.terrain_only==terrain_only&&response.type_class==ty&&response.house_class==v.h.self_,"invalid placement reply");
        for pos in response.coordinates{
            let c=(pos.x/256,pos.y/256);
            anyhow::ensure!(part.binary_search(&c).is_ok(),"placement returned an unrequested point");
            out.push(c)
        }
    }
    out.sort_unstable();out.dedup();Ok(out)
}
fn access(v:&View,f:&Field,r:Rect,extra:&HashSet<Pos>)->Option<bool>{
    f.access(r.at,r.s,&v.w.ground.passable,v.placement_cells(),extra)
}
fn boundary(v:&View,refinery:u32,f:&Field)->Vec<Pos>{
    let size=v.w.size(refinery);
    let mut out=HashSet::new();
    for &(x,y) in &f.cells{
        for i in x-size.w-1..=x+2{for j in y-size.h-1..=y+2{out.insert((i,j));}}
    }
    out.into_iter().filter(|&p|valid(v,at(v.w,refinery,p))&&f.distance(p,size)>0).collect()
}
// An engine-legal site can leave one unoccupied cell outside the barracks
// with every neighbour walled off. Follow the same ground edges as a rider.
// A free cell on the rim is usable if it can reach land beyond that rim.
fn infantry_outlets(v:&View,pile:Rect,added:Option<Rect>)->(HashSet<Pos>,HashSet<Pos>){
    let within=|r:Rect,(x,y):Pos,pad:i32|x>=r.at.0-pad&&x<=r.right()+pad&&y>=r.at.1-pad&&y<=r.bottom()+pad;
    let free=|p|!within(pile,p,0)&&!v.snap.occupied.contains(&p)&&
        !added.is_some_and(|r|within(r,p,0));
    let mut rim=HashSet::new();
    let mut exits=HashSet::new();
    let mut back=HashMap::<Pos,Vec<Pos>>::new();
    for p in pile.grow(1).filter(|&p|free(p)){
        let Some(&i)=v.w.nav.idx.get(&p)else{continue};
        if !v.w.ground.land[i as usize]{continue}
        rim.insert(p);
        for &(j,_) in &v.w.ground.edges[i as usize]{
            let q=v.w.nav.cells[j];
            if !free(q){continue}
            if within(pile,q,1){back.entry(q).or_default().push(p);}
            else{exits.insert(p);}
        }
    }
    let mut todo:Vec<_>=exits.iter().copied().collect();
    while let Some(q)=todo.pop(){
        if let Some(from)=back.get(&q){
            for &p in from{if exits.insert(p){todo.push(p)}}
        }
    }
    (rim,exits)
}

// A free rim can lead into a dead end several buildings away. Prove that
// an existing route reaches land outside the current base. Only candidates
// touching that particular route need another search for a detour.
struct BarracksRoutes{
    bounds:(Pos,Pos),
    seen:Vec<u32>,
    stamp:u32,
    queue:Vec<(usize,usize)>,
}
impl BarracksRoutes{
    fn new(v:&View)->Self{
        let mut lo=(i32::MAX,i32::MAX);
        let mut hi=(i32::MIN,i32::MIN);
        for b in v.own.iter().filter(|b|b.object_type==6){
            let r=at(v.w,b.pointer_technotypeclass,point(b));
            lo=(lo.0.min(r.at.0),lo.1.min(r.at.1));
            hi=(hi.0.max(r.right()),hi.1.max(r.bottom()));
        }
        let mut seen=vec![0;v.w.nav.cells.len()];
        for &i in &v.snap.blocked{seen[i as usize]=u32::MAX;}
        Self{bounds:(lo,hi),seen,stamp:0,queue:Vec::new()}
    }
    fn contains(r:Rect,(x,y):Pos)->bool{x>=r.at.0&&y>=r.at.1&&x<=r.right()&&y<=r.bottom()}
    fn reach(&mut self,v:&View,p:Pos,extra:Option<Rect>)->bool{
        let Some(&i)=v.w.nav.idx.get(&p)else{return false};
        let i=i as usize;
        if !v.w.ground.land[i]||self.seen[i]==u32::MAX||extra.is_some_and(|r|Self::contains(r,p)){return false}
        self.stamp+=1;
        self.seen[i]=self.stamp;
        self.queue.clear();self.queue.push((i,0));
        let (lo,hi)=self.bounds;
        let mut at=0;
        while at<self.queue.len(){
            let i=self.queue[at].0;
            let (x,y)=v.w.nav.cells[i];
            if x<lo.0||y<lo.1||x>hi.0||y>hi.1{
                self.queue.truncate(at+1);
                return true
            }
            for &(j,_)in &v.w.ground.edges[i]{
                if self.seen[j]>=self.stamp||extra.is_some_and(|r|Self::contains(r,v.w.nav.cells[j])){continue}
                self.seen[j]=self.stamp;
                self.queue.push((j,at));
            }
            at+=1;
        }
        false
    }
    // Observed free miners start at an unoccupied neighbour of the
    // refinery origin. Test each possible start against the final footprint,
    // without treating moving traffic as a wall or changing shared terrain.
    fn miner_outlets(&mut self,v:&View,site:Rect)->bool{
        let (x,y)=site.at;
        let mut open=false;
        for p in [(x-1,y-1),(x,y-1),(x+1,y-1),(x-1,y),(x-1,y+1)]{
            let Some(&i)=v.w.nav.idx.get(&p)else{continue};
            if !v.w.ground.land[i as usize]||self.seen[i as usize]==u32::MAX{continue}
            open=true;
            if !self.reach(v,p,Some(site)) &&
               !self.queue.iter().any(|&(j,_)|v.w.deposits.get(&v.w.nav.cells[j]).is_some_and(|&value|value>0)){
                return false
            }
        }
        open
    }
    fn routes(&mut self,v:&View,exits:&HashSet<Pos>)->Vec<Vec<Pos>>{
        let mut routes=vec![];
        for &p in exits{
            if !self.reach(v,p,None){continue}
            let mut route=vec![];
            let mut q=self.queue.len()-1;
            loop{
                let (cell,prev)=self.queue[q];
                route.push(v.w.nav.cells[cell]);
                if q==0{break}
                q=prev;
            }
            routes.push(route);
        }
        routes
    }
    fn cuts(&mut self,v:&View,site:Rect,routes:&[Vec<Pos>])->bool{
        let mut remaining=false;
        for path in routes{
            let p=*path.last().unwrap();
            if Self::contains(site,p){continue}
            remaining=true;
            if path.iter().any(|&q|Self::contains(site,q))&&!self.reach(v,p,Some(site)){return true}
        }
        !routes.is_empty()&&!remaining
    }
}

// The first clear cell beyond the door is outside the 5 x 3 foundation.
// Keep every fallback, including the original order within both groups.
fn rank_factory_gates(points:&mut [Pos],body:&[Pos],gates:&[Pos]){
    if points.len()<2||gates.is_empty(){return}
    points.sort_by_key(|&(x,y)|gates.iter().any(|&(gx,gy)|body.contains(&(gx-x,gy-y))));
}
fn prefer_factory_gates(v:&View,ty:u32,points:&mut [Pos]){
    if points.len()<2{return}
    let Some(shape)=v.w.shapes.get(&ty)else{return};
    let gates:Vec<_>=v.own.iter().filter_map(|b|{
        if b.object_type!=6||!live(b)||!matches!(v.w.name(b),"GAWEAP"|"NAWEAP"|"YAWEAP"){return None}
        let s=v.w.size(b.pointer_technotypeclass);
        if (s.w,s.h)!=(5,3){return None}
        let (x,y)=point(b);
        Some((x+s.w,y+1))
    }).collect();
    rank_factory_gates(points,&shape.body,&gates);
}

pub(super) fn prefer_outlets(v:&View,ty:u32,points:&mut [Pos]){
    if points.len()<2{return}
    let producer=|t|v.w.types.get(&t).is_some_and(|m|
        get(&v.w.cfg.rules,&m.reg_id,"Factory").eq_ignore_ascii_case("InfantryType"));
    let new_pile=producer(ty);
    let existing:Vec<_>=v.own.iter().filter(|b|b.object_type==6 && producer(b.pointer_technotypeclass))
        .map(|b|at(v.w,b.pointer_technotypeclass,point(b))).collect();
    let free_miner=v.w.types.get(&ty).is_some_and(|m|matches!(m.reg_id.as_str(),"GAREFN"|"NAREFN")&&
        matches!(get(&v.w.cfg.rules,&m.reg_id,"FreeUnit"),"CMIN"|"HARV"));
    if !new_pile && !free_miner && existing.is_empty(){return}
    let mut lanes=BarracksRoutes::new(v);
    // Keep the complete list and its original order whenever the first
    // choice works. The barracks protection below still takes precedence.
    if free_miner{
        if let Some(best)=points.iter().position(|&p|lanes.miner_outlets(v,at(v.w,ty,p))){
            points[..=best].rotate_right(1);
        }
    }
    let prior=existing.into_iter().map(|pile|{
        let exits=infantry_outlets(v,pile,None).1;
        let routes=lanes.routes(v,&exits);
        (pile,exits,routes)
    }).collect::<Vec<_>>();
    // Stable ordering retains all candidates. Do not stall the producer if
    // a constrained map has no alternative in the current list.
    points.sort_by_cached_key(|&p|{
        let site=at(v.w,ty,p);
        if new_pile{
            let (open,escape)=infantry_outlets(v,site,None);
            if escape.is_empty()||open.len()!=escape.len(){return true}
        }
        prior.iter().any(|(pile,before,routes)|{
            if lanes.cuts(v,site,routes){return true}
            if pile.distance(site)>2||before.is_empty(){return false}
            let (open,escape)=infantry_outlets(v,*pile,Some(site));
            escape.is_empty()||open.iter().any(|q|before.contains(q)&&!escape.contains(q))
        })
    });
}

fn open_sides(v:&View,r:Rect)->i32{
    let (x,y)=r.at;
    let (a,b)=(x+r.s.w/2,y+r.s.h/2);
    [[(a,y-1),(a,y-2)],[(a,r.bottom()+1),(a,r.bottom()+2)],[(x-1,b),(x-2,b)],[(r.right()+1,b),(r.right()+2,b)]]
        .iter().filter(|side|side.iter().all(|p|v.w.ground.passable.contains(p)&&!v.placement_cells().contains(p))).count() as i32
}
impl Layout{
    fn reserve(&mut self,path:Vec<Rect>){
        self.reserved=path.iter().flat_map(|r|r.cells()).collect();
        self.path=path;
    }
    fn frontier(&self,v:&View,ty:u32)->Vec<Pos>{
        let s=v.w.size(ty);
        let mut out:Vec<_>=self.anchors.iter().flat_map(|a|a.around(ty,s)).filter(|&r|valid(v,r)).map(|p|p.at).collect();
        out.sort_unstable();out.dedup();out
    }
    fn reset_producer(&mut self,frame:u32,mut producer:Vec<(u32,u32,i32,i32,i32)>,roles:Vec<String>){
        if frame<self.last_frame{*self=Self::default();}
        self.last_frame=frame;
        producer.sort_unstable();
        if self.producer==producer&&self.roles==roles{return}
        self.producer=producer;
        self.roles=roles;
        for a in self.attempts.values_mut(){
            a.rejected.clear();a.excluded.clear();a.cached=None;a.page=0;a.batch.clear();
        }
    }
    pub(super) fn sale_sent(&mut self,q:Order,f:u32){
        self.sales.insert((q.actor,q.x as u32),f);
    }
    pub(super) fn sale_reply(&mut self,q:Order,f:u32){
        let key=(q.actor,q.x as u32);
        if self.sales.get(&key)==Some(&f){self.sales.remove(&key);}
    }
    #[cfg(test)]
    fn prepare(&mut self,v:&View){self.prepare_orders(v,&[]);}
    fn prepare_orders<'a>(&mut self,v:&View,planned:impl IntoIterator<Item=&'a Order>){
        let f=v.f;
        if f<self.last_frame{*self=Self::default();}
        // Publish readiness only after matching this frame's ore fields.
        // Cached witnesses remain keyed by the complete set of live cells.
        self.published.clear();
        self.published.resize(v.w.fields.len(),None);
        if !self.sales.is_empty(){
            self.sales.retain(|&k,_|v.own.iter().any(|b|b.object_type==6&&(b.pointer_self,b.unique_id)==k));
        }
        let mut leaving=Vec::new();
        let planned_sales=planned.into_iter().filter(|q|q.op==5&&q.seat==v.h.array_index&&q.drain.is_none())
            .map(|q|(q.actor,q.x as u32)).collect::<Vec<_>>();
        let buildings=v.own.iter().filter(|b|b.object_type==6).map(|b|{
            let k=(b.pointer_self,b.unique_id);
            if (b.current_mission==19||(!self.sales.is_empty()&&self.sales.contains_key(&k))||
                planned_sales.contains(&k))&&v.w.size(b.pointer_technotypeclass).base{
                leaving.push(k);
            }
            let c=b.coordinates.unwrap_or_default();
            (b.pointer_self,b.pointer_technotypeclass,c.x,c.y,c.z)
        }).collect();
        let roles=["ExtendBuildings","OreBuildings","CenterBuildings","NavalPlacementMode"].map(|k|get(&v.w.cfg.nx,"BuildingPlacement",k).to_owned()).to_vec();
        let changed=self.roles!=roles;
        self.reset_producer(f,buildings,roles);
        leaving.sort_unstable();
        let sale_change=leaving!=self.leaving;
        if sale_change{
            self.leaving=leaving;
            for a in self.attempts.values_mut(){a.cached=None;a.batch.clear();a.page=0;}
        }
        self.attempts.retain(|&(ptr,uid,ty),_|v.factories.iter().any(|(fac,o,t)|fac.completed&&(o.pointer_self,o.unique_id,t.pointer_self)==(ptr,uid,ty)));
        self.active.retain(|_,token|self.attempts.contains_key(token));
        if self.revision!=v.w.spec_revision||changed{
            // A role reload invalidates the search, but does not occupy a
            // reserved cell. Recheck the free, adjacent suffix below.
            if self.revision!=v.w.spec_revision{self.reserve(vec![]);}
            self.revision=v.w.spec_revision;self.scan=None;self.previous=None;self.generation=0;
        }
        if self.map!=v.w.placement_map(){
            self.map=v.w.placement_map();
            // Keep the expensive scan as a path hint only. FullScan::current
            // checks the live terrain before deferring a field. Re-probe every
            // path, retaining original rejection and field cooldown windows.
            self.reserve(vec![]);
        }else if !sale_change&&self.signature==v.w.buildings&&self.generation!=0{return}
        self.signature.clone_from(&v.w.buildings);self.generation+=1;
        self.anchors=v.own.iter().filter(|o|o.object_type==6&&v.w.size(o.pointer_technotypeclass).base
            &&!self.leaving.contains(&(o.pointer_self,o.unique_id))).map(|b|at(v.w,b.pointer_technotypeclass,point(b))).collect();
        self.anchors.sort_by_key(|r|(&v.w.types[&r.ty].reg_id,r.at));
        self.refresh=0;
        self.ready.clear();self.spots.clear();
        for a in self.attempts.values_mut(){a.cached=None;a.excluded.clear();}
        self.delayed.retain(|_,expiry|*expiry>f);
        self.forbidden.retain(|_,expiry|*expiry>f);
        let mut reserved:Vec<_>=self.path.iter().copied().filter(|p|p.cells().all(|q|!v.placement_cells().contains(&q))).collect();
        if reserved.first().is_some_and(|p|!self.anchors.iter().any(|&a|p.adjacent(a))){reserved.clear()}
        self.reserve(reserved);
    }
    fn distance(&self,f:&Field)->i32{
        self.anchors.iter().map(|r|f.distance(r.at,r.s)).min().unwrap_or(i32::MAX)
    }
    fn set_skip_first_refinery(&mut self,skip:bool){
        if self.skip_first_refinery==skip{return}
        self.skip_first_refinery=skip;
        // A book was changed mid-game. Do not reuse a site reserved under
        // the other policy. Keep issued orders and engine rejections intact.
        self.target.clear();
        self.reserve(vec![]);
        self.refresh=0;
        for a in self.attempts.values_mut(){a.cached=None;a.batch.clear();a.page=0;}
    }
    fn before_first_refinery(&self,v:&View)->bool{
        !self.skip_first_refinery && !v.own.iter().any(|o|v.w.shapes.get(&o.pointer_technotypeclass).is_some_and(|s|s.refinery||v.w.name(o)=="YAREFN"))
    }
    fn eligible<'a>(&self,v:&'a View,extending:bool)->Vec<&'a Field>{
        let opening=self.before_first_refinery(v);
        let mut fields:Vec<_>=v.w.fields.iter().filter(|f|f.total>0&&(f.unowned()||f.mine(v.h.self_))&&
            (!extending||(opening||self.ready.get(&key(f))!=Some(&Some(true)))&&self.delayed.get(&key(f)).is_none_or(|&t|t<=v.f))).collect();
        if extending{
            let mut best=0;let mut matched=None;
            for &f in &fields{
                let overlap=f.cells.iter().filter(|p|self.target.contains(p)).count();
                if overlap>best{matched=Some(f);best=overlap}
            }
            if let Some(f)=matched{return vec![f]}
        }
        if opening&&fields.iter().any(|f|f.rich()&&self.distance(f)<=15){fields.retain(|f|f.rich()&&self.distance(f)<=15);}
        fields
    }
    fn select<'a>(&mut self,v:&'a View)->Option<&'a Field>{
        let f=self.eligible(v,true).into_iter().map(|f|(self.distance(f),f))
            .min_by(|(d,a),(e,b)|d.cmp(e).then_with(||b.total.cmp(&a.total))
                .then_with(||a.centroid.0.total_cmp(&b.centroid.0))
                .then_with(||a.centroid.1.total_cmp(&b.centroid.1))).map(|(_,f)|f);
        let new=f.map(|f|f.cells.iter().copied().collect::<HashSet<_>>()).unwrap_or_default();
        if new!=self.target&&self.target.is_disjoint(&new){
            self.reserve(vec![]);
            for a in self.attempts.values_mut(){a.cached=None}
        }
        self.target=new;f
    }
    fn yuri(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        self.grinders.clear();self.walls.clear();
        // The active catalog supplies the proposed foundation. The newest
        // owned grinder is only the distance origin, never the type source.
        let existing=v.own.iter().filter(|o|o.object_type==6&&v.w.name(o)=="YAGRND").max_by_key(|b|b.unique_id);
        let grinder=v.w.ids.get("YAGRND").filter(|t|v.w.shapes.contains_key(*t)&&v.w.seas.topology!=0);
        if let (Some(b),Some(&id))=(existing,grinder){
            let land=v.w.ground.distances(&v.w.nav,&[point(b)],&[],f64::INFINITY);
            let far=self.frontier(v,id).into_iter().filter(|&p|{
                let d=v.w.nav.at(&land,p);d.is_finite()&&d>=40.&&open_sides(v,at(v.w,id,p))>0
            }).collect();
            self.grinders=current(v,io,id,far)?.into_iter().collect();
        }
        let Some(&wall)=v.w.ids.get("GAFWLL").filter(|t|v.w.shapes.contains_key(*t)) else{return Ok(())};
        if !v.facts.countries.iter().any(|&c|c!="YuriCountry"){return Ok(())}
        let frontier:HashSet<_>=self.frontier(v,wall).into_iter().collect();
        let mut walls:HashSet<_>=v.own.iter().filter(|o|o.pointer_technotypeclass==wall).map(|o|point(o)).collect();
        if v.f.abs_diff(v.snap.intel.frame)<=150{
            walls.extend(v.snap.intel.walls.iter().filter_map(|&(h,x,y)|(h==v.h.array_index).then_some((x,y))));
        }
        let mut tech:Vec<_>=v.own.iter().filter(|o|o.object_type==6&&v.w.name(o).starts_with("CA")&&v.w.shapes.contains_key(&o.pointer_technotypeclass)
            &&get(&v.w.cfg.rules,v.w.name(o),"Capturable").eq_ignore_ascii_case("yes")).collect();
        tech.sort_by_key(|o|o.unique_id);
        for b in tech{
            let r=at(v.w,b.pointer_technotypeclass,point(b));
            let missing:Vec<_>=r.grow(1).filter(|&(x,y)|x<r.at.0||x>r.right()||y<r.at.1||y>r.bottom()).filter(|p|!walls.contains(p)).collect();
            if missing.is_empty()||missing.iter().any(|p|!frontier.contains(p)){continue}
            let n=missing.len();let legal=current(v,io,wall,missing)?;
            if legal.len()==n{self.walls=legal.into_iter().collect();break}
        }
        Ok(())
    }
    fn readiness(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        if let Err(e)=self.refresh_ready(v,io){
            // Keep the retry deadline and cached witnesses, but this update
            // could not annotate the current set of fields.
            self.published=vec![None;v.w.fields.len()];
            return Err(e)
        }
        // A failed route revokes cache witnesses for the next update. The
        // field annotation published by this update still belongs to its frame.
        self.published=v.w.fields.iter().map(|f|self.ready.get(&key(f)).copied().flatten()).collect();
        if io.recording(){io.trace(json!({"event":"ready","seat":v.h.array_index,"f":v.f,"ready":self.published,"refresh":self.refresh}));}
        Ok(())
    }
    fn refresh_ready(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        if self.anchors.is_empty()||v.w.ground.terrain.is_empty()||v.f<self.refresh{return Ok(())}
        if v.h.faction=="YuriCountry"{self.yuri(v,io)?}
        let Some(&ty)=v.w.ids.get(v.roles()[2]).filter(|t|v.w.shapes.contains_key(*t))else{self.ready.clear();self.spots.clear();return Ok(())};
        let frontier=self.frontier(v,ty);
        let mut pending=vec![];
        let mut offered=Vec::new();
        for field in &v.w.fields{
            let k=key(field);
            if field.refinery.get(&v.h.self_).is_some_and(|&(d,via)|d<=8&&via==Some(true)){
                self.ready.insert(k,Some(true));continue
            }
            let positions:Vec<_>=frontier.iter().copied().filter(|&p|near(at(v.w,ty,p),field)).collect();
            offered.extend_from_slice(&positions);
            pending.push((field,k,positions));
        }
        let legal:HashSet<_>=current(v,io,ty,offered)?.into_iter().collect();
        let empty=HashSet::new();
        for (field,k,positions) in pending{
            let mut unknown=false;
            let mut good=vec![];
            for p in positions.into_iter().filter(|p|legal.contains(p)){
                match access(v,field,at(v.w,ty,p),&empty){Some(true)=>good.push(p),None=>unknown=true,_=>{}}
            }
            self.ready.insert(k.clone(),if !good.is_empty(){Some(true)}else if unknown{None}else{Some(false)});
            self.spots.insert(k,good);
        }
        self.refresh=v.f+90;self.select(v);
        Ok(())
    }
}

impl Layout{
    fn spacing(&self,p:Rect)->(i32,bool,i32,i32,i32){
        let gap=self.anchors.iter().map(|&a|p.distance(a)).min().unwrap_or(0);
        let overlap=self.anchors.iter().map(|&a|{let(x,y)=p.overlap(a,p.s.adj+1);x.max(0)*y.max(0)}).sum();
        let cardinal=self.anchors.iter().any(|&a|{let(x,y)=p.overlap(a,0);(x>0||y>0)&&p.adjacent(a)});
        (-gap,!cardinal,overlap,p.at.1,p.at.0)
    }
    fn reserved(&self,r:Rect)->bool{r.cells().any(|c|self.reserved.contains(&c))}
    fn growth(&self,v:&View,p:Rect)->i32{
        let r=p.s.adj+1;
        p.grow(r).filter(|&(x,y)| x<p.at.0||y<p.at.1||x>p.right()||y>p.bottom())
            .filter(|&c|v.w.ground.buildable.contains(&c)&&!v.placement_cells().contains(&c)&&
                !self.anchors.iter().any(|a|c.0>=a.at.0-r&&c.0<=a.right()+r&&c.1>=a.at.1-r&&c.1<=a.bottom()+r)).count() as i32
    }
    fn holding(&mut self,v:&View,ty:u32,f:Option<&Field>,pts:&mut Vec<Pos>){
        pts.sort_by_cached_key(|&pos|{
            let r=at(v.w,ty,pos);
            let (gap,diagonal,overlap,y,x)=self.spacing(r);
            let growth=self.growth(v,r);
            (self.reserved(r),gap,growth==0,f.map_or(0,|field|field.distance(pos,r.s)),-growth,
                self.path.first().map_or(0,|&p|r.distance(p)),diagonal,overlap,y,x)
        });
        let can_place=pts.iter().copied().find(|&pos|{
            let r=at(v.w,ty,pos);
            if self.reserved(r){return false}
            if let (Some(field),Some((&end,prior)))=(f,self.path.split_last()){
                if v.w.ids.get(v.roles()[2])==Some(&end.ty){
                    let extra=r.cells().chain(prior.iter().flat_map(|p|p.cells())).collect();
                    return access(v,field,end,&extra)==Some(true)
                }
            }
            true
        });
        if let Some(pos)=can_place{pts.clear();pts.push(pos);}
        else if !pts.is_empty(){self.reserve(vec![]);self.ready.clear();self.spots.clear();self.refresh=0;}
    }
    fn refinery(&self,v:&View,ty:u32,pts:&mut [Pos]){
        let mut fields=self.eligible(v,false);
        let house=v.h.self_;
        fields.sort_by_cached_key(|f|(covered(f,house),self.distance(f),-f.total));
        let mut selection=None;
        let empty=HashSet::new();
        let mut hugging=HashSet::new();
        for &f in &fields{
            for &p in pts.iter(){
                let r=at(v.w,ty,p);
                if near(r,f)&&access(v,f,r,&empty)==Some(true){hugging.insert(p);}
            }
            if !hugging.is_empty(){selection=Some(f);break}
        }
        let f=selection.or_else(||fields.into_iter().min_by_key(|f|(covered(f,house),self.ready.get(&key(f))!=Some(&Some(true)),self.distance(f),-f.total)));
        pts.sort_by_cached_key(|&p|{
            let r=at(v.w,ty,p);
            (!hugging.contains(&p),self.reserved(r),f.map_or(0,|f|f.distance(p,r.s)),self.spacing(r))
        });
    }
    fn scan_step(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        if let Some(scan)=&mut self.scan{
            if let Some(rx)=&scan.pending{
                match rx.try_recv(){
                    Ok(Ok(valid))=>{scan.allowed=valid;scan.pending=None;}
                    Ok(Err(e))=>{self.scan=None;return Err(e)}
                    Err(std::sync::mpsc::TryRecvError::Empty)=>return Ok(()),
                    Err(_)=>{self.scan=None;anyhow::bail!("building map was not returned")}
                }
            }
            if let Some((ty,pts))=scan.backlog.front(){
                let valid=query(v,io,*ty,pts.clone())?;
                scan.allowed.entry(*ty).or_default().extend(valid);
                scan.backlog.pop_front();
            }
            if scan.backlog.is_empty(){scan.done=Some(v.f);self.previous=self.scan.take()}
        }
        Ok(())
    }
    fn engine_map(&mut self,v:&View,keys:&[u32],io:&mut impl Engine)->Result<bool>{
        if self.scan.is_none()&&self.previous.as_ref().is_none_or(|s|s.needs_refresh(v.f,v.w.placement_map(),keys)){
            let mut s=FullScan{map:v.w.placement_map(),scores:v.w.seas.rank(v).areas,generation:self.generation,start:v.f,keys:keys.to_vec(),..Default::default()};
            if let Some(worker)=io.scan(){
                s.pending=Some(worker.submit(scan::Job{start:v.f,house:v.h.self_,seat:v.h.array_index,generation:self.generation,
                    types:keys.iter().map(|&k|(k,v.w.size(k))).collect(),terrain:v.w.ground.terrain.clone(),occupied:v.placement_cells().clone()})?);
            }else{
            let mut groups=HashMap::new();
            for &ty in keys{
                let size=v.w.size(ty);
                let points=scan::origins(&mut groups,&v.w.ground.terrain,v.placement_cells(),ty,size)?;
                s.allowed.entry(ty).or_default();
                for batch in points.chunks(900){s.backlog.push_back((ty,batch.to_vec()));}
            }
            }
            self.scan=Some(s);
        }
        let until=std::time::Instant::now()+std::time::Duration::from_millis(50);
        if self.previous.is_none(){
            if let Some(rx)=self.scan.as_ref().and_then(|s|s.pending.as_ref()){
                match rx.recv_timeout(until.saturating_duration_since(std::time::Instant::now())){
                    Ok(Ok(valid))=>{let mut s=self.scan.take().unwrap();s.allowed=valid;s.pending=None;s.done=Some(v.f);self.previous=Some(s)}
                    Ok(Err(e))=>{self.scan=None;return Err(e)}
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{},
                    Err(_)=>{self.scan=None;anyhow::bail!("building map disappeared")}
                }
            }else{
                while self.previous.is_none()&&self.scan.is_some()&&std::time::Instant::now()<until{self.scan_step(v,io)?;}
            }
        }
        if io.recording(){io.trace(json!({"event":"scan","seat":v.h.array_index,"f":v.f,"loaded":self.previous.as_ref().map(|s|(s.start,s.generation,s.done)),"generation":self.generation,"requested":keys}));}
        Ok(self.previous.as_ref().is_some_and(|s|s.covers(keys)))
    }
    // Keep a coarse failure separate from the final route verdict. An
    // unfinished or historical map cannot justify deferring an ore field.
    fn unknown_route(v:&View,io:&mut impl Engine,field:&Field,reason:&str){
        if io.recording(){
            io.trace(json!({"event":"chain_result","f":v.f,"seat":v.h.array_index,
                "ore":field.centroid,"status":"budget_exhausted","reason":reason}));
        }
    }
    fn route(&mut self,v:&View,ty:u32,candidates:&[Pos],field:&Field,io:&mut impl Engine)->Result<Option<Pos>>{
        let Some(&goal)=v.w.ids.get(v.roles()[2]).filter(|k|v.w.shapes.contains_key(*k))else{return Ok(None)};
        if candidates.is_empty()||!v.w.size(ty).base{return Ok(None)}
        let k=key(field);
        if self.before_first_refinery(v){
            if let Some(spots)=self.spots.get(&k).filter(|pts|!pts.is_empty()){
                let mut ranked=candidates.to_vec();
                ranked.sort_by_cached_key(|&pos|{let r=at(v.w,ty,pos);(self.reserved(r),field.distance(pos,r.s),self.spacing(r))});
                for p in ranked{
                    let first=at(v.w,ty,p);
                    let extra=first.cells().collect();
                    for &target in spots{
                        let end=at(v.w,goal,target);
                        if !end.overlaps(first)&&access(v,field,end,&extra)==Some(true){
                            self.reserve(vec![first,end]);return Ok(Some(p))
                        }
                    }
                }
                self.reserved=spots.iter().flat_map(|&p|at(v.w,goal,p).cells()).collect();
                return Ok(None)
            }
        }
        let goals=boundary(v,goal,field);
        let mut limited=false;
        let mut targets=vec![];
        let empty=HashSet::new();
        for p in query(v,io,goal,goals)?{
            match access(v,field,at(v.w,goal,p),&empty){
                Some(true)=>targets.push(p),None=>limited=true,_=>{}
            }
        }
        if targets.is_empty(){if !limited{self.delayed.insert(k,v.f+120);}return Ok(None)}
        let next=future(v);
        let mut keys=next.clone();keys.extend([ty,goal]);keys.sort_by_key(|k|&v.w.types[k].reg_id);keys.dedup();
        let mut spec_keys=keys.clone();
        spec_keys.extend(self.anchors.iter().map(|p|p.ty));
        spec_keys.sort_by_key(|k|&v.w.types[k].reg_id);spec_keys.dedup();
        let specs:Vec<_>=spec_keys.iter().map(|&k|(k,v.w.size(k))).collect();
        let mut full=false;
        for repair in 0..=4{
            let allowed=if full{self.previous.as_ref().map(|a|&a.allowed)}else{None};
            let grid=if full||v.w.ground.buildable.is_empty(){&v.w.ground.terrain}else{&v.w.ground.buildable};
            let options=Options{anchors:&self.anchors,blocked:v.placement_cells(),grid,allowed,forbidden:&self.forbidden,frame:v.f,
                specs:&specs,future:&next,current:ty,roots:candidates,goal,destinations:&targets,prefer_short:true,progress:true,budget:[2000,24,250000,20000]};
            let plan=chain::plan(options,|path|{
                let (&r,prior)=path.split_last().unwrap();
                let extra=prior.iter().flat_map(|p|p.cells()).collect();
                let evidence=access(v,field,r,&extra);
                limited|=evidence.is_none();
                evidence==Some(true)
            });
            if io.recording(){io.trace(json!({"event":"chain","f":v.f,"seat":v.h.array_index,"status":format!("{:?}",plan.status),"full":full,
                "repair":repair,"current":v.w.types[&ty].reg_id,"ore":field.centroid,"expanded":plan.expanded,"checked":plan.checked,"relaxed":plan.relaxed,
                "path":plan.path.iter().map(|p|(&v.w.types[&p.ty].reg_id,p.at)).collect::<Vec<_>>()}));}
            match plan.status{
                Status::Exhausted=>return Ok(None),
                Status::Unreachable=>{
                    if !full{
                        if !self.engine_map(v,&keys,io)?{
                            Self::unknown_route(v,io,field,"pending_engine_scan");
                            return Ok(None)
                        }
                        full=true;continue
                    }
                    if self.previous.as_ref().is_some_and(|s|s.current(v,self.generation,&keys)){
                        if !limited{self.delayed.insert(k,v.f+120);}
                    }else{
                        Self::unknown_route(v,io,field,"historical_engine_map");
                    }
                    return Ok(None)
                }
                _=>{}
            }
            let mut groups=Vec::<(u32,Vec<Pos>)>::new();
            for r in &plan.path{
                if let Some((_,cells))=groups.iter_mut().find(|x|x.0==r.ty){cells.push(r.at)}
                else{groups.push((r.ty,vec![r.at]))}
            }
            let mut invalid=false;
            let probes=groups.iter().map(|&(t,ref points)|{
                let mut cells=Vec::new();
                for &(x,y) in points{
                    for i in x-2..=x+2{for j in y-2..=y+2{
                        if valid(v,at(v.w,t,(i,j))){cells.push((i,j));}
                    }}
                }
                cells.sort_unstable();cells.dedup();
                (t,cells)
            }).collect::<Vec<_>>();
            let accepted=check_chain(io,v.h.self_,&probes)?;
            for (((t,points),(_,cells)),approved) in groups.into_iter().zip(probes).zip(accepted){
                invalid|=points.iter().any(|p|!approved.contains(p));
                for miss in cells.into_iter().filter(|p|!approved.contains(p)){
                    self.forbidden.insert((t,miss),v.f+120);
                }
            }
            if !invalid{
                let selected=(plan.status==Status::Found).then_some(plan.path[0].at);
                self.reserve(plan.path);
                return Ok(selected)
            }
            if repair==3&&!full{
                if !self.engine_map(v,&keys,io)?{
                    Self::unknown_route(v,io,field,"pending_engine_scan");
                    return Ok(None)
                }
                full=true;
            }
        }
        Ok(None)
    }
}

impl Layout{
    fn group_center(&self,v:&View,ty:u32,mode:Role,pts:&mut [Pos]){
        let mut center=(0.,0.);let mut n=0.;
        for b in v.own.iter().filter(|o|o.object_type==6){
            let s=v.w.placement_size(b.pointer_technotypeclass);
            let (x,y)=ground::raw(b);
            center.0+=x as f64/256.+(s.w-1) as f64/2.;center.1+=y as f64/256.+(s.h-1) as f64/2.;n+=1.;
        }
        if n==0.{return}
        let mut target=(center.0/n,center.1/n);
        if mode==Role::Guard{
            let mut sum=(0i64,0i64,0i64);
            for b in v.enemy.iter().filter(|o|o.object_type==6){
                let (x,y)=ground::raw(b);sum.0+=x as i64;sum.1+=y as i64;sum.2+=1;
            }
            if sum.2>0{target=(sum.0 as f64/256./sum.2 as f64,sum.1 as f64/256./sum.2 as f64);}
        }
        pts.sort_by_cached_key(|&pos|{
            let r=at(v.w,ty,pos);
            let dx=pos.0 as f64+(r.s.w-1) as f64/2.-target.0;
            let dy=pos.1 as f64+(r.s.h-1) as f64/2.-target.1;
            (self.reserved(r),(dx*dx+dy*dy).to_bits(),self.spacing(r))
        });
    }
    fn placement_mode<'a>(regular:Option<&'a str>,reserve:Option<&'a str>,held:bool)->Option<&'a str>{
        // BuildingPlacer checks the regular row before DefenseDirector
        // consults the held variant. An explicit Ini there bypasses both.
        if regular==Some("Ini"){return None}
        let mode=if held{reserve.or(regular)}else{regular.or(reserve)}?;
        match mode{"Ini"=>None,""=>Some("Front"),m=>Some(m)}
    }
    fn defense_mode<'a>(v:&View<'a>,id:&str,held:bool)->Option<&'a str>{
        let rows=v.defenses();
        let placement=|key:&&str|get(&v.books.cfg.defense,key,"Placement");
        let regular=rows.get(id).map(placement);
        if !held&&regular.is_some(){return Self::placement_mode(regular,None,false)}
        let reserve=format!("{id}*");
        Self::placement_mode(regular,rows.get(reserve.as_str()).map(placement),held)
    }
    fn needs_front(&self,mode:Option<&str>,target:bool,held:bool)->bool{
        match mode{
            None|Some("AntiAir"|"Wall"|"GrandCannon"|"AntiInfiltration")=>false,
            Some("FrontOrAntiAir")if !self.front_pressure=>false,
            Some(m)=>!(target&&(held||m=="AntiInfiltrationOrFront")),
        }
    }
    fn candidates(&mut self,v:&View,key_id:Token,held:bool,io:&mut impl Engine)->Result<Vec<Pos>>{
        let ty=key_id.2;
        let Some(meta)=v.w.shapes.get(&ty)else{return Ok(vec![])};
        let id=&v.w.types[&ty].reg_id;
        let spaced=id=="YAGRND"&&v.own.iter().any(|o|o.pointer_technotypeclass==ty);
        // A task can request its own sentry even when ordinary defense
        // purchases are disabled, or a MOD has no placement row for it.
        // Re-rank every attempt against the live tank, not a cached base site.
        let mode=if self.rush_target.is_some(){Some("AntiRush")}else{Self::defense_mode(v,id,held)};
        if mode.is_none()&&!spaced{
            if let Some((stamp,cells))=self.attempts.get(&key_id).and_then(|a|a.cached.as_ref()){
                if v.f.saturating_sub(*stamp)<90{return Ok(cells.clone())}
            }
        }
        let offered=self.frontier(v,ty);
        let mut pts=current(v,io,ty,offered)?;
        if let Some(attempt)=self.attempts.get(&key_id){
            pts.retain(|p|attempt.excluded.get(p).is_none_or(|&t|t<=v.f));
        }
        if id=="YAGRND"{
            pts.retain(|&p|(!spaced||self.grinders.contains(&p))&&open_sides(v,at(v.w,ty,p))>0);
        }
        let category=role(v.w,ty);
        if let Some(mode)=mode{
            self.defense_rank(v,ty,mode,held,&mut pts);
        }else{
            match category{
                Role::Extend=>{
                    let mut seen=HashSet::new();
                    loop{
                        let field=self.select(v);
                        if let Some(f)=field{
                            let k=key(f);
                            if seen.insert(k.clone()){
                                if let Some(pos)=self.route(v,ty,&pts,f,io)?{pts=vec![pos];break}
                                if self.delayed.get(&k).is_some_and(|&until|v.f<until){continue}
                            }
                        }
                        self.holding(v,ty,field,&mut pts);break
                    }
                }
                Role::Ore=>self.refinery(v,ty,&mut pts),
                Role::Naval=>self.naval_rank(v,ty,&mut pts),
                _=>self.group_center(v,ty,category,&mut pts),
            }
        }
        if id=="YAGRND"{pts.sort_by_cached_key(|&p|-open_sides(v,Rect::new(ty,meta.size,p)));}
        prefer_factory_gates(v,ty,&mut pts);
        prefer_outlets(v,ty,&mut pts);
        if io.recording(){io.trace(json!({"event":"placement","f":v.f,"seat":v.h.array_index,"reg":id,"type":ty,"product":key_id.1,
             "held":held,"mode":mode,"role":format!("{category:?}"),"sites":pts,"reserved":self.path.iter().map(|p|(&v.w.types[&p.ty].reg_id,p.at)).collect::<Vec<_>>()}));}
        self.attempts.entry(key_id).or_default().cached=Some((v.f,pts.clone()));
        Ok(pts)
    }
    fn reject(&mut self,token:Token,pos:Pos,frame:u32){
        let a=self.attempts.entry(token).or_default();
        a.rejected.insert(pos,frame+120);
        a.pending=None;a.offered=None;
        a.excluded.insert(pos,frame+120);
        if let Some((_,cache))=&mut a.cached{
            cache.retain(|&p|p!=pos);
            if cache.is_empty(){a.cached=None;}
        }
        self.forbidden.insert((token.2,pos),frame+120);
    }
    fn forget(&mut self,t:Token){
        self.attempts.remove(&t);
        if self.active.get(&t.2)==Some(&t){self.active.remove(&t.2);}
    }
    #[cfg(test)]
    pub(super) fn test_offered_product(&mut self,t:Token){self.active.insert(t.2,t);}
    pub(super) fn placing(&self,ptr:u32,uid:u32,tp:u32)->bool{
        self.flight.get(&tp).is_some_and(|&(key,_)|key==(ptr,uid,tp))
    }
    pub fn sent(&mut self,q:Order,_f:u32){
        if let Some(&t)=self.active.get(&q.target){
            let pos=(q.x/256,q.y/256);
            if let Some(a)=self.attempts.get_mut(&t){
                if a.batch.front()==Some(&pos){a.batch.pop_front();}
            }
            self.flight.insert(q.target,(t,pos));
        }
    }
    pub fn ack(&mut self,q:Order,f:u32,accepted:bool,still:Option<bool>){
        let Some(&(t,pos))=self.flight.get(&q.target)else{return};
        if pos!=(q.x/256,q.y/256){return}
        self.flight.remove(&q.target);
        let Some(a)=self.attempts.get_mut(&t)else{return};
        if a.offered!=Some(pos){return}
        if still==Some(false){self.forget(t);return}
        let now=f.max(a.checked);
        a.checked=now;
        a.offered=None;
        if accepted{a.pending=Some((now,pos));a.cached=None;a.batch.clear();}
        else if still==Some(true){self.reject(t,pos,now)}
        else{a.batch.clear();}
    }
    fn check(&mut self,token:Token,f:u32,reply:Option<(bool,u32)>)->Option<u32>{
        let (pending,current)=reply?;
        if !pending||current<f{self.forget(token);return None}
        Some(current)
    }
    fn can_rank(&self,token:Token,f:u32)->bool{
        !self.flight.contains_key(&token.2)&&self.attempts.get(&token).is_none_or(|a|
            a.last!=Some(f)&&a.pending.is_none_or(|(time,_)|f.saturating_sub(time)>=60))
    }
    fn begin(&mut self,owner:u32,token:Token,f:u32,io:&mut impl Engine)->Result<bool>{
        if !self.can_rank(token,f){return Ok(false)}
        let a=self.attempts.entry(token).or_default();
        // prepare() may invalidate a cached batch when the base changes.
        if !a.batch.is_empty(){return Ok(false)}
        let old=a.pending;
        a.last=Some(f);
        if old.is_some(){
            let reply=io.pending(owner,token)?;
            if self.check(token,f,reply).is_none(){return Ok(false)}
        }
        self.attempts.get_mut(&token).unwrap().page+=1;
        Ok(true)
    }
    fn ranked(&mut self,view:Option<&View>,token:Token,f:u32,reply:Option<(bool,u32)>,mut cells:Vec<Pos>){
        let Some(now)=self.check(token,f,reply)else{return};
        if let Some((_,old))=self.attempts[&token].pending{self.reject(token,old,now);}
        let a=self.attempts.get_mut(&token).unwrap();
        a.checked=now;
        let mut seen=HashSet::new();
        cells.retain(|p|seen.insert(*p)&&a.rejected.get(p).is_none_or(|&expiry|expiry<=now));
        cells.sort_by_key(|p|a.rejected.get(p).copied());
        if let Some(v)=view.filter(|v|v.w.shapes.get(&token.2).is_some_and(|m|m.naval)
            ||v.w.types.get(&token.2).is_some_and(|t|t.naval)){
            let seas=&v.w.seas;
            a.batch=yard_batch(&cells,&a.rejected,|p|{
                let r=at(v.w,token.2,p);
                seas.sea_at.get(&p).is_some_and(|&i|traps_ship(seas,v.placement_cells(),i,r))
            });
        }else{
            a.batch=cells.into_iter().take(8).collect();
        }
    }
    fn offer(&mut self,token:Token)->Option<Pos>{
        if self.flight.contains_key(&token.2){return None}
        let a=self.attempts.get_mut(&token)?;
        let &pt=a.batch.front()?;
        self.active.insert(token.2,token);
        a.offered=Some(pt);
        Some(pt)
    }
    fn issue(&mut self,v:&View,token:Token,held:bool,io:&mut impl Engine)->Result<Option<Order>>{
        if self.begin(v.h.self_,token,v.f,io)?{
            let cells=self.candidates(v,token,held,io)?;
            let reply=io.pending(v.h.self_,token)?;
            self.ranked(Some(v),token,v.f,reply,cells);
        }
        let Some(pt)=self.offer(token)else{return Ok(None)};
        Ok(Some(Order::factory(v.h.array_index,&v.w.types[&token.2],2).pos(pt.0*256,pt.1*256)))
    }
}
pub(crate) fn completed(state:&GameState,owner:u32,(ptr,uid,ty):Token)->bool{
    state.factories.iter().any(|f|f.owner==owner&&f.completed&&f.object==ptr)
        &&state.objects.iter().any(|o|o.pointer_self==ptr&&o.unique_id==uid&&o.pointer_technotypeclass==ty&&o.pointer_house==owner&&o.in_limbo)
}
impl Brain{
    // A coastal observer may reveal a shipyard site, but can never make it
    // legal. Use the placement owner's anchors and sea ranking for both.
    pub(crate) fn survey_yard(&self,s:&Snap,ty:u32,water:impl Fn(Pos)->bool)->Vec<Pos>{
        let Some(h)=s.s.houses.iter().find(|h|h.self_==self.ptr&&controlled(h))else{return vec![]};
        let v=View::build(s,h);
        let mut sites=self.layout.frontier(&v,ty);
        sites.retain(|&p|water(p));
        self.layout.naval_rank(&v,ty,&mut sites);
        sites
    }
    pub(crate) fn confirm_placement(&self,state:&GameState,ty:u32)->bool{
        self.layout.active.get(&ty).is_some_and(|&t|completed(state,self.ptr,t))
    }
    pub(crate) fn placement_feedback(&mut self,q:Order,f:u32,ok:bool,state:Option<&GameState>){
        let still=state.and_then(|s|self.layout.flight.get(&q.target).map(|&(t,_)|completed(s,self.ptr,t)));
        if let Some(&((ptr,uid,_),pos))=self.layout.flight.get(&q.target){
            if pos==(q.x/256,q.y/256){self.defenses.placed(q.target,(ptr,uid),ok);}
        }
        self.layout.ack(q,state.map_or(f,|s|s.current_frame.max(f)),ok,still);
    }
}
impl Brain{
    pub(super) fn placement(&mut self,v:&View,t:&Type,obj:&Object,p:&mut Plan){
        self.layout.front_pressure=v.facts.var("HomeLosingWithoutSensor")>0.;
        let key=(obj.pointer_self,obj.unique_id,t.pointer_self);
        if v.snap.troops.frame!=Some(v.f)&&self.layout.can_rank(key,v.f){
            let held=self.defenses.held==Some(t.pointer_self);
            let target=if held{self.defenses.release(t.pointer_self)}else{self.defenses.intruder()};
            let known=target.is_some_and(|k|task_book::lookup(v,k).is_some());
            p.placement_groups|=self.layout.needs_front(Layout::defense_mode(v,&t.reg_id,held),known,held);
        }
        p.buildings.push(key);
    }
    pub(crate) fn building_orders(&mut self,s:&Snap,p:&mut Plan,admitted:&[Order],io:&mut impl Engine)->Result<()>{
        if !self.settled{return Ok(())}
        let l=&mut self.layout;
        if p.buildings.is_empty() && l.sales.is_empty()&&l.leaving.is_empty()&&!p.orders.iter().chain(admitted).any(|q|q.op==5)&&l.last_frame<=s.s.current_frame&&l.map==s.w.placement_map()&&l.refresh>s.s.current_frame&&l.signature==s.w.buildings&&l.revision==s.w.spec_revision&&l.attempts.is_empty(){return Ok(())}
        let Some(h)=s.s.houses.iter().find(|h|h.self_==self.ptr&&controlled(h))else{return Ok(())};
        let v=View::build(s,h);
        l.prepare_orders(&v,p.orders.iter().chain(admitted));
        l.set_skip_first_refinery(self.active_books.omits_refineries(&v));
        if io.recording()&&!l.leaving.is_empty(){
            io.trace(json!({"event":"saleAnchors","seat":v.h.array_index,"f":v.f,
                "leaving":l.leaving,"remaining":l.anchors.iter().map(|r|(r.ty,r.at)).collect::<Vec<_>>(),
                "admitted":admitted.iter().filter(|q|q.op==5&&q.seat==v.h.array_index&&q.drain.is_none())
                    .map(|q|(q.actor,q.x as u32)).collect::<Vec<_>>(),
                "planned":p.orders.iter().chain(admitted).filter(|q|q.op==5&&q.seat==v.h.array_index&&q.drain.is_none())
                    .map(|q|(q.actor,q.x as u32)).collect::<Vec<_>>(),
                "pending":l.sales.keys().collect::<Vec<_>>(),"buildings":p.buildings}));
        }
        l.attempts.retain(|t,_|p.buildings.contains(t));
        l.active.retain(|_,t|l.attempts.contains_key(t));
        l.scan_step(&v,io)?;
        if l.anchors.is_empty()||v.w.ground.terrain.is_empty(){return Ok(())}
        l.readiness(&v,io)?;
        for key in std::mem::take(&mut p.buildings){
            let held=self.defenses.held==Some(key.2);
            l.rush_target=self.tasks.rush_target(&v,&v.w.types[&key.2].reg_id);
            l.defense_target=if held{self.defenses.release(key.2)}else{self.defenses.intruder()};
            if let Some(cmd)=l.issue(&v,key,held,io)?{
                if held{self.defenses.place_offered(key.2,(key.0,key.1));}
                p.orders.push(cmd);
            }
        }
        Ok(())
    }
}

// Build the same eight-entry submission window as a stable partition
// within each retry age. Once full, the rest cannot affect this tick.
fn yard_batch(cells:&[Pos],rejected:&HashMap<Pos,u32>,mut trapped:impl FnMut(Pos)->bool)->VecDeque<Pos>{
    let mut result=VecDeque::new();
    let mut fallback=Vec::new();
    for group in cells.chunk_by(|a,b|rejected.get(a)==rejected.get(b)){
        for &pos in group{
            if group.len()>1&&trapped(pos){
                if fallback.len()<8{fallback.push(pos);}
            }else{
                result.push_back(pos);
                if result.len()==8{return result}
            }
        }
        for pos in fallback.drain(..){
            result.push_back(pos);
            if result.len()==8{return result}
        }
    }
    result
}

// An engine-legal yard can split a launch cell off from the rest of the
// water. Only demote a proven split: the original foundation is one open
// patch, one side becomes an enclosed pocket no larger than that patch,
// and a different side still reaches more water. No whole-map flood.
fn traps_ship(seas:&sea::Seas,occupied:&HashSet<Pos>,area:usize,site:Rect)->bool{
    let (x,y)=site.at;
    let (r,b)=(site.right(),site.bottom());
    let inside=|(i,j):Pos|x<=i&&i<=r&&y<=j&&j<=b;
    let wet=|p:&Pos|seas.sea_at.get(p)==Some(&area)&&!occupied.contains(p);
    // One continuous ring (including the corners) cannot be severed.
    let ring=(x-1..=r+1).map(|i|(i,y-1))
        .chain((y..=b+1).map(|j|(r+1,j)))
        .chain((x-1..=r).rev().map(|i|(i,b+1)))
        .chain((y..=b).rev().map(|j|(x-1,j)));
    let mut prev=wet(&(x-1,y));
    let mut starts=ring.filter(|p|{
        let open=wet(p);
        let start=open&&!prev;
        prev=open;
        start
    }).peekable();
    let Some(first)=starts.next()else{return false};
    if starts.peek().is_none()||!site.cells().all(|p|seas.open_water.contains(&p)&&wet(&p)){return false}
    let limit=site.s.w as usize*site.s.h as usize;
    let (mut pocket,mut outside)=(false,false);
    let mut seen=HashSet::new();
    let mut todo=Vec::new();
    for start in std::iter::once(first).chain(starts){
        seen.clear();todo.clear();
        seen.insert(start);todo.push(start);
        let mut launch=false;
        let mut water=0;
        'search:while let Some((i,j))=todo.pop(){
            // A bridge can connect the two banks, but its deck cannot
            // stand in for usable launch water in the enclosed pocket.
            if seas.open_water.contains(&(i,j)){
                water+=1;
                if water>limit{break 'search}
                if (x-1..=r+1).contains(&i)&&(y-1..=b+1).contains(&j){launch=true;}
            }
            for (dx,dy) in DIR{
                let p=(i+dx,j+dy);
                if inside(p)||!wet(&p)||!seen.insert(p){continue}
                todo.push(p);
            }
        }
        if water>limit{outside=true}else if launch{pocket=true}
        if pocket&&outside{return true}
    }
    false
}

impl Layout{
    fn naval_rank(&self,v:&View,ty:u32,pts:&mut Vec<Pos>){
        let mut groups=HashMap::<usize,Vec<Pos>>::new();
        for p in pts.drain(..){
            if let Some(i)=v.w.seas.sea_for(at(v.w,ty,p)){groups.entry(i).or_default().push(p)}
        }
        let Some(i)=v.w.seas.rank(v).select(&groups.keys().copied().collect())else{return};
        *pts=groups.remove(&i).unwrap();
        let far=get(&v.w.cfg.nx,"BuildingPlacement","NavalPlacementMode").eq_ignore_ascii_case("FarthestSelf");
        pts.sort_by_cached_key(|&p|{
            let r=at(v.w,ty,p);
            let d=self.anchors.iter().map(|a|{let (x,y)=r.delta(*a);x*x+y*y}).min().unwrap_or(0);
            (if far{-d}else{d},p)
        });
    }
}

impl Layout {
    fn defense_rank(&self,v:&View,ty:u32,mode:&str,held:bool,pts:&mut Vec<Pos>){
        use ground::{gap,raw,mid};
        pts.sort_unstable();
        let name=v.w.types[&ty].reg_id.as_str();
        if let Some(t)=self.rush_target.and_then(|k|task_book::lookup(v,k)){
            pts.sort_by_cached_key(|&p|(gap(mid(p),raw(t)).to_bits(),p));
            return
        }
        if mode=="Wall"{pts.retain(|p|self.walls.contains(p));return}
        let mode=if mode=="FrontOrAntiAir"{if self.front_pressure{"Front"}else{"AntiAir"}}else{mode};
        let rules=&v.w.cfg.rules;
        let range=|slot:&str|number(get(rules,get(rules,name,slot),"Range"));
        let mut radius=if name=="YAGGUN"{range("Weapon2")}else{
            ["Primary","Secondary","ElitePrimary","EliteSecondary"].into_iter().map(range).fold(0.,f64::max)};
        let buildings=v.own.iter().copied().filter(|o|o.object_type==6).collect::<Vec<_>>();
        let s=v.w.size(ty);
        if mode=="GrandCannon"{
            let mut fronts=fronts::Approach::default();
            let mut blind=0.;
            if yes(get(&v.books.cfg.tactical,"Maneuver","DirectionCannons")){
                let goals=buildings.iter().copied().filter(|o|!defense(&v.w.types[&o.pointer_technotypeclass])).collect();
                let origins=v.enemy.iter().copied().filter(|o|o.object_type==6).collect();
                fronts=fronts::Map::land(v,false).geometry(v,goals,origins);
                blind=number(get(rules,get(rules,name,"Primary"),"MinimumRange"));
            }
            let guns=buildings.iter().filter(|b|v.w.name(b)=="GTGCAN").map(|b|raw(b)).collect::<Vec<_>>();
            let mut core=buildings.iter().filter(|b|v.w.name(b)=="GACNST").map(|b|raw(b)).collect::<Vec<_>>();
            if core.is_empty(){core.extend(buildings.iter().map(|b|raw(b)))}
            let enemies=v.enemy.iter().map(|o|point(o)).collect::<Vec<_>>();
            cannon_sites(pts,s,radius,blind,&v.w.ground,&core,&guns,&enemies,&fronts.fronts);
            return
        }
        if mode=="AntiAir"{
            if name=="GAGAP"{radius=get(rules,name,"GapRadiusInCells").parse().unwrap_or(10.)}
            let existing=buildings.iter().filter(|b|v.w.name(b)==name).map(|a|raw(a)).collect::<Vec<_>>();
            let assets=buildings.iter().filter(|b|v.w.name(b)!=name).map(|b|(raw(b),i64::from(v.w.price(b))));
            anti_air_sites(pts,s,radius,&existing,assets);
            return
        }
        let nearest=|o:&&Object|buildings.iter().map(|b|gap(raw(o),raw(b)).to_bits()).min().unwrap_or(u64::MAX);
        let target=if held||mode=="AntiInfiltrationOrFront"{
            self.defense_target.and_then(|k|task_book::lookup(v,k))
        }else{None};
        if let Some(t)=target{
            if name=="YAGGUN"{radius=range("Weapon1")}
            let c4=yes(get(rules,v.w.name(t),"C4"));
            pts.retain(|&p|gap(mid(p),raw(t))<=radius);
            pts.sort_by_cached_key(|&p|{let d=gap(mid(p),raw(t));((if c4{(d-2.).abs()}else{d}).to_bits(),p)});
        }else if mode=="AntiInfiltration"{pts.clear()}
        else if !buildings.is_empty(){
            // The director iterates recognized members of enemy groups.
            // Equal distances keep group order. An unknown domain has no group.
            let visible:HashMap<_,_>=v.enemy.iter().map(|&o|(o.pointer_self,o)).collect();
            let grouped=v.snap.troops.list.iter().flat_map(|g|&g.members)
                .filter_map(|p|visible.get(p).copied());
            if let Some(t)=grouped.min_by_key(nearest){
                pts.sort_by_cached_key(|&p|(gap((p.0*256,p.1*256),raw(t)).to_bits(),p))
            }
        }
    }
}

// Same-type towers mark coverage but never create more demand for themselves.
// Double the units of value to apply the half-price rule once, without rounding.
fn anti_air_sites(pts:&mut [Pos],s:Size,radius:f64,existing:&[Pos],assets:impl Iterator<Item=(Pos,i64)>){
    use std::cmp::Reverse;
    let distance=|(x,y):Pos,(u,v):Pos| (i64::from(x)-i64::from(u)).pow(2)+(i64::from(y)-i64::from(v)).pow(2);
    let in_range=|a,b| distance(a,b) as f64 <= (radius*256.).powi(2);
    let values=assets.map(|(b,cost)|{
        (b,if existing.iter().any(|&a|in_range(a,b)){cost}else{2*cost})
    }).collect::<Vec<_>>();
    pts.sort_by_cached_key(|&p|{
        let center=(p.0*256+s.w*128,p.1*256+s.h*128);
        let value=values.iter().filter(|(q,_)|in_range(center,*q)).map(|x|x.1).sum::<i64>();
        let nearest=existing.iter().map(|&a|distance(center,a)).min().unwrap_or(0);
        (Reverse(value),Reverse(nearest),p)
    });
}

fn cannon_sites(pts:&mut Vec<Pos>,s:Size,radius:f64,blind:f64,g:&ground::Ground,core:&[Pos],guns:&[Pos],enemies:&[Pos],fronts:&[fronts::Front]){
    if g.passable.is_empty()||core.is_empty(){pts.sort_unstable();return}
    let mut near=HashSet::new();
    for &(x,y) in enemies{for p in [(x,y),(x-2,y),(x+2,y),(x,y-2),(x,y+2)]{
        if let Some(id)=g.geo.component(p){near.insert(id);}
    }}
    let radius=radius.max(1.);
    let (dx,dy)=((s.w-1) as f64*0.5,(s.h-1) as f64*0.5);
    let covers=|x:f64,y:f64,p:Pos|{
        let q=(p.0 as f64-x).powi(2)+(p.1 as f64-y).powi(2);
        q>=blind*blind&&q<=radius*radius
    };
    let gaps=fronts.iter().filter_map(|f|{
        let cells=f.samples.iter().copied().filter(|&p|!guns.iter().any(|&(a,b)|covers((a/256) as f64+dx,(b/256) as f64+dy,p))).collect::<Vec<_>>();
        (!cells.is_empty()).then_some((cells,f.samples.len()))
    }).collect::<Vec<_>>();
    let mut rows=HashMap::<i32,Vec<i32>>::new();
    for &(x,y) in &g.passable{
        if near.is_empty()||g.geo.component((x,y)).is_some_and(|id|near.contains(&id)){rows.entry(y).or_default().push(x)}
    }
    for xs in rows.values_mut(){xs.sort_unstable()}
    let spans=((dy-radius).ceil() as i32..=(dy+radius).floor() as i32).map(|y|{
        let half=(radius*radius-(y as f64-dy).powi(2)).max(0.).sqrt();
        (y,(dx-half).ceil() as i32,(dx+half).floor() as i32)
    }).collect::<Vec<_>>();
    let mut ranked=Vec::new();
    for &(a,b) in pts.iter(){
        let (x,y)=(a as f64+dx,b as f64+dy);
        let center=((x*256.) as i32+128,(y*256.) as i32+128);
        let space=guns.iter().map(|&p|ground::gap(center,p)).min_by(f64::total_cmp).unwrap_or(radius-3.5);
        if space<=s.w.max(s.h) as f64+0.5{continue}
        let coverage=spans.iter().filter_map(|&(row,lo,hi)|rows.get(&(b+row)).map(|line|
            line.partition_point(|&i|i<=a+hi)-line.partition_point(|&i|i<a+lo))).sum::<usize>();
        let edge=core.iter().map(|&p|ground::gap(center,p)).fold(radius,f64::min);
        let mut added=0;let mut gain=0.;
        for (cells,total) in &gaps{
            let old=total-cells.len();
            let hits=cells.iter().filter(|&&p|covers(x,y,p)).count();
            added+=i32::from(2*old<*total&&*total<=2*(old+hits));
            gain+=hits as f64 / *total as f64;
        }
        let normal=-(coverage as f64)-4.*edge+12.*(space-(radius-3.5)).abs();
        ranked.push((-added,-(gain*1e6).round_ties_even() as i64,normal,(a,b)));
    }
    ranked.sort_by(|a,b|a.partial_cmp(b).unwrap());
    *pts=ranked.into_iter().map(|r|r.3).collect();
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn board24_grand_cannon_touch_and_land(){
        let Some((mut w,_))=crate::brain::directions::tests::replay_setup()else{return};
        let mut sites=vec![(2,2),(14,14),(29,20)];
        w.ground.passable=(0..30).flat_map(|x|(0..50).map(move|y|(x,y))).collect();
        cannon_sites(&mut sites,Size{w:2,h:2,base:false,adj:1},15.,0.,&w.ground,
                     &[(768,768)],&[(768,768)],&[],&[]);
        assert_eq!(sites,[(14,14),(29,20)]);
    }
    #[test]
    fn wait_for_feedback_and_expire_per_position(){
        let mut state=Layout::default();let token=(51,73,11);
        state.active.insert(11,token);
        let q=Order{op:2,target:11,x:256,y:512,..Default::default()};
        state.attempts.insert(token,Attempt{offered:Some((1,2)),..Default::default()});
        state.sent(q,100);
        assert!(state.flight.contains_key(&11));assert!(state.attempts[&token].pending.is_none());
        state.ack(Order{x:512,..q},165,true,Some(true));
        assert!(state.flight.contains_key(&11));
        state.ack(q,199,true,Some(true));
        assert!(!state.flight.contains_key(&11));
        assert_eq!(state.attempts[&token].pending,Some((199,(1,2))));
        state.reject(token,(1,2),259);
        assert!(state.attempts[&token].pending.is_none());
        assert_eq!(state.forbidden[&(11,(1,2))],379);
        assert_eq!(state.attempts[&token].rejected[&(1,2)],379);
        state.attempts.entry((51,74,11)).or_default();
        assert!(state.attempts[&(51,74,11)].rejected.is_empty());
    }
    #[test]
    fn correct_factory_retry_count_and_cached_suffix(){
        let mut state=Layout::default();
        let token=(42,1,70);
        state.active.insert(70,token);
        let pts=(1..=9).map(|n|(n,n+1)).collect::<Vec<Pos>>();
        state.attempts.entry(token).or_default().cached=Some((1,pts.clone()));
        for (x,y) in pts.iter().take(8).copied(){
            let q=Order{op:2,target:70,x:x*256,y:y*256,..Default::default()};
            state.attempts.get_mut(&token).unwrap().offered=Some((x,y));
            state.sent(q,10);
            state.ack(q,12,false,Some(true));
        }
        let a=&state.attempts[&token];assert_eq!(a.cached,Some((1,vec![(9,10)])));assert_eq!(a.rejected.len(),8);
        assert_eq!(a.checked,12);assert!(a.batch.is_empty());
        state.reject(token,(9,10),13);
        assert!(state.attempts[&token].cached.is_none());
    }
    #[test]
    fn access_is_three_valued(){
        let mut f=Field{cells:vec![(99,99)],..Default::default()};
        let s=Size{w:3,h:2,base:true,adj:2};
        let all=(0..=100).flat_map(|x|(0..=100).map(move|y|(x,y))).collect();
        let no=HashSet::new();
        assert_eq!(f.access((1,1),s,&all,&no,&no),None);
        let blocked=(0..=100).map(|y|(5,y)).collect();
        assert_eq!(f.access((1,1),s,&all,&blocked,&no),Some(false));
        f.cells=vec![(4,1)];
        assert_eq!(f.access((1,1),s,&all,&blocked,&no),Some(true));
        assert_eq!(f.access((1,1),s,&all,&blocked,&[(4,1)].into()),Some(false));
    }
}

#[cfg(test)]
#[path="placement_tests.rs"]
mod scenarios;

#[cfg(test)]
impl Layout{
    pub(super) fn map24_probe(&mut self,v:&View,step:usize,changed:bool){
        let generation=self.generation;
        self.prepare(v);
        assert_eq!(self.map,v.w.placement_map());
        if step>0{
            assert_eq!(self.generation,generation+u64::from(changed));
            assert!(self.scan.is_some());
            let prior=self.previous.as_ref().unwrap();
            assert_eq!(prior.map==v.w.placement_map(),!changed);
            if changed{
                assert!(!prior.current(v,self.generation,&[]));
                assert!(prior.needs_refresh(v.f,v.w.placement_map(),&[]));
                assert!(self.reserved.is_empty());
            }
            assert!(!self.forbidden.is_empty()&&!self.delayed.is_empty());
        }
        self.previous=Some(FullScan{map:self.map,done:Some(v.f),..Default::default()});
        self.scan=Some(FullScan{map:self.map,..Default::default()});
        self.reserved.insert((2,2));
        self.forbidden.insert((1,(1,1)),u32::MAX);
        self.delayed.insert(vec![(1,1)],u32::MAX);
    }
}

#[cfg(test)]
mod grouped_checks{
    use super::*;
    #[derive(Default)]
    struct Recorded{
        expected:Vec<PlaceQuery>,answers:Vec<PlaceQuery>,alter:usize,
    }
    impl Engine for Recorded{
        fn place(&mut self,_:PlaceQuery)->Result<PlaceQuery>{unreachable!()}
        fn probe(&mut self,_:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>{unreachable!()}
        fn terrain_batch(&mut self,q:Vec<PlaceQuery>)->Result<Vec<PlaceQuery>>{
            assert_eq!(q,self.expected);
            let mut answers=self.answers.clone();
            match self.alter{
                1=>{answers.pop();},2=>answers[0].terrain_only=false,
                3=>answers[0].house_class+=1,4=>answers[0].type_class+=1,
                5=>answers[0].coordinates.push(xy((900000,500))),
                6=>answers[0].coordinates.push(xy((256*921,0))),
                7=>answers.swap(0,1),_=>{}
            }
            Ok(answers)
        }
    }
    fn request(ty:u32,cells:&[Pos])->PlaceQuery{
        PlaceQuery{house_class:15,type_class:ty,terrain_only:true,
            coordinates:cells.iter().map(|&(x,y)|xy((256*x,256*y))).collect()}
    }
    #[test]
    fn layout24_reject_stale_or_incomplete_chain_reply(){
        let a=(0..1100).map(|n|(n,0)).collect::<Vec<_>>();
        let checks=[(7,a.clone()),(8,vec![]),(9,vec![(5,6)])];
        let mut io=Recorded{expected:vec![request(7,&a[..900]),request(7,&a[900..]),request(9,&[(5,6)])],
            answers:vec![request(7,&[(0,0),(812,0)]),request(7,&[(921,0)]),request(9,&[])],..Default::default()};
        assert_eq!(check_chain(&mut io,15,&checks).unwrap(),vec![HashSet::from([(0,0),(812,0),(921,0)]),HashSet::new(),HashSet::new()]);
        for fail in 1..=7{
            io.alter=fail;
            assert!(check_chain(&mut io,15,&checks).is_err(),"failure {fail}");
        }
        assert_eq!(check_chain(&mut io,15,&[(9,vec![])]).unwrap(),vec![HashSet::new()]);
    }
    #[test]
    fn layout24_replay_probes_from_old_serial_sessions(){
        use std::io::BufRead;
        let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
        let root=std::path::PathBuf::from(root).join("rooms");
        let (mut calls,mut cells,mut valid,mut batches)=(0,0,0,0);
        for room in ["dev24c-rich58","map24a-rich58","map24a-valley58","map24a-water58","map24a-mixed58"]{
            let file=std::fs::File::open(root.join(room).join("expansion.jsonl")).unwrap();
            let mut pending=vec![];let mut play=Recorded::default();
            let mut key=None;
            let mut flush=|io:&mut Recorded,p:&mut Vec<(u32,Vec<Pos>)>|{
                if p.is_empty(){return}
                let accepted=check_chain(io,15,p).unwrap();
                for (i,answer)in io.answers.iter().enumerate(){
                    let actual=answer.coordinates.iter().map(|q|(q.x/256,q.y/256)).collect::<HashSet<_>>();
                    assert_eq!(&actual,&accepted[i]);valid+=actual.len();
                }
                calls+=io.expected.len();cells+=p.iter().map(|(_,q)|q.len()).sum::<usize>();batches+=1;
                *io=Recorded::default();p.clear();
            };
            for raw in std::io::BufReader::new(file).lines(){
                let r:serde_json::Value=serde_json::from_str(&raw.unwrap()).unwrap();
                let k=(r["f"].as_i64(),r["seat"].as_i64());
                if key!=Some(k)||r["event"]!="layoutTerrain"{flush(&mut play,&mut pending);}
                key=Some(k);
                if r["event"]!="layoutTerrain"{continue}
                let id=r["type"].as_u64().unwrap()as u32;
                let input:Vec<Pos>=serde_json::from_value(r["input"].clone()).unwrap();
                let legal:Vec<Pos>=serde_json::from_value(r["legal"].clone()).unwrap();
                assert!(input.windows(2).all(|w|w[0]<w[1]));
                play.expected.push(request(id,&input));play.answers.push(request(id,&legal));
                pending.push((id,input));
            }
            flush(&mut play,&mut pending);
        }
        assert!(batches>0&&calls>batches&&cells>valid&&valid>0);
        eprintln!("layout24 replay {batches} runs {calls} probes {cells} coordinates {valid} valid");
    }
}
