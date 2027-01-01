use super::*;
use super::super::timing;
use crate::brain::clearance::bounds_distance;
use std::collections::BinaryHeap;

type Key=(Ptr,u32);
type Footprint=(Ptr,u32,Pos,i32,i32);
type Mark=(u32,u64,i32,Pos);
#[cfg(test)]
thread_local! {
    static SHOT_CHECK:std::cell::RefCell<Option<Vec<(Ptr,Option<(f64,Pos,f64)>)>>> = const {std::cell::RefCell::new(None)};
    static POST_LOG:std::cell::RefCell<Option<Vec<(Ptr,String,bool)>>> = const {std::cell::RefCell::new(None)};
    static RING_EVALUATIONS:std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
    static POST_PATHS:std::cell::Cell<(usize,usize)> = const {std::cell::Cell::new((0,0))};
    static POST_ROUTES:std::cell::RefCell<Option<Vec<(u8,Pos)>>> = const {std::cell::RefCell::new(None)};
    static WOOD_DISTANCE:std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
    static WOOD_ROUTES:std::cell::RefCell<Vec<Pos>> = const {std::cell::RefCell::new(Vec::new())};
}
#[derive(Default)]
pub(super) struct Watch{
    field:Vec<(Ptr,usize)>, // outside armor and the size of its local group
    leading:HashSet<Ptr>, // assigned to an active squad, not just outside
    legs:HashMap<Key,(Key,u32,Pos,Pos)>,
    stalled:HashMap<Key,(Ptr,Pos,u32)>,
    disengaged:HashMap<Key,(Ptr,Pos,u32,bool)>,
    history:Vec<(Ptr,u32,u32)>,pub(super) actual:Vec<Ptr>,invaders:Vec<Ptr>,counter:Option<u32>,
    pub(super) defenders:HashSet<Ptr>,frame:Option<u32>,buildings:Vec<Footprint>,revision:u64,ground:u64,
    candidates:HashMap<i32,Vec<Pos>>,directions:Option<Vec<Pos>>,
    distances:Option<DirectionField>,
    posts:HashMap<Ptr,Mark>,rad:u64,
    pressure:Vec<Key>,returns:HashSet<Key>,zones:HashMap<Ptr,Vec<(Pos,f64)>>,support:HashMap<Ptr,(u32,Key,bool)>,
}
fn id(o:&Object)->Key{(o.pointer_self,o.unique_id)}
fn dist(v:&View,pos:Pos,b:&Object)->f64{bounds_distance(pos,point(b),v.w.size(b.pointer_technotypeclass))}
pub(super) fn buildings<'a>(v:&View<'a>)->Vec<&'a Object>{
    v.snap.s.objects.iter().filter(|t|live(t)&&t.object_type==6&&contact::shared(v,v.h.self_,t.pointer_house)).collect()
}
fn fireable<'a>(v:&View<'a>,u:&'a Object,t:&Object)->bool{
    if v.w.name(t)!="DESO"||!yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){return true}
    let r=formation::weapon(v,u,t).unwrap_or(0.);
    Exposure::new(v,u).radiation.iter().all(|&(p,range)|d(p,raw(t))+r>=range)
}
struct DirectionField {
    domain:i32,targets:Vec<Vector>,obstacles:Vec<i32>,costs:Vec<f64>,
    origins:Vec<(Pos,i32,i32)>,
    #[cfg(test)] order:Vec<i32>,
    #[cfg(test)] instance:u64,
}
impl DirectionField{
    fn origins<'a>(v:&'a View<'_>)->impl Iterator<Item=(Pos,i32,i32)>+'a{
        v.snap.s.objects.iter().filter(|o|o.object_type==6&&live(o)).map(|o|{
            let s=v.w.size(o.pointer_technotypeclass);(raw(o),s.w,s.h)
        })
    }
    fn get<'a,T:Copy+Into<f64>>(slot:&'a mut Option<Self>,v:&View,domain:i32,sources:&[(T,T)])->&'a Self{
        let targets=||sources.iter().map(|&(x,y)|(x.into(),y.into()));
        if slot.as_ref().is_none_or(|d|d.domain!=domain||!d.targets.iter().copied().eq(targets())||d.obstacles!=v.snap.obstacles()){
            *slot=Some(direction_field(v,domain,targets().collect()));
        }
        slot.as_ref().unwrap()
    }
}
fn direction_field(v:&View,domain:i32,targets:Vec<Vector>)->DirectionField{
    let n=&v.w.nav;
    let mut distances=vec![f64::INFINITY;n.cells.len()];let mut heap=BinaryHeap::new();
    let mut seeds=Vec::new();
    for &pos in &targets{
        let (x,y)=road::cell((pos.0 as i32,pos.1 as i32));
        let (l,r,b,t)=if let Some(o)=v.snap.s.objects.iter().find(|o|live(o)&&o.object_type==6&&withdraw::vector(raw(o))==pos){
            let size=v.w.size(o.pointer_technotypeclass);(x-1,x+size.w,y-1,y+size.h)
        }else{(x,x,y,y)};
        for i in l..=r{for j in b..=t{
            let p=(i,j);if !march::allowed(v,p,domain){continue}
            let k=n.idx[&p]as usize;let cost=d(pos,mid(p));
            if !distances[k].is_finite(){seeds.push((k,cost));}
            if cost<distances[k]{distances[k]=cost;heap.push(Reverse((cost.to_bits(),p,k)));}
        }}
    }
    let mut result=DirectionField{domain,targets,obstacles:v.snap.obstacles().to_vec(),costs:vec![],
        origins:DirectionField::origins(v).collect(),
        #[cfg(test)] order:vec![],#[cfg(test)] instance:{
            use std::sync::atomic::{AtomicU64,Ordering};
            static NEXT:AtomicU64=AtomicU64::new(0);NEXT.fetch_add(1,Ordering::Relaxed)
        }};
    if !heap.is_empty()&&(1..=4).contains(&domain){
        let g=&v.w.ground;
        let graph=g.static_fields[(domain-1)as usize].get_or_init(||{
            let graph=match domain{2=>&g.maritime,3=>&g.flight,4=>&g.hover,_=>&g.edges};
            n.static_graph(graph).ok()
        });
        if let Some(graph)=graph{
            for (i,cost) in &mut seeds{*cost=distances[*i];}
            let blocked=if domain==3{&[][..]}else{v.snap.obstacles()};
            if let Ok((field,_order))=graph.distances(&seeds,blocked){
                result.costs=field;
                #[cfg(test)] {result.order=_order;}
                return result
            }
        }
    }
    #[cfg(test)] {result.order.extend(seeds.iter().map(|q|q.0 as i32));}
    while let Some(Reverse((bits,_,i)))=heap.pop(){
        let cost=f64::from_bits(bits);if cost!=distances[i]{continue}
        for &(j,step)in march::neighbors(v.w,i,domain,false){
            let total=cost+step;
            if total>=distances[j]||domain!=3&&v.snap.footprint().contains(&n.cells[j]){continue}
            #[cfg(test)] if !distances[j].is_finite(){result.order.push(j as i32);}
            distances[j]=total;heap.push(Reverse((total.to_bits(),n.cells[j],j)));
        }
    }
    result.costs=distances;
    result
}
// A post may be close across a cliff but very far by land. Preserve the post
// as first choice. The existing dispatch retry checks both the native path
// and the actual waypoint before committing to this intermediate cell.
// One more turn towards the same post when the original attempts failed,
// or when the engine repeatedly dropped an accepted pressure destination.
pub(super) fn post_turn<'a>(v:&View<'a>,u:&'a Object,a:&Action,goal:Pos,stalled:Option<Pos>)->Vec<Pos>{
    if a.purpose!=Purpose::Guard||!a.reason.ends_with(":frontier")||!a.tower_safe||a.target!=0||
        a.escaping||!a.threats.is_empty()||a.limits.cost.is_some()||a.limits.escape||a.limits.egress||
        a.limits.tower_exit||a.limits.guard_exit||a.limits.rerouted||a.limits.radiation||a.limits.contact||
        a.budget.is_some()||u.object_type!=15||u.movement_domain!=1||u.target_object!=0||!live(u)||
        u.deployed||u.deploying||u.undeploying||u.transporter!=0||u.pointer_house!=v.h.self_{return vec![]}
    let from=raw(u);
    let mut mask=v.snap.occupied.clone();mask.extend(&v.w.trees);
    if v.w.trees.contains(&point(u))&&!v.snap.occupied.contains(&point(u)){mask.remove(&point(u));}
    if let Some(cell)=stalled{mask.insert(cell);}
    if mask.contains(&road::cell(goal))||point(u)==road::cell(goal){return vec![]}
    let cover=Exposure::new(v,u);
    if !cover.defended()||!cover.point(from){return vec![]}
    let visible=|dest|march::direct_to(v,u,withdraw::vector(dest),Some(&mask));
    let edge=|a,b|cover.point(b)&&cover.segment(a,b)&&cover.rad_segment(a,b);
    let Some(path)=march::detour(v,u,goal,0.,&mask,&[],None,12000,f64::INFINITY,
        |a,b|(a!=from||visible(b))&&edge(a,b))else{return vec![]};
    let mut legs=vec![];
    for pt in path{
        if !visible(pt)||!edge(from,pt){break}
        if pt!=goal&&point(u)!=road::cell(pt){legs.push(pt);}
    }
    if stalled.is_none(){legs.reverse();}
    legs
}

pub(super) fn guard_approach(v:&View,u:&Object,t:&Exposure,a:&mut Action,path:&[Pos]){
    if u.object_type!=15||u.movement_domain!=1||u.deployed||u.deploying||u.undeploying||
        u.target_object!=0||a.target!=0||!a.tower_safe||!t.defended()||!t.radiation.is_empty(){return}
    let Step::Move{goal,alternatives,..}=&mut a.step else{return};
    if !alternatives.is_empty()||march::direct_to(v,u,withdraw::vector(*goal),None){return}
    let here=raw(u);
    let (x,y)=point(u);
    let clear=|p|!v.w.trees.contains(&road::cell(p))&&t.segment(here,p)&&t.point(p);
    if path.is_empty()&&march::on_own_foundation(v,u){
        // A previously assigned post can survive a building placement.
        // Only the first adjacent step off our own footprint is exceptional.
        for i in x-1..=x+1{for j in y-1..=y+1{
            let p=mid((i,j));
            if gap(here,p)>=0.6&&clear(p)&&march::foundation_exit(v,u,p){alternatives.push(p);}
        }}
        alternatives.sort_by_key(|&p|(gap(*goal,p).to_bits(),gap(here,p).to_bits(),p));
        a.limits.guard_exit=!alternatives.is_empty();
        return
    }
    if path.last()!=Some(goal)||path.len()<2{return}
    // Walk the same route only as far as its first turn. Never cross a
    // foundation or a firing sector in order to reach a later waypoint.
    let mut next=None;
    for &p in path{
        if v.w.trees.contains(&road::cell(p))||!march::direct_to(v,u,withdraw::vector(p),None)||
            !t.segment(here,p)||!t.point(p){break}
        if gap(here,p)>=0.6{next=Some(p);}
    }
    if let Some(p)=next{alternatives.push(p);return}
    // The grid edge from the cell centre can be diagonal even though the
    // actual subcell line clips the corner. Check both edges of the elbow.
    let (i,j)=road::cell(path[0]);
    if x==i||y==j||!clear(path[0]){return}
    for p in [mid((x,j)),mid((i,y))]{
        if gap(here,p)<0.6||!clear(p)||!march::direct_to(v,u,withdraw::vector(p),None){continue}
        let mut at=u.clone();at.coordinates=Some(ground::xy(p));
        if march::direct_to(v,&at,withdraw::vector(path[0]),None)&&t.segment(p,path[0]){
            alternatives.push(p);
        }
    }
}


