use super::*;
use super::ground::{mid,raw,gap,xy,Foundation};
use super::road::{self,cell,Hazards};
use std::collections::BTreeSet;

#[derive(Clone,Copy,PartialEq,Debug)]
pub(super) enum Search { Mineral, Local, Shelter }
pub(super) fn base(v:&View)->Pos{
    v.own.iter().find(|o|v.w.yard(v.w.name(o))).or_else(||v.own.iter().find(|o|v.w.mcv(v.w.name(o)))).map_or((0,0),|o|raw(o))
}
pub(super) fn yard_type(v:&View)->Option<u32>{
    let home=base(v);
    v.own.iter().filter(|o|v.w.yard(v.w.name(o))).min_by_key(|o|gap(home,raw(o)).to_bits()).map(|o|o.pointer_technotypeclass)
        .or_else(||v.w.ids.get(v.w.ident.choice(&v.h.faction,9)).copied())
}
pub(super) struct SearchInput<'a>{
    pub mobile:Option<&'a Object>,
    pub others:&'a [Pos],
    pub excluded:&'a HashMap<Pos,u32>,
    pub kind:Search,
    pub yard:u32,
}
type Rank=(i32,u64,u64,Pos);
struct Rim{gun:Pos,reach:f64,edge:(f64,f64)}
impl Rim{
    fn distance(&self,p:Pos)->f64{(p.0 as f64-self.edge.0).hypot(p.1 as f64-self.edge.1)/256.}
}
fn rims(v:&View)->Vec<Rim>{
    let h=base(v);
    v.own.iter().filter(|o|v.w.name(o)=="GTGCAN").filter_map(|o|{
        let gun=road::origin(v.w,o);
        let reach=v.w.weapons[&o.pointer_technotypeclass].range as f64;
        let d=gap(h,gun);
        if reach<=0.||d==0.{return None}
        Some(Rim{gun,reach,edge:(gun.0 as f64+(gun.0-h.0) as f64*reach/d,gun.1 as f64+(gun.1-h.1) as f64*reach/d)})
    }).collect()
}
fn ore_clear(meta:&Foundation,a:Pos,ore:&HashSet<Pos>)->bool{meta.cells(a).all(|p| !ore.contains(&p))}
pub(super) fn pick(v:&View,input:SearchInput<'_>,io:&mut impl super::expansion::Engine)->Result<Option<Pos>>{
    let SearchInput{mobile,others,excluded,kind,yard}=input;
    let w=v.w;
    let Some(meta)=w.shapes.get(&yard) else{return Ok(None)};
    let source=mobile.map_or_else(||base(v),raw);
    let land=w.ground.geo.from(cell(source));
    let local=kind!=Search::Mineral;
    let shelter=kind==Search::Shelter;
    let reserved:HashSet<_>=others.iter().flat_map(|&p|meta.zone(p,1)).collect();
    let mut fields:Vec<_>=w.fields.iter().filter(|f|!local && f.total>=if mobile.is_some(){1}else{3000}
        && f.unowned() && !f.mine(v.h.self_) && !others.iter().any(|&p|f.cells.iter().any(|&(x,y)|gap(mid(p),(256*x,256*y))<=8.))).map(Some).collect();
    fields.sort_by_key(|f|{
        let (x,y)=f.unwrap().centroid;
        let grid=((x.round_ties_even()/256.).floor()as i32,(y.round_ties_even()/256.).floor()as i32);
        land.distance(grid).to_bits()
    });
    if mobile.is_some(){fields.push(None)}
    let mut danger=mobile.map_or_else(Hazards::default,|o|Hazards::new(v,o,local,shelter));
    if local&&!shelter{for (_,r) in &mut danger.zones{*r+=2.;}}
    let nav=mobile.is_some_and(|car|road::factory(v,car).is_none());
    let under_fire=shelter&&road::margin(source,&danger.zones)<0.;
    let offset=meta.offset();
    let span=if shelter{10}else if local{20}else{6};
    // The eight-cell exclusion uses WorldModel.enemy_units. A falling
    // airship stays in that list until limbo. Keep this separate from
    // the live, recognized weapon targets used by danger_zones.
    let buffers:Vec<Pos>=if mobile.is_some() && !shelter{
        let owners:Vec<_>=v.snap.s.houses.iter()
            .filter(|h|situation::diplomatic_enemy(v.h,h)).map(|h|h.self_).collect();
        v.snap.s.objects.iter().filter(|o|o.object_type!=6 && !o.in_limbo
            && owners.contains(&o.pointer_house) && w.types.contains_key(&o.pointer_technotypeclass))
            .map(raw).collect()
    }else{Vec::new()};
    for field in fields{
        let nearby;
        let cells:&[Pos]=if let Some(f)=field{&f.cells}
            else{
                let mut home=BTreeSet::new();
                if !local{home.extend(v.own.iter().filter(|o|o.object_type==6&&land.reachable(point(o))).map(|o|point(o)))}
                if home.is_empty(){home.insert(cell(source));}
                nearby=home.into_iter().collect::<Vec<_>>(); &nearby
            };
        let guns=if field.is_none()&&(!local||shelter){rims(v)}else{vec![]};
        let (width,height)=(meta.size.w,meta.size.h);
        let mut anchors=HashSet::new();
        for &(x,y) in cells{
            for i in x-width-span..=x+span{for j in y-height-span..=y+span{anchors.insert((i,j));}}
        }
        if !local{
            for gun in &guns{
                let (x,y)=cell((gun.edge.0 as i32,gun.edge.1 as i32));
                for i in -5..=5{for j in -5..=5{anchors.insert((x+i-offset,y+j-offset));}}
            }
        }
        let mut candidates:Vec<_>=anchors.into_iter().filter(|&(x,y)|{
            let goal=(x+offset,y+offset);
            let point=mid(goal);
            if excluded.get(&goal).is_some_and(|&until|v.f<until) ||
                !ore_clear(meta,(x,y),&w.ore_margin) ||
                !meta.cells((x,y)).all(|p|w.ground.terrain.contains(&p)&&!reserved.contains(&p)&&
                    (!nav||(!v.snap.footprint().contains(&p)&&!w.trees.contains(&p)))) {return false}
            let here=shelter && goal==cell(source);
            if shelter&&!here&&(gap(source,point)>10. || !nav || !road::direct(v,source,point)||!danger.segment(source,point)){return false}
            if !here && road::margin(point,&danger.zones)<0.{return false}
            if buffers.iter().any(|&(x,y)|point.0.abs_diff(x)<2048&&point.1.abs_diff(y)<2048){return false}
            land.reachable(goal)
        }).collect();
        candidates.sort_unstable();
        let mut legal=vec![];
        for part in candidates.chunks(900){
            let check=PlaceQuery{type_class:yard,house_class:v.h.self_,terrain_only:true,coordinates:part.iter().map(|&(x,y)|xy((256*x,256*y))).collect()};
            let ans=io.place(check)?;
            anyhow::ensure!(ans.terrain_only && ans.house_class==v.h.self_ && ans.type_class==yard,"inconsistent expansion placement result");
            for c in ans.coordinates{
                let anchor=(c.x.div_euclid(256),c.y.div_euclid(256));
                if part.binary_search(&anchor).is_ok(){legal.push(anchor)}
            }
        }
        if legal.is_empty(){continue}
        let target=|(x,y):Pos|(x+offset,y+offset);
        let rank=|&(x,y):&Pos|->Rank{
            let a=(x,y);
            let goal=target(a);
            let point=mid(goal);
            if under_fire&&goal==cell(source){return (-2,0,0,a)}
            if let Some(e)=guns.iter().filter(|g|gap(point,g.gun)<=g.reach).map(|g|g.distance(point)).min_by(f64::total_cmp){
                return (-1,e.to_bits(),gap(source,point).to_bits(),a)
            }
            let distance=land.distance(goal).to_bits();
            if local{return (0,distance,0,a)}
            let edge=cells.iter().map(|&(ox,oy)|(x-ox).max(ox-x-width+1).max(y-oy).max(oy-y-height+1).max(0)).min().unwrap();
            ((edge-3).abs(),distance,0,a)
        };
        let best=target(*legal.iter().min_by_key(|p|rank(p)).unwrap());
        if shelter||!nav||best==cell(source)||road::route(v,source,mid(best),0.,&danger.zones,None,12000).is_some(){return Ok(Some(best))}
        if legal.len()>1{
            let goals=legal.into_iter().map(target).collect();
            if let Some(route)=road::route(v,source,mid(best),0.,&danger.zones,Some(&goals),12000){
                return Ok(Some(cell(*route.last().unwrap_or(&source))))
            }
        }
    }
    Ok(None)
}
