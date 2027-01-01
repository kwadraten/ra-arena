use super::*;
use withdraw::{coordinates,vector,forward,shift,length};

#[derive(Default)]
struct Trail{uid:u32,owner:Ptr,pos:Pos,progress:u32,failed:HashMap<Pos,u32>,goal:Option<Vector>}
#[derive(Default)]
pub(super) struct Screen{
    pub(super) aa:HashSet<Ptr>,state:HashMap<Ptr,Trail>,saved:HashMap<Ptr,(u32,i64,Vector)>,
    pub(super) reserve:HashMap<Ptr,i64>,
    assigned:HashMap<Ptr,u32>,
}
impl Screen{
    // The combat roster contains tanks only. Bind escort assignments to
    // the previous unit identity before formation or screen selection.
    pub(super) fn refresh_identities(&mut self,v:&View,owners:&[Ptr],excluded:&HashSet<Ptr>,followers:&mut HashMap<Ptr,u32>){
        let current=|p:&Ptr,uid:u32|v.snap.index.get(p).is_some_and(|u|
            live(u)&&u.object_type!=6&&u.unique_id==uid&&owners.contains(&u.pointer_house));
        self.assigned.retain(|p,uid|current(p,*uid));
        followers.retain(|p,_|self.assigned.contains_key(p));
        self.reserve.retain(|p,_|self.assigned.contains_key(p));
        self.aa.retain(|p|self.assigned.contains_key(p));
        // Temporary exclusion forgets the screen position, not the squad.
        self.saved.retain(|p,t|!excluded.contains(p)&&current(p,t.0));
        self.state.retain(|p,t|!excluded.contains(p)&&current(p,t.uid));
    }
    pub(super) fn forget(&mut self,p:Ptr){self.saved.remove(&p);}
    pub(super) fn assign(&mut self,v:&View,units:&[&Object],goals:&HashMap<(Ptr,String),i32>){
        let mut lists=BTreeMap::<(Ptr,String),Vec<Ptr>>::new();
        for &o in units{
            if role(v,o)=="COUNTER_AA"{lists.entry((o.pointer_house,v.w.name(o).to_owned())).or_default().push(o.pointer_self);}
        }
        let mut picked=HashSet::new();
        for (k,mut ids)in lists{
            ids.sort_by_key(|&p|(!self.aa.contains(&p),p));
            picked.extend(ids.into_iter().take(goals.get(&k).copied().unwrap_or(0).max(0)as usize));
        }
        for &p in &picked{
            if let Some(u)=v.snap.index.get(&p){self.assigned.insert(p,u.unique_id);}
        }
        self.aa=picked;
    }
    pub(super) fn task<'a>(&self,v:&View<'a>,u:&Object)->&'a str{
        match role(v,u){"COUNTER_AA"=>if self.aa.contains(&u.pointer_self){"MEIQIU1"}else{"MEIQIU2"},r=>r}
    }
    fn track(&mut self,v:&View,u:&Object)->&mut Trail{
        let t=self.state.entry(u.pointer_self).or_default();
        let a=raw(u);let f=v.f;
        if t.uid!=u.unique_id||t.owner!=u.pointer_house{
            *t=Trail{uid:u.unique_id,owner:u.pointer_house,pos:a,progress:f,..Default::default()};
        }
        t.failed.retain(|_,old|f.saturating_sub(*old)<180);
        if gap(a,t.pos)>=0.25{t.pos=a;t.progress=f}
        else if let Some(q)=t.goal.filter(|&g|d(g,a)>1.&&f.saturating_sub(t.progress)>=180){
            t.failed.insert(cell(q),f);t.progress=f;
        }
        t
    }
}
fn cell(p:Vector)->Pos{road::cell(coordinates(p))}
pub(super) fn nearest(a:Pos,b:Vector,p:Pos)->f64{
    let (x,y)=(b.0-a.0 as f64,b.1-a.1 as f64);
    let (dx,dy)=((p.0-a.0) as f64,(p.1-a.1) as f64);let length=x*x+y*y;
    let t=if length>0.{((dx*x+dy*y)/length).clamp(0.,1.)}else{0.};
    (dx-x*t).hypot(dy-y*t)/256.
}
#[derive(Default)]
struct Trees{buckets:HashMap<Pos,Vec<Pos>>}
impl Trees{
    fn new(v:&View)->Self{
        let mut idx=Self::default();
        for q in &v.w.tree_objects{idx.buckets.entry((q.x.div_euclid(1024),q.y.div_euclid(1024))).or_default().push((q.x,q.y));}
        idx
    }
    fn safe(&self,u:&Object,a:Pos,b:Vector)->bool{
        if self.buckets.is_empty(){return true}
        let margin=1.1*256.;
        let span=|n:i32,m:f64|(((n as f64).min(m)-margin)/1024.).floor()as i32..=(((n as f64).max(m)+margin)/1024.).floor()as i32;
        for i in span(a.0,b.0){for j in span(a.1,b.1){
            for &p in self.buckets.get(&(i,j)).into_iter().flatten(){
                #[cfg(test)] EDGE_WORK.set(EDGE_WORK.get()+1);
                let from=gap(a,p);
                if from<1.1{if gap(raw(u),p)>=1.1||d(b,p)<from+0.01{return false}}
                else if nearest(a,b,p)<1.1{return false}
            }
        }}
        true
    }
    fn clear(&self,b:Vector)->bool{
        let (x,y)=coordinates(b);let i=x.div_euclid(1024);let j=y.div_euclid(1024);
        for x in i-1..=i+1{for y in j-1..=j+1{
            if self.buckets.get(&(x,y)).is_some_and(|qs|qs.iter().any(|&p|d(b,p)<1.1)){return false}
        }}
        true
    }
}
#[cfg(test)]
thread_local! {
    static EDGE_WORK:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
    static SEARCH_WORK:std::cell::Cell<(usize,usize)>=const {std::cell::Cell::new((0,0))};
}

