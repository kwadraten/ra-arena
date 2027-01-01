
// These run independently of the external replay corpus.
#[test]
fn nest_mixed_tiers_fallback_and_real_magnetic_weapon() {
    let (c,mut s)=difficulty_game("nest");
    c.write("spawnmap.ini","[HTNK]\nPrimary=MagneticBeam\n");
    s.houses.truncate(3);
    for h in &mut s.houses {h.allies_mask=14;}
    let mut w=c.world();
    w.bind_lobby(&c.0,&s);
    s.objects=vec![obj(&w,"HTNK",10,41),obj(&w,"HTNK",11,42),obj(&w,"HTNK",12,43),obj(&w,"E2",13,42)];
    assert_ne!(w.behavior("HTNK"),"TELE");
    assert!(fire::magnetic(&w,&s.objects[1]));
    let intel=Default::default();
    for (ready,human,dead,mask,expected) in [
        (false,false,false,14,"T1TANK,3"),(true,false,false,14,"NESTMOV,3"),
        (true,true,false,14,"T1TANK,3"),(true,false,true,14,"T1TANK,3"),
        (true,false,false,4,"T1TANK,3"),(true,false,false,14,"NESTMOV,3")] {
        s.houses[1].allies_mask=mask;
        for j in [0,2]{s.houses[j].is_human_player=human;s.houses[j].defeated=dead;}
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=ready;
        snap.allies.teams=vec![vec![41,42,43]];
        let view=View::build(&snap,&s.houses[1]);
        assert_eq!(directions::assignment(&view,&s.objects[1]),expected);
        assert_eq!(directions::role(&view,&s.objects[3]),"JJ");
        if expected=="NESTMOV,3" {
            let leader=View::team(&snap,&s.houses[0],&[41,42,43]);
            assert_eq!(directions::assignment(&leader,&s.objects[0]),"YURITANK,3");
            for j in [1,2]{assert_eq!(directions::assignment(&leader,&s.objects[j]),expected);}
        }
    }
    policy_books::NativeSnapshot::start(&c.0).unwrap();
    let native=fs::read_to_string(c.0.join("Client/RA2AI/Maneuver.native")).unwrap();
    assert!(native.contains("HTNK=NEST_ONLY\r\n")&&native.contains("TELE=YURITANK\r\n"));
    let hard=fs::read_to_string(c.0.join("Client/RA2AI/Maneuver_Hard.native")).unwrap();
    assert!(hard.contains("HTNK=YURITANK\r\n"));
}

