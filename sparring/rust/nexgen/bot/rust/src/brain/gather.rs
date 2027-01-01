use super::*;
use withdraw::length;
use crate::brain::{clearance::bounds_distance,fire::nearest};
fn facing(p:Vector,origin:Vector,h:Vector)->f64{((p.0-origin.0)*h.0+(p.1-origin.1)*h.1)/256.}
fn lateral(p:Vector,origin:Vector,h:Vector)->f64{((p.1-origin.1)*h.0-(p.0-origin.0)*h.1)/256.}
fn protective(team:&[&Object],dogs:&[&Object],target:&Object,layout:&Goals)->bool{
    let get=|u:&Object|layout[&u.pointer_self];
    let mean=|axis:fn(Vector)->f64|compensated(team.iter().map(|u|axis(get(u))))/team.len()as f64;
    let pos=(mean(|p|p.0),mean(|p|p.1));let h=forward(pos,vector(raw(target)));
    let edges=bounds(team.iter().map(|u|lateral(get(u),pos,h)));let extra=1.5f64.max(0.35*(dogs.len()-1)as f64);
    let lead=team.iter().map(|u|facing(get(u),pos,h)).fold(f64::NEG_INFINITY,f64::max);
    dogs.iter().filter(|u|facing(get(u),pos,h)>=lead+0.35&&
        (edges.0-extra..=edges.1+extra).contains(&lateral(get(u),pos,h))).count()>=team.len().min(dogs.len())
}
pub(super) fn screens<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],dogs:&[&'a Object],target:&Object,
                          foes:&[&Object],blocked:&HashSet<Pos>,failed:&Denied,from:Vector)->Option<Goals>{
    let h=forward(from,vector(raw(target)));
    let mut order=dogs.to_vec();
    order.sort_by(|a,b|side(raw(a),from,h).total_cmp(&side(raw(b),from,h)).then(a.pointer_self.cmp(&b.pointer_self)));
    order.sort_by(|a,b|along(raw(b),from,h).total_cmp(&along(raw(a),from,h)));
    let danger=team.iter().any(|&u|!secure(v,ctx,u,raw(u),foes,&Exposure::new(v,u)));
    let valid=|u:&'a Object,q:Vector|clear(v,u,q,blocked,failed)&&safe(v,ctx,u,q,foes,&Exposure::new(v,u))&&
        march::vector_distance(v,u,q,0.,f64::INFINITY).is_finite();
    for back in [1.5,2.5,3.5,4.5,5.5,6.5].into_iter().take(if danger{6}else{3}){
        let Some(slots)=body_slots(v,ctx,team,shift(from,h,-back),target,foes,blocked,failed,from)else{continue};
        let front=slots.values().map(|&p|along(p,from,h)).fold(f64::NEG_INFINITY,f64::max);
        let mut layout:Goals=slots.into_iter().map(|(id,p)|(id,vector(p))).collect();
        let width=((dogs.len()as f64*1.5).sqrt().ceil()as usize).clamp(3,9);
        let mut points:Vec<_>=(0..dogs.len()).map(|i|{
            let (row,col)=(i/width,i%width);let count=width.min(dogs.len()-row*width);
            let across=(col as f64-(count-1)as f64/2.)*0.7;let lead=front+1.2+row as f64*0.7;
            (from.0+256.*(h.0*lead-h.1*across),from.1+256.*(h.1*lead+h.0*across))
        }).collect();
        for &u in &order{
            let Some((n,&p))=points.iter().enumerate().filter(|(_,p)|valid(u,**p)).min_by_key(|(_,p)|d(**p,raw(u)).to_bits())else{break};
            layout.insert(u.pointer_self,p);points.remove(n);
        }
        if layout.len()==team.len()+dogs.len()&&protective(team,dogs,target,&layout)&&team.iter().all(|&u|valid(u,layout[&u.pointer_self])){return Some(layout)}
    }
    None
}