fn tree_target(seas:&sea::Seas,land_targeting:i32,p:Pos)->bool{
    land_targeting!=1||!seas.land.contains_key(&p)||seas.sea_at.contains_key(&p)
}
#[cfg(test)]
#[test]
fn guard_tree_only_rules_out_known_dry_targets(){
    let map=NavalMapQuery{cells:(0..5).map(|x|NavalTerrainCell{
        x,y:3,land:matches!(x,0|2|3),water:matches!(x,1|2),bridge:x==3,..Default::default()
    }).collect(),..Default::default()};
    let seas=sea::Seas::new(&map);
    for mode in [1,0,2,1]{
        for x in 0..6{
            assert_eq!(tree_target(&seas,mode,(x,3)),mode!=1||x!=0);
        }
    }
}
impl Watch{
    pub(super) fn update(&mut self,v:&View,ctx:&contact::Awareness){
        if self.frame==Some(v.f)&&self.ground==v.w.ground.revision{return}
        self.frame=Some(v.f);self.directions=None;self.defenders.clear();
        self.pressure.clear();self.returns.clear();self.zones.clear();
        self.posts.retain(|p,g|!ctx.excluded.contains(p)&&v.snap.index.get(p).is_some_and(|u|live(u)&&u.unique_id==g.0&&ctx.owners.contains(&u.pointer_house)));
        self.support.retain(|p,s|!ctx.excluded.contains(p)&&v.snap.index.get(p).is_some_and(|u|live(u)&&u.unique_id==s.0&&ctx.owners.contains(&u.pointer_house)));
        let bases=buildings(v);
        let signature:Vec<_>=bases.iter().map(|b|{
            let size=v.w.size(b.pointer_technotypeclass);(b.pointer_self,b.unique_id,point(b),size.w,size.h)
        }).collect();
        let r=number_setting(v,"BaseRadius",6.);
        if self.ground!=v.w.ground.revision||self.buildings!=signature||r.to_bits()!=self.rad{
            self.ground=v.w.ground.revision;
            self.buildings=signature;self.revision+=1;self.rad=r.to_bits();self.candidates.clear();self.distances=None;
        }else if self.distances.as_ref().is_some_and(|d|!d.origins.iter().copied().eq(DirectionField::origins(v))){
            // Seeds expand around a building only at its exact raw coordinate.
            // Check this once per frame, including hostile buildings sharing a cell.
            self.distances=None;
        }
        let seen:HashSet<_>=v.enemy.iter().map(|o|o.pointer_self).collect();
        let inside:HashSet<_>=v.enemy.iter().filter(|o|bases.iter().any(|b|dist(v,raw(o),b)<=r||
            o.object_type!=6&&o.target_object==b.pointer_self&&v.in_range(o,b))).map(|o|o.pointer_self).collect();
        let mut marked=HashSet::new();self.actual.clear();
        for g in &v.snap.troops.list{
            if !g.members.iter().any(|p|inside.contains(p)){continue}
            for &p in &g.members{if seen.contains(&p)&&marked.insert(p){self.actual.push(p);}}
        }
        for t in &v.enemy{
            let p=t.pointer_self;
            if inside.contains(&p)&&marked.insert(p){self.actual.push(p);}
        }
        for &p in &self.actual{
            let o=v.snap.index[&p];
            if let Some(k)=self.history.iter_mut().find(|k|k.0==p){*k=(p,o.unique_id,v.f)}
            else{self.history.push((p,o.unique_id,v.f));}
        }
        let keep=(4.*number_setting(v,"EncounterReleaseFrames",150.))as u32;let boundary=r+number_setting(v,"EncounterReleaseRadius",22.);
        self.history.retain(|&(p,uid,f)|v.f.saturating_sub(f)<=keep&&enemy(v,p).is_some_and(|t|t.unique_id==uid&&bases.iter().any(|b|dist(v,raw(t),b)<=boundary)));
        self.invaders=self.actual.clone();
        for &(p,_,_)in &self.history{if marked.insert(p){self.invaders.push(p);}}
    }
    pub(super) fn positions(&mut self,v:&View,k:i32)->(u64,&[Pos],&[Pos]){
        self.points(v,k);self.direction(v);
        (self.revision,&self.candidates[&k],self.directions.as_deref().unwrap_or_default())
    }
    fn points(&mut self,v:&View,k:i32){
        if self.candidates.contains_key(&k){return}
        let r=f64::from_bits(self.rad);let m=r.ceil()as i32;
        let mut points=BTreeSet::new();
        for &(_,_,(x,y),width,height)in &self.buildings{
            for i in x-m..=x+width+m{for j in y-m..=y+height+m{
                let q=(i,j);
                if march::allowed(v,q,k){points.insert(mid(q));}
            }}
        }
        points.retain(|&p|{
            #[cfg(test)] RING_EVALUATIONS.with(|n|n.set(n.get()+self.buildings.len()));
            let distance=self.buildings.iter().map(|b|dist(v,p,v.snap.index[&b.0])).fold(f64::INFINITY,f64::min);
            distance>=r-2.&&distance<=r-0.4
        });
        self.candidates.insert(k,points.into_iter().collect());
    }
    fn direction(&mut self,v:&View){
        if self.directions.is_some(){return}
        let to_base=|u:&Object|self.buildings.iter().map(|b|dist(v,raw(u),v.snap.index[&b.0])).fold(f64::INFINITY,f64::min);
        let visible:HashSet<_>=v.enemy.iter().map(|u|u.pointer_self).collect();
        let nearest=v.snap.troops.list.iter().filter_map(|g|{
            let team:Vec<_>=g.members.iter().filter(|p|visible.contains(p)).map(|p|v.snap.index[p]).collect();
            let key=team.iter().map(|u|to_base(u).to_bits()).min()?;
            Some((key,g.id,team))
        }).min_by_key(|g|(g.0,g.1));
        self.directions=Some(if let Some((_,_,team))=nearest{team.iter().map(|u|raw(u)).collect()}else{
            v.enemy.iter().filter(|u|u.object_type==6).min_by_key(|t|(to_base(t).to_bits(),t.pointer_self))
                .map(|t|raw(t)).or_else(||v.snap.duel.and_then(|d|d.base).map(mid)).into_iter().collect()
        });
    }
    pub(super) fn post<'a>(&mut self,v:&View<'a>,u:&'a Object,reason:&str,returning:bool)->Action{
        #[cfg(test)]
        POST_LOG.with(|log|if let Some(log)=log.borrow_mut().as_mut(){log.push((u.pointer_self,reason.into(),returning))});
        let wait=|why:&str|{let mut a=Action::direct(Purpose::Guard,Step::Hold,0,&format!("{reason}:{why}"));a.safety=returning;a};
        if self.buildings.is_empty(){return wait("no reachable home")}
        let k=march::domain(v,u);
        self.points(v,k);self.direction(v);
        let points=&self.candidates[&k];let directions=self.directions.as_ref().unwrap();
        let t=Exposure::new(v,u);
        let mut reserved=HashMap::<Pos,u32>::new();
        for (&p,&(_,rev,kind,q))in &self.posts{
            if p!=u.pointer_self&&self.revision==rev&&k==kind{
                *reserved.entry(road::cell(q)).or_default()+=if v.snap.index.get(&p).is_some_and(|o|o.object_type==15){1}else{3};
            }
        }
        // A guard order targets a cell, not a particular infantry subcell.
        // Give each member a different post while a free post exists.
        let capacity=if u.object_type==15&&!maneuver_enabled(v,"SpreadInfantry"){3}else{1};
        let routes=if !returning&&!directions.is_empty(){
            Some(&DirectionField::get(&mut self.distances,v,k,directions).costs)
        }else{None};
        let rank=|p:Pos|{
            let distance=gap(raw(u),p);
            if let Some(routes)=routes{
                let n=v.w.nav.idx.get(&road::cell(p)).map_or(f64::INFINITY,|&j|routes[j as usize]);
                let direct=directions.iter().map(|&q|gap(p,q)).fold(f64::INFINITY,f64::min);
                (n.to_bits(),direct.to_bits(),distance.to_bits(),p)
            }else{(distance.to_bits(),0,0,p)}
        };
        let mut order:Vec<_>=points.iter().copied().filter(|&p|t.clear(withdraw::vector(p))).collect();
        let open=|&p:&Pos|reserved.get(&road::cell(p)).copied().unwrap_or(0)<capacity;
        if order.iter().any(open){order.retain(open);}
        order.sort_by_cached_key(|&p|rank(p));
        let old=self.posts.get(&u.pointer_self).copied();
        if let Some((_,rev,kind,q))=old.filter(|o|o.0==u.unique_id){
            if rev==self.revision&&kind==k{
                if let Some(i)=order.iter().position(|&p|p==q){
                    if f64::from_bits(rank(q).0)<=f64::from_bits(rank(order[0]).0)+0.75{order[..=i].rotate_right(1);}
                }
            }
        }
        let mut chosen=None;
        let mut path=None;
        if k==3||march::start(v,u){
            for q in order{
                path=march::detour(v,u,q,0.,&HashSet::new(),&[],None,12000,f64::INFINITY,|_,_|true);
                #[cfg(test)] POST_PATHS.with(|c|{let (n,m)=c.get();c.set((n+1,m+usize::from(path.is_none())))});
                #[cfg(test)] POST_ROUTES.with(|c|if let Some(a)=c.borrow_mut().as_mut(){
                    a.push((0,q));if path.is_none(){a.push((1,q));}
                });
                if path.is_some()||march::distance(v,u,q,0.,f64::INFINITY).is_finite(){
                    self.posts.insert(u.pointer_self,(u.unique_id,self.revision,k,q));chosen=Some(q);break
                }
            }
        }
        let fallback=old.filter(|m|m.0==u.unique_id&&contact::home(v,v.h.self_,m.3)&&t.clear(withdraw::vector(m.3)));
        let Some(goal)=chosen.or_else(||fallback.map(|s|s.3))else{return wait("no reachable guard point")};
        let mut a=Action::direct(Purpose::Guard,Step::toward(u,goal,0.,true,0.),0,&format!("{reason}:frontier"));
        if matches!(a.step,Step::Move{..})&&t.defended(){a.tower_safe=t.segment(raw(u),goal);}
        a.safety=returning;
        if returning&&chosen.is_some(){
            let targets:Vec<_>=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
            a.target=contact::best(v,u,&targets,"",f64::INFINITY,true,false,None).map_or(0,|t|t.pointer_self);
        }
        guard_approach(v,u,&t,&mut a,path.as_deref().unwrap_or_default());
        a
    }
}

