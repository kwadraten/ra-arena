use super::*;
use std::{cmp::Reverse,collections::BinaryHeap};

#[derive(Clone, Debug,PartialEq,Eq)]
pub(super) struct Foundation {
    pub size: Size,
    pub body: Vec<Pos>,
    pub placement: Vec<Pos>,
    pub naval: bool,
    pub refinery: bool,
    pub exit: (i32,i32,i32),
}
impl Foundation {
    pub fn parse(a:&[&str])->Option<Self>{
        let w=a[3].parse::<i32>().ok()?;
        let h=a[4].parse::<i32>().ok()?;
        let adj=a[5].parse::<i32>().ok()?;
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) || adj < -1 ||
            a[6..=8].iter().any(|v|!matches!(*v,"1"|"0")) {return None}
        let parse=|field:&str|->Option<Vec<Pos>>{
            let mut offsets=vec![];
            for pair in field.split(';') {
                let (x,y)=pair.split_once(',')?;
                let p=(x.parse::<i32>().ok()?,y.parse::<i32>().ok()?);
                if p.0.unsigned_abs()>256 || p.1.unsigned_abs()>256 || offsets.len()>=256 || offsets.contains(&p){return None;}
                offsets.push(p);
            }
            Some(offsets)
        };
        let body=if a[14]=="-" {(0..w).flat_map(|x|(0..h).map(move|y|(x,y))).collect()}else{parse(a[14])?};
        let placement=if a[15]=="-" {body.clone()}else{parse(a[15])?};
        Some(Self{size:Size{w,h,adj:if adj<0{1}else{adj},base:a[6]=="1"},body,placement,
            naval:a[7]=="1",refinery:a[8]=="1",exit:(a[9].parse().ok()?,a[10].parse().ok()?,a[11].parse().ok()?)})
    }
    pub fn offset(&self)->i32 {i32::from(self.size.w>2 || self.size.h>2)}
    pub fn anchor(&self,center:Pos)->Pos{let d=self.offset();(center.0-d,center.1-d)}
    pub fn cells(&self,at:Pos)->impl Iterator<Item=Pos>+'_{
        self.placement.iter().map(move|&(x,y)|(x+at.0,y+at.1))
    }
    pub fn zone(&self,center:Pos,margin:i32)->HashSet<Pos>{
        let mut out=HashSet::new();
        for (x,y) in self.cells(self.anchor(center)) {
            for dx in -margin..=margin {for dy in -margin..=margin {out.insert((x+dx,y+dy));}}
        }
        out
    }
}
pub(super) fn mid((x,y):Pos)->Pos{(x*256+128,y*256+128)}
pub(super) fn raw(o:&Object)->Pos{o.coordinates.map(|p|(p.x,p.y)).unwrap_or_default()}
pub(super) fn gap(a:Pos,b:Pos)->f64{((a.0-b.0) as f64).hypot((a.1-b.1) as f64)/256.}

pub(super) fn xy((x,y):Pos)->Coordinates{Coordinates{x,y,z:0}}

// Map publications happen at initialization or on a late terrain reply.
// Replacing the map must not give an older survey the same identity.
pub(super) fn publication()->u64{
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(1);
    NEXT.fetch_add(1,Ordering::Relaxed)
}

