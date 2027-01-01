use super::*;
use super::super::timing;
use withdraw::{length,vector,coordinates};
use indexmap::IndexMap;
type Key=(Ptr,u32);
type Units<'a>=Vec<&'a Object>;
type Slots=BTreeMap<Ptr,Vector>;
const MARGIN:f64=1.5;
const LOOK:f64=4.1;

fn key(o:&Object)->Key{(o.pointer_self,o.unique_id)}
fn span(v:&View)->f64{number_setting(v,"FormationRadius",8.)}
fn assemble_until(v:&View)->u32{deadline(v.f,formation_wait(v))}
fn band(v:&View,u:&Object)->i32{
    let strength=v.w.types[&u.pointer_technotypeclass].strength;
    if strength<=0{0}else{(u.health as f64/strength as f64*20.)as i32}
}
fn here(units:&[&Object])->Slots{units.iter().map(|&u|(u.pointer_self,vector(raw(u)))).collect()}

#[derive(Default,PartialEq)]
struct MapKey{session:u64,ground:u64,sites:Vec<(Ptr,u32,Ptr,Pos)>,targets:Vec<Ptr>}
#[derive(Default,PartialEq)]
struct Signature{ours:Vec<(Ptr,i32)>,theirs:Vec<(Ptr,i32,i32,i32)>}
#[derive(Default)]
pub(super) struct Infantry{
    // Match JJCombatTests.launch, which supplies strategic permission externally.
    #[cfg(test)] pub(super) fixed_sortie:bool,
    #[cfg(test)] forecast_parties:[Vec<Ptr>;2],
    #[cfg(test)] observed_threats:Vec<Ptr>,
    identities:HashMap<Ptr,u32>,routes:indexmap::IndexMap<Ptr,f64>,map:Option<MapKey>,signature:Option<Signature>,checked:u32,
    target:Ptr,members:HashSet<Ptr>,returns:HashMap<Ptr,u32>,prediction_returns:HashSet<Ptr>,
    formations:IndexMap<Ptr,Group>,held:Vec<Ptr>,gi:HashMap<Ptr,Ptr>,
    support:HashMap<Key,Support>,grade:Option<i32>,
}
#[derive(Default,Clone)]
struct Support{hp:i32,when:u32,engaged:bool,attackers:HashSet<Key>}
#[derive(Default,Clone,PartialEq,Copy)]
enum Phase{#[default] Assemble,March,Wait,Fight,Return}
#[derive(Default,Clone)]
struct Group{
    identity:Vec<Key>,target:Key,slots:Slots,phase:Phase,until:u32,step_until:Option<u32>,route_wait:HashSet<Ptr>,
    reform:bool,contact:HashSet<Key>,combat_hp:HashMap<Key,i32>,engaged:bool,response:Option<Phase>,
    support:HashSet<Ptr>,cohesion:Option<Gather>,followers:HashSet<Ptr>,line:Slots,
}
#[derive(Default,Clone)]
struct Gather{
    identity:Vec<Key>,slots:Slots,until:u32,started:u32,ready:bool,valid:bool,progress:HashMap<Key,(f64,u32,Pos)>
}

impl Director{
    #[cfg(test)]
    pub(super) fn prior_sortie(&mut self,v:&View,target:Ptr,members:&[Ptr]){
        self.session=Some((v.snap.s.economy_session_id,v.h.self_));
        self.infantry.target=target;
        self.infantry.members=members.iter().copied().collect();
        self.infantry.identities=members.iter().map(|p|key(v.snap.index[p])).collect();
    }
    pub(super) fn infantry_schedule<'a>(&mut self,v:&View<'a>,units:&[&'a Object])->Result<()>{
        let infantry=&mut self.infantry;
        let ids=units.iter().map(|o|key(o)).collect::<HashMap<_,_>>();
        #[cfg(test)]
        if infantry.fixed_sortie{
            // A supplied sortie may include a recruit on its first frame.
            // It must still pass the normal identity check on every reuse.
            for (&p,&uid) in &ids{infantry.identities.entry(p).or_insert(uid);}
        }
        infantry.members.retain(|p|ids.get(p).is_some_and(|uid|infantry.identities.get(p)==Some(uid)));
        infantry.identities=ids;
        #[cfg(test)]
        if infantry.fixed_sortie{return Ok(())}
        if units.is_empty(){return Ok(())}
        self.infantry_permission(v)
    }
    fn infantry_permission<'a>(&mut self,v:&View<'a>)->Result<()>{
        let infantry=&mut self.infantry;
        let ctx=&self.awareness;
        let sites:Units=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6).collect();
        let targets:Units=v.enemy.iter().copied().filter(|o|o.object_type==6).collect();
        // Newly published passability can close or restore a route even when
        // all building IDs and positions are identical to the previous frame.
        let map=MapKey{session:v.snap.s.economy_session_id,ground:v.w.ground.revision,sites:sites.iter().map(|o|at(o)).collect(),targets:targets.iter().map(|t|t.pointer_self).collect()};
        if infantry.map.as_ref()!=Some(&map){
            let from:Units=sites.iter().copied().filter(|b|contact::shared(v,v.h.self_,b.pointer_house)).collect();
            infantry.routes=pressure::distances(v,&from,&targets,68.);
            infantry.routes.sort_unstable_keys();
            infantry.map=Some(map);infantry.signature=None;
        }
        let mut home=HashSet::new();let mut defenders=HashSet::new();
        for g in &v.snap.troops.list{
            if !g.members.iter().any(|p|v.snap.index.get(p).is_some_and(|o|contact::home(v,g.owner,raw(o)))){continue}
            let group=if ctx.owners.contains(&g.owner){&mut home}else{&mut defenders};
            group.extend(g.members.iter().copied());
        }
        let armed=|u:&Object|v.w.profile(u).is_some_and(|t|!t.weapons.is_empty())&&v.snap.participant(u);
        let ours:Units=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type!=6&&ctx.owners.contains(&o.pointer_house)&&
            !ctx.excluded.contains(&o.pointer_self)&&armed(o)&&(home.contains(&o.pointer_self)||infantry.members.contains(&o.pointer_self))).collect();
        infantry.members.retain(|p|!ctx.excluded.contains(p)&&v.snap.index.get(p).is_some_and(|o|live(o)&&ctx.owners.contains(&o.pointer_house)&&role(v,o)=="JJ"));
        let mut signal=Signature{ours:ours.iter().map(|o|(o.pointer_self,band(v,o))).collect(),
            theirs:v.enemy.iter().filter(|o|armed(o)).map(|o|(o.pointer_self,band(v,o),raw(o).0.div_euclid(512),raw(o).1.div_euclid(512))).collect()};
        signal.ours.sort_unstable();signal.theirs.sort_unstable();
        if infantry.signature.as_ref()==Some(&signal)&&v.f.saturating_sub(infantry.checked)<30{return Ok(())}
        infantry.signature=Some(signal);infantry.checked=v.f;infantry.target=0;infantry.grade=None;
        let Some((&id,_))=infantry.routes.iter().min_by_key(|(&p,&n)|(n.to_bits(),p))else{return Ok(())};
        let target=v.snap.index[&id];
        let owner=|b:&Object|contact::shared(v,target.pointer_house,b.pointer_house);
        let theirs:Units=v.enemy.iter().copied().filter(|o|owner(o)&&armed(o)&&(o.object_type==6||defenders.contains(&o.pointer_self))).collect();
        let radius=number_setting(v,"BaseRadius",6.)*2.;
        let committed=self.roster.squads.iter().filter(|s|s.launched&&!s.retreat&&v.snap.index.get(&s.target)
            .is_some_and(|b|b.object_type==6&&owner(b)&&gap(raw(b),raw(target))<=radius))
            .flat_map(|s|s.members.difference(&s.rear).copied()).collect::<HashSet<_>>();
        let mut army:Units=ours.into_iter().filter(|o|matches!(self.escorts.task(v,o),"JJ"|"T1TANK"|"YURITANK"|"WUZHI")||
            committed.contains(&o.pointer_self)||theirs.iter().any(|e|e.object_type==6&&v.in_range(o,e))).collect();
        let count=army.len();
        let towers=sites.into_iter().filter(|o|ctx.owners.contains(&o.pointer_house)&&armed(o)).collect();
        let mut coverage=[towers,theirs.clone()];contact::batteries(v,&mut coverage,&Default::default());
        army.append(&mut coverage[0]);
        let empty=theirs.is_empty();
        let teams=[army,theirs];
        #[cfg(test)] {infantry.forecast_parties=teams.each_ref().map(|g|g.iter().map(|o|o.pointer_self).collect());}
        if !empty{
            // Infantry approach both their selected defender and the base.
            // The defender may expose the squad to a second firing lane.
            let projected=contact::positions(v,&teams[0],&teams[1],&ctx.owners,false,true,Some(target));
            infantry.grade=contact::predict(v,ctx,&teams,true,None,&projected)?.and_then(|r|r.grade);
        }
        if count>0&&(empty||infantry.grade.is_some_and(|grade|grade>=1)){
            infantry.target=target.pointer_self;
            infantry.members=teams[0][..count].iter().filter(|o|role(v,o)=="JJ").map(|o|o.pointer_self).collect();
        }
        Ok(())
    }
    pub(super) fn publish_infantry<'a>(&mut self,v:&View<'a>,units:&[&'a Object],out:&Actions,cleanup:bool){
        let infantry=&mut self.infantry;
        if cleanup{
            let available=units.iter().map(|o|key(o)).collect::<HashMap<_,_>>();
            infantry.returns.retain(|p,uid|available.get(p)==Some(uid)&&!contact::home(v,v.h.self_,raw(v.snap.index[p])));
            if infantry.target==0{
                for &u in units{
                    let p=u.pointer_self;
                    if infantry.members.contains(&p)&&!infantry.gi.contains_key(&p)&&!contact::home(v,v.h.self_,raw(u)){
                        infantry.returns.insert(p,u.unique_id);
                    }
                }
            }
        }
        // The infantry phase can recall another unit or finish a return.
        // Pressure tanks below are tracked separately by home defense.
        infantry.forecast_returns(v,&mut self.awareness.returning);
        let mut active=vec![];let mut returning=vec![];
        for &u in units{
            let p=u.pointer_self;
            if infantry.returns.contains_key(&p){returning.push(u);}
            else if (infantry.target!=0||infantry.gi.contains_key(&p))&&infantry.members.contains(&p)&&
                !out.get(&p).is_some_and(|a|a.reason.contains("JJ:avoid DESO")){active.push(u);}
        }
        for s in &self.roster.squads{
            if s.state.task!=Assignment::Pressure||s.state.released||s.home{continue}
            for p in &s.members{
                if self.awareness.priority.contains(p)||self.awareness.excluded.contains(p){continue}
                if let Some(&o)=v.snap.index.get(p){
                    if s.state.pressure.returning{returning.push(o)}else if !s.rear.contains(p){active.push(o)}
                }
            }
        }
        let mut fights=HashSet::new();
        for g in infantry.formations.values().filter(|g|g.response==Some(Phase::Fight)){
            for &id in &g.identity{fights.extend(g.contact.iter().map(|&t|(id,t)));}
        }
        self.watch.publish(v,&self.awareness,&active,&returning,&fights);
        self.deso.infantry_target=infantry.target;
        self.deso.infantry_members.clone_from(&infantry.members);
        self.deso.in_formation=infantry.formations.values().flat_map(|g|g.identity.iter().map(|k|k.0)).collect();
    }
}