pub(super) fn warning(v:&View,ctx:&contact::Awareness,u:&Object,t:&Object)->f64{
    // A view fixes this frame, its settings and its observed units. A projected
    // copy with the same object ID cannot reuse the observed unit's radius.
    let pair=(u.pointer_self,t.pointer_self);
    let observed=|o:&Object|v.snap.index.get(&o.pointer_self).is_some_and(|&a|std::ptr::eq(a,o));
    if !observed(u)||!observed(t){
        v.warning_pairs.borrow_mut().remove(&pair);
        return warning_radius(v,ctx,u,t)
    }
    let a=ctx.previous.get(&pair.0).copied();
    let b=ctx.previous.get(&pair.1).copied();
    if let Some(&(x,y,radius))=v.warning_pairs.borrow().get(&pair){
        if a==x && b==y{return radius}
    }
    let radius=warning_radius(v,ctx,u,t);
    let mut entries=v.warning_pairs.borrow_mut();
    if entries.len()<4096 || entries.contains_key(&pair){entries.insert(pair,(a,b,radius));}
    radius
}
fn warning_radius(v:&View,ctx:&contact::Awareness,u:&Object,t:&Object)->f64{
    let reach=formation::weapon(v,u,t).unwrap_or(0.).max(formation::weapon(v,t,u).unwrap_or(0.));
    let base=number_setting(v,"EncounterRadius",12.).max(reach+number_setting(v,"FormationTriggerMargin",6.));
    let (a,b)=(raw(u),raw(t));let length=gap(a,b);
    if length>0.{
        if let (Some((x,y)),Some((i,j)))=(contact::velocity(v.f,&ctx.previous,u),contact::velocity(v.f,&ctx.previous,t)){
            let closing=((x-i)*(b.0-a.0)as f64+(y-j)*(b.1-a.1)as f64)/(length*256.*256.);
            return base+(closing*45.).clamp(0.,6.)
        }
    }
    base
}
fn inside(f:Vector,pos:Pos,w:i32,h:i32,r:f64)->bool{
    let x=pos.0 as f64;let y=pos.1 as f64;
    let (i,j)=(f.0/256.,f.1/256.);
    (x-i).max(i-x-w as f64).max(0.).hypot((y-j).max(j-y-h as f64).max(0.))<=r
}
impl Watch{
    pub(super) fn publish(&mut self,v:&View,ctx:&contact::Awareness,active:&[&Object],returning:&[&Object],fights:&HashSet<(Key,Key)>){
        self.pressure=active.iter().map(|u|id(u)).collect();self.returns=returning.iter().map(|u|id(u)).collect();
        self.zones.clear();if active.is_empty(){return}
        let encounter=number_setting(v,"EncounterRadius",12.);
        let radius=number_setting(v,"FormationRadius",8.);
        let margin=number_setting(v,"FormationTriggerMargin",6.);
        for &t in &v.enemy{
            if v.w.profile(t).is_none(){continue}
            for &u in active{
                let distance=if t.object_type==6{dist(v,raw(u),t)}else{gap(raw(u),raw(t))};
                let extra=if fights.contains(&(id(u),id(t))){radius}else{0.};
                if distance>encounter.max(radius_max(v,t,u)+margin)+6.+extra{continue}
                let r=warning(v,ctx,u,t)+extra;
                if distance<=r&&(!contact::arms(v,u,t,true).is_empty()||!contact::arms(v,t,u,true).is_empty()){
                    self.zones.entry(t.pointer_self).or_default().push((raw(u),r));
                }
            }
        }
    }
    fn supports(&self,v:&View,t:&Object,f:Vector)->bool{
        let r=f64::from_bits(self.rad);
        self.buildings.iter().any(|b|inside(f,b.2,b.3,b.4,r))||
            self.pressure.iter().any(|&(p,_)|d(f,raw(v.snap.index[&p]))<=r)||
            self.zones.get(&t.pointer_self).is_some_and(|z|z.iter().any(|&(q,r)|d(f,q)<=r))
    }
    pub(super) fn attack<'a>(&self,v:&View<'a>,ctx:&contact::Awareness,u:&'a Object,foes:&[Ptr],reason:&str,pressure:bool)->Option<(&'a Object,Action)>{
        let mut pending:Vec<_>=foes.iter().map(|p|v.snap.index[p]).filter(|t|fireable(v,u,t)).collect();
        while !pending.is_empty(){
            let t=contact::best(v,u,&pending,"",f64::INFINITY,false,false,None)?;
            pending.retain(|e|e.pointer_self!=t.pointer_self);
            let shot=timing::firing(v,u,t,&ctx.owners);
            #[cfg(test)] SHOT_CHECK.with(|l|if let Some(q)=l.borrow_mut().as_mut(){
                q.push((t.pointer_self,shot.as_ref().map(|s|(s.cost,s.goal,s.stop))));
            });
            let Some(fire)=shot else{continue};
            if v.in_range(u,t)&&fire.cost<=0.6{
                return Some((t,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,reason)))
            }
            if pressure&&!self.supports(v,t,timing::approach_point(raw(u),fire.goal,fire.stop)){continue}
            let (target,stop)=withdraw::defense_goal(v,u,fire.goal,fire.stop);
            let step=Step::toward(u,target,stop,false,0.);
            let ptr=if matches!(step,Step::Hold){0}else{t.pointer_self};
            return Some((t,Action::direct(Purpose::Guard,step,ptr,reason)))
        }
        None
    }
    pub(super) fn field_units(&mut self,v:&View,tanks:&[&Object],squads:&[Squad]){
        self.field.clear();
        self.leading.clear();
        self.legs.retain(|_,&mut (_,f,_,_)|v.f.saturating_sub(f)<24);
        if !maneuver_enabled(v,"ReinforceField")||tanks.is_empty(){return}
        let returning:HashSet<_>=squads.iter().filter(|s|s.retreat||s.home||s.state.escape||s.state.released||
            s.state.regroup||s.state.pressure.returning).flat_map(|s|s.members.iter().copied()).collect();
        let outside:Vec<_>=tanks.iter().copied().filter(|u|u.movement_domain==1&&!u.airborne&&
            !returning.contains(&u.pointer_self)&&!contact::home(v,u.pointer_house,raw(u))).collect();
        for s in squads.iter().filter(|s|s.launched||s.state.encounter){
            self.leading.extend(s.members.difference(&s.rear).copied());
        }
        for &u in &outside{
            let n=outside.iter().filter(|t|t.pointer_house==u.pointer_house&&gap(raw(t),raw(u))<=6.).count();
            self.field.push((u.pointer_self,n));
        }
    }
    pub(super) fn foot_support(&mut self,units:Vec<&Object>){
        for &u in &units{
            if units.iter().filter(|t|t.pointer_house==u.pointer_house&&gap(raw(t),raw(u))<=6.).take(3).count()==3{
                self.field.push((u.pointer_self,3));
                self.leading.insert(u.pointer_self);
            }
        }
    }
    fn short_leg(&mut self,v:&View,u:&Object,cover:&Exposure,anchor:Key,pos:Pos,stop:f64)->Option<Step>{
        let clear=|q|cover.point(q)&&cover.segment(raw(u),q)&&cover.rad_segment(raw(u),q)&&
            march::direct_to(v,u,withdraw::vector(q),None);
        let prior=self.legs.get(&id(u)).filter(|&&(lead,frame,old,q)|lead==anchor&&v.f.saturating_sub(frame)<24&&
            gap(old,pos)<3.&&gap(raw(u),q)>1.25&&clear(q));
        let goal=if let Some(&(_,_,_,q))=prior{q}else{
            let path=march::detour(v,u,pos,stop,&HashSet::new(),&[],None,12000,f64::INFINITY,
                |a,b|cover.segment(a,b)&&cover.rad_segment(a,b))?;
            let q=path.into_iter().take_while(|&q|gap(raw(u),q)<=7.)
                .filter(|&q|point(u)!=road::cell(q)&&clear(q)).last()?;
            self.legs.insert(id(u),(anchor,v.f,pos,q));q
        };
        Some(Step::toward(u,goal,0.,true,0.))
    }
    // Only pick a larger group. Two stragglers must never turn back to
    // retrieve one another. Use a short leg so the rendezvous can move.
    fn follow(&mut self,v:&View,u:&Object,minimum:usize,squad:Option<&Squad>,reason:&str)->Option<Action>{
        let mut leads:Vec<_>=self.field.iter().filter_map(|&(p,n)|{
            let t=*v.snap.index.get(&p)?;
            if p==u.pointer_self||t.pointer_house!=u.pointer_house||n<minimum||!self.leading.contains(&p)||
                squad.is_some()&&t.object_type==15{return None}
            let same=squad.is_some_and(|s|s.members.contains(&p));
            Some((!same,gap(raw(u),raw(t)).to_bits(),p,raw(t)))
        }).collect();
        if leads.is_empty(){return None}
        leads.sort_unstable();
        let cover=Exposure::new(v,u);
        let mut checked=Vec::new();
        for (_,_,p,pos) in leads{
            if checked.iter().any(|&q|gap(q,pos)<4.){continue}
            if checked.len()>=3{break}
            checked.push(pos);
            let anchor=id(v.snap.index[&p]);
            let step=if gap(raw(u),pos)<=3.{Step::Hold}
                else if let Some(step)=self.short_leg(v,u,&cover,anchor,pos,2.5){step}else{continue};
            let mut a=Action::direct(Purpose::Join,step,0,reason);
            a.squad=squad.map_or(0,|s|s.id);
            return Some(a)
        }
        None
    }
    fn tree(&self,v:&View,u:&Object,reason:&str)->Option<Action>{
        let cat=&v.w.catalog;
        if v.w.tree_objects.is_empty(){return None}
        let profile=v.w.profile(u)?;
        if !profile.weapons.iter().any(|a|cat.get(cat.get(&a.name,"Warhead"),"Wood").eq_ignore_ascii_case("yes")){return None}
        let candidates=v.guard_trees.get_or_init(||v.w.tree_objects.iter().enumerate().filter(|(_,t)|{
            !t.immune&&self.buildings.iter().any(|b|{
                #[cfg(test)] WOOD_DISTANCE.with(|n|n.set(n.get()+1));
                dist(v,(t.x,t.y),v.snap.index[&b.0])<=f64::from_bits(self.rad)
            })
        }).map(|(i,_)|i).collect());
        // Current target, tie order and the reachability check belong to each guard.
        let mut trees:Vec<_>=candidates.iter().map(|&i|&v.w.tree_objects[i]).collect();
        trees.sort_by_key(|t|(t.pointer!=u.target_object,gap(raw(u),(t.x,t.y)).to_bits()));
        let reach=(radius(v,u)-0.5).max(1.);
        trees.into_iter().find(|t|{
            // A Wood warhead can still belong to a weapon that cannot target land.
            // Keep the shared candidate list intact for guards with other weapons.
            if !tree_target(&v.w.seas,profile.land,road::cell((t.x,t.y))){return false}
            #[cfg(test)] WOOD_ROUTES.with(|q|q.borrow_mut().push((t.x,t.y)));
            march::distance(v,u,(t.x,t.y),reach,f64::INFINITY).is_finite()
        })
            .map(|t|Action::direct(Purpose::Tree,Step::Attack,t.pointer,&format!("{reason}:clear tree")))
    }
    pub(super) fn guard<'a>(&mut self,v:&View<'a>,ctx:&contact::Awareness,u:&'a Object,reason:&str,naval:bool,frontier:bool)->Action{
        let p=u.pointer_self;
        if !self.actual.is_empty(){
            if let Some((_,a))=self.attack(v,ctx,u,&self.actual,&format!("{reason}:defend invasion"),false){
                self.support.remove(&p);return a
            }
        }
        if let Some((_,k,going))=self.support.get_mut(&p){
            *going|=self.returns.contains(k)||!self.pressure.contains(k);
            if *going&&!contact::home(v,v.h.self_,raw(u)){return self.post(v,u,&format!("{reason}:pressure return"),true)}
        }
        self.support.remove(&p);
        let r=f64::from_bits(self.rad);
        let mut idle=true;
        if !frontier&&!naval&&!self.pressure.is_empty(){
            let foes:Vec<_>=v.enemy.iter().filter(|t|self.zones.contains_key(&t.pointer_self)||
                self.pressure.iter().any(|&(q,_)|gap(raw(t),raw(v.snap.index[&q]))<=r)).map(|t|t.pointer_self).collect();
            idle=foes.is_empty();
            if let Some((target,a))=self.attack(v,ctx,u,&foes,&format!("{reason}:defend pressure"),true){
                let protected=self.pressure.iter().min_by_key(|&&(q,_)|{
                    let pos=raw(v.snap.index[&q]);let distance=gap(raw(target),pos);
                    let relevant=distance<=r||self.zones.get(&target.pointer_self).is_some_and(|z|z.iter().any(|&(point,_)|gap(pos,point)<0.01));
                    (!relevant,distance.to_bits(),q)
                }).unwrap();
                self.support.insert(p,(u.unique_id,*protected,false));return a
            }
        }
        if !frontier&&self.actual.is_empty()&&idle{
            let land=!naval&&u.movement_domain==1&&maneuver_enabled(v,"ReinforceField");
            let inside=!land||contact::home(v,u.pointer_house,raw(u));
            let reserve=matches!(reason,"await minimum"|"await sufficient field force");
            if land&&(reserve||matches!(reason,"T1TANK:no feasible target"|"T1TANK:unreachable objective")){
                if let Some(t)=clash::immediate(v,u,&v.enemy,None){
                    return Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"T1TANK:reserve fire")
                }
            }
            if land&&!self.leading.is_empty()&&!self.leading.contains(&p)&&
                (reason.starts_with("MEIQIU1")||reason=="await minimum"||reserve&&inside||
                 reason=="DUMMY"&&u.object_type==1&&radius(v,u)>0.&&u.transporter==0){
                if let Some(a)=self.follow(v,u,2,None,&format!("{reason}:cover field")){return a}
            }
            // A temporarily empty target list after a kill is not a reason
            // to send the entire front across the map to chop one tree.
            if inside{
                if let Some(a)=self.tree(v,u,reason){return a}
            }
        }
        self.post(v,u,reason,false)
    }
}
fn radius_max(v:&View,t:&Object,u:&Object)->f64{radius(v,t).max(radius(v,u))}
pub(super) fn leave(v:&View,u:&Object,a:&Action)->bool{
    if a.safety||!matches!(a.step,Step::Hold)||!a.reason.ends_with(":no reachable guard point")||
        !matches!(u.current_mission,1|2|11)||u.current_mission==1&&!v.w.tree_objects.iter().any(|t|t.pointer==u.target_object){return false}
    let (x,y)=point(u);
    v.snap.s.objects.iter().any(|b|{
        if !live(b)||b.object_type!=6||b.pointer_house!=u.pointer_house||v.w.catalog.get(v.w.name(b),"Factory")!="UnitType"{return false}
        let (i,j)=point(b);let size=v.w.size(b.pointer_technotypeclass);
        x>=i&&x<i+size.w&&y>=j&&y<j+size.h
    })
}
impl Director{
    // A distant member still in contact may keep the entire squad in retreat.
    // Let a detached pair that has already escaped keep retiring, never chase
    // the last member back into the fight. New threats still take precedence.
    fn return_disengaged(&mut self,v:&View,tanks:&[&Object],out:&mut Actions){
        let mut waiting=HashMap::new();
        if maneuver_enabled(v,"ReinforceField"){
            for &u in tanks{
                let p=u.pointer_self;
                let Some(a)=out.get_mut(&p).filter(|a|a.reason=="T1TANK:await squad disengagement"&&
                    a.purpose==Purpose::Withdrawal&&matches!(a.step,Step::Hold)&&a.target==0)else{continue};
                if u.movement_domain!=1||u.airborne||special(v,u)||u.target_object!=0||
                    self.awareness.priority.contains(&p)||self.watch.defenders.contains(&p)||
                    contact::home(v,u.pointer_house,raw(u))||!withdraw::threats(v,&[u]).is_empty(){continue}
                let old=self.watch.disengaged.get(&id(u)).copied().filter(|&(owner,_,_,_)|owner==u.pointer_house);
                if !old.is_some_and(|o|o.3)&&(u.speed_percentage!=0.||tanks.iter().filter(|t|
                    t.pointer_house==u.pointer_house&&gap(raw(u),raw(t))<=6.).take(3).count()>=3){continue}
                let state=old.filter(|&(_,q,_,moving)|moving||gap(raw(u),q)<0.5)
                    .unwrap_or((u.pointer_house,raw(u),v.f,false));
                waiting.insert(id(u),state);
                if v.f.saturating_sub(state.2)<45{continue}
                let Some(home)=withdraw::home(v,u)else{continue};
                let cover=Exposure::new(v,u);
                let Some(step)=self.watch.short_leg(v,u,&cover,id(home),raw(home),4.)else{continue};
                if !matches!(step,Step::Move{..}){continue}
                waiting.insert(id(u),(state.0,state.1,state.2,true));
                // The old escape slot is behind us. Do not recall the tank to
                // that slot on the next disengagement check.
                self.fallback.goals.remove(&p);
                a.step=step;a.reason="T1TANK:disengaged return".into();a.safety=true;
            }
        }
        self.watch.disengaged=waiting;
    }
    pub(super) fn rejoin_stalled(&mut self,v:&View,tanks:&[&Object],out:&mut Actions){
        self.return_disengaged(v,tanks,out);
        if self.watch.leading.is_empty(){self.watch.stalled.clear();return}
        let mut stalled=HashMap::new();
        for &u in tanks{
            let p=u.pointer_self;
            if self.awareness.priority.contains(&p)||self.watch.defenders.contains(&p)||special(v,u)||
                u.target_object!=0||!matches!(u.current_mission,0|2|5|13){continue}
            let Some(&(_,n))=self.watch.field.iter().find(|&&(t,n)|p==t&&n<=2)else{continue};
            let squad=self.roster.squads.iter().find(|s|s.members.contains(&p));
            if squad.is_some_and(|s|s.home||s.retreat||s.state.escape||s.state.released||s.state.regroup||
                s.state.pressure.returning||s.state.radiation){continue}
            if out.get(&p).is_some_and(|a|a.safety||a.escaping||a.stationary||a.limits.egress||a.limits.crush||
                a.limits.toggle.is_some()||a.target!=0||!matches!(a.purpose,Purpose::Join|Purpose::Assemble|Purpose::Rally|Purpose::Guard|Purpose::Advance)){continue}
            // Keep the short rescue leg when the engine starts moving.
            // Otherwise the previous hold can cancel it one tick later.
            let old=self.watch.stalled.get(&id(u)).copied().filter(|&(owner,_,_)|owner==u.pointer_house);
            let continuing=old.is_some_and(|(_,_,f)|v.f.saturating_sub(f)>=45)&&
                self.watch.legs.get(&id(u)).is_some_and(|&(_,_,_,q)|gap(raw(u),q)>1.25);
            if !continuing&&u.speed_percentage!=0.{continue}
            let state=old.filter(|&(_,q,_)|continuing||gap(raw(u),q)<0.5).unwrap_or((u.pointer_house,raw(u),v.f));
            stalled.insert(id(u),state);
            if v.f.saturating_sub(state.2)<45||v.enemy.iter().any(|t|v.in_range(u,t)||v.in_range(t,u)){continue}
            if let Some(a)=self.watch.follow(v,u,n+1,squad,"T1TANK:rejoin field"){out.insert(p,a);}
        }
        self.watch.stalled=stalled;
    }
    // A base need not have been deployed yet. When the point tank already
    // has a shot, nearby free guns can close a short gap without waiting
    // for a strategic objective. Never borrow distant strength for this.
    pub(super) fn reserve_support<'a>(&self,v:&View<'a>,reserve:&[&'a Object],out:&mut Actions)->Result<()>{
        if reserve.len()<2||!maneuver_enabled(v,"PressAdvantage"){return Ok(())}
        let mut considered=HashSet::new();
        for &lead in reserve{
            let Some(a)=out.get(&lead.pointer_self).filter(|a|a.reason=="T1TANK:reserve fire"&&!a.safety)else{continue};
            let Some(t)=enemy(v,a.target)else{continue};
            if t.object_type==6||t.airborne||!considered.insert((lead.pointer_house,t.pointer_self))||
                contact::home(v,lead.pointer_house,raw(lead)){continue}
            let mut join=Vec::new();
            let mut team=Vec::new();
            for &u in reserve{
                let p=u.pointer_self;
                if u.pointer_house!=lead.pointer_house||u.movement_domain!=1||special(v,u)||gap(raw(lead),raw(u))>6.||
                    self.awareness.priority.contains(&p)||self.watch.defenders.contains(&p){continue}
                let Some(order)=out.get(&p).filter(|a|!a.safety&&!a.escaping&&!a.limits.egress)else{continue};
                if order.reason=="T1TANK:reserve fire"{team.push(u);continue}
                if !matches!(order.purpose,Purpose::Guard|Purpose::Tree)||!order.reason.starts_with("await ")||
                    order.reason.contains(":defend")||contact::home(v,u.pointer_house,raw(u)){continue}
                let reach=contact::reach(v,u,t,false);
                if reach<=0.||gap(raw(u),raw(t))>reach+4.5{continue}
                let Some(fire)=timing::firing(v,u,t,&self.awareness.owners)else{continue};
                if fire.cost>5.{continue}
                let order=clash::engage(v,u,t,&self.awareness.owners,"T1TANK:reserve support");
                if !matches!(order.step,Step::Move{..}|Step::Attack){continue}
                team.push(u);join.push((p,order));
            }
            if join.is_empty()||team.len()<2{continue}
            let mut threats=contact::engagement(v,&self.awareness,&team,&[t]);
            if !threats.iter().any(|o|o.pointer_self==t.pointer_self){threats.push(t);}
            if contact::compare(v,&self.awareness,&team,&threats,true,true,None)?.is_some_and(|g|g>=1){
                out.extend(join);
            }
        }
        Ok(())
    }
    // A full-information match normally has a target by the first launch.
    // With shroud, only an otherwise idle, ready formation can search for it.
    // The normal combat planner takes over as soon as contact is made.
    fn scout_base(&self,v:&View,reserve:&[&Object],all:&Members,out:&mut Actions){
        let Some(base)=v.snap.duel.filter(|d|d.full_map).and_then(|d|d.base) else{return};
        if !v.enemy.is_empty()||!self.watch.actual.is_empty()||!self.watch.pressure.is_empty()||
            !self.roster.squads.is_empty(){return}
        let mut free=reserve.iter().copied().filter(|u|{
            let p=&u.pointer_self;
            !out.contains_key(p)&&!self.watch.defenders.contains(p)&&!self.awareness.excluded.contains(p)&&
                !self.awareness.priority.contains(p)&&all.get(p).is_some_and(|m|m.mobile)&&
                self.env.reach.connected(v,point(u),base)
        }).collect::<Vec<_>>();
        if !ready(free.iter().filter_map(|u|all.get(&u.pointer_self))){return}
        free.sort_unstable_by_key(|u|u.pointer_self);
        let end=withdraw::vector(mid(base));
        let heading=withdraw::forward(withdraw::vector(mid(v.home)),end);
        let slots=formation::rows(end,heading,free.len(),formation::width(free.len()),1.5,-2.);
        for (u,slot) in free.into_iter().zip(slots){
            let cell=road::cell(withdraw::coordinates(slot));
            let goal=if march::allowed(v,cell,march::domain(v,u))&&self.env.reach.connected(v,point(u),cell){cell}else{base};
            let step=Step::toward(u,mid(goal),0.,true,0.);
            let mut a=Action::direct(Purpose::Advance,step,0,"T1TANK:scout base");
            a.limits.attack_move=true;
            out.insert(u.pointer_self,a);
        }
    }
    pub(super) fn guard_tanks<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,out:&mut Actions)->Result<()>{
        let assigned:HashSet<_>=self.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect();
        let reserve:Vec<_>=tanks.iter().copied().filter(|u|!assigned.contains(&u.pointer_self)).collect();
        self.scout_base(v,&reserve,all,out);
        let reason=if ready(reserve.iter().filter_map(|u|all.get(&u.pointer_self))){"await sufficient field force"}else{"await minimum"};
        for &u in &reserve{
            let p=u.pointer_self;if out.contains_key(&p){continue}
            let a=self.watch.guard(v,&self.awareness,u,reason,false,false);
            if !leave(v,u,&a){out.insert(p,a);}
        }
        self.reserve_support(v,&reserve,out)
    }
    pub(super) fn refresh_guards(&mut self,v:&View,out:&mut Actions){
        for (&p,a) in out.iter_mut(){
            if let Some((why,_))=a.reason.split_once(":defend pressure"){
                *a=self.watch.guard(v,&self.awareness,v.snap.index[&p],why,false,false);
            }
        }
    }
}

