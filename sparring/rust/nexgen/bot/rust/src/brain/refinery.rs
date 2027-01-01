use super::*;
use crate::brain::clearance::bounds_distance;
use withdraw::{coordinates,vector};

#[derive(Clone)]
struct Departure{
    uid:u32,goal:Pos,alternatives:Vec<Pos>,last:Pos,frame:u32,
}
#[derive(Default,Clone)]
pub(super) struct Docks(HashMap<Ptr,Departure>);

fn distance(v:&View,p:Pos,b:&Object)->f64{
    bounds_distance(p,point(b),v.w.size(b.pointer_technotypeclass))
}

impl Docks{
    pub(super) fn clear_deferred(&mut self,v:&View,ctx:&contact::Awareness,tanks:&[&Object],out:&mut Actions,chosen:&indexmap::IndexMap<Ptr,coordination::Visit>){
        if chosen.is_empty(){return self.clear(v,ctx,tanks,out)}
        let waiting=chosen.keys().filter_map(|p|self.0.remove(p).map(|entry|(*p,entry))).collect::<Vec<_>>();
        self.clear(v,ctx,tanks,out);
        self.0.extend(waiting);
    }
    pub(super) fn clear(&mut self,v:&View,ctx:&contact::Awareness,tanks:&[&Object],out:&mut Actions){
        self.0.retain(|p,_|!ctx.excluded.contains(p)&&tanks.iter().any(|o|o.pointer_self==*p));
        if tanks.is_empty(){return}
        let refs:Vec<_>=v.snap.s.objects.iter().filter(|b|live(b)&&b.object_type==6&&yes(v.w.catalog.get(v.w.name(b),"Refinery"))).collect();
        if refs.is_empty()&&self.0.is_empty(){return}
        let away=|pos|refs.iter().all(|r|distance(v,pos,r)>=2.);
        for &u in tanks{
            let ptr=u.pointer_self;let pos=raw(u);
            if ctx.excluded.contains(&ptr){continue}
            if self.0.get(&ptr).is_some_and(|e|e.uid!=u.unique_id||gap(pos,e.goal)<=0.6){self.0.remove(&ptr);}
            if !self.0.contains_key(&ptr)&&!refs.iter().any(|b|distance(v,pos,b)==0.&&
                (b.pointer_house==u.pointer_house||allied_dock(v,u,b))){continue}
            let current=out.get(&ptr);
            if current.is_none()&&u.current_mission==2&&u.destination.is_some()&&
                ctx.previous.get(&ptr).is_some_and(|&(f,last)| (1..=60).contains(&v.f.saturating_sub(f))&&gap(pos,last)>=0.0625)&&
                away(contact::move_to(u)){continue}
            if current.is_some_and(|a|a.reason!="T1TANK:clear refinery"&&matches!(a.step,Step::Move{..})&&
                !a.limits.pressure&&a.goal().is_some_and(|q|away(coordinates(q)))){
                self.0.remove(&ptr);continue
            }
            if let Some(old)=self.0.get_mut(&ptr){
                if gap(pos,old.last)>=0.5{old.frame=v.f;old.last=pos;}
                if v.f.saturating_sub(old.frame)>=180{self.0.remove(&ptr);}
            }
            let mut direct=None;
            if !self.0.contains_key(&ptr){
                let mut candidates=vec![];
                // An unreachable guard post is an idle hold. Never displace a
                // real guard order, a returning tank, or a combat assignment.
                let idle=current.is_none_or(|a|a.purpose==Purpose::Guard&&matches!(a.step,Step::Hold)&&
                    !a.safety&&!a.escaping&&a.target==0&&a.reason.ends_with(":no reachable guard point"))&&
                    matches!(u.current_mission,0|5)&&u.target_object==0;
                let mut blocked=[(0,0);48];
                let mut count=0;
                let owners:Vec<_>=v.snap.s.objects.iter().filter(|t|live(t)&&t.object_type!=6&&t.pointer_self!=ptr&&ctx.owners.contains(&t.pointer_house)).map(raw).collect();
                let margin=number_setting(v,"AvoidMargin",3.);
                let threats:Vec<_>=v.enemy.iter().filter_map(|&t|{
                    let radius=v.eligible(t,u).iter().map(|a|a.range).reduce(f64::max)?;
                    Some((raw(t),gap(raw(t),pos).min(radius+margin)))
                }).collect();
                for radius in [6.,4.,8.]{
                    for i in 0..16{
                        let angle=i as f64*std::f64::consts::PI/8.;
                        let q=mid((((pos.0 as f64+radius*angle.cos()*256.)as i32).div_euclid(256),
                            ((pos.1 as f64+radius*angle.sin()*256.)as i32).div_euclid(256)));
                        if !march::allowed(v,road::cell(q),march::domain(v,u))||!away(q)||
                            owners.iter().any(|&p|gap(p,q)<1.5)||threats.iter().any(|&(p,n)|gap(p,q)<n){continue}
                        let route=march::distance(v,u,q,0.,16.);
                        if route<=16.{candidates.push(((gap(pos,q)-6.).abs().to_bits(),route.to_bits(),q));}
                        else if idle{blocked[count]=q;count+=1;}
                    }
                }
                // The ordinary search may be enclosed by the service
                // building itself. Keep its filters and ordering. Only a
                // verified straight departure can replace an empty list.
                let mut source=None;
                if candidates.is_empty(){
                    for &q in &blocked[..count]{
                        let Some(key)=march::refinery_departure(v,u,q)else{continue};
                        if *source.get_or_insert(key)!=key{continue}
                        let route=gap(pos,q);
                        candidates.push(((route-6.).abs().to_bits(),route.to_bits(),q));
                    }
                }
                candidates.sort_unstable();
                let Some(&(_,_,goal))=candidates.first()else{continue};
                let alternatives=candidates.iter().skip(1).take(4).map(|r|r.2).collect();
                let leg=Departure{uid:u.unique_id,goal,alternatives,last:pos,frame:v.f};
                // Never turn a one-snapshot exemption into an ordinary
                // cached path after a miner leaves or a building changes.
                if let Some(key)=source{direct=Some((key,leg));}else{self.0.insert(ptr,leg);}
            }
            let (source,e)=match &direct{Some((key,e))=>(Some(*key),e),None=>(None,&self.0[&ptr])};
            let range=v.w.profile(u).map_or(0.,|p|p.weapons.iter().map(|w|w.range).fold(0.,f64::max));
            let target=contact::best(v,u,&v.enemy,"",range+1.,true,false,None).map_or(0,|t|t.pointer_self);
            if source.is_some()&&target!=0{continue}
            let step=Step::Move{goal:e.goal,stop:0.,max:16.,alternatives:e.alternatives.clone(),exact:false};
            let mut action=Action::direct(Purpose::Advance,step,target,"T1TANK:clear refinery");
            action.limits.refinery_source=source;
            action.safety=true;action.precise=Some((vector(e.goal),e.alternatives.iter().copied().map(vector).collect()));
            out.insert(ptr,action);
        }
    }
}

