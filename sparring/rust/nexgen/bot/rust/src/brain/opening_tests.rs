use super::*;
#[test]
fn placement_includes_last_row_and_handles_nonrectangular_bibs(){
    let spec=Foundation::parse(&["B","101","20","4","4","2","1","0","0","0","0","0","test","test","-","-"]).unwrap();
    let zone=spec.zone((20,30),0);
    assert_eq!(zone.len(),16);
    assert!(zone.contains(&(22,32)));
    assert_eq!(spec.zone((20,30),1).len(),36);
    let l=Foundation::parse(&["B","101","20","2","2","0","1","0","0","0","0","0","test","test","0,0;1,0","0,0;1,0;0,1"]).unwrap();
    assert_eq!(l.zone((1,2),0),HashSet::from([(1,2),(2,2),(1,3)]));
    assert_eq!(l.size.adj,0);
}
#[test]
fn no_credit_until_receipt_and_no_completion_on_ack(){
    let mut a=Opening{identity:(23,67),..Default::default()};
    let q=Order{actor:23,heap:67,op:3,..Default::default()};
    let pos=(2,3);
    a.set(pos);
    for f in 1..100 {assert_eq!(a.track(f,mid(pos),5),Step::Deploy);}
    for i in 0..3{
        let f=100+71*i;
        assert_eq!(a.track(f,mid(pos),5),Step::Deploy);
        a.sent(q,f);assert_eq!(a.attempts,i);
        assert_eq!(a.track(f+8,mid(pos),5),Step::Wait);
        a.ack(Order{heap:68,..q},f+9);assert_eq!(a.attempts,i);
        a.ack(q,f+11);assert_eq!(a.attempts,i+1);
        assert_eq!(a.track(f+70,mid(pos),5),Step::Wait);
    }
    assert_eq!(a.track(313,mid(pos),5),Step::Reject);
    a.reject(313);
    assert_eq!(a.bad[&pos],913);assert_eq!(a.retry,343);
    assert_eq!(a.target,None);
}
#[test]
fn retry_stall_and_detour(){
    let mut a=Opening{identity:(1,2),..Default::default()};
    let q=Order{actor:1,heap:2,kind:2,op:7,..Default::default()};
    a.set((60,5));
    assert_eq!(a.track(0,(128,128),5),Step::Move);
    a.sent(q,0);
    for (frame,mission,action) in [(29,5,Step::Wait),(30,5,Step::Move),(59,2,Step::Wait),(60,2,Step::Move),(179,2,Step::Move),(180,2,Step::Reject)]{
        assert_eq!(a.track(frame,(128,128),mission),action);
    }
    a.set((60,5));
    for f in (0..900).step_by(90){
        assert_ne!(a.track(f,(128,128+f as i32*2),2),Step::Reject);
    }
}
#[test]
fn original_mcv_traces(){
    let reference:serde_json::Value=serde_json::from_str(include_str!("valley_opening.json")).unwrap();
    for (seat,scenario) in reference.as_object().unwrap(){
        let mut a=Opening::default();
        let goal=serde_json::from_value(scenario["goal"].clone()).unwrap();
        a.set(goal);
        let mut actions=Vec::new();
        let mut rejected=None;
        let runs:Vec<[i64;7]>=serde_json::from_value(scenario["runs"].clone()).unwrap();
        let id=seat.parse::<i64>().unwrap();
        for row in runs.iter().flat_map(|r|(r[0]..=r[1]).map(move |f|[id,f,r[2],r[3],r[4],r[5],r[6]])){
            a.identity=(row[2] as u32,row[3] as u32);
            let f=row[1] as u32;
            let car=Object{pointer_self:a.identity.0,unique_id:a.identity.1,..Default::default()};
            match a.track(f,(row[4] as i32,row[5] as i32),row[6] as i32){
                Step::Move=>{let q=opening_move(row[0] as i32,&car,goal);a.sent(q,f);
                    actions.push(serde_json::json!([f,"move",q.kind,q.x/256,q.y/256]));}
                Step::Deploy=>{let q=Order{op:3,actor:car.pointer_self,heap:car.unique_id,..Default::default()};a.sent(q,f);a.ack(q,f);
                    actions.push(serde_json::json!([f,"deploy"]));}
                Step::Reject=>{a.reject(f);rejected=Some(f);break;}
                Step::Wait=>{}
            }
        }
        assert_eq!(scenario["reference"],serde_json::json!(actions),"seat {seat}");
        assert_eq!(scenario["rejected_at"],serde_json::json!(rejected),"seat {seat}");
    }
}
