use super::*;
fn scenario(s:&serde_json::Value, k:&str)->Vec<(u32,i32,i32)>{
    serde_json::from_value(s[k].clone()).unwrap()
}
#[test]
fn captured_python_placement_scenarios(){
    let inputs:Vec<serde_json::Value>=serde_json::from_str(include_str!("chain_scenarios.json")).unwrap();
    assert_eq!(inputs.len(),52);
    for (n,s) in inputs.iter().enumerate(){
        let name=s["name"].as_str().unwrap();
        let specs=serde_json::from_value::<Vec<[i32;4]>>(s["specs"].clone()).unwrap().into_iter().map(|[id,w,h,adj]|(id as u32,Size{w,h,adj,base:true})).collect::<Vec<_>>();
        let decode=|(t,x,y):(u32,i32,i32)|Rect::new(t,specs[t as usize-1].1,(x,y));
        let anchors=scenario(s,"anchors").into_iter().map(decode).collect::<Vec<Rect>>();
        let mut blocked:HashSet<Pos>=serde_json::from_value(s["blocked"].clone()).unwrap();
        blocked.extend(scenario(s,"occupied").into_iter().map(decode).chain(anchors.iter().copied()).flat_map(Rect::cells));
        let grid=serde_json::from_value(s["terrain"].clone()).unwrap();
        let allowed=serde_json::from_value(s["allowed"].clone()).unwrap();
        let forbidden=scenario(s,"forbidden").into_iter().map(|(ty,x,y)|((ty,(x,y)),123)).collect();
        let vec2=|k:&str|serde_json::from_value::<Vec<Pos>>(s[k].clone()).unwrap();
        let req=Options{
            anchors:&anchors,blocked:&blocked,grid:&grid,allowed:Some(&allowed),forbidden:&forbidden,frame:0,specs:&specs,
            future:&serde_json::from_value::<Vec<u32>>(s["future"].clone()).unwrap(),current:s["current"].as_u64().unwrap() as u32,
            roots:&vec2("roots"),goal:s["goal"].as_u64().unwrap() as u32,destinations:&vec2("goals"),
            prefer_short:false,progress:false,budget:serde_json::from_value(s["budget"].clone()).unwrap()
        };
        let preserve=s["validator"]==true;
        if !s["path"].as_array().unwrap().is_empty(){
            for ms in [349,350]{
                TEST_TIME.with(|clock|clock.set(Some((Instant::now(),ms))));
                let timed=plan(req.clone(),|path|!preserve||path.iter().skip(1).all(|p|!p.cells().any(|c|c==(6,0))));
                TEST_TIME.with(|clock|clock.set(None));
                if ms==349{
                    assert_eq!(timed.path,scenario(s,"path").into_iter().map(decode).collect::<Vec<_>>(),"349ms {n} {name}");
                }else{
                    assert_eq!(timed.status,Status::Exhausted,"350ms {n} {name}");
                    assert!(timed.path.is_empty());
                }
            }
        }
        let r=plan(req,|path|!preserve||path.iter().skip(1).all(|p|!p.cells().any(|c|c==(6,0))));
        let status=match r.status{Status::Found=>"found",Status::Unreachable=>"unreachable",Status::Exhausted=>"budget_exhausted",
            Status::NeedsBuilding=>"needs_building",Status::NeedsSmaller=>"needs_smaller"};
        assert_eq!(status,s["expected"],"case {n} {name} {r:?}");
        assert_eq!(r.path,scenario(s,"path").into_iter().map(decode).collect::<Vec<_>>(),"case {n} {name}");
        let mut occupied=blocked.clone();
        for (i,p) in r.path.iter().enumerate(){
            assert!(p.fits(&grid,&occupied));
            assert!(if i==0{anchors.iter().any(|&a|p.adjacent(a))}else{p.adjacent(r.path[i-1])});
            occupied.extend(p.cells());
        }
        if name.contains("real_cliff"){assert!(r.relaxed>0&&r.expanded<100&&r.checked<50000)}
        if name.contains("real_depot"){assert!(r.expanded<10&&r.checked<2000);assert_eq!(r.path.len(),3)}
        if name.contains("real_disconnect"){assert!(r.relaxed>0&&r.checked<10000)}
    }
}
#[test]
fn full_edge_and_spacing_order(){
    let small=Size{w:2,h:2,adj:1,base:true};
    let a=Rect::new(1,small,(0,0));
    let wide=|x|Rect::new(2,Size{w:5,h:3,..small},(x,0));
    assert_eq!(wide(2).distance(a),1);assert_eq!(wide(3).distance(a),2);
    assert!(wide(3).adjacent(a));assert!(!wide(4).adjacent(a));assert!(!wide(1).adjacent(a));
    assert!(!Rect::new(2,Size{adj:0,..small},(3,0)).adjacent(a));
    let rank=|at|Rect::new(2,small,at).preference(a,2);
    for pt in [(2,0),(3,0),(3,3)]{assert!(rank((3,1))<rank(pt));}
}
#[test]
fn reverse_proof_precedes_expansion_limit(){
    let small=Size{w:2,h:2,adj:1,base:true};
    let base=Rect::new(1,small,(0,0));
    let isolated=Rect::new(3,small,(7,0));
    let grid=(0..5).flat_map(|x|(0..5).map(move|y|(x,y))).chain(isolated.cells()).collect();
    let options=Options{anchors:&[base],blocked:&base.cells().collect(),grid:&grid,allowed:None,
        forbidden:&HashMap::new(),frame:0,specs:&[(1,small),(2,small),(3,small)],
        future:&[2],current:2,roots:&[(3,0)],goal:3,destinations:&[isolated.at],
        prefer_short:false,progress:false,budget:[32,24,250000,20000]};
    for (cap,ms,status,expanded,relaxed) in [
        (31,0,Status::Exhausted,31,0),(32,0,Status::Unreachable,32,2),
        (33,0,Status::Unreachable,32,2),(2000,0,Status::Unreachable,32,2),
        (32,349,Status::Unreachable,32,2),(32,350,Status::Exhausted,0,0)
    ]{
        let mut request=options.clone();request.budget[0]=cap;
        TEST_TIME.with(|clock|clock.set(Some((Instant::now(),ms))));
        let result=plan(request,|_|true);
        TEST_TIME.with(|clock|clock.set(None));
        assert_eq!(result.status,status,"{cap} at {ms} ms");
        assert_eq!((result.expanded,result.relaxed),(expanded,relaxed));
        if expanded==32{assert_eq!(result.checked,1282);}
        assert!(result.path.is_empty());
    }
}

