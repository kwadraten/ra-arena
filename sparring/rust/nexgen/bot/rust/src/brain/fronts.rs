use super::*;
use std::{cmp::Reverse,collections::{BinaryHeap,BTreeSet}};
use super::chain::Rect;
#[derive(Clone,Debug,PartialEq)]
pub(super) struct Front{
    pub gate:Pos,pub primary:u32,pub sites:Vec<u32>,pub samples:Vec<Pos>,pub line:Vec<Pos>,pub arrival:f64,
}
#[derive(Default,Clone)]
pub(super) struct Approach{
    pub fronts:Vec<Front>,pub inner:HashSet<Pos>,
}
pub(super) struct Map<'a>{
    pub loc:&'a [Pos],pub ids:&'a HashMap<Pos,i32>,pub edges:&'a [Vec<(usize,f64)>],pub blocked:Vec<bool>,
}
impl<'a> Map<'a>{
    pub fn land(v:&'a View<'_>,trees:bool)->Self{
        let g=&v.w.ground;let nav=&v.w.nav;
        let mut blocked:Vec<_>=g.land.iter().map(|b|!*b).collect();
        for &i in v.snap.obstacles(){blocked[i as usize]=true}
        if trees{for p in &v.w.trees{if let Some(&i)=nav.idx.get(p){blocked[i as usize]=true}}}
        Self{loc:&nav.cells,ids:&nav.idx,edges:&g.edges,blocked}
    }
    fn fringe(&self,r:Rect)->Vec<Pos>{
        (r.at.0-1..=r.right()+1).flat_map(|x|(r.at.1-1..=r.bottom()+1).map(move|y|(x,y)))
            .filter(|&(x,y)|(x<r.at.0||y<r.at.1||x>r.right()||y>r.bottom())&&self.ids.get(&(x,y)).is_some_and(|&i|!self.blocked[i as usize])).collect()
    }
    pub fn geometry(&self,v:&View,targets:Vec<&Object>,origins:Vec<&Object>)->Approach{
        self.geometry_with_paths(v,targets,origins,true)
    }
    // The shared land field supplies distances only. The amphibious search
    // records its predecessor during relaxation, which breaks ties differently.
    pub fn geometry_with_paths(&self,v:&View,mut targets:Vec<&Object>,origins:Vec<&Object>,from_distances:bool)->Approach{
        if targets.is_empty()||origins.is_empty(){return Approach::default()}
        let perimeter=|o:&&Object|self.fringe(Rect::new(o.pointer_technotypeclass,v.w.size(o.pointer_technotypeclass),point(o)));
        targets.sort_by_key(|o|(ground::raw(o),o.pointer_self));
        let sites=targets.iter().map(|o|(o.pointer_self,perimeter(o))).collect::<Vec<_>>();
        let seeds=origins.iter().flat_map(perimeter).collect();
        let setting=|k:&str,d:f64|get(&v.books.cfg.tactical,"Maneuver",k).parse().unwrap_or(d);
        self.approaches(&sites,seeds,setting("BaseRadius",6.),setting("DirectionSupport",12.),from_distances)
    }
    fn neighbors(&self,p:Pos)->impl Iterator<Item=(Pos,f64)>+'_{
        self.ids.get(&p).into_iter().flat_map(|&i|&self.edges[i as usize]).filter_map(|&(j,c)|(!self.blocked[j]).then_some((self.loc[j],c)))
    }
    fn flood(&self,seeds:impl IntoIterator<Item=Pos>,limit:f64,exclude:Option<&HashSet<Pos>>,mut parents:Option<&mut HashMap<Pos,Pos>>,mut labels:Option<&mut HashMap<Pos,u32>>)->HashMap<Pos,f64>{
        let mut best=HashMap::new();let mut queue=BinaryHeap::new();
        for p in seeds{best.insert(p,0.);queue.push(Reverse((0u64,p)));}
        while let Some(Reverse((n,p)))=queue.pop(){
            let d=f64::from_bits(n);if best[&p]!=d{continue}
            for (q,c) in self.neighbors(p){
                let value=d+c;
                if value>limit||exclude.is_some_and(|s|s.contains(&q))||best.get(&q).is_some_and(|&old|old<=value){continue}
                best.insert(q,value);queue.push(Reverse((value.to_bits(),q)));
                if let Some(m)=parents.as_deref_mut(){m.insert(q,p);}
                if let Some(m)=labels.as_deref_mut(){m.insert(q,m[&p]);}
            }
        }
        best
    }
    fn narrow(&self,p:Pos)->bool{
        let exits:Vec<_>=self.neighbors(p).map(|e|e.0).collect();
        exits.len()<=4||!exits.contains(&(p.0-1,p.1))&&!exits.contains(&(p.0+1,p.1))||
            !exits.contains(&(p.0,p.1-1))&&!exits.contains(&(p.0,p.1+1))
    }
    fn arc(&self,p:Pos,remain:&mut BTreeSet<Pos>,labels:Option<&HashMap<Pos,u32>>)->Vec<Pos>{
        let mut arc=vec![p];remain.remove(&p);
        let mut i=0;
        while i<arc.len(){
            for(q,_)in self.neighbors(arc[i]){
                if remain.contains(&q)&&labels.is_none_or(|l|l[&q]==l[&p]){remain.remove(&q);arc.push(q);}
            }
            i+=1;
        }
        arc
    }
    pub fn approaches(&self,sites:&[(u32,Vec<Pos>)],mut seeds:HashSet<Pos>,radius:f64,support:f64,exterior:bool)->Approach{
        let mut labels=HashMap::new();
        for (uid,cells) in sites{for &p in cells{labels.entry(p).or_insert(*uid);}}
        if labels.is_empty()||seeds.is_empty(){return Approach::default()}
        let inside=self.flood(labels.keys().copied().collect::<Vec<_>>(),radius+2.,None,None,Some(&mut labels));
        let inner:HashSet<_>=inside.iter().filter(|(_,d)|**d<radius).map(|x|*x.0).collect();
        let rim:BTreeSet<_>=inside.iter().filter(|(p,d)|**d>=radius&&**d<radius+1.5&&self.neighbors(**p).any(|(q,_)|inner.contains(&q))).map(|x|*x.0).collect();
        let mut parent=HashMap::new();seeds.retain(|p|!inner.contains(p));
        if seeds.is_empty()||rim.is_empty(){return Approach{inner,fronts:vec![]}}
        let reach=self.flood(seeds,f64::INFINITY,Some(&inner),if exterior{None}else{Some(&mut parent)},None);
        let mut remaining:BTreeSet<_>=rim.iter().copied().filter(|p|reach.contains_key(p)).collect();
        if exterior{
            for &p in &remaining{
                let mut x=p;
                while !parent.contains_key(&x)&&reach[&x]>0.{
                    let Some((_,q))=self.neighbors(x).filter_map(|(q,c)|{
                        let d=*reach.get(&q)?;(d<reach[&x]&&(d+c-reach[&x]).abs()<1e-6).then_some((d.to_bits(),q))
                    }).min()else{break};
                    parent.insert(x,q);x=q;
                }
            }
        }
        let mut behind=HashMap::<Pos,BTreeSet<u32>>::new();let mut first=HashMap::new();
        for &p in &remaining{
            let mut q=p;let mut gate=p;
            while let Some(&next)=parent.get(&q){q=next;if rim.contains(&q){gate=q}}
            first.insert(p,gate);behind.entry(gate).or_default().insert(labels[&p]);
        }
        let mut candidates=Vec::new();
        while let Some(&seed)=remaining.first(){
            let arc=self.arc(seed,&mut remaining,Some(&labels));
            let earliest=arc.iter().map(|p|reach[p]).fold(f64::INFINITY,f64::min);
            let mut useful:BTreeSet<_>=arc.into_iter().filter(|p|reach[p]<=earliest+2.).collect();
            while let Some(&p)=useful.iter().min_by_key(|&&q|(reach[&q].to_bits(),q)){
                let band=self.arc(p,&mut useful,None);
                if first[&p]!=p{continue}
                let samples=band.into_iter().filter(|q|first[q]==*q).collect::<Vec<_>>();
                let mut line=vec![p];
                while let Some(&prev)=parent.get(line.last().unwrap()){
                    if reach[&p]-reach[&prev]>radius.max(support)+0.01{break}
                    line.push(prev);
                }
                candidates.push((reach[&p].to_bits(),p,labels[&p],line,samples))
            }
        }
        candidates.sort();
        let mut fronts=vec![];
        let foundations:HashMap<_,_>=sites.iter().map(|(u,p)|(*u,p)).collect();
        while !candidates.is_empty(){
            let (t,gate,primary,line,samples)=candidates.remove(0);
            let outer=self.flood(samples.iter().copied(),support,None,None,None);
            let mut costs=None;
            let mut band:BTreeSet<_>=samples.into_iter().collect();
            candidates.retain(|(_,_,uid,route,other)|{
                let mut close=other.iter().any(|p|outer.get(p).is_some_and(|&d|d<support));
                if close&&*uid!=primary{
                    let dist=costs.get_or_insert_with(||self.flood(foundations[&primary].iter().copied(),support,None,None,None));
                    close=foundations[uid].iter().any(|q|dist.get(q).is_some_and(|&d|d<support));
                }
                if close||line.iter().any(|&p|route.contains(&p)&&self.narrow(p)){
                    band.extend(other.iter().copied());false
                }else{true}
            });
            let sites=band.iter().flat_map(|p|behind[p].iter().copied()).collect::<BTreeSet<_>>().into_iter().collect();
            fronts.push(Front{gate,primary,sites,line,samples:band.into_iter().collect(),arrival:f64::from_bits(t)});
        }
        Approach{inner,fronts}
    }
}

