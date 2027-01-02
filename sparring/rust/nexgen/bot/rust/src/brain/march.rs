use super::*;
use super::super::{ground::raw,road::cell,fire::Exposure,situation::cells as distance_cells};
use std::{cmp::Reverse,collections::{BinaryHeap,VecDeque}};
type Zone=(Pos,f64);
use super::super::jump;
// The source must use the same signed cell grid as each direct sample,
// the route goal and the distance-field cache key.
fn source_cell(o:&Object)->Pos{cell(raw(o))}
pub(super) fn open(v:&View,p:Pos)->bool{
    v.w.nav.idx.get(&p).is_some_and(|&i|v.w.ground.land[i as usize])&&!v.snap.footprint().contains(&p)
}
pub(super) fn domain(v:&View,o:&Object)->i32{
    let z=v.w.catalog.get(v.w.name(o),"MovementZone");
    if z.contains("Amphibious")||z=="Hover"{4}else{o.movement_domain}
}
pub(super) fn allowed(v:&View,p:Pos,k:i32)->bool{
    let Some(&i)=v.w.nav.idx.get(&p)else{return false};let i=i as usize;
    if k==3{return true}
    !v.snap.footprint().contains(&p)&&match k{1=>v.w.ground.land[i],2=>v.w.nav.water[i],_=>v.w.ground.land[i]||v.w.nav.water[i]}
}
pub(super) fn infantry(v:&View,o:&Object,k:i32)->bool{
    let p=source_cell(o);
    k==1&&o.object_type==15&&live(o)&&!o.on_bridge&&!v.snap.footprint().contains(&p)&&v.w.nav.idx.get(&p).is_some_and(|&i|!v.w.ground.land[i as usize])
}
pub(super) fn start(v:&View,o:&Object)->bool{
    let k=domain(v,o);let p=source_cell(o);
    allowed(v,p,k)||infantry(v,o,k)||(k!=3&&v.w.nav.idx.contains_key(&p)&&can_exit(v,o))
}
#[inline]
pub(super) fn neighbors(w:&World,i:usize,k:i32,subcell:bool)->&[(usize,f64)]{
    let g=&w.ground;
    if subcell{return &g.infantry[i]}
    match k{2=>&g.maritime[i],3=>&g.flight[i],4=>&g.hover[i],_=>&g.edges[i]}
}
pub(super) fn on_own_foundation(v:&View,o:&Object)->bool{
    if o.object_type!=15||o.transporter!=0||o.on_bridge||!live(o)||o.pointer_house!=v.h.self_{return false}
    let here=source_cell(o);
    v.snap.footprint().contains(&here)&&v.own.iter().any(|&b|{
        if b.object_type!=6||!live(b)||b.pointer_house!=o.pointer_house{return false}
        let org=point(b);
        v.w.shapes.get(&b.pointer_technotypeclass).is_some_and(|s|
            s.body.contains(&(here.0-org.0,here.1-org.1)))
    })
}
// A soldier may already stand on a building. Permit only its first step
// off the foundation, with the usual terrain edges and intermediate cells.
pub(super) fn foundation_exit(v:&View,o:&Object,goal:Pos)->bool{
    let from=source_cell(o);let to=cell(goal);
    from!=to&&from.0.abs_diff(to.0)<=1&&from.1.abs_diff(to.1)<=1&&
        on_own_foundation(v,o)&&open(v,to)&&walk_direct(v,o,(goal.0 as f64,goal.1 as f64),None)
}
// A task infantryman can be pushed onto the edge of another factory
// while walking. Only the occupied origin may be exceptional. Require
// a live allied footprint and a normal terrain edge to an open cell.
pub(super) fn task_foundation(v:&View,o:&Object)->Option<(u32,u32)>{
    if o.object_type!=15||o.pointer_house!=v.h.self_||!live(o)||o.transporter!=0||
        o.on_bridge||o.immobilized||o.deployed||o.deploying||o.undeploying||domain(v,o)!=1{return None}
    let p=source_cell(o);
    if !v.snap.footprint().contains(&p){return None}
    v.snap.s.objects.iter().find(|b|{
        if b.object_type!=6||!live(b){return false}
        let q=point(b);
        if !v.w.shapes.get(&b.pointer_technotypeclass).is_some_and(|s|s.body.contains(&(p.0-q.0,p.1-q.1))){return false}
        b.pointer_house==v.h.self_||v.snap.s.houses.iter().any(|h|h.self_==b.pointer_house&&!h.defeated&&
            !matches!(h.name.as_str(),"Neutral"|"Special")&&!matches!(h.faction.as_str(),"Neutral"|"Special")&&
            (0..24).contains(&h.array_index)&&(0..24).contains(&v.h.array_index)&&
            v.h.allies_mask&(1<<h.array_index)!=0&&h.allies_mask&(1<<v.h.array_index)!=0)
    }).map(|b|(b.pointer_self,b.unique_id))
}
pub(super) fn task_edge(v:&View,o:&Object,goal:Pos)->bool{
    let from=source_cell(o);let to=cell(goal);
    from!=to&&from.0.abs_diff(to.0)<=1&&from.1.abs_diff(to.1)<=1&&
        open(v,to)&&walk_direct(v,o,(goal.0 as f64,goal.1 as f64),None)
}
pub(super) fn direct_to(v:&View,o:&Object,end:Vector,blocked:Option<&HashSet<Pos>>)->bool{
    start(v,o)&&walk_direct(v,o,end,blocked)
}
fn walk_direct(v:&View,o:&Object,end:Vector,blocked:Option<&HashSet<Pos>>)->bool{
    let a=raw(o);
    walk_from(v,o,(a.0 as f64,a.1 as f64),end,cell(a),blocked)
}
// Keep fractional approach points until each sample is converted to a
// map cell. The unit holds the corresponding integer native position.
fn walk_from(v:&View,o:&Object,a:Vector,end:Vector,start_cell:Pos,blocked:Option<&HashSet<Pos>>)->bool{
walk_segment(v,o,a,end,start_cell,blocked,|p|v.snap.footprint().contains(&p))
}
// Only the product stalled in this live factory may use its private
// straight exit. Keep the terrain graph and the shared obstacle mask.
pub(super) fn factory_exit(v:&View,o:&Object,goal:Pos,facility:Option<(Ptr,u32)>)->bool{
    let Some((building,id))=facility else{return false};
    let Some(&b)=v.snap.index.get(&building)else{return false};
    let k=domain(v,o);
    if o.object_type!=1||!matches!(k,1|4)||o.is_harvester||!live(o)||o.on_bridge||
        o.immobilized||o.transporter!=0||o.deployed||o.deploying||o.undeploying||
        o.mind_controlled||o.parasite_eating_me!=0||o.coordinates.is_none()||o.first_radio_link!=0||
        !v.snap.s.houses.iter().any(|h|h.self_==o.pointer_house&&!h.defeated&&!h.current_player&&!h.is_human_player)||
        !allowed(v,cell(goal),k)||b.object_type!=6||!live(b)||b.pointer_house!=o.pointer_house||
        id==0||b.unique_id!=id||!v.w.catalog.get(v.w.name(b),"Factory").eq_ignore_ascii_case("UnitType"){return false}
    service_prefix(v,o,goal,b)
}

// A fully enclosed dock cannot use even the first free neighbor. Only
// this idle vehicle may leave the live refinery that a loaded miner needs.
pub(super) fn refinery_departure(v:&View,o:&Object,goal:Pos)->Option<(Ptr,u32)>{
    if o.object_type!=1||o.pointer_house!=v.h.self_||v.h.current_player||v.h.is_human_player||
        v.h.defeated||!(0..24).contains(&v.h.array_index)||o.pointer_self==0||o.unique_id==0||
        !v.snap.index.get(&o.pointer_self).is_some_and(|&t|std::ptr::eq(o,t))||
        !live(o)||o.is_harvester||o.on_bridge||o.immobilized||o.transporter!=0||o.deployed||
        o.deploying||o.undeploying||o.mind_controlled||o.parasite_eating_me!=0||o.coordinates.is_none()||
        o.first_radio_link!=0||o.speed_percentage!=0.||!matches!(o.current_mission,0|5)||
        o.target_object!=0||o.destination.is_some_and(|p|p.x!=0||p.y!=0)||
        crate::brain::fire::order_locked(v.snap,o)||v.snap.crews.contains_key(&o.pointer_self){return None}
    let k=domain(v,o);let at=source_cell(o);
    if !matches!(k,1|4)||!allowed(v,cell(goal),k)||gap(raw(o),goal)>16.{return None}
    let b=*v.own.iter().find(|&&b|b.object_type==6&&b.pointer_house==o.pointer_house&&live(b)&&
        b.pointer_self!=0&&b.unique_id!=0&&point(b)==(at.0-3,at.1-1)&&
        yes(v.w.catalog.get(v.w.name(b),"Refinery")))?;
    if !v.own.iter().any(|&m|m.pointer_house==b.pointer_house&&m.is_harvester&&live(m)&&!m.unloading&&
        m.first_radio_link==b.pointer_self&&m.stored_resource_units>0.){return None}
    service_prefix(v,o,goal,b).then_some((b.pointer_self,b.unique_id))
}

