use super::*;
use super::chain::Rect;

type Labels=HashMap<Pos,usize>;
#[derive(Default)]
pub(super) struct Seas{
    pub topology:u64,
    pub water:Labels,
    // Includes dry bridge decks in components that actually contain water.
    // Construction checks below still use only the underlying water cells.
    pub sea_at:Labels,
    connections:std::sync::Mutex<HashMap<(usize,Pos,Pos,u64),bool>>,
    pub open_water:HashSet<Pos>,pub open_order:Vec<Pos>,
    pub land:Labels,
    pub repaired:Labels,
    pub coast:Vec<Vec<Pos>>,
    pub beaches:Vec<HashSet<usize>>,
    pub resources:HashSet<usize>,
}
#[derive(Clone,Debug,PartialEq)]
pub(super) struct Area{
    pub number:usize,pub score:f64,pub linked:bool,pub yards:usize,
    pub enemies:Vec<u32>,pub resources:Vec<usize>,pub bridge:bool,pub island:bool,
}
#[derive(Default)]
pub(super) struct Ranking{
    pub areas:Vec<Area>,
    pub disconnected:bool,
    pub air_islands:HashSet<usize>,
    pub own_value:i32,pub enemy_value:i32,
}
impl Ranking{
    pub fn best(&self)->Option<f64>{self.areas.iter().filter(|a|a.linked).map(|a|a.score).max_by(f64::total_cmp)}
    pub fn select(&self,available:&HashSet<usize>)->Option<usize>{
        self.areas.iter().filter(|a|a.linked&&available.contains(&a.number)).min_by(|a,b|
            a.yards.cmp(&b.yards).then_with(||b.score.total_cmp(&a.score)).then(a.number.cmp(&b.number))).map(|a|a.number)
    }
}
fn labels(input:&BTreeMap<Pos,&NavalTerrainCell>,kind:u8)->(Labels,usize){
    let land=|c:&NavalTerrainCell|c.land&&!c.bridge;
    let valid=|c:&NavalTerrainCell|match kind{0=>c.water||c.bridge,1=>land(c),_=>land(c)||c.bridge};
    let mut result=Labels::new();
    let mut n=0;
    for (&start,c) in input{
        if !valid(c)||result.contains_key(&start){continue}
        let mut work=vec![start];result.insert(start,n);
        while let Some((x,y))=work.pop(){
            let a=input[&(x,y)];
            let mut link=|p:Pos|{if let std::collections::hash_map::Entry::Vacant(e)=result.entry(p){e.insert(n);work.push(p);}};
            for (d,(dx,dy)) in DIR.into_iter().enumerate(){
                let next=(x+dx,y+dy);
                let Some(b)=input.get(&next).filter(|b|valid(b)) else{continue};
                let ok=if kind==0{a.bridge||b.bridge||a.level==b.level}
                else if kind==2&&(a.bridge||b.bridge){
                    let z=|c:&NavalTerrainCell|if c.bridge{c.bridge_level}else{c.level};
                    z(a).abs_diff(z(b))<=1
                }else{a.land_edges&(1<<d)!=0&&b.land_edges&(1<<((d+4)%8))!=0};
                if ok{link(next)}
            }
            if kind!=0&&land(a)&&a.tunnel&&input.get(&(a.tunnel_x,a.tunnel_y)).is_some_and(|b|land(b)){link((a.tunnel_x,a.tunnel_y))}
        }
        n+=1;
    }
    (result,n)
}
fn touched(r:Rect,groups:&Labels)->HashSet<usize>{
    let mut hits:HashSet<_>=r.cells().filter_map(|p|groups.get(&p).copied()).collect();
    if hits.is_empty(){hits.extend(r.grow(1).filter_map(|p|groups.get(&p).copied()))}
    hits
}
fn unit(p:Pos)->Rect{Rect::new(0,Size{w:1,h:1,adj:0,base:false},p)}
impl Seas{
    pub(super) fn ground_link(&self, a: Pos, b: Pos) -> Option<bool> {
        let a = touched(unit(a), &self.repaired);
        let b = touched(unit(b), &self.repaired);
        (!a.is_empty() && !b.is_empty()).then(|| !a.is_disjoint(&b))
    }
    pub fn new(map:&NavalMapQuery)->Self{
        let nodes:BTreeMap<_,_>=map.cells.iter().map(|c|((c.x,c.y),c)).collect();
        let (wet,_)=labels(&nodes,0);
        let (land,_)=labels(&nodes,1);
        let (repaired,_)=labels(&nodes,2);
        let active:std::collections::BTreeSet<_>=nodes.iter().filter(|(_,c)|c.water).map(|(p,_)|wet[p]).collect();
        let ids:HashMap<_,_>=active.into_iter().enumerate().map(|(i,n)|(n,i)).collect();
        let sea_at=wet.into_iter().filter_map(|(p,n)|ids.get(&n).map(|&id|(p,id))).collect::<Labels>();
        let mut water=Labels::new();
        let mut coast=vec![vec![];ids.len()];
        let mut beaches=vec![HashSet::new();ids.len()];
        let mut resources=HashSet::new();
        for (&p,a) in &nodes{
            if a.resource_spawner{resources.extend(touched(unit(p),&land))}
            if !a.water{continue}
            let sid=sea_at[&p];
            water.insert(p,sid);
            let mut edge=false;
            for (d,(dx,dy)) in DIR.into_iter().enumerate(){
                let q=(p.0+dx,p.1+dy);
                let Some(b)=nodes.get(&q)else{continue};
                edge|=!b.water&&!b.bridge;
                if let Some(&i)=land.get(&q){
                    if a.transport_edges&(1<<d)!=0&&b.transport_edges&(1<<((d+4)%8))!=0{beaches[sid].insert(i);}
                }
            }
            if edge{coast[sid].push(p)}
        }
        let open_order=super::point_order::ordered(map.cells.iter().map(|c|(c.x,c.y)).filter(|p|nodes[p].water&&!nodes[p].bridge));
        let open_water=open_order.iter().copied().collect();
        Self{topology:ground::publication(),open_order,open_water,water,land,repaired,coast,beaches,resources,sea_at,connections:Default::default()}
    }
    pub fn air_target(&self,p:Pos,eligible:&HashSet<usize>)->Option<usize>{
        touched(unit(p),&self.land).intersection(eligible).copied().min()
    }
    pub fn sea_for(&self,p:Rect)->Option<usize>{
        let mut counts=BTreeMap::<usize,u32>::new();
        for i in p.cells().filter_map(|c|self.water.get(&c)){*counts.entry(*i).or_default()+=1;}
        counts.into_iter().min_by_key(|&(i,n)|(std::cmp::Reverse(n),i)).map(|s|s.0)
    }
    fn coast_connected(&self,sid:usize,r:Rect,radius:f64)->bool{
        let key=(sid,r.at,(r.right(),r.bottom()),radius.to_bits());
        if let Some(&hit)=self.connections.lock().unwrap().get(&key){return hit}
        let result=self.coast[sid].iter().any(|&p|{
            let (x,y)=r.delta(unit(p));(x*x+y*y) as f64<=radius*radius
        });
        let mut cache=self.connections.lock().unwrap();
        if cache.len()>=8192 && !cache.contains_key(&key){cache.clear()}
        cache.insert(key,result);
        result
    }
    pub fn rank(&self,v:&View)->Ranking{
        let mut score=Ranking::default();
        let table=v.books.cfg.dev.get("SeaScoring");
        let param=|name:&str,default:f64|table.and_then(|rows|rows.iter().find(|r|cell(r,0).trim()==name))
            .and_then(|r|cell(r,1).trim().parse().ok()).unwrap_or(default);
        let radius=param("ConnectionDistance",20.);
        let me=v.h.self_;
        let players:HashSet<_>=v.snap.s.houses.iter().filter(|h|(0..=9).contains(&h.type_array_index)).map(|h|h.self_).collect();
        let enemies:HashSet<_>=v.snap.s.houses.iter().filter(|h|h.self_!=me&&players.contains(&h.self_)&&!h.defeated&&
            (0..24).contains(&h.array_index)&&v.h.allies_mask&(1<<h.array_index)==0).map(|h|h.self_).collect();
        let mut bases=HashMap::<u32,Vec<Rect>>::new();
        let mut plain=HashMap::<u32,HashSet<usize>>::new();
        let mut repaired=plain.clone();
        let mut islands=self.resources.clone();
        let mut occupied=HashSet::new();
        let mut mobile=HashSet::new();
        let mut yards=vec![0;self.coast.len()];
        for o in v.snap.s.objects.iter().filter(|o|live(o)){
            let h=o.pointer_house;
            let ty=o.pointer_technotypeclass;
            let player=players.contains(&h);
            if matches!(o.object_type,6|1)&&v.w.types.get(&ty).is_some_and(|t|t.naval){
                if h==me{score.own_value+=v.w.price(o)}else if enemies.contains(&h){score.enemy_value+=v.w.price(o)}
            }
            let r=if o.object_type==6{
                let r=Rect::new(ty,v.w.size(ty),point(o));
                if v.w.name(o)=="CAOILD"{islands.extend(touched(r,&self.land))}
                if !player{continue}
                occupied.extend(touched(r,&self.land));
                if r.s.base{bases.entry(h).or_default().push(r);}
                if h==me&&v.w.shapes.get(&ty).is_some_and(|m|m.naval){if let Some(i)=self.sea_for(r){yards[i]+=1;}}
                r
            }else if player&&v.w.mcv(v.w.name(o))&&!o.deployed{
                let r=unit(point(o));mobile.extend(touched(r,&self.land));
                if !enemies.contains(&h){continue}
                bases.entry(h).or_default().push(r);r
            }else{continue};
            plain.entry(h).or_default().extend(touched(r,&self.land));
            repaired.entry(h).or_default().extend(touched(r,&self.repaired));
        }
        // A duel may have full terrain but no enemy objects. Use a position
        // only for connectivity. It never owns an island or adds army value.
        let can_rule_out_land = v.snap.duel.is_none_or(|d| {
            let Some(cell) = d.base.filter(|_| enemies.contains(&d.enemy)) else {return false};
            let r = unit(cell);
            let areas = touched(r,&self.repaired);
            let identified = !areas.is_empty();
            repaired.entry(d.enemy).or_default().extend(areas);
            plain.entry(d.enemy).or_default().extend(touched(r,&self.land));
            if d.full_map && identified {bases.entry(d.enemy).or_default().push(r);}
            d.full_map && identified
        });
        islands.retain(|p|!occupied.contains(p));
        score.air_islands=islands.difference(&mobile).copied().collect();
        let linked=|groups:&HashMap<u32,HashSet<usize>>,h:u32|groups.get(&me).zip(groups.get(&h)).is_some_and(|(a,b)|!a.is_disjoint(b));
        let land_enemy=enemies.iter().any(|&h|linked(&repaired,h));
        score.disconnected=can_rule_out_land&&repaired.get(&me).is_some_and(|v|!v.is_empty())&&!enemies.is_empty()&&!land_enemy;
        for sid in 0..self.coast.len(){
            let connected=|h:&u32|!self.coast[sid].is_empty()&&bases.get(h)
                .is_some_and(|buildings|buildings.iter().any(|r|self.coast_connected(sid,*r,radius)));
            let own=connected(&me);
            let mut opponents:Vec<_>=enemies.iter().copied().filter(connected).collect();opponents.sort_unstable();
            let island=own&&!opponents.is_empty()&&!land_enemy;
            let bridge=own&&opponents.iter().any(|&e|linked(&repaired,e)&&!linked(&plain,e));
            let mut resources:Vec<_>=self.beaches[sid].intersection(&islands).copied().collect();resources.sort_unstable();
            let value=param("EnemyPoints",25.)*opponents.len() as f64+
                if own{0.}else{param("DisconnectedPoints",-100.)}+
                if island{param("IslandPoints",100.)}else{0.}+
                if bridge{param("BridgePoints",60.)}else{0.}+
                param("ResourceIslandPoints",10.)*resources.len() as f64;
            score.areas.push(Area{number:sid,score:value,linked:own,yards:yards[sid],enemies:opponents,resources,bridge,island});
        }
        score
    }
}

