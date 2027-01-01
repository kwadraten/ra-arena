use super::*;
impl Brain {
    pub(super) fn redundant(&mut self, v: &View, p: &mut Plan) {
        if v.h.current_player||v.h.defeated||!v.w.ore_ready||!yes(get(&v.w.cfg.nx, "SellMechanism", "SellRedundantRefineries"))
            || !self.due(11, 0, v.f)
        {
            return;
        }
        self.timers.insert((11, 0), v.f + 30);
        let refs: Vec<_> = v
            .own
            .iter()
            .filter(|o| {
                matches!(v.w.name(o), "NAREFN" | "GAREFN")
                    && o.unique_id != 0
                    && !matches!(o.current_mission, 18 | 19)
            })
            .collect();
        if refs.len() < 2 || v.snap.ore.is_empty() || !(1..=64).contains(&v.snap.min_ore)
            || v.snap.s.objects.iter().any(|b|b.object_type==6&&live(b)&&
                v.w.specs.get(&b.pointer_technotypeclass).is_none_or(|z|z.w<=0||z.h<=0)) {
            return;
        }
        let nav = &v.w.nav;
        let mut raw: HashMap<_, _> = v
            .snap
            .ore
            .iter()
            .filter_map(|&(x, y, g)| {
                if v.snap.occupied.contains(&(x, y)) {
                    None
                } else {
                    nav.idx.get(&(x, y)).map(|&i| (i, g))
                }
            })
            .collect();
        let mut viable = HashSet::new();
        while let Some((&start, &gem)) = raw.iter().next() {
            let mut connected = gem;
            raw.remove(&start);
            let mut group = vec![start];
            let mut i = 0;
            while i < group.len() {
                let cur = group[i];
                i += 1;
                for &n in &nav.adjacency[cur as usize] {
                    if !nav.adjacency[n as usize].contains(&cur) {
                        continue;
                    }
                    if let Some(g) = raw.remove(&n) {
                        group.push(n);
                        connected |= g
                    }
                }
            }
            if connected || group.len() >= v.snap.min_ore as usize {
                viable.extend(group.iter().map(|&i| nav.cells[i as usize]))
            }
        }
        let mut fields = vec![];
        while let Some(&start) = viable.iter().next() {
            let mut group = vec![start];
            viable.remove(&start);
            let mut i = 0;
            while i < group.len() {
                let (x, y) = group[i];
                i += 1;
                for a in x - 3..=x + 3 {
                    for b in y - 3..=y + 3 {
                        if viable.remove(&(a, b)) {
                            group.push((a, b))
                        }
                    }
                }
            }
            group.sort();
            fields.push(group);
        }
        let mut groups: indexmap::IndexMap<Pos, Vec<(f64, &Object)>> = indexmap::IndexMap::new();
        for &&o in &refs {
            let (x, y) = point(o);
            let door = (x + 3, y + 1);
            let costs = nav.route(door, &v.snap.blocked);
            let best = fields
                .iter()
                .flat_map(|g| g.iter().map(|&q| (nav.at(&costs, q), q, g[0])))
                .filter(|a| a.0.is_finite())
                .min_by(|a, b| a.partial_cmp(b).unwrap());
            if let Some((d, _, field)) = best {
                groups.entry(field).or_default().push((d, o))
            }
        }
        for mut g in groups.into_values() {
            g.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.unique_id.cmp(&b.1.unique_id)));
            for &(_, o) in g.iter().skip(1) {
                if o.first_radio_link != 0 || self.sale_pending.contains_key(&(o.pointer_self,o.unique_id))
                    ||p.orders.iter().any(|q|q.op==5&&q.actor==o.pointer_self)
                    || !self.due(5, o.pointer_self, v.f) {
                    continue;
                }
                p.orders.push(Order {
                    op: 5,
                    seat: self.id,
                    actor: o.pointer_self,
                    kind: 1,
                    x: o.unique_id as _,
                    y: g[0].1.unique_id as _,
                    ..Default::default()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{fixtures::state,tests::replay_setup};
    use serde_json::{Value,from_value,json};
    fn sales(w:&World,s:&GameState,ore:&[(i32,i32,bool)],brain:&mut Brain)->Vec<Order>{
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,w,s,ore,[0;4],2,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut p=Plan::default();
        brain.redundant(&v,&mut p);
        p.orders
    }
    #[test]
    fn sale23_semantics(){
        let Some((mut w,dir))=replay_setup()else{return};
        let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("sale23-input.json")).unwrap()).unwrap();
        let mut failures=BTreeMap::new();let mut count=0;let mut duplicates=0;
        for (i,row)in cases.iter().enumerate(){
            let variant=row["variant"].as_u64().unwrap()as usize;
            let cliff=row["cliff"].as_i64().unwrap()as i32;
            if i%36==0{
                let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
                    x,y,land:y<45,water:y>=45,land_edges:if x==10&&y<cliff{0}else{255},transport_edges:255,..Default::default()
                })).collect(),..Default::default()};
                w.nav=Nav::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
                w.ground=ground::Ground::new(&q,&w.nav);
                w.seas=sea::Seas::new(&q);
            }
            let mut s=state(&mut w,row);
            w.cfg.nx.get_mut("SellMechanism").unwrap().insert("SellRedundantRefineries".into(),if variant==15{"no"}else{"yes"}.into());
            for (k,u)in s.objects.iter_mut().enumerate(){
                u.first_radio_link=row["units"][k][13].as_u64().unwrap()as u32;
                let tp=u.pointer_technotypeclass;
                w.specs.insert(tp,Size{w:4,h:3,base:true,adj:1});
                if variant==13&&k+1==row["units"].as_array().unwrap().len(){w.specs.remove(&tp);}
            }
            let mut ore:Vec<(i32,i32,bool)>=from_value(row["ore"].clone()).unwrap();
            if variant==16{ore.clear();}
            let mut brain=Brain::new(1,1);
            // The original sales fixtures carry an ore-field stamp equal
            // to the current frame. Exercise a failed read before each one.
            w.ore_ready=false;
            assert!(sales(&w,&s,&ore,&mut brain).is_empty());
            w.ore_ready=true;
            let orders=sales(&w,&s,&ore,&mut brain);
            let got=json!(orders.iter().map(|o|[o.actor,o.x as u32,o.y as u32]).collect::<Vec<_>>());
            let expected=&row["expected"];
            if got!=*expected{failures.entry(variant).or_insert((i,got,expected.clone()));}
            count+=expected.as_array().unwrap().len();
            for &q in &orders{brain.sent(q,s.current_frame);}
            s.current_frame+=86;
            for &order in &orders{
                let late=Receipt{order,status:2,frame:99,code:-8,age:1.};
                brain.ack(s.current_frame,&late,&w);
                assert!(brain.sale_pending.contains_key(&(order.actor,order.x as u32)));
                assert!(!brain.sale_pending.contains_key(&(order.actor,order.x as u32+1)));
            }
            duplicates+=sales(&w,&s,&ore,&mut brain).len();
            for &order in &orders{
                brain.ack(s.current_frame,&Receipt{order,status:2,frame:100,code:-8,age:1.},&w);
            }
            s.current_frame+=31;
            assert_eq!(sales(&w,&s,&ore,&mut brain).len(),orders.len());
        }
        eprintln!("{} cases {count} orders duplicate {duplicates} mismatches by variant {failures:?}",cases.len());
        assert!(failures.is_empty()&&duplicates==0);
        assert_eq!((cases.len(),count),(108,57));
    }
}