fn sentry(v:&View,u:&Object,reason:&str)->Action{
    let candidates=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect::<Vec<_>>();
    let target=contact::best(v,u,&candidates,"",f64::INFINITY,true,false,None).map_or(0,|t|t.pointer_self);
    let mut a=Action::direct(Purpose::Guard,Step::Hold,target,reason);
    a.limits.sentry=true;a
}
fn advance(v:&View,goal:Vector,options:Vec<Vector>,reason:&str)->Action{
    let step=Step::Move{goal:coordinates(goal),stop:0.,max:span(v)+2.,exact:false,alternatives:options.iter().copied().map(coordinates).collect()};
    let mut a=Action::direct(Purpose::Advance,step,0,reason);
    a.precise=Some((goal,options));a.limits.pressure=true;a
}
fn separation(v:&View,p:Vector,o:&Object)->f64{
    if o.object_type!=6{return d(p,raw(o))}
    let (x,y)=point(o);let size=v.w.size(o.pointer_technotypeclass);
    let axis=|q:f64,a:i32,w:i32|(a as f64-q).max(q-(a+w)as f64).max(0.);
    axis(p.0/256.,x,size.w).hypot(axis(p.1/256.,y,size.h))
}
fn safe(v:&View,u:&Object,at:Vector)->bool{safe_with_margin(v,u,at,MARGIN)}
fn safe_with_margin(v:&View,u:&Object,at:Vector,margin:f64)->bool{
    let own=radius(v,u);
    let mut probe=None;
    for &t in &v.enemy{
        let gap=separation(v,at,t);
        if gap>own.max(radius(v,t))+margin{continue}
        let unit=probe.get_or_insert_with(||{
            let mut copy=u.clone();copy.coordinates=Some(ground::xy(coordinates(at)));copy
        });
        let reach=contact::reach(v,unit,t,false).max(contact::reach(v,t,unit,false));
        if reach>0.&&gap<=reach+margin{return false}
    }
    true
}
fn walk(a:Vector,b:Vector)->impl Iterator<Item=Vector>{
    let n=(length(a,b)*4.).ceil().max(1.)as usize;
    (0..=n).map(move|i|(a.0+(b.0-a.0)*i as f64/n as f64,a.1+(b.1-a.1)*i as f64/n as f64))
}
fn segment(v:&View,u:&Object,end:Vector)->bool{walk(vector(raw(u)),end).all(|q|safe(v,u,q))}
fn waypoint(v:&View,u:&Object,target:&Object,held:&[Ptr])->Option<Vector>{
    let occupied=held.iter().filter(|&&p|p!=u.pointer_self).map(|p|(raw(v.snap.index[p]),0.75)).collect::<Vec<_>>();
    let stop=(contact::reach(v,u,target,false)+MARGIN).max(1.);
    let t=Exposure::new(v,u);
    // Every accepted segment from outside tower coverage ends outside it.
    // Leave the escape rule intact for units already under fire.
    if t.defended()&&t.clear(vector(raw(u))){
        let kind=march::domain(v,u);
        let from=road::cell(raw(u));
        if !march::possible_stop(vector(raw(target)),stop,|p|
            p==from||march::allowed(v,p,kind)&&t.clear(vector(ground::mid(p)))){return None}
    }
    march::detour(v,u,raw(target),stop,&HashSet::new(),&occupied,None,12000,f64::INFINITY,|a,b|t.segment(a,b))?
        .into_iter().take_while(|&q|gap(raw(u),q)<=LOOK).map(vector).filter(|&p|segment(v,u,p)).last()
}
fn advance_slots(v:&View,team:&[&Object],s:&mut Group,t:&Object,held:&[Ptr]){
    let walkers=team.iter().copied().filter(|o|march::allowed(v,point(o),march::domain(v,o))).collect::<Vec<_>>();
    let anchor=(!walkers.is_empty()).then(||pressure::core(v,&walkers));
    let lead=anchor.and_then(|u|waypoint(v,u,t,held));
    let motion=anchor.zip(lead).map(|(u,p)|{let a=raw(u);(p.0-a.0 as f64,p.1-a.1 as f64)});
    s.route_wait.clear();s.slots=here(team);
    let mut assigned=HashSet::new();
    let spread=maneuver_enabled(v,"SpreadInfantry");
    for &u in team{
        let p=u.pointer_self;let (x,y)=raw(u);
        let goal=motion.map(|(dx,dy)|(x as f64+dx,y as f64+dy)).filter(|&q|
            march::vector_distance(v,u,q,0.,LOOK+1.)<=LOOK+1.&&segment(v,u,q)&&held.iter().all(|&id|id==p||d(q,raw(v.snap.index[&id]))>=0.75))
            .or_else(||if anchor.is_some_and(|a|a.pointer_self==p){lead}else{waypoint(v,u,t,held)});
        if let Some(mut q)=goal{
            let cell=road::cell(coordinates(q));
            if spread&&assigned.contains(&cell){
                let candidate=offset(v,u,cell,&assigned,true);
                if let Some(side)=candidate{q=vector(side)}
            }
            assigned.insert(road::cell(coordinates(q)));
            s.slots.insert(p,q);
        }else{s.route_wait.insert(p);}
    }
    s.step_until=Some(assemble_until(v));
}
// Reuse the same safety and terrain tests as the advance. Rank candidates
// deterministically, without a full route search for every adjacent tile.
fn offset(v:&View,u:&Object,center:Pos,taken:&HashSet<Pos>,advancing:bool)->Option<Pos>{
    let (x,y)=center;
    let here=point(u);
    let risk=Exposure::new(v,u);
    let mut choices=Vec::new();
    for i in x-2..=x+2{for j in y-2..=y+2{
        let cell=(i,j);
        if cell==here||taken.contains(&cell)||v.w.trees.contains(&cell)||!march::open(v,cell){continue}
        let q=mid(cell);let n=gap(raw(u),q);
        if n>LOOK+1.||n<0.65{continue}
        choices.push((((x-i).pow(2)+(y-j).pow(2)),n.to_bits(),q));
    }}
    choices.sort_unstable();
    choices.into_iter().map(|(_,_,q)|q).find(|&q|
        march::direct_to(v,u,vector(q),None)&&risk.point(q)&&risk.segment(raw(u),q)&&risk.rad_segment(raw(u),q)&&
        (!advancing||segment(v,u,vector(q))))
}
// Independent groups and home sentries can still converge on the same
// destination. Only move idle, unengaged soldiers or adjust a short leg.
pub(super) fn separate(v:&View,units:&[&Object],out:&mut Actions){
    if units.len()<2||!maneuver_enabled(v,"SpreadInfantry"){return}
    let mut taken=HashSet::new();
    let mut conflicts=Vec::new();
    for &u in units{
        let p=u.pointer_self;
        let a=out.get(&p);
        let free=u.object_type==15&&!u.airborne&&u.movement_domain==1&&!u.deployed&&!u.deploying&&!u.undeploying&&
            u.transporter==0&&u.target_object==0&&a.is_some_and(|a|a.target==0&&!a.safety&&!a.escaping&&
            !a.limits.egress&&a.limits.toggle.is_none()&&matches!(a.purpose,Purpose::Advance|Purpose::Guard|Purpose::Rally|Purpose::Assemble));
        let goal=a.and_then(Action::goal);
        let cell=goal.map_or_else(||point(u),|q|road::cell(coordinates(q)));
        if !taken.insert((u.pointer_house,cell))&&free&&
            (goal.is_some_and(|q|d(q,raw(u))<=LOOK+1.)||goal.is_none()&&u.speed_percentage==0.){
            conflicts.push((u,cell));
        }
    }
    if conflicts.is_empty(){return}
    let mut busy:HashSet<_>=taken.into_iter().map(|(_,q)|q).collect();
    busy.extend(units.iter().map(|u|point(u)));
    for (u,cell) in conflicts{
        if !safe(v,u,vector(raw(u))){continue}
        if let Some(q)=offset(v,u,cell,&busy,true){
            busy.insert(road::cell(q));
            let mut order=advance(v,vector(q),vec![],"JJ:open spacing");
            order.squad=out[&u.pointer_self].squad;
            out.insert(u.pointer_self,order);
        }
    }
}
fn roll(v:&View,team:&[&Object],s:&mut Group,t:&Object,held:&[Ptr],out:&mut Actions){
    if !matches!(s.phase,Phase::Assemble|Phase::March){s.phase=Phase::March;s.slots=here(team);}
    s.line.clear();
    let mut reached=team.iter().all(|o|s.route_wait.contains(&o.pointer_self)||d(s.slots[&o.pointer_self],raw(o))<=0.9);
    if s.phase==Phase::Assemble&&(reached||v.f>=s.until){
        s.phase=Phase::March;s.slots=here(team);reached=true;
    }
    if s.phase==Phase::March{
        let renew=team.iter().any(|o|if s.route_wait.contains(&o.pointer_self){march::allowed(v,point(o),march::domain(v,o))}
            else{d(s.slots[&o.pointer_self],raw(o))<=1.8});
        if reached||renew||s.step_until.is_some_and(|f|v.f>=f){advance_slots(v,team,s,t,held);}
    }
    for &u in team{
        let p=u.pointer_self;
        if s.route_wait.contains(&p){
            if march::allowed(v,point(u),march::domain(v,u)){out.insert(p,sentry(v,u,"JJ:advance route wait"));}
            continue
        }
        let reason=if s.phase==Phase::March{"JJ:advance march"}else{"JJ:advance assemble"};
        let goal=s.slots[&p];
        let a=if d(goal,raw(u))<=0.7{sentry(v,u,reason)}else{
            let alternatives=[(0.,1.),(0.,-1.),(1.,0.),(-1.,0.)].into_iter().map(|(x,y)|(goal.0+x*256.,goal.1+y*256.))
                .filter(|&q|segment(v,u,q)&&march::vector_distance(v,u,q,0.,4.)<=4.).collect();
            advance(v,goal,alternatives,reason)
        };
        out.insert(p,a);
    }
}
impl Infantry{
    // Sweep once, before the first team. A later team must not erase support
    // recorded by a member sent home earlier in this same decision.
    fn start_support_round(&mut self,frame:u32){
        let Self{members,identities,returns,support,..}=self;
        support.retain(|&(p,uid),z|frame.saturating_sub(z.when)<=30&&members.contains(&p)&&
            identities.get(&p)==Some(&uid)&&!returns.contains_key(&p));
    }