pub(super) fn service_prefix(v:&View,o:&Object,goal:Pos,b:&Object)->bool{
    let Some(shape)=v.w.shapes.get(&b.pointer_technotypeclass)else{return false};
    let from=source_cell(o);let origin=point(b);let mask=v.snap.footprint();
    if !mask.contains(&from)||!shape.body.contains(&(from.0-origin.0,from.1-origin.1)){return false}
    let here=raw(o);let mut inside=true;
    walk_segment(v,o,(here.0 as f64,here.1 as f64),(goal.0 as f64,goal.1 as f64),from,None,|p|{
        inside=inside&&shape.body.contains(&(p.0-origin.0,p.1-origin.1));
        !inside&&mask.contains(&p)
    })&&!inside
}
fn walk_segment(v:&View,o:&Object,a:Vector,end:Vector,start_cell:Pos,blocked:Option<&HashSet<Pos>>,mut occupied:impl FnMut(Pos)->bool)->bool{
    if blocked.is_some_and(|s|s.contains(&start_cell)){return false}
    let dx=end.0-a.0;let dy=end.1-a.1;
    let n=(distance_cells(end,a)*3.).ceil().max(1.)as usize;
    // Approach uses floor(x / CELL) for its initial sample. The first
    // edges still originate at int(x) // CELL, just as in route distance.
    let origin=source_cell(o);
    let Some(&idx)=v.w.nav.idx.get(&origin)else{return false};
    let kind=domain(v,o);let foot=infantry(v,o,kind);
    let first=if start_cell==origin{idx as usize}else{
        v.w.nav.idx.get(&start_cell).map_or(usize::MAX,|&k|k as usize)
    };
    let mut previous=first;
    for i in 1..=n{
        let p=cell(((a.0+dx*i as f64/n as f64)as i32,(a.1+dy*i as f64/n as f64)as i32));
        let Some(&j)=v.w.nav.idx.get(&p)else{return false};let j=j as usize;
        if j==previous{continue}
        let source=if previous==first{idx as usize}else{previous};
        if blocked.is_some_and(|s|s.contains(&p))||(kind!=3&&occupied(p))||!neighbors(v.w,source,kind,foot&&previous==first).iter().any(|&(k,_)|k==j){return false}
        previous=j;
    }
    true
}
pub(super) fn direct(v:&View,o:&Object,goal:Pos,blocked:&HashSet<Pos>)->bool{
    direct_to(v,o,(goal.0 as f64,goal.1 as f64),Some(blocked))
}
pub(super) fn distance(v:&View,o:&Object,goal:Pos,radius:f64,max:f64)->f64{
    vector_distance(v,o,(goal.0 as f64,goal.1 as f64),radius,max)
}
pub(super) fn vector_distance(v:&View,o:&Object,goal:Vector,radius:f64,max:f64)->f64{
    let a=raw(o);
    distance_from(v,o,(a.0 as f64,a.1 as f64),goal,radius,max)
}
pub(super) fn distance_from(v:&View,o:&Object,from:Vector,goal:Vector,radius:f64,max:f64)->f64{
    let inf=f64::INFINITY;
    let length=distance_cells(goal,from);
    if (length-radius-2.).max(0.)>max{return inf}
    if o.movement_domain==3{return length}
    if !start(v,o){return inf}
    // Preserve the reference projection order at exact cell boundaries.
    let scale=length*256.;
    let end=if radius==0.||scale<1.{goal}else{
        let r=radius.min(length);
        (goal.0+(from.0-goal.0)/scale*r*256.,goal.1+(from.1-goal.1)/scale*r*256.)
    };
    if walk_from(v,o,from,end,source_cell(o),None){
        let remaining=(length-radius).max(0.);
        return if remaining<=max{remaining}else{inf}
    }
    let end=cell((goal.0 as i32,goal.1 as i32));
    let goals=disk(v,o,end,radius);
    // A scalar distance does not require settling every tie for a goal
    // coordinate. The ordered field still settles ambiguous closest cells.
    if domain(v,o)==1 {
        if let Ok(cost) = jump::distance(v,raw(o),&goals,max) { return cost }
    }
    nearest_indices(v,o,&goals,max).map_or(inf,|x|x.0)
}
// Index the same Dijkstra labels by navigation cell. Allocate only the
// pages visited by this source. Final labels have their own bit per cell,
// so all distances (including zero and exact ties) keep their f64 bits.
const PAGE:usize=128;
struct Labels{
    values:[f64;PAGE],
    settled:[u64;PAGE/64],
}
// Dijkstra settles nondecreasing distances. Adding a fixed nonnegative
// edge cost preserves that order, even with the original f64 rounding.
// Merge the two common FIFO streams with a heap for other links (tunnels).
#[derive(Default)]
struct Frontier {
    straight: VecDeque<(u64, usize)>,
    diagonal: VecDeque<(u64, usize)>,
    other: BinaryHeap<Reverse<(u64, usize)>>,
}
impl Frontier {
    #[inline]
    fn push(&mut self, step: f64, cost: f64, cell: usize) {
        let item = (cost.to_bits(), cell);
        if step == 1. {
            self.straight.push_back(item);
        } else if step == std::f64::consts::SQRT_2 {
            self.diagonal.push_back(item);
        } else {
            self.other.push(Reverse(item));
        }
    }
    #[inline]
    fn pop_through(&mut self, limit: f64) -> Option<(f64, usize)> {
        let axis = self.straight.front().map_or(u64::MAX, |x| x.0);
        let diag = self.diagonal.front().map_or(u64::MAX, |x| x.0);
        let link = self.other.peek().map_or(u64::MAX, |Reverse(x)| x.0);
        let first = axis.min(diag).min(link);
        let cost = f64::from_bits(first);
        if first == u64::MAX || cost > limit { return None }
        let (_, cell) = if first == axis {
            self.straight.pop_front()?
        } else if first == diag {
            self.diagonal.pop_front()?
        } else {
            self.other.pop()?.0
        };
        Some((cost, cell))
    }
    fn len(&self) -> usize {
        self.straight.len() + self.diagonal.len() + self.other.len()
    }
    fn is_empty(&self) -> bool { self.len() == 0 }
}
#[derive(Default)]
struct Field{
    pages:Vec<Option<Box<Labels>>>,discovered:usize,finished:usize,
    frontier:Frontier,stamp:u64,
}
impl Field{
    fn start(n:usize,i:usize)->Self{
        let mut field=Self::default();
        field.pages.resize_with(n.div_ceil(PAGE),||None);
        field.improve(i,0.);
        field.frontier.push(0.,0.,i);
        field
    }
    #[inline]
    fn improve(&mut self,i:usize,value:f64)->bool{
        let page=self.pages[i/PAGE].get_or_insert_with(||Box::new(Labels{
            values:[f64::INFINITY;PAGE],settled:[0;PAGE/64],
        }));
        let old=&mut page.values[i%PAGE];
        if *old<=value{return false}
        if old.is_infinite(){self.discovered+=1;}
        *old=value;
        true
    }
    #[inline]
    fn finish(&mut self,i:usize,d:f64)->bool{
        let page=self.pages[i/PAGE].as_deref_mut().unwrap();
        let b=1u64<<(i%64);
        let word=&mut page.settled[i%PAGE/64];
        if page.values[i%PAGE]!=d||*word&b!=0{return false}
        *word|=b;
        self.finished+=1;
        true
    }
    #[inline]
    fn settled(&self,i:usize)->Option<f64>{
        let page=self.pages[i/PAGE].as_ref()?;
        (page.settled[i%PAGE/64]&(1u64<<(i%64))!=0).then_some(page.values[i%PAGE])
    }
    fn advance<'a>(
        &mut self,
        cells: &[Pos],
        neighbors: impl Fn(usize) -> &'a [(usize, f64)],
        blocked: &[bool],
        targets: &[u64],
        mut limit: f64,
    ) -> Option<(f64, Pos)> {
        let mut best: Option<Pos> = None;
        while let Some((d, i)) = self.frontier.pop_through(limit) {
            if !self.finish(i, d) { continue }
            for &(j, step) in neighbors(i) {
                let total = d + step;
                if (!blocked.is_empty() && blocked[j]) || !self.improve(j, total) { continue }
                self.frontier.push(step, total, j);
            }
            if targets[i / 64] & (1u64 << (i % 64)) != 0 {
                // Finish exactly this cost layer before pausing. A later
                // query can reuse any settled target and still break ties
                // by position, irrespective of the order of equal events.
                limit = d;
                best = Some(best.map_or(cells[i], |p| p.min(cells[i])));
            }
        }
        best.map(|p| (limit, p))
    }
}
#[derive(Default)]
pub(in crate::brain) struct Paths{
    pub(in crate::brain) jump: jump::LandSearch,
    areas:HashMap<(i32,Option<Pos>,Pos,u64),std::sync::Arc<HashSet<usize>>>,
    fields:HashMap<(usize,i32,bool),Field>,blocked:Vec<bool>,revision:Vec<i32>,clock:u64,session:u64,ground:u64,
}
impl Paths{
    // Only an exhausted Dijkstra frontier proves disconnection. A capped
    // search or a field for a different first step cannot exclude a post.
    fn complete_field(&self,seed:usize,kind:i32,subcell:bool)->Option<&Field>{
        self.fields.get(&(seed,kind,subcell)).filter(|f|f.frontier.is_empty()&&f.finished!=0)
    }
    pub fn bind(&mut self,s:&Snap){
        self.areas.clear();
        let mut mask=s.obstacles().to_vec();mask.sort_unstable();mask.dedup();
        if self.session!=s.s.economy_session_id||self.revision!=mask||self.ground!=s.w.ground.revision{
            self.jump.invalidate(self.ground != s.w.ground.revision);
            self.ground=s.w.ground.revision;
            self.fields.clear();self.blocked.clear();self.revision=mask;self.session=s.s.economy_session_id;
        }
    }
    pub fn retain(&mut self){
        self.areas.clear();
        let mut counts=self.fields.values().map(|f|(f.stamp,f.discovered+f.frontier.len()+f.finished)).collect::<Vec<_>>();
        counts.sort_unstable_by_key(|r|Reverse(r.0));
        let mut n=0;
        for (i,(stamp,size))in counts.into_iter().enumerate(){
            n+=size;
            if i==32||n>100000{self.fields.retain(|_,f|f.stamp>stamp);break}
        }
    }
}
fn endpoints(v:&View,o:&Object,goals:impl IntoIterator<Item=Pos>)->HashSet<usize>{
    let a=source_cell(o);let k=domain(v,o);
    goals.into_iter().filter(|&q|q==a||allowed(v,q,k)).filter_map(|p|v.w.nav.idx.get(&p).map(|&n|n as usize)).collect()
}
fn disk(v:&View,o:&Object,end:Pos,radius:f64)->std::sync::Arc<HashSet<usize>>{
    let k=domain(v,o);let a=source_cell(o);
    let key=(k,(!allowed(v,a,k)).then_some(a),end,radius.to_bits());
    if let Some(indices)=v.paths.borrow().areas.get(&key){return indices.clone()}
    let r=(radius.ceil()as i32).max(0);
    let points=(-r..=r).flat_map(|x|(-r..=r).map(move|y|(x,y))).filter(|&(x,y)|(x as f64).hypot(y as f64)<=radius+0.01)
        .map(|(x,y)|(end.0+x,end.1+y));
    let result=std::sync::Arc::new(endpoints(v,o,points));
    let mut cache=v.paths.borrow_mut();
    if cache.areas.len()<512{cache.areas.insert(key,result.clone());}
    result
}
pub(super) fn nearest(v:&View,o:&Object,goals:impl IntoIterator<Item=Pos>,max:f64)->Option<(f64,Pos)>{
    if !start(v,o){return None}
    let goals = endpoints(v,o,goals);
    if domain(v,o)==1 {
        if let Ok(hit) = jump::nearest(v,raw(o),&goals,max) { return hit }
    }
    nearest_indices(v,o,&goals,max)
}
fn target_mask(n:usize,indices:impl Iterator<Item=usize>)->Vec<u64>{
    let mut targets=vec![0u64;n.div_ceil(64)];
    for i in indices{targets[i/64]|=1u64<<(i%64);}
    targets
}
fn nearest_indices(v:&View,o:&Object,goals:&HashSet<usize>,max:f64)->Option<(f64,Pos)>{
    let w=v.w;let a=source_cell(o);let seed=*w.nav.idx.get(&a)? as usize;
    let k=domain(v,o);let sub=infantry(v,o,k);
    if goals.is_empty(){return None}
    let mut cache=v.paths.borrow_mut();cache.clock+=1;let stamp=cache.clock;
    let Paths{fields,blocked,..}=&mut *cache;
    if k!=3&&blocked.is_empty(){
        blocked.resize(w.nav.cells.len(),false);
        for &i in v.snap.obstacles(){blocked[i as usize]=true;}
    }
    let field=fields.entry((seed,k,sub)).or_insert_with(||Field::start(w.nav.cells.len(),seed));
    field.stamp=stamp;
    if let Some((d,p))=goals.iter().filter_map(|&j|field.settled(j).map(|d|(d,w.nav.cells[j]))).min_by_key(|&(d,p)|(d.to_bits(),p)){
        return (d<=max).then_some((d,p))
    }
    if field.frontier.is_empty(){return None}
    // Goal IDs are dense graph indices. Avoid hashing every settled cell
    // while advancing a distance field towards a new target.
    let targets=target_mask(w.nav.cells.len(),goals.iter().copied());
    field.advance(&w.nav.cells, |i| neighbors(w,i,k,sub&&i==seed),
                  if k==3 { &[] } else { blocked }, &targets, max)
}
// The firing caller can supply the exact battery envelope. Use it
// while jumping, including the true subcell point on the first edge.
pub(super) fn firing_route(v:&View, u:&Object, target:Pos, stop:f64, ends:Option<&HashSet<Pos>>,
                          exposure:Option<&Exposure>, limit:f64) -> Option<Vec<Pos>> {
    let goal=(target.0 as f64,target.1 as f64);
    const CAP:usize=12_000;
    if domain(v,u)==1 {
        let plan = jump::Route { from:raw(u), goal, stop, ends, limit, cap:CAP };
        if let Ok(path) = plan.search(v,exposure) { return path }
    }
    indexed_detour(v,u,goal,stop,&HashSet::new(),&[],ends,CAP,limit,
        |_,a,b|exposure.is_none_or(|e|e.segment(a,b)))
}
pub(super) fn detour(v:&View,o:&Object,goal:Pos,stop:f64,blocked:&HashSet<Pos>,danger:&[Zone],
          ends:Option<&HashSet<Pos>>,cap:usize,max:f64,safe:impl Fn(Pos,Pos)->bool)->Option<Vec<Pos>>{
    vector_detour(v,o,(goal.0 as f64,goal.1 as f64),stop,blocked,danger,ends,cap,max,safe)
}
pub(super) fn vector_detour(v:&View,o:&Object,goal:Vector,stop:f64,blocked:&HashSet<Pos>,danger:&[Zone],
          ends:Option<&HashSet<Pos>>,cap:usize,max:f64,safe:impl Fn(Pos,Pos)->bool)->Option<Vec<Pos>>{
    planned_detour(v,o,goal,stop,blocked,danger,ends,cap,max,RouteStyle::Local,safe)
}

