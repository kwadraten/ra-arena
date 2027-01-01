use super::*;
use super::super::timing;
use crate::brain::clearance::bounds_distance;
use std::collections::BinaryHeap;
use withdraw::{coordinates,vector};

type FarKey=(Ptr,Vec<(Ptr,Pos)>,u64,u64,Vec<(Ptr,Pos,u64)>);
type ObstacleKey=(Ptr,Pos,BTreeSet<Ptr>);
type Units<'a>=Vec<&'a Object>;
#[derive(Default,Debug,Clone)]
pub(super) struct Approach{
    key:Option<FarKey>,frame:u32,status:&'static str,origin:Option<Pos>,start:Pos,
    obstacle:Option<ObstacleKey>,changed:u32,detour:Option<Vec<Pos>>,waypoint:Option<(ObstacleKey,Pos)>,
}
fn sites<'a>(v:&View<'a>,target:&Object)->Units<'a>{
    v.enemy.iter().copied().filter(|b|b.object_type==6&&contact::shared(v,target.pointer_house,b.pointer_house)).collect()
}
fn search(v:&View,leader:&Object,sites:&[&Object],avoid:&[(Ptr,u32,Pos,f64,u32)],source:Pos,route:&mut march::Route)->&'static str{
    let center=origin(sites);let kind=march::domain(v,leader);
    let(x,y)=(center.0-source.0 as f64,center.1-source.1 as f64);
    let n=1f64.max(x.hypot(y));let(x,y)=(x/n,y/n);
    let blocked=&mut route.forbidden;let mut boundary=HashSet::new();
    let radius=number_setting(v,"BaseRadius",6.)+2.;let r=(radius+1.).ceil()as i32;
    for b in sites{
        let(x0,y0)=point(b);let size=v.w.size(b.pointer_technotypeclass);
        for i in x0-r..=x0+size.w+r{for j in y0-r..=y0+size.h+r{
            let q=(i,j);let len=bounds_distance(mid(q),(x0,y0),size);
            if len<=radius{blocked.insert(q);}else if len<=radius+1.5&&march::allowed(v,q,kind){boundary.insert(q);}
        }}
    }
    for &(_,_,point,radius,_) in avoid{
        let r=radius.ceil()as i32;let(a,b)=road::cell(point);
        for i in a-r..=a+r{for j in b-r..=b+r{
            if gap(mid((i,j)),point)<=radius{blocked.insert((i,j));}
        }}
    }
    boundary.retain(|q|!blocked.contains(q));
    if boundary.is_empty(){return "no perimeter"}
    let project=|q|{let(i,j)=mid(q);((i as f64-center.0)*x+(j as f64-center.1)*y)/256.};
    let near:Vec<_>=boundary.iter().copied().filter(|&p|project(p)<0.).collect();
    let far:HashSet<_>=boundary.iter().copied().filter(|&p|project(p)>0.).collect();
    if near.is_empty()||far.is_empty(){return "no far side"}
    let Some((length,_))=march::nearest(v,leader,near,f64::INFINITY)else{return "no near approach"};
    let limit=(length*number_setting(v,"DetourRatio",2.)).min(length+number_setting(v,"DetourExtra",40.));
    let start=point(leader);
    if blocked.contains(&start){return "already at base"}
    let greatest=far.iter().map(|&q|project(q)).fold(0.,f64::max);
    let mut costs=HashMap::new();
    let mut remaining=|p:Pos|*costs.entry(p).or_insert_with(||far.iter().map(|q|{
        let a=p.0.abs_diff(q.0);let b=p.1.abs_diff(q.1);
        a.max(b)as f64+(std::f64::consts::SQRT_2-1.)*a.min(b)as f64
    }).fold(f64::INFINITY,f64::min));
    let first=remaining(start);
    if first>limit{return "no route within detour limits"}
    let mut pending=BinaryHeap::from([Reverse((first.to_bits(),first.to_bits(),0u64,start))]);
    let mut best=HashMap::from([(start,0.)]);let mut parents=HashMap::new();let mut settled=HashSet::new();
    let mut found=vec![];let nav=&v.w.nav;
    let check=Exposure::new(v,leader);
    while settled.len()<12000{
        let Some(Reverse((_,_,bits,p)))=pending.pop()else{break};
        let cost=f64::from_bits(bits);
        if best[&p]!=cost||!settled.insert(p){continue}
        if far.contains(&p){
            found.push(p);
            if project(p)>=greatest*0.65{break}
        }
        for &(j,step)in march::neighbors(v.w,nav.idx[&p]as usize,kind,false){
            let q=nav.cells[j];let total=cost+step;
            if total>limit||blocked.contains(&q)||v.snap.footprint().contains(&q)||best.get(&q).is_some_and(|&d|d<=total)||
                q.0.abs_diff(p.0).max(q.1.abs_diff(p.1))>1||!check.segment(if p==start{raw(leader)}else{mid(p)},mid(q)){continue}
            let h=remaining(q);if total+h>limit+1e-9{continue}
            best.insert(q,total);parents.insert(q,p);
            pending.push(Reverse(((total+h).to_bits(),h.to_bits(),total.to_bits(),q)));
        }
    }
    let Some(&end)=found.iter().min_by_key(|&&q|(project(q)<greatest*0.65,best[&q].to_bits(),Reverse(project(q).to_bits()),q))
        else{return if pending.is_empty(){"no route within detour limits"}else{"search budget"}};
    let mut path=vec![mid(end)];let mut p=end;
    while p!=start{p=parents[&p];path.push(mid(p));}
    path.reverse();route.path=Some(path);
    if project(end)>=greatest*0.65{"far"}else{"rear quarter"}
}
fn far<'a>(v:&View<'a>,s:&mut Squad,team:&[&'a Object],leader:&'a Object,target:&'a Object,owners:&[Ptr],out:&mut Actions)->bool{
    if s.state.task!=Assignment::Far||target.object_type!=6{return false}
    let mut circles:Vec<_>=s.state.avoid.iter().map(|&(p,_,pos,r,_)|(p,pos,r.to_bits())).collect();
    circles.sort_unstable();
    let buildings=v.snap.s.objects.iter().filter(|u|live(u)&&u.object_type==6).map(|b|(b.pointer_self,raw(b))).collect();
    let key=(target.pointer_self,buildings,v.snap.s.economy_session_id,v.w.ground.revision,circles);
    let path=&mut s.state.path;
    let retry=path.status=="search budget"&&v.f.saturating_sub(path.frame)>=180&&gap(raw(leader),path.start)>=4.;
    let sites=sites(v,target);
    if path.key.as_ref()!=Some(&key)||retry{
        let start=*path.origin.get_or_insert(raw(leader));let route=&mut s.state.route;
        *route=march::Route::default();
        path.status=search(v,leader,&sites,&s.state.avoid,start,route);
        path.frame=v.f;path.start=raw(leader);path.key=Some(key);
    }
    let Some(&end)=s.state.route.path.as_ref().and_then(|r|r.last())else{return false};
    let target=sites.into_iter().min_by_key(|b|gap(end,raw(b)).to_bits()).unwrap_or(target);
    breakout::follow(v,s,team,target,owners,out);true
}
fn waypoint(v:&View,s:&mut Squad,leader:&Object,team:&[&Object])->Pos{
    let path=&mut s.state.path;
    let key=path.obstacle.as_ref().unwrap();
    let route=path.detour.as_mut().unwrap();
    let start=raw(leader);
    let safe=|q|march::direct_to(v,leader,vector(q),None)&&s.state.avoid.iter().all(|&(_,_,p,r,_)|{
        let from=gap(start,p);
        road::nearest(start,q,p)>=r.min(from)-0.01&&(from>=r||gap(q,p)>from)
    });
    if let Some((old,goal))=&path.waypoint{
        if old==key&&team.iter().all(|u|gap(raw(u),*goal)>3.)&&safe(*goal){return *goal}
    }
    if let Some(i)=route.iter().take(48).rposition(|&q|team.iter().any(|u|gap(raw(u),q)<3.)){
        route.drain(..(i+1).min(route.len()-1));
    }
    let goal=route.iter().take(33).rev().copied().find(|&q|safe(q)).unwrap_or(route[0]);
    path.waypoint=Some((key.clone(),goal));goal
}