    // Only after the original slot and its native alternatives failed. The
    // ordinary combat graph intentionally ignores neutral buildings.
    pub(super) fn retry_march<'a>(&self,v:&View<'a>,u:&'a Object,a:&Action,planned:Vector)->Option<Vec<Pos>>{
        let p=u.pointer_self;
        if a.purpose!=Purpose::Advance||a.reason!="JJ:advance march"||a.target!=0||a.safety||a.escaping||
            !a.threats.is_empty()||a.limits.escape||a.limits.egress||a.limits.radiation||a.limits.cost.is_some()||
            a.limits.rerouted||a.limits.contact||u.object_type!=15||u.movement_domain!=1||!live(u)||u.pointer_house!=v.h.self_||
            u.target_object!=0||u.deployed||u.deploying||u.undeploying||u.transporter!=0||self.returns.contains_key(&p)||
            !self.members.contains(&p)||!danger(v,u).is_empty(){return None}
        let g=self.formations.values().find(|g|g.phase==Phase::March&&g.identity.contains(&key(u))&&
            g.slots.get(&p)==Some(&planned)&&!g.support.contains(&p)&&!g.route_wait.contains(&p))?;
        let &target=v.enemy.iter().find(|t|key(t)==g.target&&live(t))?;
        if *self.gi.get(&p).unwrap_or(&self.target)!=g.target.0{return None}
        let mut mask=v.snap.occupied.clone();
        mask.extend(&v.w.trees);
        if march::direct_to(v,u,planned,Some(&mask)){return None}
        let occupied=self.held.iter().filter(|&&id|id!=p).filter_map(|id|v.snap.index.get(id).map(|o|(raw(o),0.75))).collect::<Vec<_>>();
        let t=Exposure::new(v,u);
        let stop=(contact::reach(v,u,target,false)+MARGIN).max(1.);
        let path=march::detour(v,u,raw(target),stop,&mask,&occupied,None,12000,f64::INFINITY,
            |a,b|t.segment(a,b)&&t.rad_segment(a,b))?;
        let from=raw(u);
        // A tight bend can start across a cell boundary less than the usual
        // stopping distance away. It requires entry into the next cell.
        let valid=|q|road::cell(q)!=point(u)&&t.point(q)&&t.segment(from,q)&&t.rad_segment(from,q)&&
            march::direct_to(v,u,vector(q),Some(&mask))&&segment(v,u,vector(q))&&
            occupied.iter().all(|&(z,r)|gap(z,q)>=r);
        let mut legs=path.iter().copied().take_while(|&q|gap(from,q)<=LOOK).filter(|&q|valid(q)).collect::<Vec<_>>();
        legs.reverse();
        if legs.is_empty(){
            let here=point(u);let next=road::cell(*path.first()?);
            if next.0!=here.0&&next.1!=here.1{
                for q in [mid((here.0,next.1)),mid((next.0,here.1))]{
                    if valid(q)&&t.segment(q,path[0])&&t.rad_segment(q,path[0]){legs.push(q);}
                }
            }
        }
        Some(legs)
    }
    pub(super) fn confirm(&mut self,p:Ptr,planned:Vector,accepted:Vector){
        for s in self.formations.values_mut(){
            if s.slots.get(&p)==Some(&planned){s.slots.insert(p,accepted);}
            if let Some(g)=s.cohesion.as_mut(){
                if g.slots.get(&p)==Some(&planned){g.slots.insert(p,accepted);}
            }
        }
    }
}

