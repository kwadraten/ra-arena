use super::*;

#[derive(Default)]
pub(in crate::brain::directions::campaign) struct Ranks(HashMap<Ptr,State>);
#[derive(Default)]
struct State{
    members:HashMap<Id,i32>,
    target:Id,
    slots:Goals,
    until:f64,
    march:bool,
    cooldown:f64,
}
#[cfg(test)]
impl Ranks{
    pub(in crate::brain::directions::campaign) fn snapshot(&self)->Vec<(Ptr,&'static str,f64,f64)>{
        let mut rows=self.0.iter().map(|(&id,g)|(id,if g.march{"march"}else if g.slots.is_empty(){"cooldown"}else{"assemble"},g.until,g.cooldown)).collect::<Vec<_>>();
        rows.sort_unstable_by_key(|r|r.0);rows
    }
}
fn eligible(task:&str,u:&Object,a:&Action)->bool{
    if a.safety || a.limits.crush || u.movement_domain!=1 ||
        !matches!(task,"T1TANK"|"YURITANK"|"DOGTANK"|"SHOUREN"|"DUMMY"|"MEIQIU2"){return false}
    if !(matches!(a.step,Step::Move{..})||matches!(a.step,Step::Attack)&&a.target!=0){return false}
    !["FRMOV:patrol","FRMOV:escort","FRMOV:guard MCV","FRMOV:follow MCV"].iter().any(|s|a.reason.starts_with(s))&&
        !["frontier",":defend","no tanks","follow retreat","assemble","wait for support","T1TANK:screen flank"].iter().any(|s|a.reason.contains(s))
}
fn slots(v:&View,ctx:&contact::Awareness,units:&[&Object],target:&Object,foes:&[&Object],centered:bool)->Option<Goals>{
    let (from,h)=direction(units,target);
    if d(from,raw(target))<1./256.{return None}
    let proj=|u:&Object|along(raw(u),from,h);
    let tanks:Vec<_>=units.iter().copied().filter(|u|matches!(role(v,u),"T1TANK"|"YURITANK")).collect();
    let (mut screens,mut body):(Vec<_>,Vec<_>)=units.iter().copied().partition(|u|!tanks.is_empty()&&matches!(role(v,u),"DOGTANK"|"JJ"));
    let cols=width(body.len());
    let spacing=if body.iter().any(|u|u.object_type==1){1.2}else{0.65};
    let (min_x,max_x)=bounds(body.iter().map(|u|proj(u)));
    let (min_y,max_y)=bounds(body.iter().map(|u|side(raw(u),from,h)));
    let rear=!screens.is_empty()&&screens.iter().any(|u|tanks.iter().any(|t|proj(u)<proj(t)-1.));
    if !rear && max_x-min_x<=2f64.max(((body.len()-1)/cols) as f64*spacing+1.)&&max_y-min_y<=2f64.max((cols-1)as f64*spacing+1.){return None}
    let mut front=if centered&&!tanks.is_empty(){(min_x+max_x)*0.5}else if centered||!screens.is_empty(){
        let mut points=body.iter().map(|u|proj(u)).collect::<Vec<_>>();
        points.sort_by(f64::total_cmp);points[points.len()/2]
    }else{max_x};
    if !screens.is_empty(){front-=0.75;}
    let test=shift(from,h,front+0.75);
    if units.iter().any(|&u|!safe(v,ctx,u,test,foes,&Exposure::new(v,u))){front-=1.5;}
    let n=screens.len().clamp(2,11);
    let mut out=Goals::new();
    let r=number_setting(v,"FormationRadius",8.);
    for (side,group,pitch,cols,lead) in [(false,&mut body,spacing,cols,front),(true,&mut screens,0.65,n,front+0.75)]{
        group.sort_by(|a,b|proj(b).total_cmp(&proj(a)).then(a.pointer_self.cmp(&b.pointer_self)));
        let mut open=rows(from,h,group.len(),cols,pitch,lead);
        for &u in group.iter(){
            let exposure=Exposure::new(v,u);
            let mut rank:Vec<_>=(0..open.len()).collect();
            rank.sort_by_key(|&i|d(open[i],raw(u)).to_bits());
            let pick=rank.into_iter().find(|&i|{
                let p=open[i];let len=d(p,raw(u));
                len<=r&&safe(v,ctx,u,p,foes,&exposure)&&
                    march::vector_distance(v,u,p,0.,len+1.)<=len+1.&&
                    out.values().all(|&q|withdraw::length(p,q)>0.5)
            });
            if let Some(i)=pick{out.insert(u.pointer_self,open.remove(i));}
            else if !side{return None}
        }
    }
    units.iter().any(|u|out.get(&u.pointer_self).is_some_and(|&q|d(q,raw(u))>1.4)).then_some(out)
}
fn advance(v:&View,ctx:&contact::Awareness,units:&[&Object],prior:&Goals,target:&Object,foes:&[&Object])->Option<Goals>{
    let (pos,h)=direction(units,target);
    if d(pos,raw(target))<1./256.{return None}
    let r=number_setting(v,"FormationRadius",8.)+2.;
    for n in [4.,2.]{
        let mut next=Goals::new();
        for &u in units{
            let p=shift(prior[&u.pointer_self],h,n);
            let len=d(p,raw(u));
            let cover=Exposure::new(v,u);
            if len>r||!safe(v,ctx,u,p,foes,&cover)||!cover.to_point(raw(u),p)||
                !(march::vector_distance(v,u,p,0.,len+1.)<=len+1.){break}
            next.insert(u.pointer_self,p);
        }
        if next.len()==units.len(){return Some(next)}
    }
    None
}
impl Director{
    pub(super) fn unassigned<'a>(&mut self,v:&View<'a>,out:&mut Actions){
        let ctx=&self.awareness;
        let mut old=std::mem::take(&mut self.ranks.0);
        let keep=&mut self.ranks.0;
        let assigned:HashSet<_>=self.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect();
        let radius=number_setting(v,"FormationRadius",8.);
        let frame=v.f as f64;
        let wait=number_setting(v,"FormationWaitFrames",90.);
        let cool=number_setting(v,"FormationCooldownFrames",180.);
        let delay=||State{until:frame,cooldown:frame+cool,..State::default()};
        // compact_tank_squads owns every squad ID, including reserve and retreat.
        // A negative follower reference belongs to a dog-only bucket and cannot
        // create an independent body while the reserve tanks continue moving.
        for group in crush::allied(v,&ctx.owners,1){
            if group.len()<3{continue}
            let key=group.iter().map(|u|u.pointer_self).min().unwrap();
            let mut team=group.into_iter().filter(|u|{
                let p=u.pointer_self;
                if ctx.excluded.contains(&p)||!out.get(&p).is_some_and(|a|eligible(self.escorts.task(v,u),u,a)){return false}
                if role(v,u)=="DOGTANK"{active_role(v,u)!="NESTDOGMOV"&&!self.followers.contains_key(&p)&&!self.escorts.reserve.contains_key(&p)}
                else{!assigned.contains(&p)}
            }).collect::<Vec<_>>();
            if team.iter().any(|u|role(v,u)=="DOGTANK")&&!team.iter().any(|u|matches!(role(v,u),"T1TANK"|"YURITANK")){
                team.retain(|u|role(v,u)!="DOGTANK");old.remove(&key);
            }
            if team.len()<3{continue}
            let mid=origin(&team);
            let core=*team.iter().min_by_key(|u|d(mid,raw(u)).to_bits()).unwrap();
            team.retain(|u|gap(raw(u),raw(core))<=radius);
            if team.len()<3{continue}
            let foes=v.enemy.iter().copied().filter(|t|gap(raw(core),raw(t))<=22.&&
                team.iter().any(|u|weapon(v,t,u).is_some()||weapon(v,u,t).is_some())).collect::<Vec<_>>();
            let nearest=|t:&Object|team.iter().map(|u|gap(raw(u),raw(t))).fold(f64::INFINITY,f64::min);
            let Some(&target)=foes.iter().min_by_key(|t|nearest(t).to_bits())else{continue};
            let prior=old.get(&key);
            if team.iter().any(|u|actual(v,u)||prior.and_then(|p|p.members.get(&id(u))).is_some_and(|&hp|u.health<hp)){
                keep.insert(key,delay());continue
            }
            if prior.is_some_and(|p|frame<p.cooldown&&!p.march){continue}
            let reach=team.iter().map(|u|weapon(v,u,target).unwrap_or(0.).max(weapon(v,target,u).unwrap_or(0.))).fold(0.,f64::max);
            if nearest(target)>reach+number_setting(v,"FormationTriggerMargin",6.){continue}
            let mut state=if prior.is_some_and(|p|p.target==id(target)&&p.members.len()==team.len()&&team.iter().all(|u|p.members.contains_key(&id(u)))){
                old.remove(&key).unwrap()
            }else{
                let Some(slots)=slots(v,ctx,&team,target,&foes,true)else{continue};
                let deadline=prior.filter(|s|!s.slots.is_empty()).map_or(frame+wait,|p|p.until.min(frame+wait));
                State{target:id(target),slots,until:deadline,..State::default()}
            };
            let forming=team.iter().copied().filter(|u|state.slots.contains_key(&u.pointer_self)).collect::<Vec<_>>();
            let dist=|u:&Object|d(state.slots[&u.pointer_self],raw(u));
            let start=!state.march&&forming.iter().all(|u|dist(u)<=0.9);
            let more=state.march&&forming.iter().any(|u|role(v,u)!="DOGTANK"&&dist(u)<=1.5);
            if start||more{
                if start{state.march=true;state.cooldown=frame+cool;}
                let Some(next)=advance(v,ctx,&forming,&state.slots,target,&foes)else{keep.insert(key,delay());continue};
                state.slots=next;
            }else if !state.march&&frame>=state.until{state.until=frame+wait;}
            if forming.iter().any(|u|!safe(v,ctx,u,state.slots[&u.pointer_self],&foes,&Exposure::new(v,u))){keep.insert(key,delay());continue}
            state.members=team.iter().map(|u|(id(u),u.health)).collect();
            for u in forming{
                let goal=state.slots[&u.pointer_self];
                let reached=d(goal,raw(u))<=0.7;
                if state.march&&reached{continue}
                let a=out.get_mut(&u.pointer_self).unwrap();
                a.reason.push_str(if state.march{":formation march"}else{":formation assemble"});
                a.target=0;
                a.precise=(!reached).then_some((goal,vec![]));
                a.step=if reached{Step::Hold}else{Step::Move{goal:coordinates(goal),exact:false,stop:0.,max:radius+2.,alternatives:vec![]}};
            }
            keep.insert(key,state);
        }
        for (k,p) in old{if frame<p.cooldown{keep.entry(k).or_insert(p);}}
    }
}