fn targets<'a>(v:&View<'a>,ctx:&contact::Awareness,lead:&'a Object)->Vec<(f64,&'a Object,Units<'a>)>{
    let mut options=vec![];
    for &t in v.enemy.iter().filter(|o|o.object_type==6){
        if let Some(route)=timing::firing(v,lead,t,&ctx.owners){options.push((route.cost,t,vec![]));}
    }
    for group in &v.snap.troops.list{
        if group.domain!=1{continue}
        let units:Units=group.members.iter().filter_map(|&p|enemy(v,p)).collect();
        if units.iter().any(|o|contact::home(v,group.owner,raw(o))){continue}
        let Some(&lead_target)=units.iter().min_by_key(|t|gap(raw(lead),raw(t)).to_bits())else{continue};
        let Some(route)=timing::firing(v,lead,lead_target,&ctx.owners)else{continue};
        let foes=contact::opponents_near(v,ctx,&[],&units,&contact::Plan::default());
        options.push((route.cost,lead_target,foes));
    }
    options.sort_by_key(|(d,t,_)|(d.to_bits(),t.pointer_self));options
}
fn replacement<'a>(v:&View<'a>,s:&mut Squad,team:&[&'a Object],lead:&'a Object,ctx:&contact::Awareness,retry:bool)->Result<Option<&'a Object>>{
    for (_,t,foes)in targets(v,ctx,lead){
        if if retry{t.pointer_self==s.target||s.state.avoid.iter().any(|a|gap(raw(t),a.2)<a.3)}
           else{tower::blocked(v,s,t.pointer_self,team)}{continue}
        if foes.is_empty()||contact::compare(v,ctx,team,&foes,false,false,None)?.is_some_and(|g|g>=0){
            s.target=t.pointer_self;
            if retry{s.state.path.obstacle=None;}
            return Ok(Some(t))
        }
    }
    Ok(None)
}
impl Director{
    fn parallel<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],target:&'a Object,out:&mut Actions)->bool{
        let s=&mut self.roster.squads[i];
        if matches!(s.state.task,Assignment::Far|Assignment::Direction)||!s.state.avoid.is_empty(){return false}
        let Some(committed)=&mut s.state.commitment else{return false};
        if v.f.saturating_sub(committed.frame)>600{return false}
        let(mut core,mut recruits):(Units,Units)=team.iter().copied().partition(|u|committed.identity.contains(&(u.pointer_self,u.unique_id)));
        if core.len()<3{return false}
        if !recruits.is_empty()&&formation::formed(v,&self.awareness,team,&[target]){
            committed.identity.extend(recruits.iter().map(|u|(u.pointer_self,u.unique_id)));
            core=team.to_vec();recruits.clear();
        }
        let from=origin(&core);let end=vector(raw(target));let dx=end.0-from.0;let dy=end.1-from.1;let length=dx.hypot(dy);
        if length<1024.{return false}
        let mut goals:Vec<_>=core.iter().map(|u|{let(x,y)=vector(raw(u));(x+dx/length*1024.,y+dy/length*1024.)}).collect();
        if !core.iter().zip(&goals).all(|(u,&q)|{
            let cover=Exposure::new(v,u);
            march::direct_to(v,u,q,None)&&cover.to_point(raw(u),q)&&cover.rad_to(raw(u),q)
        }){
            let positions:Vec<_>=core.iter().map(|&u|timing::firing(v,u,target,&self.awareness.owners)).collect();
            let mut costs:Vec<_>=positions.iter().flatten().map(|t|t.cost).filter(|c|c.is_finite()).collect();
            if costs.is_empty(){return false}
            costs.sort_by(f64::total_cmp);let threshold=costs[costs.len()/2]-number_setting(v,"AssemblyRadius",5.);
            for ((g,&u),pos)in goals.iter_mut().zip(&core).zip(&positions){
                *g=vector(raw(u));let Some(pos)=pos else{continue};if pos.cost<threshold{continue}
                let cover=Exposure::new(v,u);let safe=|a,b|cover.segment(a,b)&&cover.rad_segment(a,b);
                let Some(route)=march::detour(v,u,pos.goal,pos.stop,&HashSet::new(),&[],None,2048,pos.cost+4.,safe)else{continue};
                if let Some(q)=route.into_iter().rev().find(|&p|{
                    let len=gap(raw(u),p);len>0.6&&len<=4.5&&march::direct_to(v,u,vector(p),None)&&safe(raw(u),p)
                }){*g=vector(q);}
            }
            if !core.iter().zip(&goals).any(|(u,&q)|d(q,raw(u))>0.6){return false}
        }
        for (u,goal)in core.iter().zip(goals){
            let mut a=Action::direct(Purpose::Advance,Step::toward(u,coordinates(goal),0.,false,0.),0,"T1TANK:advance gathered body");
            if !matches!(a.step,Step::Hold){a.precise=Some((goal,vec![]));}
            a.squad=s.id;out.insert(u.pointer_self,a);
        }
        for u in recruits{
            self.roster.squads[i].rear.insert(u.pointer_self);
            self.reinforce(v,i,u,&core,out);
        }
        true
    }
    pub(super) fn approach<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],out:&mut Actions)->Result<()>{
        let s=&mut self.roster.squads[i];
        if s.state.french{return self.depart(v,i,Some("FRMOV:opening closed"),out)}
        let target=if let Some(t)=enemy(v,s.target).filter(|t|!tower::blocked(v,s,t.pointer_self,team)){t}
            else if let Some(t)=replacement(v,s,team,team[0],&self.awareness,false)?{t}
            else{
                for u in team{out.insert(u.pointer_self,self.watch.guard(v,&self.awareness,u,"T1TANK:no feasible target",false,false));}
                return Ok(())
            };
        if self.parallel(v,i,team,target,out){return Ok(())}
        let from=origin(team);let lead=*team.iter().min_by_key(|u|d(from,raw(u)).to_bits()).unwrap();
        let s=&mut self.roster.squads[i];
        let Some(firing)=timing::firing(v,lead,target,&self.awareness.owners)else{
            s.target=0;
            for u in team{out.insert(u.pointer_self,self.watch.guard(v,&self.awareness,u,"T1TANK:unreachable objective",false,false));}
            return Ok(())
        };
        let mut goal=firing.goal;
        s.state.avoid.retain(|&(p,uid,old,_,expires)|expires>v.f&&enemy(v,p).is_some_and(|t|t.unique_id==uid&&gap(raw(t),old)<4.));
        if far(v,s,team,lead,target,&self.awareness.owners,out){return Ok(())}
        if !s.state.avoid.is_empty(){
            let key=(s.target,road::cell(goal),s.state.avoid.iter().map(|r|r.0).collect());
            let state=&mut s.state.path;
            if state.obstacle.as_ref()!=Some(&key)||v.f.saturating_sub(state.changed)>=180{
                let danger:Vec<_>=s.state.avoid.iter().map(|r|(r.2,r.3)).collect();
                state.detour=march::detour(v,lead,goal,firing.stop,&HashSet::new(),&danger,None,12000,f64::INFINITY,|_,_|true);
                state.obstacle=Some(key);state.changed=v.f;
            }
            if state.detour.is_none(){
                if v.f.saturating_sub(state.changed)>=90{replacement(v,s,team,lead,&self.awareness,true)?;}
                for u in team{out.insert(u.pointer_self,Action::direct(Purpose::Advance,Step::Hold,0,"T1TANK:blocked approach"));}
                return Ok(())
            }
            if !state.detour.as_ref().unwrap().is_empty(){goal=waypoint(v,s,lead,team);}
        }
        for &u in team{
            let mut a=if v.in_range(u,target){clash::engage(v,u,target,&self.awareness.owners,"T1TANK:objective")}
            else{
                let(q,stop)=withdraw::defense_goal(v,u,goal,if goal==firing.goal{firing.stop}else{0.5});
                let step=Step::toward(u,q,stop,false,0.);let ptr=if matches!(step,Step::Hold){0}else{target.pointer_self};
                let mut a=Action::direct(Purpose::Advance,step,ptr,"T1TANK:advance");
                a.limits.objective=Some(goal);a
            };
            a.squad=s.id;out.insert(u.pointer_self,a);
        }
        Ok(())
    }
}