enum RouteStyle { Local, Formation }

// A shared corridor is followed by every member for several updates.
// Jump pruning can reorder equal-cost turns. Keep the original waypoint
// order in that case, bounded by the cost of the verified jump path.
// Charge the first edge from the cell center, as in both graph searches.
fn formation_bound(start: Pos, path: &[Pos], limit: f64) -> Option<f64> {
    let mut previous = mid(start);
    let first = *path.first()?;
    let heading = (first.0 - previous.0, first.1 - previous.1);
    let mut turns = false;
    let mut cost = 0.;
    for &point in path {
        let step = (point.0 - previous.0, point.1 - previous.1);
        turns |= step != heading;
        cost += if step.0 == 0 || step.1 == 0 { 1. } else { std::f64::consts::SQRT_2 };
        previous = point;
    }
    turns.then_some((cost + 1e-8).min(limit))
}

fn planned_detour(v:&View,o:&Object,goal:Vector,stop:f64,blocked:&HashSet<Pos>,danger:&[Zone],
          ends:Option<&HashSet<Pos>>,cap:usize,max:f64,style:RouteStyle,safe:impl Fn(Pos,Pos)->bool)->Option<Vec<Pos>>{
    if domain(v,o)==1 {
        let from = raw(o);
        if blocked.contains(&source_cell(o)) ||
            danger.iter().any(|&(p,r)|gap(from,p)>=r && d(goal,p)+stop+0.5<r) {
            return None;
        }
        let plan = jump::Route { from, goal, stop, ends, limit:max, cap };
        if let Ok(path) = plan.checked(v,|a,b| {
            !blocked.contains(&cell(b))
                && !danger.iter().any(|&zone|enters_zone(mid(cell(a)),b,zone))
                && safe(a,b)
        }) {
            let path = path?;
            if let RouteStyle::Formation = style {
                if let Some(limit) = formation_bound(source_cell(o), &path, max) {
                    return indexed_detour(v,o,goal,stop,blocked,danger,ends,cap,limit,
                        |_,a,b|safe(a,b)).or(Some(path));
                }
            }
            return Some(path);
        }
    }
    indexed_detour(v,o,goal,stop,blocked,danger,ends,cap,max,|_,a,b|safe(a,b))
}
pub(super) fn indexed_detour(v:&View,o:&Object,goal:Vector,stop:f64,blocked:&HashSet<Pos>,danger:&[Zone],
          ends:Option<&HashSet<Pos>>,cap:usize,max:f64,safe:impl FnMut(Option<(usize,usize)>,Pos,Pos)->bool)->Option<Vec<Pos>>{
    search_detour(v,o,goal,stop,blocked,danger,ends,cap,max,false,safe)
}
// A player marker can be inside hostile fire. In that case keep a safe
// approach to the closest reachable bank from the same bounded search.
pub(super) fn marked_detour(v:&View,o:&Object,goal:Vector,stop:f64,safe:impl Fn(Pos,Pos)->bool)->Option<Vec<Pos>>{
    search_detour(v,o,goal,stop,&HashSet::new(),&[],None,2048,80.,true,|_,a,b|safe(a,b))
}
#[inline]
fn enters_zone(here:Pos,next:Pos,(z,r):Zone)->bool{
    // Most infantry separation zones are less than one cell wide.
    if next.0.abs_diff(z.0).max(next.1.abs_diff(z.1)) as f64>=r*256.{return false}
    let after=gap(next,z);
    after<r&&after<gap(here,z)+0.01
}
// A fractional destination can be farther than half a cell from every
// centre, or all candidate cells can be occupied. Prove such searches
// impossible before expanding the frontier. Larger disks, explicit goals,
// and searches allowed to return a partial approach have their own rules.
fn has_stop_cell(goal:Vector,stop:f64,open:impl Fn(Pos)->bool)->bool{
    stop>2.||possible_stop(goal,stop,open)
}
pub(super) fn possible_stop(goal:Vector,stop:f64,open:impl Fn(Pos)->bool)->bool{
    if !(0.0..=12.0).contains(&stop)||!goal.0.is_finite()||!goal.1.is_finite(){return true}
    let (x,y)=((goal.0/256.).floor()as i32,(goal.1/256.).floor()as i32);
    let r=stop.ceil()as i32+1;
    (x.saturating_sub(r)..=x.saturating_add(r)).any(|a|
        (y.saturating_sub(r)..=y.saturating_add(r)).any(|b|{
            let p=(a,b);
            (d(goal,mid(p))-stop).max(0.)<=0.5&&open(p)
        }))
}
fn search_detour(v:&View,o:&Object,goal:Vector,stop:f64,blocked:&HashSet<Pos>,danger:&[Zone],
          ends:Option<&HashSet<Pos>>,cap:usize,max:f64,approach:bool,mut safe:impl FnMut(Option<(usize,usize)>,Pos,Pos)->bool)->Option<Vec<Pos>>{
    let w=v.w;let from=raw(o);let pos=source_cell(o);
    if !start(v,o)||blocked.contains(&pos)||danger.iter().any(|&(p,r)|gap(from,p)>=r&&d(goal,p)+stop+0.5<r){return None}
    let origin=*w.nav.idx.get(&pos)? as usize;let kind=domain(v,o);let foot=infantry(v,o,kind);
    let remaining=|p| (d(goal,mid(p))-stop).max(0.);
    if !approach&&ends.is_none()&&(0.0..=2.0).contains(&stop){
        // A* can add constraints to the distance graph, but cannot cross
        // a gap in it. Check every acceptable cell, including the rim.
        let cache=v.paths.borrow();
        let complete=cache.complete_field(origin,kind,foot);
        if !has_stop_cell(goal,stop,|p|{
            p==pos||(!blocked.contains(&p)&&allowed(v,p,kind)&&complete.is_none_or(|f|
                f.settled(w.nav.idx[&p] as usize).is_some()))
        }){return None}
    }
    let targets=ends.map(|g|target_mask(w.nav.cells.len(),g.iter().filter_map(|p|w.nav.idx.get(p).map(|&i|i as usize))));
    // Use the navigation graph's existing indices for A* labels as well.
    // Mark the same building cells as the distance field. An infantryman
    // already on a foundation can still take its first step off it.
    let mut best=vec![f64::INFINITY;w.nav.cells.len()];
    if kind!=3{for &i in v.snap.obstacles(){best[i as usize]=f64::NEG_INFINITY;}}
    best[origin]=0.;
    let mut parent=vec![0u32;best.len()];
    let mut heap=BinaryHeap::from([Reverse((remaining(pos).to_bits(),0u64,pos,origin))]);let mut visited=0;
    let mut closest=None;
    let on_deck=approach&&(o.on_bridge||w.ground.bridge_deck.contains(&pos));
    let start_gap=remaining(pos);
    while let Some(Reverse((_,bits,p,mut j)))=heap.pop(){
        let cost=f64::from_bits(bits);
        if visited==cap{break}
        if best[j]!=cost{continue}
        visited+=1;
        if targets.as_ref().map_or_else(||remaining(p)<=0.5,|g|g[j/64]&(1u64<<(j%64))!=0){
            let mut path=vec![];
            while j!=origin{path.push(mid(w.nav.cells[j]));j=parent[j] as usize;}
            path.reverse();return Some(path)
        }
        if approach && j!=origin && !w.ground.bridge_deck.contains(&p) && !w.trees.contains(&p){
            let left=remaining(p);
            if left+0.5<start_gap || on_deck{
                // Prefer closing on the marker. When the far exit is cut
                // off, clear the deck to the nearest safe bank first.
                let key=if left+0.5<start_gap{(false,left.to_bits(),bits,j)}else{(true,bits,left.to_bits(),j)};
                if closest.is_none_or(|old|key<old){closest=Some(key);}
            }
        }
        for (slot,&(k,c))in neighbors(w,j,kind,foot&&j==origin).iter().enumerate(){
            let q=w.nav.cells[k];let total=cost+c;
            if total>max||best[k]<=total||blocked.contains(&q){continue}
            let here=mid(p);let next=mid(q);
            if danger.iter().any(|&zone|enters_zone(here,next,zone)){continue}
            if !safe((j!=origin).then_some((j,slot)),if j==origin{from}else{here},next){continue}
            best[k]=total;parent[k]=j as u32;
            heap.push(Reverse(((total+remaining(q)).to_bits(),total.to_bits(),q,k)));
        }
    }
    let (_,_,_,mut j)=closest?;
    let mut path=vec![];
    while j!=origin{path.push(mid(w.nav.cells[j]));j=parent[j] as usize;}
    path.reverse();Some(path)
}