#[cfg(test)]
pub(in crate::brain) fn original_fixture(row:&serde_json::Value)->serde_json::Value{
    use serde_json::json;
    let units:Vec<_>=row["objects"].as_array().unwrap().iter().map(|u|{
        let at=|i:usize|u[i].as_f64().unwrap()as i32;
        json!([u[0],u[1],u[2],u[3],1,at(5),at(6),u[7],u[8],u[9],0,false,false])
    }).collect();
    json!({"frame":row["frame"],"houses":[[1,1,false,0],[2,2,false,0]],"units":units})
}

#[cfg(test)]
mod dog26 {
    use super::*;
    use crate::brain::directions::{campaign::coordination::tests::{map,state},tests::replay_setup};
    use serde_json::{Value,json};
    fn dec<T:serde::de::DeserializeOwned>(v:&Value)->T{serde_json::from_value(v.clone()).unwrap()}
    #[test]
    fn dog26_tracking_obstacles_and_parked() {
        let Some((mut w,dir))=replay_setup()else{return};
        let input:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("dog26-more.json")).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":10,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],
            "units":[[100,1301,1,"ADOG",1,2176,2944,100,200,5,0,false,false]]}));
        let mut dog=s.objects.iter().find(|o|o.pointer_self==100).unwrap().clone();
        let mut outcomes=vec![];
        let mut errors=vec![];
        for (i,series) in input["traces"].as_array().unwrap().iter().enumerate(){
            let mut d=Director::default();
            for row in series.as_array().unwrap(){
                s.current_frame=dec(&row[0]);
                dog.unique_id=dec(&row[1]);dog.pointer_house=dec(&row[2]);dog.coordinates=Some(ground::xy(dec(&row[3])));
                let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                let v=View::build(&snap,&s.houses[0]);
                d.escorts.track(&v,&dog);
                d.escorts.saved.insert(100,(dog.unique_id,9,(2412.,4968.)));
                if row[4].as_str().is_some_and(|r|r.starts_with("DOGTANK:screen")) && !row[5].is_null(){
                    d.rejected_escort(&v,&dog,dec(&row[5]));
                }
                let trail=d.escorts.state.get_mut(&100).unwrap();
                let failures=trail.failed.iter().map(|(&k,&v)|(k,v)).collect::<BTreeMap<_,_>>();
                let got=json!([trail.progress,trail.pos,failures.into_iter().collect::<Vec<_>>(),d.escorts.saved.contains_key(&100)]);
                if got!=json!([row[7],row[8],row[9],row[10]]){errors.push(json!(["trail",i,row,got]));}
                trail.goal=Some(dec(&row[6]));
                outcomes.push(got);
            }
        }
        eprintln!("dog trails {} errors {}",outcomes.len(),errors.len());
        let mut trees=0;
        for row in input["trees"].as_array().unwrap(){
            let points:Vec<Pos>=dec(&row[3]);
            w.tree_objects=points.into_iter().enumerate().map(|(j,(x,y))|ManeuverTree{x,y,pointer:j as u32+1,unique_id:j as u32+301,..Default::default()}).collect();
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let index=Trees::new(&v);
            for t in row[4].as_array().unwrap(){
                dog.coordinates=Some(ground::xy(dec(&t[0])));
                let b=dec(&t[2]);
                let got=json!([index.safe(&dog,dec(&t[1]),b),index.clear(b)]);
                if got!=json!([t[3],t[4]]){errors.push(json!(["trees",row[0],t,got]));}
                outcomes.push(got);trees+=1;
            }
        }
        eprintln!("{trees} tree edges, cumulative errors {}",errors.len());
        let mut parking=0;
        for item in input["parked"].as_array().unwrap(){
            let points:Vec<Pos>=dec(&item[0]);
            let parked=Parked::new(&points);
            for row in item[1].as_array().unwrap(){
                let start:Pos=dec(&row[0]);let end:Vector=dec(&row[1]);
                let bounds=parked.bounds(start,end);
                let count=points.iter().filter(|&&p|bounds.is_none_or(|r|r.includes(vector(p)))).count();
                assert_eq!(count,dec::<usize>(&row[3]));
                let got=parked.clear(start,end);
                if row[2]!=got{errors.push(json!(["parked",points.len(),row,got]));}
                outcomes.push(json!(got));parking+=1;
            }
        }
        eprintln!("{parking} parked segments, cumulative errors {} {:?}",errors.len(),errors.first());
        if let Some(p)=std::env::var_os("NX_DOG26_RESULTS"){
            std::fs::write(p,serde_json::to_vec(&json!({"outcomes":outcomes,"errors":errors})).unwrap()).unwrap();
        }
        assert_eq!(outcomes.len(),24000);
        assert!(errors.is_empty());
    }

    fn pos(v:&Value)->Pos {
        (v[0].as_f64().unwrap() as i32,v[1].as_f64().unwrap() as i32)
    }

    #[test]
    fn dog26_original_reserve_and_forest(){
        let Some((mut w,dir))=replay_setup()else{return};
        let scenarios:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("dog26-original.json")).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        map(&mut w,false);
        for id in [589,590,591,592,593,594,719,720,721] {
            let row=&scenarios[&id.to_string()];
            let mut s=state(&mut w,&original_fixture(row));
            let mut points:Vec<_>=row["trees"].as_array().unwrap().iter().map(pos).collect();
            if id==720{points=[(22,17),(28,20),(31,23),(35,20)].map(|(x,y)|(x*256+128,y*256+128)).to_vec();}
            w.tree_objects=points.iter().enumerate().map(|(j,&(x,y))|ManeuverTree{x,y,pointer:400+j as u32,unique_id:3040+j as u32,..Default::default()}).collect();
            let mut planner=Director::default();
            let mut actions=Actions::new();
            actions.insert(100,Action::direct(Purpose::Advance,Step::Move{goal:(10368,5248),stop:0.,max:0.,exact:false,alternatives:vec![]},0,"T1TANK:defend invasion"));
            let mut got=vec![];
            let calls=row["calls"].as_array().unwrap();
            EDGE_WORK.set(0);SEARCH_WORK.set((0,0));
            for r in calls{
                let p:Ptr=dec(&r[1]);
                s.current_frame=dec(&r[0]);
                s.objects.iter_mut().find(|o|o.pointer_self==p).unwrap().coordinates=Some(ground::xy(pos(&r[2])));
                let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                let v=View::build(&snap,&s.houses[0]);
                let tank=snap.index[&100];let dog=snap.index[&p];
                let wing=Wing{id:-100,slot:None,team:vec![tank],center:vector(raw(tank)),foe:v.enemy.first().copied()};
                let routes=Routes{trees:Trees::new(&v),friends:interrupt::friendly(&v),wings:vec![wing],danger:vec![]};
                actions.shift_remove(&p);
                let q=if matches!(id,592|721){
                    let t=planner.escorts.track(&v,dog);
                    if id==592{t.failed.insert((27,20),v.f);}
                    screen_goal(&v,dog,t,dec(&r[3]),tank,(1.,0.),&routes.trees,&routes.friends,&actions)
                }else{
                    planner.follow(&v,dog,"DOGTANK",&routes,&mut actions);
                    let q=goal(&actions[&p]).unwrap();
                    assert_eq!(planner.escorts.saved[&p],(dog.unique_id,-100,q));
                    q
                };
                assert!(length(q,dec(&r[7]))<1e-9,"case {id} {r} got {q:?}");
                if matches!(id,591|719){
                    assert!(d(q,raw(dog))>1.&&(q.1-raw(tank).1 as f64).abs()>256.);
                    assert!(points.iter().all(|&p|nearest(raw(dog),q,p)>=1.1));
                }
                if id==592{assert!(nearest(raw(dog),q,raw(snap.index[&103]))>0.85&&d(q,raw(dog))>1.);}
                if id==721{assert_eq!(q,vector(raw(dog)));}
                got.push(q);
            }
            match id {
                589=>{assert!(got.iter().all(|g|g.0>7808.));assert_eq!(got.iter().copied().map(cell).collect::<HashSet<_>>().len(),23);}
                590=>{
                    assert_eq!(got.len(),7);
                    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                    let v=View::build(&snap,&s.houses[0]);
                    let before=actions.clone();
                    planner.compact(&v,&mut actions).unwrap();
                    assert_eq!(actions,before);assert!(planner.awareness.formations.is_empty());
                }
                593=>{assert!(got[..6].iter().all(|&v|v==got[0]));assert_ne!(cell(got[0]),cell(got[6]));}
                594=>{assert_eq!(got.len(),4);assert!(got.iter().all(|&v|v==got[0]));}
                719=>{assert_eq!(points.len(),2501);assert!(EDGE_WORK.get()>0&&EDGE_WORK.get()<300);}
                720=>{
                    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                    let v=View::build(&snap,&s.houses[0]);let t=Trees::new(&v);
                    let u=snap.index[&101];let a=raw(u);
                    for (i,(x,y))in [(a,(10240,5120)),(a,(5376,4096)),((7040,5248),(7424,5248)),((5888,5632),(8192,5632))].into_iter().enumerate(){
                        let expected=points.iter().all(|&p|if gap(x,p)<1.1{gap(a,p)<1.1&&gap(y,p)>=gap(x,p)+0.01}else{nearest(x,vector(y),p)>=1.1});
                        assert_eq!(expected,dec::<bool>(&row["assertions"][i][2][1]));
                        assert_eq!(t.safe(u,x,vector(y)),expected);
                    }
                    assert!(Trees::default().safe(u,a,(10240.,5120.)));
                }
                721=>{assert_eq!(SEARCH_WORK.get(),(1,2048));}
                _=>{}
            }
            eprintln!("original {id} goals {} edges {} searches {:?}",got.len(),EDGE_WORK.get(),SEARCH_WORK.get());
        }
    }

    #[test]
    fn dog26_heck_routes(){
        use prost::Message;
        use std::fs;
        let Some((mut w,dir))=replay_setup()else{return};
        let root=dir.parent().unwrap();
        let rows:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(fs::File::open(root.join("dog26-routes.json.gz")).unwrap())).unwrap();
        w.init_terrain(&MapData::decode(&*fs::read(root.join("rooms/heck-terrain/terrain.pb")).unwrap()).unwrap());
        let mut diff=vec![];let mut observed=vec![];
        let mut at=0;
        let mut frames=0;
        let intel=crate::special::Intel::default();
        while at<rows.len(){
            let f:u32=dec(&rows[at]["f"]);
            let s=GameState::decode(&*fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
            let v=View::build(&snap,h);
            let friends=interrupt::friendly(&v);
            let trees=Trees::new(&v);
            frames+=1;
            while at<rows.len()&&rows[at]["f"]==f{
                let row=&rows[at];
                let lookup=|pair:&Value|{
                    let [p,n]:[u32;2]=dec(pair);
                    let actor=snap.index[&p];assert_eq!(actor.unique_id,n);
                    actor
                };
                let dog=lookup(&row["dog"]);let front=lookup(&row["front"]);
                assert_eq!(raw(dog),dec(&row["pos"]));
                let mut plan=Actions::new();
                for item in row["intents"].as_array().unwrap(){
                    let agent=lookup(&item[0]);
                    let mut action=Action::direct(Purpose::Screen,Step::Hold,0,"prior plan");
                    if item[3]=="DOGTANK"{assert_eq!(role(&v,agent),"DOGTANK");}
                    if item[1]=="move"{
                        let dest:Vector=dec(&item[2]);
                        action.step=Step::Move{goal:coordinates(dest),max:0.,stop:0.,exact:false,alternatives:vec![]};
                        action.precise=Some((dest,vec![]));
                    }
                    plan.insert(agent.pointer_self,action);
                }
                let failed:Vec<(Pos,u32)>=dec(&row["failed"]);
                let mut trail=Trail{uid:dog.unique_id,owner:dog.pointer_house,failed:failed.into_iter().collect(),progress:dec(&row["progress"]),..Default::default()};
                let pos=screen_goal(&v,dog,&mut trail,dec(&row["want"]),front,dec(&row["h"]),&trees,&friends,&plan);
                let target:Vector=dec(&row["actual"]);
                let stored:Option<Vector>=dec(&row["stored"]);
                if pos!=target||stored!=trail.goal{diff.push(json!([at,f,dog.unique_id,pos,target,trail.goal,stored]));}
                observed.push(json!([f,dog.unique_id,pos,trail.goal]));
                at+=1;
            }
        }
        eprintln!("dog routes frames={frames} samples={at} different={} first {:?}",diff.len(),diff.first());
        if let Some(out)=std::env::var_os("NX_DOGROUTE26_RESULTS"){
            serde_json::to_writer(fs::File::create_new(out).unwrap(),&json!({"frames":frames,"observed":observed,"diff":diff})).unwrap();
        }
        assert_eq!((frames,at),(496,5419));
        assert!(diff.is_empty());
    }

}