#[cfg(test)]
impl Approach{
    pub(super) fn delay(&mut self,far:bool,frame:u32,dt:u32,at:Pos,dx:i32){
        if !far{self.changed=frame-dt;return}
        self.status="search budget";self.frame=frame-dt;self.start=(at.0+dx,at.1);
    }
    pub(super) fn snapshot(&self)->(&str,&Option<Vec<Pos>>){(self.status,&self.detour)}
}

#[cfg(test)]
#[test]
fn far_replans_after_topology_publication(){
    use crate::brain::{directions::{fixtures::state,tests::replay_setup},topology::Topology};
    use super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup()else{return};
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let terrain=|open:bool,f|NavalMapQuery{version:1,width:75,height:60,frame:f,
        cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
            x,y,land:if open{y<45}else{(19..=23).contains(&y)},water:y>=45,
            land_edges:255,transport_edges:255,..Default::default()
        })).collect(),..Default::default()};
    let input=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],
       "units":[[100,1100,1,"HTNK",1,1408,5248,400,900,5,0,false,false],
                [101,1101,2,"NACNST",1,11648,5248,1000,3000,5,0,false,false]]});
    let mut snapshot=state(&mut w,&input);
    let intel=crate::special::Intel::default();
    for first in [false,true]{
        let mut topology=Topology::new(terrain(!first,0),0);
        let mut squad=Squad{id:1,target:101,members:[100].into_iter().collect(),launched:true,..Default::default()};
        squad.state.task=Assignment::Far;
        let mut planned=0;
        for (i,open) in [first,first,!first,!first,first].into_iter().enumerate(){
            let frame=(i as u32+1)*300;
            let changed=topology.refresh(&game,&mut w,frame,Ok(terrain(open,frame))).unwrap();
            assert_eq!(changed,i%2==0);
            if changed{planned=frame;}
            snapshot.current_frame=frame;
            let snap=fixture(&intel,&w,&snapshot);
            let view=View::build(&snap,&snapshot.houses[0]);
            let u=snap.index[&100];let b=snap.index[&101];
            let mut orders=Actions::new();
            let ok=far(&view,&mut squad,&[u],u,b,&[1],&mut orders);
            assert_eq!(ok,open);
            assert_eq!(squad.state.route.path.is_some(),open);
            assert_eq!(squad.state.path.frame,planned);
            assert_eq!(squad.state.path.origin,Some(raw(u)));
        }
    }
}