fn layout<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],t:&Object)->Option<Slots>{
    let (from,h)=formation::direction(team,t);
    if d(from,raw(t))<1./256.{return None}
    let n=team.len();let w=formation::width(n);
    let pitch=if team.iter().any(|u|u.object_type==1){1.2}else{0.65};
    let (depth,side)=formation::spans(team,t);
    if depth<=2f64.max((n.div_ceil(w)-1)as f64*pitch+1.)&&side<=2f64.max((w-1)as f64*pitch+1.){return None}
    let proj=|o:&Object|formation::along(raw(o),from,h);
    let mut levels=team.iter().map(|o|proj(o)).collect::<Vec<_>>();
    levels.sort_by(f64::total_cmp);
    let mut lead=levels[n/2];
    let q=(from.0+h.0*(lead+0.75)*256.,from.1+h.1*(lead+0.75)*256.);
    if team.iter().any(|o|!formation::safe(v,ctx,o,q,&v.enemy,&Exposure::new(v,o))){lead-=1.5;}
    let mut points=formation::rows(from,h,n,w,pitch,lead);
    let mut ordered=team.to_vec();ordered.sort_by(|a,b|proj(b).total_cmp(&proj(a)).then(a.pointer_self.cmp(&b.pointer_self)));
    let mut slots=Slots::new();
    for o in ordered{
        let cover=Exposure::new(v,o);
        let idx=points.iter().enumerate().filter(|&(_,&p)|{
            let dist=d(p,raw(o));
            dist<=span(v)&&formation::safe(v,ctx,o,p,&v.enemy,&cover)&&
                march::vector_distance(v,o,p,0.,dist+1.)<=dist+1.&&slots.values().all(|&q|length(p,q)>0.5)
        }).min_by_key(|(_,p)|d(**p,raw(o)).to_bits()).map(|(i,_)|i)?;
        slots.insert(o.pointer_self,points.remove(idx));
    }
    team.iter().any(|o|d(slots[&o.pointer_self],raw(o))>1.4).then_some(slots)
}
fn identity(team:&[&Object])->Vec<Key>{
    let mut keys=team.iter().map(|o|key(o)).collect::<Vec<_>>();keys.sort_unstable();keys
}
fn groups<'a>(v:&View<'a>,ctx:&contact::Awareness,eligible:&[&'a Object],old:&IndexMap<Ptr,Group>)->Vec<(Units<'a>,Option<Group>)>{
    let mut result=vec![];let mut pending=vec![];let mut taken=HashSet::new();let r=span(v);
    for state in old.values(){
        if state.phase==Phase::Return{continue}
        let mut team=eligible.iter().copied().filter(|o|state.identity.contains(&key(o))).collect::<Vec<_>>();
        if !team.is_empty()&&state.phase==Phase::March{
            let core=pressure::core(v,&team);
            team.retain(|o|gap(raw(o),raw(core))<=r);
        }
        if !team.is_empty(){taken.extend(team.iter().map(|u|u.pointer_self));pending.push((team,Some(state.clone())));}
    }
    for natural in escort::cooperating(v,ctx,1){
        let ids=natural.iter().map(|u|u.pointer_self).collect::<HashSet<_>>();
        let part=eligible.iter().copied().filter(|o|ids.contains(&o.pointer_self)&&taken.insert(o.pointer_self)).collect::<Vec<_>>();
        if !part.is_empty(){pending.push((part,None));}
    }
    for &u in eligible{if !taken.contains(&u.pointer_self){pending.push((vec![u],None));}}
    pending.sort_by_key(|(team,_)|(Reverse(team.len()),team.iter().map(|u|u.pointer_self).min()));
    while !pending.is_empty(){
        let (mut team,mut prior)=pending.remove(0);
        let core=pressure::core(v,&team);
        let mut j=0;
        while j<pending.len(){
            let other=&pending[j].0;
            let near=*other.iter().min_by_key(|o|gap(raw(o),raw(core)).to_bits()).unwrap();
            if d(origin(other),raw(core))>r||march::distance(v,near,raw(core),0.5,r)>r||march::distance(v,core,raw(near),0.5,r)>r{
                j+=1;continue
            }
            let (part,former)=pending.remove(j);team.extend(part);
            if prior.is_none(){prior=former;}else if let Some(other)=former{
                let s=prior.as_mut().unwrap();s.until=s.until.min(other.until);
            }
            if let Some(s)=&mut prior{s.reform=s.phase!=Phase::March||s.response.is_some();}
        }
        result.push((team,prior));
    }
    result
}
pub(super) fn danger<'a>(v:&View<'a>,u:&Object)->Vec<(&'a Object,f64)>{
    v.enemy.iter().copied().filter(|t|v.w.name(t)=="DESO").filter_map(|t|{
        let r=(radius(v,t)+number_setting(v,"AvoidMargin",3.)).max(8.);
        (gap(raw(u),raw(t))<=r).then_some((t,r))
    }).collect()
}
impl Director{
    pub(super) fn jj_home<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions){
        let t=Exposure::new(v,u);
        let towers=t.towers.iter().filter(|b|t.covered(b,vector(raw(u)),0.)).map(|b|(b.tower,contact::reach(v,b.tower,u,false))).collect::<Vec<_>>();
        if towers.is_empty(){
            out.insert(u.pointer_self,self.watch.post(v,u,"JJ:return home",true));
        }else{
            self.fallback.individual(v,&[u],&towers,"JJ:return home:escape tower",false,out);
            if let Some(a)=out.get_mut(&u.pointer_self){
                if let Some(goal)=a.goal(){a.limits.pressure=true;a.target=0;a.tower_safe=t.to_point(raw(u),goal);}
            }
        }
    }
    fn send_home<'a>(&mut self,v:&View<'a>,team:&[&'a Object],out:&mut Actions){
        for &u in team{
            self.infantry.returns.insert(u.pointer_self,u.unique_id);self.jj_home(v,u,out);
        }
    }
}

