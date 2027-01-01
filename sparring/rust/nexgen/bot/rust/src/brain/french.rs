use super::*;
use withdraw::{coordinates,vector,length};
use crate::brain::expansion::EscortObjective;
use std::f64::consts::PI;

type Units<'a>=Vec<&'a Object>;
type Key=(Ptr,u32);
type Slots=HashMap<Ptr,(Pos,Pos)>;
fn id(u:&Object)->Key{(u.pointer_self,u.unique_id)}
fn cell(p:Vector)->Pos{((p.0/256.).floor()as i32,(p.1/256.).floor()as i32)}
fn dist(a:Pos,b:Pos)->f64{((a.0-b.0)as f64).hypot((a.1-b.1)as f64)}
#[derive(Default)]
pub(super) struct Armor{
    pub(super) openings:Openings,
    posts:HashMap<Ptr,(u64,i32,Pos)>,escort:Slots,lanes:HashSet<Pos>,
    failed:HashMap<Key,(u32,Pos)>,tracks:HashMap<Key,Track>,
}
#[derive(Default)]
struct Track{
    pos:Pos,since:u32,seen:u32,goal:Option<Vector>,bad:HashMap<Pos,u32>,recover:Option<u32>,
}
impl Armor{
    pub(super) fn reject(&mut self,f:u32,u:&Object,q:Pos){self.failed.insert(id(u),(f,road::cell(q)));}
    fn progress(&mut self,v:&View,u:&Object){
        let pos=raw(u);let f=v.f;let k=id(u);
        let current=||Track{pos,since:f,..Default::default()};
        let t=self.tracks.entry(k).or_insert_with(current);
        if f.saturating_sub(t.seen)>120{*t=current()}
        t.seen=f;
        t.bad.retain(|_,n|*n>f);
        if gap(t.pos,pos)>=0.5{t.pos=pos;t.since=f}
        if let Some((_,q))=self.failed.remove(&k).filter(|(n,_)|f.saturating_sub(*n)<90){
            t.bad.insert(q,f+150);t.recover=Some(f+45);
        }
        if let Some(q)=t.goal.filter(|&p|f.saturating_sub(t.since)>=45&&d(p,pos)>0.85){
            t.bad.insert(cell(q),f+150);t.recover=Some(f+45);
            t.since=f;t.pos=pos;
        }
    }
    fn recovering(&self,v:&View,u:&Object)->bool{self.tracks[&id(u)].recover.is_some_and(|n|n>=v.f)}
    fn drive(&mut self,u:&Object,q:Vector,why:&str,out:&mut Actions){
        self.tracks.get_mut(&id(u)).unwrap().goal=Some(q);
        self.lanes.insert(coordinates(q));
        out.insert(u.pointer_self,allied::march_to(u,q,0.,true,why));
    }
}
fn guns<'a>(v:&View<'a>,owner:Ptr)->Vec<(&'a Object,f64)>{
    if v.snap.s.houses.iter().any(|h|h.self_==owner&&h.power_drain>h.power_output){return vec![]}
    v.snap.s.objects.iter().filter(|o|o.pointer_house==owner&&live(o)&&v.w.name(o)=="GTGCAN"&&!matches!(o.current_mission,18|19))
        .filter_map(|b|{let r=radius(v,b);(r>0.).then_some((b,r))}).collect()
}
fn spot(t:&Exposure,q:Vector)->bool{t.clear(q)&&t.radiation.iter().all(|&(p,r)|length(p,q)>=r)}
fn unoccupied(v:&View,ctx:&contact::Awareness,u:&Object)->HashSet<Pos>{
    v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type!=6&&o.pointer_self!=u.pointer_self&&ctx.owners.contains(&o.pointer_house)).map(point).collect()
}
impl Director{
    fn short_leg<'a>(&self,v:&View<'a>,u:&'a Object,heading:Vector,taken:&HashSet<Pos>,job:Option<(&Object,&HashSet<Pos>)>,home:bool)->Option<Vector>{
        let at=raw(u);let front=(heading.1-at.1 as f64).atan2(heading.0-at.0 as f64);
        let mut blocked=unoccupied(v,&self.awareness,u);
        blocked.extend(taken.iter().copied().map(road::cell));
        blocked.extend(self.french.tracks[&id(u)].bad.keys());
        let mut forbidden=v.w.trees.clone();
        if let Some((_,clear))=job{
            blocked.extend(clear);
            if !clear.contains(&point(u)){forbidden.extend(clear);}
        }
        blocked.insert(point(u));
        let t=Exposure::new(v,u);let cost=circles::Cost::new(v,u,&[],&self.protection);
        for r in [4.,3.,2.,1.4]{
            for k in [0.,0.45,-0.45,0.9,-0.9,1.4,-1.4,1.9,-1.9,2.5,-2.5,PI]{
                let a=front+if u.pointer_self%2==1{-k}else{k};
                let q=cell((at.0 as f64+256.*r*a.cos(),at.1 as f64+256.*r*a.sin()));
                if !blocked.insert(q){continue}
                let b=mid(q);let end=vector(b);
                if home&&!contact::home(v,v.h.self_,b)||job.is_some_and(|(m,_)|gap(b,raw(m))<3.){continue}
                if t.segment(at,b)&&cost.rad_safe(vector(at),end,false)&&march::direct_to(v,u,end,Some(&forbidden)){return Some(end)}
            }
        }
        None
    }
    fn leave_bank<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions)->bool{
        self.shore_exit(v,u,out,false)
    }
    // An unmarked shore has no distance to the rendezvous, so a recruit
    // may have no primary intent at all. Only consider the final batch and
    // retain both task reservations and safety orders sent on earlier yields.
    pub(in crate::brain) fn stranded_recruits(&mut self,v:&View,cmd:&mut Commands,reserved:&HashSet<Ptr>,committed:&HashSet<Ptr>){
        for i in 0..self.roster.squads.len(){
            let s=&self.roster.squads[i];
            if !s.state.french||s.state.released||s.retreat||s.state.escape||s.home||s.rear.is_empty(){continue}
            let idle=s.rear.iter().filter_map(|p|{
                if !cmd.owned.contains(p)||cmd.orders.contains_key(p)||reserved.contains(p)||committed.contains(p)||
                    self.awareness.excluded.contains(p)||cmd.early.iter().any(|batch|batch.contains_key(p)){return None}
                let &u=v.snap.index.get(p)?;
                (self.awareness.owners.contains(&u.pointer_house)&&u.object_type==1&&live(u)&&!u.deployed&&
                    matches!(u.current_mission,0|5|13)&&u.target_object==0&&!crate::brain::fire::order_locked(v.snap,u)).then_some(u)
            }).collect::<Vec<_>>();
            for u in idle{self.stalled_wing(v,u,&mut cmd.orders);}
        }
    }
    pub(super) fn stalled_wing<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions)->bool{
        let p=u.pointer_self;
        if u.immobilized||u.transporter!=0||self.awareness.excluded.contains(&p)||
            !allied::french(v,u)||march::domain(v,u)!=4||march::allowed(v,point(u),4)||
            v.snap.footprint().contains(&point(u))||self.awareness.priority.contains(&p)||
            self.flags.selected.contains_key(&p)||!self.roster.squads.iter().any(|s|s.state.french&&!s.state.released&&s.members.contains(&p)){return false}
        self.french.progress(v,u);
        self.shore_exit(v,u,out,true)
    }
    fn shore_exit<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions,wing:bool)->bool{
        if march::domain(v,u)!=4||march::start(v,u)||v.snap.footprint().contains(&point(u)){return false}
        let Some(&j)=v.w.nav.idx.get(&point(u))else{return false};
        let t=Exposure::new(v,u);let c=circles::Cost::new(v,u,&[],&self.protection);
        let squad=if wing{self.roster.squads.iter().find(|s|s.members.contains(&u.pointer_self))}else{None};
        let restricted=|q:&Pos|squad.is_some_and(|s|s.state.route.forbidden.contains(q));
        // An approach keeps clear of the entire base interior. A stranded
        // member already in contact may need a single step back onto terrain
        // there. Recheck its whole segment against live threats before using
        // that fallback. It cannot authorize a route through the perimeter.
        let clear=|q:Pos,b:Pos|{
            let Some(s)=squad else{return true};
            if !march::allowed(v,q,4)||self.jobs.iter().any(|job|job.clear.contains(&q)){return false}
            let end=vector(b);
            if s.state.avoid.iter().any(|&(p,uid,pos,r,until)|until>v.f&&v.snap.index.get(&p).is_some_and(|e|
                live(e)&&e.unique_id==uid&&gap(raw(e),pos)<5.)&&escort::nearest(raw(u),end,pos)<r){return false}
            if !restricted(&q){return true}
            let half=withdraw::mean(&[vector(raw(u)),end]);
            s.state.battle.as_ref().is_some_and(|e|e.fight)&&
                formation::safe(v,&self.awareness,u,end,&v.enemy,&t)&&formation::safe(v,&self.awareness,u,half,&v.enemy,&t)
        };
        let mut choices=v.w.ground.hover[j as usize].iter().filter_map(|&(i,_)|{
            let q=v.w.nav.cells[i];let b=mid(q);
            (!v.snap.footprint().contains(&q)&&!v.w.trees.contains(&q)&&!self.french.lanes.contains(&b)&&
                clear(q,b)&&
                t.segment(raw(u),b)&&c.rad_safe(vector(raw(u)),vector(b),false)).then_some(b)
        }).collect::<Vec<_>>();
        choices.sort_by_key(|&q|(restricted(&road::cell(q)),self.french.tracks[&id(u)].bad.get(&road::cell(q)).copied().unwrap_or(0),gap(raw(u),q).to_bits(),q));
        let Some(&goal)=choices.first()else{return false};
        self.french.drive(u,vector(goal),"FRMOV:leave bank",out);
        let a=out.get_mut(&u.pointer_self).unwrap();
        a.limits.egress=true;
        if let Step::Move{alternatives,..}=&mut a.step{*alternatives=choices[1..].to_vec()}
        a.precise=Some((vector(goal),choices.into_iter().skip(1).map(vector).collect()));true
    }
    fn fr_guard<'a>(&mut self,v:&View<'a>,u:&'a Object,foes:&[&'a Object],out:&mut Actions){
        let p=u.pointer_self;
        if out.contains_key(&p){return}
        self.french.progress(v,u);
        if self.leave_bank(v,u,out){return}
        let guns=guns(v,u.pointer_house);
        let covered=|q|guns.iter().any(|&(b,r)|gap(raw(b),q)<=r);
        let recover=self.french.recovering(v,u);
        if !contact::home(v,v.h.self_,raw(u))&&!covered(raw(u)){
            let mut a=self.watch.post(v,u,"FRMOV:return",true);
            if a.goal().is_none()||recover{
                if let Some(h)=withdraw::home(v,u){
                    if let Some(q)=self.short_leg(v,u,a.goal().unwrap_or(vector(raw(h))),&self.french.lanes,None,false)
                        .filter(|&q|d(q,raw(h))<gap(raw(u),raw(h))){
                        self.french.drive(u,q,"FRMOV:return",out);out.get_mut(&p).unwrap().safety=true;return
                    }
                }
            }else{self.french.tracks.get_mut(&id(u)).unwrap().goal=a.goal()}
            a.safety=true;out.insert(p,a);return
        }
        let shots=foes.iter().filter(|t|v.in_range(u,t)).map(|t|t.pointer_self).collect::<Vec<_>>();
        if !shots.is_empty(){
            if let Some((_,a))=self.watch.attack(v,&self.awareness,u,&shots,"FRMOV:hold line",false){out.insert(p,a);return}
        }
        let k=march::domain(v,u);
        let (rev,candidates,dir)=self.watch.positions(v,k);
        let mut points=candidates.to_vec();
        let facing:Vec<Pos>=if foes.is_empty(){dir.to_vec()}else{foes.iter().map(|o|raw(o)).collect()};
        let mut taken=self.french.lanes.clone();
        taken.extend(self.french.posts.iter().filter(|&(&other,_)|other!=p).map(|(_,s)|s.2));
        let busy=unoccupied(v,&self.awareness,u);
        let t=Exposure::new(v,u);let cost=circles::Cost::new(v,u,&[],&self.protection);
        let safe=|q|!taken.contains(&q)&&!busy.contains(&road::cell(q))&&!self.french.tracks[&id(u)].bad.contains_key(&road::cell(q))&&
            cost.rad_safe(vector(raw(u)),vector(q),false)&&t.segment(raw(u),q)&&spot(&t,vector(q));
        if let Some(&(_,_,q))=self.french.posts.get(&p).filter(|&&(r,d,q)|r==rev&&d==k&&gap(raw(u),q)>1.&&safe(q)&&
            (!recover||march::direct_to(v,u,vector(q),Some(&v.w.trees)))){
            self.french.drive(u,vector(q),"FRMOV:patrol",out);return
        }
        let Some(home)=guard::buildings(v).first().map(|b|raw(b))else{
            out.insert(p,self.watch.post(v,u,"FRMOV",false));return
        };
        let mut crowded=HashSet::new();
        for &z in &taken{
            let(x,y)=road::cell(z);
            for i in -2..=2{for j in -2..=2{if i*i+j*j<=6{crowded.insert((i+x,j+y));}}}
        }
        points.sort_by_cached_key(|&q|{
            let nearest=facing.iter().map(|&b|gap(q,b)).reduce(f64::min).unwrap_or(0.);
            (!covered(q),crowded.contains(&road::cell(q)),(nearest+0.45*gap(raw(u),q)).to_bits(),q)
        });
        let mut goal=if recover{self.short_leg(v,u,vector(points.first().copied().unwrap_or(home)),&taken,None,true)}else{None};
        if goal.is_none(){
            let follow=number_setting(v,"FollowDistance",3.);
            goal=points.into_iter().find(|&q|gap(q,raw(u))>=follow&&safe(q)&&!v.w.trees.contains(&road::cell(q))&&
                march::distance(v,u,q,0.,f64::INFINITY).is_finite()).map(vector)
        }
        if let Some(q)=goal.or_else(||self.short_leg(v,u,vector(home),&taken,None,true)){
            self.french.posts.insert(p,(rev,k,coordinates(q)));self.french.drive(u,q,"FRMOV:patrol",out);
        }else{
            let a=self.watch.post(v,u,"FRMOV",false);
            if !guard::leave(v,u,&a){out.insert(p,a);}
        }
    }
}