pub(super) fn clearance(v:&View,zones:&[Zone],width:i32,mask:&mut HashSet<Pos>){
    for &(pos,r) in zones{
        cloud(v,(pos.0 as f64,pos.1 as f64),r,width,mask);
    }
}
pub(super) fn exclusion(v:&View,zones:&[(Vector,f64)],width:i32,mask:&mut HashSet<Pos>){
    for &(pos,r) in zones{cloud(v,pos,r,width,mask)}
}
fn cloud(v:&View,pos:Vector,r:f64,width:i32,mask:&mut HashSet<Pos>){
        let (px,py)=cell((pos.0 as i32,pos.1 as i32));let side=(r+2.*width as f64+2.).ceil()as i32;
        for x in px-side..=px+side{for y in py-side..=py+side{
            let d=d(pos,mid((x,y)));
            if d<r+width as f64+0.25||width!=0&&d<r+2.*width as f64+2.&&
                (-width..=width).any(|i|(-width..=width).any(|j|!open(v,(x+i,y+j)))){mask.insert((x,y));}
        }}
}
#[derive(Default,Debug,Clone)]
pub(super) struct Route{
    pub stamp:Option<(Pos,u64,Vec<Zone>,i32,BTreeSet<Pos>,Vec<Zone>)>,
    pub since:u32,pub stalled:Option<u32>,pub forbidden:HashSet<Pos>,pub path:Option<Vec<Pos>>,
    pub goals:BTreeMap<Ptr,Pos>,pub done:BTreeSet<Ptr>,
}
// A rounded-up straight distance can discard an exactly reachable
// reinforcement before the bounded route query considers it.
pub(super) fn d(a:Vector,b:Pos)->f64{distance_cells(a,(b.0 as f64,b.1 as f64))}
impl Route{
    pub fn find(&mut self,v:&View,env:&Theater,options:&[Objective],members:&[&Object],gate:Pos,
                arrival:f64,danger:&[Zone],radiation:&[(Vector,f64)],turning:bool)->bool{
        let Some(origin)=center(members.iter().map(|m|raw(m)))else{return false};
        let lead=*members.iter().min_by_key(|u|d(origin,raw(u)).to_bits()).unwrap();
        let from=raw(lead);let end=mid(gate);
        let width=(((members.len() as f64).sqrt()-1.)/2.).ceil().min(2.)as i32;
        let strength=members.iter().map(|u|v.w.price(u).max(100)as i64).sum::<i64>();
        let cells=|pos:f64|(pos/768.).round_ties_even()as i32*768;
        let guards:BTreeSet<_>=options.iter().filter(|o|o.gate!=gate&&o.defense>strength).filter_map(|o|o.guards)
            .filter(|&p|d(p,end)>12.&&(p.0-origin.0).hypot(p.1-origin.1)>9.*256.).map(|(x,y)|(cells(x),cells(y))).collect();
        let extra=number_setting(v,"DetourExtra",40.)*if radiation.is_empty(){1.}else{2.};
        let possible=gap(from,end).max(arrival)+extra;
        let hazards:Vec<_>=radiation.iter().copied().filter(|&(p,r)|d(p,from)+d(p,end)<possible+2.*(r+width as f64)).collect();
        let key=(gate,env.revision,danger.to_vec(),width,guards,hazards.iter().map(|&(a,r)|(cell((a.0 as i32,a.1 as i32)),r)).collect());
        if self.stamp.as_ref()==Some(&key)&&self.stalled.is_none_or(|f|v.f.saturating_sub(f)<90){return self.path.is_some()}
        self.since=v.f;self.goals.clear();self.stalled=None;
        let starts:HashSet<_>=members.iter().map(|u|source_cell(u)).collect();
        let inner=env.hover.as_ref().filter(|a|a.fronts.iter().any(|f|f.gate==gate)).map_or(&env.land.inner,|a|&a.inner);
        let mut mask=if starts.is_disjoint(inner){inner.clone()}else{HashSet::new()};
        mask.extend(v.w.trees.iter().copied());
        for &(p,r)in danger{
            let limit=r.min(members.iter().map(|u|gap(raw(u),p)).fold(f64::INFINITY,f64::min)-0.5);
            if limit>0.5{clearance(v,&[(p,limit-0.25)],0,&mut mask)}
        }
        if !hazards.is_empty(){
            let mut strip=HashSet::new();exclusion(v,&hazards,width,&mut strip);
            if turning||!strip.is_disjoint(&starts){strip.clear();exclusion(v,&hazards,0,&mut strip);}
            mask.extend(strip);
        }
        mask.retain(|p|!starts.contains(p));
        let mut masks=vec![];
        let nearby:Vec<_>=key.4.iter().filter(|&&p|{
            let dx=end.0 as f64-origin.0;let dy=end.1 as f64-origin.1;
            let x=p.0 as f64-origin.0;let y=p.1 as f64-origin.1;
            let t=((x*dx+y*dy)/(dx*dx+dy*dy).max(f64::MIN_POSITIVE)).clamp(0.,1.);
            (x-dx*t).hypot(y-dy*t)/256.<if hazards.is_empty(){12.}else{20.}
        }).map(|&p|(p,11.)).collect();
        if !nearby.is_empty(){
            let mut wide=mask.clone();clearance(v,&nearby,0,&mut wide);
            wide.retain(|p|!starts.contains(p));masks.push(wide);
        }
        masks.push(mask);
        self.stamp=Some(key);self.path=None;
        for mask in masks{
            self.forbidden=mask;
            if !allowed(v,gate,domain(v,lead))||self.forbidden.contains(&gate){continue}
            let target = (end.0 as f64,end.1 as f64);
            if let Some(mut path)=planned_detour(v,lead,target,0.25,&self.forbidden,danger,None,
                6000,possible,RouteStyle::Formation,|_,_|true){
                path.insert(0,from);
                if path.len()==1{path.push(end)}
                self.path=Some(path);return true
            }
        }
        false
    }
}
#[derive(Clone,Debug,PartialEq)]
pub(in crate::brain) enum Step{
    Move{goal:Pos,exact:bool,stop:f64,max:f64,alternatives:Vec<Pos>},
    Hold,Attack,Guard,Unreachable,
}
fn closest(path:&[Pos],p:Pos)->usize{
    (0..path.len()).min_by_key(|&i|gap(p,path[i]).to_bits()).unwrap()
}
impl Step{
    pub fn toward(u:&Object,goal:Pos,stop:f64,exact:bool,max:f64)->Self{
        if if exact{source_cell(u)==cell(goal)}else{gap(raw(u),goal)<=stop.max(0.6)}{return Self::Hold}
        Self::Move{goal,stop,exact,max,alternatives:vec![]}
    }
}