fn difficulty_game(name:&str)->(Case,GameState) {
    let c=Case::new(name,false);
    let src=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    for book in policy_books::BOOKS {
        let file=policy_books::variant(book,"Hard");
        fs::copy(src.join(&file),c.0.join(file)).unwrap();
    }
    c.write("spawn.ini","[Settings]\nSuperweapons=yes\n[HouseHandicaps]\nMulti2=0\nMulti3=1\nMulti4=2\nMulti5=0\nMulti6=99\n");
    let mut s=GameState{current_frame:12,tech_level:10,economy_session_id:10,..Default::default()};
    for seat in 1..=5 {
        s.houses.push(House{array_index:seat,self_:seat as u32+40,faction:"Arabs".into(),type_array_index:6,
            available_money:10000,money:10000,power_output:1000,..Default::default()});
    }
    (c,s)
}
#[test]
fn difficulty_same_country_mixed_lobby_and_role_ownership() {
    let (c,mut s)=difficulty_game("mixed");let mut w=c.world();
    let rows=w.bind_lobby(&c.0,&s);
    assert_eq!(rows.iter().filter(|s|s.starts_with("books h")).count(),4);
    assert!(std::ptr::eq(w.books(41).cfg,w.books(44).cfg));
    assert!(!std::ptr::eq(w.books(41).cfg,w.books(42).cfg));
    let hard=w.books(41);
    assert_ne!(hard.cfg.counter,w.cfg.counter);
    assert!(hard.cfg.counter["Default"].is_empty());
    assert!(hard.cfg.counter["Miners"].is_empty());
    assert_eq!(hard.cfg.counter["Rules"],w.cfg.counter["Rules"]);
    let mut obs=mining::Observations::default();
    let mut x=Facts::default();
    x.vars.extend([("InitialEnemyLandDistance",101.),("OwnAndAlliedLandArmyValue",4000.),
        ("EnemyLandArmyValue",2000.),("EatenFieldsValue",80000.)]);
    for nation in ["Americans","French","British","Germans","Alliance","Arabs","Russians","Africans","Confederation","YuriCountry"]{
        assert!(counters::policies(&hard.cfg.counter,hard.nations,nation,true).is_empty());
        let regular=w.books(42);
        regular.listener.mining.evaluate(nation,&x,&mut obs);
        assert!(obs.target.is_some_and(|n|n>0),"{nation}");
        assert_eq!(hard.listener.mining.evaluate(nation,&x,&mut obs),Some(-1.));
        assert_eq!(obs.target,None);
        assert!(obs.limits.is_empty()&&hard.listener.mining.miners(nation).next().is_none());
    }
    assert_eq!(hard.cfg.unit["Default"].len(),27);
    assert_eq!(hard.cfg.tactical["Default"].len(),67);
    assert_eq!(hard.cfg.defense.len(),11);
    assert_eq!(hard.cfg.special.len(),9);
    assert_eq!(hard.cfg.mode["Default"].len(),4);
    assert_eq!(hard.cfg.dev["Default"].len(),7);
    assert!(hard.cfg.dev["Default"].iter().all(|r|!w.refn(cell(r,1))));
    assert_eq!(hard.listener.unit_rev,1);
    for id in [42,43,45]{
        let b=w.books(id);
        assert_eq!(b.cfg.mode,w.cfg.mode);
        assert_eq!(b.cfg.unit,w.cfg.unit);
        assert_eq!(b.cfg.tactical,w.cfg.tactical);
        assert_eq!(b.cfg.special,w.cfg.special);
        assert_eq!(b.cfg.defense,w.cfg.defense);
        assert_eq!(b.cfg.dev,w.cfg.dev);
    }
    s.objects=vec![obj(&w,"HTNK",10,41),obj(&w,"HTNK",11,42)];
    let intel=crate::special::Intel::default();
    let mut snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
    let mut readers=reload::TaskReaders::new(&w,[41,42].into_iter());
    readers.publish(&mut snap,std::iter::empty::<&Brain>());
    for h in &s.houses[..2]{
        let v=View::build(&snap,h);
        assert_eq!(directions::role(&v,&s.objects[0]),"YURITANK");
        assert_eq!(directions::role(&v,&s.objects[1]),"T1TANK");
        assert_eq!(v.task_settings().contains_key("Default.AssignBrutes"),h.self_==41);
        assert_eq!(v.defenses().contains_key("GTGCAN"),h.self_==41);
    }
}
#[test]
fn first_refinery_depends_on_both_selected_books_and_reload(){
    let (c,s)=difficulty_game("first-refinery");
    let mut w=c.world();
    w.bind_lobby(&c.0,&s);
    let mut reader=reload::HouseBooks::default();
    let check=|world:&World,index:usize,r:&mut reload::HouseBooks|{
        let intel=Default::default();
        let snap=Snap::new(&intel,world,&s,&[],[0,0,0,2],0,vec![]);
        r.omits_refineries(&View::build(&snap,&s.houses[index]))
    };
    assert!(check(&w,0,&mut reader));
    assert!(!check(&w,1,&mut Default::default()));
    // Mixed fallback: either common workbook alone must restore ordinary placement.
    let hard=c.0.join("DevMode_Hard.xlsx");
    let copy=c.0.join("dev.saved");
    fs::rename(&hard,&copy).unwrap();
    w.refresh_combat(&c.0);
    assert!(!check(&w,0,&mut reader));
    fs::rename(&copy,&hard).unwrap();
    w.refresh_combat(&c.0);
    assert!(check(&w,0,&mut reader));
    for name in ["DevMode","ModeSelect"]{
        fs::copy(c.0.join(format!("{name}_Hard.xlsx")),c.0.join(format!("{name}_Normal.xlsx"))).unwrap();
    }
    w.refresh_combat(&c.0);
    assert!(check(&w,1,&mut Default::default()));
    fs::remove_file(c.0.join("ModeSelect_Hard.xlsx")).unwrap();
    w.refresh_combat(&c.0);
    assert!(!check(&w,0,&mut reader));
}
#[test]
fn refinery_policy_uses_orders_not_mentions_and_obeys_country_and_cross_tech(){
    let (c,s)=difficulty_game("column-selection");
    let mut w=c.world();
    let country="Arabs".to_string();
    let modes=|order:&str|vec![vec!["Opening".to_string(),"19".into(),"NotOpeningDone".into(),
        format!("FixedOrder\nOrderRich = NANRCT, NAHAND, GAWEAP\nOrderPoor = {order}")]];
    let row=|id:&str|vec![vec!["refinery".to_string(),id.into(),"1".into()]];
    let skip=|world:&World,mask:u32|{
        let intel=Default::default();
        let snap=Snap::new(&intel,world,&s,&[],[0,0,0,mask],0,vec![]);
        reload::HouseBooks::default().omits_refineries(&View::build(&snap,&s.houses[0]))
    };
    w.cfg.dev.clear();
    w.cfg.mode.clear();
    assert!(!skip(&w,0));
    w.cfg.dev.insert(country.clone(),row("NAWEAP"));
    for order in ["refinery","power, NAREFN","GAREFN","YAREFN"]{
        w.cfg.mode.insert(country.clone(),modes(order));
        assert!(!skip(&w,0),"{order}");
    }
    w.cfg.mode.insert(country.clone(),modes("power, barracks"));
    w.cfg.mode.insert("Nod".into(),modes("refinery"));
    w.cfg.dev.insert("GDI".into(),row("GAREFN"));
    assert!(skip(&w,0));
    assert!(!skip(&w,2));
    w.cfg.dev.insert(country,row("YAREFN"));
    assert!(!skip(&w,0));
}
#[test]
fn difficulty_rich_order_all_ten_countries_and_poor_boundary(){
    let (c,mut s)=difficulty_game("opening");
    let mut w=c.world();w.bind_lobby(&c.0,&s);
    let intel=crate::special::Intel::default();
    for nation in ["Americans","French","British","Germans","Alliance","Arabs","Russians","Africans","Confederation","YuriCountry"]{
        s.houses[0].faction=nation.into();
        let mut b=Brain::new(1,41);
        {
            let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
            assert!(b.active_books.omits_refineries(&View::build(&snap,&s.houses[0])),"{nation}");
        }
        let yard=w.ident.choice(nation,9);
        s.objects=vec![obj(&w,yard,11,41)];
        for (j,reg) in ["NANRCT","NAHAND","GAWEAP"].into_iter().enumerate(){
            let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
            let mut v=View::build(&snap,&s.houses[0]);
            let table=reload::policy_sheet(&v.books.cfg.mode,v.books.nations,nation).unwrap();
            if j==0{
                assert_eq!(economy::fixed_building(&v,cell(&table[1],3),3999).unwrap().reg_id,v.roles()[0]);
                assert_eq!(economy::fixed_building(&v,cell(&table[1],3),4000).unwrap().reg_id,"NANRCT");
            }
            b.apply_mode(&mut v,&mut Plan::default(),&[false;6],0);
            assert!(matches!(b.building_policy,economy::BuildPolicy::Fixed(id) if id==w.ids[reg]),"{nation} {reg}");
            s.objects.push(obj(&w,reg,20+j as u32,41));
        }
        let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
        let mut v=View::build(&snap,&s.houses[0]);
        b.apply_mode(&mut v,&mut Plan::default(),&[false;6],0);
        assert!(b.opened);
        b.apply_mode(&mut v,&mut Plan::default(),&[false;6],1);
        assert!(matches!(b.building_policy,economy::BuildPolicy::Score));
    }
}
#[test]
fn difficulty_optional_books_are_independent_and_preserve_last_good_read(){
    let (c,s)=difficulty_game("edits");
    let mut w=c.world();w.bind_lobby(&c.0,&s);
    fs::remove_file(c.0.join("CounterProduction_Hard.xlsx")).unwrap();
    w.refresh_combat(&c.0);
    assert_eq!(w.books(41).cfg.counter,w.cfg.counter);
    let normal=c.0.join("ModeSelect_Normal.xlsx");
    let hard=c.0.join("ModeSelect_Hard.xlsx");
    fs::copy(&hard,&normal).unwrap();
    fs::copy(c.0.join("UnitScore_Hard.xlsx"),c.0.join("UnitScore_Easy.xlsx")).unwrap();
    fs::copy(c.0.join("CounterProduction.xlsx"),c.0.join("CounterProduction_Hard.xlsx")).unwrap();
    let change=w.refresh_combat(&c.0).unwrap();
    assert!(change.contains("CounterProduction_Hard.xlsx"));
    assert_eq!(w.books(42).cfg.mode,w.books(41).cfg.mode);
    assert_eq!(w.books(42).cfg.dev,w.cfg.dev);
    assert_eq!(w.books(43).cfg.mode,w.cfg.mode);
    assert_eq!(w.books(43).cfg.unit,w.books(41).cfg.unit);
    assert_eq!(w.books(41).cfg.counter,w.cfg.counter);
    c.write("ModeSelect_Hard.xlsx","incomplete zip");
    fs::remove_file(normal).unwrap();
    w.refresh_combat(&c.0);
    assert!(w.books(41).cfg.mode.contains_key("Default"));
    assert_eq!(w.books(42).cfg.mode,w.cfg.mode);
    fs::remove_file(hard).unwrap();
    w.refresh_combat(&c.0);
    assert_eq!(w.books(41).cfg.mode,w.cfg.mode);
    assert_eq!(w.books(41).cfg.dev["Default"].len(),7);
    let mut mirror=policy_books::NativeSnapshot::start(&c.0).unwrap();
    let cache=|name:&str|fs::read_to_string(c.0.join("Client/RA2AI").join(name)).unwrap();
    let hard=cache("Maneuver_Hard.native");
    assert!(hard.contains("[Default]\r\nTELE=YURITANK"));
    let normal=cache("Maneuver_Normal.native");
    assert_eq!(normal,cache("Maneuver.native"));
    assert_eq!(normal,cache("Maneuver_Easy.native"));
    c.write("Maneuver_Hard.xlsx","busy");
    assert!(mirror.refresh(&c.0).is_err());
    assert_eq!(hard,cache("Maneuver_Hard.native"));
    fs::remove_file(c.0.join("Maneuver_Hard.xlsx")).unwrap();
    mirror.refresh(&c.0).unwrap();
    assert_eq!(normal,cache("Maneuver_Hard.native"));
}