impl Director{
    fn staging<'a>(&mut self,v:&View<'a>,u:&'a Object,m:&Object,job:&EscortObjective,posts:&mut Slots,out:&mut Actions){
        self.french.progress(v,u);
        let current=point(u);let goal=job.goal;let (x,y)=road::cell(goal);let k=march::domain(v,u);
        let occupied=posts.values().map(|(_,q)|*q).collect::<HashSet<_>>();
        let t=Exposure::new(v,u);
        let accept=|q:Pos|{
            if job.clear.contains(&q)||occupied.contains(&q)||self.french.tracks[&id(u)].bad.contains_key(&q)||!march::allowed(v,q,k){return false}
            if !job.clear.contains(&current){
                let n=(current.0-q.0).abs().max((current.1-q.1).abs()).max(1);
                let interp=|a:i32,b:i32,i:i32|(a as f64+((b-a)*i)as f64/n as f64).round_ties_even()as i32;
                if (1..n).any(|i|job.clear.contains(&(interp(current.0,q.0,i),interp(current.1,q.1,i)))){return false}
            }
            let b=mid(q);
            gap(b,raw(m))>=3.&&spot(&t,vector(b))&&march::distance(v,u,b,0.,f64::INFINITY).is_finite()
        };
        let old=self.french.escort.get(&u.pointer_self).copied().filter(|&(g,q)|g==goal&&q!=current&&accept(q));
        let slot=old.map(|(_,q)|q).or_else(||{
            let mut points=(x-7..=x+7).flat_map(|i|(y-7..=y+7).map(move|j|(i,j)))
                .filter(|&q|(5.0..=7.0).contains(&dist((x,y),q))).collect::<Vec<_>>();
            points.sort_by_key(|&q|((dist(q,current)-3.).abs().to_bits(),q));
            points.into_iter().find(|&q|accept(q))
        });
        if let Some(q)=slot{
            posts.insert(u.pointer_self,(goal,q));
            let mut end=vector(mid(q));
            if self.french.recovering(v,u){end=self.short_leg(v,u,end,&self.french.lanes,Some((m,&job.clear)),false).unwrap_or(end)}
            self.french.drive(u,end,"FRMOV:guard MCV site",out);
        }
    }
    fn escort_column<'a>(&mut self,v:&View<'a>,mut free:Units<'a>,jobs:&[EscortObjective],out:&mut Actions)->Units<'a>{
        let jobs=jobs.iter().filter_map(|j|{
            let m=*v.snap.index.get(&j.unit)?;
            (live(m)&&m.pointer_house==j.owner&&m.unique_id==j.uid&&v.w.mcv(v.w.name(m))).then_some((m,j))
        }).collect::<Vec<_>>();
        if jobs.is_empty(){self.french.escort.clear();return free}
        let mut positions=Slots::new();let mut remaining=vec![];
        let mut counts=HashMap::<Ptr,usize>::new();
        let radius=number_setting(v,"BaseRadius",6.);
        free.sort_by_cached_key(|u|jobs.iter().map(|(m,_)|gap(raw(u),raw(m)).to_bits()).min().unwrap());
        for u in free{
            let sorted=jobs.iter().copied().filter(|(m,_)|m.pointer_house==u.pointer_house&&march::distance(v,u,raw(m),2.,f64::INFINITY).is_finite());
            let Some((m,j))=sorted.min_by_key(|(m,_)|(counts.contains_key(&m.pointer_self),gap(raw(m),raw(u)).to_bits(),m.pointer_self))
                else{remaining.push(u);continue};
            let i=*counts.get(&m.pointer_self).unwrap_or(&0);counts.insert(m.pointer_self,i+1);
            let at=raw(m);
            let foes=v.enemy.iter().filter(|t|t.object_type!=6&&gap(raw(t),at)<=radius.max(allied::reach(v,t,m)+1.)).map(|o|o.pointer_self).collect::<Vec<_>>();
            if !foes.is_empty(){
                if let Some((_,a))=self.watch.attack(v,&self.awareness,u,&foes,"FRMOV:protect MCV",false){out.insert(u.pointer_self,a);continue}
            }
            let goal=j.goal;
            if gap(at,goal)<=12.{self.staging(v,u,m,j,&mut positions,out);continue}
            let angle=((goal.1-at.1)as f64).atan2((goal.0-at.0)as f64);
            let width=(number_setting(v,"FollowDistance",3.)+1.).max(4.)*if i%2==1{1.}else{-1.};
            let t=Exposure::new(v,u);
            let mut slot=[0,1,-1,2,-2].into_iter().find_map(|offset|{
                let rear=((i/2)as i32+offset)as f64*1.5;
                let q=(at.0 as f64-256.*(angle.sin()*width+angle.cos()*rear),at.1 as f64+256.*(angle.cos()*width-angle.sin()*rear));
                let pos=withdraw::safe_point(v,u,q,&[],0.,f64::INFINITY);
                (d(pos,goal)>=4.&&d(pos,at)>=3.&&spot(&t,pos)).then_some(pos)
            });
            self.french.progress(v,u);
            if slot.is_none_or(|q|d(q,raw(u))<1.5||self.french.tracks[&id(u)].bad.contains_key(&cell(q))||
                self.french.recovering(v,u)||self.french.lanes.contains(&coordinates(q))){
                slot=self.short_leg(v,u,slot.unwrap_or(vector(at)),&self.french.lanes,Some((m,&j.clear)),false);
            }
            if let Some(q)=slot{self.french.drive(u,q,"FRMOV:escort MCV",out)}
            else if gap(at,raw(u))>radius{out.insert(u.pointer_self,allied::march_to(u,vector(at),radius,false,"FRMOV:follow MCV"));}
            else{out.insert(u.pointer_self,Action::direct(Purpose::Guard,Step::Hold,0,"FRMOV:clear MCV site"));}
        }
        self.french.escort=positions;remaining
    }
}
fn armed<'a>(v:&View<'a>,foes:&[&'a Object],team:&[&'a Object])->Units<'a>{
    let mut samples=BTreeMap::new();
    for &u in team{samples.insert(v.w.name(u),u);}
    foes.iter().copied().filter(|e|samples.values().any(|u|allied::reach(v,e,u)>0.)).collect()
}
impl Director{
    fn cover<'a>(&mut self,v:&View<'a>,mut pool:Units<'a>,all:&Members,out:&mut Actions)->Result<Units<'a>>{
        if pool.is_empty()||guard::buildings(v).is_empty(){return Ok(pool)}
        let guns=pool.iter().map(|u|u.pointer_house).collect::<HashSet<_>>().into_iter().map(|owner|(owner,guns(v,owner))).collect::<HashMap<_,_>>();
        if !self.watch.actual.is_empty(){
            pool.retain(|u|{
                if let Some((_,a))=self.watch.attack(v,&self.awareness,u,&self.watch.actual,"FRMOV:defend invasion",false){
                    self.watch.defenders.insert(u.pointer_self);
                    out.insert(u.pointer_self,a);false
                }else{true}
            });
        }
        let mut covered=HashSet::new();
        for (_,group) in self.routes.targets(v,false){
            if pool.is_empty(){break}
            let next=group.into_iter().filter(|q|!covered.contains(q)).map(|q|v.snap.index[&q]).collect::<Vec<_>>();
            let targets=armed(v,&next,&pool);
            if targets.is_empty(){continue}
            let mut defenders=contact::defenders(v,&self.awareness,&targets);
            if defenders.is_empty(){defenders=targets.clone()}
            covered.extend(defenders.iter().map(|o|o.pointer_self));
            let under=|b:&Object,t:&Object|v.in_range(b,t);
            if !guns.values().flatten().any(|(b,_)|targets.iter().any(|t|under(b,t)))&&
                contact::compare(v,&self.awareness,&pool,&defenders,true,false,None)?==Some(2){continue}
            let mut force=allocation::form(v,&self.awareness,all,&pool,&targets,&[])?;
            if force.is_empty(){force=pool.clone()}
            for u in force{
                let foes=targets.iter().filter(|t|guns[&u.pointer_house].iter().any(|(b,_)|under(b,t))).map(|v|v.pointer_self).collect::<Vec<_>>();
                if let Some((_,a))=self.watch.attack(v,&self.awareness,u,&foes,"FRMOV:cannon cover",false){out.insert(u.pointer_self,a);}
                else{self.fr_guard(v,u,&targets,out)}
                pool.retain(|x|x.pointer_self!=u.pointer_self);
            }
        }
        Ok(pool)
    }
}