impl Route{
    fn leg_ok(&self,v:&View,u:&Object,t:&Exposure,p:Pos)->bool{
        !v.w.trees.contains(&cell(p))&&direct(v,u,p,&self.forbidden)&&t.segment(raw(u),p)
    }
    fn connector(&self,v:&View,u:&Object,t:&Exposure,path:&[Pos],i:usize,precise:bool)->Option<Pos>{
        let lo=if precise{i+1}else{i.saturating_sub(2)};
        let goals:HashSet<_>=path[lo..path.len().min(i+49)].iter().map(|&p|cell(p))
            .filter(|p|!(precise&&*p==source_cell(u))&&!v.w.trees.contains(p)&&!self.forbidden.contains(p)).collect();
        if goals.is_empty(){return None}
        let safe=|a,b|{
            let (x,y)=cell(a);let (z,w)=cell(b);
            let adjacent=precise&&a==raw(u)&&x.abs_diff(z).max(y.abs_diff(w))<=1;
            !self.forbidden.contains(&cell(b))&&(adjacent||gap(a,b)<=1.5)&&t.segment(a,b)
        };
        detour(v,u,path[i],0.,&HashSet::new(),&[],Some(&goals),12000,
            gap(raw(u),path[i])+number_setting(v,"DetourExtra",40.),safe)?
            .into_iter().rev().find(|&p|gap(raw(u),p)>0.6&&self.leg_ok(v,u,t,p))
    }
    pub fn follow(&mut self,v:&View,u:&Object,t:&Exposure,precise:bool)->Step{
        let Some(path)=&self.path else{return Step::Unreachable};
        let endpoint=*path.last().unwrap();let id=u.pointer_self;let a=raw(u);
        if self.done.contains(&id)||gap(a,endpoint)<3.&&(!precise||distance(v,u,endpoint,0.5,4.)<=4.){
            self.done.insert(id);return Step::Attack
        }
        let i=closest(path,a);
        let prior=self.goals.get(&id).copied().filter(|&p|gap(a,p)>3.&&self.leg_ok(v,u,t,p));
        let mut goal=prior.or_else(||{
            let lo=if precise{i+1}else{i.saturating_sub(1)};
            path[lo..path.len().min(i+49)].iter().rev().copied().find(|&p|gap(a,p)>0.6&&self.leg_ok(v,u,t,p))
        });
        if goal.is_none()&&precise{
            // A live hover unit can straddle a shore cell outside both terrain
            // sets. Only a verified outgoing edge can get it back on its path.
            if let Some(&k)=v.w.nav.idx.get(&source_cell(u)){
                let kind=domain(v,u);
                let edges=neighbors(v.w,k as usize,kind,infantry(v,u,kind));
                goal=path[i..path.len().min(i+3)].iter().rev().copied().find(|&p|{
                    let q=cell(p);
                    edges.iter().any(|&(j,_)|v.w.nav.cells[j]==q)&&
                    allowed(v,q,kind)&&!self.forbidden.contains(&q)&&!v.w.trees.contains(&q)&&t.segment(a,p)&&t.rad_segment(a,p)
                });
            }
        }
        goal=goal.or_else(||self.connector(v,u,t,path,i,precise));
        if goal.is_none()&&precise{
            let mut blocked=self.forbidden.clone();blocked.remove(&source_cell(u));
            goal=detour(v,u,endpoint,0.5,&blocked,&[],None,3000,f64::INFINITY,|_,_|true)
                .and_then(|points|points.into_iter().next())
                .filter(|&p|!v.w.trees.contains(&cell(p))&&gap(a,p)<2.2&&t.segment(a,p)&&t.rad_segment(a,p));
        }
        // The caller tries joining a wing already firing at the objective before issuing hold.
        let Some(goal)=goal else{return Step::Unreachable};
        self.goals.insert(id,goal);
        let mut step=Step::toward(u,goal,if precise{0.}else{0.5},precise,gap(a,goal)+1.);
        if let Step::Move{ref mut alternatives,..}=step{
            let mut end=closest(path,goal);
            while end>i{
                end=i+(end-i)/2;
                let p=path[end];
                if gap(a,p)>0.6&&gap(a,p)<gap(a,goal)&&self.leg_ok(v,u,t,p){alternatives.push(p);}
            }
        }
        step
    }
}

