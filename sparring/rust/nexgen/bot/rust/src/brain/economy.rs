use super::*;
#[path="development.rs"]
mod development;
#[path="prerequisites.rs"]
mod prerequisites;
pub(super) use prerequisites::next_opening;
pub(super) use development::BuildingDraw;
#[derive(Clone,Copy,Default)]
pub(super) enum BuildPolicy{
    #[default]
    None,
    Fixed(u32),
    Score,
    RepairDepot(Option<u32>,u32),
    ExpandDepot(Option<u32>,u32),
}
fn rich_order(policy:&str,initial:i32)->bool{
    let threshold=strategy::parameter(policy,"RichThreshold")
        .map_or(4000.,|s|strategy::mode_number(s).unwrap_or(0.));
    initial as f64>=threshold
}
fn ordered_parts(policy:&str,initial:i32)->impl Iterator<Item=&str>{
    let key=if rich_order(policy,initial){"OrderRich"}else{"OrderPoor"};
    strategy::parameter(policy,key).unwrap_or("").split(',').map(str::trim)
}
fn fixed_role(part:&str)->Option<usize>{
    match part{
        "power"=>Some(0),"barracks"=>Some(1),"refinery"=>Some(2),"war_factory"=>Some(3),_=>None,
    }
}
#[cfg(test)]
pub(super) fn fixed_order(policy:&str,initial:i32,owned:[bool;4])->Option<usize>{
    ordered_parts(policy,initial).filter_map(fixed_role).find(|&i|!owned[i])
}
// Ordinary openings name domestic roles. A sheet can also use exact building
// registrations. No role substitution is made for an explicit ID.
pub(super) fn fixed_building<'a>(v:&View<'a>,policy:&str,initial:i32)->Option<&'a Type>{
    let roles=v.roles();
    ordered_parts(policy,initial).find_map(|part|{
        let reg=fixed_role(part).map_or(part,|i|roles[i]);
        v.w.by(reg).filter(|t|t.r#type==7 && v.facts.count(reg)==0)
    })
}
// When the opening explicitly guarantees an order, other queues can
// spend only the excess. Do not count a placed building or pay twice
// for a factory that has already taken part of its balance.
fn reserve_enabled(v:&View,policy:&str,initial:i32)->bool{
    rich_order(policy,initial)&&strategy::parameter(policy,"ReserveRichOrder").is_some_and(yes)
        &&!(v.h.economy_telemetry_version>=1&&v.h.cost_multiplier==0.)
}
fn debt(v:&View,t:&Type)->i64{
    let cost=v.factories.iter().find(|(_,_,other)|other.pointer_self==t.pointer_self)
        .map_or(t.cost,|(f,_,_)|f.balance);
    i64::from(cost.max(0))
}
pub(super) fn reserve_order(v:&View,policy:&str,initial:i32)->i64{
    if !reserve_enabled(v,policy,initial){return 0}
    let roles=v.roles();
    ordered_parts(policy,initial).filter_map(|part|{
        let reg=fixed_role(part).map_or(part,|i|roles[i]);
        let t=v.w.by(reg).filter(|t|t.r#type==7&&v.facts.count(reg)==0)?;
        Some(debt(v,t))
    }).sum()
}
fn opening_budget(v:&View,plan:&Plan,producing:impl Iterator<Item=u32>,t:&Type)->bool{
    let reserve=v.facts.var("ReservedForOrder") as i64;
    if reserve==0||queue(t)==0{return true}
    let mut debts=[0i64;6];
    for &(f,_,other) in &v.factories{
        debts[queue(other)]=i64::from(f.balance.max(0));
    }
    for other in v.pending().into_iter().chain(producing.chain(
        plan.orders.iter().filter(|o|o.op==1).map(|o|o.target)
    ).filter_map(|p|v.w.types.get(&p))){
        let debt=&mut debts[queue(other)];
        *debt=(*debt).max(i64::from(other.cost.max(0)));
    }
    i64::from(v.h.available_money.max(v.h.money))>=reserve+debts[1..].iter().sum::<i64>()+i64::from(t.cost.max(0))
}
impl<'a> View<'a> {
    pub(super) fn roles(&self) -> [&'a str; 9] {
        let w:&'a World=self.w;
        std::array::from_fn(|i|w.ident.choice(&self.h.faction,i))
    }
    pub(super) fn opened(&self) -> bool {
        self.facts.count(self.roles()[3])>0
    }
    pub(super) fn construction_surplus(&self)->i32{
        // The newly placed domestic plant is visible before the power meter
        // updates. EconomyManager.derive guards this gap for scoring only.
        self.h.power_output.max(self.facts.count(self.roles()[0]).saturating_mul(150))
            .saturating_sub(self.h.power_drain)
    }
    fn permitted(&self, t: &Type) -> bool {
        let h = self.h;
        let n = t.reg_id.as_str();
        if t.tech_level < 0
            || t.tech_level > self.snap.s.tech_level
            || t.cost < 0
            || t.build_limit == 0
            || self.facts.count(n) >= t.build_limit.saturating_abs()
        {
            return false;
        }
        if !yes(get(&self.w.cfg.spawn, "Settings", "Superweapons"))
            && matches!(
                n,
                "GACSPH" | "GAWEAT" | "NAIRON" | "NAMISL" | "YAGNTC" | "YAPPET"
            )
        {
            return false;
        }
        if production::all_tech(self) {
            return true;
        }
        let mask = 1 << h.type_array_index;
        if t.required_houses != -1 && t.required_houses & mask == 0
            || t.forbidden_houses != -1 && t.forbidden_houses & mask != 0
        {
            return false;
        }
        if t.requires_stolen_allied_tech && !h.allied_infiltrated
            || t.requires_stolen_soviet_tech && !h.soviet_infiltrated
            || t.requires_stolen_third_tech && !h.third_infiltrated
        {
            return false;
        }
        true
    }
    pub(super) fn legal(&self,t:&Type)->bool{
        if !self.permitted(t){return false}
        if production::all_tech(self){return true}
        let g = &self.w.groups;
        t.prerequisites.iter().all(|&p| {
            self.own.iter().filter(|o| o.object_type == 6).any(|o| {
                let id = self.w.types[&o.pointer_technotypeclass].array_index;
                prerequisites::matches(g,p,id)
            })
        })
    }
    pub(super) fn populate(&mut self, route: &[f64]) {
        let ranking=self.w.seas.rank(self);
        self.populate_ranked(route, ranking);
    }
    pub(super) fn populate_ranked(&mut self, route: &[f64], mut ranking:sea::Ranking) {
        let w = self.w;
        let h = self.h;
        let roles=self.roles();
        self.air_islands=std::mem::take(&mut ranking.air_islands);
        self.sea_enemies=ranking.areas.iter().filter(|a|a.linked).flat_map(|a|a.enemies.iter().copied()).collect();
        let x = &mut self.facts;
        let mut vals = HashMap::new();
        let mut d = f64::INFINITY;
        for &o in &self.enemy {
            let n = w.name(o);
            let val = w.price(o) as f64;
            let r = dist(point(o), self.home);
            if o.object_type == 6 || w.mcv(n) {
                let here = point(o);
                let sz = w.size(o.pointer_technotypeclass);
                for i in here.0..here.0 + sz.w {
                    for j in here.1..here.1 + sz.h {
                        d = d.min(w.nav.at(route, (i, j)))
                    }
                }
            }
            if o.airborne || o.movement_domain == 3 {
                *vals.entry("EnemyAirValue").or_default() += val;
            }
            if matches!(n, "DISK" | "JUMPJET" | "SCHP") {
                *vals.entry("EnemyMobileAirValue").or_default() += val;
            }
            if matches!(n, "DISK" | "JUMPJET" | "SCHP" | "ZEP") {
                *vals.entry("EnemyMobileAirKirovValue").or_default() += val;
            }
            if w.weapons[&o.pointer_technotypeclass].aa {
                *vals.entry("NearestEnemyAntiAirValue").or_default() += val;
            }
            if r <= 40 * 40 && o.object_type != 6 && !w.miner(n) {
                *vals.entry("NearArmy").or_default() += val;
            }
            if r <= 68 * 68 && o.object_type == 15 {
                *vals.entry("NearbyInfantry").or_default() += val;
            }
            if r <= 20 * 20 && n == "BRUTE" {
                *vals.entry("NearBrutes").or_default() += 1.;
            }
            if r <= 20 * 20
                && matches!(
                    n,
                    "ENGINEER" | "SENGINEER" | "YENGINEER" | "GHOST" | "SPY" | "TANY"
                )
            {
                vals.insert("UnhandledIntruder", 1.);
                vals.insert("UnhandledTheft20", 1.);
            }
        }
        for &o in &self.own {
            let val = w.price(o) as f64;
            if o.object_type != 6 && !w.miner(w.name(o)) && !w.mcv(w.name(o)) {
                *vals.entry("OwnTankValue").or_default() += val;
                if dist(point(o), self.home) < 22 * 22 {
                    *vals.entry("HomeArmy").or_default() += val;
                }
            }
        }
        let y = x.countries.iter().filter(|&&n| n == "YuriCountry").count() as f64;
        let cash = h.available_money.max(h.money)
            - self
                .factories
                .iter()
                .map(|(f, _, _)| f.balance.max(0))
                .sum::<i32>();
        let wet=!w.map_failed && ranking.best().is_some();
        let naval_allies=ranking.areas.iter().filter(|a|a.linked).any(|a|a.enemies.iter().any(|&ptr|
             self.snap.s.houses.iter().any(|e|e.self_==ptr&&side(&e.faction)=="GDI")));
        vals.extend([
            ("EnemyDistance", d),
            ("NoEnemyLandConnection", (!w.map_failed && ranking.disconnected) as u8 as f64),
            ("CashAfterT", cash as f64),
            ("YuriEnemies", y),
            ("YuriEnemyRatio", y / x.countries.len().max(1) as f64),
            ("GameTimeT", self.f as f64 / 1260.),
            ("HighestConnectedSeaScore", ranking.best().unwrap_or(0.)),
            ("HighestSeaScore",ranking.areas.iter().map(|a|a.score).max_by(f64::total_cmp).unwrap_or(0.)),
            ("HasConnectedSea",wet as u8 as f64),
            ("EnemyNavalValue",ranking.enemy_value as f64),
            ("MyNavalValue",ranking.own_value as f64),
        ]);
        for (k, b) in [
            ("EnemyTerrorDrone", x.hostile("DRON") > 0),
            (
                "HasBattleLab",
                x.count(roles[5]) > 0,
            ),
            ("HasCloningVats", x.count("NACLON") > 0),
            (
                "HasRadar",
                x.count(roles[4]) > 0,
            ),

            (
                "EnemyHasInfantryKillers",
                ["DESO", "SNIPE", "VIRUS", "GHOST", "TANY"]
                    .iter()
                    .any(|n| x.hostile(n) > 0),
            ),
            (
                "FrenchOrYuriEnemy",
                y > 0. || x.countries.contains(&"French"),
            ),
            (
                "ConnectedSeaHasAlliedEnemy",
                naval_allies,
            ),
        ] {
            vals.entry(k).or_insert(b as u8 as f64);
        }
        for k in [
            "EnemyNavalValue",
            "MyNavalValue",
            "EnemyAirValue",
            "EnemyMobileAirValue",
            "NearestEnemyAntiAirValue",
            "EnemyMobileAirKirovValue",
            "OwnTankValue",
        ] {
            vals.entry(k).or_default();
        }
        x.vars = vals;
    }
}
impl Brain {
    pub(super) fn bridge_build(&mut self,v:&View,t:&Type,p:&mut Plan,seen:&mut HashSet<u32>)->bool{
        Self::visit_bridge(v,t,seen,&mut |next|self.start(v,next,p))
    }
    // The spending lock must identify the same prerequisite even when
    // the construction queue is occupied and start() cannot submit it.
    pub(super) fn visit_bridge(v:&View,t:&Type,seen:&mut HashSet<u32>,accept:&mut impl FnMut(&Type)->bool)->bool{
        // Do not spend on a prerequisite when the goal itself is banned
        // by the room, faction, technology access or a physical limit.
        if !seen.insert(t.pointer_self) || t.r#type!=7 || !v.permitted(t){return false}
        if v.legal(t){return accept(t)}
        let g=&v.w.groups;
        for &id in &t.prerequisites {
            let fits=|id2:i32|prerequisites::matches(g,id,id2);
            if v.own.iter().any(|o|o.object_type==6&&fits(v.w.types[&o.pointer_technotypeclass].array_index)){continue}
            let mut candidates=v.w.types.values().filter(|x|x.r#type==7&&fits(x.array_index)).collect::<Vec<_>>();
            let domestic=v.roles();
            candidates.sort_by_key(|x|(!domestic.contains(&x.reg_id.as_str()),!v.legal(x),x.array_index));
            for c in candidates{if Self::visit_bridge(v,c,seen,accept){return true}}
        }
        false
    }
    fn production_timer(t:&Type)->u32 {
        // Both construction queues have RTTI 7, even when only one is busy.
        if t.r#type==7 { 14 + queue(t) as u32 } else { t.r#type as u32*2 + t.naval as u32 }
    }

    // Called only for the matching in-flight request. Until then producing
    // owns the queue. The original decision frame cannot submit a second
    // building, even when the rejected type is replaced with another one.
    pub(super) fn building_receipt(&mut self,t:&Type,r:&Receipt,f:u32) {
        let next=r.frame.saturating_add(1);
        self.timers.insert((14,Self::production_timer(t)),next);
        if r.status==1 { return }
        // A free snapshot after a failed order may already be available.
        // Let the normal policy recheck prerequisites, power, and spending.
        if let Some(at)=self.timers.get_mut(&(12,0)) {
            *at=(*at).min(next.max(f));
        }
        // A denied emergency grinder must still allow the fallback sale.
        if self.rescue.funding && t.reg_id=="YAGRND" && r.status==2 && r.code== -5 {
            self.unavailable.insert(t.pointer_self,f.saturating_add(150));
        }
    }

    pub(super) fn start(&mut self, v: &View, t: &Type, p: &mut Plan) -> bool {
        if t.r#type==7 && self.expansion.packing_last(v){return false}
        let tp = t.pointer_self;
        if !self.due(14, Self::production_timer(t), v.f)
            || !self.due(1, tp, v.f)
            || self.unavailable.get(&tp).is_some_and(|&f| f > v.f)
            || if defense(t){!v.buildable(t)}else if t.r#type==7{!v.legal(t)}else{!v.unit_eligible(t)}
        {
            return false;
        }
        let k = queue(t);
        if production::all_tech(v)&&v.factory_busy_building(k){return false}
        if !opening_budget(v,p,self.producing.keys().copied(),t){return false}
        // Some special requests enter here outside submit_units. A type timer
        // is not an acknowledgement. Keep one writer per physical queue even
        // if the game has not yet published the factory or a network order.
        if self.accepted_queue[k]==Some(v.f)
            || self.producing.keys().filter_map(|tp|v.w.types.get(tp)).any(|other|queue(other)==k)
            || self.tasks.partner_reserved(v.w,k)
            || v.pending().into_iter().any(|other|queue(other)==k)
        {
            return false;
        }
        if p.orders
            .iter()
            .any(|q| q.op == 1 && queue(&v.w.types[&q.target]) == k)
        {
            return false;
        }
        p.orders.push(Order::factory(self.id, t, 1));
        true
    }
    pub(super) fn allowed(&self, v: &View, t: &Type) -> bool {
        self.unavailable
            .get(&t.pointer_self)
            .is_none_or(|&f| f <= v.f)
            && v.legal(t)
    }
    fn weighted<'a>(&mut self, mut options: Vec<(f64, &'a Type)>) -> Option<&'a Type> {
        options.retain(|(s, _)| *s > 0. && s.is_finite());
        options.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (best, t) = *options.first()?;
        let sample=self.random();
        if let Some(&(other, b)) = options.get(1) {
            if sample * (other + best) >= best {
                return Some(b);
            }
        }
        Some(t)
    }
    fn construction(&mut self, v: &View, p: &mut Plan) -> [Option<u32>;2] {
        let w=v.w;let x=&v.facts;
        let build=|name:&str|w.by(name).filter(|t|t.r#type==7);
        let mut choice=match self.building_policy{
            BuildPolicy::None|BuildPolicy::RepairDepot(..)|BuildPolicy::ExpandDepot(..)=>return [None;2],
            BuildPolicy::Fixed(ptr)=>w.types.get(&ptr),
            BuildPolicy::Score=>self.power.wait.and_then(|ptr|w.types.get(&ptr)),
        }.filter(|t|t.r#type==7);
        let development=matches!(self.building_policy,BuildPolicy::Score);
        if development && self.power.wait.is_none() && self.needs_mutant_grinder()
            && v.assign_mutants() && x.count("YAGRND")==0 {
            choice=build("YAGRND");
        }
        if choice.is_none() && development{
            choice=self.develop(v);
        }
        let mut estimate=[choice.map(|t|t.pointer_self),None];
        if self.supplement(v,p,choice,development){
            if development && choice.is_some_and(|t|power::shortage(v,t,true)){
                estimate[0]=self.power.supplemental;
            }
            return estimate
        }
        if let Some(t)=choice{
            let waiting=self.power.wait==Some(t.pointer_self);
            if development&&!v.legal(t){
                let mut offered=None;
                let sent=Self::visit_bridge(v,t,&mut HashSet::new(),&mut |next|{
                    offered.get_or_insert(next.pointer_self);
                    self.start(v,next,p)
                });
                if let Some(first)=offered{estimate=[Some(first),Some(t.pointer_self)];}
                if sent{
                    if let Some(q)=p.orders.last(){self.power.candidate(q.target,t.pointer_self);}
                }else if waiting&&offered.is_none(){self.power.wait=None;}
            }else if self.start(v,t,p){
                self.power.candidate(t.pointer_self,t.pointer_self);
            }
        }
        estimate
    }
    pub(super) fn busy_queues(&self, v: &View) -> [bool;6] {
        let mut busy = self.accepted_queue.map(|at|at==Some(v.f));
        for &(_, _, t) in &v.factories {
            busy[queue(t)] = true;
        }
        for t in v.pending().into_iter().chain(self.producing.keys().filter_map(|tp|v.w.types.get(tp))){busy[queue(t)]=true;}
        busy
    }
    pub(super) fn economy(&mut self, v: &mut View, p: &mut Plan) {
        let w = v.w;
        let f = v.f;
        let h = v.h;
        if self.arena_order.is_none() { self.opened |= v.opened(); }
        let mut busy = self.busy_queues(v);
        if !self.due(12, 0, f) && !v.factories.iter().any(|(a, _, _)| a.completed) {
            return;
        }
        self.timers.insert((12, 0), f + 4);
        v.populate(&self.route);
        if v.w.ground.terrain.is_empty(){v.facts.vars.remove("NoEnemyLandConnection");}
        self.cash.predict(v,&self.production,self.expansion.packing_last(v));
        self.mining.update(v);
        self.defense_state(v,p,busy[1]);
        self.fighters.update(v);
        self.initial_cash.get_or_insert(h.money);
        let miners = self.cash.mode_miners(v);
        self.power.requested=false;
        self.power.refresh(v);
        let clearing=self.rescue.waiting&&!self.rescue.funding;
        let intent=self.apply_mode(v,p,&busy,miners);
        // The previous unit pass selected a miner but could only cancel the
        // other queues. A posted refund can put this snapshot back into
        // scoring. Complete that one selection before replacing it, using
        // the current balance and the normal queue and eligibility checks.
        if clearing&&intent==production::Intent::Normal&&matches!(self.building_policy,BuildPolicy::Score)
            &&miners==0&&v.facts.count("CAOILD")==0&&v.facts.var("Refineries")>0.
            && !v.own.iter().any(|o| w.miner(w.name(o)))
            &&!busy.iter().any(|&b|b)&&p.schedule_error.is_none()&&Self::unit_refresh_allowed(v,p){
            let name=v.roles()[6];
            if let Some(t)=w.producible(name).filter(|t|self.selected_recovery_miner(f,name)
                &&queue(t)==3&&h.available_money.max(h.money)>=t.cost){
                if self.start(v,t,p){busy[3]=true;}
            }
        }
        if matches!(self.building_policy,BuildPolicy::Score){self.check_development_wait(v);}
        if self.rescue.waiting{
            self.expire_island(v);
            self.expire_trucks(v,p);
            self.expire_chrono(v,self.rescue.funding||intent==production::Intent::Miners);
            self.cash.keep(self.building_policy,[None;2],busy[0],self.power.wait);
            self.refresh_units(v,intent);
            return;
        }
        for &(factory, obj, t) in &v.factories {
            if !factory.completed {
                continue;
            }
            if t.r#type == 7 {
                if defense(t)&&(power::shortage(v,t,false)||!self.defenses.may_place(t,Some(obj))){continue}
                self.placement(v, t, obj, p);
            } else if self.deliveries.offer(obj) {
                p.orders.push(Order::factory(self.id, t, 4));
            }
        }
        if intent!=production::Intent::Normal{
            self.expire_island(v);
            self.expire_trucks(v,p);
            self.expire_chrono(v,self.rescue.funding||intent==production::Intent::Miners);
            self.cash.keep(self.building_policy,[None;2],busy[0],self.power.wait);
            if Self::unit_refresh_allowed(v,p){
                self.refresh_units(v,intent);
                self.submit_units(v,p,&busy);
            }
            return;
        }
        let base = v
            .own
            .iter()
            .any(|o| w.yard(w.name(o)) && !matches!(o.current_mission, 18 | 19));
        let pack_now=self.expansion.enabled && v.f>=self.expansion.cooldown && !self.expansion.relocating() &&
            !v.own.iter().any(|o|w.mcv(w.name(o)))&&v.facts.var("ConstructionYards")<=1.;
        let base=base && !pack_now && !self.expansion.packing_last(v);
        let estimate=if base && !busy[0] { self.construction(v,p) } else { [None;2] };
        let responding=self.tasks.tasks.values().any(|t|t.action()=="AntiRush" &&
            matches!(t.stage,task_book::Stage::WaitingHarv|task_book::Stage::Active));
        if responding && Self::unit_refresh_allowed(v,p){
            self.refresh_units(v,production::Intent::Normal);
            self.rush_order(v,p);
        }
        if busy[1] || !responding || !self.rush_tower(v,p){self.defense_order(v,p,busy[1]);}
        self.cash.keep(self.building_policy,estimate,busy[0],self.power.wait);
        if Self::unit_refresh_allowed(v,p){
            if !responding{self.refresh_units(v,production::Intent::Normal);}
            self.order_tasks(v,p,&mut busy);
            self.submit_units(v,p,&busy);
        }
        self.redundant(v, p);
    }
}
#[cfg(test)]
#[path="miner_tests.rs"]
mod miner_tests;

