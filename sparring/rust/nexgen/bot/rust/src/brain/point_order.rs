//! Stable priority for equal-distance candidates created by set((x,y), ...).
//! The original sorts only by occupancy and distance, before cutting to six.
use super::Pos;

fn tuple(lanes:impl ExactSizeIterator<Item=u64>)->usize{
    let mut acc=2870177450012600261u64;
    let count=lanes.len() as u64;
    for lane in lanes{
        acc=acc.wrapping_add(lane.wrapping_mul(14029467366897019727));
        acc=acc.rotate_left(31).wrapping_mul(11400714785074694791);
    }
    let h=acc.wrapping_add(count^(2870177450012600261^3527539));
    if h==u64::MAX{1546275796}else{h as usize}
}
trait Slot:Copy+Eq { fn slot(self)->usize; }
impl Slot for Pos {
    fn slot(self)->usize {tuple([self.0,self.1].into_iter().map(|n|if n == -1 {-2i32 as u64}else{n as u64}))}
}
impl Slot for u32 { fn slot(self)->usize {self as usize} }
impl Slot for &[u32] {
    fn slot(self)->usize {tuple(self.iter().map(|&p|p as u64))}
}
fn insert<T:Slot>(table:&mut [Option<T>],point:T)->bool{
    let mut perturb=point.slot();let mask=table.len()-1;
    let mut i=perturb&mask;
    loop{
        let last=if i+9<=mask{i+9}else{i};
        for entry in &mut table[i..=last]{
            match *entry{
                None=>{*entry=Some(point);return true}
                Some(p) if p==point=>return false,
                _=>{}
            }
        }
        perturb>>=5;
        i=(i*5+1+perturb)&mask;
    }
}
fn table_for<T:Slot>(points:impl IntoIterator<Item=T>)->(Vec<Option<T>>,usize){
    let mut table=vec![None;8];let mut used=0usize;
    for p in points{
        if !insert(&mut table,p){continue}
        used+=1;
        if used*5>=(table.len()-1)*3{
            let mut new=vec![None;(used*if used>50000{2}else{4}+1).next_power_of_two()];
            for old in table.into_iter().flatten(){insert(&mut new,old);}
            table=new;
        }
    }
    (table,used)
}
// DefenseDirector first collects connected owners in a set, then
// constructs a set of sorted team tuples. Equal distances (including
// infinity) take the first tuple in that iteration order.
pub(super) fn owners(houses:&[u32])->impl Iterator<Item=u32>{
    table_for(houses.iter().copied()).0.into_iter().flatten()
}
pub(super) fn teams(groups:&[Vec<u32>])->impl Iterator<Item=&[u32]>{
    table_for(groups.iter().map(Vec::as_slice)).0.into_iter().flatten()
}
pub(super) fn ordered(points:impl IntoIterator<Item=Pos>)->Vec<Pos>{
    table_for(points).0.into_iter().flatten().collect()
}
// Geometry publishes frozenset(passable). The conversion can resize the
// table, which changes which of two equally good destinations is first.
pub(super) fn frozen(points:impl IntoIterator<Item=Pos>)->Vec<Pos>{
    let (table,used)=table_for(points);
    let capacity=if used*5>=7*3{(used*2+1).next_power_of_two()}else{8};
    if capacity==table.len(){return table.into_iter().flatten().collect()}
    let mut frozen=vec![None;capacity];
    for p in table.into_iter().flatten(){insert(&mut frozen,p);}
    frozen.into_iter().flatten().collect()
}