#[test]
fn difficulty_rich_budget_and_wait_for_the_right_factory(){
    let (c,mut s)=difficulty_game("reserve");
    let mut w=c.world();w.bind_lobby(&c.0,&s);
    let intel=crate::special::Intel::default();
    // The embedded profile only carries combat data. Restore the five
    // orderable registrations and the defensive building queue for this case.
    for name in ["NANRCT","NAHAND","GAWEAP","YAGGUN","SENGINEER"]{
        let t=w.types.get_mut(&w.ids[name]).unwrap();
        t.build_limit=i32::MAX;
        if name=="YAGGUN"{t.build_category=5;}
    }
    s.houses[0].available_money=4000;
    s.houses[0].money=4000;
    s.objects=vec![obj(&w,"NACNST",11,41)];
    let mut brain=Brain::new(1,41);
    let mut p=Plan::default();
    {
        let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
        let mut v=View::build(&snap,&s.houses[0]);
        brain.apply_mode(&mut v,&mut p,&[false;6],0);
        assert_eq!(v.facts.var("ReservedForOrder"),3500.);
        assert!(!brain.start(&v,w.by("YAGGUN").unwrap(),&mut p));
        assert!(brain.start(&v,w.by("NANRCT").unwrap(),&mut p));
    }
    s.houses[0].economy_telemetry_version=1;
    s.houses[0].cost_multiplier=0.;
    {
        let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
        let mut v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();
        brain.apply_mode(&mut v,&mut plan,&[false;6],0);
        assert_eq!(v.facts.var("ReservedForOrder"),0.);
        assert!(brain.start(&v,w.by("YAGGUN").unwrap(),&mut plan));
    }
    s.houses[0].cost_multiplier=1.;
    s.objects.push(obj(&w,"NANRCT",12,41));
    s.objects.push(obj(&w,"NAHAND",13,41));
    s.houses[0].available_money=2500;
    s.houses[0].money=2500;
    for mission in [-1,18,19,5]{
        s.objects[2].current_mission=mission;
        let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,2],0,vec![]);
        let mut v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();
        brain.apply_mode(&mut v,&mut plan,&[false;6],0);
        assert_eq!(v.facts.var("ReservedForOrder"),2000.);
        assert!(v.unit_eligible(w.by("SENGINEER").unwrap()));
        assert_eq!(brain.start(&v,w.by("SENGINEER").unwrap(),&mut plan),mission==5);
        assert!(brain.start(&v,w.by("GAWEAP").unwrap(),&mut plan));
    }
}