#[cfg(test)]
mod building_access_tests{
    use super::*;
    use crate::brain::directions::tests::replay_setup;

    fn room()->GameState{
        GameState{current_frame:30,tech_level:10,houses:vec![House{
            self_:1,array_index:1,type_array_index:6,faction:"Arabs".into(),
            money:10000,available_money:10000,power_output:1000,..Default::default()
        }],..Default::default()}
    }
    #[test]
    fn ordinary_construction_uses_the_same_seat_access_as_defenses(){
        let Some((mut w,_))=replay_setup()else{return};
        let mut s=room();
        let ptr=w.ids["GATECH"];
        let t=w.types.get_mut(&ptr).unwrap();
        t.tech_level=8;t.build_limit=1;t.prerequisites=vec![112];
        t.required_houses= -1;t.forbidden_houses= -1;
        let intel=crate::special::Intel::default();
        for (player,mask,ok) in [(false,0,false),(false,2,true),(true,2,false),(false,4,false)]{
            s.houses[0].current_player=player;
            let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,mask],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut b=Brain::new(1,1);let mut p=Plan::default();
            b.building_policy=BuildPolicy::Fixed(ptr);
            assert_eq!(v.buildable(&w.types[&ptr]),ok);
            assert_eq!(v.legal(&w.types[&ptr]),ok);
            b.construction(&v,&mut p);
            assert_eq!(p.orders.iter().map(|q|(q.op,q.target)).collect::<Vec<_>>(),
                if ok{vec![(1,ptr)]}else{vec![]});
        }
    }

    #[test]
    fn building_policy_never_sends_an_order_for_a_mobile_type(){
        let Some((mut w,_))=replay_setup()else{return};
        let mut s=room();
        for (i,name)in ["NAHAND","NAWEAP"].into_iter().enumerate(){
            s.objects.push(Object{pointer_self:80+i as u32,unique_id:80+i as u32,
                pointer_house:1,pointer_technotypeclass:w.ids[name],object_type:6,
                health:500,on_map:true,..Default::default()});
        }
        let intel=crate::special::Intel::default();
        for (name,building) in [("E1",false),("HTNK",false),("NAYARD",true)]{
            let ptr=w.ids[name];
            let t=w.types.get_mut(&ptr).unwrap();
            t.tech_level=1;t.build_limit=i32::MAX;t.prerequisites.clear();
            t.required_houses= -1;t.forbidden_houses= -1;
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            if !building{assert!(v.unit_eligible(&w.types[&ptr]));}
            let mut b=Brain::new(1,1);let mut p=Plan::default();
            b.building_policy=BuildPolicy::Fixed(ptr);
            assert_eq!(b.construction(&v,&mut p),[building.then_some(ptr),None]);
            assert_eq!(p.orders.iter().map(|q|q.target).collect::<Vec<_>>(),
                if building{vec![ptr]}else{vec![]});
        }
    }
}
