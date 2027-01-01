use super::*;
use crate::brain::fire::nearest;
use withdraw::{vector,length};
use super::super::timing;

type Zone=(Vector,f64);
#[derive(Default)]
pub(super) struct Flank{
    key:Option<(u64,Vec<Pos>,String)>,epoch:u32,option:Option<(Front,Objective)>,
    pub added:Option<Front>,pub escapes:HashMap<Ptr,Pos>,
}
fn guards(v:&View)->Vec<(Vector,f64)>{
    v.enemy.iter().filter(|o|v.w.name(o)!="DESO"&&!o.is_harvester&&(o.object_type==6||o.movement_domain==1))
        .filter_map(|o|{let r=radius(v,o);(r>0.).then(||(vector(raw(o)),r+1.5))}).collect()
}
fn cost(v:&View,t:&Object)->i64{
    let n=v.w.name(t);
    if v.w.refn(n){1500}else if v.w.war(n){1300}else if v.w.yard(n){1100}else{400}
}
fn clear(v:&View,u:&Object)->bool{
    Exposure::new(v,u).radiation.iter().all(|&(p,r)|d(p,raw(u))>=r)
}
fn covered(gate:Pos,sites:&[Zone])->bool{sites.iter().any(|&(p,r)|d(p,mid(gate))<r+0.5)}
impl Flank{
    pub(super) fn filter(&mut self,v:&View,tanks:&[&Object],env:&Theater,opts:&mut Vec<Objective>,closed:&mut BTreeSet<Pos>){
        self.added=None;let sites=zones(v,tanks);
        if sites.is_empty(){return}
        let blocked:Vec<_>=opts.iter().filter(|o|covered(o.gate,&sites)).map(|o|o.gate).collect();
        if blocked.is_empty(){return}
        closed.extend(&blocked);opts.retain(|o|!closed.contains(&o.gate));
        if tanks.len()<6&&opts.iter().any(|o|o.defense<strength(v,tanks)){return}
        let sources:Vec<_>=tanks.iter().copied().filter(|&u|{
            let m=Exposure::new(v,u);!m.radiation.is_empty()&&m.radiation.iter().all(|&(p,r)|d(p,raw(u))>=r)&&march::start(v,u)
        }).collect();
        if sources.is_empty(){return}
        let from=origin(&sources);
        let lead=*sources.iter().min_by_key(|o|d(from,raw(o)).to_bits()).unwrap();
        let key=(env.revision,blocked,v.w.name(lead).to_string());
        let guns=guards(v);
        if self.key.as_ref()==Some(&key)&&v.f.saturating_sub(self.epoch)<75{
            let Some((front,prior))=&self.option else{return};
            if enemy(v,prior.target).is_some()&&!covered(front.gate,&sites)&&guns.iter().all(|&(p,r)|d(p,mid(front.gate))>r){
                self.added=Some(front.clone());opts.push(prior.clone());return
            }
        }
        self.key=Some(key);self.epoch=v.f;self.option=None;
        let mut targets:Vec<_>=v.enemy.iter().copied().filter(|o|o.object_type==6&&!ignored(v.w.name(o))&&
            !opts.iter().any(|s|s.target==o.pointer_self)&&closed.iter().any(|&gate|gap(raw(o),mid(gate))<=22.)).collect();
        targets.sort_by_key(|o|(Reverse(cost(v,o)),gap(raw(lead),raw(o)).to_bits(),o.pointer_self));
        let mut mask=v.w.trees.clone();march::exclusion(v,&sites,1,&mut mask);
        for (p,r) in guns{
            if targets.iter().any(|o|d(p,raw(o))<r+18.){march::exclusion(v,&[(p,r)],0,&mut mask);}
        }
        mask.remove(&point(lead));
        for t in targets.into_iter().take(5){
            let arms=v.eligible(lead,t);
            let reach=arms.iter().map(|a|a.range).fold(0.,f64::max);
            if reach<=1.||reach>=16.||sites.iter().any(|&(p,r)|d(p,raw(t))+reach<=r+1.){continue}
            let (x,y)=point(t);let n=reach.ceil()as i32;
            let mut goals=HashSet::new();
            for i in x-n..=x+n{for j in y-n..=y+n{
                let k=(i,j);let q=mid(k);
                if !mask.contains(&k)&&march::allowed(v,k,march::domain(v,lead))&&gap(q,raw(t))<=reach&&timing::permits(v.w,lead,t,&arms,q){goals.insert(k);}
            }}
            if goals.is_empty(){continue}
            let max=gap(raw(lead),raw(t))+number_setting(v,"DetourExtra",40.);
            let Some(path)=march::detour(v,lead,raw(t),reach,&mask,&[],Some(&goals),4500,max,|_,_|true)else{continue};
            let rim:Vec<_>=path.iter().copied().map(road::cell).take_while(|p|!env.land.inner.contains(p)).collect();
            let Some(&gate)=rim.last()else{continue};
            if gap(mid(gate),raw(t))>reach+6.||opts.iter().any(|o|gap(mid(o.gate),mid(gate))<7.){continue}
            let front=Front{gate,primary:t.pointer_self,sites:vec![t.pointer_self],samples:vec![gate],
                line:rim.into_iter().rev().take(10).collect(),arrival:path.len()as f64};
            let o=Objective{gate,target:t.pointer_self,value:cost(v,t),defense:0,guards:None,hover:false};
            self.option=Some((front.clone(),o.clone()));self.added=Some(front);opts.push(o);return
        }
    }
}
fn segment_safe(u:&Object,sites:&[Zone],q:Vector)->bool{
    let at=vector(raw(u));
    sites.iter().all(|&(p,r)|{
        let a=length(at,p);let b=nearest(at,q,p);
        length(p,q)>=r&&if a>=r{b>=r-0.001}else{b>=a-0.01}
    })
}
pub(super) fn stage(v:&View,team:&[&Object],front:&Front,out:&mut Actions)->bool{
    let sites=zones(v,team);if sites.is_empty(){return false}
    let from=origin(team);let end=vector(mid(front.gate));let guns=guards(v);
    let near:Vec<_>=sites.into_iter().filter(|&(p,r)|nearest(from,end,p)<r+3.).collect();
    let Some(&(cloud,r))=near.iter().min_by(|a,b|(length(a.0,from)-a.1).total_cmp(&(length(b.0,from)-b.1)))else{return false};
    let mut anchor=escort::toward(cloud,from,r+5.);
    let line:Vec<_>=front.line.iter().take(32).map(|&q|vector(mid(q))).filter(|&q|
        near.iter().all(|&(p,r)|length(q,p)>=r+4.)&&guns.iter().all(|&(p,r)|length(q,p)>r+2.)).collect();
    if let Some(&q)=line.first().filter(|&&q|length(q,anchor)<10.){anchor=q}
    for &u in team{
        let id=u.pointer_self;if out.contains_key(&id){continue}
        let targets:Vec<_>=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
        if let Some(t)=contact::best(v,u,&targets,"",f64::INFINITY,true,true,None){
            let mut a=Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"T1TANK:DESO screen fire");
            a.stationary=true;out.insert(id,a);continue
        }
        let distance=d(anchor,raw(u));
        if distance>4.{
            let a=vector(raw(u));let exposure=Exposure::new(v,u);
            let first=escort::toward(a,anchor,9f64.min(distance-2.));
            let steps=line.iter().step_by(3).copied().filter(|&q|length(a,q)>2.&&length(a,q)<11.&&length(q,anchor)<distance-1.);
            if let Some(q)=std::iter::once(first).chain(steps).find(|&q|segment_safe(u,&exposure.radiation,q)&&
                exposure.to_point(raw(u),q)&&guns.iter().all(|&(p,r)|nearest(a,q,p)>r)&&march::direct_to(v,u,q,Some(&v.w.trees))){
                out.insert(id,escort::moving(u,q,0,"T1TANK:DESO safe flank"));continue
            }
        }
        out.insert(id,Action::direct(Purpose::Guard,Step::Hold,0,"T1TANK:DESO regroup"));
    }
    true
}
impl Director{
    pub(super) fn urgent<'a>(&mut self,v:&View<'a>,available:&[&'a Object])->Result<()>{
        self.flank.escapes.clear();
        if !yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections"))||self.env.land.fronts.len()<2{return Ok(())}
        let ids:HashSet<_>=available.iter().map(|o|o.pointer_self).collect();
        for i in 0..self.roster.squads.len(){
            let s=&self.roster.squads[i];if !active(s)||s.home||s.state.french{continue}
            let core:Vec<_>=s.members.difference(&s.rear).filter(|p|ids.contains(p)).map(|p|v.snap.index[p]).collect();
            let inside:Vec<_>=core.iter().filter(|o|!clear(v,o)).map(|o|o.pointer_self).collect();
            if inside.is_empty(){self.roster.squads[i].state.radiation=false;continue}
            if !s.state.radiation{
                let ok=self.turn(v,i,&core,"inside DESO",&[],true)?;
                self.roster.squads[i].state.radiation=ok;
            }
            let s=&self.roster.squads[i];
            if s.state.radiation{self.flank.escapes.extend(inside.iter().map(|&p|(p,mid(s.gate))))}
        }
        Ok(())
    }
    pub(super) fn stage(&mut self,v:&View,i:usize,units:&[&Object],out:&mut Actions)->bool{
        if zones(v,units).is_empty(){return false}
        let s=&mut self.roster.squads[i];s.state.battle=None;s.state.encounter=false;s.state.engaged=false;
        s.state.front.as_ref().is_some_and(|front|stage(v,units,front,out))
    }
    pub(super) fn reserve(&self,v:&View,tanks:&[&Object],all:&Members,out:&mut Actions){
        if self.closed.is_empty(){return}
        let team:Vec<_>=tanks.iter().copied().filter(|u|!out.contains_key(&u.pointer_self)&&
            !self.roster.squads.iter().any(|s|s.members.contains(&u.pointer_self))).collect();
        if !ready(team.iter().filter_map(|u|all.get(&u.pointer_self))){return}
        let from=origin(&team);
        if let Some(gate)=self.env.land.fronts.iter().filter(|f|self.closed.contains(&f.gate)).min_by_key(|f|d(from,mid(f.gate)).to_bits()){
            stage(v,&team,gate,out);
        }
    }
}