#[derive(Default)]
pub(super) struct Openings{values:HashMap<(Pos,Ptr,Vec<Ptr>),bool>}
impl Openings{
    pub(super) fn test<'a>(&mut self,v:&View<'a>,ctx:&contact::Awareness,o:&Objective,team:&[&'a Object])->Result<bool>{
        if team.is_empty()||o.hover&&team.iter().any(|u|march::domain(v,u)!=4){return Ok(false)}
        let Some(b)=enemy(v,o.target).filter(|t|t.object_type==6)else{return Ok(false)};
        if !team.iter().any(|u|!v.eligible(u,b).is_empty()){return Ok(false)}
        let mut ids=team.iter().map(|u|u.pointer_self).collect::<Vec<_>>();ids.sort_unstable();
        let key=(o.gate,o.target,ids);
        if let Some(&ok)=self.values.get(&key){return Ok(ok)}
        let encounter=number_setting(v,"EncounterRadius",12.);let margin=number_setting(v,"AvoidMargin",3.);
        let near=v.enemy.iter().copied().filter(|t|{
            let dist=gap(raw(t),mid(o.gate)).min(gap(raw(t),raw(b)));
            dist<=if t.object_type==6{radius(v,t)+1.}else{encounter.max(radius(v,t)+margin)}
        }).collect::<Vec<_>>();
        let guard=armed(v,&near,team);
        let ok=guard.is_empty()||contact::compare(v,ctx,team,&guard,true,false,None)?==Some(2);
        self.values.insert(key,ok);Ok(ok)
    }
}
impl Director{
    pub(super) fn french_plan<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],mut wings:Vec<Squad>,out:&mut Actions)->Result<()>{
        let active=tanks.iter().map(|o|o.pointer_self).collect::<HashSet<_>>();
        self.french.posts.retain(|p,_|active.contains(p));self.french.lanes.clear();
        self.french.tracks.retain(|k,_|active.contains(&k.0));self.french.failed.retain(|k,_|active.contains(&k.0));
        let candidates=tanks.iter().copied().filter(|u|!out.contains_key(&u.pointer_self)&&!self.awareness.priority.contains(&u.pointer_self)).collect();
        let jobs=std::mem::take(&mut self.jobs);
        let available=self.escort_column(v,candidates,&jobs,out);
        self.jobs=jobs;
        let mut all=tanks.iter().map(|&o|(o.pointer_self,member(v,o,&self.env.reach))).collect::<Members>();
        let pool=self.cover(v,available,&all,out)?;
        let eligible=pool.iter().map(|u|u.pointer_self).collect::<HashSet<_>>();
        wings.retain_mut(|s|{
            s.members.retain(|p|eligible.contains(p));s.rear.retain(|p|s.members.contains(p));
            !s.state.released&&s.members.len()>s.rear.len()
        });
        let mut regular=std::mem::replace(&mut self.roster.squads,wings);
        let result=self.sorties(v,&pool,&mut all,out).and_then(|_|self.protect(v,out));
        regular.append(&mut self.roster.squads);self.roster.squads=regular;result
    }
    fn sorties<'a>(&mut self,v:&View<'a>,pool:&[&'a Object],all:&mut Members<'a>,out:&mut Actions)->Result<()>{
        if pool.is_empty(){return Ok(())}
        let mut checks=Openings::default();let mut opts=vec![];
        self.closed.clear();self.options.clear();
        let hover=pool.iter().copied().filter(|o|march::domain(v,o)==4).collect::<Vec<_>>();
        if yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){
            opts=self.env.prepare(v,&self.awareness.owners);
            if !hover.is_empty(){opts=self.env.water(v,&self.awareness.owners)}
            self.options_at=Some((v.f,!hover.is_empty()));
            if !opts.is_empty(){self.flank.filter(v,pool,&self.env,&mut opts,&mut self.closed);}
        }
        for &u in pool{all.insert(u.pointer_self,member(v,u,&self.env.reach));}
        for o in opts{
            if checks.test(v,&self.awareness,&o,if o.hover{&hover}else{pool})?{self.options.push(o)}
        }
        // Reserve surviving objectives before giving a freed wing a new
        // gate. Re-check the opening with the actual wing immediately below.
        if !self.options.is_empty(){
            self.refresh_routes(v,&out.keys().copied().collect());
        }
        let mut occupied=HashSet::new();
        for s in &mut self.roster.squads{
            if s.retreat{continue}
            let team=s.members.difference(&s.rear).map(|p|v.snap.index[p]).collect::<Vec<_>>();
            let current=self.options.iter().find(|o|o.gate==s.gate&&o.target==s.target);
            if current.is_none()||!checks.test(v,&self.awareness,current.unwrap(),&team)?{
                let mut candidates=vec![];
                for o in &self.options{
                    if !occupied.contains(&o.gate)&&checks.test(v,&self.awareness,o,&team)?&&
                        march::distance(v,team[0],mid(o.gate),0.5,f64::INFINITY).is_finite(){candidates.push(o);}
                }
                let at=origin(&team);
                let Some(o)=candidates.into_iter().min_by_key(|o|Reverse(o.merit(at).to_bits()))else{
                    s.state.released=true;self.awareness.formations.remove(&s.id);continue
                };
                if let Some(f)=self.env.land.fronts.iter().chain(self.env.hover.iter().flat_map(|a|&a.fronts)).chain(self.flank.added.iter()).find(|f|f.gate==o.gate){
                    self.awareness.formations.remove(&s.id);
                    commit(v,s,o,f,"FRMOV:turn")
                }
            }
            occupied.insert(s.gate);
        }
        self.roster.squads.retain(|s|!s.state.released);
        // The wing checks formation safety once, after commands and recruits.
        // Doing it here as well makes an inbound recruit follow a retreat
        // which has not been chosen yet in this turn.
        self.french.openings=checks;
        self.tank_contacts(v,all,out)?;
        self.roster.squads.retain(|s|!s.state.released);
        let locked=self.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect::<HashSet<_>>();
        let free=pool.iter().copied().filter(|u|!locked.contains(&u.pointer_self)&&!out.contains_key(&u.pointer_self)).collect::<Vec<_>>();
        let no_base=guard::buildings(v).is_empty();
        let home=free.iter().filter(|u|no_base||contact::home(v,v.h.self_,raw(u))).map(|u|u.pointer_self).collect::<Vec<_>>();
        if !self.options.is_empty(){
            let blocked=self.awareness.priority.clone();let mut error=None;
            let mut checks=std::mem::take(&mut self.french.openings);
            self.distribute_checked(v,all,&blocked,home,out,|ctx,o,ids|{
                let team=ids.iter().map(|p|v.snap.index[p]).collect::<Vec<_>>();
                match checks.test(v,ctx,o,&team){Ok(a)=>a,Err(e)=>{error=Some(e);false}}
            });
            self.french.openings=checks;
            if let Some(e)=error{return Err(e)}
        }
        for i in 0..self.roster.squads.len(){
            self.roster.squads[i].state.french=true;
            self.command(v,i,all,out)?;
        }
        let assigned=self.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect::<HashSet<_>>();
        for u in free{if !assigned.contains(&u.pointer_self){self.fr_guard(v,u,&[],out);}}
        Ok(())
    }
}
#[cfg(test)]
#[path="french_tests.rs"] mod tests;
