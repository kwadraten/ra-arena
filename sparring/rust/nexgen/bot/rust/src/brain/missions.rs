use super::*;

// All bindings keep the engine's object identifier as well as the address.
// This includes passengers temporarily removed from the map by the game.
type Id = (u32, u32);
fn id(o: &Object) -> Id {
    (o.pointer_self, o.unique_id)
}
#[derive(Default)]
pub(super) struct Operations {
    pub(super) members:HashSet<Id>,
    pub(super) mutants:HashSet<Id>,
    assigned: HashMap<Id, u32>,
    pub(super) recycler:Option<Id>,
    pub(super) captives: HashMap<Id, u32>,
    // The task owns a reservation until its next update, independently of a combat order.
    pub(super) captive_jobs: HashSet<(u32,Id)>,
    // A reservation describes ownership in an observed frame. Only timed claims
    // can be used for a future-frame query before that frame has been read.
    pub(super) captive_frame:Option<u32>,
}
impl Operations {
    pub(super) fn captive_job(&self,o:&Object)->bool{
        !self.captive_jobs.is_empty()&&self.captive_jobs.contains(&(o.pointer_house,id(o)))
    }
    pub(super) fn claimed(&self, o: &Object, f: u32) -> bool {
        self.recycler==Some(id(o))||self.members.contains(&id(o)) || (self.captive_frame==Some(f)&&self.captive_job(o)) || self.captives.get(&id(o)).is_some_and(|&e|e>=f) ||
            self.assigned.get(&id(o)).is_some_and(|&expiry| expiry >= f)
    }
    pub(super) fn claim_address(&self,ptr:u32)->bool{
        self.assigned.keys().chain(self.captives.keys()).chain(self.members.iter()).any(|k|k.0==ptr)
    }
    pub(super) fn expire(&mut self,f:u32){self.assigned.retain(|_,until|*until>=f);}
    pub(super) fn claim(&mut self, o: &Object, until: u32) {
        self.captives.remove(&id(o));
        self.assigned.insert(id(o), until);
    }
}


impl Brain {
    // The owner is checked before matching a task. Reusing an address
    // does not transfer the old vehicle's assignment to a new one.
    pub(super) fn special_owns(&self,o:&Object)->bool {
        if o.pointer_house!=self.ptr{return false}
        let k=id(o);
        self.operations.members.contains(&k)
            || self.reaction.owns(o)
            || self.operations.mutants.contains(&k)
            || self.operations.recycler==Some(k)
            || self.operations.captives.contains_key(&k)
            || self.operations.captive_job(o)
    }
}
