use super::*;

// Per delivery ticket the native protocol only carries the type/category.
// The caller retains the object identity until it consumes the response.
#[derive(Default)]
pub(super) struct Deliveries{
    offered:HashMap<u32,(u32,u32)>,
    emerging:HashSet<(u32,u32)>,
    waiting:HashMap<u32,u32>,
    // Last accepted identity and observed frame for each type. Even a
    // second state read can still show the old completed object on that tick.
    accepted:HashMap<u32,((u32,u32),u32)>,
}
impl Deliveries{
    pub fn offer(&mut self,o:&Object)->bool{
        let ty=o.pointer_technotypeclass;
        if self.waiting.contains_key(&ty){return false}
        self.offered.insert(ty,(o.pointer_self,o.unique_id));
        true
    }
    pub fn sent(&mut self,ty:u32,frame:u32){
        self.waiting.insert(ty,frame);
        if let Some(&key)=self.offered.get(&ty){self.emerging.insert(key);}
    }
    // Product identity spans the gap between the native delivery and the first
    // tactical snapshot. The first observed position may already be outside
    // the building, before the unit has cleared the one-cell exit boundary.
    pub(super) fn emerging(&mut self,v:&View)->HashSet<(u32,u32)>{
        let mut born=HashSet::new();
        self.emerging.retain(|&key|{
            let Some(o)=task_book::lookup(v,key).filter(|o|o.pointer_house==v.h.self_)else{return false};
            if live(o){born.insert(key);false}
            else{v.factories.iter().any(|(_,a,_)|task_book::id(a)==key)}
        });
        born
    }
    pub fn reply(&mut self,ty:u32,frame:u32,now:u32,ok:bool){
        if ok && self.waiting.get(&ty)==Some(&frame){
            if let Some(&id)=self.offered.get(&ty){self.accepted.insert(ty,(id,now));}
        }
        self.completed(ty,frame);
    }
    pub fn completed(&mut self,ty:u32,frame:u32){
        if self.waiting.get(&ty)==Some(&frame){
            self.waiting.remove(&ty);self.offered.remove(&ty);
        }
    }
}
impl Brain{
    pub fn confirm_product(&self,s:&GameState,ty:u32)->bool{
        if self.deliveries.waiting.contains_key(&ty){return false}
        let Some(&(ptr,uid))=self.deliveries.offered.get(&ty)else{return false};
        if self.deliveries.accepted.get(&ty).is_some_and(|&(id,at)|id==(ptr,uid)&&s.current_frame<=at){return false}
        s.factories.iter().any(|fac|fac.owner==self.ptr&&fac.completed&&fac.object==ptr)
        &&s.objects.iter().any(|o|o.pointer_self==ptr&&o.unique_id==uid&&o.pointer_house==self.ptr&&o.pointer_technotypeclass==ty)
    }
}
#[test]
fn duplicate_after_20_frames_and_delayed_ack(){
    let mut b=Brain::new(3,100);
    let mut state=GameState{objects:vec![Object{pointer_self:11,unique_id:42,pointer_technotypeclass:99,pointer_house:100,..Default::default()}],
        factories:vec![Factory{owner:100,object:11,completed:true,..Default::default()}],..Default::default()};
    let q=Order{op:4,seat:3,target:99,..Default::default()};
    assert!(b.deliveries.offer(&state.objects[0]));
    assert!(b.confirm_product(&state,99));
    b.sent(q,5344);
    assert!(!b.deliveries.offer(&state.objects[0]));
    assert!(!b.confirm_product(&state,99));
    b.deliveries.completed(99,5343);
    assert!(!b.deliveries.offer(&state.objects[0]));
    b.deliveries.completed(99,5344);
    assert!(b.deliveries.offer(&state.objects[0]));
    assert!(b.confirm_product(&state,99));
    state.objects[0].unique_id+=1;
    assert!(!b.confirm_product(&state,99));
    assert!(b.deliveries.offer(&state.objects[0]));
    state.factories[0].completed=false;
    assert!(!b.confirm_product(&state,99));
    state.factories[0].completed=true;state.factories[0].owner=101;
    assert!(!b.confirm_product(&state,99));
}

#[cfg(test)]
#[test]
fn same_delivery_is_not_replayed_on_the_receipt_snapshot(){
    use prost::Message;
    let Some(path)=std::env::var_os("NX_EVIDENCE")else{return};
    let d=Path::new(&path).join("rooms/lan23-soviet39rev3");
    for (sent,ack,uid) in [(797,803,1073272),(870,876,1073273)]{
        let mut s=GameState::decode(&*std::fs::read(d.join(format!("product{ack}.pb"))).unwrap()).unwrap();
        let i=s.objects.iter().position(|o|o.unique_id==uid).unwrap();
        let u=&s.objects[i];let ty=u.pointer_technotypeclass;
        let mut b=Brain::new(2,u.pointer_house);
        assert!(b.deliveries.offer(u)&&b.confirm_product(&s,ty));
        b.deliveries.sent(ty,sent);
        b.deliveries.reply(ty,sent-1,ack,true);
        assert!(!b.deliveries.offer(u));
        b.deliveries.reply(ty,sent,ack,false);
        assert!(b.deliveries.offer(u)&&b.confirm_product(&s,ty));
        b.deliveries.sent(ty,sent);
        b.deliveries.reply(ty,sent,ack,true);
        assert!(b.deliveries.offer(u));
        assert!(!b.confirm_product(&s,ty));
        s.current_frame+=1;
        assert!(b.confirm_product(&s,ty),"a fresh view may retry a genuinely blocked exit");
        s.current_frame-=1;
        s.objects[i].unique_id+=1;
        assert!(!b.confirm_product(&s,ty));
        assert!(b.deliveries.offer(&s.objects[i])&&b.confirm_product(&s,ty),"same-type replacement in a reused slot");
    }
}