#[test]
fn map24_coastal_cache_and_yard_choice(){
    let map=NavalMapQuery{version:1,width:30,height:10,cells:(0..30).flat_map(|x|(0..10).map(move|y|{
        let water=(5..25).contains(&x);
        NavalTerrainCell{x,y,water,land:!water,land_edges:255,transport_edges:255,..Default::default()}
    })).collect(),..Default::default()};
    let seas=Seas::new(&map);
    let r=unit((3,4));
    for _ in 0..2{assert!(seas.coast_connected(0,r,2.));}
    assert_eq!(seas.connections.lock().unwrap().len(),1);
    assert!(!seas.coast_connected(0,r,1.));
    assert_eq!(seas.connections.lock().unwrap().len(),2);
    for x in 0..8300{seas.coast_connected(0,unit((x,0)),20.);}
    assert!(seas.connections.lock().unwrap().len()<=8192);
    assert!(seas.coast_connected(0,r,2.));
    let mut map=map;
    for c in &mut map.cells{if c.water&&c.y==5{c.bridge=true}}
    let seas=Seas::new(&map);
    assert!(seas.connections.lock().unwrap().is_empty());assert!(seas.coast_connected(0,r,2.));
    let area=|number,score|Area{number,score,linked:true,yards:0,enemies:vec![],resources:vec![],island:false,bridge:false};
    let both=HashSet::from([0,1]);
    let mut score=Ranking{areas:vec![area(0,100.),area(1,50.)],..Default::default()};
    for (x,y,answer)in [(0,0,0),(1,0,1),(1,1,0),(1,0,1)]{
        score.areas[0].yards=x;score.areas[1].yards=y;
        assert_eq!(score.select(&both),Some(answer));
    }
    assert_eq!(score.select(&HashSet::from([0])),Some(0));
    score.areas[1].linked=false;
    assert_eq!(score.select(&both),Some(0));
    assert_eq!(score.select(&HashSet::from([1])),None);
}