#[derive(Debug,Default,Clone)]
pub(super) struct Assembly{
    pub anchor:Ptr,pub goal:Option<Pos>,pub best:Option<f64>,pub progress:Option<u32>,pub since:Option<u32>,
    pub failed:BTreeSet<Pos>,pub two:bool,pub waiting:bool,revision:Option<u64>,
}
pub(super) struct Gathering{
    pub launched:Vec<Ptr>,pub reinforcements:Vec<Ptr>,pub steps:Vec<(Ptr,Step,Option<(Pos,f64)>)>,
}
fn costs(v:&View,units:&[&Object],p:Pos)->Option<Vec<f64>>{
    units.iter().map(|u|{let d=distance(v,u,p,0.5,f64::INFINITY);d.is_finite().then_some(d)}).collect()
}
fn total(a:&[f64])->f64{super::super::profiles::compensated(a.iter().copied())}
fn farthest(a:&[f64])->usize{(0..a.len()).min_by_key(|&i|Reverse(a[i].to_bits())).unwrap()}
impl Assembly{
    fn choose(&mut self,v:&View,units:&[&Object],radius:f64)->Option<(Pos,Vec<f64>)>{
        if let Some(g)=self.goal{
            if !self.failed.contains(&cell(g))&&units.iter().all(|u|allowed(v,cell(g),domain(v,u))){
                if let Some(c)=costs(v,units,g){return Some((g,c))}
            }
        }
        let (anchor,mut g,mut c)=units.iter().filter_map(|u|{
            let p=source_cell(u);if self.failed.contains(&p)||!allowed(v,p,domain(v,u)){return None}
            Some((u.pointer_self,raw(u),costs(v,units,raw(u))?))
        }).min_by_key(|(id,_,c)|(total(c).to_bits(),*id))?;
        self.anchor=anchor;self.two=false;
        let j=farthest(&c);let far=units[j];let b=raw(far);let extent=gap(b,g);
        if extent>radius&&self.failed.is_empty()&&units.iter().all(|u|{
            let a=raw(u);
            (a.0-g.0)as f64*(b.0-g.0)as f64+(a.1-g.1)as f64*(b.1-g.1)as f64>=-65536.*extent
        }){
            if let Some(path)=detour(v,far,g,0.5,&HashSet::new(),&[],None,12000,c[j]+2.,|_,_|true){
                let at=path.len()/2;
                for k in [at,at.wrapping_sub(1),at+1]{
                    let Some(&q)=path.get(k)else{continue};
                    if self.failed.contains(&cell(q))||v.w.trees.contains(&cell(q))||gap(q,b).min(gap(q,g))<1.||
                        !units.iter().all(|&u|allowed(v,cell(q),domain(v,u))&&Exposure::new(v,u).point(q)){continue}
                    if let Some(trial)=costs(v,units,q){
                        if trial[farthest(&trial)]<c[j]{g=q;c=trial;self.two=true;break}
                    }
                }
            }
        }
        self.goal=Some(g);self.best=Some(total(&c));self.progress=Some(v.f);
        Some((g,c))
    }
    // The field check is invoked only for a ready body. Waiting for a viable engagement
    // with everybody present is not a navigation failure.
    pub fn gather(&mut self,v:&View,revision:u64,units:&[&Object],all:&Members,mut field:impl FnMut(&[Ptr])->bool)->Gathering{
        let mut result=Gathering{launched:vec![],reinforcements:vec![],steps:vec![]};
        self.waiting=false;
        let since=*self.since.get_or_insert(v.f);
        if self.revision!=Some(revision){self.revision=Some(revision);self.failed.clear();}
        let base=number_setting(v,"AssemblyRadius",5.);
        let timeout=2.*number_setting(v,"FormationWaitFrames",90.);
        loop{
            let Some((g,c))=self.choose(v,units,base)else{
                self.goal=None;self.anchor=0;
                result.steps.extend(units.iter().map(|u|(u.pointer_self,Step::Guard,None)));
                return result
            };
            let radius=if self.two&&units.len()<=4{(base*0.5).max(1.5)}else{base};
            let mut present=units.iter().zip(&c).filter(|(_,d)|**d<=radius).map(|(u,_)|u.pointer_self).collect::<Vec<_>>();
            if self.two&&present.len()<units.len(){
                let anchor=*units.iter().find(|u|u.pointer_self==self.anchor)
                    .unwrap_or_else(||units.iter().min_by_key(|u|gap(raw(u),g).to_bits()).unwrap());
                let near=units.iter().filter(|u|gap(raw(u),raw(anchor))<=base+0.5&&
                    distance(v,u,raw(anchor),0.5,base)<=base).map(|u|u.pointer_self).collect::<Vec<_>>();
                if near.len()>present.len(){present=near}
            }
            let intact=present.len()==units.len();
            if ready(present.iter().map(|p|&all[p]))&&(intact||v.f.saturating_sub(since)as f64>=timeout){
                if field(&present){
                    result.reinforcements.extend(units.iter().map(|u|u.pointer_self).filter(|id|!present.contains(id)));
                    result.launched=present;return result
                }
                self.waiting=intact;
            }
            let remaining=total(&c);
            if remaining<self.best.unwrap_or(f64::INFINITY)-0.25{
                self.best=Some(remaining);self.progress=Some(v.f)
            }
            if !self.waiting&&v.f.saturating_sub(self.progress.unwrap_or(v.f))as f64>=timeout{
                self.failed.insert(cell(g));self.goal=None;continue
            }
            let empty=HashSet::new();
            for (u,cost) in units.iter().zip(c){
                let mut point=g;let mut stop=if self.two{1.}else{2.};let mut budget=None;
                if cost>radius&&!direct(v,u,g,&empty){
                    budget=Some((g,distance(v,u,g,0.,f64::INFINITY)+2.));
                    if let Some(path)=detour(v,u,g,0.5,&empty,&[],None,12000,cost+2.,|_,_|true){
                        point=path.into_iter().rev().find(|&p|direct(v,u,p,&empty)).unwrap_or(g)
                    }
                    stop=0.;
                }
                let step=Step::toward(u,point,stop,false,0.);
                if !matches!(step,Step::Move{..}){budget=None}
                result.steps.push((u.pointer_self,step,budget));
            }
            return result
        }
    }
}