#[cfg(test)]
#[path="infantry_tests.rs"] mod tests;

fn pairing(v:&View,u:&Object,e:&Object)->bool{
    v.w.profile(e).is_some()&&(!contact::arms(v,u,e,true).is_empty()||!contact::arms(v,e,u,true).is_empty())
}
fn both(v:&View,u:&Object,t:&Object)->f64{
    formation::weapon(v,u,t).unwrap_or(0.).max(formation::weapon(v,t,u).unwrap_or(0.))
}
fn wait_range(v:&View,u:&Object,threats:&[&Object])->Action{
    if safe(v,u,vector(raw(u))){return sentry(v,u,"JJ:contact wait")}
    let radii=threats.iter().copied().map(|t|(t,both(v,u,t)+MARGIN+(gap(raw(u),raw(t))-separation(v,vector(raw(u)),t)).max(0.))).collect::<Vec<_>>();
    let Some(&(t,r))=radii.iter().min_by(|(a,x),(b,y)|(gap(raw(u),raw(a))-x).total_cmp(&(gap(raw(u),raw(b))-y)))
        else{return sentry(v,u,"JJ:contact wait route blocked")};
    let desired=escort::toward(vector(raw(t)),vector(raw(u)),(r+0.5).max(gap(raw(u),raw(t))));
    let limit=2.*number_setting(v,"RetreatDistance",8.);
    let goal=withdraw::safe_point(v,u,desired,&radii,0.25,limit);
    if d(goal,raw(u))<0.6{return sentry(v,u,"JJ:contact wait route blocked")}
    let mut a=escort::moving(u,goal,0,"JJ:contact wait outside range");
    if let Step::Move{ref mut max,..}=a.step{*max=limit;}
    a.safety=true;a
}
fn escape(v:&View,u:&Object,reason:&str)->Action{
    let threats=v.enemy.iter().copied().filter(|t|pairing(v,u,t)).collect::<Vec<_>>();
    let mut a=wait_range(v,u,&threats);let moving=a.goal().is_some();
    a.limits.pressure=moving;a.limits.sentry=!moving;a.target=0;a.safety=true;a.reason=reason.into();a
}

fn ready(v:&View,team:&[&Object],t:&Object)->bool{
    if team.len()<2{return true}
    let from=origin(team);
    if d(from,raw(t))<1./256.{return false}
    let n=team.len();let width=formation::width(n);let (depth,lateral)=formation::spans(team,t);
    if depth>2f64.max((n.div_ceil(width)-1)as f64*0.65+1.)+0.5||lateral>2f64.max((width-1)as f64*0.65+1.)+0.5{return false}
    let core=team.iter().min_by_key(|o|d(from,raw(o)).to_bits()).unwrap();
    team.iter().all(|o|march::distance(v,o,raw(core),0.5,span(v))<=span(v))
}
fn recover(v:&View,u:&Object,goal:Vector)->bool{
    if !safe(v,u,goal)||!Exposure::new(v,u).to_point(raw(u),goal){return false}
    let begin=vector(raw(u));
    for &t in &v.enemy{
        let initial=separation(v,begin,t);
        let upper=radius(v,u).max(radius(v,t));
        if upper<=0.||initial>upper+MARGIN+length(begin,goal){continue}
        for at in walk(begin,goal){
            let dist=separation(v,at,t);
            if dist>upper+MARGIN{continue}
            let mut probe=u.clone();probe.coordinates=Some(ground::xy(coordinates(at)));
            let range=contact::reach(v,&probe,t,false).max(contact::reach(v,t,&probe,false));
            if range>0.&&dist<=range+MARGIN&&(initial>range+MARGIN||dist<initial-0.01){return false}
        }
    }
    true
}
fn idle(reason:&str)->Action{
    let mut a=Action::direct(Purpose::Guard,Step::Hold,0,reason);a.limits.sentry=true;a
}
fn protect(v:&View,team:&[&Object],g:&Gather,out:&mut Actions){
    for &u in team{
        let p=u.pointer_self;
        let mut a=if let Some(&goal)=g.slots.get(&p).filter(|&&q|recover(v,u,q)){
            if d(goal,raw(u))>0.7{advance(v,goal,vec![],"JJ:contact formation recover")}else{idle("JJ:contact formation recover")}
        }else if !safe(v,u,vector(raw(u))){escape(v,u,"JJ:contact formation escape")}
        else{idle("JJ:contact formation route wait")};
        a.safety=true;out.insert(p,a);
    }
}
fn approach(v:&View,u:&Object,core:&Object,stop:f64,limit:f64,strict:bool,verify:bool)->Option<Vector>{
    let threats=v.enemy.iter().filter(|t|if strict{pairing(v,u,t)}else{!v.eligible(u,t).is_empty()||!v.eligible(t,u).is_empty()})
        .map(|t|(raw(t),both(v,u,t)+MARGIN)).collect::<Vec<_>>();
    march::detour(v,u,raw(core),stop,&HashSet::new(),&threats,None,12000,f64::INFINITY,|_,_|true)?
        .into_iter().take_while(|&p|gap(raw(u),p)<=limit).map(vector).filter(|&p|!verify||segment(v,u,p)).last()
}
fn collect(v:&View,team:&[&Object],body:&[&Object],core:&Object,out:&mut Actions)->bool{
    if team.len()==body.len(){return false}
    for &u in team{
        let a=if body.iter().any(|t|key(t)==key(u)){sentry(v,u,"JJ:regroup waiting core")}
        else if let Some(q)=approach(v,u,core,2.,2.1,false,true){advance(v,q,vec![],"JJ:regroup straggler")}
        else if march::allowed(v,point(u),march::domain(v,u)){sentry(v,u,"JJ:regroup route wait")}else{continue};
        out.insert(u.pointer_self,a);
    }
    true
}
fn recruits(v:&View,team:&[&Object],body:&[&Object],release:bool,out:&mut Actions)->HashSet<Ptr>{
    let mut handled=HashSet::new();
    let core=pressure::core(v,body);
    for &u in team{
        if body.iter().any(|t|key(t)==key(u)){continue}
        if release&&body.iter().any(|t|gap(raw(u),raw(t))<=2.&&march::distance(v,u,raw(t),0.5,2.)<=2.){continue}
        let p=u.pointer_self;handled.insert(p);
        let a=if !safe(v,u,vector(raw(u))){escape(v,u,"JJ:contact formation recruit escape")}
        else if let Some(q)=approach(v,u,core,1.5,LOOK,true,true){advance(v,q,vec![],"JJ:contact formation recruit")}
        else if march::allowed(v,point(u),march::domain(v,u)){sentry(v,u,"JJ:contact formation recruit wait")}else{continue};
        out.insert(p,a);
    }
    handled
}
fn stalled(v:&View,team:&[&Object],g:&mut Gather)->bool{
    let limit=formation_grace(v);
    let mut stuck=false;let mut arrived=true;let mut last=g.started;
    for &u in team{
        let dist=d(g.slots[&u.pointer_self],raw(u));
        let old=g.progress.entry(key(u)).or_insert((dist,g.started,raw(u)));
        if dist<old.0-0.5&&gap(raw(u),old.2)>=0.5{*old=(dist,v.f,raw(u));}
        arrived&=dist<=0.9;last=last.max(old.1);
        stuck|=dist>0.9&&v.f.saturating_sub(old.1)>=limit;
    }
    v.f>=g.until&&(stuck||arrived&&v.f.saturating_sub(last)>=limit||!g.valid&&v.f.saturating_sub(g.started)>=limit)
}
fn march_as_group(v:&View,ctx:&contact::Awareness,team:&[&Object],slots:&Slots,t:&Object)->Option<Slots>{
    let (from,h)=formation::direction(team,t);
    if d(from,raw(t))<1./256.{return None}
    for n in [4.,2.]{
        let mut goals=Slots::new();
        for &u in team{
            let p=u.pointer_self;let old=slots[&p];
            let q=(old.0+h.0*n*256.,old.1+h.1*n*256.);
            let dist=d(q,raw(u));let cover=Exposure::new(v,u);
            if dist>span(v)+2.||!formation::safe(v,ctx,u,q,&v.enemy,&cover)||!cover.to_point(raw(u),q)||
                march::vector_distance(v,u,q,0.,dist+1.)>dist+1.{break}
            goals.insert(p,q);
        }
        if goals.len()==team.len(){return Some(goals)}
    }
    None
}