// A vehicle within .85 cells of an endpoint or of the clamped
// projection lies in this rectangle. Keep the original order, including
// overlaps, and perform the unchanged departure check on each survivor.
#[derive(Clone,Copy)]
struct ParkedBounds{left:f64,right:f64,top:f64,bottom:f64}
impl ParkedBounds{
    fn small(p:Vector)->bool{p.0.abs()<16_777_216. && p.1.abs()<16_777_216.}
    fn for_edge(a:Vector,b:Vector,n:usize,buckets:impl FnOnce()->usize)->Option<Self>{
        if n<5||!Self::small(a)||!Self::small(b){return None}
        const PAD:f64=0.85*256.+1e-6;
        let rect=Self{left:a.0.min(b.0)-PAD,right:a.0.max(b.0)+PAD,
                      top:a.1.min(b.1)-PAD,bottom:a.1.max(b.1)+PAD};
        let span=|lo:f64,hi:f64|((hi/1024.).floor()-(lo/1024.).floor())as usize+1;
        let area=span(rect.left,rect.right)*span(rect.top,rect.bottom);
        if area>16&&(area>2*n||area>2*buckets()){return None}
        Some(rect)
    }
    #[inline]
    fn includes(self,p:Vector)->bool{
        self.left<=p.0&&p.0<=self.right&&self.top<=p.1&&p.1<=self.bottom
    }
}
struct Parked<'p>{points:&'p [Pos],filter:bool,occupied:std::cell::OnceCell<usize>}
impl<'p> Parked<'p>{
    fn new(points:&'p[Pos])->Self{
        let filter=points.len()>=5&&points.iter().all(|&p|ParkedBounds::small(vector(p)));
        Self{points,filter,occupied:std::cell::OnceCell::new()}
    }
    fn bounds(&self,a:Pos,b:Vector)->Option<ParkedBounds>{
        if !self.filter{return None}
        // Only long edges can need the bucket count. It belongs to this
        // search alone. A fresh friendly snapshot invalidates every point.
        ParkedBounds::for_edge(vector(a),b,self.points.len(),||*self.occupied.get_or_init(||
            self.points.iter().map(|p|(p.0.div_euclid(1024),p.1.div_euclid(1024))).collect::<HashSet<_>>().len()
        ))
    }
    fn clear(&self,a:Pos,b:Vector)->bool{
        if self.points.is_empty(){return true}
        let bounds=self.bounds(a,b);
        self.points.iter().all(|&p|{
            if bounds.is_some_and(|r|!r.includes(vector(p))){return true}
            let start=gap(a,p);
            if start<0.85{d(b,p)>=start+0.01}else{nearest(a,b,p)>=0.85}
        })
    }
}


