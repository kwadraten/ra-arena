use super::*;
use crate::brain::units::allies;
use crate::bridge::Marker;

#[derive(Default)]
pub(super) struct Orders{
    pub(super) senders:u32,
    pub(super) rows:Vec<Marker>,
    pub(super) acknowledged:Vec<Marker>,
    pub(super) stale:bool,
    pub(super) serving:bool,
    pub(super) selected:indexmap::IndexMap<Ptr,Visit>,
    ratio:Option<f64>,
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) struct Visit{
    pub issuer:i32,pub serial:u32,pub leader:Ptr,pub goal:Pos,
}
fn participant(h:&House,sender:&House)->bool{
    h.self_!=sender.self_&&!sender.defeated&&(0..8).contains(&sender.array_index)&&allies(h,sender)
}
fn eligible(h:&House)->bool{
    !h.current_player&&!h.is_human_player&&!h.defeated&&!h.is_game_over
}
fn destination(v:&View,u:&Object,goal:Pos)->Option<Pos>{
    let (x,y)=road::cell(goal);
    let i=*v.w.nav.idx.get(&(x,y))? as usize;
    let k=march::domain(v,u);
    if k==3||u.object_type==2{return Some(goal)}
    if !matches!(k,1|2|4){return None}
    if march::allowed(v,(x,y),k){
        if march::allowed(v,point(u),k){
            let mut origin=u.clone();origin.coordinates=Some(ground::xy(goal));
            return march::nearest(v,&origin,[point(u)],f64::INFINITY).map(|_|goal)
        }
        return march::distance(v,u,goal,0.,f64::INFINITY).is_finite().then_some(goal)
    }
    if !v.snap.footprint().contains(&(x,y))||k==1&&!v.w.ground.land[i]||k==2&&!v.w.nav.water[i]{return None}
    for r in 1i32..=5{
        let mut choices=vec![];
        for dx in -r..=r{for dy in -r..=r{
            let edge=(x+dx,y+dy);
            if dx.abs().max(dy.abs())==r&&march::allowed(v,edge,k){choices.push(mid(edge))}
        }}
        choices.sort_by_key(|&p|gap(raw(u),p).to_bits());
        if let Some(p)=choices.into_iter().find(|&p|march::distance(v,u,p,0.,f64::INFINITY).is_finite()){return Some(p)}
    }
    None
}
impl Orders{
    pub(super) fn reset(&mut self,v:&View,owners:&[Ptr],available:&[&Object]){
        let cfg=&v.w.cfg.nx;
        let ratio=if !yes(get(cfg,"AICoordination","Enabled")){0.}else{
            let value=get(cfg,"AICoordination","Ratio");
            if value.trim().is_empty(){1.}else{value.trim().parse::<f64>().ok().filter(|n|(0.0..=1.).contains(n)).unwrap_or(self.ratio.unwrap_or(0.))}
        };
        self.ratio=Some(ratio);
        self.assign(v,owners,available,ratio);
    }
    pub(super) fn assign(&mut self,v:&View,owners:&[Ptr],available:&[&Object],ratio:f64){
        self.stale=false;self.serving=false;self.senders=0;self.rows.clear();self.selected.clear();
        if ratio<=0.||v.snap.marker_frame.is_none(){return}
        let houses=&v.snap.s.houses;
        let peer=|h:&House|owners.contains(&h.self_)&&eligible(h);
        for sender in houses{
            if houses.iter().any(|h|peer(h)&&participant(h,sender)){self.senders|=1u32<<sender.array_index;}
        }
        if self.senders==0{return}
        self.rows.extend(v.snap.markers.iter().copied().filter(|r|(0..8).contains(&r.0)&&self.senders&(1<<r.0)!=0));
        if self.rows.is_empty(){return}
        if v.snap.marker_frame.unwrap().abs_diff(v.f)>90{self.stale=true;return}
        let mut points=HashMap::<Ptr,Vec<Visit>>::new();
        for h in houses.iter().filter(|h|peer(h)){
            for &(issuer,serial,x,y,uid)in self.rows.iter().rev(){
                let Some(sender)=houses.iter().find(|s|s.array_index==issuer&&participant(h,s))else{continue};
                let leader=(uid!=0).then(||v.snap.s.objects.iter().find(|u|u.pointer_house==sender.self_&&u.unique_id==uid&&live(u)&&u.object_type!=6)).flatten();
                let goal=if let Some(u)=leader{raw(u)}else{
                    let (Some(a),Some(b))=(x.checked_mul(256).and_then(|i|i.checked_add(128)),y.checked_mul(256).and_then(|i|i.checked_add(128)))else{continue};
                    (a,b)
                };
                points.entry(h.self_).or_default().push(Visit{issuer,serial,goal,leader:leader.map_or(0,|u|u.pointer_self)});
            }
        }
        let mut pools=indexmap::IndexMap::<Ptr,Vec<(&Object,Visit)>>::new();
        for &u in available{
            let Some(options)=points.get(&u.pointer_house)else{continue};
            if matches!(role(v,u),"NONE"|"MCVMOV")||v.w.mcv(v.w.name(u))||u.transporter!=0{continue}
            if let Some(p)=options.iter().find_map(|&p|destination(v,u,p.goal).map(|goal|Visit{goal,..p})){
                pools.entry(u.pointer_house).or_default().push((u,p));
            }
        }
        for (_,mut pool)in pools{
            let mut remaining=pool.iter().map(|(u,_)|i64::from(v.w.price(u))).sum::<i64>()as f64*ratio;
            if ratio<1.{pool.sort_by_key(|(u,_)|(Reverse(v.w.price(u)),u.unique_id));}
            for (u,visit)in pool{
                let cost=v.w.price(u)as f64;
                if ratio>=1.||cost>0.&&(remaining-cost).abs()<=remaining.abs(){
                    self.selected.insert(u.pointer_self,visit);
                    remaining-=cost;
                }
            }
        }
    }
    pub(super) fn orders<'a>(&self,v:&View<'a>,out:&mut Actions,air:&mut jets::Wings)->Vec<&'a Object>{
        let mut members=vec![];
        for (&p,visit)in &self.selected{
            let Some(&u)=v.snap.index.get(&p)else{continue};
            if role(v,u)=="FTRMOV"{air.coordinate(v,u,visit.goal,out);continue}
            members.push(u);
            let follow=visit.leader!=0;
            let label=if follow{"COORD:follow"}else{"COORD:gather"};
            let stop=if follow{number_setting(v,"FollowDistance",3.)}else{2.};
            let focus=v.snap.index.get(&visit.leader).map_or(0,|o|o.target_object);
            let nearby=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect::<Vec<_>>();
            let target=nearby.iter().copied().find(|t|t.pointer_self==focus)
                .or_else(||contact::best(v,u,&nearby,"",f64::INFINITY,true,true,None));
            let distance=gap(raw(u),visit.goal);
            let order=if let Some(t)=target{
                let mut a=Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,&format!("{label} fire"));a.stationary=true;a
            }else if u.deployed&&distance>stop&&matches!(v.w.name(u),"SCHP"|"DESO"|"E1"|"GGI"){
                let mut a=Action::direct(Purpose::Guard,Step::Hold,0,label);a.limits.toggle=Some(false);a
            }else if distance<=stop.max(0.6){Action::direct(Purpose::Guard,Step::Hold,0,label)}
            else{
                let step=Step::Move{goal:visit.goal,stop,max:0.,exact:false,alternatives:vec![]};
                let mut a=Action::direct(Purpose::Advance,step,0,label);a.limits.attack_move=true;a.limits.marked=true;a
            };
            out.insert(p,order);
        }
        members
    }
}

impl Director{
    pub(in crate::brain) fn preview(&self)->bool{
        self.flags.serving||self.current.as_ref().is_some_and(|turn|turn.provisional)
    }
    pub(in crate::brain) fn check_markers(&mut self,io:&impl Native)->bool{
        self.markers_changed(||io.signals())
    }
    pub(in crate::brain) fn markers_changed(&mut self,read:impl FnOnce()->Option<Vec<Marker>>)->bool{
        let watch=&mut self.flags;
        if !watch.stale&&watch.senders!=0{
            if let Some(rows)=read(){
                watch.stale=!rows.into_iter().filter(|r|(0..8).contains(&r.0)&&watch.senders&(1<<r.0)!=0).eq(watch.rows.iter().copied());
            }
        }
        if watch.stale{self.current=None;watch.serving=false;}
        watch.stale
    }
}

#[cfg(test)]
#[path="coordination_tests.rs"]
pub(in crate::brain) mod tests;