fn leader<'a>(team:&[&'a Object])->&'a Object{
    let at=origin(team);
    *team.iter().min_by_key(|o|(d(at,raw(o)).to_bits(),o.pointer_self)).unwrap()
}
impl Director{
    fn cohere<'a>(&mut self,v:&View<'a>,team:&[&'a Object],s:&mut Group,t:&Object,fight:bool,out:&mut Actions)->bool{
        s.followers.clear();
        if team.len()<2{return false}
        let core=leader(team);
        if let Some(g)=&mut s.cohesion{g.identity.retain(|k|g.slots.contains_key(&k.0));}
        let body=team.iter().copied().filter(|o|s.cohesion.as_ref().is_some_and(|g|g.identity.contains(&key(o)))).collect::<Vec<_>>();
        let existing=!body.is_empty();
        let local=if existing{body}else{
            team.iter().copied().filter(|o|gap(raw(o),raw(core))<=span(v)&&march::allowed(v,point(o),march::domain(v,o))).collect()
        };
        if local.len()<2{
            if existing&&fight{s.followers=recruits(v,team,&local,true,out);}
            return false
        }
        if !existing{
            let slots=layout(v,&self.awareness,&local,t);
            let compact=ready(v,&local,t);
            if slots.is_none()&&!fight&&compact{
                s.cohesion=None;s.reform=false;
                return collect(v,team,&local,core,out)
            }
            let until=s.cohesion.as_ref().map_or(assemble_until(v),|g|g.until);
            s.cohesion=Some(Gather{identity:identity(&local),ready:compact,valid:slots.is_some()||compact,
                slots:slots.unwrap_or_else(||here(&local)),until,started:v.f,..Default::default()});
        }
        let g=s.cohesion.as_mut().unwrap();
        let mut complete=local.iter().all(|o|d(g.slots[&o.pointer_self],raw(o))<=0.9);
        if !g.ready&&ready(v,&local,t){g.ready=true;g.slots=here(&local);g.identity=identity(&local);complete=true;}
        if !g.ready&&stalled(v,&local,g){
            s.cohesion=None;s.reform=false;self.send_home(v,team,out);return true
        }
        if local.iter().any(|o|!safe(v,o,vector(raw(o)))){
            if g.ready&&fight{s.followers=recruits(v,team,&local,true,out);return false}
            protect(v,&local,g,out);recruits(v,team,&local,false,out);return true
        }
        if g.ready{
            if !fight{
                s.cohesion=None;s.reform=false;s.slots=here(team);
                return collect(v,team,&local,core,out)
            }
            let passed=local.iter().any(|o|{
                let a=vector(raw(o));let b=g.slots[&o.pointer_self];let q=vector(raw(t));
                (b.0-a.0)*(q.0-a.0)+(b.1-a.1)*(q.1-a.1)<0.
            });
            if passed{g.slots=here(&local);g.identity=identity(&local);}
            if complete||passed||local.iter().any(|o|d(g.slots[&o.pointer_self],raw(o))<=0.9){
                let Some(slots)=march_as_group(v,&self.awareness,&local,&g.slots,t)else{
                    s.followers=recruits(v,team,&local,true,out);return false
                };
                g.slots=slots;g.identity=identity(&local);
            }
        }
        if local.iter().any(|o|!segment(v,o,g.slots[&o.pointer_self])){
            if g.ready{s.followers=recruits(v,team,&local,true,out);return false}
            protect(v,&local,g,out);recruits(v,team,&local,false,out);return true
        }
        let reason=format!("JJ:{} formation {}",if fight{"contact"}else{"regroup"},if g.ready{"march"}else{"assemble"});
        for &u in team{
            let p=u.pointer_self;
            let Some(q)=g.slots.get(&p).copied().or_else(||approach(v,u,core,1.5,LOOK,false,false))else{
                if march::allowed(v,point(u),march::domain(v,u)){out.insert(p,sentry(v,u,"JJ:regroup route wait"));}
                continue
            };
            out.insert(p,if d(q,raw(u))<=0.7{sentry(v,u,&reason)}else{advance(v,q,vec![],&reason)});
        }
        true
    }
    fn jj_local<'a>(&self,v:&View<'a>,team:&[&'a Object],foes:&[&'a Object],target:Ptr,out:&Actions)->[Units<'a>;2]{
        let ctx=&self.awareness;
        let reserve=contact::Reserve::new(v);
        let empty=HashSet::new();
        let enemies=reserve.army(v,foes,team,target,&[],&empty);
        let positions=contact::positions(v,team,&enemies,&ctx.owners,false,false,None);
        let [_,theirs]=contact::nearby(v,&reserve,ctx,team,&enemies,f64::INFINITY,&positions,target,&empty,&empty);
        let mut candidates=vec![];let mut towers=vec![];
        let withdrawing=self.roster.squads.iter().filter(|s|s.retreat).flat_map(|s|s.members.iter().copied()).collect::<HashSet<_>>();
        for u in &v.snap.s.objects{
            let p=u.pointer_self;
            if !live(u)||!ctx.owners.contains(&u.pointer_house)||ctx.excluded.contains(&p){continue}
            if u.object_type==6{towers.push(u);continue}
            if !v.snap.participant(u)||withdrawing.contains(&p){continue}
            let task=self.escorts.task(v,u);
            if task=="NONE"&&!matches!(v.w.name(u),"HARV"|"HORV"|"SMIN"|"YAREFN"){continue}
            if !theirs.iter().any(|t|!v.eligible(u,t).is_empty()){continue}
            let a=out.get(&p);
            if task=="JJ"{
                if !self.infantry.members.contains(&p)||self.infantry.prediction_returns.contains(&p)||!danger(v,u).is_empty()||
                    !team.iter().any(|o|gap(raw(o),raw(u))<=span(v))||
                    !enemies.iter().any(|t|timing::firing(v,u,t,&ctx.owners).is_some()){continue}
            }else if a.is_some_and(|a|a.safety)||!(enemies.iter().any(|t|v.in_range(u,t))||
                a.is_some_and(|a|a.reason.contains(":defend"))&&enemies.iter().any(|t|timing::firing(v,u,t,&ctx.owners).is_some_and(|f|f.cost<=3.))){continue}
            candidates.push(u);
        }
        let mut guards=[towers,theirs.clone()];
        contact::batteries(v,&mut guards,&Default::default());candidates.append(&mut guards[0]);
        let mut sides=[reserve.army(v,&candidates,&theirs,0,team,&empty),theirs];
        contact::participants(v,&mut sides,ctx);sides
    }
    fn jj_support<'a>(&mut self,v:&View<'a>,team:&[&'a Object],s:&mut Group,out:&mut Actions)->Result<()>{
        let events=self.push.attacks(v,&self.awareness.owners).to_vec();
        s.support.clear();
        for &u in team{
            let p=u.pointer_self;
            if self.infantry.returns.contains_key(&p)||self.awareness.excluded.contains(&p)||!danger(v,u).is_empty(){continue}
            let mut seen=HashSet::new();let mut enemies=vec![];
            for &(enemy,victim)in &events{
                if victim==p||gap(raw(u),raw(v.snap.index[&victim]))>5.{continue}
                let t=v.snap.index[&enemy];
                if !v.eligible(u,t).is_empty()&&seen.insert(enemy){enemies.push(t);}
            }
            let Some(target)=contact::best(v,u,&enemies,"",f64::INFINITY,false,false,None)else{continue};
            if timing::firing(v,u,target,&self.awareness.owners).is_none(){continue}
            let attackers=enemies.iter().map(|t|key(t)).collect::<HashSet<_>>();
            let old=self.infantry.support.get(&key(u)).filter(|z|v.f>z.when&&v.f-z.when<=30&&!z.attackers.is_disjoint(&attackers));
            let entered=contact::fighting(v,&[u],&enemies);
            let engaged=entered||old.is_some_and(|z|z.engaged||u.health<z.hp);
            let assess=old.is_some()&&engaged||s.engaged&&entered&&!attackers.is_disjoint(&s.contact);
            let sides=self.jj_local(v,&[u],&enemies,target.pointer_self,out);
            let plan=contact::positions(v,&sides[0],&sides[1],&self.awareness.owners,false,false,None);
            let grade=if sides.iter().any(|a|a.is_empty()){None}else{contact::predict(v,&self.awareness,&sides,true,None,&plan)?.and_then(|r|r.grade)};
            self.infantry.support.insert(key(u),Support{hp:u.health,when:v.f,engaged,attackers});
            if assess&&!grade.is_some_and(|g|g>=1){self.send_home(v,&[u],out);}
            else{out.insert(p,clash::engage(v,u,target,&self.awareness.owners,"JJ:support nearby ally under attack"));}
            s.support.insert(p);
        }
        Ok(())
    }
}