#[test]
fn shrouded_scouting_only_uses_free_ready_tanks(){
    let w=crate::brain::expansion::tests::fixture_world();
    let player=|self_,array_index|House{self_,array_index,faction:"Russians".into(),type_array_index:8,..Default::default()};
    let s=GameState{houses:vec![player(1,1),player(2,2)],objects:(1..=3).map(|id|Object{
        pointer_self:id,unique_id:id,pointer_house:1,pointer_technotypeclass:8,object_type:1,movement_domain:1,
        coordinates:Some(ground::xy(mid((10,id as i32+10)))),on_map:true,health:100,..Default::default()
    }).collect(),..Default::default()};
    let intel=Default::default();
    let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    snap.duel=Some(DuelGeometry{enemy:2,base:Some((180,40)),full_map:true});
    let mut director=Director::default();
    let mut v=View::build(&snap,&s.houses[0]);
    director.env.reach=Connectivity::build(&fronts::Map::land(&v,false));
    let tanks=s.objects.iter().collect::<Vec<_>>();
    let all=tanks.iter().map(|u|(u.pointer_self,Member{uid:u.unique_id,at:raw(u),
        cost:900,min:Minimum::Count(2),mobile:true,hover:false})).collect::<Members>();
    let mut orders=Actions::default();
    director.scout_base(&v,&tanks[..1],&all,&mut orders);
    assert!(orders.is_empty());
    director.watch.defenders.insert(1);
    director.scout_base(&v,&tanks,&all,&mut orders);
    assert_eq!(orders.len(),2);
    assert!(!orders.contains_key(&1));
    assert!(orders.values().all(|a|a.target==0&&a.limits.attack_move&&matches!(a.step,Step::Move{..})));
    orders.clear();
    v.enemy.push(tanks[0]);
    director.scout_base(&v,&tanks,&all,&mut orders);
    assert!(orders.is_empty());
}

impl Director{
    fn counterattack<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],out:&Actions)->Result<HashSet<Ptr>>{
        if !yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){return Ok(HashSet::new())}
        let available:HashSet<_>=tanks.iter().filter(|u|!out.contains_key(&u.pointer_self)).map(|u|u.pointer_self).collect();
        let join=number_setting(v,"ReinforcementRadius",12.);
        let contact=number_setting(v,"EncounterRadius",12.);
        let mut choices=vec![];
        for s in &self.roster.squads{
            if s.state.task!=Assignment::Direction||s.state.released||s.retreat{continue}
            let Some(b)=enemy(v,s.target).filter(|b|b.object_type==6&&s.state.identity==Some(at(b)))else{continue};
            let body:Vec<_>=s.members.difference(&s.rear).filter(|p|available.contains(p)).map(|p|v.snap.index[p]).collect();
            let local=body.iter().copied().filter(|&u|!contact::home(v,v.h.self_,raw(u))&&
                (dist(v,raw(u),b)<=12.||gap(raw(u),mid(s.gate))<=8.)&&!v.eligible(u,b).is_empty()&&
                Exposure::new(v,u).radiation.iter().all(|&(pos,r)|d(pos,raw(u))>=r));
            let Some(lead)=local.min_by_key(|u|dist(v,raw(u),b).to_bits())else{continue};
            if !v.in_range(lead,b)&&!march::distance(v,lead,raw(b),3.,22.).is_finite(){continue}
            let team:Vec<_>=body.into_iter().filter(|o|gap(raw(lead),raw(o))<=join).collect();
            let foes:Vec<_>=v.enemy.iter().copied().filter(|&t|t.pointer_self!=s.target&&
                (gap(raw(lead),raw(t))<=contact||dist(v,raw(t),b)<=8.)&&
                (formation::weapon(v,t,lead).is_some_and(|r|r>0.)||v.w.name(t)=="DESO")).collect();
            if !foes.is_empty()&&contact::compare(v,&self.awareness,&team,&foes,true,false,None)?.is_none_or(|g|g<0){continue}
            choices.push(((Some(s.id)!=self.watch.counter,dist(v,raw(lead),b).to_bits(),Reverse(team.len()),s.id),team));
        }
        if let Some(((_,_,_,sid),team))=choices.into_iter().min_by_key(|g|g.0){
            self.watch.counter=Some(sid);return Ok(team.iter().map(|u|u.pointer_self).collect())
        }
        self.watch.counter=None;Ok(HashSet::new())
    }
    pub(super) fn defend<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],out:&mut Actions)->Result<()>{
        self.watch.update(v,&self.awareness);
        let troops:Vec<_>=tanks.iter().copied().filter(|u|!self.awareness.priority.contains(&u.pointer_self)).collect();
        let assigned:HashSet<_>=self.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect();
        let mut foes=self.watch.invaders.clone();
        if foes.iter().all(|p|v.w.name(v.snap.index[p])=="DESO"){
            foes.retain(|p|troops.iter().any(|&u|fireable(v,u,v.snap.index[p])));
        }
        let keep=if foes.is_empty(){self.watch.counter=None;HashSet::new()}else{self.counterattack(v,&troops,out)?};
        if !foes.is_empty(){
            for u in troops{
                let p=u.pointer_self;
                if keep.contains(&p)||self.watch.actual.is_empty()&&!assigned.contains(&p){continue}
                if let Some((_,a))=self.watch.attack(v,&self.awareness,u,&foes,"T1TANK:defend invasion",false){
                    self.watch.defenders.insert(p);self.fallback.goals.remove(&p);self.rendezvous.remove(&p);out.insert(p,a);
                }
            }
        }
        let defenders=&self.watch.defenders;
        for s in &mut self.roster.squads{
            if s.members.iter().any(|p|keep.contains(p)){
                s.members.retain(|p|!defenders.contains(p));s.rear.retain(|p|!defenders.contains(p));
            }
            let defending=s.members.iter().any(|p|defenders.contains(p));
            if defending||s.home{
                let a=&mut s.state;
                a.battle=None;a.route=march::Route::default();a.avoid.clear();
                a.commitment=None;a.regroup=false;a.engaged=false;a.encounter=false;
                a.layout=Default::default();a.exit=Default::default();a.released=false;
                self.awareness.formations.remove(&s.id);s.retreat=false;
            }
            s.home=defending;
        }
        Ok(())
    }
}

#[cfg(test)]
impl Watch{
    pub(super) fn observed_pressure(&self)->(Vec<Ptr>,Vec<Ptr>,Vec<(Ptr,Vec<(Pos,f64)>)>){
        let mut returning=self.returns.iter().map(|t|t.0).collect::<Vec<_>>();
        returning.sort_unstable();
        let mut zones=self.zones.iter().map(|(&p,v)|(p,v.clone())).collect::<Vec<_>>();
        zones.sort_by_key(|t|t.0);
        (self.pressure.iter().map(|k|k.0).collect(),returning,zones)
    }
}

#[test]
fn front23_counter_raid_at_other_yard() {
    use serde_json::Value;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T {serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,dir))=crate::brain::directions::tests::replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-counter.json.gz")).unwrap();
    let rows:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    coordination::tests::map(&mut w,false);
    let mut count=0;
    let mut bad=BTreeMap::new();
    let mut groups=BTreeMap::new();
    for row in &rows {
        let state=coordination::tests::state(&mut w,row);
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        let tanks=dec::<Vec<Ptr>>(&row["ours"]).into_iter().map(|p|snap.index[&p]).collect::<Vec<_>>();
        for c in row["cases"].as_array().unwrap() {
            count+=1;
            let mut planning=Director::default();
            planning.watch.counter=dec(&c[1]);
            for q in c[3].as_array().unwrap() {
                let mut s=Squad{id:dec(&q[0]),target:dec(&q[1]),gate:dec(&q[3]),members:dec(&q[4]),
                    rear:dec(&q[5]),launched:true,retreat:q[7]=="retreating",..Default::default()};
                s.state.task=if q[6]=="direction"{Assignment::Direction}else{Assignment::Field};
                s.state.released=q[7]=="released";
                s.state.identity=Some(dec(&q[2]));
                planning.roster.squads.push(s);
            }
            let out:Actions=dec::<Vec<Ptr>>(&c[2]).into_iter().map(|p|(p,Action::direct(Purpose::Guard,Step::Hold,0,"busy"))).collect();
            let mut actual=planning.counterattack(&v,&tanks,&out).unwrap().into_iter().collect::<Vec<_>>();
            actual.sort_unstable();
            *groups.entry(planning.watch.counter).or_insert(0)+=1;
            if planning.watch.counter!=dec(&c[4])||actual!=dec::<Vec<Ptr>>(&c[5]) {
                let name=row["name"].to_string();
                let hits=bad.entry(name.clone()).or_insert(0);
                if *hits==0{eprintln!("counter {name} mod {} prior {} expected {} {} grade {} got {:?} {:?}",c[0],c[1],c[4],c[5],c[6],planning.watch.counter,actual)}
                *hits+=1;
            }
        }
    }
    eprintln!("counter raid {} groups {:?} errors {:?}",count,groups,bad);
    assert_eq!(count,1911);
    assert!(bad.is_empty());
}

