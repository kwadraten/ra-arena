use super::*;
use super::super::timing;
use contact::Encounter;
use crate::brain::fire::target_domain;

pub(super) fn engaged(s:&mut Squad,e:Option<Encounter>){
    s.state.encounter=e.is_some();s.state.engaged=e.as_ref().is_some_and(|e|e.engaged);
    s.state.battle=e;
}
pub(super) fn protected(s:&Squad,busy:&HashSet<Ptr>)->bool{
    let mut core=s.members.difference(&s.rear).peekable();
    core.peek().is_some()&&core.all(|p|busy.contains(p))
}
fn enough(team:&[&Object],all:&Members)->bool{ready(team.iter().filter_map(|u|all.get(&u.pointer_self)))}
// Once the fight has been accepted, prefer a legal shot now to moving
// towards a higher armor multiplier. Preserve the special-weapon ranking.
pub(super) fn immediate<'a>(v:&View,u:&Object,foes:&[&'a Object],reserved:Option<&HashMap<Ptr,f64>>)->Option<&'a Object>{
    if !maneuver_enabled(v,"PressAdvantage")||special(v,u){return None}
    let shots:Vec<_>=foes.iter().copied().filter(|t|v.in_range(u,t)&&
        reserved.and_then(|r|r.get(&t.pointer_self)).is_none_or(|&damage|damage<t.health as f64)).collect();
    contact::best(v,u,&shots,"",f64::INFINITY,true,true,reserved)
}
pub(super) fn press(v:&View,team:&[&Object],foes:&[&Object],grade:Option<i32>)->bool{
    if !maneuver_enabled(v,"PressAdvantage")||!grade.is_some_and(|g|g>=1){return false}
    if team.iter().any(|u|!special(v,u)&&foes.iter().any(|t|v.in_range(u,t))){return true}
    if !contact::cohesive(v,team,false){return false}
    let margin=if grade==Some(2){4.}else{2.};
    team.iter().filter(|u|!special(v,u)&&foes.iter().any(|t|{
        let reach=contact::reach(v,u,t,false);
        reach>0.&&gap(raw(u),raw(t))<=reach+margin
    })).take(team.len().div_ceil(2)).count()>=team.len().div_ceil(2)
}
pub(super) fn engage<'a>(v:&View<'a>,u:&'a Object,t:&'a Object,owners:&[Ptr],reason:&str)->Action{
    let fire=timing::firing(v,u,t,owners);
    if !v.in_range(u,t)||fire.as_ref().is_none_or(|p|p.cost>0.6){
        let Some(fire)=fire else{return Action::direct(Purpose::Fire,Step::Hold,0,&format!("{reason}:no firing position"))};
        let (goal,stop)=withdraw::defense_goal(v,u,fire.goal,fire.stop);
        let step=Step::toward(u,goal,stop,false,0.);
        let target=if matches!(step,Step::Hold){0}else{t.pointer_self};
        return Action::direct(Purpose::Fire,step,target,reason)
    }
    Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,reason)
}
impl Director{
    pub(super) fn refresh(&mut self,out:&Actions){
        self.awareness.safety.clear();self.awareness.goals.clear();
        for (&id,a)in out{
            if a.safety{self.awareness.safety.insert(id);}
            if let Step::Move{goal,..}=a.step{self.awareness.goals.insert(id,goal);}
        }
    }
    fn tank_contact<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],all:&Members,out:&mut Actions)->Result<Option<Encounter>>{
        let s=&self.roster.squads[i];
        if team.is_empty()||!active(s)&&!enough(team,all)&&!s.state.engaged||active(s)&&s.state.radiation{return Ok(None)}
        let target=if active(s)&&s.state.route.done.is_empty()&&enemy(v,s.target).is_none_or(|t|!team.iter().any(|u|v.in_range(u,t))){0}else{s.target};
        let forming=s.state.task==Assignment::Direction&&!s.launched&&!s.retreat&&!s.state.released&&(s.state.bypass||!zones(v,team).is_empty());
        self.refresh(out);
        let s=&self.roster.squads[i];
        let event=contact::encounter(v,&self.roster,&self.awareness,team,s.state.battle.clone(),(active(s)||forming).then_some(s),target,&s.rear,None)?;
        let mut encounter=event.encounter;
        let near=event.near;
        let s=&mut self.roster.squads[i];
        s.state.route.done.extend(event.done);
        if let Some(e)=encounter.as_mut().filter(|e|s.state.french&&e.grade!=Some(2)){
            let mut samples=BTreeMap::new();
            for &u in team{samples.insert(v.w.name(u),u);}
            let armed:Vec<_>=near.iter().copied().filter(|t|samples.values().any(|u|formation::weapon(v,t,u).is_some_and(|r|r>0.))).collect();
            if !armed.is_empty(){
                e.fight=false;self.fallback.single(v,team,&armed,&format!("FRMOV:{}:retreat",e.label()),false,out);
                return Ok(encounter)
            }
        }
        let raid=active(s)&&enemy(v,s.target).is_some_and(|t|t.object_type==6&&radius(v,t)==0.&&
            team.iter().any(|u|s.state.route.done.contains(&u.pointer_self)||v.in_range(u,t)));
        let willing=encounter.as_ref().is_none_or(|e|e.fight);
        if raid||willing{
            let armor=contact::armor(v,&self.awareness,s,team);
            if raid&&!armor.is_empty()&&contact::intercepted(v,team,&armor){return Ok(Some(Encounter::overmatched(v,&armor,true)))}
            if willing&&!armor.is_empty(){
                avoid(v,s,&armor,origin(team),12);
                if self.turn(v,i,team,"contact outgunned armor",&armor,false)?{
                    if team.iter().any(|u|armor.iter().any(|t|gap(raw(u),raw(t))<=contact::reach(v,t,u,false)+3.)){
                        self.fallback.single(v,team,&armor,"T1TANK:break armor contact",false,out);
                    }
                    return Ok(None)
                }
                return Ok(Some(Encounter::overmatched(v,&armor,false)))
            }
        }
        let Some(e)=encounter else{return Ok(None)};
        if !e.fight{
            if self.turn(v,i,team,&format!("contact {}",e.label()),&near,false)?{return Ok(None)}
            if !self.propose(v,i,team,&e,&near,all,out)?{
                self.fallback.single(v,team,&near,&format!("T1TANK:{}:retreat",e.label()),false,out);
            }
        }else{
            if !near.is_empty()&&near.iter().all(|t|target_domain(t)==3)&&team.iter().all(|u|near.iter().all(|t|v.eligible(u,t).is_empty())){
                let threats:Vec<_>=near.iter().copied().filter(|t|team.iter().any(|u|!v.eligible(t,u).is_empty())).collect();
                if !threats.is_empty(){
                    let s=&mut self.roster.squads[i];self.awareness.formations.remove(&s.id);s.state.escape=false;
                    if s.state.exit.path.as_ref().is_some_and(|l|l.reason=="T1TANK:formation point under fire"){s.state.exit.path=None;}
                    self.fallback.single(v,team,&threats,"T1TANK:avoid untargetable contact",false,out);
                    return Ok(Some(e))
                }
            }
            self.accept(v,i,team,&e,&near);
            let mut reserved=HashMap::new();
            for &u in team{
                let shot=e.grade.filter(|&g|g>=1).and_then(|_|immediate(v,u,&near,Some(&reserved)))
                    .or_else(||contact::best(v,u,&near,"",f64::INFINITY,false,true,Some(&reserved)));
                let mut a=if let Some(t)=shot{
                    let a=engage(v,u,t,&self.awareness.owners,&format!("T1TANK:{}",e.label()));
                    if v.in_range(u,t){*reserved.entry(t.pointer_self).or_insert(0.)+=contact::salvo(v,u,t);}
                    a
                }else{
                    let closest=near.iter().min_by_key(|t|gap(raw(u),raw(t)).to_bits());
                    Action::direct(Purpose::Fire,Step::Hold,closest.map_or(0,|t|t.pointer_self),"T1TANK:contact without legal target")
                };
                a.squad=self.roster.squads[i].id;out.insert(u.pointer_self,a);
            }
        }
        Ok(Some(e))
    }
    pub(super) fn contacts<'a>(&mut self,v:&View<'a>,all:&Members,out:&mut Actions)->Result<()>{
        self.tank_contacts(v,all,out)?;
        self.protect(v,out)?;
        self.roster.squads.retain(|s|!s.state.released);
        Ok(())
    }
    pub(super) fn tank_contacts<'a>(&mut self,v:&View<'a>,all:&Members,out:&mut Actions)->Result<()>{
        let busy=self.awareness.priority.clone();
        for i in 0..self.roster.squads.len(){
            let s=&self.roster.squads[i];
            if s.home||protected(s,&busy)||body(v,s,&busy).is_empty(){continue}
            if self.continue_regroup(v,i,out){continue}
            let s=&self.roster.squads[i];
            if s.state.task==Assignment::Pressure{
                if s.state.pressure.returning{self.pressure_home(v,i,"finish physical return",out)}
                else{let team=self.members(v,i,&busy,out);if !team.is_empty(){self.pressure_contact(v,i,&team,out)?;}}
                continue
            }
            let team=self.members(v,i,&busy,out);
            let s=&self.roster.squads[i];
            if s.retreat{self.refresh(out);self.depart(v,i,None,out)?;continue}
            if !active(s)&&!enough(&team,all)&&!(s.state.engaged&&!contact::opponents(v,s.state.battle.as_ref()).is_empty()){
                self.depart(v,i,Some("T1TANK:below minimum after combat"),out)?;continue
            }
            let result=self.tank_contact(v,i,&team,all,out)?;
            let s=&mut self.roster.squads[i];
            engaged(s,result);
            if s.state.regroup{continue}
            if let Some(e)=&s.state.battle{
                if e.fight{continue}
                for &p in &e.order{
                    let Some(&t)=v.snap.index.get(&p)else{continue};
                    let hazard=(p,e.targets[&p],raw(t),(number_setting(v,"EncounterRadius",12.)+3.).max(radius(v,t)+5.),v.f+900);
                    s.state.avoid.retain(|o|o.0!=p);s.state.avoid.push(hazard);
                }
                let reason=format!("T1TANK:{}:retreat",e.label());self.depart(v,i,Some(&reason),out)?;
            }else if !active(s)&&!enough(&team,all){self.depart(v,i,Some("T1TANK:below minimum after combat"),out)?;}
        }
        Ok(())
    }
    pub(super) fn command<'a>(&mut self,v:&View<'a>,i:usize,all:&Members,out:&mut Actions)->Result<Advance>{
        let busy=self.awareness.priority.clone();let s=&self.roster.squads[i];
        if protected(s,&busy){return Ok(Advance::Handled)}
        if s.state.task==Assignment::Pressure{self.pressure_issue(v,i,all,out)?;return Ok(Advance::Handled)}
        if s.home||self.continue_regroup(v,i,out){return Ok(Advance::Handled)}
        let mut team=self.members(v,i,&busy,out);let s=&self.roster.squads[i];
        // Units escaping radiation still belong to the wing, but cannot fight locally.
        let waiting=s.state.task==Assignment::Direction&&!self.protection.urgent.is_empty()
            &&team.iter().any(|u|self.protection.urgent.contains_key(&u.pointer_self))&&enough(&team,all);
        team.retain(|o|!out.get(&o.pointer_self).is_some_and(|a|a.safety||s.launched||s.state.engaged));
        if team.is_empty()||s.retreat||s.state.released{return Ok(Advance::Handled)}
        let result=self.tank_contact(v,i,&team,all,out)?;
        let s=&mut self.roster.squads[i];engaged(s,result);
        if s.state.regroup{return Ok(Advance::Handled)}
        if let Some(e)=&s.state.battle{
            if !e.fight{let reason=format!("T1TANK:{}:retreat",e.label());self.depart(v,i,Some(&reason),out)?;}
            return Ok(Advance::Handled)
        }
        if !active(s)&&!enough(&team,all){
            if waiting{
                if !self.stage(v,i,&team,out){
                    for u in &team{
                        out.entry(u.pointer_self).or_insert_with(||Action::direct(Purpose::Guard,Step::Hold,0,"T1TANK:DESO regroup"));
                    }
                }
                return Ok(Advance::Handled)
            }
            self.depart(v,i,Some("T1TANK:below minimum after combat"),out)?;
            return Ok(Advance::Handled)
        }
        let foes:Vec<_>=if s.state.task==Assignment::Field{
            v.enemy.iter().copied().filter(|t|s.state.assigned.contains(&t.pointer_self)||s.state.assigned.is_empty()&&t.pointer_self==s.target).collect()
        }else{vec![]};
        let mut error=None;
        let assembled=if foes.is_empty(){self.launch(v,i,all,team,out,|_|true)}else{
            let ctx=std::mem::take(&mut self.awareness);
            let result=self.launch(v,i,all,team,out,|ids|{
                let body=ids.iter().map(|p|v.snap.index[p]).collect::<Vec<_>>();
                match contact::compare(v,&ctx,&body,&foes,true,false,None){
                    Ok(grade)=>grade.is_some_and(|g|g>=0),Err(e)=>{error=Some(e);false}
                }
            });
            self.awareness=ctx;result
        };
        if let Some(e)=error{return Err(e)}
        if assembled.is_empty(){return Ok(Advance::Handled)}
        match self.advance(v,i,&assembled,out)?{
            Advance::Withdraw=>{self.depart(v,i,Some("T1TANK:no passable direction"),out)?;Ok(Advance::Handled)}
            Advance::Stage if self.stage(v,i,&assembled,out)=>Ok(Advance::Handled),
            Advance::Handled=>Ok(Advance::Handled),
            _=>{self.approach(v,i,&assembled,out)?;Ok(Advance::Handled)}
        }
    }
}