#[cfg(test)]
#[test]
fn endpoints_keep_blocked_source_and_domain_local(){
    use prost::Message;
    let Some((w,dir))=super::tests::replay_setup()else{return};
    let s=GameState::decode(&*std::fs::read(dir.join("12554.pb")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
    let v=View::build(&snap,h);
    let u=*v.own.iter().find(|u|v.w.name(u)=="HTNK"&&start(&v,u)).unwrap();
    let p=*snap.occupied.iter().filter(|p|w.nav.idx.contains_key(p)).min().unwrap();
    let mut inside=u.clone();
    inside.coordinates=Some(ground::xy(mid(p)));
    let mut air=inside.clone();air.movement_domain=3;
    let q=*(w.nav.idx.get(&p).unwrap())as usize;
    for r in [0.,0.99,1.,1.405,2.,5.3]{
        let regular=disk(&v,u,p,r);
        let same=disk(&v,u,p,r);
        assert!(std::sync::Arc::ptr_eq(&regular,&same));
        assert!(!regular.contains(&q));
        assert!(disk(&v,&inside,p,r).contains(&q));
        assert!(disk(&v,&air,p,r).contains(&q));
        let expected:HashSet<_>=w.nav.idx.iter().filter_map(|(&t,&i)|{
            let d=((t.0-p.0)as f64).hypot((t.1-p.1)as f64);
            (d<=r+0.01&&allowed(&v,t,1)).then_some(i as usize)
        }).collect();
        assert_eq!(*regular,expected);
    }
    for &p in w.nav.cells.iter().take(530){let _=disk(&v,u,p,1.);}
    assert_eq!(v.paths.borrow().areas.len(),512);
    v.paths.borrow_mut().retain();assert!(v.paths.borrow().areas.is_empty());
}

#[cfg(test)]
impl Paths{
    pub(in crate::brain) fn map24_probe(&mut self,s:&Snap,changed:bool){
        self.bind(s);
        assert_eq!(self.ground,s.w.ground.revision);
        assert_eq!(self.fields.is_empty(),changed);
        self.fields.insert((17,1,false),Field::default());
    }
}

#[cfg(test)]
#[test]
fn direct26_distance_caps(){
    use std::{fs,path::PathBuf};
    use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
    use serde_json::{json,Value};
    fn read(v:&Value)->f64{f64::from_bits(v.as_u64().unwrap())}
    fn pos(p:&Value)->Vector{(read(&p[0]),read(&p[1]))}
    let Some(base)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=PathBuf::from(base).join("双对话续工_20261227/A/direct");
    let (mut w,_)=replay_setup().unwrap();
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    let mut actual=vec![];let mut wrong=vec![];
    for (file,integer) in [("caps-inputs.json",true),("caps-extra.json",false)]{
        let data:Value=serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap();
        let s=state(&mut w,&data);let u=&s.objects[0];
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
        let p=raw(u);let a=(p.0 as f64,p.1 as f64);
        for (i,q) in data["cases"].as_array().unwrap().iter().enumerate(){
            let (goal,cap,expected)=if integer{
                let d:Pos=serde_json::from_value(q["delta"].clone()).unwrap();
                ((a.0+d.0 as f64,a.1+d.1 as f64),read(&q["limit"]),&q["got"])
            }else{(pos(&q["b"]),read(&q["cap"]),&q["cost"])};
            assert!(direct_to(&v,u,goal,None));
            let radius=read(&q["r"]);
            let cost=vector_distance(&v,u,goal,radius,cap).to_bits();
            if integer{assert_eq!(cost,distance(&v,u,(goal.0 as i32,goal.1 as i32),radius,cap).to_bits());}
            let length=distance_cells(goal,a).to_bits();
            if expected!=cost||q["length"]!=length{wrong.push(json!([file,i,expected,cost,q["length"],length]));}
            actual.push([length,cost]);
        }
        if integer{
            let anchors=data["anchors"].as_array().unwrap();
            assert_eq!(anchors.len(),43);
            for q in anchors{
                assert_eq!(distance_cells(pos(&q["a"]),pos(&q["b"])).to_bits(),q["value"].as_u64().unwrap());
            }
        }
    }
    if let Some(path)=std::env::var_os("NX_DIRECT26_CAPS"){
        fs::write(path,serde_json::to_vec(&json!({"actual":actual,"gaps":wrong})).unwrap()).unwrap();
    }
    assert_eq!(actual.len(),12463);
    assert!(wrong.is_empty(),"{} differences, first {:?}",wrong.len(),wrong.first());
}

#[cfg(test)]
#[test]
fn direct26_segments(){
 use std::{fs,path::PathBuf};
 use crate::brain::{directions::{fixtures::state,tests::replay_setup},battle::forecast};
 use serde_json::{Value,json,from_value};
 fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{from_value(x.clone()).unwrap()}
 fn f(q:&Value)->f64{f64::from_bits(dec(q))}
 fn vec2(q:&Value)->Vector{(f(&q[0]),f(&q[1]))}
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("双对话续工_20261227/A/direct");
 let mut diff=vec![];let mut limits=vec![];let mut fractions=vec![];
 let bounds:Vec<[u64;3]>=serde_json::from_slice(&fs::read(dir.join("limits.json")).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();
 let mut all=vec![];
 for file in ["inputs.json","extra.json"]{
  let data:Value=serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap();
  let mut ds=vec![];let mut starts=vec![];let mut assessments=vec![];
  let states=data["states"].as_array().unwrap();
  let mut grouped=vec![vec![];states.len()];
  for (i,a)in data["cases"].as_array().unwrap().iter().enumerate(){if a["force"]!=true{grouped[dec::<usize>(&a["state"])].push((i,a));}}
  let mut last=None;
  for (ix,z)in states.iter().enumerate(){
   let m=dec::<usize>(&z["terrain"]);
   if last!=Some(m){
    let mut nav=NavalMapQuery::default();
    for c in data["maps"][m].as_array().unwrap(){
     nav.cells.push(NavalTerrainCell{x:dec(&c[0]),y:dec(&c[1]),land:dec(&c[2]),water:dec(&c[3]),land_edges:dec(&c[4]),transport_edges:dec(&c[5]),bridge:dec(&c[6]),bridge_passable:dec(&c[7]),bridge_land_edges:dec(&c[8]),tunnel:dec(&c[9]),tunnel_x:dec(&c[10]),tunnel_y:dec(&c[11]),..Default::default()});
    }
    w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&nav).unwrap();
    w.ground=ground::Ground::new(&nav,&w.nav);w.seas=sea::Seas::new(&nav);last=Some(m);
   }
   let s=state(&mut w,z);let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
   assert_eq!(snap.footprint(),&dec::<HashSet<Pos>>(&z["blocked"]),"state {ix}");
   for &(i,x)in &grouped[ix]{
    let p=dec::<u32>(&x["unit"]);let u=s.objects.iter().find(|o|o.pointer_self==p).unwrap();
    let (a,b)=vec2(&x["source"]);
    assert_eq!(raw(u),(a as i32,b as i32),"{i}");
    assert_eq!(domain(&v,u),dec::<i32>(&x["domain"]));
    let goal=vec2(&x["goal"]);let d=||vector_distance(&v,u,goal,f(&x["r"]),f(&x["max"])).to_bits();
    let y=match x["kind"].as_str().unwrap(){
     "direct"=>json!(direct_to(&v,u,goal,None)),
     "distance"=>json!(d()),
     "pair"=>json!([direct_to(&v,u,goal,None),d()]),
     _=>unreachable!()
    };
    let want=x.get("integer_result").unwrap_or(&x["raw"]);
    if &y!=want{diff.push(json!([file,i,want,y]));}
    if file=="inputs.json"{
     if x["integer"]==false{
      let exact=match x["kind"].as_str().unwrap(){
       "direct"=>json!(start(&v,u)&&walk_from(&v,u,(a,b),goal,cell((a.floor()as i32,b.floor()as i32)),None)),
       "distance"=>json!(distance_from(&v,u,(a,b),goal,f(&x["r"]),f(&x["max"])).to_bits()),
       _=>unreachable!()
      };
      if exact!=x["raw"]{diff.push(json!(["source",i,x["raw"],exact]));}
      fractions.push(json!([i,exact]));
     }
     for &[_,max,expected]in bounds.iter().filter(|q|q[0]as usize==i){
      let got=vector_distance(&v,u,goal,f(&x["r"]),f64::from_bits(max)).to_bits();
      limits.push([i as u64,max,got]);
      if got!=expected{diff.push(json!(["limit",i,max,expected,got]));}
     }
    }
    ds.push(json!([i,y]));
    if source_cell(u)!=cell(raw(u)){starts.push(json!([i,raw(u),source_cell(u),cell(raw(u)),start(&v,u)]));}
   }
   for a in data["openings"].as_array().unwrap().iter().filter(|q|q["state"]==ix&&q["kind"]=="predict"){
    let group=|k:&str|dec::<Vec<u32>>(&a[k]).into_iter().map(|p|s.objects.iter().find(|u|u.pointer_self==p).unwrap()).collect::<Vec<_>>();
    let ours=group("ours");let theirs=group("theirs");let teams=[&ours[..],&theirs[..]];
    let motion:timing::Motion=dec::<Vec<(u32,(u32,i32,i32))>>(&a["motion"]).into_iter().map(|(p,(f,x,y))|(p,(f,(x,y)))).collect();
    let opening=timing::projection(&v,teams,&[1],&motion,None);
    let mut ready=opening.at.iter().map(|(&(a,b),t)|(a,b,t.to_bits())).collect::<Vec<_>>();ready.sort();
    let mut aims=opening.aims.iter().collect::<Vec<_>>();aims.sort_by_key(|p|p.0);
    let rec=json!({"state":ix,"ready":ready,"aims":aims,"frames":opening.frames.to_bits(),"disabled":opening.disabled});
    assessments.push(json!([rec,forecast::direct26_runs(&snap,teams,opening)]));
   }
  }
  all.push(json!({"answers":ds,"origins":starts,"forecast":assessments}));
 }
 if let Some(path)=std::env::var_os("NX_DIRECT26_RESULTS"){
  fs::write(path,serde_json::to_vec(&json!({"runs":all,"diff":diff,"limits":limits,"raw":fractions})).unwrap()).unwrap();
 }
 let old:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("straight-out.json")).unwrap()).unwrap();
 for (r,base) in all.iter().zip(&old){
  assert!(r["origins"].as_array().unwrap().is_empty());
  assert_eq!(r["answers"].as_array().unwrap().len(),base["answers"].as_array().unwrap().len());
  assert_eq!(r["forecast"],base["forecast"]);
 }
 assert_eq!((all.len(),fractions.len(),limits.len()),(2,2850,135));
 assert!(diff.is_empty(),"{} mismatches, first {:?}",diff.len(),diff.first());
}

#[cfg(test)]
#[test]
fn terminal_precheck_matches_exhaustive_grid(){
    let cells=(-4..=4).flat_map(|x|(-4..=4).map(move|y|(x,y))).collect::<Vec<_>>();
    for dx in [-256.,-128.,-0.5,0.,0.25,1.,64.,127.999,128.,192.,255.99,256.]{
        for dy in [-128.,0.,1.,63.8,128.,256.]{
            for stop in [0.,0.01,0.5,1.,1.1,2.]{
                for mask in [0,1,2,3]{
                    let open=|(x,y):Pos|match mask{0=>true,1=>x>0,2=>x<0&&y<0,_=>false};
                    let goal=(dx,dy);
                    assert_eq!(has_stop_cell(goal,stop,open),
                        cells.iter().any(|&p|open(p)&&(d(goal,mid(p))-stop).max(0.)<=0.5));
                }
            }
        }
    }
    assert!(!has_stop_cell((0.,0.),0.,|_|true));
    assert!(has_stop_cell((0.,128.),0.,|p|p==(-1,0)));
    assert!(has_stop_cell((0.,128.),0.,|p|p==(0,0)));
    assert!(has_stop_cell((0.,128.),3.,|_|false));
    // Infantry checks the full shooting disk, including the outer half cell.
    for stop in [2.5,4.25,6.,8.5,12.]{
        for goal in [(-257.,255.),(128.,128.),(256.,-0.25)]{
            for offset in -15..=15{
                let open=|(x,y):Pos|x==offset&&y==1;
                assert_eq!(possible_stop(goal,stop,open),d(goal,mid((offset,1)))<=stop+0.5);
            }
        }
    }
    assert!(possible_stop((0.,0.),f64::INFINITY,|_|false));
}