#[cfg(test)]
#[test]
fn gate26_guard_shots(){
    use serde_json::{Value,json};
    use std::{fs,path::{Path,PathBuf}};
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let base=PathBuf::from(root);
    let dir=base.join("双对话续工_20261227/A/opening/valley-w1a");
    let record:Value=serde_json::from_slice(&fs::read(dir.join("trace-a.json")).unwrap()).unwrap();
    let room=base.join("rooms/cross24-valley-force-w1-a");
    let load=|name:&str|fs::read(room.join(name)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let naval=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&naval).unwrap();
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let head=fs::read(dir.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(head.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&init);
    let mut results=vec![];let mut wrong=vec![];
    for example in record["details"].as_array().unwrap(){
        let frame=example[0].as_u64().unwrap()as u32;
        let uid=example[1].as_u64().unwrap()as u32;
        let f=GameState::decode(&*fs::read(dir.join(format!("{frame}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel{frame,..Default::default()};
        let snap=Snap::new(&intel,&w,&f,&[],[0;4],0,vec![]);
        let h=f.houses.iter().find(|h|h.array_index==2).unwrap();
        let v=View::build(&snap,h);
        let u=f.objects.iter().find(|o|o.unique_id==uid).unwrap();
        let t=f.objects.iter().find(|o|o.unique_id==1258194).unwrap();
        let reference=record["rows"].as_array().unwrap().iter().find(|r|r["frame"]==frame&&r["uid"]==uid).unwrap();
        let fire=timing::firing(&v,u,t,&[h.self_]).unwrap();
        let (goal,stop)=withdraw::defense_goal(&v,u,fire.goal,fire.stop);
        let end=timing::approach_point(raw(u),fire.goal,fire.stop);
        let ok=march::direct_to(&v,u,end,None);
        let line=Exposure::new(&v,u).segment(raw(u),(end.0 as i32,end.1 as i32));
        let expected:Pos=serde_json::from_value(reference["main"][1].clone()).unwrap();
        if goal!=expected||reference["main"][4].as_f64()!=Some(stop){wrong.push(frame);}
        results.push(json!({"frame":frame,"uid":uid,"origin":raw(u),"fire":[fire.cost,fire.goal,fire.stop],"route":fire.route,
            "direct":ok,"safe":line,"goal":goal,"stop":stop,"expected":expected,"live":reference["rust"][4]}));
    }
    if let Some(path)=std::env::var_os("NX_GUARD26_SHOTS"){
        fs::write(path,serde_json::to_vec(&json!({"results":results,"diff":wrong})).unwrap()).unwrap();
    }
    assert_eq!(results.len(),5);
    assert!(wrong.is_empty(),"{wrong:?}");
}

#[test]
fn guard25_home_sequence(){
    guard25_replay(false)
}
#[test]
fn guard25_full_turns(){
    guard25_replay(true)
}
#[cfg(test)]
fn guard25_replay(full:bool){
    use std::io::{Read,BufRead,BufReader,Write};
    use prost::Message;
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let base=std::path::PathBuf::from(root);
    let file=if full{"resume25/homeplans7.json"}else{"resume25/homeref4/strict2.json"};
    let mut data:Value=serde_json::from_slice(&std::fs::read(base.join(file)).unwrap()).unwrap();
    if full {
        // Defenders now issue the recorded final magnetic micro order in the
        // first guard batch too. Compare both sends to the original final
        // order, including its exact target and destination.
        let mut promoted=0;
        for frame in data["frames"].as_array_mut().unwrap(){
            let (early,finals)=(frame["early"][0].as_array(),frame["actors"].as_array().unwrap());
            let Some(batch)=early else{continue};
            let changes=batch.iter().enumerate().filter(|(_,a)|a[3]=="T1TANK:defend invasion")
                .filter_map(|(i,a)|finals.iter().find(|b|a[0]==b[0]&&a[1]==b[1]&&
                    matches!(b[3].as_str(),Some("YURITANK:magnetron reverse"|"YURITANK:magnetron stationary")))
                    .map(|b|(i,b.clone()))).collect::<Vec<_>>();
            for (i,order)in changes{frame["early"][0][i]=order;promoted+=1;}
        }
        assert_eq!(promoted,33);
    }
    let dir=base.join("rooms").join(data["tag"].as_str().unwrap());
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let types=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    w.historical_inputs();
    crate::brain::directions::tests::recorded_maneuver(&mut w);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let specs=load("nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&types);
    let hazard=load("hazards.bin");let mut bytes=hazard.as_slice();
    let header=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let mut fp=BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let mut groups=BufReader::new(std::fs::File::open(dir.join("groups.jsonl")).unwrap()).lines();
    let mut diff=vec![];let mut check=vec![];let mut slots=vec![];
    let mut seen=HashSet::new();let mut count=0;let mut costs=0;
    let mut director=Director::default();
    let mut paths=Paths::default();
    let mut exits=crate::brain::clearance::Exits::default();
    let mut calls=vec![];
    if full{POST_LOG.with(|log|*log.borrow_mut()=Some(vec![]));}
    for frame in data["frames"].as_array().unwrap(){
        let f=dec::<u32>(&frame["f"]);
        while !bytes.is_empty()&&header(bytes)<=f{
            let n=header(&bytes[8..]) as usize;
            w.radiation(header(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),header(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let s=loop{
            let mut head=[0;4];fp.read_exact(&mut head).unwrap();
            let mut b=vec![0;header(&head)as usize];fp.read_exact(&mut b).unwrap();
            let s=GameState::decode(b.as_slice()).unwrap();assert!(s.current_frame<=f);
            if s.current_frame==f{break s}
        };
        let g=loop{
            let row:Value=serde_json::from_str(&groups.next().unwrap().unwrap()).unwrap();
            let n=dec::<u32>(&row["f"]);assert!(n<=f);if n==f{break row}
        };
        w.refresh_fields(&s);
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        snap.troops.frame=Some(f);snap.troops.unavailable=dec(&g["unavailable"]);
        for x in g["groups"].as_array().unwrap(){
            let troop=Troop{id:dec(&x[0]),owner:dec(&x[1]),domain:dec(&x[2]),members:dec(&x[3])};
            for &p in &troop.members{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(troop);
        }
        let filtered=snap.combat_objects();let focused=filtered.as_ref().map(|s|snap.combat_snapshot(s));
        let scene=focused.as_ref().unwrap_or(&snap);
        let h=scene.s.houses.iter().find(|h|data["seat"]==h.array_index).unwrap();let v=View::build(scene,h);
        paths.bind(scene);v.paths.replace(paths);
        if full{
            assert_eq!(frame["peers"],json!([]));
            let mut egress=Plan::default();
            exits.inspect(&v,&mut egress,&HashMap::new(),&Default::default());
            let mut acts=director.start(&v,&[h.self_],&dec(&frame["locked"]),&HashMap::new(),&exits,&egress.legs).unwrap();
            let mut part=0;let mut gaps=vec![];let mut refusals=0;
            loop{
                let stage=if director.waiting(){part}else{-1};
                let expected=if stage<0{&frame["actors"]}else{&frame["early"][stage as usize]};
                let obs=acts.orders.iter().map(|(&p,a)|json!([p,scene.index[&p].unique_id,a.squad,a.reason,
                    a.goal().or_else(||a.limits.cycle.map(|p|(p.0 as f64,p.1 as f64))),a.target,a.safety,a.stationary])).collect::<Vec<_>>();
                if json!(obs)!=*expected{
                    let expected=expected.as_array().unwrap();
                    let new=obs.iter().filter(|a|!expected.contains(a)).collect::<Vec<_>>();
                    let lost=expected.iter().filter(|a|!obs.contains(a)).collect::<Vec<_>>();
                    gaps.push(json!([stage,new,lost]));
                }
                for r in frame["refused"].as_array().unwrap().iter().filter(|r|r[0]==stage){
                    let p=dec::<Ptr>(&r[5]);let u=scene.index[&p];
                    let Some(a)=acts.orders.get(&p)else{continue};
                    if r[1]!=u.unique_id||r[2]!=a.reason{continue}
                    if r[3]=="stationary target out of range"{
                        if a.target!=0&&r[6]==a.target&&r[7]==a.identity(&v).1{
                            director.protection.miss(f,u,a.identity(&v));refusals+=1;
                        }
                    }else{
                        director.note_rejection(&v,u,a);refusals+=1;
                    }
                }
                if stage<0{break}
                part+=1;acts=director.resume(&v).unwrap();
            }
            if !gaps.is_empty()||frame["refused"].as_array().unwrap().len()!=refusals{diff.push(json!([f,gaps,refusals]));}
            let log=POST_LOG.with(|log|std::mem::take(log.borrow_mut().as_mut().unwrap()));
            let live=frame["posts"].as_array().unwrap();
            let mut result=vec![];
            let mut updates=vec![];
            for leg in frame["legs"].as_array().unwrap(){
                let p=dec::<Ptr>(&leg[0]);
                let Some(a)=acts.orders.get(&p)else{continue};
                let u=scene.index[&p];
                if leg[1]!=u.unique_id||leg[2]!=a.reason{continue}
                let replies=frame["probes"].as_array().unwrap().iter().filter(|q|q[0]==p&&q[1]==u.unique_id)
                    .map(|q|(dec(&q[2]),dec(&q[3]),dec(&q[4]),dec(&q[5]))).collect::<Vec<_>>();
                if director.playback_vehicle_leg(&v,u,a,dec(&leg[3]),&replies){updates.push(json!([leg,a.goal()]));}
            }
            for item in frame["confirm"].as_array().unwrap(){
                director.infantry.confirm(dec(&item[0]),dec(&item[1]),dec(&item[2]));
            }
            let mut report=vec![];
            for item in frame["actors"].as_array().unwrap(){
                let id=dec::<Ptr>(&item[0]);
                let goal=acts.orders.get(&id).map(|a|json!([a.reason,a.goal().or_else(||a.limits.cycle.map(|p|(p.0 as f64,p.1 as f64))),a.target]));
                if json!(goal)!=json!([item[3],item[4],item[5]]){
                    report.push(json!([item[1],goal,item[3],item[4],item[5]]));
                }
            }
            for (&p,a) in &acts.orders{
                if !a.reason.ends_with(":frontier"){continue}
                let actual=json!([p,scene.index[&p].unique_id,a.reason,a.goal().or_else(||a.limits.cycle.map(|p|(p.0 as f64,p.1 as f64))),a.target]);
                let same=live.iter().any(|r|r[0]==p&&r[1]==actual[1]&&r[3]==actual[2]&&r[4]==actual[3]&&r[5]==actual[4]);
                result.push(json!([actual,same]));
                if same{count+=1;}
            }
            let obs=log.into_iter().map(|(p,why,going)|{
                let post=director.watch.posts.get(&p).map(|m|m.3);
                json!([p,scene.index[&p].unique_id,why,going,post])
            }).collect::<Vec<_>>();
            if result.len()!=live.len(){diff.push(json!([f,result.len(),live.len()]));}
            calls.push(json!([f,obs,result,report,updates,gaps,refusals]));
            paths=v.paths.into_inner();paths.retain();
            continue
        }
        director.awareness.owners=dec(&frame["allies"]);director.awareness.excluded=dec(&frame["locked"]);
        let a=&mut director.watch;
        a.update(&v,&director.awareness);
        let mut want=frame["invaders"].as_array().unwrap().iter().map(|t|dec::<Ptr>(&t[1])).collect::<Vec<_>>();
        let mut actual=a.actual.clone();want.sort_unstable();actual.sort_unstable();
        if want!=actual{diff.push(json!([f,"intruders",want,actual]));}
        let mut want=dec::<Vec<Ptr>>(&frame["retained"]);want.sort_unstable();
        let mut obs=a.invaders.clone();obs.sort_unstable();
        if want!=obs{diff.push(json!([f,"history",want,obs]));}
        for r in frame["guard"].as_array().unwrap(){
            let extra=&r["extra"];
            if extra["key"].is_null(){continue}
            let ptr=dec::<Ptr>(&r["ptr"]);let u=v.snap.index[&ptr];let k=march::domain(&v,u);
            let key=dec::<usize>(&extra["key"]);
            let (_,points,dirs)=a.positions(&v,k);
            if seen.insert((key,f)){
                if json!(points)!=data["geo"][key][3]{diff.push(json!([f,"ring",key,points.len(),data["geo"][key][3].as_array().unwrap().len()]));}
                let mut want=dec::<Vec<Pos>>(&extra["dirs"]);let mut got=dirs.to_vec();
                want.sort_unstable();got.sort_unstable();
                if want!=got{diff.push(json!([f,"orientation",key,want,got]));}
            }
            let name=r["actual"][0].as_str().unwrap().strip_suffix(":frontier").unwrap();
            let returning=name.contains("return");
            let old=a.posts.get(&ptr).copied();
            let action=a.post(&v,u,name,returning);
            let registered=a.posts.get(&ptr).map(|t|t.3);
            count+=1;
            let goal=match action.step{Step::Move{goal,..}=>Some(goal),_=>None};
            if json!(registered)!=extra["registered"]{
                let mut posts=a.posts.iter().map(|(&p,x)|(p,x.0,x.1,x.2,x.3)).collect::<Vec<_>>();posts.sort_unstable();
                slots.push(json!([f,u.unique_id,extra["registered"],registered,goal,r["actual"][1],old,posts,a.revision]));
            }
            if let Some(arr)=extra["costs"].as_array(){
                let exposure=Exposure::new(&v,u);let list=&a.candidates[&k];
                let routes=a.distances.as_ref().map(|p|&p.costs);
                for (i,&p) in list.iter().enumerate(){
                    if arr.get(i).is_none()||json!(p)!=data["geo"][key][3][i]{continue}
                    let safe=exposure.clear(withdraw::vector(p));let val=arr[i][0].as_f64();
                    let cost=if returning{None}else{routes.and_then(|n|v.w.nav.idx.get(&road::cell(p)).map(|&j|n[j as usize])).filter(|x|x.is_finite())};
                    costs+=1;
                    if safe!=arr[i][1]||match (val,cost){(Some(e),Some(g))=>(e-g).abs()>1e-10,(None,None)=>false,_=>true}{
                        check.push(json!([f,u.unique_id,p,&arr[i],cost,safe]));
                    }
                }
            }
        }
        paths=v.paths.into_inner();paths.retain();
    }
    if full{
        POST_LOG.with(|log|*log.borrow_mut()=None);
        if let Some(path)=std::env::var_os("NX_HOME25_RESULTS"){
            std::fs::File::create_new(path).unwrap().write_all(json!(calls).to_string().as_bytes()).unwrap();
        }
        eprintln!("{} turns, {} matched final posts before delivery, differences {} first {:?}",calls.len(),count,diff.len(),diff.first());
        assert_eq!(data["frames"].as_array().unwrap().len(),2038);
        assert_eq!(count,3671);
        assert!(diff.is_empty());
        return
    }
    let report=json!({"diff":diff,"slots":slots,"checks":check,"points":costs,"count":count,"frames":seen.len()});
    if let Some(path)=std::env::var_os("NX_GUARD25_RESULTS"){
        std::fs::File::create_new(path).unwrap().write_all(report.to_string().as_bytes()).unwrap();
    }
    eprintln!("{} guard calls, {} point checks, {} differences in inputs, {} in guard slots, {} in ranks",count,costs,diff.len(),slots.len(),check.len());
    assert!(count>1000&&costs>1000);
    assert!(diff.is_empty()&&slots.is_empty()&&check.is_empty());
}

#[test]
fn guard25_original_fields(){guard25_fields_check(true,false);}
#[test]
fn guard25_fallback_fields(){guard25_fields_check(false,false);}
#[test]
fn guard25_extra_fields(){guard25_fields_check(true,true);guard25_fields_check(false,true);}
#[cfg(test)]
fn guard25_fields_check(native:bool,extra:bool){
    use std::io::Write;
    use serde_json::{Value,json};
    use prost::Message;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some(base)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=std::path::PathBuf::from(base).join("resume25/field1");
    let src=if extra{dir.parent().unwrap().join("gmore1.json")}else{dir.join("cases.json")};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut world:Option<World>=None;let mut map_id=None;
    let mut plans=HashMap::<usize,Watch>::new();let mut answers=vec![];let mut failures=vec![];
    let mut graph_ids=HashMap::new();let mut cached=HashMap::new();
    let intel=crate::special::Intel::default();
    let mut s=GameState::default();
    for i in [1,2]{s.houses.push(House{self_:i,array_index:i as i32,..Default::default()});}
    for (idx,r) in cases.iter().enumerate(){
        let terrain=dec::<i32>(&r["terrain"]);let domain=dec::<i32>(&r["domain"]);
        if map_id!=Some(terrain){
            let data=std::fs::read(dir.join(format!("{terrain}.pb"))).unwrap();
            let m=NavalMapQuery::decode(&*data).unwrap();
            if let Some(w)=world.as_mut(){
                // The path DLL cannot create an empty native handle. Exercise
                // the guard's zero-cell case with empty published terrain.
                if m.cells.is_empty(){
                    w.nav.idx.clear();w.nav.cells.clear();w.nav.water.clear();
                }else{w.nav=Nav::new(&game,&m).unwrap();}
                w.ground=ground::Ground::new(&m,&w.nav);
            }else{world=Some(World::new(&game,&s,&m).unwrap());}
            if !native{
                for slot in &world.as_ref().unwrap().ground.static_fields{assert!(slot.set(None).is_ok());}
            }
            map_id=Some(terrain);
        }
        let w=world.as_mut().unwrap();w.specs.clear();
        s.current_frame=100+idx as u32;s.objects.clear();
        let obj=|p,typ,house,pos,k|Object{pointer_self:p,unique_id:p+500,pointer_technotypeclass:typ,object_type:k,pointer_house:house,
            movement_domain:domain,health:100,on_map:true,coordinates:Some(ground::xy(pos)),..Default::default()};
        for (pos,(a,b,x,y),ptr,house) in dec::<Vec<(Pos,(i32,i32,i32,i32),u32,u32)>>(&r["buildings"]){
            w.specs.insert(ptr,Size{w:x-a+1,h:y-b+1,base:true,adj:1});
            let mut b=obj(ptr,ptr,house,pos,6);
            if let Some(uid)=r.get("uid"){b.unique_id=dec(uid);}
            s.objects.push(b);
        }
        {
            let mut actors=HashSet::new();
            for other in cases.iter().filter(|row|row["planner"]==r["planner"]&&row["unit"].is_array()){
                let (ptr,pos,owner)=dec::<(Ptr,Pos,Ptr)>(&other["unit"]);
                if r["unit"][0]!=ptr&&actors.insert(ptr){s.objects.push(obj(ptr,77,owner,pos,1));}
            }
        }
        if let Some(u)=r.get("unit"){
            let (ptr,pos,owner)=dec::<(Ptr,Pos,Ptr)>(u);s.objects.push(obj(ptr,77,owner,pos,1));
        }
        if let Some(value)=r.get("radius").filter(|_|extra){
            w.cfg.tactical.get_mut("Maneuver").unwrap().insert("BaseRadius".into(),value.to_string());
        }
        let snap=Snap::new(&intel,w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let watch=plans.entry(dec(&r["planner"])).or_default();
        let mut seen=contact::Awareness::default();seen.owners.push(1);
        watch.update(&v,&seen);
        let op=r["op"].as_str().unwrap();
        let mut reply=json!({"op":op});
        let got=if op=="field"{
            let dirs=dec::<Vec<Vector>>(&r["dirs"]);
            let d=DirectionField::get(&mut watch.distances,&v,domain,&dirs);
            let values=d.order.iter().map(|&i|(w.nav.cells[i as usize],d.costs[i as usize].to_bits())).collect::<Vec<_>>();
            assert_eq!(values.len(),d.costs.iter().filter(|x|x.is_finite()).count());
            reply["instance"]=json!(d.instance);
            if let Some(old)=cached.insert(dec::<usize>(&r["instance"]),d.instance){assert_eq!(old,d.instance)}
            if native&&(1..=4).contains(&domain)&&!values.is_empty(){
                let graph=w.ground.static_fields[domain as usize-1].get().unwrap().as_ref().unwrap();
                let tag=(w.ground.revision,graph as *const _ as usize);
                if let Some(old)=graph_ids.insert(dec::<usize>(&r["graph"]),tag){assert_eq!(old,tag);}
            }
            json!(values)
        }else if op=="ring"{
            assert_eq!(r["radius"],f64::from_bits(watch.rad));
            if extra{
                let i:usize=dec(&r["signature"]);
                assert_eq!(watch.revision,i.max(1)as u64);
                reply["revision"]=json!(watch.revision);
            }
            RING_EVALUATIONS.with(|n|n.set(0));
            watch.points(&v,domain);
            if watch.buildings.len()>=4{
                let radius=f64::from_bits(watch.rad).ceil()as i32;
                let mut baseline=0;
                for &(_,_,(x,y),width,height)in &watch.buildings{
                    for i in x-radius..=x+width+radius{for j in y-radius..=y+height+radius{
                        if march::allowed(&v,(i,j),domain){baseline+=watch.buildings.len();}
                    }}
                }
                let calls=RING_EVALUATIONS.with(|n|n.get());
                assert!(!watch.candidates[&domain].is_empty()&&calls>0&&calls<baseline/2);
                reply["distance_checks"]=json!([calls,baseline]);
            }
            json!(watch.candidates[&domain])
        }else{
            let u=s.objects.last().unwrap();
            watch.directions=Some(dec(&r["dirs"]));
            let a=watch.post(&v,u,"DUMMY",false);
            let kind=match a.step{Step::Hold=>"hold",Step::Move{..}=>"move",_=>"other"};
            let goal=a.goal().map(|p|((p.0 as i32),(p.1 as i32)));
            if let Some(p)=a.goal(){assert_eq!(Some(p),goal.map(withdraw::vector));}
            assert_eq!(a.stop(),dec::<f64>(&r["expected"][3]));
            json!([watch.posts.get(&u.pointer_self).map(|r|r.3),kind,goal,a.stop() as i32,a.reason,matches!(a.step,Step::Move{exact:true,..})])
        };
        if got!=r["expected"]{failures.push(idx);}
        reply["got"]=got;answers.push(reply);
    }
    let var=match (native,extra){
        (true,false)=>"NX_GF25_RESULTS",(false,false)=>"NX_GFALL25_RESULTS",
        (true,true)=>"NX_GFE25_RESULTS",(false,true)=>"NX_GFEF25_RESULTS",
    };
    if let Some(output)=std::env::var_os(var){
        std::fs::File::create_new(output).unwrap().write_all(json!(answers).to_string().as_bytes()).unwrap();
    }
    assert_eq!(answers.len(),if extra{120}else{118});
    assert!(failures.is_empty(),"{failures:?}");
}

#[test]
fn guard25_intruder_and_pressure(){
    use std::io::Write;
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::{map,state};
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    let mut errors=vec![];
    for (file,output,n)in [("intrude2.json","NX_INTRUDE25_RESULTS",172),("gcycle2/cases.json","NX_CYCLE25_RESULTS",39),
                           ("gmulti1/cases.json","NX_GMULTI25_RESULTS",95)]{
        let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join(file)).unwrap()).unwrap();
        assert_eq!(cases.len(),n);
        let mut rows=vec![];let mut local=HashMap::<usize,Watch>::new();
        for (i,r) in cases.iter().enumerate(){
            let s=state(&mut w,r);
            w.tree_objects=dec::<Vec<(Ptr,u32,i32,i32,bool)>>(&r["trees"]).into_iter().map(|(pointer,unique_id,x,y,immune)|
                ManeuverTree{x,y,pointer,unique_id,immune,..Default::default()}).collect();
            w.trees=w.tree_objects.iter().map(|t|road::cell((t.x,t.y))).collect();
            let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let mut members=dec::<Vec<Ptr>>(&r["neighbors"]);members.push(1);
            snap.allies.ready=true;snap.allies.teams=vec![members];
            snap.troops.frame=Some(s.current_frame);
            for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
                for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
                snap.troops.list.push(Troop{id,owner,domain,members:units});
            }
            let v=View::build(&snap,&s.houses[0]);
            let watch=local.entry(dec(&r["seq"])).or_default();
            let mut ctx=contact::Awareness::default();ctx.owners.push(1);
            watch.update(&v,&ctx);
            watch.pressure=dec(&r["pressure"]);
            watch.returns=dec(&r["returns"]);
            watch.zones=dec::<Vec<(Ptr,Vec<(Pos,f64)>)>>(&r["zones"]).into_iter().collect();
            let mut item=json!({"case":r["case"],"f":s.current_frame,"actual":watch.actual,"bases":watch.buildings.iter().map(|b|b.0).collect::<Vec<_>>()});
            if let Some(unit)=r.get("unit"){
                let ptr=dec::<Ptr>(unit);
                let u=snap.index[&ptr];
                let a=watch.guard(&v,&ctx,u,r["why"].as_str().unwrap(),dec(&r["naval"]),dec(&r["frontier"]));
                let kind=if a.purpose==Purpose::Tree{"tree"}else{match a.step{
                    Step::Hold=>"hold",Step::Move{..}=>"move",Step::Attack=>"attack",_=>"other"
                }};
                let exact=matches!(a.step,Step::Move{exact:true,..});
                let status=watch.support.get(&ptr);
                item["got"]=json!([kind,a.goal(),a.target,a.reason,a.stop(),exact,a.safety,status]);
                let target=&r["expected"];
                if item["got"][0]!=target[0]||a.goal()!=dec::<Option<Vector>>(&target[1])||
                    target[2]!=a.target||target[3]!=a.reason||dec::<f64>(&target[4])!=a.stop()||
                    target[5]!=exact||target[6]!=a.safety||json!(status)!=target[7]{errors.push((i,"action"));}
            }else{
                item["retained"]=json!(watch.invaders);item["history"]=json!(watch.history);
                item["memory_only"]=json!(!watch.invaders.is_empty()&&watch.actual.is_empty());
                for k in ["retained","history","memory_only"]{if item[k]!=r[k]{errors.push((i,k));}}
            }
            for k in ["actual","bases"]{if item[k]!=r[k]{errors.push((i,k));}}
            rows.push(item);
        }
        if let Some(path)=std::env::var_os(output){
            std::fs::File::create_new(path).unwrap().write_all(json!(rows).to_string().as_bytes()).unwrap();
        }
    }
    assert!(errors.is_empty(),"{errors:?}");
}

#[test]
fn guard25_whole_turn(){
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::{map,state};
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gplan1/cases.json")).unwrap()).unwrap();
    map(&mut w,false);
    for (section,k,x)in[("Maneuver","TankPressureDistance","1"),("Arabs","HTNK","T1TANK,5"),("Arabs","APOC","T1TANK,3"),("Arabs","SCHP","WUZHI,3")]{
        w.cfg.tactical.get_mut(section).unwrap().insert(k.into(),x.into());
    }
    let intel=crate::special::Intel::default();
    let mut results=vec![];
    for r in &cases{
        let s=state(&mut w,r);
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;snap.allies.teams=vec![vec![1]];
        snap.troops.frame=Some(s.current_frame);
        for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
            for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(Troop{id,owner,domain,members:units});
        }
        let v=View::build(&snap,&s.houses[0]);
        let mut d=Director::default();
        if r["op"]=="ground"{
            d.awareness.owners.push(1);
            d.watch.update(&v,&d.awareness);
            d.watch.pressure=dec(&r["pressure"]);
            let p=dec::<Ptr>(&r["unit"]);let t=snap.index[&p];
            let (x,y)=raw(t);
            let inside=d.watch.supports(&v,t,(x as f64,y as f64));
            results.push(json!([inside,contact::home(&v,1,raw(t)),contact::Reserve::new(&v).home_member(p)]));
        }else{
            assert_eq!(r["op"],"plan");
            d.prior_sortie(&v,dec(&r["push"]),&dec::<Vec<Ptr>>(&r["members"]));
            let cmd=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
            let mut orders=cmd.orders.iter().map(|(&p,a)|{
                let kind=match a.step{Step::Move{..}=>"move",Step::Attack=>"attack",Step::Hold=>"hold",_=>"other"};
                json!([p,a.safety,a.reason,a.goal(),kind])
            }).collect::<Vec<_>>();
            orders.sort_by_key(|x|x[0].as_u64());
            results.push(json!(orders));
        }
    }
    let out=json!(results);
    if let Some(p)=std::env::var_os("NX_GPLAN25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&out).unwrap();
    }
    assert_eq!(results.len(),2);
    for (v,r)in results.iter().zip(&cases){
        let mut want=r["expected"].clone();
        if r["op"]=="plan"{
            for (i,row)in want.as_array_mut().unwrap().iter_mut().enumerate(){
                let (x,y)=dec::<Pos>(&row[3]);
                let goal=(f64::from(x),f64::from(y));
                let actual=dec::<Vector>(&v[i][3]);
                assert_eq!((actual.0.to_bits(),actual.1.to_bits()),(goal.0.to_bits(),goal.1.to_bits()));
                row[3]=json!(goal);
            }
        }
        assert_eq!(v,&want);
    }
}

#[test]
fn guard25_post_sources(){
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::recorded_setup;
    use super::coordination::tests::state;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=recorded_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gsrc1/cases.json")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let mut rows=vec![];let mut errors=vec![];let mut previous=None;
    for (i,r) in cases.iter().enumerate(){
        let hole=r["hole"]==true;
        if previous!=Some(hole){
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
                x,y,land:y<45&&!(hole&&(x,y)==(12,12)),water:y>=45,land_edges:255,transport_edges:255,..Default::default()
            })).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
            previous=Some(hole);
        }
        let s=state(&mut w,r);
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;snap.allies.teams=vec![vec![1]];
        snap.troops.frame=Some(s.current_frame);
        for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
            for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(Troop{id,owner,domain,members:units});
        }
        let v=View::build(&snap,&s.houses[0]);
        let p=dec::<Ptr>(&r["unit"]);let u=snap.index[&p];let k=march::domain(&v,u);
        let mut watch=Watch::default();
        let mut ctx=contact::Awareness::default();ctx.owners.push(1);ctx.excluded=dec(&r["excluded"]);
        for mark in r["prior"].as_array().unwrap(){
            let q=dec::<Ptr>(&mark[0]);let slot=dec::<Vector>(&mark[2]);
            watch.posts.insert(q,(snap.index.get(&q).map_or(0,|o|o.unique_id),u64::from(mark[1]==true),k,(slot.0 as i32,slot.1 as i32)));
        }
        watch.update(&v,&ctx);
        assert_eq!(watch.revision,1);
        POST_PATHS.with(|c|c.set((0,0)));
        let a=watch.post(&v,u,r["reason"].as_str().unwrap(),dec(&r["returning"]));
        let search=POST_PATHS.with(|c|c.get());
        let kind=match a.step{Step::Move{..}=>"move",Step::Hold=>"hold",_=>"other"};
        let exact=matches!(a.step,Step::Move{exact:true,..});
        let mut slots=watch.posts.iter().map(|(&ptr,&(_,rev,domain,pos))|(ptr,rev==watch.revision&&domain==k,pos)).collect::<Vec<_>>();
        slots.sort();
        let start=march::start(&v,u);
        let got=json!([kind,a.goal(),a.reason,a.safety,a.target,a.stop(),exact]);
        let tested=!ctx.excluded.contains(&p)&&r["custom"].as_array().unwrap().is_empty();
        rows.push(json!({"index":i,"tested":tested,"name":r["name"],"got":got,"search":search,"start":start,"after":slots}));
        if !tested{continue}
        let want=&r["expected"];
        if a.goal()!=dec::<Option<Vector>>(&want[1])||kind!=want[0]||want[2]!=a.reason||want[3]!=a.safety||
            want[4]!=a.target||dec::<f64>(&want[5])!=a.stop()||want[6]!=exact||start!=r["start"]{errors.push((i,"action"));}
        let after=dec::<Vec<(Ptr,bool,Vector)>>(&r["after"]);
        if slots.iter().map(|&(p,b,z)|(p,b,withdraw::vector(z))).collect::<Vec<_>>()!=after{errors.push((i,"slots"));}
        if r["immutable"]==true&&(r["search"][0]!=search.0||r["search"][1]!=search.1){errors.push((i,"search"));}
    }
    if let Some(p)=std::env::var_os("NX_GSRC25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&rows).unwrap();
    }
    assert_eq!(rows.len(),211);
    assert_eq!(rows.iter().filter(|r|r["tested"]==true).count(),208);
    assert!(errors.is_empty(),"{} mismatches {:?}",errors.len(),&errors[..errors.len().min(12)]);
}

#[test]
fn guard25_cooperation(){
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::state;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gall1.json")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let mut rows=vec![];let mut errors=vec![];let mut previous=None;
    for (i,r) in cases.iter().enumerate(){
        let domain=dec::<i32>(&r["domain"]);
        let name=r["terrain"].as_str().unwrap();
        if previous!=Some((domain,name)){
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|{
                let tunnel=y==10&&((x==10&&matches!(name,"east"|"both"))||(x==14&&matches!(name,"west"|"both")));
                NavalTerrainCell{x,y,land:y<45,water:y>=45&&(name!="reef"||x!=12),level:if name=="depth"&&x>12{1}else{0},
                    tunnel,tunnel_x:24-x,tunnel_y:y,land_edges:if x==12&&matches!(name,"wall"|"east"|"west"|"both"){0}else{255},
                    transport_edges:255,..Default::default()}
            })).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
            previous=Some((domain,name));
        }
        let s=state(&mut w,r);
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;snap.allies.teams=vec![vec![1,3]];
        snap.troops.frame=Some(s.current_frame);
        for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
            for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(Troop{id,owner,domain,members:units});
        }
        let v=View::build(&snap,&s.houses[0]);
        let mut ctx=contact::Awareness::default();
        ctx.owners=dec(&r["owners"]);
        let package=|list:Vec<Vec<&Object>>|list.into_iter().map(|a|{
            let ids:Vec<_>=a.iter().map(|t|t.pointer_self).collect();
            json!([ids.iter().min().unwrap(),a[0].pointer_house,a[0].movement_domain,ids])
        }).collect::<Vec<_>>();
        let land=package(escort::cooperating(&v,&ctx,domain));
        let fleet=package(crush::allied(&v,&ctx.owners,domain));
        assert_eq!(land,fleet);
        let groups:Vec<_>=snap.troops.list.iter().map(|z|json!([z.id,z.owner,z.domain,z.members])).collect();
        assert_eq!(json!(groups),r["groups"]);
        let a=snap.index[&100];let b=snap.index[&102];
        let here=[march::distance(&v,a,raw(b),0.,5.),march::distance(&v,b,raw(a),0.,5.)];
        if json!(here)!=r["trip"]||json!(land)!=r["expected"]{errors.push((i,name));}
        rows.push(json!([land,here]));
    }
    if let Some(p)=std::env::var_os("NX_GALL25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&rows).unwrap();
    }
    assert_eq!(rows.len(),192);
    assert!(errors.is_empty(),"{} differences {:?}",errors.len(),&errors[..errors.len().min(12)]);
}