#[test]
fn reverse_uses_successor_reach(){
    let s=Size{w:2,h:2,adj:0,base:true};
    let goal=Size{adj:3,..s};
    let p=Rect::new(1,s,(0,0));let g=Rect::new(2,goal,(5,0));
    assert!(!p.adjacent(g)&&g.adjacent(p));
    let options=Options{anchors:&[],blocked:&HashSet::new(),grid:&p.cells().chain(g.cells()).collect(),allowed:None,
        forbidden:&HashMap::new(),frame:0,specs:&[(1,s),(2,goal)],future:&[1],current:1,roots:&[],goal:2,destinations:&[g.at],
        prefer_short:true,progress:true,budget:[2000,24,250000,20000]};
    let search=Search{opt:options,order:[(1,1),(2,2)].into(),sizes:[(1,s),(2,goal)].into(),spent:0,expanded:0,
        until:Instant::now()+Duration::from_millis(350),limits:(2,2),allowed:Default::default(),targets:vec![g],relaxed:None,cut:false};
    assert_eq!(search.relax(&[p].into()).unwrap().unwrap().distances[&p],1);
}

// Captures from both games include the entire map and the oracle's route checks.
// A different proposal must fail even if the eventual first placement agrees.
#[test]
fn paired_realtime_chain_clocks(){
    let Ok(dir)=std::env::var("NX_EVIDENCE") else{return};
    for tag in ["valley-proof","valley-cash-queue8"]{
        for ms in [349,350]{
            let name=format!("{tag}:{ms}");
            let input=std::fs::read(std::path::Path::new(&dir).join("rooms").join(tag).join(format!("p09-paired-budget{ms}.json"))).unwrap();
            let cases:Vec<serde_json::Value>=serde_json::from_slice(&input).unwrap();
            assert_eq!(cases.len(),if ms==349{5}else{1});
            for (n,s) in cases.iter().enumerate(){
                let specs=serde_json::from_value::<Vec<[i32;4]>>(s["specs"].clone()).unwrap().into_iter().map(|[id,w,h,adj]|(id as u32,Size{w,h,adj,base:true})).collect::<Vec<_>>();
                let decode=|(t,x,y):(u32,i32,i32)|Rect::new(t,specs[t as usize-1].1,(x,y));
                let anchors=scenario(s,"anchors").into_iter().map(decode).collect::<Vec<Rect>>();
                let mut blocked:HashSet<Pos>=serde_json::from_value(s["blocked"].clone()).unwrap();
                blocked.extend(scenario(s,"occupied").into_iter().map(decode).chain(anchors.iter().copied()).flat_map(Rect::cells));
                let grid=serde_json::from_value(s["terrain"].clone()).unwrap();
                let allowed=serde_json::from_value(s["allowed"].clone()).unwrap();
                let forbidden=scenario(s,"forbidden").into_iter().map(|(ty,x,y)|((ty,(x,y)),123)).collect();
                let vec2=|k:&str|serde_json::from_value::<Vec<Pos>>(s[k].clone()).unwrap();
                let req=Options{
                    anchors:&anchors,blocked:&blocked,grid:&grid,allowed:Some(&allowed),forbidden:&forbidden,frame:0,specs:&specs,
                    future:&serde_json::from_value::<Vec<u32>>(s["future"].clone()).unwrap(),current:s["current"].as_u64().unwrap() as u32,
                    roots:&vec2("roots"),goal:s["goal"].as_u64().unwrap() as u32,destinations:&vec2("goals"),
                    prefer_short:s["short"]==true,progress:s["progress"]==true,budget:serde_json::from_value(s["budget"].clone()).unwrap()
                };
                let expected=serde_json::from_value::<Vec<(Vec<(u32,i32,i32)>,bool)>>(s["checked_routes"].clone()).unwrap();
                let mut seen=Vec::new();
                TEST_TIME.with(|clock|clock.set(Some((Instant::now(),ms))));
                let r=plan(req,|path|{
                    let route=path.iter().map(|p|(p.ty,p.at.0,p.at.1)).collect::<Vec<_>>();
                    let answer=expected.get(seen.len()).filter(|(q,_)|*q==route).is_some_and(|(_,ok)|*ok);
                    seen.push((route,answer));
                    answer
                });
                TEST_TIME.with(|clock|clock.set(None));
                assert_eq!(seen,expected,"route checks {n} {name}");
                let status=match r.status{Status::Found=>"found",Status::Unreachable=>"unreachable",Status::Exhausted=>"budget_exhausted",
                    Status::NeedsBuilding=>"needs_building",Status::NeedsSmaller=>"needs_smaller"};
                assert_eq!(status,s["expected"],"case {n} {name} {r:?}");
                assert_eq!(r.path,scenario(s,"path").into_iter().map(decode).collect::<Vec<_>>(),"case {n} {name}");
                println!("{name} {n}: {status}, {} placements, {} checked",r.path.len(),seen.len());
            }
        }
    }
}

#[test]
fn packed_origins_keep_holes_boundaries_and_drain_order() {
    let grid: HashSet<_> = (-7..=504)
        .filter(|x| *x != 91)
        .map(|x| (x, 2))
        .chain([(-7, 0), (504, 0)])
        .collect();
    let blocked = HashSet::from([(56, 2), (57, 2), (504, 0)]);
    let mut free = Origins::ground(&grid, &blocked).unwrap();
    let mut remaining: HashSet<_> = grid.difference(&blocked).copied().collect();
    for y in -1..=3 {
        for x in -9..=507 {
            assert_eq!(free.contains((x, y)), remaining.contains(&(x, y)));
        }
    }
    for (y, a, b) in [
        (2, 54, 187),
        (2, 55, 189),
        (-1, -10, 64),
        (0, -7, -7),
        (2, 504, 530),
        (2, -200, 0),
        (2, -8, 504),
        (2, 0, 510),
        (3, -7, 500),
    ] {
        let expected: Vec<_> = (a..=b).filter(|&x| remaining.remove(&(x, y))).collect();
        let mut visited = vec![];
        free.take(y, a, b, |x| visited.push(x));
        assert_eq!(visited, expected);
    }
    assert!(remaining.is_empty());
}
