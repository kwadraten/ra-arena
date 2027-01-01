use sha2::{Digest,Sha256};

// Match random.Random(integer) for the task's own seed. Random draws here
// must not perturb unrelated scheduling or combat draws.
#[derive(Clone,Debug,Eq,PartialEq)]
pub(super) struct Draw{
    words:[u32;624],pos:usize,
}
impl Draw{
    pub(super) fn task(session:u64,owner:u32,neighbors:&[u32],name:&str,action:&str,attempt:u32)->Self{
        let mut owners=vec![owner];
        if matches!(action,"Capture"|"Garrison"){owners.extend(neighbors);owners.sort_unstable();}
        let ids=owners.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        let tail=if attempt<=1{String::new()}else{format!(":{attempt}")};
        let comma=if owners.len()==1{","}else{""};
        let bytes=Sha256::digest(format!("{session}:({ids}{comma}):{name}{tail}").as_bytes());
        Self::new(u64::from_le_bytes(bytes[..8].try_into().unwrap()))
    }
    pub(super) fn new(seed:u64)->Self{
        let key=[seed as u32,(seed>>32)as u32];
        let mut s=[0u32;624];s[0]=19650218;
        for i in 1..624{
            let p=s[i-1];s[i]=(p^(p>>30)).wrapping_mul(1812433253).wrapping_add(i as u32);
        }
        let mut i=1;
        for k in 0..624{
            let j=if key[1]==0{0}else{k&1};
            let p=s[i-1];
            s[i]=(s[i]^(p^(p>>30)).wrapping_mul(1664525)).wrapping_add(key[j]).wrapping_add(j as u32);
            i+=1;if i>=624{s[0]=s[623];i=1;}
        }
        for _ in 0..623{
            let p=s[i-1];
            s[i]=(s[i]^(p^(p>>30)).wrapping_mul(1566083941)).wrapping_sub(i as u32);
            i+=1;if i>=624{s[0]=s[623];i=1;}
        }
        s[0]=1<<31;Self{words:s,pos:624}
    }
    fn next(&mut self)->u32{
        if self.pos>=624{
            let s=&mut self.words;
            for i in 0..624{
                let y=(s[i]&0x80000000)|(s[(i+1)%624]&0x7fffffff);
                s[i]=s[(i+397)%624]^(y>>1)^if y&1!=0{0x9908b0df}else{0};
            }
            self.pos=0;
        }
        let mut y=self.words[self.pos];self.pos+=1;
        y^=y>>11;y^=(y<<7)&0x9d2c5680;y^=(y<<15)&0xefc60000;y^(y>>18)
    }
    pub(super) fn unit(&mut self)->f64{
        ((self.next()>>5)as f64*67108864.+(self.next()>>6)as f64)/9007199254740992.
    }
    pub(super) fn between(&mut self,low:i64,high:i64)->i64{
        debug_assert!(low<=high);
        let window=high.abs_diff(low);
        if let Ok(small)=u32::try_from(window){
            return low+i64::from(self.inclusive(small))
        }
        // random.getrandbits assembles the least significant word first.
        let bits=(u128::from(window)+1).ilog2()+1;
        loop{
            let lo=u64::from(self.next());
            let hi=self.next()>>(64-bits.min(64));
            let offset=lo|(u64::from(hi)<<32);
            if bits==65&&self.next()>>31!=0{continue}
            if offset<=window{return low.wrapping_add_unsigned(offset)}
        }
    }
    pub(super) fn inclusive(&mut self,window:u32)->u32{
        let bits=(window as u64+1).ilog2()+1;
        loop{
            let x=self.next();
            if bits>32{
                if self.next()>>31==0{return x}
            }else if (x>>(32-bits))<=window{return x>>(32-bits)}
        }
    }
}

// Most task rows use one or two decimal digits. Keep their existing draw
// path. A Python int outside i64 still affects the draw stream, even if a
// unique passenger runs out on the second iteration.
#[derive(Debug,PartialEq,Eq)]
pub(super) enum Count { Small(i64), Wide(bool,Vec<u32>) }