#[test]
fn guard25_paired_wood_scan(){
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::state;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gwood1/cases.json")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let mut rows=vec![];let mut errors=vec![];let mut previous=None;
    let mut planner=Director::default();
    for (i,r) in cases.iter().enumerate(){
        let wall=r["wall"]==true;
        if previous!=Some(wall){
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
                x,y,land:y<45,water:y>=45,land_edges:if wall&&x==19{0}else{255},transport_edges:255,..Default::default()
            })).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
            previous=Some(wall);
        }
        let mut s=state(&mut w,r);
        let calls=r["calls"].as_array().unwrap();
        for call in calls{
            let u=s.objects.iter_mut().find(|o|call[0]==o.pointer_self).unwrap();
            u.target_object=dec(&call[1]);
        }
        for (section,k,x)in[("Maneuver","TankPressureDistance","1"),("Arabs","HTNK","T1TANK,5"),("Arabs","APOC","T1TANK,3"),("Arabs","SCHP","WUZHI,3")]{
            w.cfg.tactical.get_mut(section).unwrap().insert(k.into(),x.into());
        }
        w.tree_objects=dec::<Vec<(Ptr,u32,i32,i32,bool)>>(&r["trees"]).into_iter().map(|(pointer,unique_id,x,y,immune)|
            ManeuverTree{x,y,pointer,unique_id,immune,..Default::default()}).collect();
        w.trees=w.tree_objects.iter().map(|t|road::cell((t.x,t.y))).collect();
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;snap.allies.teams=vec![vec![1]];
        snap.troops.frame=Some(s.current_frame);
        for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
            for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(Troop{id,owner,domain,members:units});
        }
        let v=View::build(&snap,&s.houses[0]);
        let mut watch=Watch::default();
        let mut ctx=contact::Awareness::default();ctx.owners.push(1);
        watch.update(&v,&ctx);
        let mut got=vec![];
        WOOD_DISTANCE.with(|n|n.set(0));
        for call in calls{
            let u=snap.index[&dec::<Ptr>(&call[0])];
            WOOD_ROUTES.with(|q|q.borrow_mut().clear());
            let full=r["op"]=="whole";
            let a=if full{
                let cmd=planner.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
                assert_eq!(cmd.orders.len(),1);
                cmd.orders.into_iter().find(|(p,_)|*p==u.pointer_self).map(|(_,a)|a)
            }else{watch.tree(&v,u,call[2].as_str().unwrap())};
            let routes=if full{vec![]}else{WOOD_ROUTES.with(|q|std::mem::take(&mut *q.borrow_mut()))};
            let value=a.map(|a|json!([if a.purpose==Purpose::Tree{"tree"}else{"other"},a.target,a.reason,a.safety]));
            let row=json!([u.pointer_self,u.target_object,call[2],value,routes]);
            if full&&i==4{
                // The tank is outside both base radii. A pre-existing tree
                // target no longer justifies recalling it to chop wood.
                assert!(!contact::home(&v,u.pointer_house,raw(u)));
                assert_eq!(*call,json!([100,900,"",["tree",900,"await minimum:clear tree",false],[]]));
                assert_eq!(row,json!([100,900,"",["other",0,"await minimum:frontier",false],[]]));
            }else if row!=*call{errors.push((i,u.pointer_self));}
            got.push(row);
        }
        let checks=WOOD_DISTANCE.with(|c|c.get());
        rows.push(json!({"calls":got,"checks":checks}));
    }
    if let Some(p)=std::env::var_os("NX_GWOOD25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&rows).unwrap();
    }
    assert_eq!(rows.len(),53);
    assert_eq!(rows[0]["checks"],171);
    assert_eq!(rows[1]["checks"],129);
    assert_eq!(rows[2]["checks"],129);
    eprintln!("checks {} ordered queries {} differences {}",rows[0]["checks"],rows.iter().map(|q|q["calls"].as_array().unwrap().len()).sum::<usize>(),errors.len());
    assert!(errors.is_empty(),"{} mismatches {:?}",errors.len(),&errors[..errors.len().min(15)]);
}

