use super::*;
use super::ground::{gap,mid};
use std::collections::BTreeSet;
use fronts::Front;
type Ptr=u32;
pub(super) fn threat_route(v:&View,u:&Object,b:&Object,max:f64)->f64 {
    march::distance(v,u,ground::raw(b),2.,max)
}
pub(super) use campaign::{defense_forecast,tower_distance,fighter_routes,same_neighborhood};
impl Director{
    pub(super) fn assigned(&self)->impl Iterator<Item=u32>+'_{
        self.roster.squads.iter().map(|s|s.target)
    }
}
type Vector=(f64,f64);

#[derive(Clone,Debug)]
struct Objective{
    gate:Pos,target:Ptr,value:i64,defense:i64,guards:Option<Vector>,hover:bool,
}
impl Objective{
    fn merit(&self,origin:Vector)->f64{
        let point=mid(self.gate);
        let travel=(origin.0-point.0 as f64).hypot(origin.1-point.1 as f64)/256.;
        self.value as f64/((1.+self.defense as f64/1200.)*(1.+travel/65.))
    }
    fn funded(&self,strength:i64,detour:bool)->bool{
        if detour{strength>self.defense}else{strength>=self.defense}
    }
}
fn center(points:impl Iterator<Item=Pos>)->Option<Vector>{
    let(x,y,n)=points.fold((0i64,0i64,0i64),|(x,y,n),p|(x+p.0 as i64,y+p.1 as i64,n+1));
    (n!=0).then(||(x as f64/n as f64,y as f64/n as f64))
}
struct Enemy<'a>{
    ptr:Ptr,reg:&'a str,at:Pos,cost:i32,building:bool,domain:i32,miner:bool,range:f64,
}
impl Enemy<'_>{
    fn value(&self)->i64{
        match self.reg{
            "GAREFN"|"NAREFN"|"YAREFN"=>1500,
            "GAWEAP"|"NAWEAP"|"YAWEAP"=>1300,
            "GACNST"|"NACNST"|"YACNST"=>1100,
            _=>i64::from(self.cost.clamp(400,1000)),
        }
    }
}
fn options(enemies:&[Enemy],fronts:&[Front],radius:f64,encounter:f64)->Vec<Objective>{
    let by_ptr:HashMap<_,_>=enemies.iter().map(|u|(u.ptr,u)).collect();
    let guards:Vec<_>=enemies.iter().filter_map(|u|{
        if u.miner||!u.building&&u.domain!=1{return None}
        let reach=if u.building{if u.range<=0.{return None}u.range}else{encounter.min((u.range+2.).max(8.))};
        Some((u,reach))
    }).collect();
    let primary:HashSet<_>=fronts.iter().map(|a|a.primary).collect();
    let mut out=Vec::new();
    for front in fronts{
        let Some(&mut_site)=by_ptr.get(&front.primary)else{continue};
        let mut site=mut_site;
        let at=mid(front.gate);
        let score=|b:&Enemy|b.value() as f64/(1.+gap(at,b.at)/25.);
        for u in front.sites.iter().filter(|k|!primary.contains(*k)).filter_map(|p|by_ptr.get(p)){
            if gap(u.at,at)<=radius+7.&&score(u)>score(site){site=u;}
        }
        let mut defense=0;
        let guards=center(guards.iter().filter_map(|&(u,r)|{
            if gap(u.at,at)>r&&gap(u.at,site.at)>r{return None}
            defense+=i64::from(u.cost.max(100));
            Some(u.at)
        }));
        out.push(Objective{gate:front.gate,target:site.ptr,value:site.value(),defense,guards,hover:false});
    }
    out
}