impl Director{
    fn jj_response<'a>(&mut self,v:&View<'a>,team:&[&'a Object],s:&mut Group,out:&mut Actions)->Result<bool>{
        let mut threats=vec![];
        let extra=number_setting(v,"FormationTriggerMargin",6.);
        let warn=number_setting(v,"EncounterRadius",12.);
        for &t in &v.enemy{
            if team.iter().any(|o|{
                let dist=separation(v,vector(raw(o)),t);
                dist<=warn.max(radius(v,o).max(radius(v,t))+extra)+6.&&
                    dist<=guard::warning(v,&self.awareness,o,t)&&pairing(v,o,t)
            }){threats.push(t);}
        }
        #[cfg(test)]
        { self.infantry.observed_threats=threats.iter().map(|t|t.pointer_self).collect(); }
        if matches!(s.response,Some(Phase::Fight|Phase::Wait)){
            for &t in &v.enemy{
                if !s.contact.contains(&key(t))||threats.iter().any(|o|key(o)==key(t)){continue}
                if team.iter().any(|u|gap(raw(u),raw(t))<=guard::warning(v,&self.awareness,u,t)+span(v)&&pairing(v,u,t)){threats.push(t);}
            }
        }
        if threats.is_empty(){
            s.engaged=false;s.contact.clear();s.combat_hp.clear();
            if s.response.take().is_some(){s.line.clear();s.cohesion=None;s.phase=Phase::March;s.slots=here(team);s.reform=true;}
            return Ok(false)
        }
        let target=contact::best(v,leader(team),&threats,"",f64::INFINITY,false,false,None).map_or(0,|o|o.pointer_self);
        let foes=contact::Reserve::new(v).army(v,&threats,team,target,&[],&HashSet::new());
        let ids=foes.iter().map(|t|key(t)).collect::<HashSet<_>>();
        let continuing=!s.contact.is_disjoint(&ids);
        if !s.contact.is_empty()&&!continuing{s.cohesion=None;s.followers.clear();}
        let damaged=team.iter().any(|o|s.combat_hp.get(&key(o)).is_some_and(|&old|o.health<old));
        s.engaged=contact::fighting(v,team,&foes)||damaged||continuing&&s.engaged;
        s.contact=ids;s.combat_hp=team.iter().map(|o|(key(o),o.health)).collect();
        let sides=self.jj_local(v,team,&foes,target,out);
        let planned=contact::positions(v,team,&foes,&self.awareness.owners,false,false,None);
        let grade=if sides.iter().any(|a|a.is_empty()){None}else{contact::predict(v,&self.awareness,&sides,true,None,&planned)?.and_then(|r|r.grade)};
        let fight=grade.is_some_and(|g|g>=1);
        s.phase=if fight{Phase::Fight}else if s.engaged||grade.is_some_and(|n|n<=-2){Phase::Return}else{Phase::Wait};
        s.response=Some(s.phase);
        if s.phase==Phase::Return{s.cohesion=None;s.reform=false;self.send_home(v,team,out);return Ok(true)}
        let at=origin(team);let closest=*foes.iter().min_by_key(|e|d(at,raw(e)).to_bits()).unwrap();
        if fight&&clash::press(v,team,&foes,grade){
            s.cohesion=None;s.followers.clear();s.reform=false;
        }else if self.cohere(v,team,s,closest,fight,out){return Ok(true)}
        for &u in team{
            if s.followers.contains(&u.pointer_self){continue}
            let chosen=if fight{clash::immediate(v,u,&foes,None)
                .or_else(||contact::best(v,u,&foes,"",f64::INFINITY,false,false,None))}else{None};
            let a=chosen.map(|t|clash::engage(v,u,t,&self.awareness.owners,if grade==Some(2){"JJ:contact 明显优势"}else{"JJ:contact 小优"}))
                .filter(|a|!a.reason.ends_with(":no firing position")).unwrap_or_else(||wait_range(v,u,&foes));
            out.insert(u.pointer_self,a);
        }
        Ok(true)
    }
    pub(super) fn plan_infantry<'a>(&mut self,v:&View<'a>,units:&[&'a Object],out:&mut Actions)->Result<()>{
        self.infantry.prediction_returns=self.infantry.returns.keys().copied().collect();
        let mut eligible=IndexMap::<Ptr,Units>::new();
        for &u in units{
            let p=u.pointer_self;
            let threats=danger(v,u);
            if !threats.is_empty(){self.fallback.individual(v,&[u],&threats,"JJ:avoid DESO",false,out);continue}
            if self.infantry.returns.contains_key(&p){self.jj_home(v,u,out);continue}
            let home=contact::home(v,v.h.self_,raw(u));
            let invasion=home&&v.enemy.iter().any(|t|contact::home(v,v.h.self_,raw(t))&&!v.eligible(u,t).is_empty());
            let goal=*self.infantry.gi.get(&p).unwrap_or(&self.infantry.target);
            let member=self.infantry.members.contains(&p);
            if member&&!invasion&&v.snap.index.contains_key(&goal){eligible.entry(goal).or_default().push(u);}
            else if member&&!home{self.send_home(v,&[u],out);}
            else{
                let mut a=self.watch.guard(v,&self.awareness,u,"JJ",false,true);
                if matches!(a.step,Step::Hold|Step::Attack)&&!matches!(a.purpose,Purpose::Tree){a=sentry(v,u,&a.reason);}
                out.insert(p,a);
            }
        }
        let mut states=IndexMap::new();
        self.infantry.held.clear();
        if !eligible.is_empty(){self.infantry.start_support_round(v.f);}
        for (goal,units)in eligible{
            let t=v.snap.index[&goal];
            for (team,old)in groups(v,&self.awareness,&units,&self.infantry.formations){
                let mut s=old.filter(|s|s.target==key(t)).unwrap_or_else(||Group{target:key(t),
                    slots:layout(v,&self.awareness,&team,t).unwrap_or_else(||here(&team)),until:assemble_until(v),..Default::default()});
                s.identity=identity(&team);
                s.slots=team.iter().map(|o|(o.pointer_self,s.slots.get(&o.pointer_self).copied().unwrap_or_else(||vector(raw(o))))).collect();
                let id=s.identity[0].0;
                let old_support=std::mem::take(&mut s.support);
                self.jj_support(v,&team,&mut s,out)?;
                let active=team.into_iter().filter(|u|!s.support.contains(&u.pointer_self)).collect::<Vec<_>>();
                if !active.is_empty()&&!self.jj_response(v,&active,&mut s,out)?{
                    for &u in &active{if old_support.contains(&u.pointer_self){s.slots.insert(u.pointer_self,vector(raw(u)));}}
                    if !s.reform||!self.cohere(v,&active,&mut s,t,false,out){roll(v,&active,&mut s,t,&self.infantry.held,out);}
                }
                states.insert(id,s);
            }
        }
        self.infantry.formations=states;
        self.publish_infantry(v,units,out,false);
        Ok(())
    }
}

