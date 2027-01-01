//! Power for ordinary construction and the independent combat-building queue.
use super::*;
use task_book::Key;

#[derive(Default)]
pub(super) struct Supply{
    pub requested:bool,
    pub supplemental:Option<u32>,
    pub wait:Option<u32>,
    submitted:Option<(u32,u32)>,
    scope:Option<(u64,u32,i32,bool)>,
}
impl Supply{
    pub(super) fn refresh(&mut self,v:&View){
        let key=(v.snap.s.economy_session_id,v.h.self_,v.h.type_array_index,production::all_tech(v));
        if self.scope.is_some_and(|k|key!=k){self.wait=None;self.submitted=None;}
        self.scope=Some(key);
    }
    pub fn ack(&mut self,target:u32,consume:bool){
        if self.submitted.is_some_and(|(t,_)|t==target){
            if consume&&self.wait==self.submitted.map(|(_,selected)|selected){self.wait=None;}
            self.submitted=None;
        }
    }
    pub fn candidate(&mut self,target:u32,chosen:u32){
        if self.wait==Some(chosen){self.submitted=Some((target,chosen));}
    }
}

impl View<'_>{
    pub(super) fn prerequisites(&self,t:&Type)->bool{
        let g=&self.w.groups;
        t.prerequisites.iter().all(|&p|self.snap.s.objects.iter().any(|o|{
            if o.pointer_house!=self.h.self_||o.object_type!=6||o.in_limbo{return false}
            let Some(tc)=self.w.types.get(&o.pointer_technotypeclass)else{return false};
            if p>=0{return tc.array_index==p}
            match p{-1=>&g.power,-2=>&g.factory,-3=>&g.barracks,-4=>&g.radar,-5=>&g.tech,-6=>&g.proc,_=>return false}.contains(&tc.array_index)
        }))
    }
    fn makes(&self,b:&Object,q:usize)->bool{
        let class=match q{0|1=>return self.w.yard(self.w.name(b)),2=>"InfantryType",3|4=>"UnitType",5=>"AircraftType",_=>return false};
        let name=self.w.name(b);let rules=&self.w.cfg.rules;
        get(rules,name,"Factory")==class&&(!matches!(q,3|4)||yes(get(rules,name,"Naval"))==(q==4))
    }
    // A placed factory is eligible for planning before it can accept an
    // order. Wait at submission, so a one-shot request stays pending.
    pub(super) fn factory_busy_building(&self,q:usize)->bool{
        let mut busy=false;
        for b in self.own.iter().filter(|b|b.object_type==6&&b.health>0&&self.makes(b,q)){
            if !matches!(b.current_mission,-1|18|19){return false}
            busy=true;
        }
        busy
    }
    pub(super) fn unit_eligible(&self,t:&Type)->bool{
        if t.tech_level<0{return false}
        let buildings=||self.snap.s.objects.iter().filter(|o|o.pointer_house==self.h.self_&&o.object_type==6&&!o.in_limbo);
        if production::all_tech(self){
            if t.build_limit==0||t.tech_level>self.snap.s.tech_level{return false}
        }else if !self.prerequisites(t){return false}
        let q=queue(t);
        if q<2||!buildings().any(|b|self.makes(b,q)){return false}
        t.build_limit<=0||t.build_limit==i32::MAX||self.snap.s.objects.iter().filter(|o|
            o.health>0&&o.pointer_house==self.h.self_&&self.w.name(o)==t.reg_id).count()<t.build_limit as usize
    }
}

pub(super) fn slot(v:&View)->Option<Key>{
    let s=v.snap.intel;
    if v.h.faction!="YuriCountry"||s.frame.abs_diff(v.f)>150{return None}
    for &(p,n,owner,count,capacity)in &s.reactors{
        if owner!=v.h.array_index||count>=capacity{continue}
        if v.own.iter().any(|b|b.object_type==6&&task_book::id(b)==(p,n)){
            return v.w.by("INIT").filter(|&t|v.unit_eligible(t)).map(|_|(p,n))
        }
    }
    None
}
pub(super) fn shortage(v:&View,t:&Type,development:bool)->bool{
    let p=get(&v.w.cfg.rules,&t.reg_id,"Power").parse::<i32>().unwrap_or(0);
    let supply=if development{v.construction_surplus()}else{v.h.power_output-v.h.power_drain};
    let remaining=supply+p;
    p<0&&(remaining<0||development&&remaining==0)
}
impl Brain{
    pub(super) fn defense_needs_power(&self,v:&View)->bool{
        v.factories.iter().any(|&(_,_,t)|{
            if !defense(t)||!shortage(v,t,false){return false}
            self.defenses.may_place(t,None)
        })
    }
    pub(super) fn supplement(&mut self,v:&View,p:&mut Plan,chosen:Option<&Type>,development:bool)->bool{
        let opening=self.arena_order.is_some()&&matches!(self.building_policy,economy::BuildPolicy::Fixed(_));
        let needs_main=(development||opening)&&chosen.is_some_and(|t|shortage(v,t,development));
        let needs_defense=self.defense_needs_power(v);
        if !needs_main&&!needs_defense{return false}
        if development{self.power.wait=chosen.map(|t|t.pointer_self);}
        self.power.supplemental=None;
        // On the placement frame the object has left limbo, but the house
        // power meter still represents the previous frame. Recheck it before
        // ordering another plant, even for a foreign or modded generator.
        if v.own.iter().any(|o| o.object_type==6 && o.current_mission == -1 &&
            get(&v.w.cfg.rules,v.w.name(o),"Power").parse::<i32>().is_ok_and(|p|p>0)) {
            return true
        }
        if slot(v).is_some(){
            self.power.requested=true;
            return true
        }
        let r=v.roles();let tech=production::all_tech(v);
        let nuclear=v.w.by("NANRCT").filter(|t|
            (tech||side(&v.h.faction)=="Nod"&&v.facts.count(r[5])>0)&&v.legal(t)&&
            (v.h.faction!="YuriCountry"||needs_defense));
        if let Some(t)=nuclear.or_else(||v.w.by(r[0])){
            self.power.supplemental=Some(t.pointer_self);
            self.start(v,t,p);
        }
        true
    }
}
#[cfg(test)]
#[path="power_tests.rs"]
mod tests;