// Counts in the normal range keep the scalar readiness calculation.
// Only oversized values borrow the validated decimal from the policy.
#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd)]
enum Minimum<'a>{Count(u32),Wide(&'a str)}
impl<'a> Minimum<'a>{
    fn from_rule(row:&'a str)->Self{
        match row.split_once(','){
            None=>Self::Count(0),
            Some((_,n))=>n.parse().map(Self::Count).unwrap_or(Self::Wide(n)),
        }
    }
    // Helicopters compare only with the length of an in-memory roster.
    fn roster_limit(self)->usize{
        match self{Self::Count(n)=>n as usize,Self::Wide(n)=>n.parse().unwrap_or(usize::MAX)}
    }
}
#[derive(Clone,Copy,Debug)]
struct Member<'a>{uid:u32,at:Pos,cost:i32,min:Minimum<'a>,mobile:bool,hover:bool}
type Members<'a>=HashMap<Ptr,Member<'a>>;
fn power(ids:impl IntoIterator<Item=Ptr>,all:&Members)->i64{
    ids.into_iter().filter_map(|p|all.get(&p)).map(|u|i64::from(u.cost.max(100))).sum()
}
// Readiness is an exact sum of unit fractions, including heterogeneous or modded minima.
// Compare the remaining numerator to zero after every contribution, without rounding.
fn ready<'a,'v:'a>(members:impl Iterator<Item=&'a Member<'v>>)->bool{
    let mut counts=BTreeMap::new();
    for u in members{
        let d=u.min.max(Minimum::Count(1));let count=counts.entry(d).or_insert(0u32);*count+=1;
        if let Minimum::Count(limit)=d {if *count>=limit{return true}}
    }
    if counts.len()<2{return false}
    fn mul(words:&mut Vec<u32>,v:u32){
        let mut carry=0;
        for x in words.iter_mut(){let y=u64::from(*x)*u64::from(v)+carry;*x=y as u32;carry=y>>32;}
        if carry!=0{words.push(carry as u32)}
    }
    #[cold]
    fn wide_mul(words:&mut Vec<u32>,digits:&str){
        let mut result=vec![0u32;words.len()];
        for digit in digits.bytes(){
            let mut carry=0u64;
            for (i,w) in result.iter_mut().enumerate(){
                let add=u64::from(words.get(i).copied().unwrap_or(0))*u64::from(digit-b'0');
                let v=u64::from(*w)*10+add+carry;
                *w=v as u32;carry=v>>32;
            }
            if carry!=0{result.push(carry as u32)}
        }
        *words=result;
    }
    fn scale(words:&mut Vec<u32>,d:Minimum){
        match d{Minimum::Count(n)=>mul(words,n),Minimum::Wide(s)=>wide_mul(words,s)}
    }
    let mut whole=vec![1u32];let mut left=vec![1u32];
    for (d,count) in counts{
        scale(&mut left,d);let mut part=whole.clone();mul(&mut part,count);
        if left.len()<part.len()||left.len()==part.len()&&left.iter().rev().cmp(part.iter().rev()).is_le(){return true}
        let mut borrow=0i64;
        for(i,x)in left.iter_mut().enumerate(){
            let diff=i64::from(*x)-i64::from(part.get(i).copied().unwrap_or_default())-borrow;
            *x=diff as u32;borrow=i64::from(diff<0);
        }
        while left.last()==Some(&0){left.pop();}
        scale(&mut whole,d);
    }
    false
}
#[derive(Default,Debug,Clone)]
struct Squad{
    id:u32,target:Ptr,gate:Pos,members:BTreeSet<Ptr>,rear:BTreeSet<Ptr>,
    launched:bool,home:bool,retreat:bool,state:campaign::State,
}
#[derive(Default)]
struct Roster{
    next:u32,squads:Vec<Squad>,wait:BTreeMap<(Ptr,u32),u32>,
}
enum To{Gate(Pos),Peer(Ptr)}
struct Batch<'a>{
    frame:u32,assembly:f64,encounter:f64,wait:f64,detour:bool,
    members:&'a Members<'a>,options:&'a [Objective],
}