pub(super) fn flank_fire<'a>(v:&View<'a>,s:&mut Squad,u:&'a Object,units:&[&Object],target:&Object,owners:&[Ptr])->Option<Action>{
    let a=&mut s.state;
    if !a.bypass||!units.iter().any(|o|o.pointer_self!=u.pointer_self&&a.route.done.contains(&o.pointer_self)&&v.in_range(o,target)){return None}
    if v.in_range(u,target){
        a.route.done.insert(u.pointer_self);
        return Some(Action::direct(Purpose::Fire,Step::Attack,target.pointer_self,"T1TANK:direction objective"))
    }
    let end=*a.route.path.as_ref()?.last()?;let at=raw(u);
    if gap(at,end)>6.{return None}
    let choice=timing::firing(v,u,target,owners)?;
    if choice.cost>3.5{return None}
    let aim=if choice.stop==0.{vector(choice.goal)}else{escort::toward(vector(choice.goal),vector(at),choice.stop)};
    let goal=mid(road::cell(withdraw::coordinates(aim)));let leg=gap(at,goal);
    if leg<=0.6||leg>3.5||!march::direct(v,u,goal,&v.w.trees){return None}
    let t=Exposure::new(v,u);
    if !t.segment(at,goal)||!t.rad_segment(at,goal)||a.avoid.iter().any(|&(_,_,p,r,_)|road::nearest(at,goal,p)<r){return None}
    let step=Step::toward(u,goal,0.,true,leg+1.);
    Some(Action::direct(Purpose::Advance,step,target.pointer_self,"T1TANK:join flank fire"))
}
pub(super) fn follow<'a>(v:&View<'a>,s:&mut Squad,units:&[&'a Object],target:&'a Object,owners:&[Ptr],out:&mut Actions)->bool{
    let direction=s.state.task==Assignment::Direction;
    let mut stalled=true;
    for &u in units{
        let t=Exposure::new(v,u);
        let step=s.state.route.follow(v,u,&t,direction);
        let mut a=match step{
            Step::Attack=>clash::engage(v,u,target,owners,if direction{"T1TANK:direction objective"}else{"T1TANK:far objective"}),
            Step::Unreachable=>{
                let joined=if direction{flank_fire(v,s,u,units,target,owners)}else{None};
                joined.unwrap_or_else(||Action::direct(Purpose::Advance,Step::Hold,0,if direction{"T1TANK:direction route changed"}else{"T1TANK:far route changed"}))
            }
            _=>{
                let mut order=Action::new(s,Purpose::Advance,step);
                if !direction{order.reason="T1TANK:advance far side".into();}
                order
            }
        };
        a.squad=s.id;stalled&=matches!(a.step,Step::Hold);
        out.insert(u.pointer_self,a);
    }
    stalled
}