#[cfg(test)]
#[test]
fn detour_zone_filter_preserves_boundaries_and_escape(){
    let z=(7384,4657);
    for radius in [0.,0.75,1.,1.5,2.75,8.,40.]{
        for dx in [-257,-192,-1,0,1,191,192,193,256,257,704,10240]{
            for dy in [-192,-1,0,1,192,256]{
                let next=(z.0+dx,z.1+dy);
                for here in [z,next,(next.0-256,next.1+256),(next.0+256,next.1)]{
                    assert_eq!(enters_zone(here,next,(z,radius)),
                        gap(next,z)<radius&&gap(next,z)<gap(here,z)+0.01);
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn only_complete_fields_prove_an_island_is_unreachable(){
    let mut paths=Paths::default();
    let key=(0,1,false);
    let mut field=Field::start(257,0);
    field.frontier.pop_through(0.);
    assert!(field.finish(0,0.));
    assert!(field.improve(1,1.));
    field.frontier.push(1.,1.,1);
    paths.fields.insert(key,field);
    assert!(paths.complete_field(0,1,false).is_none());
    let field=paths.fields.get_mut(&key).unwrap();
    field.frontier.pop_through(1.);
    assert!(field.finish(1,1.));
    assert!(paths.complete_field(0,1,true).is_none());
    assert!(paths.complete_field(0,4,false).is_none());
    assert!(paths.complete_field(1,1,false).is_none());
    let full=paths.complete_field(0,1,false).unwrap();
    assert_eq!(full.settled(1),Some(1.));
    assert_eq!(full.settled(256),None);
    let reachable=|p|match p{
        (1,0)=>full.settled(1).is_some(),
        (2,0)=>full.settled(256).is_some(),
        _=>false,
    };
    assert!(!has_stop_cell((640.,128.),0.,reachable));
    assert!(has_stop_cell((640.,128.),0.5,reachable));
    assert!(has_stop_cell((512.,128.),0.,reachable));
}

#[cfg(test)]
#[test]
fn distance_frontier_preserves_ties_limits_and_unusual_edges() {
    // The straight queue yields node 1 first. The link to node 3 has
    // the same cost and wins the tie by position.
    let cells = [(0, 0), (4, 0), (2, 1), (1, 1), (2, 2), (3, 2), (4, 2)];
    let diag = std::f64::consts::SQRT_2;
    let edges = [
        vec![(3, 2.), (2, 1.), (4, diag), (5, 10.), (6, 1.)],
        vec![(5, diag)],
        vec![(1, 1.)],
        vec![(5, 1.)],
        vec![(5, 2.)],
        vec![],
        vec![(5, 1.)],
    ];
    let mut blocked = [false; 7];
    blocked[6] = true;
    let mut f = Field::start(cells.len(), 0);
    let ask = |field: &mut Field, ids: &[usize], limit| {
        field.advance(&cells, |i| &edges[i], &blocked,
                      &target_mask(cells.len(), ids.iter().copied()), limit)
    };
    assert_eq!(ask(&mut f, &[1, 3], diag), None);
    assert_eq!(f.settled(4), Some(diag));
    assert_eq!(f.settled(1), None);
    assert_eq!(ask(&mut f, &[1, 3], 2.), Some((2., cells[3])));
    assert_eq!(f.settled(1), Some(2.));
    assert_eq!(ask(&mut f, &[5], 3.), Some((3., cells[5])));
    assert_eq!(ask(&mut f, &[6], f64::INFINITY), None);
    assert!(f.frontier.is_empty());
    assert_eq!(f.finished, 6);
}

#[cfg(test)]
#[test]
fn distance_labels_keep_frontier_and_exact_cost(){
    let mut f=Field::start(515,128);
    assert_eq!(f.pages.iter().flatten().count(),1);
    assert!(f.settled(128).is_none());
    assert!(f.finish(128,0.));
    assert_eq!(f.settled(128).unwrap().to_bits(),0);
    for i in [0,63,64,127,129,255,256,514]{
        let d=1.+std::f64::consts::SQRT_2;
        let stale=f64::from_bits(d.to_bits()+1);
        assert_eq!(f.settled(i),None);
        assert!(f.improve(i,stale));
        assert!(f.improve(i,d));
        assert!(!f.improve(i,d));
        assert!(!f.finish(i,stale));
        assert_eq!(f.settled(i),None);
        assert!(f.finish(i,d));
        assert!(!f.finish(i,d));
        assert_eq!(f.settled(i).unwrap().to_bits(),d.to_bits());
    }
    assert_eq!((f.discovered,f.finished),(9,9));
    assert_eq!(f.pages.iter().flatten().count(),4);
    assert!(f.settled(390).is_none());
}

#[cfg(test)]
#[test]
fn land_routes_share_the_grid_but_check_local_rules_and_new_footprints() {
    use crate::brain::{expansion::tests::fixture_world, ground, road};
    let mut w = fixture_world();
    w.trees.insert((13, 10));
    let start = (10 * 256 + 91, 10 * 256 + 145);
    let goal = mid((18, 10));
    let tank = Object {
        pointer_self: 100,
        unique_id: 101,
        pointer_house: 1,
        pointer_technotypeclass: w.ids["HTNK"],
        object_type: 1,
        movement_domain: 1,
        coordinates: Some(ground::xy(start)),
        on_map: true,
        health: 100,
        ..Default::default()
    };
    let player = House {
        self_: 1,
        array_index: 1,
        faction: "Russians".into(),
        type_array_index: 8,
        ..Default::default()
    };
    let state = GameState {
        houses: vec![player],
        objects: vec![tank],
        ..Default::default()
    };
    let intel = Default::default();
    let snap = Snap::new(&intel, &w, &state, &[], [0; 4], 0, vec![]);
    let v = View::build(&snap, &state.houses[0]);
    v.paths.borrow_mut().bind(&snap);
    let u = snap.index[&100];
    let raw_path = jump::Route {
        from: start,
        goal: (goal.0 as f64, goal.1 as f64),
        stop: 0.,
        ends: None,
        limit: 40.,
        cap: 128,
    };
    assert!(raw_path
        .search(&v, None)
        .unwrap()
        .unwrap()
        .contains(&mid((13, 10))));
    let travel = road::route(&v, start, goal, 0., &[], None, 2048).unwrap();
    assert!(!travel.contains(&mid((13, 10))));
    assert_eq!(travel.last(), Some(&goal));

    // A custom traffic rule applies at the exact first point and to every
    // expanded cell, including cells between two consecutive jump points.
    let pass = |a: Pos, b: Pos| (cell(a) != (10, 10) || a == start) && b != mid((12, 10));
    let blocked = HashSet::from([(14, 10)]);
    let route = detour(&v, u, goal, 0., &blocked, &[], None, 2048, 40., pass).unwrap();
    assert_eq!(route.last(), Some(&goal));
    assert!(!route.contains(&mid((12, 10))));
    assert!(!route.contains(&mid((14, 10))));
    assert!(
        detour(&v, u, goal, 0., &blocked, &[], None, 2048, 40., |_, _| {
            false
        })
        .is_none()
    );

    // The same-length diagonal-first route breaks ties differently from
    // the persistent corridor followed by every tank in a formation.
    let dst = mid((22, 14));
    let target = (dst.0 as f64, dst.1 as f64);
    let empty = HashSet::new();
    let ideal = 8. + 4. * std::f64::consts::SQRT_2;
    let local = detour(&v, u, dst, 0.25, &empty, &[], None, 128, 20., |_, _| true).unwrap();
    let ordered = indexed_detour(
        &v,
        u,
        target,
        0.25,
        &empty,
        &[],
        None,
        128,
        20.,
        |_, _, _| true,
    )
    .unwrap();
    assert_ne!(local, ordered);
    let formation = |cap, limit| {
        planned_detour(
            &v,
            u,
            target,
            0.25,
            &empty,
            &[],
            None,
            cap,
            limit,
            RouteStyle::Formation,
            |_, _| true,
        )
    };
    assert_eq!(formation(128, 20.), Some(ordered));
    assert_eq!(formation(128, ideal - 0.01), None);
    // If the tie pass hits its cap, keep the checked jump path.
    assert_eq!(formation(3, 20.), Some(local));
    assert_eq!(
        formation_bound((10, 10), &[mid((11, 11)), mid((12, 12))], 10.),
        None
    );
    assert_eq!(
        formation_bound((10, 10), &[mid((11, 11)), mid((12, 11))], 2.),
        Some(2.)
    );

    // Rebind the same navigation cache after a foundation covers the goal.
    let mut next = Snap::new(&intel, &w, &state, &[], [0; 4], 0, vec![]);
    next.occupied.insert(cell(goal));
    next.blocked.push(w.nav.idx[&cell(goal)] as i32);
    let mut paths = v.paths.take();
    paths.bind(&next);
    let after = View::build(&next, &state.houses[0]);
    after.paths.replace(paths);
    assert_eq!(raw_path.search(&after, None), Ok(None));
    assert!(!distance(&after, u, goal, 0., 40.).is_finite());
}