impl Roster{
    fn allocate(&mut self,ctx:&Batch,mut pool:Vec<Ptr>,mut reachable:impl FnMut(Ptr,To)->bool,
          mut opening:impl FnMut(&Objective,&[Ptr])->bool)->Vec<Ptr>{
        if pool.is_empty(){return pool}
        let all=ctx.members;
        let mut existing=Vec::new();
        let mut occupied=HashSet::new();let mut targets=HashSet::new();
        for(i,s)in self.squads.iter().enumerate(){
            // Other tasks still own their units, but do not occupy a direction
            // or take its reinforcements, even when an old gate is retained.
            if s.state.task != campaign::Assignment::Direction
                || s.retreat || !s.members.iter().any(|p| all.contains_key(p)) {
                continue;
            }
            existing.push(i);occupied.insert(s.gate);targets.insert(s.target);
        }
        let origin=center(pool.iter().map(|p|all[p].at)).unwrap();
        let mut mobile:Vec<_>=pool.iter().copied().filter(|p|all[p].mobile).collect();
        let mut ordered=ctx.options.iter().collect::<Vec<_>>();
        ordered.sort_by_cached_key(|o|{
            let near=mobile.iter().copied().filter(|p|gap(all[p].at,mid(o.gate))<=ctx.encounter);
            let local=near.clone().count()>=3&&power(near.clone(),all)>=o.defense&&ready(near.map(|p|&all[&p]));
            (targets.contains(&o.target),!local,std::cmp::Reverse(o.merit(origin).to_bits()),o.gate)
        });
        let mut waiting=false;let mut new=vec![];
        for &o in &ordered{
            if occupied.contains(&o.gate){continue}
            if targets.contains(&o.target)&&ordered.iter().any(|q|!targets.contains(&q.target)&&!occupied.contains(&q.gate)){continue}
            let mut required=if existing.is_empty()&&new.is_empty(){mobile.len().min(3)}else{3};
            if o.hover{
                required=required.min(mobile.iter().filter(|&p|all[p].hover).count());
                if required==0{continue}
            }
            if mobile.len()<required||mobile.is_empty()||!ready(mobile.iter().map(|p|&all[p])){waiting=true;break}
            let mut candidates:Vec<_>=mobile.iter().copied().filter(|p|!o.hover||all[p].hover).collect();
            let d=|p:Ptr|gap(all[&p].at,mid(o.gate)).to_bits();
            candidates.sort_by_key(|&p|(d(p),p));
            let Some(&seed)=candidates.iter().find(|&&p|reachable(p,To::Gate(o.gate)))else{continue};
            candidates.sort_by_cached_key(|&p|{
                let offset=gap(all[&p].at,all[&seed].at);
                (offset>ctx.assembly,offset.to_bits(),d(p),p)
            });
            let mut team=vec![];let mut strength=0;
            for p in candidates{
                if !reachable(p,To::Gate(o.gate)){continue}
                team.push(p);strength+=i64::from(all[&p].cost.max(100));
                if team.len()>=required&&ready(team.iter().map(|p|&all[p]))&&o.funded(strength,ctx.detour)&&opening(o,&team){break}
            }
            if team.is_empty()||team.len()<required||!ready(team.iter().map(|p|&all[p]))||!opening(o,&team){continue}
            if !o.funded(strength,ctx.detour)&&(!new.is_empty()||!existing.is_empty()||ctx.detour){continue}
            let s=Squad{id:self.next,target:o.target,gate:o.gate,members:team.into_iter().collect(),..Default::default()};
            self.next+=1;
            pool.retain(|p|!s.members.contains(p));mobile.retain(|p|!s.members.contains(p));
            targets.insert(o.target);occupied.insert(o.gate);new.push(self.squads.len());self.squads.push(s);
            if mobile.is_empty(){break}
        }
        if waiting{
            self.wait=mobile.iter().map(|&p|{
                let key=(p,all[&p].uid);
                (key,self.wait.get(&key).copied().unwrap_or(ctx.frame))
            }).collect();
            if self.wait.values().min().is_none_or(|&first|(ctx.frame.saturating_sub(first)as f64)<2.*ctx.wait){return pool}
        }else{self.wait.clear()}
        let lanes:HashMap<_,_>=ordered.iter().map(|&o|(o.gate,o)).collect();
        let receivers:Vec<_>=new.into_iter().chain(existing).filter(|&i|{
            let s=&self.squads[i];!s.home&&lanes.contains_key(&s.gate)
        }).collect();
        for p in mobile{
            let mut ranked=receivers.clone();
            ranked.sort_by_cached_key(|&i|{
                let s=&self.squads[i];let o=lanes[&s.gate];
                let priority=(o.value+o.defense)as f64/(s.members.len()+1)as f64/(1.+gap(all[&p].at,mid(o.gate))/65.);
                (std::cmp::Reverse(priority.to_bits()),s.id)
            });
            for i in ranked{
                let s=&mut self.squads[i];
                if lanes[&s.gate].hover&&!all[&p].hover{continue}
                if !s.members.iter().any(|&n|all.contains_key(&n)&&reachable(p,To::Peer(n))){continue}
                s.members.insert(p);pool.retain(|&q|q!=p);
                if s.launched{s.rear.insert(p);}
                break
            }
        }
        pool
    }
}
#[cfg(test)]
#[path="directions_tests.rs"]
pub(super) mod tests;