#[cfg(test)]
#[test]
fn front_geometry_original_terrain(){
    use serde_json::{Value,from_value};
    let cases:Vec<Value>=serde_json::from_str(include_str!("front_scenarios.json")).unwrap();
    assert_eq!(cases.len(),5);
    for case in cases{
        let name=case["name"].as_str().unwrap();
        let (w,h):Pos=from_value(case["size"].clone()).unwrap();
        let blocked:HashSet<Pos>=from_value(case["blocked"].clone()).unwrap();
        let loc=(0..w).flat_map(|x|(0..h).map(move|y|(x,y))).collect::<Vec<_>>();
        let ids:HashMap<_,_>=loc.iter().enumerate().map(|(i,p)|(*p,i as i32)).collect();
        let edges=loc.iter().map(|&(x,y)|{
            let mut row=Vec::new();
            for dx in -1..=1{for dy in -1..=1{
                if let Some(&i)=ids.get(&(x+dx,y+dy)).filter(|_|dx!=0||dy!=0){
                    row.push((i as usize,((dx*dx+dy*dy) as f64).sqrt()));
                }
            }}row
        }).collect::<Vec<_>>();
        let graph=Map{loc:&loc,ids:&ids,edges:&edges,blocked:loc.iter().map(|p|blocked.contains(p)).collect()};
        let sites:Vec<(u32,Vec<Pos>)>=from_value(case["sites"].clone()).unwrap();
        let result=graph.approaches(&sites,from_value(case["starts"].clone()).unwrap(),6.,12.,false);
        assert_eq!(result.inner,from_value::<HashSet<Pos>>(case["inner"].clone()).unwrap(),"{name}");
        let expected=case["fronts"].as_array().unwrap();
        assert_eq!(result.fronts.len(),expected.len(),"{name}");
        for(f,e)in result.fronts.iter().zip(expected){
            assert_eq!(f.primary,e["primary"].as_u64().unwrap() as u32,"{name}");
            assert_eq!(f.gate,from_value::<Pos>(e["gate"].clone()).unwrap(),"{name}");
            assert_eq!(f.sites,from_value::<Vec<u32>>(e["sites"].clone()).unwrap(),"{name}");
            assert_eq!(f.samples,from_value::<Vec<Pos>>(e["samples"].clone()).unwrap(),"{name}");
            assert_eq!(f.line,from_value::<Vec<Pos>>(e["line"].clone()).unwrap(),"{name}");
            assert!((f.arrival-e["arrival"].as_f64().unwrap()).abs()<1e-9,"{name}");
        }
    }
}
