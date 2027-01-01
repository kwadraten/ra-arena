use super::*;
use super::chain::{Rect,EngineMap};
use std::sync::{mpsc::{channel,Sender,Receiver},Arc,atomic::{AtomicBool,Ordering}};

pub(super) fn origins<'a>(groups:&'a mut HashMap<Pos,Vec<Pos>>,terrain:&HashSet<Pos>,
    occupied:&HashSet<Pos>,ty:u32,s:Size)->Result<&'a [Pos]>{
    anyhow::ensure!(s.w>0&&s.h>0,"invalid foundation size {}x{} for type {ty}",s.w,s.h);
    Ok(groups.entry((s.w,s.h)).or_insert_with(||{
        let mut points:Vec<_>=terrain.iter().copied().filter(|&p|Rect::new(ty,s,p).fits(terrain,occupied)).collect();
        points.sort_unstable();
        points
    }))
}

// Preserve per-type ordering and bound the number of game callbacks waiting
// for a reply. A cancelled job can finish its current read-only window only.
fn terrain_only_query(
    ty:u32,house:u32,points:&[Pos],batch_size:usize,quitting:&AtomicBool,
    mut send:impl FnMut(Vec<PlaceQuery>)->Result<Vec<PlaceQuery>>,
    mut consume:impl FnMut(&[Pos],PlaceQuery)->Result<()>,
)->Result<()>{
    anyhow::ensure!(ty!=0&&(1..=1024).contains(&batch_size),"invalid map type or batch size");
    for window in points.chunks(batch_size*4){
        anyhow::ensure!(!quitting.load(Ordering::Acquire),"game ended");
        let requests=window.chunks(batch_size).map(|batch|PlaceQuery{
            type_class:ty,house_class:house,terrain_only:true,
            coordinates:batch.iter().map(|&(x,y)|ground::xy((x*256,y*256))).collect()
        }).collect();
        let replies=send(requests)?;
        anyhow::ensure!(replies.len()==window.chunks(batch_size).len(),"incomplete map window");
        for (batch,reply) in window.chunks(batch_size).zip(replies){
            anyhow::ensure!(reply.terrain_only,"map response lacks terrain acknowledgement");
            consume(batch,reply)?;
        }
    }
    Ok(())
}

pub(crate) struct Job{
    pub start:u32,pub house:u32,pub seat:i32,pub generation:u64,
    pub types:Vec<(u32,Size)>,pub terrain:HashSet<Pos>,pub occupied:HashSet<Pos>,
}
pub(crate) type Results=Receiver<Result<EngineMap>>;
pub(crate) struct Worker{
    send:Sender<(Job,Sender<Result<EngineMap>>)>,
    stop:Arc<AtomicBool>,
}
impl Drop for Worker{
    fn drop(&mut self){self.stop.store(true,Ordering::Release)}
}
impl Worker{
    pub fn submit(&self,job:Job)->Result<Results>{
        let(tx,rx)=channel();
        self.send.send((job,tx)).map_err(|_|anyhow::anyhow!("building map worker closed"))?;
        Ok(rx)
    }
}

#[cfg(test)]
#[test]
fn full_scan_coordinates_and_batches_match_reference(){
    use prost::Message;
    use serde_json::Value;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from) else{return};
    let folder=root.join("scan23a");
    let report:Value=serde_json::from_slice(&std::fs::read(folder.join("evidence.json")).unwrap()).unwrap();
    let out=root.join("rooms").join(report["room"].as_str().unwrap());
    let fetch=|n:&str|std::fs::read(out.join(n)).unwrap();
    let q=NavalMapQuery::decode(&*fetch("map.pb")).unwrap();
    let init=GameState::decode(&*fetch("initial.pb")).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w=World::new(&game,&init,&q).unwrap();
    let meta=fetch("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&out,pid,&init);
    w.init_terrain(&MapData::decode(&*fetch("terrain.pb")).unwrap());
    let (mut types,mut points,mut chunks)=(0,0,0);
    let groups=report["groups"].as_array().unwrap();
    for g in groups{
        let f=g[0].as_u64().unwrap() as u32;
        let s=GameState::decode(&*std::fs::read(folder.join(format!("{f}.pb"))).unwrap()).unwrap();
        assert_eq!(s.current_frame,f);
        w.refresh_fields(&s);
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let h=s.houses.iter().find(|h|g[1]==h.array_index).unwrap();
        let v=View::build(&snap,h);
        let mut groups=HashMap::new();
        for r in report["batches"].as_array().unwrap().iter().filter(|r|r["f"]==f && r["seat"]==h.array_index){
            let ty=r["ty"].as_u64().unwrap() as u32;
            let actual=origins(&mut groups,&w.ground.terrain,v.placement_cells(),ty,w.size(ty)).unwrap();
            let bytes=std::fs::read(folder.join(r["file"].as_str().unwrap())).unwrap();
            assert_eq!(bytes.len(),actual.len()*8,"{f} {ty}");
            assert_eq!(r["queries"],actual.len());
            assert_eq!(r["chunks"],actual.chunks(900).len());
            for (a,c) in actual.chunks(900).zip(bytes.chunks(900*8)){
                for (&p,raw) in a.iter().zip(c.chunks_exact(8)){
                    let num=|b:&[u8]|i32::from_le_bytes(b.try_into().unwrap());
                    assert_eq!(p,(num(&raw[..4]),num(&raw[4..])),"{f} {ty}");
                }
                chunks+=1;
            }
            types+=1;
            points+=actual.len();
        }
    }
    assert_eq!((groups.len(),types,points,chunks),(20,123,9448331,10560));
}

#[cfg(test)]
#[test]
fn full_scan_holes_sparse_footprints_and_size_errors(){
    use serde_json::{Value,from_value};
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from) else{return};
    let sets:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("scan23-grid.json")).unwrap()).unwrap();
    assert_eq!(sets.len(),11);
    let (mut total,mut invalid)=(0,0);
    for set in sets{
        let mut groups=HashMap::new();
        let cells=from_value(set["cells"].clone()).unwrap();
        let blocked=from_value(set["blocked"].clone()).unwrap();
        let cases:Vec<(i32,i32,Option<Vec<Pos>>)>=from_value(set["cases"].clone()).unwrap();
        for (w,h,expected) in cases{
            total+=1;
            let found=origins(&mut groups,&cells,&blocked,1,Size{w,h,base:true,adj:2});
            if let Some(pts)=expected{assert_eq!(found.unwrap(),pts);}
            else{assert!(found.is_err());invalid+=1;}
        }
    }
    assert_eq!((total,invalid),(303,6));
}