type Identity=(Ptr,u32,Ptr,Pos,i32,i32);
#[derive(PartialEq,Eq)]
struct Key{
    session:u64,ground:u64,scale:[u64;2],sites:Vec<Identity>,bases:Vec<Identity>,mask:Vec<i32>,trees:BTreeSet<Pos>,
}
#[derive(Default)]
struct Theater{
    previous:Option<Key>,land:fronts::Approach,revision:u64,reach:Connectivity,
    hover:Option<fronts::Approach>,
}
fn number_setting(v:&View,name:&str,default:f64)->f64{
    get(&v.books.cfg.tactical,"Maneuver",name).parse().unwrap_or(default)
}
// Optional switches for mods with their own spacing, reinforcement or
// screening assumptions. Existing books use the current rules by default.
pub(super) fn maneuver_enabled(v:&View,name:&str)->bool{
    let value=get(&v.books.cfg.tactical,"Maneuver",name);
    value.is_empty()||yes(value)
}
// Durations in Maneuver.ini may be fractional. Compare elapsed time at
// the first whole frame reaching a threshold. Absolute deadlines in the
// planner are computed by adding the duration before the comparison.
fn elapsed_frames(value:f64)->u32{value.ceil()as u32}
fn deadline(now:u32,value:f64)->u32{elapsed_frames(f64::from(now)+value)}
fn formation_wait(v:&View)->f64{number_setting(v,"FormationWaitFrames",90.)}
fn formation_grace(v:&View)->u32{elapsed_frames((2.*formation_wait(v)).max(180.))}
fn tank_minimum(v:&View)->usize{number_setting(v,"TankFormationMinUnits",5.).ceil()as usize}
fn ignored(reg:&str)->bool{matches!(reg,"GAWALL"|"NAWALL"|"GAFWLL"|"GADUMY"|"CAOUTP"|"GATECHD")}
impl Theater{
    fn prepare(&mut self,v:&View,owners:&[u32])->Vec<Objective>{
        let w=v.w;
        let targets:Vec<_>=v.enemy.iter().copied().filter(|o|o.object_type==6&&!ignored(w.name(o))).collect();
        let bases:Vec<_>=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6&&owners.contains(&o.pointer_house)&&!ignored(w.name(o))).collect();
        let sources:Vec<_>=bases.iter().copied().filter(|o|w.yard(w.name(o))||w.war(w.name(o))).collect();
        let origins=if sources.is_empty(){bases}else{sources};
        let identities=|list:&[&Object]|{
            let mut result:Vec<_>=list.iter().map(|o|{
                let s=w.size(o.pointer_technotypeclass);(o.pointer_self,o.unique_id,o.pointer_house,point(o),s.w,s.h)
            }).collect();
            result.sort_unstable();result
        };
        let radius=number_setting(v,"BaseRadius",6.);
        let support=number_setting(v,"DirectionSupport",12.);
        let mut mask=v.snap.obstacles().to_vec();mask.sort_unstable();mask.dedup();
        let key=Key{session:v.snap.s.economy_session_id,ground:v.w.ground.revision,scale:[radius.to_bits(),support.to_bits()],sites:identities(&targets),
            bases:identities(&origins),mask,trees:w.trees.iter().copied().collect()};
        if self.previous.as_ref()!=Some(&key){
            if self.previous.as_ref().is_none_or(|old|old.session!=key.session||old.ground!=key.ground||old.mask!=key.mask){
                self.reach=Connectivity::build(&fronts::Map::land(v,false));
            }
            self.land=fronts::Map::land(v,true).geometry(v,targets,origins);
            self.hover=None;
            self.previous=Some(key);
            self.revision+=1;
        }
        self.scores(v,&self.land.fronts,radius)
    }
    fn water(&mut self,v:&View,owners:&[Ptr])->Vec<Objective>{
        if self.hover.is_none(){
            let reached:HashSet<_>=self.land.fronts.iter().flat_map(|f|f.sites.iter().copied()).collect();
            let targets=v.enemy.iter().copied().filter(|o|o.object_type==6&&!ignored(v.w.name(o))).collect::<Vec<_>>();
            let mut extra=fronts::Approach::default();
            if targets.iter().any(|o|!reached.contains(&o.pointer_self)){
                let bases=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6&&owners.contains(&o.pointer_house)&&!ignored(v.w.name(o))).collect::<Vec<_>>();
                let sources=bases.iter().copied().filter(|o|v.w.yard(v.w.name(o))||v.w.war(v.w.name(o))).collect::<Vec<_>>();
                let mut map=fronts::Map::land(v,true);
                map.edges=&v.w.ground.hover;
                for (i,k)in map.blocked.iter_mut().enumerate(){
                    if v.w.nav.water[i]&&!v.snap.footprint().contains(&map.loc[i])&&!v.w.trees.contains(&map.loc[i]){*k=false}
                }
                extra=map.geometry_with_paths(v,targets,if sources.is_empty(){bases}else{sources},false);
                extra.fronts.retain(|f|!reached.contains(&f.primary)&&self.land.fronts.iter().all(|g|g.gate!=f.gate));
            }
            self.hover=Some(extra)
        }
        self.water_scores(v)
    }
    fn water_scores(&self,v:&View)->Vec<Objective>{
        let mut fronts=self.land.fronts.clone();
        let extra=self.hover.as_ref().map_or(&[][..],|a|a.fronts.as_slice());
        fronts.extend_from_slice(extra);
        let mut scores=self.scores(v,&fronts,number_setting(v,"BaseRadius",6.));
        for o in &mut scores{o.hover=extra.iter().any(|f|f.gate==o.gate)}
        scores
    }
    fn scores(&self,v:&View,fronts:&[Front],radius:f64)->Vec<Objective>{
        let w=v.w;
        let enemies:Vec<_>=v.enemy.iter().map(|&o|{
            let n=w.name(o);
            let reg=if w.refn(n){"GAREFN"}else if w.war(n){"GAWEAP"}else if w.yard(n){"GACNST"}else{n};
            Enemy{ptr:o.pointer_self,reg,at:ground::raw(o),cost:w.price(o),building:o.object_type==6,
               domain:o.movement_domain,miner:o.is_harvester,range:w.profile(o).map_or(0.,|p|p.reach())}
        }).collect();
        options(&enemies,fronts,radius,number_setting(v,"EncounterRadius",12.))
    }
}
// Reciprocal transitions can share one component. A one-way tunnel only joins the
// outgoing reachability set, never the reverse set.
#[derive(Default)]
struct Connectivity{labels:Vec<usize>,to:HashMap<usize,HashSet<usize>>}
impl Connectivity{
    fn build(map:&fronts::Map)->Self{
        let mut labels=vec![usize::MAX;map.loc.len()];
        let mut stack=vec![];let mut arcs=vec![];
        for i in 0..labels.len(){
            if map.blocked[i]||labels[i]!=usize::MAX{continue}
            labels[i]=i;stack.push(i);
            while let Some(a)=stack.pop(){
                for &(b,_)in &map.edges[a]{
                    if map.blocked[b]||labels[b]==i{continue}
                    if !map.edges[b].iter().any(|&(u,_)|u==a){arcs.push((a,b));continue}
                    if labels[b]==usize::MAX{labels[b]=i;stack.push(b);}
                }
            }
        }
        let mut direct=HashMap::<usize,Vec<usize>>::new();
        for (a,b)in arcs{direct.entry(labels[a]).or_default().push(labels[b]);}
        let mut to=HashMap::new();
        for &a in direct.keys(){
            let mut seen=HashSet::new();stack.push(a);
            while let Some(b)=stack.pop(){
                if seen.insert(b){if let Some(edges)=direct.get(&b){stack.extend_from_slice(edges);}}
            }
            to.insert(a,seen);
        }
        Self{labels,to}
    }
    fn label(&self,v:&View,p:Pos)->Option<usize>{
        let index=*v.w.nav.idx.get(&p)? as usize;
        self.labels.get(index).copied().filter(|&i|i!=usize::MAX)
    }
    fn connected(&self,v:&View,a:Pos,b:Pos)->bool{
        let (Some(x),Some(y))=(self.label(v,a),self.label(v,b))else{return false};
        x==y||self.to.get(&x).is_some_and(|s|s.contains(&y))
    }
}
pub(super) fn assignment<'a>(v:&View<'a>,o:&Object)->&'a str{
    for_name(v,o,v.w.name(o))
}
fn for_name<'a>(v:&View<'a>,o:&Object,name:&str)->&'a str{
    let owner=v.snap.s.houses.iter().find(|h|h.self_==o.pointer_house).unwrap_or(v.h);
    registered(v,owner,name)
}
pub(super) fn truck_role(v:&View,name:&str)->bool{
    registered(v,v.h,name).split(',').next().unwrap_or("").trim()=="DESOHTKMOV"
}
fn registered<'a>(v:&View<'a>,owner:&House,name:&str)->&'a str{
    owner_assignment(v.w,owner,name,v.nest.len()>1 && v.nest.contains(&owner.self_))
}
pub(super) fn owner_assignment<'a>(w:&'a World,owner:&House,name:&str,together:bool)->&'a str{
    let tree=&w.books(owner.self_).cfg.tactical;
    let countries=&w.catalog.countries;
    // ManeuverConfig.assignment consults the whole explicit section first.
    // Registration selects a side only when the owner's section is absent.
    let choice=if owner.faction!="Maneuver"&&tree.contains_key(&owner.faction){owner.faction.as_str()}else{
        countries.side(&owner.faction).unwrap_or("Default")
    };
    let line=get(tree,choice,name);
    policy_books::assignment(if line.is_empty(){get(tree,"Default",name)}else{line},together)
}
pub(super) fn role<'a>(v:&View<'a>,o:&Object)->&'a str{match assignment(v,o).split(',').next().unwrap_or("").trim(){""=>"DUMMY",name=>name}}
fn member<'a>(v:&View<'a>,o:&Object,nav:&Connectivity)->Member<'a>{
    let zone=v.w.catalog.get(v.w.name(o),"MovementZone");let row=assignment(v,o);
    let min=Minimum::from_rule(row);
    Member{uid:o.unique_id,at:ground::raw(o),cost:v.w.price(o),min,mobile:if march::domain(v,o)==4{march::start(v,o)}else{nav.label(v,point(o)).is_some()},
        hover:zone.contains("Amphibious")||zone=="Hover"}
}