// Strategic ground navigation has a stricter reciprocal-edge contract than
// the native last-leg probe. Keep the two decisions separate.
pub(super) struct Ground {
    pub revision:u64,
    pub survey:land::Survey,
    pub buildable:HashSet<Pos>,
    pub terrain:HashSet<Pos>,
    pub geo:geometry::Geometry,
    pub static_fields:[std::sync::OnceLock<Option<StaticGraph>>;4],
    pub water:situation::Water,
    pub passable:HashSet<Pos>,
    pub land_order:Vec<Pos>,
    pub edges:Vec<Vec<(usize,f64)>>,
    pub land:Vec<bool>,
    pub bridge_deck:HashSet<Pos>,
    pub hover:Vec<Vec<(usize,f64)>>,
    pub maritime:Vec<Vec<(usize,f64)>>,
    pub flight:Vec<Vec<(usize,f64)>>,
    pub infantry:Vec<Vec<(usize,f64)>>,
}
impl Ground {
    pub fn new(map:&NavalMapQuery,nav:&Nav)->Self {
        let land:Vec<_>=map.cells.iter().map(|c|c.land||c.bridge_passable).collect();
        let mut edges=vec![Vec::new();land.len()];
        let mut hover=edges.clone();let mut maritime=edges.clone();let mut flight=edges.clone();let mut infantry=edges.clone();
        for (i,c) in map.cells.iter().enumerate(){
            for (d,(dx,dy)) in DIR.into_iter().enumerate(){
                let Some(&j)=nav.idx.get(&(c.x+dx,c.y+dy)) else {continue};
                let j=j as usize;let n=&map.cells[j];
                let e=(j,if d%2==0{1.}else{std::f64::consts::SQRT_2});
                flight[i].push(e);
                if n.water&&(c.water||c.bridge)&&(c.level==n.level||c.bridge||n.bridge){maritime[i].push(e)}
                let ok=|a:u32,b:u32|(a|c.bridge_land_edges)&(1<<d)!=0&&(b|n.bridge_land_edges)&(1<<((d+4)%8))!=0;
                if land[j]&&ok(c.land_edges,n.land_edges){edges[i].push(e)}
                if (land[j]||n.water)&&ok(c.transport_edges,n.transport_edges){hover[i].push(e)}
            }
            if !land[i]{
                for(dx,dy)in [(1,0),(-1,0),(0,1),(0,-1)]{
                    if let Some(&j)=nav.idx.get(&(c.x+dx,c.y+dy)){
                        let j=j as usize;
                        if land[j]&&map.cells[j].level==c.level{infantry[i].push((j,1.))}
                    }
                }
            }
            if c.tunnel{
                if let Some(&j)=nav.idx.get(&(c.tunnel_x,c.tunnel_y)){
                    let j=j as usize;let e=(j,((c.x-c.tunnel_x)as f64).hypot((c.y-c.tunnel_y)as f64));
                    if land[j]{edges[i].push(e)}
                    if land[j]||map.cells[j].water{hover[i].push(e)}
                    flight[i].push(e);
                }
            }
        }
        // Some low bridges publish the land layer even for units on the deck.
        let bridge_deck=map.cells.iter().filter(|c|c.bridge&&c.bridge_passable).map(|c|(c.x,c.y)).collect();
        Self{bridge_deck,revision:publication(),survey:land::Survey::new(map),static_fields:Default::default(),geo:Default::default(),water:Default::default(),buildable:Default::default(),terrain:Default::default(),passable:Default::default(),land_order:vec![],edges,land,hover,maritime,flight,infantry}
    }
    pub fn geometry(&mut self,map:&MapData) {
        let size=map.width as usize*map.height as usize;
        if size==0{return}
        let mut terrain=HashSet::new();let mut buildable=HashSet::new();let mut water=HashSet::new();
        let mut passable=HashSet::new();let mut order=vec![];
        for (i,c) in map.cells.iter().enumerate(){
            let k=c.index as usize;
            if k>=size || map.cells.len()==size && i!=k || c.index==0 && c==&Cell::default(){continue}
            let p=(c.index%map.width as i32,c.index/map.width as i32);
            terrain.insert(p);
            if c.land_type==2{water.insert(p);}
            if matches!(c.land_type,0|1|5|7|11){buildable.insert(p);}
            if !matches!(c.land_type,2..=4)&&passable.insert(p){order.push(p);}
        }
        if !terrain.is_empty(){
            self.revision=publication();
            let inner=water.iter().filter(|&&(x,y)|x>=12&&y>=12&&x<map.width as i32-12&&y<map.height as i32-12).count();
            self.water=situation::Water{size,fraction:water.len()as f64/size as f64,interior:inner as f64/water.len().max(1)as f64};
            self.geo=geometry::Geometry::new(&passable);self.buildable=buildable;self.terrain=terrain;self.land_order=super::point_order::frozen(order);self.passable=passable;}
    }
    pub fn distances(&self,nav:&Nav,starts:&[Pos],blocked:&[i32],limit:f64)->Vec<f64>{
        let mut out=vec![f64::INFINITY;self.land.len()];
        let mut queue=BinaryHeap::new();
        for &b in blocked {out[b as usize]= -1.;}
        for p in starts{
            if let Some(&i)=nav.idx.get(p) {
                let i=i as usize;
                if self.land[i] && out[i]>0. {out[i]=0.;queue.push(Reverse((0u64,i)));}
            }
        }
        while let Some(Reverse((bits,i)))=queue.pop(){
            let d=f64::from_bits(bits);
            if out[i]!=d{continue}
            for &(j,c) in &self.edges[i] {
                let sum=d+c;
                if sum<=limit && sum<out[j]{out[j]=sum;queue.push(Reverse((sum.to_bits(),j)));}
            }
        }
        for &b in blocked {out[b as usize]=f64::INFINITY;}
        out
    }
}