fn goal(a:&Action)->Option<Vector>{
    if let Step::Move{goal,..}=a.step{Some(a.precise.as_ref().map_or(vector(goal),|s|s.0))}else{None}
}
pub(super) fn moving(u:&Object,q:Vector,target:Ptr,reason:&str)->Action{
    if d(q,raw(u))<=0.6{return Action::direct(Purpose::Screen,Step::Hold,0,reason)}
    let step=Step::Move{goal:coordinates(q),max:0.,stop:0.,exact:false,alternatives:vec![]};
    let mut a=Action::direct(Purpose::Screen,step,target,reason);a.precise=Some((q,vec![]));a
}
fn screen_goal<'a>(v:&View<'a>,u:&'a Object,t:&mut Trail,desired:Vector,front:&Object,h:Vector,
               trees:&Trees,friends:&[&Object],out:&Actions)->Vector{
    let here=raw(u);let id=u.pointer_self;
    let reserved:HashSet<_>=out.iter().filter_map(|(&p,action)|{
        let o=*v.snap.index.get(&p)?;
        (p!=id&&role(v,o)=="DOGTANK").then(||goal(action).map_or(point(o),cell))
    }).collect();
    let occupied:HashSet<_>=friends.iter().filter(|o|o.pointer_self!=id&&(o.object_type==1||
        o.object_type==15&&matches!(o.current_mission,0|5|13))).map(|o|point(o)).collect();
    let parking:Vec<_>=if t.failed.is_empty(){vec![]}else{
        friends.iter().filter(|o|o.object_type==1&&matches!(o.current_mission,0|1|5|11|13)&&
            !out.get(&o.pointer_self).is_some_and(|a|matches!(a.step,Step::Move{..}))).map(|o|raw(o)).collect()
    };
    let parked=Parked::new(&parking);
    let exposure=Exposure::new(v,u);
    let available=|q|!reserved.contains(&q)&&!t.failed.contains_key(&q)&&(!occupied.contains(&q)||q==point(u));
    let safe=|a:Pos,b:Vector|{
        !t.failed.contains_key(&cell(b))&&parked.clear(a,b)&&trees.safe(u,a,b)&&exposure.to_point(a,b)
    };
    let mut candidates=Vec::with_capacity(38);
    for row in [0.,0.9,1.8,2.7]{for side in [0.,0.9,-0.9,1.8,-1.8,2.7,-2.7,3.6,-3.6]{
        candidates.push((desired.0+(h.0*row-h.1*side)*256.,desired.1+(h.1*row+h.0*side)*256.));
    }}
    let flank=(-h.1,h.0);candidates.extend([shift(vector(raw(front)),flank,1.),shift(vector(raw(front)),flank,-1.)]);
    let mut ends=HashSet::new();let mut far=0f64;let kind=march::domain(v,u);
    for q in candidates{
        let k=cell(q);
        if !available(k)||!march::allowed(v,k,kind)||!exposure.clear(q)||!trees.clear(q){continue}
        if ends.insert(k){far=far.max(d(q,here))}
        if march::direct_to(v,u,q,None)&&safe(here,q){t.goal=Some(q);return q}
    }
    if !ends.is_empty(){
        let max=(far.max(4.)*number_setting(v,"DetourRatio",2.)).min(far+number_setting(v,"DetourExtra",40.));
        const NODE_LIMIT:usize=2048;
        #[cfg(test)] SEARCH_WORK.set((SEARCH_WORK.get().0+1,NODE_LIMIT));
        if let Some(path)=march::vector_detour(v,u,desired,0.,&HashSet::new(),&[],Some(&ends),NODE_LIMIT,max,|a,b|safe(a,vector(b))){
            for &q in path.iter().rev(){
                if available(road::cell(q))&&gap(here,q)>0.6&&march::direct_to(v,u,vector(q),None)&&safe(here,vector(q)){
                    t.goal=Some(vector(q));return vector(q)
                }
            }
        }
    }
    t.goal=None;vector(here)
}
pub(super) fn cooperating<'a>(v:&View<'a>,ctx:&contact::Awareness,domain:i32)->Vec<Vec<&'a Object>>{
    let mut waiting:Vec<Vec<_>>=v.snap.troops.list.iter().filter(|g|g.domain==domain&&ctx.owners.contains(&g.owner))
        .map(|g|g.members.iter().filter_map(|p|v.snap.index.get(p).copied()).collect()).collect();
    let mut result=vec![];
    while !waiting.is_empty(){
        let mut team=waiting.remove(0);
        if ctx.owners.len()>1{
            loop{
                let mut more=false;let mut i=0;
                while i<waiting.len(){
                    if team.iter().any(|a|waiting[i].iter().any(|b|a.pointer_house!=b.pointer_house&&gap(raw(a),raw(b))<=5.&&
                        march::distance(v,a,raw(b),0.,5.)<=5.&&march::distance(v,b,raw(a),0.,5.)<=5.)){
                        team.extend(waiting.remove(i));more=true
                    }else{i+=1}
                }
                if !more{break}
            }
        }
        result.push(team);
    }
    result
}