pub(super) fn infantry_step(v:&View,u:&Object,q:Pos)->bool{march::foundation_exit(v,u,q)}
pub(super) fn pad_step(v:&View,u:&Object,b:&Object,q:Pos)->bool{march::service_prefix(v,u,q,b)}
pub(super) fn can_exit(v:&View,u:&Object)->bool{
    if u.object_type!=1||!live(u){return false}
    let at=point(u);
    v.snap.s.objects.iter().any(|b|{
        if b.object_type!=6||!live(b){return false}
        let pos=point(b);let size=v.w.size(b.pointer_technotypeclass);
        let offset=(at.0-pos.0,at.1-pos.1);
        if !(0..size.w).contains(&offset.0)||!(0..size.h).contains(&offset.1){return false}
        let n=v.w.name(b);let refinery=yes(v.w.catalog.get(n,"Refinery"));
        if u.pointer_house==b.pointer_house{
            return refinery||v.w.catalog.get(n,"Factory").eq_ignore_ascii_case("UnitType")
        }
        refinery&&allied_dock(v,u,b)
    })
}
fn allied_dock(v:&View,u:&Object,b:&Object)->bool{
    let pos=point(b);
    if u.object_type!=1||u.is_harvester||u.pointer_house==b.pointer_house||point(u)!=(pos.0+3,pos.1+1)||
        u.coordinates.is_none()||!v.snap.allies.cohort(v.snap.s,v.h).contains(&u.pointer_house){return false}
    let house=|ptr|v.snap.s.houses.iter().find(|h|h.self_==ptr&&!h.defeated&&(0..32).contains(&h.array_index));
    let(Some(a),Some(host))=(house(u.pointer_house),house(b.pointer_house))else{return false};
    if a.allies_mask&(1<<host.array_index)==0&&host.allies_mask&(1<<a.array_index)==0{return false}
    v.snap.s.objects.iter().any(|m|m.pointer_house==b.pointer_house&&live(m)&&m.is_harvester&&
           m.first_radio_link==b.pointer_self&&m.first_radio_link!=0&&m.stored_resource_units>0.)
}
impl Connectivity{
    fn from_unit(&self,v:&View,u:&Object,to:Pos)->bool{
        let at=point(u);
        if march::domain(v,u)==4{return march::distance(v,u,mid(to),0.5,f64::INFINITY).is_finite()}
        if self.label(v,at).is_some(){return self.connected(v,at,to)}
        let Some(&i)=v.w.nav.idx.get(&at)else{return false};
        if !can_exit(v,u){return false}
        at==to||v.w.ground.edges[i as usize].iter().any(|&(j,_)|self.connected(v,v.w.nav.cells[j],to))
    }
}