fn trim_words(words:&mut Vec<u32>){
    while words.last()==Some(&0){words.pop();}
}
fn compare(a:&[u32],b:&[u32])->std::cmp::Ordering{
    a.len().cmp(&b.len()).then_with(||a.iter().rev().cmp(b.iter().rev()))
}
fn combine((mut neg,mut a):(bool,Vec<u32>),(sign,mut b):(bool,Vec<u32>))->(bool,Vec<u32>){
    let add=neg==sign;
    if compare(&a,&b).is_lt(){std::mem::swap(&mut a,&mut b);neg=sign;}
    let mut carry=0i64;
    for (i,digit) in a.iter_mut().enumerate(){
        let term=i64::from(b.get(i).copied().unwrap_or(0));
        let total=i64::from(*digit)+carry+if add{term}else{-term};
        *digit=total as u32;
        carry=total>>32;
    }
    if carry>0{a.push(carry as u32);}
    trim_words(&mut a);
    (neg&&!a.is_empty(),a)
}
impl Count {
    pub(super) fn parse(text:&str)->Option<Self>{
        let digits=text.strip_prefix(['+','-']).unwrap_or(text);
        // The reference interpreter's sys.get_int_max_str_digits(), excluding sign and separators.
        if digits.is_empty()||digits.len()>4300{return None}
        if let Ok(x)=text.parse::<i64>(){return Some(Self::Small(x))}
        if !digits.bytes().all(|d|d.is_ascii_digit()){return None}
        let mut words=Vec::<u32>::new();
        for d in digits.bytes(){
            let mut carry=u64::from(d-b'0');
            for word in &mut words{
                let value=u64::from(*word)*10+carry;
                *word=value as u32;
                carry=value>>32;
            }
            if carry>0{words.push(carry as u32);}
        }
        Some(Self::Wide(text.starts_with('-'),words))
    }
    fn parts(self)->(bool,Vec<u32>){
        match self {
            Self::Small(n)=>{
                let x=n.unsigned_abs();
                let mut v=vec![x as u32,(x>>32)as u32];trim_words(&mut v);
                (n<0,v)
            }
            Self::Wide(sign,v)=>(sign,v)
        }
    }
    fn from_parts((neg,words):(bool,Vec<u32>))->Self{
        if words.len()<=2{
            let n=words.iter().rev().fold(0i128,|acc,&x|(acc<<32)+i128::from(x));
            if let Ok(small)=i64::try_from(if neg{-n}else{n}){return Self::Small(small)}
        }
        Self::Wide(neg,words)
    }
    pub(super) fn take_one(&mut self)->bool{
        match self {
            Self::Small(n)=>if *n<=0{false}else{*n-=1;true},
            Self::Wide(true,_)=>false,
            Self::Wide(false,v)=>{
                if v.is_empty(){return false}
                for word in v.iter_mut(){
                    *word=word.wrapping_sub(1);
                    if *word!=u32::MAX{break}
                }
                trim_words(v);true
            }
        }
    }
}

impl Draw{
    pub(super) fn count(&mut self,low:Count,high:Count)->Option<Count>{
        if let (Count::Small(a),Count::Small(b))=(&low,&high){
            return (a<=b).then(||Count::Small(self.between(*a,*b)))
        }
        let (sign,start)=low.parts();
        let (negative,span)=combine(high.parts(),(!sign,start.clone()));
        if negative{return None}
        let (_,width)=combine((false,span),(false,vec![1]));
        // random._randbelow uses width.bit_length(), including powers of two.
        let shift=width.last()?.leading_zeros();
        let mut offset=Vec::with_capacity(width.len());
        loop{
            offset.clear();
            for _ in 1..width.len(){offset.push(self.next());}
            offset.push(self.next()>>shift);
            trim_words(&mut offset);
            if compare(&offset,&width).is_lt(){break}
        }
        Some(Count::from_parts(combine((sign,start),(false,offset))))
    }
}

#[test]
fn scheduled_task_draws(){
    let Some(cases)=super::land::cases()else{return};
    let rows=cases[1].as_array().unwrap();
    for r in rows{
        let owners:Vec<u32>=serde_json::from_value(r[1].clone()).unwrap();
        let mut rng=Draw::task(r[0].as_u64().unwrap(),owners[0],&owners[1..],r[2].as_str().unwrap(),r[3].as_str().unwrap(),r[4].as_u64().unwrap()as u32);
        assert_eq!(rng.unit(),r[5].as_f64().unwrap());
        for (i,n)in [0,1,2,16,33,1260,3780,255,65536,99].into_iter().enumerate(){
            assert_eq!(rng.inclusive(n),r[6][i]);
        }
        assert_eq!(rng.unit(),r[7].as_f64().unwrap());
    }
    assert_eq!(rows.len(),288);
}