struct Wing<'a>{
    id:i64,slot:Option<usize>,team:Vec<&'a Object>,center:Vector,foe:Option<&'a Object>,
}
fn groups<'a>(planner:&Director,v:&View<'a>,nest:bool)->Vec<Wing<'a>>{
    let ctx=&planner.awareness;
    let free=|p:&Ptr|!ctx.excluded.contains(p)&&!ctx.priority.contains(p);
    let eligible=|u:&Object|live(u)&&(!nest||active_role(v,u)=="NESTMOV");
    let mut result=vec![];
    for (i,s)in planner.roster.squads.iter().enumerate(){
        let team:Vec<_>=s.members.difference(&s.rear).filter(|p|free(p)).filter_map(|p|v.snap.index.get(p).copied()).filter(|u|eligible(u)).collect();
        if team.is_empty(){continue}
        result.push(Wing{id:i64::from(s.id),slot:Some(i),center:origin(&team),team,foe:v.snap.index.get(&s.target).copied()});
    }
    let active:HashSet<_>=planner.roster.squads.iter().flat_map(|s|s.members.iter().copied()).collect();
    for members in cooperating(v,ctx,1){
        let candidates:Vec<_>=members.into_iter().filter(|o|!active.contains(&o.pointer_self)&&!ctx.excluded.contains(&o.pointer_self)&&
            eligible(o)&&matches!(role(v,o),"T1TANK"|"YURITANK")&&march::allowed(v,point(o),march::domain(v,o))).collect();
        if candidates.is_empty(){continue}
        let middle=origin(&candidates);
        let foe=v.enemy.iter().copied().min_by_key(|o|d(middle,raw(o)).to_bits());
        let id= -i64::from(candidates.iter().map(|o|o.pointer_self).min().unwrap());
        let mut team:Vec<_>=candidates.into_iter().filter(|o|free(&o.pointer_self)).collect();
        team.sort_by_key(|o|o.pointer_self);
        if !team.is_empty(){result.push(Wing{id,slot:None,center:origin(&team),team,foe})}
    }
    result
}
fn pick<'a,'b>(v:&View,u:&Object,wings:&'b[Wing<'a>],dog:bool,old:Option<i64>)->Option<&'b Wing<'a>>{
    // A dog keeps its assigned squad whenever it can reach it.
    let assigned=|w:&Wing<'_>|dog&&w.id>0&&Some(w.id)==old;
    if let Some(w)=wings.iter().find(|w|assigned(w)&&march::vector_distance(v,u,w.center,2.,f64::INFINITY).is_finite()){
        return Some(w)
    }
    let mut choices:Vec<_>=wings.iter().filter(|w|(dog||w.id>0)&&!assigned(w)).filter_map(|w|{
        let route=march::vector_distance(v,u,w.center,2.,f64::INFINITY);route.is_finite().then(||(w,route,d(w.center,raw(u))))
    }).collect();
    if dog{
        if active_role(v,u)!="NESTDOGMOV"&&choices.iter().any(|(g,_,n)|g.id>0&&*n<=24.){choices.retain(|(g,_,n)|g.id>0&&*n<=24.)}
    }
    if let Some(&(last,_,prev))=choices.iter().find(|(w,_,_)|Some(w.id)==old){
        let &(near,_,best)=choices.iter().min_by_key(|c|c.2.to_bits())?;
        return Some(if !dog&&best+number_setting(v,"AssemblyRadius",5.)<prev{near}else{last})
    }
    choices.iter().min_by_key(|c|c.1.to_bits()).map(|c|c.0)
}
pub(super) fn toward(a:Vector,b:Vector,n:f64)->Vector{
    if length(a,b)*256.<1.{a}else{shift(a,forward(a,b),n)}
}
struct Routes<'a>{trees:Trees,friends:Vec<&'a Object>,wings:Vec<Wing<'a>>,danger:Vec<(&'a Object,f64)>}
impl Director{
    #[cfg(test)]
    pub(in crate::brain) fn dog_trace(&self)->serde_json::Value {
        use serde_json::json;
        let mut trails:Vec<_>=self.escorts.state.iter().collect();
        trails.sort_unstable_by_key(|&(&ptr,_)|ptr);
        json!(trails.into_iter().map(|(&ptr,t)|{
            let mut failed:Vec<_>=t.failed.iter().collect();
            failed.sort_unstable_by_key(|&(&pos,_)|pos);
            let saved=self.escorts.saved.get(&ptr).map(|&(uid,team,g)|(uid,team,coordinates(g)));
            json!([ptr,t.uid,t.owner,t.pos,t.progress,failed,t.goal.map(coordinates),saved])
        }).collect::<Vec<_>>())
    }
    pub(in crate::brain) fn rejected_escort(&mut self,v:&View,u:&Object,goal:Pos){
        let t=self.escorts.track(v,u);
        t.failed.insert(road::cell(goal),v.f);self.escorts.saved.remove(&u.pointer_self);
    }
    fn screen<'a>(&mut self,v:&View<'a>,u:&'a Object,wing:&Wing<'a>,foe:Option<&Object>,routes:&Routes,out:&Actions,initial:Vector)->Vector{
        let mut marches:Vec<_>=wing.team.iter().copied().filter_map(|o|{
            let a=out.get(&o.pointer_self)?;Some((o,goal(a)?,a.reason.starts_with("T1TANK:")))
        }).collect();
        if marches.iter().any(|m|m.2){marches.retain(|m|m.2)}
        let from=center(marches.iter().map(|m|raw(m.0))).unwrap_or(wing.center);
        let to=if marches.is_empty(){foe.map_or(wing.center,|t|vector(raw(t)))}else{withdraw::mean(&marches.iter().map(|m|m.1).collect::<Vec<_>>())};
        let (mut x,mut y)=(to.0-from.0,to.1-from.1);
        let mut contact=None;let mut offset=None;
        if let (Some(i),Some(t))=(wing.slot,foe){
            let s=&self.roster.squads[i];
            if s.state.battle.as_ref().is_some_and(|e|e.fight&&(e.engaged||self.awareness.formations.get(&s.id).is_some_and(|g|g.ready))){
                let lead=*wing.team.iter().min_by_key(|a|gap(raw(a),raw(t)).to_bits()).unwrap();
                x=(raw(t).0-raw(lead).0)as f64;y=(raw(t).1-raw(lead).1)as f64;
                contact=Some(lead);offset=s.state.layout.offsets.get(&(u.pointer_self,u.unique_id)).copied();
            }
        }
        if contact.is_none(){
            let motion:Vec<_>=marches.iter().filter_map(|&(o,_,_)|{
                let &(f,p)=self.awareness.previous.get(&o.pointer_self)?;
                (o.current_mission==2&&(1..=60).contains(&v.f.saturating_sub(f))).then(||((raw(o).0-p.0)as f64,(raw(o).1-p.1)as f64))
            }).collect();
            if !motion.is_empty(){
                let (a,b)=withdraw::mean(&motion);
                if a.hypot(b)>=256.*0.2&&a*x+b*y>= -0.25*a.hypot(b)*x.hypot(y){x=a;y=b}
            }
        }
        let norm=x.hypot(y);if norm<=1.{return initial}
        let front=contact.unwrap_or_else(||{
            let team=if marches.is_empty(){wing.team.clone()}else{marches.iter().map(|m|m.0).collect()};
            let proj=|o:&Object|(raw(o).0 as f64-from.0)*x+(raw(o).1 as f64-from.1)*y;
            *team.iter().min_by(|a,b|proj(b).total_cmp(&proj(a))).unwrap()
        });
        let dir=(x/norm,y/norm);let pos=vector(raw(front));
        let (mut lead,lane)=offset.unwrap_or((number_setting(v,"DogScreenDistance",1.),(f64::from(u.unique_id%5)-2.)*0.2));
        if let (Some(_),Some(t))=(contact,foe){lead+=(gap(raw(front),raw(t))-lead-1.).clamp(0.,4.)}
        let q=toward(pos,(pos.0+x,pos.1+y),lead);
        let mut target=(q.0-dir.1*(lane*256.),q.1+dir.0*(lane*256.));
        if let Some(&(uid,team,old))=self.escorts.saved.get(&u.pointer_self){
            if uid==u.unique_id&&team==wing.id{
                let along=((old.0-pos.0)*dir.0+(old.1-pos.1)*dir.1)/256.;
                let side=((old.1-pos.1)*dir.0-(old.0-pos.0)*dir.1-lane*256.).abs()/256.;
                if along>0.35&&along<=lead+2.7&&side<=4.&&d(old,raw(u))>1.{target=old}
            }
        }
        let trail=self.escorts.track(v,u);
        let chosen=screen_goal(v,u,trail,target,front,dir,&routes.trees,&routes.friends,out);
        self.escorts.saved.insert(u.pointer_self,(u.unique_id,wing.id,chosen));
        chosen
    }
    fn follow<'a>(&mut self,v:&View<'a>,u:&'a Object,role:&str,routes:&Routes<'a>,out:&mut Actions){
        let p=u.pointer_self;let dog=role=="DOGTANK";
        if out.get(&p).is_some_and(|a|a.safety){return}
        if dog{
            let danger:Vec<_>=routes.danger.iter().copied().filter(|(t,r)|gap(raw(u),raw(t))<=*r).collect();
            if !danger.is_empty(){self.fallback.individual(v,&[u],&danger,"DOGTANK:avoid",false,out);return}
        }
        let old=self.followers.get(&p).map(|&id|i64::from(id)).or_else(||self.escorts.reserve.get(&p).copied());
        let Some(wing)=pick(v,u,&routes.wings,dog,old)else{
            self.followers.remove(&p);self.escorts.reserve.remove(&p);self.escorts.saved.remove(&p);
            if !dog{
                let targets:Vec<_>=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
                if let Some(t)=contact::best(v,u,&targets,role,f64::INFINITY,true,false,None){
                    out.insert(p,clash::engage(v,u,t,&self.awareness.owners,"MEIQIU2:nearby fire without tanks"));return
                }
            }
            let a=self.watch.guard(v,&self.awareness,u,&format!("{role}:no tanks"),false,false);
            out.insert(p,a);return
        };
        self.escorts.assigned.insert(p,u.unique_id);
        let mut foe=wing.foe;
        if let Some(i)=wing.slot{
            let s=&self.roster.squads[i];
            self.followers.insert(p,s.id);self.escorts.reserve.remove(&p);
            if s.retreat{self.escort(v,i,u,role,out);return}
            if let Some(e)=s.state.battle.as_ref(){
                let targets:Vec<_>=e.order.iter().filter_map(|k|v.snap.index.get(k).copied()).collect();
                if !e.fight&&!s.state.regroup{
                    self.fallback.single(v,&[u],&targets,&format!("{role}:follow retreat"),false,out);return
                }
                if !targets.is_empty(){foe=targets.into_iter().min_by_key(|o|d(wing.center,raw(o)).to_bits());}
            }
        }else{
            self.followers.remove(&p);self.escorts.reserve.insert(p,wing.id);
        }
        let offset=if dog{number_setting(v,"ScreenDistance",2.)}else{-number_setting(v,"FollowDistance",3.)};
        let mut q=foe.map_or(wing.center,|t|toward(wing.center,vector(raw(t)),offset));
        if dog{q=self.screen(v,u,wing,foe,routes,out,q)}
        let focus=contact::best(v,u,&v.enemy,role,radius(v,u)+1.,true,false,None);
        if !dog{
            if let Some(t)=focus{out.insert(p,clash::engage(v,u,t,&self.awareness.owners,"MEIQIU2:focus"));return}
            q=withdraw::safe_point(v,u,q,&[],0.,f64::INFINITY);
        }
        let mut a=if dog&&matches!(u.current_mission,0|5|13)&&point(u)==cell(q){
            Action::direct(Purpose::Screen,Step::Hold,0,"DOGTANK:screen")
        }else{moving(u,q,focus.map_or(0,|t|t.pointer_self),if dog{"DOGTANK:screen"}else{"MEIQIU2:follow"})};
        if !dog&&d(wing.center,raw(u))<=number_setting(v,"AssemblyRadius",5.)&&
            wing.slot.is_some_and(|i|!self.roster.squads[i].state.encounter){
            a.budget=wing.team.iter().find_map(|o|out.get(&o.pointer_self).and_then(|a|a.budget));
        }
        out.insert(p,a);
    }
    pub(super) fn escorts<'a>(&mut self,v:&View<'a>,units:&[&'a Object],out:&mut Actions){
        // Build each view once per turn. The hive screen cannot be pulled
        // away by a closer robot tank, or a different tier's ordinary tanks.
        let mut routes=[None,None];
        for &u in units{
            let task=self.escorts.task(v,u);
            if matches!(task,"DOGTANK"|"MEIQIU2"){
                let nest=task=="DOGTANK"&&active_role(v,u)=="NESTDOGMOV";
                let r=routes[usize::from(nest)].get_or_insert_with(||Routes{trees:Trees::new(v),friends:interrupt::friendly(v),wings:groups(self,v,nest),
                    danger:v.enemy.iter().copied().filter(|t|formation::anti_infantry(v,t)).map(|t|(t,formation::killer_range(v,t))).collect()});
                self.follow(v,u,task,r,out);
            }else if matches!(task,"DUMMY"|"DESOHTKMOV"){
                let a=self.watch.guard(v,&self.awareness,u,"DUMMY",false,false);
                out.insert(u.pointer_self,a);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn screen26_previous_assignment_needs_the_same_owned_unit(){
    use crate::brain::directions::{campaign::coordination::tests::{map,state},tests::replay_setup};
    let (mut w,_)=replay_setup().unwrap();
    map(&mut w,false);
    let base=state(&mut w,&serde_json::json!({"frame":10,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],
        "units":[[100,1301,1,"ADOG",1,2176,2944,100,200,5,0,false,false]]}));
    for change in 0..6{
        let mut s=base.clone();
        let dog=s.objects.iter_mut().find(|o|o.pointer_self==100).unwrap();
        let owner=dog.pointer_house;
        let mut screen=Screen::default();
        let mut followers=HashMap::from([(100,2)]);
        screen.assigned.insert(100,dog.unique_id);
        screen.reserve.insert(100,-1);
        screen.aa.insert(100);
        screen.saved.insert(100,(dog.unique_id,2,(2176.,2944.)));
        screen.state.insert(100,Trail{uid:dog.unique_id,owner,..Default::default()});
        let mut excluded=HashSet::new();
        match change{
            0=>(),
            1=>{excluded.insert(100);},
            2=>dog.unique_id+=1,
            3=>dog.pointer_house=owner+99,
            4=>dog.in_limbo=true,
            _=>s.objects.retain(|u|u.pointer_self!=100),
        }
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        screen.refresh_identities(&v,&[owner],&excluded,&mut followers);
        assert_eq!(followers.get(&100)==Some(&2),change<=1);
        assert_eq!(screen.reserve.contains_key(&100),change<=1);
        assert_eq!(screen.aa.contains(&100),change<=1);
        assert_eq!(screen.saved.contains_key(&100),change==0);
        assert_eq!(screen.state.contains_key(&100),change==0);
    }
}