#[path="march.rs"] mod march;

#[path="campaign.rs"] mod campaign;
#[cfg(test)] pub(super) use campaign::fixtures;
pub(super) use campaign::{Director,Commands,Dispatch,Actions,hostile};
pub(crate) use campaign::Native;
pub(super) use campaign::drain::Drain;
pub(super) use campaign::reaction::Reaction;

pub(super) use march::Paths;
#[path="timing.rs"] mod timing;
pub(super) use timing::{DefenseGoals,OpeningMemo,OrdinaryGoals};

pub(super) fn accessible(v:&View,u:&Object,cell:Pos)->bool{march::allowed(v,cell,march::domain(v,u))}

impl Brain{
    pub(crate) fn maneuvers(brains:&mut [Self],idx:usize,s:&Snap,p:&mut Plan,io:&mut impl Native,trace:bool)->Result<()>{
        let Some(mut cmd)=p.maneuver.take()else{return Ok(())};
        if !brains[idx].director.waiting(){
            let owner=brains[idx].ptr;
            for member in brains.iter_mut().filter(|b|b.ptr==owner||p.peers.contains(&b.ptr)){
                member.drain.observe(s,member.ptr,&cmd.orders);
            }
        }
        let b=&mut brains[idx];
        let Some(h)=s.s.houses.iter().find(|h|h.array_index==b.id&&h.self_==b.ptr&&controlled(h))else{return Ok(())};
        let v=View::build(s,h);
        b.director.share_contacts(&v);
        let urgent=b.director.waiting();
        if trace&&urgent{p.early.push(cmd.orders.clone());}
        if trace&&!urgent{
            let observe=|o:&campaign::Actions|o.iter().map(|(&id,a)|{
                (id,s.index.get(&id).map(|u|u.unique_id),a.squad,a.reason.clone(),a.goal().or_else(||a.limits.cycle.map(|p|(p.0 as f64,p.1 as f64))),a.target,a.safety,a.stationary)
            }).collect::<Vec<_>>();
            io.observe(serde_json::json!({"peers":p.peers,
                "flight_ammo":&s.ammo,"sea_draws":b.director.fleet_draws(),"escort_jobs":b.director.jobs.iter().map(|j|((j.owner,j.unit,j.uid),j.goal,&j.clear)).collect::<Vec<_>>(),
                "squads":b.director.roster.squads.iter().map(|s|{
                (s.id,format!("{:?}",s.state.task),s.gate,s.target,&s.members,&s.rear,s.home,s.retreat,s.launched)
            }).collect::<Vec<_>>(),"early":p.early.iter().map(observe).collect::<Vec<_>>(),"actions":observe(&cmd.orders),
                "nest_roles":cmd.owned.iter().filter_map(|ptr|s.index.get(ptr)).filter_map(|o|{
                    let task=campaign::active_role(&v,o);
                    (matches!(task,"NESTMOV"|"NESTDOGMOV")||v.nest.len()>1&&task=="YAOKONG")
                        .then_some((o.pointer_house,o.pointer_self,task))
                }).collect::<Vec<_>>(),
                "locked":p.reserved,"grouped":s.troops.ready(v.f)}));
        }
        if !urgent{b.director.stranded_recruits(&v,&mut cmd,&p.reserved,&p.committed);}
        cmd.orders.retain(|ptr,_|!p.committed.contains(ptr));
        if b.director.check_markers(io){p.legs.clear();return Ok(())}
        if urgent&&!b.director.preview(){p.committed.extend(cmd.orders.keys().copied());}
        if p.peers.is_empty(){return b.dispatch.submit(&v,&mut b.director,io,cmd,&p.reserved)}
        let mut executors=Vec::new();
        let mut leader=None;
        for (i,member) in brains.iter_mut().enumerate(){
            if !p.peers.contains(&member.ptr){continue}
            let Some(owner)=s.s.houses.iter().find(|k|k.self_==member.ptr&&k.array_index==member.id&&controlled(k))else{continue};
            if i==idx{leader=Some(&mut member.director);}
            executors.push((owner.self_,View::build(s,owner),&mut member.dispatch));
        }
        let Some(ctx)=leader else{return Ok(())};
        for (_,view,_) in &executors{ctx.share_contacts(view);}
        executors.sort_by_key(|e|e.0);
        let mut consumed=HashSet::new();
        let mut batches=cmd.early;
        batches.push(cmd.orders);
        for mut batch in batches{
            // Preserve the barrier between urgent and ordinary orders across all houses.
            batch.retain(|ptr,_|consumed.insert(*ptr));
            let mut split:HashMap<u32,campaign::Actions>=HashMap::new();
            for (ptr,a) in batch{
                if let Some(u)=s.index.get(&ptr){split.entry(u.pointer_house).or_default().insert(ptr,a);}
            }
            for (owner,view,d) in &mut executors{
                io.seat(view.h.array_index,view.h.self_);
                let orders=split.remove(owner).unwrap_or_default();
                d.submit(view,ctx,io,Commands{orders,..Default::default()},&p.reserved)?;
            }
        }
        Ok(())
    }
}