impl Infantry{
    pub(super) fn column<'a>(&self,v:&View<'a>,excluded:&HashSet<Ptr>)->Vec<&'a Object>{
        self.formations.values().filter(|g|matches!(g.phase,Phase::March|Phase::Fight))
            .flat_map(|g|g.identity.iter()).filter_map(|&(p,n)|{
                let u=*v.snap.index.get(&p)?;
                (u.object_type==15&&u.unique_id==n&&live(u)&&!u.airborne&&u.transporter==0&&
                    !self.returns.contains_key(&p)&&!excluded.contains(&p)&&
                    !contact::home(v,u.pointer_house,raw(u))).then_some(u)
            }).collect()
    }
    pub(super) fn near_bases(&mut self,v:&View,units:&[&Object]){
        self.gi.clear();
        for &u in units{
            if innate(v,u)!="GI"{continue}
            self.members.remove(&u.pointer_self);
            let sites=v.enemy.iter().copied().filter(|t|t.object_type==6).map(|t|(t.pointer_self,raw(t)));
            if let Some(id)=closest_base(raw(u),sites,|q,limit|march::distance(v,u,q,2.,limit)){
                self.members.insert(u.pointer_self);
                self.gi.insert(u.pointer_self,id);
            }
        }
    }
}

// Expand the shared field only as far as the best route so far. Straight-line
// distance orders the probes. Route cost and ID alone choose the destination.
fn closest_base(at:Pos,sites:impl Iterator<Item=(Ptr,Pos)>,mut route:impl FnMut(Pos,f64)->f64)->Option<Ptr>{
    let mut options=sites.map(|(id,q)|(gap(q,at),id,q)).filter(|&(r,_,_)|r<=74.).collect::<Vec<_>>();
    options.sort_unstable_by_key(|&(r,id,_)|(r.to_bits(),id));
    let mut chosen=None;
    let mut limit=68.;
    for (_,id,q) in options{
        let cost=route(q,limit);
        if cost<=limit&&chosen.is_none_or(|best|(cost,id)<best){
            chosen=Some((cost,id));limit=cost;
        }
    }
    chosen.map(|(_,id)|id)
}

#[cfg(test)]
#[test]
fn closest_base_keeps_ties_detours_and_the_distance_limit(){
    let sites=[(8,(5*256,0)),(6,(3*256,0)),(4,(9*256,0)),(1,(75*256,0))];
    for c in [4.,6.,68.,68.01,f64::INFINITY]{
        for a in [6.,15.,68.,f64::INFINITY]{
            let cost=|q:Pos|match q.0/256{3=>a,5|9=>c,_=>0.};
            let expected=sites.iter().filter(|&&(_,q)|gap(q,(0,0))<=74.&&cost(q)<=68.)
                .min_by_key(|&&(id,q)|(cost(q).to_bits(),id)).map(|&(id,_)|id);
            let mut probes=vec![];
            let got=closest_base((0,0),sites.into_iter(),|q,max|{
                probes.push((q.0/256,max));
                if cost(q)<=max{cost(q)}else{f64::INFINITY}
            });
            assert_eq!(got,expected);
            assert_eq!(probes,[(3,68.),(5,a.min(68.)),(9,a.min(c).min(68.))]);
        }
    }
}

impl Infantry{
    pub(super) fn forecast_returns(&self,v:&View,out:&mut HashSet<Ptr>){
        out.clear();
        out.extend(self.returns.iter().filter_map(|(&p,&uid)|{
            v.snap.index.get(&p).is_some_and(|u|u.unique_id==uid).then_some(p)
        }));
    }
}