#[cfg(test)]
#[test]
fn heck_refinery_clearance(){
    use super::super::tests::{march_data,replay_setup};
    use prost::Message;
    use serde_json::{json,Value,from_value};
    fn decode<T:serde::de::DeserializeOwned>(v:&Value)->T{from_value(v.clone()).unwrap()}
    let Some((world,dir))=replay_setup()else{return};
    let cases=march_data(&dir,"docks");
    let mut docks=Docks::default();let mut errors=BTreeMap::<String,u32>::new();let mut tally=[0;4];
    for row in &cases{
        let name=row["name"].as_str().unwrap();
        if row["step"]==0{docks=Docks::default()}
        let state=GameState::decode(&*std::fs::read(dir.join(format!("docks/{name}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut ctx=contact::Awareness::default();ctx.owners.push(h.self_);
        let p=decode::<Ptr>(&row["ptr"]);let u=snap.index[&p];let b=snap.index[&decode::<Ptr>(&row["ref"])];
        let mut out=Actions::new();
        if row["mode"]=="claimed"{ctx.excluded.insert(p);}
        if row["mode"]=="progress"{
            let (f,x,y)=decode::<(u32,i32,i32)>(&row["old"]);ctx.previous.insert(p,(f,(x,y)));
        }else{
            let step=if row["mode"]=="far"{
                Step::Move{goal:(raw(u).0+2560,raw(u).1+1280),stop:0.,max:0.,exact:false,alternatives:vec![]}
            }else if row["mode"]=="attack"{Step::Attack}else{Step::Hold};
            out.insert(p,Action::direct(Purpose::Guard,step,0,"original"));
        }
        let mut check=|field:&str,got:Value|{
            if row[field]!=got{
                let n=errors.entry(field.into()).or_default();*n+=1;
                if *n<=3{println!("{name} {field}: {got} vs {}",row[field]);}
            }
        };
        let allowed=allied_dock(&v,u,b);check("dock",json!(allowed));check("enter",json!(march::start(&v,u)));
        docks.clear(&v,&ctx,&[u],&mut out);
        let order=out.get(&p).map(|a|{
            let alt=if let Step::Move{alternatives,..}=&a.step{alternatives.iter().copied().map(vector).collect::<Vec<_>>()}else{vec![]};
            json!([a.reason,a.goal(),a.safety,a.target,alt])
        });
        let path=docks.0.get(&p).map(|e|json!({"uid":e.uid,"goal":vector(e.goal),"alternatives":e.alternatives.iter().copied().map(vector).collect::<Vec<_>>(),"last":e.last,"frame":e.frame}));
        check("path",json!(path));
        if row["mode"]=="far"{
            let expected:Vector=decode(&row["order"][1]);
            assert_eq!(out[&p].goal(),Some(expected));
            assert_eq!(out[&p].reason,row["order"][0].as_str().unwrap());
            assert_eq!(json!(out[&p].safety),row["order"][2]);
            assert_eq!(json!(out[&p].target),row["order"][3]);
            assert_eq!(order.as_ref().unwrap()[4],row["order"][4]);
        }else{check("order",json!(order));}tally[0]+=1;tally[1]+=usize::from(allowed);
        tally[2]+=usize::from(path.is_some());tally[3]+=usize::from(out.get(&p).is_some_and(|a|a.target!=0));
    }
    println!("states, allied, clearing, retaliate {tally:?}");assert!(errors.is_empty(),"{errors:?}");
}
