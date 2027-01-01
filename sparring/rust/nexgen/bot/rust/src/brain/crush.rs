use super::*;
use crate::brain::fire::{accepts,target_domain};
use withdraw::{coordinates,vector};

type Units<'a>=Vec<&'a Object>;
type Run=(u32,Ptr,u32,Pos,Vector);
#[derive(Default)]
pub(super) struct Charges(HashMap<Ptr,Run>);

fn eligible(v:&View,u:&Object,foes:&[&Object])->bool{
    if u.object_type!=1||target_domain(u)!=1||v.w.catalog.get(v.w.name(u),"Speed").parse::<f64>().unwrap_or(0.)<6.||
        u.crush_telemetry_version==0||!u.crusher||u.is_harvester||foes.is_empty(){return false}
    let Some(p)=v.w.profile(u)else{return false};
    foes.iter().all(|t|{
        if t.object_type!=15||target_domain(t)!=1||t.crush_telemetry_version==0||!t.crushable{return false}
        let Some(q)=v.w.profile(t)else{return false};
        // A cannon with zero damage against this armor is still a direct-fire gun.
        let mut options=p.weapons.iter().filter(|a|accepts(&p,&q,t,1,a)).peekable();
        options.peek().is_some()&&options.all(|w|w.kind==Effect::Direct&&w.verses[q.armor as usize]<=0.25)
    })
}

pub(super) fn allied<'a>(v:&View<'a>,owners:&[Ptr],domain:i32)->Vec<Units<'a>>{
    let mut groups:Vec<_>=v.snap.troops.list.iter().filter(|t|owners.contains(&t.owner)&&t.domain==domain)
        .map(|t|t.members.iter().filter_map(|p|v.snap.index.get(p).copied()).collect::<Units>()).collect();
    if owners.len()<2{return groups}
    let mut result=vec![];
    while !groups.is_empty(){
        let mut group=groups.remove(0);
        loop{
            let mut i=0;let mut changed=false;
            while i<groups.len(){
                if group.iter().any(|u|groups[i].iter().any(|o|u.pointer_house!=o.pointer_house&&gap(raw(u),raw(o))<=5.&&
                    march::distance(v,u,raw(o),0.,5.)<=5.&&march::distance(v,o,raw(u),0.,5.)<=5.)){
                    group.extend(groups.remove(i));changed=true;
                }else{i+=1;}
            }
            if !changed{break}
        }
        result.push(group);
    }
    result
}
impl Charges{
    pub(super) fn apply<'a>(&mut self,v:&View<'a>,ctx:&contact::Awareness,orders:&mut Actions){
        let mut next=HashMap::new();let mut assigned=HashMap::<Ptr,u32>::new();
        let mut cache=HashMap::<(Ptr,Ptr),Units>::new();let mut grouped=None;
        let radius=number_setting(v,"EncounterRadius",12.);
        for (&ptr,a) in orders.iter_mut(){
            if a.safety||a.target==0||a.limits.crush||a.limits.pressure||a.limits.sentry||a.limits.attack_move||
                !(matches!(a.step,Step::Move{..}|Step::Attack)||a.reason=="T1TANK:contact without legal target"){continue}
            let Some(&u)=v.snap.index.get(&ptr)else{continue};
            let Some(&target)=v.snap.index.get(&a.target)else{continue};
            if target.object_type!=15||gap(raw(u),raw(target))>radius||!eligible(v,u,&[target]){continue}
            let groups=grouped.get_or_insert_with(||allied(v,&ctx.owners,1));
            let own=groups.iter().find(|units|units.iter().any(|o|o.pointer_self==ptr));
            let opposing=v.snap.troops.index.get(&a.target).map(|&i|&v.snap.troops.list[i]);
            let key=(opposing.map_or(a.target,|t|t.id),own.and_then(|team|team.first()).map_or(ptr,|u|u.pointer_self));
            let foes=cache.entry(key).or_insert_with(||{
                let units=opposing.map_or_else(||vec![target],|g|g.members.iter().filter_map(|&p|enemy(v,p)).collect());
                contact::engagement(v,ctx,own.map_or(&[u][..],|g|&g[..]),&units)
            });
            if !eligible(v,u,foes){continue}
            let here=raw(u);
            let candidates:Vec<_>=foes.iter().copied().filter(|t|gap(here,raw(t))<=radius).collect();
            let Some(&mut_target)=candidates.iter().min_by_key(|t|{
                let count=assigned.get(&t.pointer_self).copied().unwrap_or_default();
                ((gap(here,raw(t))+count as f64*1.5).to_bits(),t.pointer_self)
            })else{continue};
            let mut chosen=mut_target;
            let old=self.0.get(&ptr);
            if let Some(prior)=old.filter(|o|o.0==u.unique_id){
                if let Some(&t)=candidates.iter().find(|t|(t.pointer_self,t.unique_id)==(prior.1,prior.2)){
                    if gap(here,raw(t))<=gap(here,raw(chosen))+1.{chosen=t;}
                }
            }
            let length=gap(here,raw(chosen));
            let mut goal=if length<0.05{old.map_or((here.0 as f64+384.,here.1 as f64),|o|o.4)}
                else{escort::toward(vector(here),vector(raw(chosen)),length+1.5)};
            if let Some(prior)=old.filter(|o|(o.0,o.1,o.2)==(u.unique_id,chosen.pointer_self,chosen.unique_id)&&
                gap(o.3,raw(chosen))<0.5&&d(o.4,here)>0.75){goal=prior.4;}
            let limit=d(goal,here)+1.;
            if !march::allowed(v,circles::cell(goal),march::domain(v,u))||march::vector_distance(v,u,goal,0.,limit)>limit||
                !Exposure::new(v,u).to_point(here,goal){continue}
            let step=Step::Move{goal:coordinates(goal),stop:0.,max:radius+3.,exact:false,alternatives:vec![]};
            let mut charge=Action::direct(Purpose::Fire,step,chosen.pointer_self,&format!("{}:crush run-fire",a.reason));
            charge.squad=a.squad;charge.limits.crush=true;charge.precise=Some((goal,vec![]));*a=charge;
            next.insert(ptr,(u.unique_id,chosen.pointer_self,chosen.unique_id,raw(chosen),goal));
            *assigned.entry(chosen.pointer_self).or_default()+=1;
        }
        self.0=next;
    }
}