#[test]
fn guard25_paired_retained_sources(){
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::state;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let data:Value=serde_json::from_slice(&std::fs::read(base.join("grtn3.json")).unwrap()).unwrap();
    let cases=data["rows"].as_array().unwrap();
    let intel=crate::special::Intel::default();
    let mut rows=vec![];let mut errors=vec![];let mut previous=None;
    for (i,r) in cases.iter().enumerate(){
        let edge=r["edge"].as_str().unwrap();
        if previous!=Some(edge){
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
                x,y,land:y<45,water:y>=45,land_edges:if x==17&&y<45&&(edge=="divide"||edge=="isolated"&&y==10){0}else{255},transport_edges:255,..Default::default()
            })).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
            previous=Some(edge);
        }
        let s=state(&mut w,r);
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;snap.allies.teams=vec![vec![1]];
        snap.troops.frame=Some(s.current_frame);
        for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
            for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
            snap.troops.list.push(Troop{id,owner,domain,members:units});
        }
        let v=View::build(&snap,&s.houses[0]);
        let p=dec::<Ptr>(&r["unit"]);let u=snap.index[&p];let k=march::domain(&v,u);
        let mut watch=Watch::default();
        let mut ctx=contact::Awareness::default();ctx.owners.push(1);ctx.excluded=dec(&r["excluded"]);
        for mark in r["prior"].as_array().unwrap(){
            let q=dec::<Ptr>(&mark[0]);let slot=dec::<Vector>(&mark[2]);
            watch.posts.insert(q,(snap.index.get(&q).map_or(0,|o|o.unique_id),u64::from(mark[1]==true),k,(slot.0 as i32,slot.1 as i32)));
        }
        watch.update(&v,&ctx);
        assert_eq!(watch.revision,1);
        POST_PATHS.with(|c|c.set((0,0)));
        POST_ROUTES.with(|s|s.replace(Some(vec![])));
        let a=watch.post(&v,u,r["reason"].as_str().unwrap(),dec(&r["returning"]));
        let search=POST_PATHS.with(|c|c.get());
        let routes=POST_ROUTES.with(|s|s.take().unwrap());
        if routes!=dec::<Vec<(u8,Pos)>>(&r["routes"]){errors.push((i,"routes"));}
        let kind=match a.step{Step::Move{..}=>"move",Step::Hold=>"hold",_=>"other"};
        let exact=matches!(a.step,Step::Move{exact:true,..});
        let mut slots=watch.posts.iter().map(|(&ptr,&(_,rev,domain,pos))|(ptr,rev==watch.revision&&domain==k,pos)).collect::<Vec<_>>();
        slots.sort();
        let start=march::start(&v,u);
        let got=json!([kind,a.goal(),a.reason,a.safety,a.target,a.stop(),exact]);
        let tested=!ctx.excluded.contains(&p)&&r["custom"].as_array().unwrap().is_empty();
        rows.push(json!({"index":i,"tested":tested,"name":r["name"],"got":got,"routes":routes,"search":search,"start":start,"after":slots}));
        if !tested{continue}
        let want=&r["expected"];
        if a.goal()!=dec::<Option<Vector>>(&want[1])||kind!=want[0]||want[2]!=a.reason||want[3]!=a.safety||
            want[4]!=a.target||dec::<f64>(&want[5])!=a.stop()||want[6]!=exact||start!=r["start"]{errors.push((i,"action"));}
        let after=dec::<Vec<(Ptr,bool,Vector)>>(&r["after"]);
        if slots.iter().map(|&(p,b,z)|(p,b,withdraw::vector(z))).collect::<Vec<_>>()!=after{errors.push((i,"slots"));}
        if r["search"][0]!=search.0||r["search"][1]!=search.1{errors.push((i,"search"));}
    }
    if let Some(p)=std::env::var_os("NX_GRTN25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&rows).unwrap();
    }
    assert_eq!(rows.len(),216);
    assert_eq!(rows.iter().filter(|r|r["tested"]==true).count(),216);
    assert!(errors.is_empty(),"{} mismatches {:?}",errors.len(),&errors[..errors.len().min(12)]);
}