fn buffer_exit<'a>(v:&View<'a>,ctx:&contact::Awareness,u:&'a Object,anchor:Pos,s:&Squad,occupied:&HashSet<Pos>,failed:&Denied)->Option<Pos>{
    let buildings:Vec<_>=v.enemy.iter().filter(|b|b.object_type==6).map(|b|(point(b),v.w.size(b.pointer_technotypeclass))).collect();
    let clearance=|p:Pos|buildings.iter().map(|&(a,size)|bounds_distance(p,a,size)).fold(f64::INFINITY,f64::min);
    let src=raw(u);let margin=clearance(src);let radius=number_setting(v,"BaseRadius",6.);
    if !(radius<margin&&margin<=radius+2.)||!march::start(v,u){return None}
    let at=point(u);let start=v.w.nav.idx[&at]as usize;let kind=march::domain(v,u);
    let cover=Exposure::new(v,u);
    march::neighbors(v.w,start,kind,march::infantry(v,u,kind)).iter().filter_map(|&(j,_)|{
        let cell=v.w.nav.cells[j];
        if v.snap.footprint().contains(&cell)||occupied.contains(&cell)||failed.contains(&(u.pointer_self,cell))||
            (cell.0-at.0).abs().max((cell.1-at.1).abs())!=1{return None}
        let goal=mid(cell);let dist=gap(goal,anchor);
        if dist>=gap(src,anchor)||clearance(goal)<=margin{return None}
        let half=escort::toward(vector(src),vector(goal),gap(src,goal)/2.);
        if clearance(coordinates(half))<margin||v.w.trees.contains(&cell)||!march::direct(v,u,goal,&v.w.trees)||
            !cover.segment(src,goal)||!cover.rad_segment(src,goal)||
            !secure(v,ctx,u,goal,&v.enemy,&cover)||!safe(v,ctx,u,half,&v.enemy,&cover)||
            s.state.avoid.iter().any(|&(_,_,p,r,_)|nearest(vector(src),vector(goal),vector(p))<r){return None}
        Some((s.state.route.forbidden.contains(&cell),dist.to_bits(),goal))
    }).min().map(|t|t.2)
}

pub(super) fn step<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],dogs:&[&'a Object],target:&Object,
                        blocked:&HashSet<Pos>,failed:&Denied,s:&Squad)->Option<Goals>{
    let mean=origin(team);let anchor=raw(team.iter().min_by_key(|o|(d(mean,raw(o)).to_bits(),o.pointer_self))?);
    let start=vector(anchor);let h=forward(start,vector(raw(target)));
    let mut layout=Goals::new();let mut occupied:HashSet<_>=team.iter().map(|u|point(u)).collect();
    for (group,pitch,lead)in [(team,1.2,-1.),(dogs,0.7,1.)]{
        if group.is_empty(){continue}
        let rows=group.len().div_ceil(width(group.len()));let cols=group.len().div_ceil(rows);
        let mut order=group.to_vec();
        // A vehicle on the axis has the same lateral position with either sign of zero.
        let lateral_key=|u:&Object|{let x=side(raw(u),start,h);if x==0.{0.}else{x}};
        order.sort_by(|a,b|lateral_key(a).total_cmp(&lateral_key(b)).then(a.pointer_self.cmp(&b.pointer_self)));
        for (i,u)in order.into_iter().enumerate(){
            let (col,row)=(i/rows,i%rows);
            let across=(col as f64-(cols-1)as f64/2.)*pitch;let ahead=lead+row as f64*pitch*lead;
            let dest=(start.0+(ahead*h.0-across*h.1)*256.,start.1+(ahead*h.1+across*h.0)*256.);
            let src=raw(u);let pos=vector(src);let dist=length(pos,dest);let ptr=u.pointer_self;
            layout.insert(ptr,pos);
            if dist<=0.7{continue}
            if lead<0.&&s.state.task==Assignment::Far&&blocked.contains(&point(u))&&gap(src,anchor)>number_setting(v,"AssemblyRadius",5.){
                if let Some(q)=buffer_exit(v,ctx,u,anchor,s,&occupied,failed){layout.insert(ptr,vector(q));occupied.insert(road::cell(q));}
                continue
            }
            let angle=(dest.1-pos.1).atan2(dest.0-pos.0);let mut points=BTreeSet::new();
            for len in [dist.min(5.),dist.min(2.5),1.25]{
                for turn in [0.,0.6,-0.6,1.18,-1.18]{
                    let cell=((pos.0/256.+len*(angle+turn).cos()).floor()as i32,(pos.1/256.+len*(angle+turn).sin()).floor()as i32);
                    if occupied.contains(&cell)||failed.contains(&(ptr,cell)){continue}
                    let p=mid(cell);let remaining=d(dest,p);
                    if gap(src,p)<=0.7||remaining>=dist{continue}
                    points.insert((remaining.to_bits(),cell,p));
                }
            }
            let cover=Exposure::new(v,u);
            for (_,cell,p)in points{
                if !march::direct(v,u,p,blocked)||v.w.trees.contains(&cell)||!cover.segment(src,p)||
                    !secure(v,ctx,u,p,&v.enemy,&cover)||!safe(v,ctx,u,escort::toward(pos,vector(p),gap(src,p)/2.),&v.enemy,&cover){continue}
                layout.insert(ptr,vector(p));occupied.insert(cell);break
            }
        }
    }
    team.iter().any(|u|layout[&u.pointer_self]!=vector(raw(u))).then_some(layout)
}