#[test]
fn guard25_published_shots(){
    use std::io::Write;
    use serde_json::{Value,json};
    use crate::brain::units::Troop;
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::{terrain_barrier,state};
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let intel=crate::special::Intel::default();
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gpress1.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),450);
    let mut errors=vec![];let mut rows=vec![];
    let mut last=None;
    for (i,r) in cases.iter().enumerate(){
        let hole=r["case"][0]=="lostpath";
        if last!=Some(hole){terrain_barrier(&mut w,false,hole.then_some(34));last=Some(hole);}
        let s=state(&mut w,r);
            let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let mut members=dec::<Vec<Ptr>>(&r["neighbors"]);members.push(1);
            snap.allies.ready=true;snap.allies.teams=vec![members];
            snap.troops.frame=Some(s.current_frame);
            for (id,owner,domain,units)in dec::<Vec<(_,_,_,Vec<Ptr>)>>(&r["groups"]){
                for &p in &units{snap.troops.index.insert(p,snap.troops.list.len());}
                snap.troops.list.push(Troop{id,owner,domain,members:units});
            }
            let v=View::build(&snap,&s.houses[0]);
            let mut watch=Watch::default();
            let mut ctx=contact::Awareness::default();ctx.owners.push(1);
            watch.update(&v,&ctx);
            let units=|k:&str|dec::<Vec<Key>>(&r[k]).iter().map(|(p,uid)|{
                let u=snap.index[p];assert_eq!(u.unique_id,*uid);u
            }).collect::<Vec<_>>();
            watch.publish(&v,&ctx,&units("pressure"),&units("returns"),&dec(&r["fights"]));
            let mut zones:Vec<_>=watch.zones.clone().into_iter().collect();zones.sort_by_key(|z|z.0);
            if watch.zones!=dec::<Vec<(Ptr,Vec<(Pos,f64)>)>>(&r["zones"]).into_iter().collect(){errors.push((i,"zone"));}
            let ptr=dec::<Ptr>(&r["unit"]);let u=snap.index[&ptr];
            SHOT_CHECK.with(|l|l.replace(Some(Vec::new())));
            let a=watch.guard(&v,&ctx,u,"DUMMY",dec(&r["naval"]),dec(&r["frontier"]));
            let attempts=SHOT_CHECK.with(|l|l.take().unwrap());
            let mut item=json!({"case":r["case"],"actual":watch.actual,"zones":zones,"shots":attempts});
            if attempts.iter().map(|a|a.0).collect::<Vec<_>>()!=dec::<Vec<Ptr>>(&r["attempted"]){errors.push((i,"targets"));}
            for ((_,shot),pair) in attempts.iter().zip(r["positions"].as_array().unwrap()){
                if shot.map(|p|p.1)!=dec::<Option<Pos>>(&pair[1])||shot.is_some_and(|p|p.2!=dec::<f64>(&pair[2])){errors.push((i,"position"));}
                if shot.is_some_and(|p|p.0!=dec::<f64>(&pair[0])){errors.push((i,"cost"));}
            }
                let kind=if a.purpose==Purpose::Tree{"tree"}else{match a.step{
                    Step::Hold=>"hold",Step::Move{..}=>"move",Step::Attack=>"attack",_=>"other"
                }};
                let exact=matches!(a.step,Step::Move{exact:true,..});
                let status=watch.support.get(&ptr);
                item["got"]=json!([kind,a.goal(),a.target,a.reason,a.stop(),exact,a.safety,status]);
                let target=&r["expected"];
                if item["got"][0]!=target[0]||a.goal()!=dec::<Option<Vector>>(&target[1])||
                    target[2]!=a.target||target[3]!=a.reason||dec::<f64>(&target[4])!=a.stop()||
                    target[5]!=exact||target[6]!=a.safety||json!(status)!=target[7]{errors.push((i,"action"));}
            if item["actual"]!=r["actual"]{errors.push((i,"invasion"));}
            rows.push(item);
    }
    if let Some(path)=std::env::var_os("NX_GPRESS25_RESULTS"){
        std::fs::File::create_new(path).unwrap().write_all(json!({"rows":rows,"errors":errors}).to_string().as_bytes()).unwrap();
    }
    assert!(errors.is_empty(),"{errors:?}");
}

#[test]
fn guard25_flank_recall(){
    use std::io::Write;
    use serde_json::{Value,json};
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::{map,state};
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    fn actions(items:&Actions)->Vec<Value>{
        items.iter().map(|(&p,a)|{
            let mut data=desolator::tests::record(a);
            data.as_array_mut().unwrap().push(json!(a.limits.escape));
            json!([p,data])
        }).collect()
    }
    fn ordered(a:&Value,b:&Value)->bool{
        if a.is_number()&&b.is_number(){a.as_f64()==b.as_f64()}
        else if let (Some(xs),Some(ys))=(a.as_array(),b.as_array()){
            xs.len()==ys.len()&&xs.iter().zip(ys).all(|(x,y)|ordered(x,y))
        }else{a==b}
    }
    fn rosters(d:&Director)->Value{
        json!(d.roster.squads.iter().map(|s|(s.id,format!("{:?}",s.state.task).to_lowercase(),
            &s.members,&s.rear,s.target,s.gate,s.launched,s.home)).collect::<Vec<_>>())
    }
    let Some((mut w,_))=replay_setup()else{return};
    let base=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(base.join("gflank1/cases.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),57);
    map(&mut w,false);
    let mut plan=Director::default();let mut sequence=None;
    let mut errors=vec![];let mut rows=vec![];
    for (i,r) in cases.iter().enumerate(){
        if sequence!=r["seq"].as_u64(){sequence=r["seq"].as_u64();plan=Director::default();}
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("UseDirections".into(),if r["disabled"]==true{"no".into()}else{"yes".into()});
        let mut s=state(&mut w,r);
        let immune=dec::<HashSet<Ptr>>(&r["immune"]);
        for u in &mut s.objects{u.immune_radiation=immune.contains(&u.pointer_self);}
        let intel=Default::default();
        let mut snap=desolator::tests::fixture(&intel,&w,&s);
        snap.troops.list=dec::<Vec<(u32,Ptr,i32,Vec<Ptr>)>>(&r["groups"]).into_iter().map(|(id,owner,domain,members)|{
            crate::brain::units::Troop{id,owner,domain,members}
        }).collect();
        snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,g)|g.members.iter().map(move |&p|(p,i))).collect();
        let v=View::build(&snap,&s.houses[0]);
        plan.session=Some((s.economy_session_id,1));if plan.roster.next==0{plan.roster.next=1}
        // One original definition adds a single recruit to an existing wing between two complete turns.
        if r["case"].as_str().unwrap().ends_with("fighting_core")&&!plan.roster.squads.is_empty(){
            let unit=s.objects.iter().filter(|u|u.pointer_house==1&&u.object_type==1)
                .find(|u|!plan.roster.squads.iter().any(|g|g.members.contains(&u.pointer_self))).unwrap();
            let q=&mut plan.roster.squads[0];q.members.insert(unit.pointer_self);q.rear.insert(unit.pointer_self);
        }
        let before=rosters(&plan);
        let z=plan.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
        let mut defenders=plan.watch.defenders.iter().copied().collect::<Vec<_>>();defenders.sort_unstable();
        let turns=plan.roster.squads.iter().map(|s|(s.id,s.state.reason.clone(),if s.state.released{"released"}else if s.retreat{"retreating"}else if s.state.engaged{"engaging"}else if !s.launched&&!s.state.encounter{"assembling"}else{"marching"})).collect::<Vec<_>>();
        let item=json!({"case":r["case"],"before":before,"teams":rosters(&plan),"turns":turns,"counter":plan.watch.counter,
            "defenders":defenders,"early":z.early.iter().filter(|q|!q.is_empty()).map(actions).collect::<Vec<_>>(),"final":actions(&z.orders)});
        for k in ["before","teams","defenders","counter","final"]{if !ordered(&item[k],&r[k]){errors.push((i,k));}}
        let early=json!(r["early"].as_array().unwrap().iter().filter(|q|!q.as_array().unwrap().is_empty()).collect::<Vec<_>>());
        if !ordered(&item["early"],&early){errors.push((i,"early"));}
        for (j,(_,why,phase))in turns.iter().enumerate(){
            if r["turns"][j][2]!=*phase{errors.push((i,"phase"));}
            if why.starts_with("contact")!=r["turns"][j][1].as_str().unwrap_or_default().starts_with("contact"){errors.push((i,"contact"));}
        }
        rows.push(item);
    }
    if let Some(path)=std::env::var_os("NX_GFLANK25_RESULTS"){
        std::fs::File::create_new(path).unwrap().write_all(json!({"rows":rows,"errors":errors}).to_string().as_bytes()).unwrap();
    }
    assert!(errors.is_empty(),"{errors:?}");
}

#[test]
fn guard25_recall_cleanup(){
    use std::io::Write;
    use serde_json::{Value,json};
    use crate::brain::directions::tests::replay_setup;
    use super::coordination::tests::{terrain,state};
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
    let Some((mut w,_))=replay_setup()else{return};
    w.historical_inputs();
    let root=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("grecall1.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),300);
    let mut last=None;let mut rows=vec![];let mut errors=vec![];
    for (i,r) in cases.iter().enumerate(){
        let hole=r["case"][1]=="blocked";
        if last!=Some(hole){terrain(&mut w,false,hole);last=Some(hole);}
        let mut s=state(&mut w,r);
        let immune=dec::<HashSet<Ptr>>(&r["immune"]);
        for u in &mut s.objects{u.immune_radiation=immune.contains(&u.pointer_self);}
        let intel=Default::default();
        let mut snap=desolator::tests::fixture(&intel,&w,&s);
        snap.troops.list=dec::<Vec<(u32,Ptr,i32,Vec<Ptr>)>>(&r["groups"]).into_iter().map(|(id,owner,domain,members)|{
            crate::brain::units::Troop{id,owner,domain,members}
        }).collect();
        snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,g)|g.members.iter().map(move |&p|(p,i))).collect();
        let v=View::build(&snap,&s.houses[0]);
        let mut plan=Director::default();plan.awareness.owners.push(1);plan.watch.counter=Some(1);
        plan.watch.history=dec(&r["history"]);
        let tanks=dec::<Vec<Ptr>>(&r["tanks"]).into_iter().map(|p|snap.index[&p]).collect::<Vec<_>>();
        let mut out:Actions=dec::<Vec<Ptr>>(&r["busy"]).into_iter().map(|p|(p,Action::direct(Purpose::Guard,Step::Hold,0,"busy"))).collect();
        for u in &tanks{
            plan.fallback.goals.insert(u.pointer_self,(u.unique_id,"retreat".into(),(512.,256.),800));
            plan.rendezvous.insert(u.pointer_self,(u.unique_id,800,false,(512.,256.)));
        }
        for q in r["teams"].as_array().unwrap(){
            let mut z=Squad{id:dec(&q[0]),members:dec(&q[1]),rear:dec(&q[2]),launched:dec(&q[3]),home:dec(&q[4]),
                target:dec(&q[6][0]),gate:dec(&q[7]),..Default::default()};
            z.state.task=if q[5]=="direction"{Assignment::Direction}else{Assignment::Field};
            z.state.identity=Some(dec(&q[6]));
            z.state.battle=Some(Default::default());
            z.state.route.path=Some(vec![(42,10)]);
            z.state.route.stamp=Some(Default::default());
            z.state.avoid.push((13,0,(0,0),7.,1000));
            z.state.regroup=true;z.state.commitment=Some(Default::default());
            z.state.exit=withdraw::Departure::interrupted((17,0));
            plan.awareness.formations.insert(z.id,Default::default());plan.roster.squads.push(z);
        }
        plan.defend(&v,&tanks,&mut out).unwrap();
        let mut teams=vec![];
        for z in &plan.roster.squads{
            let st=&z.state;
            teams.push(json!([z.id,z.members,z.rear,z.launched,z.home,if z.launched{"marching"}else{"assembling"},
                st.battle.is_some(),st.route.path.is_some(),st.route.stamp.is_some(),!st.avoid.is_empty(),st.regroup,
                st.commitment.is_some(),!st.exit.threats.is_empty(),st.exit.has_progress(),st.exit.path.is_some(),
                plan.awareness.formations.contains_key(&z.id)]));
        }
        let mut acts=out.iter().map(|(&p,a)|{
            let k=match a.step{Step::Hold=>"hold",Step::Move{..}=>"move",Step::Attack=>"attack",_=>"unexpected"};
            json!([p,k,a.goal(),a.target,a.reason,a.stop(),a.safety])
        }).collect::<Vec<_>>();
        acts.sort_by_key(|a|a[0].as_u64());
        let data=json!([plan.watch.invaders,plan.watch.counter,plan.watch.defenders.iter().collect::<BTreeSet<_>>(),
            plan.fallback.goals.keys().collect::<BTreeSet<_>>(),plan.rendezvous.keys().collect::<BTreeSet<_>>(),teams,acts]);
        for k in 0..7{if !desolator::tests::equal(&data[k],&r["expected"][k]){errors.push((i,k));}}
        rows.push(data);
    }
    if let Some(path)=std::env::var_os("NX_GRECALL25_RESULTS"){
        std::fs::File::create_new(path).unwrap().write_all(json!({"rows":rows,"errors":errors}).to_string().as_bytes()).unwrap();
    }
    assert!(errors.is_empty(),"{errors:?}");
}
