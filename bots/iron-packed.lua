-- packed by tools/pack-bot.py; do not edit (edit sources in bots/iron)
local __modules, __cache = {}, {}
local function require(name)
  local v = __cache[name]
  if v ~= nil then return v end
  local f = __modules[name] or error('module not found: ' .. name)
  __cache[name] = true
  v = f()
  if v == nil then v = true end
  __cache[name] = v
  return v
end

__modules["lib.knowledge"] = function()
















local K={}





K.transport={
FV={seats=1,travel=.42,repairGunner=true,buy=600},HTK={seats=5,travel=.52,buy=500},
BFRT={seats=5,travel=.95},SHAD={seats=5,travel=.38,flies=true},HIND={seats=10,travel=.38,flies=true},
LCRF={seats=12,travel=.72},SAPC={seats=12,travel=.72},YHVR={seats=12,travel=.72},
BUS={seats=5,travel=.55},DDBX={seats=5,travel=.55},PROPA={seats=5,travel=.55},
}
K.unknownTransport={travel=.75}
K.engineers={ENGINEER=true,SENGINEER=true,YENGINEER=true}
K.siteValue={CAOILD=42,CAAIRP=50}
K.captureValue={conyard=58,production=44,refinery=35,tech=38,power=20,radar=25,repair=22,economy=32}
local f={infantry='inf',vehicle='arm',naval='arm',building='bld',aircraft='air'}
local g={JUMPJET=true,COSMO=true,DISK=true,ZEP=true,SCHP=true,SHAD=true}
function K.targetClass(e)return g[e.type]and'air'or f[e.category]or'arm'end
function K.effect(a,e)return a.vs[K.targetClass(e)]or 0 end




K.gunnerModes={
[2]={range=6,vs={inf=2,arm=1,bld=1}},[3]={range=7,vs={inf=2,arm=1,bld=1}},[4]={range=7,vs={inf=2}},
[5]={range=14,vs={inf=2}},[6]={range=6,vs={inf=2,arm=2,bld=1}},
[7]={range=1,blast=true,vs={inf=2,arm=2,bld=2}},
[8]={range=1,vs={inf=2}},[9]={range=7,vs={inf=2,arm=1}},[10]={range=6,vs={inf=1,arm=2,bld=2}},
[11]={range=1.5,blast=true,vs={inf=2,arm=2,bld=2}},
[12]={range=12,vs={inf=2,arm=2,bld=2}},[13]={range=6.5,vs={inf=2,arm=1,bld=1}},[14]={range=12,vs={inf=2}},
[15]={range=1,vs={inf=2}},[16]={range=8,vs={arm=2,air=2,bld=1}},
}

K.gunnerMode={E1=2,E2=2,SPY=2,FLAKT=3,GHOST=4,TANY=4,BORIS=4,PTROOP=4,CCOMAND=4,
CLNT=4,ARND=4,STLN=4,SNIPE=5,SHK=6,IVAN=7,CIVAN=7,YURI=8,DESO=9,CLEG=10,TERROR=11,
COW=12,ALL=12,POLARB=12,JOSH=12,CAML=12,PRES=12,INIT=13,VIRUS=14,YURIPR=15,GGI=16}



K.mixedTech={
{yard='NACNST',product='IVAN',needs={'NAHAND','NARADR','NAREFN'},mode=7},
{yard='YACNST',product='VIRUS',needs={'YABRCK','NAPSIS'},mode=14},
{yard='GACNST',product='FV',needs={'GAWEAP','GAPILE','GAREFN'}},
}

function K.patientScore(u,a)
local d=K.units[u.type]
local c=100-(u.health or 100)
return c*(0.8+math.min((d and d.cost or 800)/2000,0.9))-a*1.6
end

local function u(c,d,a)
a=a or{}
a.role=c
a.cost=d
a.vs=a.vs or{inf=1,arm=1,bld=1,air=0}
a.crushable=a.crushable~=false
return a
end

local function c(d,h,a)
a=u(d,h,a)
a.infantry=true
return a
end

local function a(h,i,d)
d=u(h,i,d)
d.crushable=false
d.infantry=false
return d
end

K.units={

ADOG=c("flanker",200,{crushable=false,vs={inf=2,arm=0,bld=0,air=0},range=1,speed="fast"}),
E1=c("brawler",200,{vs={inf=1,arm=0,bld=1,air=0},range=4,speed="med"}),





GGI=c("brawler",400,{vs={inf=1,arm=2,bld=1,air=2},range=8,speed="slow"}),
ENGINEER=c("agent",500,{vs={inf=0,arm=0,bld=0,air=0},range=0,speed="med"}),
SNIPE=c("artillery",600,{vs={inf=2,arm=0,bld=0,air=0},range=14,speed="slow"}),
SPY=c("spy",1000,{vs={inf=0,arm=0,bld=0,air=0},range=0,speed="med"}),
JUMPJET=c("aircraft",600,{vs={inf=2,arm=1,bld=1,air=1},range=5,speed="fast"}),
CLEG=c("special",1500,{crushable=false,vs={inf=1,arm=2,bld=1,air=0},range=5,speed="fast"}),
TANY=c("special",1500,{crushable=false,vs={inf=2,arm=0,bld=2,air=0},range=6,speed="med"}),
GHOST=c("special",1000,{crushable=false,vs={inf=2,arm=0,bld=2,air=0},range=5,speed="med"}),

DOG=c("flanker",200,{crushable=false,vs={inf=2,arm=0,bld=0,air=0},range=1,speed="fast"}),
E2=c("brawler",100,{vs={inf=1,arm=0,bld=1,air=0},range=4,speed="med"}),
FLAKT=c("aa",300,{vs={inf=1,arm=0,bld=0,air=1},range=5,speed="med"}),
TERROR=c("special",200,{vs={inf=2,arm=1,bld=0,air=0},range=1,speed="fast"}),
DESO=c("special",600,{crushable=false,vs={inf=2,arm=1,bld=0,air=0},range=6,speed="med"}),
IVAN=c("special",600,{vs={inf=1,arm=1,bld=1,air=0},range=1,speed="med"}),
SHK=c("special",500,{crushable=false,vs={inf=1,arm=2,bld=0,air=0},range=5,speed="med"}),
BORIS=c("special",1500,{crushable=false,vs={inf=2,arm=1,bld=2,air=0},range=7,speed="med"}),

INIT=c("brawler",200,{vs={inf=1,arm=0,bld=1,air=0},range=5,speed="med"}),
BRUTE=c("flanker",500,{crushable=false,vs={inf=1,arm=1,bld=0,air=0},range=1,speed="fast"}),
VIRUS=c("artillery",700,{vs={inf=2,arm=0,bld=0,air=0},range=11,speed="slow"}),
YURI=c("special",800,{crushable=false,vs={inf=2,arm=1,bld=0,air=0},range=7,speed="med"}),
YURIPR=c("special",1500,{crushable=false,vs={inf=2,arm=2,bld=2,air=0},range=7,speed="med"}),
SLAV=c("economy",10,{vs={inf=0,arm=0,bld=0,air=0},range=1,speed="slow"}),

AMCV=a("mcv",3000,{speed="slow"}),
CMIN=a("miner",1400,{crusher=true,vs={inf=0,arm=0,bld=0,air=0},range=0,armorClass="medium",speed="med"}),
FV=a("aa",600,{vs={inf=1,arm=0,bld=0,air=2},range=6,moveFire=true,speed="fast"}),
MTNK=a("brawler",700,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=5,speed="med"}),
MGTK=a("brawler",1000,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=7,speed="med"}),
SREF=a("artillery",1200,{vs={inf=1,arm=1,bld=2,air=0},range=10,speed="slow"}),
BFRT=a("brawler",2000,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=5,moveFire=true,speed="slow"}),
TNKD=a("brawler",900,{crusher=true,vs={inf=1,arm=2,bld=0,air=0},range=5,speed="slow"}),

SMCV=a("mcv",3000,{speed="slow"}),
HARV=a("miner",1400,{crusher=true,vs={inf=1,arm=1,bld=0,air=0},range=5.5,speed="slow"}),
HTK=a("aa",500,{crusher=true,vs={inf=1,arm=0,bld=0,air=2},range=5,moveFire=true,speed="fast"}),
HTNK=a("brawler",900,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=5.75,speed="med"}),
TTNK=a("brawler",1200,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=4,speed="med"}),
DRON=a("flanker",500,{vs={inf=0,arm=2,bld=0,air=0},range=2,speed="fast"}),
V3=a("artillery",800,{vs={inf=0,arm=1,bld=2,air=0},range=18,speed="slow"}),
APOC=a("brawler",1750,{crusher=true,vs={inf=1,arm=2,bld=2,air=1},range=5.75,speed="slow"}),
DTRUCK=a("special",1500,{vs={inf=1,arm=1,bld=2,air=0},range=1,speed="med"}),

PCV=a("mcv",3000,{speed="slow"}),
SMIN=a("miner",1750,{crusher=true,vs={inf=1,arm=1,bld=0,air=0},range=5.5,speed="slow"}),
LTNK=a("brawler",700,{crusher=true,vs={inf=1,arm=2,bld=1,air=0},range=5,speed="med"}),
YTNK=a("aa",600,{vs={inf=2,arm=1,bld=0,air=2},range=6,moveFire=true,speed="med"}),
TELE=a("artillery",1000,{vs={inf=0,arm=1,bld=2,air=0},range=12,speed="slow"}),
MIND=a("special",1750,{crusher=true,vs={inf=2,arm=2,bld=0,air=0},range=6,speed="slow"}),
CAOS=a("flanker",1000,{vs={inf=1,arm=1,bld=0,air=0},range=3,speed="fast"}),

ORCA=a("aircraft",1200,{vs={inf=0,arm=2,bld=1,air=0},range=6,speed="fast"}),
BEAG=a("aircraft",1200,{vs={inf=0,arm=2,bld=1,air=0},range=6,speed="fast"}),
SHAD=a("transport",1000,{vs={inf=1,arm=0,bld=0,air=0},range=6,speed="fast"}),
SCHP=a("artillery",1100,{vs={inf=1,arm=1,bld=1,air=0},range=6,speed="fast"}),
ZEP=a("aircraft",2000,{vs={inf=1,arm=1,bld=2,air=0},range=1.5,speed="slow"}),
DISK=a("aircraft",1750,{vs={inf=1,arm=1,bld=1,air=0},range=7,speed="fast"}),
}

local function b(j,h,k,i,d)
d=d or{}
d.cost=j
d.power=h
d.kind=k
d.armor=i or 2
return d
end

K.bldgs={
GAYARD=b(1000,-25,'dock',2),NAYARD=b(1000,-20,'dock',2),YAYARD=b(1000,-25,'dock',2),

GACNST=b(3000,0,"conyard",3),
GAPOWR=b(800,200,"power",1),
GAREFN=b(2000,-50,"refinery",2),
GAPILE=b(500,-10,"production",1),
GAWEAP=b(2000,-25,"production",2),
GAAIRC=b(1000,-50,"radar",1),
GATECH=b(2000,-100,"tech",1),
GADEPT=b(800,-25,"repair",2),
GAOREP=b(2500,-200,"economy",2),
GAPILL=b(500,0,"defense",1,{powered=false,vs={inf=2}}),
ATESLA=b(1500,-75,"defense",2,{powered=true,vs={arm=2},range=8}),
GTGCAN=b(2000,-100,"defense",2,{powered=true,vs={arm=2,bld=2},range=15}),
NASAM=b(1000,-50,"defense",1,{powered=true,vs={air=2},range=12}),
GAGAP=b(1500,-100,"support",1),
GAROBO=b(600,-100,"support",1,{powered=true}),
AMRADR=b(1000,-50,"radar",1),

NACNST=b(3000,0,"conyard",3),
NAPOWR=b(600,150,"power",1),
NANRCT=b(2000,2000,"power",2),
NAREFN=b(2000,-50,"refinery",2),
NAHAND=b(500,-10,"production",1),
NAWEAP=b(2000,-25,"production",2),
NARADR=b(1000,-50,"radar",1,{powered=true}),
NATECH=b(2000,-100,"tech",1),
NADEPT=b(800,-20,"repair",2),
NAINDP=b(2500,-100,"economy",2),
NALASR=b(500,0,"defense",1,{powered=false,vs={inf=1,arm=1},range=5.5}),
NAFLAK=b(1000,-50,"defense",1,{powered=true,vs={air=2},range=12}),
TESLA=b(1500,-75,"defense",2,{powered=true,vs={inf=2,arm=2},range=7}),
NABNKR=b(500,0,"defense",2,{powered=false}),

YACNST=b(3000,0,"conyard",3),
YAPOWR=b(600,150,"power",1),
YAREFN=b(1750,0,"refinery",2),
YABRCK=b(500,-10,"production",1),
YAWEAP=b(2000,-25,"production",2),
NAPSIS=b(1000,-50,"radar",1,{powered=true}),
YATECH=b(2000,-100,"tech",1),
YADEPT=b(800,-25,"repair",2),
YAGRND=b(600,-50,"economy",2),
YAGGUN=b(1000,-50,"defense",1,{powered=true,vs={inf=2,air=2},range=6}),
YAPSYT=b(1500,-100,"defense",2,{powered=true,vs={inf=2,arm=2},range=7}),
NATBNK=b(400,0,"defense",2,{powered=false}),
}



K.killValue={
GAWEAP=30,NAWEAP=30,YAWEAP=30,
GADEPT=22,NADEPT=22,YADEPT=22,
GAREFN=20,NAREFN=20,YAREFN=20,
GACNST=26,NACNST=26,YACNST=26,
GATECH=18,NATECH=18,YATECH=18,
GAPILE=12,NAHAND=12,YABRCK=12,
GAAIRC=10,NARADR=10,NAPSIS=10,
GAPOWR=12,NAPOWR=10,NANRCT=22,YAPOWR=10,
GAOREP=14,NAINDP=14,YAGRND=10,
GTGCAN=24,TESLA=14,ATESLA=14,YAPSYT=14,
GAPILL=8,NALASR=8,YAGGUN=10,NASAM=6,NAFLAK=6,
}


K.factions={
allied={
yard="GACNST",mcv="AMCV",power="GAPOWR",refinery="GAREFN",
barracks="GAPILE",factory="GAWEAP",radar="GAAIRC",tech="GATECH",
depot="GADEPT",miner="CMIN",tank="MTNK",dog="ADOG",
rifle="E1",aaVeh="FV",aaInf="GGI",flak="FV",
artillery="SREF",heavyTank="BFRT",techArmor="MGTK",cannon="GTGCAN",
air="ORCA",engineer="ENGINEER",
baseAA="NASAM",baseDefense="GAPILL",powerDefense="ATESLA",
buildOrder={"GAPOWR","GAREFN","GAPILE","GAWEAP","GAREFN","GAAIRC","GATECH","GADEPT"},
},
soviet={
yard="NACNST",mcv="SMCV",power="NAPOWR",refinery="NAREFN",
barracks="NAHAND",factory="NAWEAP",radar="NARADR",tech="NATECH",
depot="NADEPT",miner="HARV",tank="HTNK",dog="DOG",
rifle="E2",aaVeh="HTK",aaInf="FLAKT",flak="HTK",
artillery="V3",heavyTank="APOC",engineer="SENGINEER",
baseAA="NAFLAK",baseDefense="NALASR",powerDefense="TESLA",
buildOrder={"NAPOWR","NAREFN","NAHAND","NAWEAP","NAREFN","NARADR","NATECH","NADEPT"},
},
yuri={
yard="YACNST",mcv="PCV",power="YAPOWR",refinery="YAREFN",
barracks="YABRCK",factory="YAWEAP",radar="NAPSIS",tech="YATECH",
depot="YAGRND",miner="SMIN",tank="LTNK",dog="BRUTE",
rifle="INIT",aaVeh="YTNK",aaInf=nil,flak="YTNK",
artillery="TELE",heavyTank="MIND",engineer="YENGINEER",
baseAA="YAGGUN",baseDefense="YAGGUN",powerDefense="YAPSYT",


buildOrder={"YAPOWR","YAREFN","YABRCK","YAWEAP","YAREFN","NAPSIS","YATECH","YAGRND"},
},
}


K.countryByUnique={
GTGCAN="france",SNIPE="britain",TNKD="germany",BEAG="korea",
TTNK="russia",DESO="iraq",TERROR="cuba",DTRUCK="libya",
}


function K.unitInfo(d)
if not d then return nil end
local h=K.units[d]
if h then return h end
return nil
end


function K.roleOf(i,d)
local h=K.unitInfo(i)
if h then return h.role end
if d=="infantry"then return"brawler"end
if d=="aircraft"then return"aircraft"end
if d=="vehicle"then return"brawler"end
return"brawler"
end

return K
end

__modules["lib.macro"] = function()










local A=require("lib.util")
local K=require("lib.knowledge")
local aL=require('lib.ops')
local aD=require('lib.strategy')

local ax={}



function ax.exposedOre(s,c,m)
if not s.oreGuards then
local h={}
for _,e in ipairs(s.contacts)do
local f=K.units[e.type]or K.bldgs[e.type]
local l=f and f.vs and f.vs.arm or 0
local i=e.category=='vehicle'or e.category=='naval'or e.category=='aircraft'or K.targetClass(e)=='air'
if l>=2 or i and(l>0 or not f)or e.category=='building'and l>0 then
local j=(f and f.range or 5)+(i and 3 or 1)
h[# h+1]={x=e.x,y=e.y,r2=j*j}
end
end
s.oreGuards=h
end
local h,i=m.x-c.x,m.y-c.y
local f=math.max(1,h*h+i*i)
for _,g in ipairs(s.oreGuards)do
local t=math.max(0,math.min(1,((g.x-c.x)*h+(g.y-c.y)*i)/f))
if A.dist2(c.x+t*h,c.y+t*i,g.x,g.y)<=g.r2 then return true end
end
return false
end





local function aE(s,f)
if s.frame-f.scan<100 then return end
f.scan=s.frame
local l=f.home
if not l then return end


local m={}
for _,p in pairs(f.oreMap)do
local k=A.cell(math.floor(p.x/8),math.floor(p.y/8))
local b=m[k]or{x=0,y=0,n=0,gems=0,key=k}
local w=p.gems and 2 or 1
b.x,b.y,b.n=b.x+w*p.x,b.y+w*p.y,b.n+1
b.gems=b.gems+w-1
m[k]=b
end
f.ore={}
local q,c=math.huge,-math.huge
f.oreCentroid,f.expansionOre=nil,nil
for _,b in pairs(m)do
b.x,b.y=b.x/(b.n+b.gems),b.y/(b.n+b.gems)
f.ore[# f.ore+1]=b
local d=A.between(l,b)
local i=ax.exposedOre(s,l,b)
b.bias=(i and 40 or 0)-8*b.gems/b.n
local r=d+b.bias-math.min(b.n,16)*0.25
if r<q or r==q and b.key<f.oreCentroid.key then q,f.oreCentroid=r,b end
local h=40
for _,ref in ipairs(s.buildings)do
if ref.type==f.faction.refinery then h=math.min(h,A.between(ref,b))end
end
local j=math.min(h,24)-d*0.55+math.min(b.n,24)*0.35-b.bias
if not i and h>=9 and(j>c or j==c and b.key<f.expansionOre.key)then
c,f.expansionOre=j,b
end
end
end



local function az(s,f)
local h=f.home
local q,r=A.direction(s.rally.x-h.x,s.rally.y-h.y)

local c,m
for _,e in ipairs(s.contacts)do
if e.category=="building"then
local i=K.bldgs[e.type]
if i and i.kind~='dock'and i.kind~="other"then
local v=aL.buildingScore(e,s,f)
if not m or v>m then c,m=e,v end
end
end
end





for _,e in ipairs(s.contacts)do
local i=K.units[e.type]
if i and i.role=="miner"then
f.enemyOre={x=e.x,y=e.y,frame=s.frame}
end
end
if not c and not f.enemy then
for _,rec in pairs(f.enemyBldgs)do
local v=aL.buildingScore(rec,s,f)
if(K.bldgs[rec.type]or{}).kind~='dock'and(not m or v>m)then c,m=rec,v end
end
end
if c then f.enemy={x=c.x,y=c.y,frame=c.frame or s.frame}end


if f.enemyOre and s.frame-f.enemyOre.frame<500 and not c then
return f.enemyOre,A.direction(f.enemyOre.x-h.x,f.enemyOre.y-h.y)
end





local i=f.enemy
if not i then
local l=math.max(11,A.between(h,s.rally))
local j=s.frame>4600 and(math.floor((s.frame-4600)/480)%3-1)*12 or 0
i={x=s.rally.x+q*l-r*j,y=s.rally.y+r*l+q*j}
end
return i,A.direction(i.x-h.x,i.y-h.y)
end



function ax.plan(s,aN,h,R)
if not h.home then
if s.yard then h.home={x=s.yard.x+1,y=s.yard.y+1}
elseif s.mcv then h.home=s.mcv end
end
local D=h.home
if not D then return nil end


if s.yard and not h.settled then
if A.between(D,s.yard)>3 then h.home={x=s.yard.x+1,y=s.yard.y+1}end
h.settled=true
end

aE(s,h)
local aC,dx,dy=az(s,h)
local T=s.cash.credits
local function f(t)return s.count[t]or 0 end
local c=R
local z=aD.plan(s,h,R)
s.agenda=z
if h.lastScouts~=z.scouts or z.ready and(h.lastGoal~=z.goal or s.frame>=(h.planLog or 0))then
A.log(aN,'strategy',z.goal,'cash',T,'owed',math.floor(z.debt),'available',math.floor(z.budget),
'own/opp',math.floor(z.own.army),math.ceil(z.rival.future),'guard/wave/scouts',z.guard,z.wave,z.scouts)
h.lastGoal,h.planLog,h.lastScouts=z.goal,s.frame+600,z.scouts
end





if h.radarOffered and h.radarOffered~=R.radar then
c=setmetatable({radar=h.radarOffered},{__index=R})
end
local O=not s.yard or f(c.factory)==0




local af=A.between(D,s.rally)*2
for _,b in pairs(h.enemyBldgs)do
local i=K.bldgs[b.type]
if i and(i.kind=='production'or i.kind=='conyard')then af=math.min(af,A.between(D,b))end
end
local H=R==K.factions.allied and af>=56
and f(c.refinery)>0 and f(c.barracks)>0


local aJ=s.center
local S
for _,b in ipairs(s.cannons)do
if not S or A.between(b,aC)<A.between(S,aC)then S=b end
end
local as=aJ or s.rally
local L={x=as.x-dx*2,y=as.y-dy*2}
if S and A.between(S,aC)>12 then
L={x=S.x+dx*6,y=S.y+dy*6}
end







local j={}
if s.gunBuy then j[s.gunBuy]={112,s.gunCost+650}end
local U=s.cash.powerOutput-s.cash.powerDrain




h.tanksBuilt=h.tanksBuilt or 0
local ag=# s.tanks
if ag>(h.tankHighWater or 0)then
h.tanksBuilt=h.tanksBuilt+(ag-(h.tankHighWater or 0))
end
h.tankHighWater=math.max(h.tankHighWater or 0,ag)
if h.tanksBuilt>=2 or(h.tankProduceOrders or 0)>=3 then h.firstWave=true end


local B,C=nil,0
local function I(i,l)

if not B and i and f(i)==0 and(s.queued[i]or 0)==0 then
B,C=i,l
end
end

if f(c.power)==0 or U<0 then j[c.power]={135,400}end
if f(c.refinery)==0 then j[c.refinery]={133,950}end
if f(c.barracks)==0 then j[c.barracks]={129,400}end
if f(c.factory)==0 then j[c.factory]={131,1200}end





if f(c.power)==0 then
I(c.power,800)
j[c.power]={122,800}
end
if f(c.power)>0 then
if f(c.refinery)==0 then
I(c.refinery,2000)
j[c.refinery]={121,2000}
end
if f(c.factory)==0 and f(c.refinery)>0 then
I(c.factory,2000)
j[c.factory]={120,2000}
end
if f(c.barracks)==0 and f(c.refinery)>0 then
j[c.barracks]={110,500}
end
end


if f(c.factory)>0 and f(c.miner)==0 then j[c.miner]={111,650}end




















local i=f(c.miner)+(R==K.factions.yuri and f(c.refinery)or 0)


local V=false
for _,p in ipairs(s.production)do
if p.category=="vehicle"and p.state=="paused"then
V=true
break
end
end
if h.recovering then
if i>=(h.recoveryTarget or 99)then h.recovering=nil end







if h.recoverySince and s.frame-h.recoverySince>3500 then
h.recovering=nil





h.recoveryCooldown=s.frame+2000
end
end
if not h.recovering and f(c.factory)>0
and not(h.recoveryCooldown and s.frame<h.recoveryCooldown)then
if V and i<4 and(T<1400 or i<2)then
h.recovering=true
h.recoverySince=s.frame
h.recoveryTarget=i+1
elseif i<2 and T<1400 then
h.recovering=true
h.recoverySince=s.frame
h.recoveryTarget=math.max(2,i+1)
end
end
local q=h.recovering and f(c.factory)>0

local r=0
for _,e in ipairs(s.contacts)do
if e.type=="TNKD"or e.type=="TTNK"then r=r+1 end
end



h.armorSpecHigh=math.max(h.armorSpecHigh or 0,r)








local ak=(r>=2 or h.armorSpecHigh>=2)and f(c.miner)>=3










local m=false
for _,e in ipairs(s.contacts)do
if A.between(e,D)<32 and(e.type=='DRON'or e.type=='HTNK'or e.type=='MTNK'or e.type=='LTNK')then
h.armorAlarm=s.frame+640
if e.type=='DRON'then h.droneAlarm=s.frame+480 end
end
if e.category~="building"and A.between(e,h.home)<18 then
m=true
end
end
local P=s.frame<(h.armorAlarm or 0)and# s.tanks<4














local aA=h.firstWave and i>=3
and(not q or ak)
and(not m or ak)



local aF=R==K.factions.allied and(h.failedRaids or 0)>=2
and f(c.factory)>0 and i>=1 and not m
if aF or(H and not O and i>=2 and not m)then aA=true end










local aB=I
I=function(l,E)
if m then return end
aB(l,E)
end
if aA and f(c.radar)==0 then


j[c.radar]={H and 127 or 118,1000}
I(c.radar,1000)
end








local an=(c.cannon and f(c.cannon)>0)
or(c.air and f(c.air)>0)
local aq=h.armorSpecHigh>=2 and not an
if z.ready and f(c.tech)>0 and f(c.depot)==0 and not m and not aq then
j[c.depot]={99,800}
end

local ae=(s.queued[c.miner]or 0)>0
local au=f(c.refinery)
local ac=(s.queued[c.refinery]or 0)>0
local M=i>=2 or f('CAOILD')>=2


if f(c.factory)>0 and au==1
and not ac and not m and not P and(h.firstWave or M and h.expansionOre)then
j[c.refinery]={117,1600}



if not B and not m then B,C=c.refinery,2000 end
end



local ao=f('CAOILD')>=2 and f(c.refinery)>0 and i>=1
if ao and# s.tanks<4 and not m and not h.expansionOre then
if B==c.refinery then B,C=nil,0 end
j[c.refinery]=nil
end













local av=R==K.factions.yuri and math.min(5,au+(h.expansionOre and 1 or 0))or math.floor(au*2.5)









local am=(c.cannon and f(c.cannon)>0)
or(c.air and f(c.air)>=2)
or(c.aaInf and(s.count[c.aaInf]or 0)>=4)
local W=(r>=2 or s.air>=2)and f(c.radar)>0 and h.firstWave
and not am and not q


if au>=2 and h.expansionOre and i>=av-1
and au<4 and not ac and not m and not P and not q then






j[c.refinery]={119,1700}
if not B and not m then B,C=c.refinery,2000 end
end


if not q and f(c.factory)>0 and au>=1 then
local l=ac and 1 or 0
if i+l<av and not ae then
if i<2 and not m then j[c.miner]={130,1200}
elseif(not P and not m)or i<2 then j[c.miner]={110,1400}end
end
end
if q then
j[c.miner]={i<2 and not m and 130 or 125,1200}






if not ae then
C=math.max(C,1400)
if not B then B=c.miner end
end
end







local l=0
for _,e in ipairs(s.contacts)do
if e.type=="TNKD"or e.type=="TTNK"then l=l+1 end
end

















if s.air>0 then h.airSeen=s.frame end
local F=math.max(s.air,h.airSeen and s.frame-h.airSeen<480 and 1 or 0)







local ab=h.firstWave and f(c.miner)>=3 and not q
if c.aaInf and(F>0 or(K.units[c.aaInf].vs.arm or 0)>=2 and(l>=2 or ab))then






local E=math.min(8,math.max(F==1 and 2 or 3,math.max(l,F)*2))
if ab and l<2 and F<2 then E=math.min(E,3)end



if W then E=math.max(E,5)end
if(s.count[c.aaInf]or 0)<E then
j[c.aaInf]={112,420}
end
end
if c.rifle and# s.tanks>=2 and not q then
local E=math.min(4,# s.tanks)
if l>=2 then E=math.min(8,l*2)end
if(s.count[c.rifle]or 0)<E then
j[c.rifle]={l>=2 and 108 or 88,l>=2 and 130 or 200}
end
end










local Y=5
if i>=3 then Y=7 end
if i>=4 then Y=11 end



if W then Y=math.min(Y,2)end





if# s.tanks<Y then
j[c.tank]={q and 98 or 104,q and 720 or 520}
end
if ao and# s.tanks<4 and r<2 and not q then
j[c.tank]={116,580}
end



if P and i>=2 and r<2 then
j[c.tank]={121,600}
if s.offered.SHK and f('SHK')<2 then j.SHK={118,550}end
if s.frame<(h.droneAlarm or 0)and f(c.baseDefense)==0 then j[c.baseDefense]={122,520}end
end










if c.air and f(c.radar)>0 and h.armorSpecHigh>=2 then
local E=0
for _,u in ipairs(s.units)do
if u.type==c.air then E=E+1 end
end
E=E+(s.queued[c.air]or 0)
if E<4 then
j[c.air]={112,1200}
end
end
if R==K.factions.allied and f(c.radar)>0 and not m then
local E=0
for _,e in ipairs(s.contacts)do
local G=K.units[e.type]or K.bldgs[e.type]
if G and G.vs and(G.vs.air or 0)>0 then E=E+1 end
end
if E<2 and f('JUMPJET')<(M and((aF or H)and 5 or 3)or 1)then
j.JUMPJET={H and 125 or 113,620}
end
end



if H and s.threatMix.inf>0 and F==0 and not m and f(c.rifle)<1 and f(R.engineer)>0 then
j[c.rifle]={101,220}
end



















local X,Z=0,0
for _,e in ipairs(s.contacts)do
if K.targetClass(e)=='inf'and h.home then
local d=A.between(e,h.home)
if d<50 then X=X+1 end
if d<26 then Z=Z+1 end
end
end
h.infThreatHigh=math.max(h.infThreatHigh or 0,X)
if c.dog then







local E=z.scouts
local G=Z>=3
if G then E=math.min(5,math.max(E,Z))end




if W then E=math.min(E,f(c.dog))end
if f(c.dog)<E then
local J=f(c.dog)==0
local N=J and 107 or 98
if G then N=110 end
j[c.dog]={N,J and 165 or(G and 120 or 370)}
end
end












if f(c.factory)>0 then
local G=F
local J=0
if G>0 then
J=math.min(4,G+1)
elseif c.flak=='FV'and M and not q and not m and z.scouts>0 then



for _,b in pairs(h.enemyBldgs)do
if b.type=='GAAIRC'or b.type=='AMRADR'then J=1;break end
end
elseif X>=3 and c.flak
and K.units[c.flak]and(K.units[c.flak].vs.inf or 0)>=2 then

J=1
end
local E=c.flak and f(c.flak)-s.repairCount or 0
if h.gunner and s.own[h.gunner.car]and not K.gunnerModes[h.gunner.mode].vs.air then
E=E-1
end
if J>0 and E<J and c.flak then
j[c.flak]={G>0 and 115 or 108,600}
end




if c.techArmor and f(c.tech)>0 and# s.tanks>=3 then
if f(c.techArmor)<2 then
j[c.techArmor]={100,1100}
end
end

if c.artillery and f(c.radar)>0 and# s.tanks>=3
and(not c.techArmor or f(c.techArmor)>=1)then
local N=s.vehicles>=4 and 2 or 1
if f(c.artillery)<N then
j[c.artillery]={92,800}
end
end



if h.poweredDefenses>=2 and# s.tanks>=2 and i>=3 and not m
and(c.artillery=='SREF'or c.artillery=='V3')and f(c.artillery)<2 then
j[c.artillery]={118,1300}
end





if c==K.factions.allied and# s.tanks>=5 and s.repairCount==0 and f("FV")>0
and f("ENGINEER")==0 and(s.air==0 or f("FV")>=2)then
j.ENGINEER={96,850}
end
end




local N,ad
if s.air>=2 and c.baseAA and f(c.baseAA)==0 and f(c.power)>0 then
for _,e in ipairs(s.contacts)do
if K.targetClass(e)=='air'then
for _,b in ipairs(s.buildings)do
if b.type==c.power or b.type==c.refinery or b.type==c.factory then
local d=A.between(e,b)
if d<=17 and(not ad or d<ad)then N,ad=b,d end
end
end
end
end
if N and s.air>f(c.flak)-s.repairCount then
if U>=50 then j[c.baseAA]={131,800}
else j[c.power]={131,650}end
end
end







local ap=R.baseDefense










if ap and Z>=3 and f(ap)<2 and not O
and not q and h.firstWave
and(s.count[c.barracks]or 0)>0 then
j[ap]={116,560}
end









local ar=0
if c.cannon and h.cannonOffered and h.firstWave and f(c.miner)>0 and not O
and f(c.radar)>0 and not q then
local E=(# s.tanks>=5 or l>=2)and 2 or 1
if f(c.cannon)<E then
if U>=130 then
j[c.cannon]={113,1500}
I(c.cannon,2000)
else



if not j[c.power]or j[c.power][1]<117 then j[c.power]={117,800}end
I(c.power,800)
end
end
end






local ah=c.powerDefense
if ah and l>=2 and f(c.radar)>0
and f(ah)<2 and not O and not q then
j[ah]={111,1600}
if U<100 and not j[c.power]then j[c.power]={110,760}end
end




local ai=R.engineer
if ai and f(c.barracks)>0 then
local E=s.availableSites or 0
local Q=h.enemy and s.frame-h.enemy.frame<1000 and not m
and s.frame>=(h.raidCooldown or 0)
local G=A.between(D,s.rally)>=28 and s.frame<2600 and f(c.dog)>0


local J=math.min(f(c.factory)>0 and 2 or 1,math.max(E,(Q or G)and 1 or 0))
if s.secondClaim and not m and T>2200 and s.frame>=(h.raidCooldown or 0)then J=2 end
if h.lift and h.lift.boarded and E==0 then J=0 end
if s.wantLift and f(s.wantLift)==0 and(M or T>=2400)then j[s.wantLift]={129,600}end
if f(ai)<J and T>=(E>0 and 600 or 1300)and s.frame>=(h.nextEngineer or 0)then
j[ai]={E>0 and 128 or 124,500}
end
end
if(c.dog=='ADOG'or c.dog=='DOG')and f(c.dog)<z.scouts and(not h.sentScout or s.frame<1800 and T>2600)then
j[c.dog]={not h.sentScout and 127 or 126,200}
end



local J
if h.enemy then
for _,b in ipairs(s.buildings)do
if not s.siteAlias[b.id]and A.between(b,h.enemy)<17 and A.between(b,D)>15 then J=b break end
end
end










local G,al
if f('CAOILD')>=1 and R.baseDefense and T>=650 then
local aj
for _,site in pairs(h.sites)do
if site.owner=='own'then
local Q=false
for _,b in ipairs(s.buildings)do
local E=K.bldgs[b.type]
if E and E.kind=='defense'and A.between(b,site)<8 then Q=true break end
end
if not Q then
for _,e in ipairs(s.contacts)do
local aw=e.category=='infantry'or e.category=='vehicle'
if aw and e.type~='JUMPJET'and e.type~='COSMO'then
local E=K.units[e.type]
if not(E and E.role=='miner')then
local d=A.between(e,site)
local v=22-d+(site.type=='CAAIRP'and 4 or 0)
if e.category=='vehicle'then v=v+6 end
if d<17 and(not aj or v>aj)then
local vx,vy=A.direction(e.x-site.x,e.y-site.y)
G,aj={x=site.x+4*vx,y=site.y+4*vy},v
al=e.category=='vehicle'and E and(E.vs.arm or 0)>=2
end
end
end
end
end
end
end
if G then


if al and c.powerDefense and f(c.radar)>0 and U>=75
and f(c.powerDefense)<3 then
j[c.powerDefense]={120,1550}
elseif f(R.baseDefense)<3 then
j[R.baseDefense]={120,550}
end
end
end
if J and R.baseDefense and f(R.baseDefense)<3 and T>600 then





local Q=false
for _,b in ipairs(s.buildings)do
local E=K.bldgs[b.type]
if E and E.kind=='defense'and A.between(b,J)<8 then Q=true break end
end
if not Q then


local E=false
for _,e in ipairs(s.contacts)do
local aj=K.units[e.type]
if e.category=='vehicle'and aj and(aj.vs.arm or 0)>=2
and A.between(e,J)<17 then E=true break end
end
if E and c.powerDefense and f(c.radar)>0 and U>=75
and f(c.powerDefense)<3 then
j[c.powerDefense]={126,1550}
else
j[R.baseDefense]={126,500}
end
end
end


if J and f(c.barracks)==1 and T>1200 and f(c.factory)>0 then
j[c.barracks]={125,500}
end





for t,b in pairs(z.fund)do
if not j[t]or j[t][1]<=b[1]then j[t]=b end
end


local aw,ay
local function aK(a,p)
if not ay or p>ay then aw,ay=a,p end
end
local aj=O and f(c.refinery)>0 and 1120 or 0
local E=0
for _,pp in ipairs(s.production)do
if pp.category=='building'and pp.progress and pp.progress<100 then
local Q=K.bldgs[pp.type]
E=math.max(E,(Q and Q.cost or 1000)*(100-pp.progress)/100+200)
end
end
for _,a in ipairs(s.opening)do
if a.kind=="deploy"and s.mcv and a.unit==s.mcv.id then
aK(a,150)
elseif a.kind=="place"then
local x,y=a.x+1,a.y+1
local aG=(x-D.x)*dx+(y-D.y)*dy
local at=A.dist(x,y,D.x,D.y)
local p=140-at*1.5
if a.type==c.refinery then


if h.expansionOre and f(c.refinery)>=1 then
p=p-5*A.dist(x,y,h.expansionOre.x,h.expansionOre.y)
else
local Q=48
for _,o in ipairs(h.ore)do Q=math.min(Q,A.dist(x,y,o.x,o.y)+o.bias)end
p=p-4*Q
end
elseif a.type==c.radar or a.type==c.tech or a.type==c.depot then



p=145-at*3
elseif a.type==c.barracks or a.type==c.factory then
p=p+aG*2
if a.type==c.factory and at>9 and f(c.factory)==0 then p=p-at*4 end
elseif a.type==c.powerDefense and(G or J)then



local Q=G or J
p=139-A.dist(x,y,Q.x,Q.y)*3
elseif a.type==c.baseAA and N then
p=145-A.dist(x,y,N.x,N.y)*4
elseif a.type==c.cannon then
p=139-A.dist(x,y,L.x,L.y)*3
elseif R and a.type==R.baseDefense then







local Q,by=D.x+dx*9,D.y+dy*9
if h.oreCentroid then
local aH,aI=A.direction(h.oreCentroid.x-D.x,h.oreCentroid.y-D.y)
Q,by=D.x+aH*8,D.y+aI*8
end

local tx,ty,tn=0,0,0
for _,e in ipairs(s.contacts)do
if e.category~="building"then tx,ty,tn=tx+e.x,ty+e.y,tn+1 end
end
if tn>0 then
local aH,aI=A.direction(tx/tn-D.x,ty/tn-D.y)
Q,by=D.x+aH*9,D.y+aI*9
end
if J then Q,by=h.enemy.x,h.enemy.y end
if G then Q,by=G.x,G.y end
p=139-A.dist(x,y,Q,by)*3
end


aK(a,200+p*0.1)
elseif a.kind=="produce"and s.frame-h.openingOrder>=12 then
local p=j[a.type]




if not p and h.firstWave and not q and T>=1300 then
local ui=K.units[a.type]
if ui and(ui.role=='brawler'or ui.role=='artillery'or ui.role=='aa'or ui.role=='aircraft')and f(a.type)<2 then
local Q=s.threatMix
local n=Q.inf+Q.arm+Q.air+math.min(Q.bld,2)
if n>=2 then
local vs=ui.vs
local aG=((vs.inf or 0)*Q.inf+(vs.arm or 0)*Q.arm+(vs.air or 0)*Q.air+(vs.bld or 0)*math.min(Q.bld,2))/n
if aG>=1.3 then p={98+aG*5-math.min(3,ui.cost/700),ui.cost+300}end
end
end
end
local aM=a.category=="vehicle"and 2 or 1
if a.type==R.engineer and(s.availableSites or 0)>0 and f(R.engineer)==0 and T>=900 then aM=2 end
local aH=s.queued[a.type]or 0
local Q=p and p[2]+(a.type==c.dog and aj or 0)
if p and a.type==c.tank and# s.tanks>=2 then Q=Q+ar end











if p and a.category~="building"and E>0 then
local aG=K.units[a.type]
if not(aG and aG.role=="miner")then
if a.category=="vehicle"then
if Q<E then Q=E end
else



if Q<600 then Q=600 end
end
end
end





if p and C>0 and a.type~=B then
local aG=K.units[a.type]











local aI=aG and(aG.role=="miner"or p[1]>=110)
or N and a.type==c.baseAA or P and a.type==c.baseDefense
if not aI then Q=math.max(Q,C+250)end
end
if p and z.fund[a.type]==p then Q=p[2]
elseif p and z.ready and p[1]<110 and z.free<((K.units[a.type]or K.bldgs[a.type]or{}).cost or 800)then Q=math.huge end
if p and T>=Q and(s.lanes[a.category]or 0)<aM
and(a.type==c.tank or aH==0)then
aK(a,p[1])
end
end
end









local Q=z.attack
local aG={
x=D.x+dx*math.min(12,A.between(D,s.rally)*0.65),
y=D.y+dy*math.min(12,A.between(D,s.rally)*0.65),
}
return{
goal=aC,stage=aG,cannon=S,committed=Q,
build=aw,priority=ay or 0,emplacement=L,
airCoverNeeded=F>0,agenda=z,
savingGoal=C,savingFor=B,
}
end

return ax
end

__modules["lib.objectives"] = function()


local U=require('lib.util')
local K=require('lib.knowledge')
local M={}
local r=K.siteValue
local function F(c,e)
local b=U.cell(e.x,e.y)
if c.sites[b]then return b end

for k,p in pairs(c.sites)do
if p.type==e.type and U.dist2(e.x,e.y,p.x,p.y)<=2 then return k end
end
return b
end

function M.observe(s,b,c)
b.sites=b.sites or{}


if# c>=2 and s.frame<1400 then b.settlement=true end
s.siteAlias,s.siteClaims={},{}
local function f(e,g)
if not r[e.type]then return end
local k=F(b,e)
local p=b.sites[k]or{x=e.x,y=e.y,type=e.type,key=k}
p.owner,p.seen,p.alias=g,s.frame,e.id
b.sites[k],s.siteAlias[e.id]=p,p
end
for _,e in ipairs(c)do f(e,'neutral')end
for _,e in ipairs(s.contacts)do f(e,'enemy')end
for _,e in ipairs(s.buildings)do f(e,'own')end
for k,p in pairs(b.sites)do
if p.seen~=s.frame then p.alias=nil end
if p.owner=='own'and not p.alias then b.sites[k]=nil end
end
if s.frame>=(b.siteSweep or 0)and next(b.sites)then
b.siteSweep=s.frame+100
for _,t in ipairs(s.terrain or{})do
local k=U.cell(t.x,t.y)
local p=b.sites[k]
if p and not p.alias then b.sites[k]=nil end
end
end
end

function M.assign(s,b,m)
s.availableSites=0
for _,p in pairs(b.sites)do
p.risk=0
if p.owner~='own'then
for _,e in ipairs(s.contacts)do
if e.id~=p.alias and U.dist2(p.x,p.y,e.x,e.y)<64 and
(e.category~='building'or e.type=='GAPILL'or e.type=='NALASR'or e.type=='TESLA'or e.type=='ATESLA')then
p.risk=p.risk+24
end
end
end
if p.owner~='own'and s.frame>=(p.retry or 0)and p.risk<72
and not(b.siteBan and b.siteBan[p.key]and s.frame<b.siteBan[p.key])then s.availableSites=s.availableSites+1 end
end


for _,u in ipairs(s.units)do
if s.engineers[u.id]then
local h=b.units[u.id]
local p=b.sites[h.site]
if p and p.owner~='own'then
local d=U.between(u,p)
if d<h.bestSiteDist-1 then h.bestSiteDist,h.siteProgress=d,s.frame end
if s.frame-h.siteProgress>360 or(p.risk>=72 and d>6)
or(b.siteBan and b.siteBan[p.key]and s.frame<b.siteBan[p.key])then
print('obj abort',u.id,'ban',b.siteBan and b.siteBan[p.key],'frame',s.frame)
p.retry=s.frame+480;h.site=nil
else s.siteClaims[p.key]=u.id end
else h.site=nil end
end
end
for _,u in ipairs(s.units)do
if s.engineers[u.id]then
local h=b.units[u.id]
local c,f=nil,-math.huge


local g=false
if not h.site and b.lift and b.lift.eng==u.id then g=true end
if not h.site and not s.raidEngineer and(not b.lift or b.lift.phase=='pickup')and not(b.raidCooldown and s.frame<b.raidCooldown)then
for _,a in ipairs(s.orders[u.id]or{})do
local e=a.kind=='capture'and s.enemy[a.target]
local l=e and K.bldgs[e.type]
if l and(l.kind=='conyard'or l.kind=='production')and U.between(u,e)<38 then
g=true;s.raidEngineer=u.id;break
end
end
end
if not h.site and not g and not(h.target and s.enemy[h.target]and s.frame-h.sent<420)then
for k,p in pairs(b.sites)do
if p.owner~='own'and not s.siteClaims[k]and s.frame>=(p.retry or 0)and p.risk<72
and not(b.siteBan and b.siteBan[k]and s.frame<b.siteBan[k])then
local v=r[p.type]-U.between(u,p)-p.risk-(p.owner=='enemy'and 12 or 0)
if v>f or(v==f and k<c.key)then c,f=p,v end
end
end
end
if c then
h.site,h.bestSiteDist,h.siteProgress=c.key,U.between(u,c),s.frame
s.siteClaims[c.key]=u.id
end
end
end
end



function M.scouts(s,c,N,O)
local b={}
local o=s.agenda.scouts
local f={}
s.patrolReserved=f
for id in pairs(s.engineers)do

local h=c.units[id]
if h and h.target and s.own[h.target]and s.own[h.target].type=='FV'and s.frame-h.sent<160 then f[h.target]=true end
if s.repairCount==0 then
for car in pairs(s.boards[id]or{})do
local v=s.own[car]
if v and v.type=='FV'and(s.air==0 or s.count.FV>1)then
for _,t in ipairs(s.units)do
if t.category=='vehicle'and(t.health or 100)<75 and U.between(t,v)<14 then f[car]=true;break end
end
end
end
end
end
if c.lift then f[c.lift.car]=true end
if c.gunner then f[c.gunner.car]=true end
local I,w
for _,u in ipairs(s.units)do
if not s.engineers[u.id]and not s.medics[u.id]then
if(u.type=='ADOG'or u.type=='DOG')and# b<o then b[# b+1]=u
elseif u.type=='FV'and not I and not f[u.id]and not s.unloads[u.id]then I=u
elseif u.type=='JUMPJET'and not w then w=u end
end
end
if# b>0 then c.sentScout=true end
if w and# b<o then b[# b+1]=w end
if I and# b<o then b[# b+1]=I end
local l={}
for _,u in ipairs(b)do l[u.id]=true end
for _,u in ipairs(s.units)do
if not l[u.id]then c.units[u.id].scoutGoal=nil end
end
if# b==0 then return end
c.explored=c.explored or{}
local m=c.explored
if s.frame>=(c.nextSurvey or 0)then
c.nextSurvey=s.frame+64
for _,p in ipairs(s.terrain)do m[U.cell(math.floor(p.x/8),math.floor(p.y/8))]=true end
end
local B,E=U.direction(s.rally.x-c.home.x,s.rally.y-c.home.y)
if B==0 and E==0 then B=1 end
for i,u in ipairs(b)do
local h=c.units[u.id]
local n=i==1 and-1 or 1



local C=U.between(c.home,s.rally)<28
local G=u.type=='ADOG'or u.type=='DOG'
local D=G and s.frame<3200 and i==1 and c.enemy and s.frame-c.enemy.frame<700 and next(s.engineers)
local z=not s.center and i==1 and s.frame>=1150 and s.frame<3600 and not c.settlement and not next(c.sites)
local g=s.agenda and s.agenda.scout
if g and i==1 and U.between(u,g)>12 then
local q,A=U.direction(c.home.x-g.x,c.home.y-g.y)
h.scoutGoal={x=g.x+q*8,y=g.y+A*8};h.legStart=s.frame
elseif D and U.between(u,c.enemy)<18 then


local q,A=U.direction(c.home.x-c.enemy.x,c.home.y-c.enemy.y)
h.scoutGoal={x=c.enemy.x+q*5,y=c.enemy.y+A*5}
h.legStart,h.scoutFrame=s.frame,s.frame
elseif not h.scoutGoal then
local q=i==2 and math.min(44,U.between(c.home,s.rally)*1.6+8)or i==3 and-12 or 12
if G and(z or C and not s.center and s.frame<2200)then
local A=U.between(c.home,s.rally)*1.6+8
h.scoutGoal={x=c.home.x+B*A-E*10*n,y=c.home.y+E*A+B*10*n}
else
h.scoutGoal={x=u.x+B*q-E*22*n,y=u.y+E*q+B*22*n}
end
h.legStart=s.frame
elseif U.between(u,h.scoutGoal)<5 or s.frame-(h.legStart or 0)>340 or(s.frame-h.moved>96 and s.frame-(h.legStart or 0)>80)then
local A,q


h.tried=h.tried or{}
local H=h.scoutGoal
h.tried[U.cell(math.floor(H.x/8),math.floor(H.y/8))]=s.frame
for x=math.max(0,math.floor(u.x/8)-4),math.min(63,math.floor(u.x/8)+4)do
for y=math.max(0,math.floor(u.y/8)-4),math.min(63,math.floor(u.y/8)+4)do
local k=U.cell(x,y)
if not m[k]and(not h.tried[k]or s.frame-h.tried[k]>1500)and
(m[k-512]or m[k+512]or m[k-1]or m[k+1])then
local J,L=x*8+4,y*8+4
local v=-U.dist(u.x,u.y,J,L)-0.28*U.dist(c.home.x,c.home.y,J,L)
for j,other in ipairs(b)do
if i~=j then v=v+0.36*math.min(40,U.dist(J,L,other.x,other.y))end
end
if not q or v>q then q,A=v,{x=J,y=L}end
end
end
end
h.scoutGoal=A or{x=s.rally.x-E*16*n,y=s.rally.y+B*16*n}
h.legStart=s.frame
end
h.scoutFrame=s.frame
end
end

return M
end

__modules["lib.ops"] = function()








local j=require("lib.util")
local K=require("lib.knowledge")

local g={}



local function b(s,d)
local a={}
local c={}
for _,e in ipairs(s.contacts)do
if e.category=="building"then
a[e.type]=(a[e.type]or 0)+1
c[j.cell(e.x,e.y)]=true
end
end
for key,rec in pairs(d.enemyBldgs)do
if not c[key]and s.frame-rec.frame<3000 then
a[rec.type]=(a[rec.type]or 0)+1
end
end
return a
end


local function c(h)
local a,d=0,0
for t,n in pairs(h)do
local f=K.bldgs[t]
if f then
if f.kind=="defense"and f.powered then a=a+n end
if f.kind=="power"then d=d+n end
end
end
return a,d
end



function g.buildingScore(e,s,i)
local h=i._enemyBldgCounts
local k=K.killValue[e.type]or 8
local a=k
local d=K.bldgs[e.type]

if d then


if d.kind=="production"and h[e.type]==1 then
a=a+14
end

if d.kind=="repair"and h[e.type]==1 then
a=a+8
end




if d.kind=="power"then
local l,f=i.poweredDefenses,i.powerPlants
if l>=2 and f<=3 then
a=47+math.min(6,l)*3-f*2
elseif l>=1 and f<=2 then
a=20
else
a=8
end
end


if d.kind=="defense"and d.powered then
local l,f=i.poweredDefenses,i.powerPlants
if f<=2 and l>=2 then
a=a-8
end
end


end


local f=s.center or s.rally or i.home or{x=0,y=0}
a=a-j.between(e,f)*0.55

return a
end



function g.attackWindow(s,f)

local a=f.waves[# f.waves]
if not a then return true end
local d=s.frame-a
return d>700 and d<2600
end


function g.noteThreats(s,a)
local d=a.home
if not d then return end
for _,e in ipairs(s.contacts)do
if e.category~="building"and j.between(e,d)<20 then
local f=a.waves[# a.waves]
if not f or s.frame-f>400 then
a.waves[# a.waves+1]=s.frame
end
break
end
end
end


function g.threatProfile(s,h)
local f=s.air
local a=0
local d=0
for _,e in ipairs(s.contacts)do
if e.type=="APOC"or e.type=="MIND"or e.type=="BFRT"then a=a+1 end
if e.type=="V3"or e.type=="SREF"or e.type=="MAGG"or e.type=="ZEP"then d=d+1 end
if e.type=="ZEP"or e.type=="DISK"or e.type=="BPLN"or e.type=="BEAG"then f=f+2 end
end
return{air=f,heavy=a,artillery=d,foot=s.foot}
end


function g.update(s,a)
a._enemyBldgCounts=b(s,a)
a.poweredDefenses,a.powerPlants=c(a._enemyBldgCounts)
g.noteThreats(s,a)

local d,f,n=0,0,0
for _,e in ipairs(s.contacts)do
if e.category~="building"then
d,f,n=d+e.x,f+e.y,n+1
end
end
if n>=3 then
a.enemyMain={x=d/n,y=f/n,frame=s.frame,count=n}
end
end

return g
end

__modules["lib.squad"] = function()















local f=require("lib.util")
local K=require("lib.knowledge")

local g={}


local function D(u,l)
local j=K.units[u.type]
local o=(u.health or 100)/100
local k
if not j then
k=1.2
elseif j.role=="brawler"then
k=j.cost/550
elseif j.role=="aa"then
k=0.7
elseif j.role=="aircraft"then
k=j.cost/500
elseif j.role=="artillery"then
k=0.9
elseif j.role=="flanker"then
k=0.5
elseif j.infantry then
k=0.35
else
k=0.6
end
return k*(0.35+0.65*o)
end

g.unitPower=D


function g.enemyPowerAt(s,x,y,o)
local j=0
local q=o*o
for _,e in ipairs(s.contacts)do
local k=K.units[e.type]
local r=f.dist2(x,y,e.x,e.y)
if e.category~="building"and r<=q then
local p
if k and k.role=="brawler"then p=k.cost/550
elseif k and k.role=="flanker"then p=0.5
elseif e.category=="infantry"then p=0.15
elseif e.category=="aircraft"then p=1.0
else p=0.9 end
j=j+p*((e.health or 100)/100)
elseif e.category=="building"and r<=q then

local l=K.bldgs[e.type]
if l and l.kind=="defense"then
j=j+(l.powered and 2.2 or 1.2)
end
end
end
return j
end

function g.armyPower(k,s,l)
local j=0
for _,id in ipairs(k)do
local u=s.own[id]
if u then j=j+D(u,l)end
end
return j
end



function g.shouldFight(w,s,r,x,y,l)
local q=g.armyPower(w,s,r)
local o=g.enemyPowerAt(s,x,y,14)
if o<=0.01 then return true end





local j=0
if r.home then
for _,b in ipairs(s.buildings or{})do
local k=K.bldgs[b.type]
if k and k.kind=="defense"then
local d=f.dist(x,y,b.x,b.y)
if d<=10 then j=j+(k.powered and 2.2 or 1.2)end
end
end
end
q=q+j
local k=q/o



if l=="defense"then return true end
if l=="harass"then return k>1.7 end





return k>1.45
end



local function H(s,r)
local z=r.oreCentroid or r.home
local o={}
for _,u in ipairs(s.units)do
if(K.units[u.type]or{}).role=='miner'then o[# o+1]=u end
end
local k={}
for _,e in ipairs(s.contacts)do
local l=K.targetClass(e)
local w=l=='bld'and(K.bldgs[e.type]or{}).kind
if l~='bld'or w=='defense'or w=='refinery'then
local q,d=z,f.between(e,z)
for _,m in ipairs(o)do
local j=f.between(e,m)
if j<d then q,d=m,j end
end
local A=f.between(e,r.home)
local j=d<=12 or w~='refinery'and A<24
if j or l=='air'then
local v=j and math.max(30-d*1.5,20-A)or-100
if not k[l]or v>k[l].value then
k[l]={anchor=j and(A+4<d and r.home or q)or z,
target=j and e or nil,value=v}
end
end
end
end
if k.air then r.airWatch=s.frame+240
elseif s.frame<(r.airWatch or 0)then k.air={anchor=z}end
return k
end
























local function I(s,l,C,P,Q,R)
l.sites=l.sites or{}
local E=l.home
if not E then return{}end





local z=false
for _,e in ipairs(s.contacts)do
if e.category~="building"and f.between(e,E)<16 then z=true break end
end
local A=(s.cash.powerOutput or 0)-(s.cash.powerDrain or 0)<0




l.siteBan=l.siteBan or{}
local o={}
for key,p in pairs(l.sites)do
if p.owner then
local G=f.dist(p.x,p.y,E.x,E.y)



if G>14 then


local j,q,J,L,M,B=0,0,0,0,0,nil
local N=math.huge
for _,e in ipairs(s.contacts)do
local k=K.units[e.type]
local w=k and k.role=="miner"
if e.category~="building"and not w then
local d=f.dist(e.x,e.y,p.x,p.y)
if d<=15 then
q=q+1
local r=K.targetClass(e)
if r=='arm'then J=J+1
elseif r=='inf'then L=L+1
elseif r=='air'then M=M+1 end
local F
if r=='inf'then F=0.15
elseif r=='air'then F=1.0
elseif k and k.role=="brawler"then F=k.cost/550
elseif k and k.role=="flanker"then F=0.5
else F=0.9 end
j=j+F*((e.health or 100)/100)
if d<N then B,N=e,d end
end
elseif e.category=="building"then





local r=K.bldgs[e.type]
if r and r.kind=="defense"and f.dist(e.x,e.y,p.x,p.y)<=13 then
j=j+2.2
q=q+1
end
end
end



local k=0
for _,b in ipairs(s.buildings or{})do
local r=K.bldgs[b.type]
if r and r.kind=="defense"and f.dist(b.x,b.y,p.x,p.y)<=8 then
k=k+(r.powered and 2.2 or 1.2)
end
end




local O=K.siteValue[p.type]or 30
local r=q>0 and 2 or(O>=42 and 1 or 0)
if k>=1.2 then r=math.max(0,r-1)end






local w=2*1.35+k
if j>w*1.6 then



if not l.siteBan[key]or s.frame>=l.siteBan[key]-1100 then
l.siteBan[key]=s.frame+1400
if s.frame>=(p.retry or 0)then p.retry=s.frame+1400 end
print('siteguard ban',key,'power',j,'cap',w,'owner',p.owner)
end
r=0
end



if r>0 and s.terrain then
local F=0
for _,t in ipairs(s.terrain)do
if t.kind~=7 and f.dist2(t.x,t.y,p.x,p.y)<=30 then
F=F+1
if F>=2 then break end
end
end
if F<2 and# s.terrain>30 then r=0 end
end
if r>0 and p.owner=='own'and not z
and not(l.siteBan[key]and s.frame<l.siteBan[key])then
o[# o+1]={
key=key,site=p,need=r,target=B,
power=j,cover=k,
nArm=J,nInf=L,nAir=M,quiet=q==0,
score=(O>=50 and 20 or 10)+q*12-G*0.35,
}
end
end
end
end
table.sort(o,function(a,b)
if a.score~=b.score then return a.score>b.score end
return a.key<b.key
end)




local j=math.min(3,math.max(0,math.floor(C/3)+1))
for _,post in ipairs(o)do
if not post.quiet then j=math.min(3,j+1)break end
end
local q,k={},0
for _,post in ipairs(o)do
if# q>=2 or k>=j then break end



post.cap=math.min(post.need,j-k)
if A and post.quiet then post.cap=math.min(post.cap,1)end
k=k+post.cap
q[# q+1]=post
end
return q
end





local function F(j,q,s,A,w)
local r={}
local function z(u)
local k=K.units[u.type]
if not k then return 0.2 end
local l=k.vs or{}
if j.quiet then




return(l.inf or 0)*0.5+(l.arm or 0)*0.5+(l.air or 0)*0.3
+(k.infantry and 1.2 or 0)
end
return(l.arm or 0)*j.nArm+(l.inf or 0)*j.nInf
+(l.air or 0)*j.nAir+0.05
end
for _=1,w or j.cap do
local l,o,k
for i,id in ipairs(q)do
local u=s.own[id]
if u then
local d=f.dist(u.x,u.y,j.site.x,j.site.y)
local e=z(u)


if j.quiet or e>=1.0 then
local v=e*10-d*0.6
if not o or v>o then l,o,k=id,v,i end
end
end
end
if not l then break end
r[# r+1]=l
table.remove(q,k)
end
return r
end




function g.assign(s,C,N)
local P=C.faction
if not P then return nil end
local r,k,l={},{},{}
local O={brawler=true,flanker=true,artillery=true,aa=true,aircraft=true}
local q=H(s,C)
local L=q.arm or q.inf or q.bld or q.air and q.air.target
s.airCover=q.air and q.air.anchor
for _,u in ipairs(s.units)do
local h=C.units[u.id]
local j=K.units[u.type]
if h and j and O[j.role]and not s.engineers[u.id]and not s.medics[u.id]
and not s.patrolReserved[u.id]and u.id~=s.gunCar
and not(C.gunner and C.gunner.man==u.id)and not s.unloads[u.id]then
h.role=j.role
l[# l+1]=u
end
end
local z={defense={ids=k,stance='defense',anchor=C.oreCentroid or C.home}}
local A={}
for _,class in ipairs({'air','arm','bld','inf'})do
local j=q[class]
if j then
j.ids,j.stance={},'defense'
z[class]=j
for i=1,(j.target and(class=='arm'and 3 or 2)or 1)do
local o,B
for _,u in ipairs(l)do
local w=K.units[u.type]
local E=w.vs[class]or 0
if not A[u.id]and E>0 then
local v=E*10+math.min(10,w.range or 1)-f.between(u,j.anchor)
if w.role=='flanker'and class=='inf'then v=v+9 end
if class=='inf'and w.role=='brawler'and not w.infantry then v=v-15 end
if not B or v>B then o,B=u,v end
end
end
if not o then break end
j.ids[# j.ids+1]=o.id;A[o.id]=true
local h=C.units[o.id];h.scoutFrame,h.scoutGoal=nil,nil
end
end
end
for _,u in ipairs(l)do
if not A[u.id]then
local j=K.units[u.type]
if j.infantry and(j.vs.arm or 0)>=2 and# k<2 then k[# k+1]=u.id
elseif C.units[u.id].scoutFrame~=s.frame then r[# r+1]=u.id end
end
end






local E=I(s,C,# r,k,l,A)
if E[1]then
local j=E[1]
print('siteguard posts='..# E,'need='..j.need,'cap='..(j.cap or 0),
'quiet='..tostring(j.quiet),'idle='..table.concat(r,','))
end
for pi,post in ipairs(E)do


local j={}
local o=0
for i=# r,1,-1 do
local u=s.own[r[i]]
if u and f.dist(u.x,u.y,post.site.x,post.site.y)<=10 then
j[# j+1]=table.remove(r,i)
o=o+1
if o>=post.cap then break end
end
end
if# j<post.cap then
local w=F(post,r,s,C,post.cap-# j)
for _,id in ipairs(w)do j[# j+1]=id end
end
if# j>0 then
print('siteguard site'..pi,'ids='..table.concat(j,','),'cap='..post.cap,'idleleft='..table.concat(r,','))
z['site'..pi]={
ids=j,stance='defense',post=true,
anchor={x=post.site.x,y=post.site.y},
target=post.target,
}
for _,id in ipairs(j)do
local h=C.units[id]
if h then h.scoutFrame,h.scoutGoal=nil,nil end
end
else



end
end









local j,B={},{}



local a=N.agenda
local G=C.enemyOre and s.frame-C.enemyOre.frame<500 and# s.tanks>=4
and(not a.ready or a.attack or a.goal=='income'and a.guard==0 and# r>=a.wave+2)
for _,id in ipairs(r)do
local u=s.own[id]
local o=u and K.units[u.type]




if G and# j<3 and o and o.role=="brawler"
and not o.infantry then
j[# j+1]=id
elseif G and o and o.role=="aircraft"then



if# j<4 then
j[# j+1]=id
else
B[# B+1]=id
end
else
B[# B+1]=id
end
end


local o,w=0,0
for _,id in ipairs(j)do
local J=s.own[id]and K.units[s.own[id].type]
if J and J.role=="aircraft"then w=w+1
else o=o+1 end
end
if(o>=2 or w>=1)and not L then
z.harass={ids=j,stance="harass"}
else
for _,id in ipairs(j)do B[# B+1]=id end
end

local J=4
local M=g.armyPower(B,s,C)
if a.ready and a.attack and M>=a.rival.army*1.15 or not a.ready and(# B>=J or M>=5.5 or N.committed)then
z.assault={ids=B,stance="assault"}
else
z.reserve={ids=B,stance="reserve"}
end
return z
end




function g.squadGoal(A,s,q,j)
if A.stance=="defense"then
local r=A.anchor or q.home or s.rally
local k=A.target





if k then
local l,w=nil,math.huge
local B=q.faction
local C=B and B.baseDefense
for _,b in ipairs(s.buildings or{})do
if C and b.type==C then
local d=f.between(b,k)
if d<w then l,w=b,d end
end
end
if l and w<=10 and K.targetClass(k)~='air'then
local o,z=f.direction(r.x-l.x,r.y-l.y)
return l.x+o*3,l.y+z*3
end









local z=5
for _,id in ipairs(A.ids or{})do
local E=s.own[id]
local o=E and K.units[E.type]
if o and(o.range or 5)>z then z=o.range end
end
local E,G=f.direction(k.x-r.x,k.y-r.y)








local o=math.max(0,z-1)
if q.oreCentroid and f.between(k,q.oreCentroid)<=10 then
o=math.max(0,z-2)
end
return k.x-E*o,k.y-G*o
end








return r.x,r.y
end
if A.stance=="reserve"then
return j.stage.x,j.stage.y
end
if A.stance=="harass"then









local o,r,n=0,0,0
for _,id in ipairs(A.ids or{})do
local k=s.own[id]
if k then o,r,n=o+k.x,r+k.y,n+1 end
end
if n>0 then
o,r=o/n,r/n
local k=0
for _,id in ipairs(A.ids or{})do
local l=s.own[id]
if l then k=math.max(k,f.dist(l.x,l.y,o,r))end
end
local l=j.stage and f.dist(o,r,j.stage.x,j.stage.y)<10
if k>7 and not l then
if j.stage then return j.stage.x,j.stage.y end
return o,r
end
end



if q.enemyOre and s.frame-q.enemyOre.frame<500 then
return q.enemyOre.x,q.enemyOre.y
end


if q.enemy then return q.enemy.x,q.enemy.y end
return j.goal.x,j.goal.y
end
return j.goal.x,j.goal.y
end


function g.aheadOfSquad(u,o,s,q,r)
local k,l,n=0,0,0
for _,id in ipairs(o)do
local m=s.own[id]
if m then k,l,n=k+m.x,l+m.y,n+1 end
end
if n<3 then return false end
k,l=k/n,l/n
local w,z=f.direction(q-k,r-l)
local j=(u.x-k)*w+(u.y-l)*z
return j>6
end



function g.pickFocusTarget(k,r)

local q,w
for _,c in ipairs(k)do
local e=c.enemy
local z=(e.health or 100)
local l=r[e.id]or 0
local o=z-l
if o>5 then

local j=(100-o)*0.5+c.dpsEff*30-c.dist*1.5
if c.isWeakest then j=j+12 end
if not w or j>w then q,w=c,j end
end
end
return q
end

return g
end

__modules["lib.state"] = function()









local f=require("lib.util")
local K=require("lib.knowledge")
local m=require('lib.objectives')

local j={}

function j.newMemory()
return{
units={},
enemyBldgs={},
enemyUnits={},
faction=nil,
country=nil,
enemyCountry=nil,
scan=-1000,
ore={},
oreMap={},
waves={},
lastEnemyContact=-10000,
openingOrder=-1000,
sign=1,
home=nil,
enemyMain=nil,
kills=0,losses=0,
}
end


local function o(s,c)
if c.faction then return end
for _,b in ipairs(s.buildings)do
for name,fam in pairs(K.factions)do
if b.type==fam.yard then c.faction=fam c.factionName=name return end
end
end
for _,u in ipairs(s.units)do
for name,fam in pairs(K.factions)do
if u.type==fam.mcv then c.faction=fam c.factionName=name return end
end
end
end

function j.fold(q,c)
local s={
frame=q.frame(),
tick=q.tick(),
rally=q.rally(),
cash=q.economy(),
units=q.units(),
buildings=q.buildings(),
contacts=q.enemies(),
own={},enemy={},count={},
tanks={},cannons={},repairers={},repairCount=0,
air=0,foot=0,vehicles=0,
queued={},lanes={},opening={},orders={},production={},
engineers={},carriers={},medics={},offered={},captures={},boards={},unloads={},repairs={},
threatMix={inf=0,arm=0,air=0,bld=0},
controls={},harvesters={},
}
if not s.cash then return nil end

local function v(u)
s.own[u.id]=u
if u.type then s.count[u.type]=(s.count[u.type]or 0)+1 end
end
local l=nil
o(s,c)
l=c.faction

for _,b in ipairs(s.buildings)do
v(b)
c.enemyBldgs[f.cell(b.x,b.y)]=nil
if l and b.type==l.yard then s.yard=b end
if l and l.cannon and b.type==l.cannon then s.cannons[# s.cannons+1]=b end
end
local x,y=0,0
for _,u in ipairs(s.units)do
v(u)
if K.engineers[u.type]then s.engineers[u.id]=true end
if K.transport[u.type]then s.carriers[u.id]=K.transport[u.type]end
if u.mode=='repair'then s.medics[u.id]=true end
if l then
if u.type==l.mcv then s.mcv=u end
if u.type==l.tank then
s.tanks[# s.tanks+1]=u
x,y=x+u.x,y+u.y
end
end
if u.mode=="repair"then
s.repairers[# s.repairers+1]=u
s.repairCount=s.repairCount+1
end
end
if# s.tanks>0 then s.center={x=x/# s.tanks,y=y/# s.tanks}end


for _,e in ipairs(s.contacts)do
s.enemy[e.id]=e




local d=K.targetClass(e)
s.threatMix[d]=s.threatMix[d]+1
if d=='air'then
s.air=s.air+1
end
if e.category=="infantry"then s.foot=s.foot+1 end
if e.category=="vehicle"then s.vehicles=s.vehicles+1 end
if not c.enemyCountry and K.countryByUnique[e.type]then
c.enemyCountry=K.countryByUnique[e.type]
end
if e.category=="building"then
local g=f.cell(e.x,e.y)
c.enemyBldgs[g]={x=e.x,y=e.y,type=e.type,frame=s.frame}
end
c.lastEnemyContact=s.frame
end







local d=q.terrain()
if# d>1200 then
local g={}
local r=(c.terrainOffset or 0)%# d
for i=1,480 do g[i]=d[1+(r+i-1)%# d]end
c.terrainOffset=r+480
d=g
end
s.terrain=d


local g=c.home or s.yard or s.mcv
if g then
for _,p in ipairs(d)do
local r=f.cell(p.x,p.y)
if p.kind~=5 then c.oreMap[r]=nil
elseif f.dist2(g.x,g.y,p.x,p.y)<=40*40 then c.oreMap[r]=p end
end
end
if s.frame>=(c.verifySites or 0)and next(c.enemyBldgs)then
c.verifySites=s.frame+100
local r=c.enemyBldgs
for _,p in ipairs(d)do
local k=f.cell(p.x,p.y)
if r[k]and r[k].frame~=s.frame then r[k]=nil end
end
if c.enemy and not r[f.cell(c.enemy.x,c.enemy.y)]then c.enemy=nil end
end

local t=q.neutral_buildings()
s.neutral={}
for _,n in ipairs(t)do s.neutral[n.id]=n end
m.observe(s,c,t)
for _,p in ipairs(q.production())do
local n=p.queued+(p.state=="queued"and 0 or 1)
s.queued[p.type]=(s.queued[p.type]or 0)+n
s.lanes[p.category]=(s.lanes[p.category]or 0)+n
s.production[# s.production+1]=p
end
for _,kind in ipairs({"deploy","place","produce","attack","move","attack_move",
"board","capture","repair_vehicle","sell","repair",
"harvest","force_attack","cancel","unload",
"hold","resume"})do
for _,a in ipairs(q.actions(kind))do
if kind=='capture'or kind=='board'or kind=='repair_vehicle'then
local r=kind=='capture'and s.captures or kind=='board'and s.boards or s.repairs
local w=r[a.unit]or{};r[a.unit]=w;w[a.target]=a
if kind=='capture'then s.engineers[a.unit]=true
elseif kind=='board'then s.carriers[a.target]=s.carriers[a.target]or K.unknownTransport
else s.medics[a.unit]=true end
elseif kind=='unload'then s.unloads[a.unit]=a
elseif kind=='produce'then s.offered[a.type]=a end
if(kind=="deploy"and s.mcv and a.unit==s.mcv.id)or kind=="place"or kind=="produce"or kind=="cancel"then
s.opening[# s.opening+1]=a
elseif a.unit then
local u=s.own[a.unit]
if u then
local r=s.orders[a.unit]or{}
s.orders[a.unit]=r
r[# r+1]=a
end
end



if kind=="harvest"then
s.harvesters[a.unit]=true
if a.x and g and f.between(g,a)<=40 then
local r=f.cell(a.x,a.y)
if not c.oreMap[r]then c.oreMap[r]={x=a.x,y=a.y}end
end
end





if kind=="produce"then
if l and a.type==l.cannon then c.cannonOffered=true end
if a.type=="AMRADR"then c.radarOffered="AMRADR"
elseif a.type=="GAAIRC"and not c.radarOffered then c.radarOffered="GAAIRC"end
end
end
end

j.updateUnits(s,c)
for id in pairs(s.engineers)do if c.units[id]then c.units[id].canCapture=true end end
for _,u in ipairs(s.units)do if c.units[u.id].canCapture then s.engineers[u.id]=true end end
if l then m.assign(s,c,l)end
return s
end


function j.updateUnits(s,c)
for id,old in pairs(c.units)do
if not s.own[id]then
local q=c.sites[old.site]
local l=c.lift
local g=l and l.eng==id and l.boarded and s.own[l.car]and
(s.unloads[l.car]or s.own[l.car].mode=='repair')
if not g and q and q.owner~='own'then q.retry=s.frame+480 end
if not g and old.captureSite then
local d=false
for _,b in ipairs(s.buildings)do
if f.dist2(b.x,b.y,math.floor(old.captureSite/512),old.captureSite%512)<=4 then d=true break end
end
if d then c.failedRaids=0
else
c.failedRaids=(c.failedRaids or 0)+1
if c.failedRaids>=2 then c.raidCooldown=s.frame+1800 end
end
end
c.units[id]=nil
end
end
for _,u in ipairs(s.units)do
local h=c.units[u.id]
if not h then
c.sign=-c.sign
h={
x=u.x,y=u.y,hp=u.health or 100,moved=s.frame,born=s.frame,
hit=-1000,sent=-1000,side=c.sign,visits={},
role=nil,squad=nil,state="idle",boardType=nil,
}
c.units[u.id]=h
end
if h.x~=u.x or h.y~=u.y then
h.x,h.y,h.moved=u.x,u.y,s.frame
end
if u.health and u.health<h.hp then h.hit=s.frame end
h.hp=u.health or 100
end
end


function j.recordOrder(s,g,c)
if not c then return end
if c.kind=="produce"then
g.openingOrder=s.frame
local d=g.faction
if d and c.type==d.engineer then g.nextEngineer=s.frame+(s.cash.credits>3500 and 220 or 720)end
if d and c.type==d.tank then
g.tankProduceOrders=(g.tankProduceOrders or 0)+1
end
end
local h=c.unit and g.units[c.unit]
if h then
if c.kind=="capture"then
local d=s.enemy[c.target]or s.siteAlias[c.target]
if d then h.captureSite=f.cell(d.x,d.y)end
end
if c.kind=="deploy"then h.deployedAt=s.frame end
h.sent,h.target=s.frame,c.target
if c.kind=="move"or c.kind=="attack_move"then
h.dst={x=c.x,y=c.y}
if h.dst then h.visits[f.cell(h.dst.x,h.dst.y)]=s.frame end
else
h.dst=nil
end
end
end

return j
end

__modules["lib.strategy"] = function()


local K=require('lib.knowledge')
local U=require('lib.util')
local S={}
local function B(t)return((K.units[t]or K.bldgs[t]or{}).cost or 800)end
local function Q(t)return(K.bldgs[t]or{}).power or 0 end
local function aa(d,c)
local a={army=0,wf=0,miners=0,oils=0,tier=0}
for _,u in ipairs(d)do
local i=K.units[u.type]
if i and i.role=='miner'then a.miners=a.miners+1
elseif i and(i.role=='brawler'or i.role=='artillery'or i.role=='aircraft'or i.role=='aa')then
a.army=a.army+i.cost/700*(.4+.006*(u.health or 100))
if u.type=='SREF'or u.type=='MGTK'or u.type=='APOC'or u.type=='TELE'then a.tier=2 end
end
end
for _,b in pairs(c)do
local k=(K.bldgs[b.type]or{}).kind
if b.type=='GAWEAP'or b.type=='NAWEAP'or b.type=='YAWEAP'then a.wf=a.wf+1 end
if b.type=='YAREFN'then a.miners=a.miners+1 end
if b.type=='CAOILD'then a.oils=a.oils+1 end
a.tier=math.max(a.tier,k=='tech'and 2 or k=='radar'and 1 or 0)
end
a.income=a.miners*.48+a.oils*.20
return a
end



local function ae(s,m,h)
local I=aa(s.units,s.buildings)
local q=aa(s.contacts,m.enemyBldgs)
local H=m.opponent or{frame=s.frame,army=0,income=0}
local J=s.frame-H.frame
local E=math.max(q.army,H.army*math.max(0,1-J/2400))
local A=math.max(q.income,H.income*math.max(0,1-J/3200))
local c;local r=-1;local D,F=false,false;local o
for key,b in pairs(m.enemyBldgs)do
local k=(K.bldgs[b.type]or{}).kind
if k=='production'or k=='conyard'or k=='refinery'then
r=math.max(r,b.frame)
if b.frame==s.frame then
D=D or k=='production'or k=='conyard'
F=F or k=='refinery'
if k=='conyard'then o=b end
end
if not c or b.frame<c.frame or b.frame==c.frame and key<U.cell(c.x,c.y)then c=b end
end
end
local d=r<0 and 1 or math.min(1,(s.frame-r)/1200+.2)
m.opponent={frame=s.frame,army=E,income=A}
local G={seenArmy=q.army,army=E,income=A,wf=q.wf,tier=q.tier,
future=E+math.min(A*h/700,h/(560*.8^math.max(0,q.wf-1)))*(q.wf>0 and 1 or 0)+d*1.5}
local C=c and s.frame-c.frame>600 and c or nil




if not o then
for _,u in ipairs(s.contacts)do if u.type=='AMCV'or u.type=='SMCV'or u.type=='PCV'then o=u;break end end
end
if o then m.enemyDistrict={x=o.x,y=o.y}end




local g=m.enemyDistrict
if g then
local w=m.districtSight or{};m.districtSight=w
for _,p in ipairs(s.terrain)do
local z,L=p.x-g.x,p.y-g.y
if math.abs(z)>=2 and math.abs(L)>=2 and math.abs(z)<=12 and math.abs(L)<=12 then
w[(z<0 and 2 or 0)+(L<0 and 1 or 0)+1]=s.frame
end
end
local z=0
for _,v in pairs(w)do if s.frame-v<=180 then z=z+1 end end
if z==4 and(not C or U.between(C,g)<14)then return I,G,nil,d,0 end
end
local w=o and s.yard and U.between(s.yard,o)>22
if w then
for _,u in ipairs(s.units)do if U.between(u,o)<14 then w=false;break end end
for _,b in ipairs(s.buildings)do if U.between(b,o)<14 then w=false;break end end
end
local z=C and 1 or(D and F or w)and 0 or(D or c)and 1 or 2
return I,G,C,d,z
end

function S.plan(s,m,f)
local function n(t)return s.count[t]or 0 end
local A=s.cash.credits
local c=m.ledger or{at=s.frame,cash=A,rows={},start=s.frame,receipts=0,low=A,vehicle=0,infantry=0}
m.ledger=c
local dt=math.min(256,s.frame-c.at)
local Z,af,an,ab,M=0,0,{},{},s.cash.powerOutput-s.cash.powerDrain
local function N(t,g)
local d=g=='vehicle'and n(f.factory)or g=='infantry'and n(f.barracks)or 1
return B(t)*.8*.8^math.max(0,d-1)
end
for _,p in ipairs(s.production)do
local o=(p.queued or 0)+(p.state=='queued'and 0 or 1)
local d=math.max(0,o-(p.progress or 0)/100)
Z=Z+B(p.type)*d
M=M+Q(p.type)*o
ab[p.category]=(ab[p.category]or 0)+N(p.type,p.category)*d
if p.state~='queued'then
local g=c.rows[p.category]
if g and g.type==p.type then af=af+B(p.type)*math.max(0,(p.progress or 0)-g.progress)/100 end
an[p.category]={type=p.type,progress=p.progress or 0}
if p.state=='building'and(p.category=='vehicle'or p.category=='infantry')then c[p.category]=c[p.category]+dt end
end
end
local ag=n('CAOILD');local o=n(f.miner)+(f==K.factions.yuri and n(f.refinery)or 0)


local R=math.min(4,o*.48+ag*.20)
c.receipts=c.receipts+A-c.cash+af
c.low=math.min(c.low,A)
if s.frame-c.start>=360 then
local d=math.max(0,math.min(R*1.4,c.receipts/(s.frame-c.start)))
c.rate=((c.rate or R)+d)/2
c.floor,c.vbusy,c.ibusy=c.low,c.vehicle>=225,c.infantry>=225
c.start,c.receipts,c.low,c.vehicle,c.infantry=s.frame,0,A,0,0
end
c.cash,c.at,c.rows=A,s.frame,an
local O=math.min(R,c.rate or R)
local w=1200
local T=A+O*w-Z
local as,C,au,V,am=ae(s,m,w)
local ao=m.home or s.yard or s.mcv
local z,W,X,Y,D=0,0,0,0,0
for _,e in ipairs(s.contacts)do
local d=K.units[e.type];local g=K.targetClass(e)
if e.category~='building'and(not d or d.role~='miner'and d.role~='agent')then
if ao and U.between(e,ao)<18 then z=z+(g=='inf'and.35 or 1);if g~='air'then W=W+1 end end
if g=='arm'then X=X+1 end
if g=='air'then Y=Y+1 end
if e.type=='SREF'or e.type=='V3'or e.type=='MGTK'then m.advanced=s.frame end
end
end
for _,b in pairs(m.enemyBldgs)do if(K.bldgs[b.type]or{}).kind=='defense'then D=D+1 end end
local E=(m.advanced and s.frame-m.advanced<1500)or C.tier>as.tier
local I=math.min(4,math.ceil(z));local ah=ag>=2 and 1 or 0
local ai=math.max(2,math.min(9,math.ceil(math.max(X*.8,C.future*.65))+math.min(2,D)))
local r=n(f.tank)+n(f.techArmor);local ap=I+ah+ai
local a={guard=I,post=ah,wave=ai,attack=as.army-I-ah>=C.future*1.2 and r>=ai and z<2,rate=O,debt=Z,budget=T,
rival=C,own=as,scout=au,uncertainty=V,scouts=z>=2 and 0 or am,
ready=o>=2 and n(f.factory)>0,protect={},fund={},goal='bootstrap',load=ab}
if not a.ready then return a end


local ac={};local function L(t,l,g,d)
if t and g>(s.queued[t]or 0)then ac[# ac+1]={t=t,l=l,v=d}end
end
local F=m.radarOffered or f.radar
local d=(D>=2 or E)and f.artillery or f.techArmor or f.heavyTank
local G=(E or D>=2 or r>=3)and r>=2 and o>=3
local aq=o<3 or O+.35<C.income and o<7 and z<1 and r>=2
if z>=2 then a.goal='defend'elseif aq then a.goal='income'
elseif G and n(d)==0 then a.goal='tech'elseif a.attack then a.goal='attack'else a.goal='muster'end
if W>0 and r<I or r<2 and X>=2 then L(f.tank,'vehicle',math.max(2,I)-r,137)end
if Y>0 then m.airDemand=s.frame+300 end
if Y>0 or s.frame<(m.airDemand or 0)then
L(f.flak,'vehicle',math.max(1,math.ceil(Y/2))-n(f.flak),132)
if Y>=2 and f.aaInf then L(f.aaInf,'infantry',math.ceil(Y/2)-n(f.aaInf),131)end
end
if aq and z<2 then L(f.miner,'vehicle',math.max(1,3-o),126)end
local q=d==f.artillery and f.artillery=='V3'and F or f.tech
local g=n(F)==0 and F or n(q)==0 and q or d



local P,H=0,M
for _,t in ipairs(q==F and{F,d}or{F,q,d})do
if n(t)+(s.queued[t]or 0)==0 then P=P+B(t);H=H+Q(t)end
end
if H<0 then P=P+math.ceil(-H/math.max(1,Q(f.power)))*B(f.power)end
a.techBill=P
if G and z<2 then
local J=g==d and'vehicle'or'building'
if M+Q(g)<0 and J=='building'then g=f.power end
if T+O*w>=P or g==d or g==f.power then
L(g,J,g==d and math.min(2,math.floor(r/2))-n(d)or 1,124)
end
elseif r>=2 and(D>=2 or E)and n(q)>0 then L(d,'vehicle',1-n(d),123)end
local aj=math.min(c.floor or 0,c.low)
if z==0 and r>=2 and o>=3 and M>=25 then
if c.vbusy and n(f.factory)<3 and o+math.min(2,ag/2)>=n(f.factory)+(f==K.factions.soviet and 5 or 4)and aj>=1250 then
L(f.factory,'building',1,C.wf>n(f.factory)and 125 or 120)
elseif c.ibusy and n(f.barracks)==1 and Y+s.foot>=4 and aj>=1600 then L(f.barracks,'building',1,116)
elseif f==K.factions.allied and n(f.tech)>0 and o>=6 and n(f.factory)>=2 and n('GAOREP')==0 and M>=200 and aj>=2200 then L('GAOREP','building',1,118)end
end
L(f.tank,'vehicle',ap-r,111)
table.sort(ac,function(x,y)return x.v>y.v end)
local ak=T;local al={};local J=0
for _,j in ipairs(ac)do
local t,l=j.t,j.l;local ad=B(t);local ar=ab[l]or 0


if s.offered[t]and not al[l]and ar<w and(ak>=ad or j.v>=130 and A>=ad*.5)then
a.fund[t]={j.v,math.max(400,ad-O*math.min(w-ar,N(t,l))*.65)+J}
al[l]=true;ak=ak-ad;J=a.fund[t][2]
end
end
a.free=math.max(0,A-math.max(0,Z-O*360)-J)
if r<ap then a.protect[f.tank]=true end
if G or n(q)>0 and r>=2 then a.protect[d]=true end
if z>=1 or Y>0 then a.protect[f.flak]=true end
return a
end
return S
end

__modules["lib.util"] = function()



local c={}





function c.log(d,...)
local e=d and d.log
if type(e)=="function"then
pcall(e,...)
end
end

function c.dist2(f,g,h,i)
local d,e=f-h,g-i
return d*d+e*e
end

function c.dist(d,e,f,g)
return math.sqrt(c.dist2(d,e,f,g))
end

function c.between(a,b)
return c.dist(a.x,a.y,b.x,b.y)
end

function c.cell(x,y)
return x*512+y
end


function c.direction(x,y)
local n=math.sqrt(x*x+y*y)
if n<1 then return 0,0 end
return x/n,y/n
end

function c.upper(s)
return s and string.upper(s)or""
end



local d={}
d.__index=d

function c.rng(e)
local r=setmetatable({},d)
r.state=e%2147483647
if r.state<=0 then r.state=r.state+2147483646 end
return r
end

function d:next()

self.state=(self.state*16807)%2147483647
return self.state
end

function d:range(n)

return(self:next()%n)+1
end

function d:float()
return self:next()/2147483647
end

c.Rng=d

return c
end

__modules["tac"] = function()







local c=require("lib.util")
local K=require("lib.knowledge")
local sq=require("lib.squad")
local aC=require("lib.ops")
local ax=require('tac.engineer_lift')

local ay={}


local function aj(u,s,l,o,h,z)

local j=s.center or l.stage
local A,B=c.direction(l.goal.x-j.x,l.goal.y-j.y)
local q,w=j.x-A*3,j.y-B*3
local f=1000
for _,e in ipairs(s.contacts)do
local g=K.units[e.type]
local i=g and g.role=="miner"
if not i and(e.category~="building"or(K.bldgs[e.type]or{}).kind=="defense")then
f=math.min(f,c.between(u,e))
end
end
local i=h.target and s.own[h.target]
if i and(i.health or 100)<95 and c.between(u,i)<=10 and f>=4
and s.frame-h.sent<110 then
return
end
local m,k
for _,a in ipairs(o)do
local p
if a.kind=="repair_vehicle"then
local g=s.own[a.target]
if g then
local d=c.between(u,g)
if(g.health or 100)<=85 and d<=14 and f>=4 then
p=98+K.patientScore(g,d)*0.3
if h.target==a.target and s.frame-h.sent<105 then p=nil end
end
end
elseif a.kind=="move"and s.frame-h.sent>=34 then
p=48+(c.dist(u.x,u.y,q,w)-c.dist(a.x,a.y,q,w))*6
if h.dst and h.dst.x==a.x and h.dst.y==a.y then p=p-24 end
if h.target and s.own[h.target]and s.frame-h.sent<90 and f>=4 then p=nil end
end
if p and p>54 and(not k or p>k)then m,k=a,p end
end
return m,k
end




local function ak(u,s,f,h,j,A,g)
local q=K.units[u.type]or{}
local i=q.role or"brawler"
if g and g.stance=='defense'then
local x,y=sq.squadGoal(g.squad,s,s.mem,f)
return x,y,i
end
if i=="aircraft"then return f.goal.x,f.goal.y,i end
if u.type==A.rifle and s.airCover then return s.airCover.x,s.airCover.y,i end
if q.infantry and u.type==A.rifle and not f.committed and c.between(s.mem.home,s.rally)>=28 then
for _,eng in ipairs(s.units)do
if eng.type==A.engineer and c.between(u,eng)<10 and c.between(eng,s.mem.home)<20 then
local k,l=c.direction(f.goal.x-eng.x,f.goal.y-eng.y)
return eng.x+k*3,eng.y+l*3,i
end
end
end
local k=f.committed and f.goal or f.stage

if g and g.stance=="reserve"then
k=f.stage
end
if g and g.stance=="harass"then
local l=g.squad or{stance="harass",ids={}}
local m,o=sq.squadGoal(l,s,s.mem,f)
return m,o,i
end

local w,z=k.x,k.y
if i=="flanker"then


if s.center then
local B,C=c.direction(f.goal.x-s.center.x,f.goal.y-s.center.y)
local o,m=nil,-math.huge
for _,t in ipairs(s.tanks)do
local l=t.x*B+t.y*C
if l>m then o,m=t,l end
end
if o then
w,z=o.x+B*5-C*3*h.side,o.y+C*5+B*3*h.side
if j.closest and j.range<7 then
local l,D=c.direction(j.closest.x-u.x,j.closest.y-u.y)
w,z=u.x+l*2-D*5*h.side,u.y+D*2+l*5*h.side
end
end
end
elseif i=="brawler"and q.infantry then







if s.center then
local B,C=c.direction(f.goal.x-s.center.x,f.goal.y-s.center.y)

local o,m=nil,-math.huge
for _,t in ipairs(s.tanks)do
local l=t.x*B+t.y*C
if l>m then o,m=t,l end
end
if o then
w,z=o.x+B*3-C*2*h.side,o.y+C*3+B*2*h.side
else
w,z=s.center.x+B*4,s.center.y+C*4
end
end
elseif i=="brawler"then
local m,o=c.direction(k.x-u.x,k.y-u.y)
if f.committed and s.center and not j.escape and j.range>7 then
local l=(u.x-s.center.x)*m+(u.y-s.center.y)*o
if l>7 and j.tanks==0 then

w,z=s.center.x+m*4,s.center.y+o*4
elseif j.closest then
w,z=j.closest.x-o*2*h.side,j.closest.y+m*2*h.side
end
end
elseif i=="aa"or i=="medic"then
local l=s.center or f.stage
local m,o=c.direction(f.goal.x-l.x,f.goal.y-l.y)
w,z=l.x-m*3,l.y-o*3
elseif i=="artillery"then

local l=s.center or f.stage
local m,o=c.direction(f.goal.x-l.x,f.goal.y-l.y)
w,z=l.x-m*1,l.y-o*1

end
return w,z,i
end


local function as(u,s,h,D,E)
local k=K.units[u.type]
local B=u.type=='FV'and'arm'or u.type=='JUMPJET'and'air'or'inf'
local z=k.role=='flanker'
local i={}


for _,e in ipairs(s.contacts)do
local g=K.units[e.type]or K.bldgs[e.type]
local d=c.between(u,e)
if d<22 and g and g.vs and(g.vs[B]or 0)>0 then
local j=z and K.targetClass(e)=='inf'and g.crushable and d<=5
local f=(g.range or 4)+2
if not j and(z or K.effect(k,e)==0 or e.category=='building'or(u.health or 100)<55 or B=='air'and(g.vs.air or 0)>=2)then
i[# i+1]={x=e.x,y=e.y,r=f}
end
end
end
local function j(p)
local n=0
for _,e in ipairs(i)do n=n+math.max(0,e.r-c.between(e,p))end
return n
end
local l=j(u)
local m=h.dst and j(h.dst)>0
local g,o,q,f
for _,a in ipairs(D)do
if a.kind=='attack'then
local e=s.enemy[a.target]
if e and K.effect(k,e)>0 then
local d=c.between(u,e)
if d<=(z and 8 or k.range+1)and(l==0 or d<=k.range)and
(not z or j(e)==0)then
local v=110-d+(K.engineers[e.type]and 18 or 0)+(100-(e.health or 100))*.12
if not o or v>o then g,o=a,v end
end
end
elseif a.kind=='move'then
local w=j(a)
local C=c.between(u,h.scoutGoal)-c.between(a,h.scoutGoal)
local A=h.visits[c.cell(a.x,a.y)]
if l>0 and w<l-.3 then
local v=135+math.min(20,(l-w)*3)+math.min(6,C)*.15
if not f or v>f then q,f=a,v end
elseif l==0 and w==0 and(C>.25 or m)then
local v=74+math.min(12,C)-(A and s.frame-A<180 and 7 or 0)
if not f or v>f then q,f=a,v end
end
end
end
if g and(not f or o>f)then
if h.target~=g.target or E>110 then return g,o end
elseif q and(not h.dst or c.between(u,h.dst)<2 or s.frame-h.moved>44 or E>96 or j(h.dst)>j(q)+.3)then
return q,f
end
end

function ay.unitIntent(u,s,G,az,j,S)
local h=s.mem.units[u.id]
if not h then return end
local L=s.frame-h.sent
local l=s.orders[u.id]
if not l or L<12 then return end


if s.engineers[u.id]then return ax.walk(u,s,h)end
if s.medics[u.id]then return aj(u,s,G,l,h,az)end
if u.type=='FV'and s.patrolReserved[u.id]and u.id~=s.gunCar then return end
if h.scoutFrame==s.frame then return as(u,s,h,l,L)end

local o=(u.id==s.gunCar and s.gunProfile)or K.units[u.type]
if not o then


local g,f
for _,a in ipairs(l)do
local e=a.kind=='attack'and s.enemy[a.target]
if e then
local v=85-c.between(u,e)*0.8+(100-(e.health or 100))*0.2
if not f or v>f then g,f=a,v end
elseif a.kind=='attack_move'and L>=48 then
local k=G.committed and G.goal or G.stage
local i=c.between(u,k)-c.between(a,k)
if i>1 and(not f or 40+i>f)then g,f=a,40+i end
end
end
if g and not(g.target and h.target==g.target and L<120)then return g,f end
return
end
local B=o.role
if B=="miner"then
if u.type=="SMIN"then
local f=s.mem.expansionOre or s.mem.oreCentroid
local g,i
for _,a in ipairs(l)do
if a.kind=="deploy"and(not f or c.between(u,f)<7 or L>180 and s.frame-h.moved>150)then return a,117 end
if a.kind=="move"and f and L>60 then
local d=c.dist(a.x,a.y,f.x,f.y)
if d+1<c.between(u,f)and(not i or d<i)then g,i=a,d end
end
end
if g then return g,65 end
end






if L>=40 then








local g,w,f,D,E=nil,144,0,0,0
for _,e in ipairs(s.contacts)do
if e.category~="building"then
local i=K.units[e.type]
local q=c.dist2(u.x,u.y,e.x,e.y)





local k=false
if K.targetClass(e)=='inf'and i then
local m=(i.vs and i.vs.arm)or 0
if m<2 and i.crushable~=false then

if q<=100 then f,D,E=f+1,D+e.x,E+e.y end
k=true
elseif i.role=="flanker"and i.crushable==false then

k=true
end
end
if not k and q<w then g,w=e,q end
end
end



if not g then
for _,e in ipairs(s.contacts)do
if e.category=="vehicle"or K.targetClass(e)=='air'then
local i=c.dist2(u.x,u.y,e.x,e.y)
if i<225 and(not g or i<w)then g,w=e,i end
end
end
end



if not g and f>=2 then
D,E=D/f,E/f
local m,q=c.direction(D-u.x,E-u.y)
for _,a in ipairs(l)do
if a.kind=="move"and a.x then
local i=(a.x-u.x)*m+(a.y-u.y)*q
local k=c.dist(a.x,a.y,D,E)
if i>1 and k<4 then
return a,120-k
end
end
end
end
local m=s.mem.home
if g and m and c.between(u,m)>5 then









local z=K.targetClass(g)=='inf'and 100 or 150
if w<=z then








local k,i
for _,a in ipairs(l)do
if a.kind=="move"then
local C=c.dist(g.x,g.y,a.x,a.y)-c.dist(g.x,g.y,u.x,u.y)
local q=c.between(u,m)-c.dist(a.x,a.y,m.x,m.y)
local A=C+q*1.5
if C>0.5 and(not i or A>i)then
k,i=a,A
end
end
end
if k and i>2 then
return k,118-c.between(u,m)
end
end
end
end
return
end
if B=="mcv"or B=="economy"or B=="spy"then return end
if B=="agent"then return end


local P,af,q,J=1000*1000,0,nil,{}
local H=o.range or 5
local at,Q=H*H,(H+2.5)^2
local w,V=false,nil
local z=0
for _,t in ipairs(s.tanks)do
if t.id~=u.id and c.dist2(t.x,t.y,u.x,u.y)<81 then z=z+1 end
end
for _,e in ipairs(s.contacts)do
local m=c.dist2(u.x,u.y,e.x,e.y)


if m<=Q and K.effect(o,e)>0 then
if m<=at then w=true
elseif(K.units[e.type]or{}).role=='miner'then V,Q=e,m end
end
if m<121 then
local g=K.units[e.type]
local i=g and g.role=="miner"
local k=K.bldgs[e.type]
local f=k and k.kind=="defense"
if not i and(e.category~="building"or f)then
J[# J+1]=e
if m<P then P,q=m,e end
if m<49 then
af=af+(f and 2 or e.category=="vehicle"and 1.2 or 0.45)
end
end
end
end
local g=math.sqrt(P)
local ah=B=="flanker"





local M=B=="brawler"and not o.infantry
local av=B=="aa"
local W=z+(M and 1 or 0)










local D,k=0,0








local T=G.committed and j and j.stance=="assault"
for _,e in ipairs(J)do
local f
local m=K.units[e.type]
if e.category=="building"then
local i=K.bldgs[e.type]



if i and i.powered and i.vs and(i.vs.arm or 0)>=2
and not T then
f=i.range
end
else
f=m and m.range or 4
end
if f and f>H+1.5 then
local d=c.between(u,e)
if d<=f+1 then D=D+1 end
end
if e.type=="TNKD"or e.type=="TTNK"then
if c.between(u,e)<=8 then k=k+1 end
end
end









local ab=h.hp<=30 and g<=9
local ao=(h.hp<=(av and 55 or 40)and s.frame-h.hit<=48 and g<=7)
or ab





local ap=T and 2 or 1
local aw=M and D>=ap and W<D+1
local ai=M and k>=2 and W<k*1.5
local al=M and af>math.max(2.5,W*1.6)and s.frame-h.hit<=32








local X=o.infantry and B~='aircraft'and(o.vs and(o.vs.arm or 0)<2)
local N=0
local i
if X then
for _,e in ipairs(J)do
if K.targetClass(e)=='air'and(o.vs.air or 0)==0 and c.between(u,e)<=8 then
i=e
elseif K.targetClass(e)=='arm'and c.between(u,e)<=7 then
N=N+1
end
end
end
local aq=X and N>=1
local ag=s.mem.home
if i then
local f=math.huge
for _,v in ipairs(s.units)do
local m=K.units[v.type]
if m and(m.vs.air or 0)>0 and not s.medics[v.id]and v.id~=s.gunCar and not s.patrolReserved[v.id]then
local d=c.between(u,v)
if d<f then ag,f=v,d end
end
end
for _,b in ipairs(s.buildings)do
local m=K.bldgs[b.type]
if m and m.vs and m.vs.air and c.between(u,b)<f then ag,f=b,c.between(u,b)end
end
end




local Y=false
if j and j.squad then
local f=j.squad
if f.stance~="defense"and g<6 and q then
local m=f.fightVerdict
if m==false then Y=true end
end
end
local m=ao or al or Y or aw or ai or aq or i

local aA={closest=q,range=g,tanks=z,escape=m}
local gx,gy=ak(u,s,G,h,aA,az,j)

local am=(ah or m or B=="aircraft")and"move"or"attack_move"
local U,ac,ar,Z
local R=c.dist(u.x,u.y,gx,gy)
local an=h.dst and(h.dst.x~=u.x or h.dst.y~=u.y)
and L<68 and s.frame-h.moved<24
local C=h.target and s.enemy[h.target]
local O=j and j.stance=='defense'and j.squad
local ad=O and O.target
local au=O and h.dst and c.dist(h.dst.x,h.dst.y,gx,gy)>R+1
local F=V and not m and not ah and not O and math.sqrt(Q)
local ae=C and c.between(u,C)<(ah and 2.5 or 6.3)and L<135



















if M and not m and not w and L>=30 and g<=2.5 then
local A,f
for _,a in ipairs(l)do
if a.kind=="move"and a.x then
for _,e in ipairs(s.contacts)do
if K.targetClass(e)=='inf'then
local E=K.units[e.type]
if not(E and E.crushable==false)
and c.dist(a.x,a.y,e.x,e.y)<1.5 then
local r=122-c.between(u,e)*2
if not f or r>f then A,f=a,r end
break
end
end
end
end
end
if A then return A,f end
end








if u.type=="GGI"and not(h.deployedAt and s.frame-h.deployedAt<480)then
local f=false
for _,e in ipairs(s.contacts)do




local A=K.targetClass(e)=='air'
if e.category=="vehicle"or e.category=="building"or A then
if c.between(u,e)<=9 then
f=true
break
end
end
end
if f and not m then
for _,a in ipairs(l)do
if a.kind=="deploy"then return a,96 end
end
end
end

for _,a in ipairs(l)do






if a.kind=="attack"and not(m and ah and g>3)then
local e=s.enemy[a.target]
if e then
local d=c.between(u,e)
local I=K.units[e.type]
local A=K.bldgs[e.type]

local E
if ah then
E=e.category=="infantry"and d<=15
and not(I and I.crushable==false and e.type~="ENGINEER")
else
local f=o.range or 5
E=B=="aircraft"or d<=f+1.2 or
(e.category=="building"and(G.committed or j and j.stance=="harass"))
end

local aB=K.effect(o,e)
if aB==0 then E=false end
if A and A.kind=='dock'and K.targetClass(u)~='air'and u.category~='naval'and d>H then E=false end
if O and d>(o.range or 5)+1 and e~=ad then E=false end
if i and K.engineers[e.type]and d>(o.range or 4)then E=false end
if E then




local f=73+(aB-1)*5+(100-(e.health or 100))*0.24-d*1.2
if e==ad then f=f+32 end
if d<=(o.range or 5)then f=f+10 end

if S then
local aa=S[e.id]or 0
if aa>0 and aa<60 then
f=f+10
end
end
if ah then
f=f+28
if I and I.crushable==false then f=f-40 end




if e.type=="GGI"or e.type=="CLEG"or e.type=="E2"then f=f+22 end
elseif M then
f=f+(e.category=="vehicle"and 20 or e.category=="infantry"and-9
or 5)






if e.category=="infantry"then
if e.type=="GGI"or e.type=="FLAKT"then
f=f+34
elseif e.type=="E1"or e.type=="E2"then
f=f-14
end
end
if A then
local kv=K.killValue[e.type]
if kv then f=f+math.min(16,kv*0.5)end
if A.kind=="defense"then f=f+10 end
end







if I and I.role=="miner"then f=f+26 end
elseif B=="aircraft"then
f=f+math.min(38,d)*0.95
if e.category=="building"then f=f+(K.killValue[e.type]or 10)*0.65 end
if u.type=='JUMPJET'and I and(I.vs.air or 0)>0 then f=f+18 end
elseif av then
f=f+(K.targetClass(e)=='air'and 29 or e.category=="infantry"and 18 or-26)
elseif B=="artillery"then

f=f+(e.category=="building"and 26 or-20)
if A then
local kv=K.killValue[e.type]
if kv then f=f+math.min(20,kv*0.6)end
end
end

if e.category=='building'and s.mem.poweredDefenses>=2 and s.mem.powerPlants<=3 then
if A and A.kind=='power'then f=f+27
elseif A and A.powered and A.kind=='defense'then f=f-8 end
end
if K.engineers[e.type]
and s.mem.home and c.between(e,s.mem.home)<20 then f=f+55 end
if C and e.id==C.id and L<135 then f=f+14 end
if ae and e.id~=C.id and(C.health or 100)<40 then f=f-24 end
if not ac or f>ac then U,ac=a,f end
end
end
elseif(a.kind==am or O and a.kind=='move')and a.x then








if m or((ah or not w)and(au or not an and not ae and L>=24))then
local x,y=a.x,a.y
local E=R-c.dist(x,y,gx,gy)







if F then
local f=F-c.between(a,V)
if f>.5 then E=E+f*3 end
end





local I=not m and E<=1.5 and R<7





if not m and h.dst and L<96
and c.dist(x,y,h.dst.x,h.dst.y)<3 then
I=true
end
local f=34+E*4.8+math.min(18,L*0.12)
if O and E>1.5 then f=f+20 end
if I then f=-100 end
local aa=h.visits[c.cell(x,y)]
if aa and s.frame-aa<155 then f=f-21 end
if m and q then
local A=1000
for _,e in ipairs(J)do A=math.min(A,c.dist(x,y,e.x,e.y))end
f=64+(A-g)*13+math.min(12,L*0.1)
if A<=g+0.5 then f=f-45 end
if i then


f=75+(c.between(a,i)-c.between(u,i))*7+(c.between(u,ag)-c.between(a,ag))*8
end
if G.cannon and A>g then
f=f+math.min(15,math.max(0,c.between(u,G.cannon)-c.dist(x,y,G.cannon.x,G.cannon.y))*3)
end
if M and A>g then
for _,r in ipairs(s.repairers)do
if c.between(u,r)<12 then
f=f+math.min(12,math.max(0,c.between(u,r)-c.dist(x,y,r.x,r.y))*2.4)
break
end
end
end
elseif ah and q and g<7 then
local d=c.dist(x,y,q.x,q.y)
f=f+15-math.abs(d-4)*6
if d<2 then f=f-24 end
end

if o.crusher then
for _,e in ipairs(J)do
if K.targetClass(e)=='inf'then
local A=K.units[e.type]
if not(A and A.crushable==false)then
if c.dist(x,y,e.x,e.y)<1.5 then f=f+16 end
end
end
end
end

for _,t in ipairs(s.tanks)do
if t.id~=u.id and c.dist(x,y,t.x,t.y)<2 then f=f-4 end
end
if not Z or f>Z then ar,Z=a,f end
end
end
end
if U and ac>58 and(not Z or ac>=Z)then
if U.target==h.target and L<135 then return end
return U,ac
end
if ar and Z>43 then return ar,Z end
end

return ay
end

__modules["tac.backdoor_watch"] = function()








local U=require('lib.util')
local K=require('lib.knowledge')
local B={}
local L={SPY=true,GHOST=true,TANY=true,SEAL=true}
local M={production=true,refinery=true,radar=true,tech=true,power=true,conyard=true}

local function F(e)return L[e.type]or K.engineers[e.type]end

local function J(s,c)
local a={}
for _,b in ipairs(s.buildings or{})do
local i=K.bldgs[b.type]
if i and(b.type==c.yard or M[i.kind])then a[# a+1]=b end
end
return a
end

local function C(x,y,f)
local c,h
for _,b in ipairs(f)do
local d=U.dist(x,y,b.x,b.y)
if not h or d<h then c,h=b,d end
end
return c,h
end

local function H(s,h,f,c)
for _,a in ipairs(s.orders[h]or{})do
if a.kind==f and(not c or a.target==c)then return a end
end
end

local function z(s,u,p)
local c,f
for _,a in ipairs(s.orders[u.id]or{})do
if a.kind=='move'then
local d=U.dist(a.x,a.y,p.x,p.y)
if not f or d<f then c,f=a,d end
end
end
if c and f+2<U.between(u,p)then return c end
end

local function I(s,c,u)
local l,g=c.lift,c.gunner
if s.engineers[u.id]or s.medics[u.id]or s.unloads[u.id]then return false end
if l and(l.car==u.id or l.eng==u.id)then return false end
if g and(g.car==u.id or g.man==u.id)then return false end
return true
end

function B.plan(s,G,N)
local D=J(s,N)
if# D==0 then return nil end
local j,A={},{}
local O=G.home or D[1]
local q=G.backdoorWatch or{}
G.backdoorWatch=q





local k,E,c
for _,e in ipairs(s.contacts)do
if K.transport[e.type]then
local a,d=C(e.x,e.y,D)
local w=q[e.id]
if not w then w={}q[e.id]=w end
w.frame,w.x,w.y,w.d=s.frame,e.x,e.y,d
if not w.px and d<=24 then


local f,h=U.direction(e.x-a.x,e.y-a.y)
w.px,w.py=a.x+f*5,a.y+h*5
w.anchor=a
end
if d<=24 and w.px then
k={x=w.px,y=w.py}
E=w.anchor or a
c=e
end
end
end
for id,r in pairs(q)do if s.frame-r.frame>600 then q[id]=nil end end
if c then




local f={}
for _,u in ipairs(s.units)do
local i=K.units[u.type]
if i and I(s,G,u)and i.role~='miner'and i.role~='mcv'then
local a=H(s,u.id,'attack',c.id)
if a then
local v=K.effect(i,c)*120-U.between(u,c)
f[# f+1]={u=u,a=a,v=v}
end
end
end
table.sort(f,function(x,y)return x.v>y.v end)
for n=1,math.min(2,# f)do
if K.effect(K.units[f[n].u.type],c)>0 then
j[# j+1]={action=f[n].a,priority=152-n}
A[f[n].u.id]=true
end
end


if k then
local h
for _,u in ipairs(s.units)do
local i=K.units[u.type]
if i and I(s,G,u)and not A[u.id]and U.between(u,E)<=26
and(i.role=='aa'or i.speed=='fast'and(i.role=='flanker'or i.role=='brawler'))then
local v=(i.vs.air or 0)*30-U.between(u,k)
if not h or v>h.v then h={u=u,v=v}end
end
end
if h then
local a=z(s,h.u,k)
if a then j[# j+1]={action=a,priority=80}A[h.u.id]=true end
end
end
end




local o={}
for _,e in ipairs(s.contacts)do
if F(e)then
local _,d=C(e.x,e.y,D)
if d<=14 then o[# o+1]={e=e,d=d}end
end
end
table.sort(o,function(x,y)return x.d<y.d end)
for _,t in ipairs(o)do
local h,f={},{}
for _,u in ipairs(s.units)do
local i=K.units[u.type]or{}
if I(s,G,u)and not A[u.id]and i.role~='miner'and i.role~='mcv'then
local d=U.between(u,t.e)
local a=H(s,u.id,'attack',t.e.id)
if a then
local v=200-d+(i.role=='flanker'and 26 or i.infantry and 8 or 0)
h[# h+1]={u=u,a=a,v=v}
elseif d<=14 and(i.role=='flanker'or i.infantry)then
local m=z(s,u,t.e)
if m then f[# f+1]={u=u,a=m,d=d}end
end
end
end
table.sort(h,function(x,y)return x.v>y.v end)
if# h>0 then
for n=1,math.min(2,# h)do
j[# j+1]={action=h[n].a,priority=150+2-n}
A[h[n].u.id]=true
end
else

table.sort(f,function(x,y)return x.d<y.d end)
for n=1,math.min(2,# f)do
j[# j+1]={action=f[n].a,priority=146-n}
A[f[n].u.id]=true
end
end
end
return j
end
return B
end

__modules["tac.engineer_lift"] = function()


local U=require('lib.util')
local K=require('lib.knowledge')
local L={}
local function g(s,m,i,c)
if i=='unload'then return s.unloads[m]end
if i=='capture'or i=='board'or i=='repair_vehicle'then
local l=(i=='capture'and s.captures or i=='board'and s.boards or s.repairs)[m]
if l then
if c then return l[c]end
local _,a=next(l);return a
end
return
end
for _,a in ipairs(s.orders[m]or{})do
if a.kind==i and(not c or a.target==c)then return a end
end
end
local function q(s,u,p,l)
local h=s.mem.units[u.id]
if not l and(s.frame-h.sent<60 or(h.dst and U.between(u,h.dst)>1 and s.frame-h.moved<42 and s.frame-h.sent<100))then return end
local m,c
for _,a in ipairs(s.orders[u.id]or{})do
if a.kind=='move'then
local n=-U.between(a,p)
local i=h.visits[U.cell(a.x,a.y)]
if i and s.frame-i<180 then n=n-3 end
if not c or n>c then m,c=a,n end
end
end
return m
end




local function c(s,a,b,i)
local l,m=b.x-a.x,b.y-a.y
local o=math.max(1,l*l+m*m)
for _,t in ipairs(s.guards)do
if(not i and t.antiInf)or(i=='air'and(t.antiAir or 0)>0)or(i==true and t.antiArmor)then
local f=math.max(0,math.min(1,((t.x-a.x)*l+(t.y-a.y)*m)/o))
if U.dist2(a.x+l*f,a.y+m*f,t.x,t.y)<t.r2 then return true end
end
end
return false
end
local function o(s,i)
s.mem.lift=nil
s.mem.liftAfter=s.frame+i
end
local function E(e)
local b=K.bldgs[e.type]
return K.siteValue[e.type]or(b and K.captureValue[b.kind])or(e.canCapture and 18)
end
local function l(s,A,w,i)
local r,m
local B=s.mem.siteBan
for _,e in pairs(s.liftTargets)do




local C=e.site or U.cell(e.x,e.y)
local z=e.site and s.siteClaims[e.site]
local h=w and s.mem.units[w]
if not(B and B[C]and s.frame<B[C])and(not z or z==w)and(not i or e.report or e.id and g(s,w,'capture',e.id)or h and h.site and h.site==e.site)then
local d=U.between(A,e)
local n=E(e)-0.7*d


if e.production and s.frame<3600 and d<38 then n=n+22 end
if h and h.site and h.site==e.site then n=n+7 end
if h and h.target and h.captureSite==U.cell(e.x,e.y)then n=n+9+(d<13 and 18 or 0)end
if i and d<15 then n=n+1.4*(15-d)end
if s.captureClaims and s.captureClaims[e.id]and s.captureClaims[e.id]~=w then n=n-25 end
if(not m or n>m or(n==m and U.cell(e.x,e.y)<U.cell(r.x,r.y)))and not c(s,i and A or e,e,false)then r,m=e,n end
end
end
return r
end

function L.prepare(s,w,N)
s.guards,s.liftTargets={},{}
local function z(e,i)
local m=s.siteAlias[e.id]
if(E(e)or i)and(e.category=='building'or m or i)then
local r=K.bldgs[e.type]
s.liftTargets[U.cell(e.x,e.y)]={id=e.id,type=e.type,x=e.x,y=e.y,site=m and m.key,canCapture=i,production=r and(r.kind=='conyard'or r.kind=='production')}
end
end
for _,e in ipairs(s.contacts)do
z(e)
local b,r=K.bldgs[e.type],K.units[e.type]
local i,m
if b and b.kind=='defense'then
i,m=b.range or 6,(b.vs and b.vs.arm or 0)>=2
elseif r and((r.vs.inf or 0)>0 or(r.vs.arm or 0)>0 or(r.vs.air or 0)>0)then
i,m=math.max(2,r.range or 4),(r.vs.arm or 0)>=2
elseif r and r.crusher then
i,m=0.5,false
elseif not r and not b and(e.category=='vehicle'or e.category=='infantry')then
i,m=4,e.category=='vehicle'
end
local A=(r or b or{}).vs
if i then s.guards[# s.guards+1]={x=e.x,y=e.y,r2=(i+1)^2,antiInf=not A or(A.inf or 0)>0 or m or i==0.5,antiArmor=m,antiAir=A and A.air}end
end
for _,p in pairs(w.sites)do if p.owner=='neutral'and p.alias then z({id=p.alias,type=p.type,x=p.x,y=p.y})end end


for k,p in pairs(w.enemyBldgs)do
local i=K.bldgs[p.type]
if not s.liftTargets[k]and i and(i.kind=='conyard'or i.kind=='production')and s.frame-p.frame<920 then
s.liftTargets[k]={type=p.type,x=p.x,y=p.y,production=true,report=true}
end
end
for _,row in pairs(s.captures)do
for id in pairs(row)do local i=s.enemy[id]or s.neutral[id];if i then z(i,true)end end
end
local I,F
for t,cap in pairs(K.transport)do
if cap.buy and s.offered[t]and(not F or cap.buy<F)then I,F=t,cap.buy end
end
for _,p in ipairs(s.production)do
if K.transport[p.type]and p.state=='building'then s.liftETA=(100-(p.progress or 0))*4;break end
end
local D=w.home or s.yard or s.mcv
if not D then return end
if s.frame<3600 then
local m,i=0,false
for _,e in pairs(s.liftTargets)do
if(e.production or e.site)and U.between(D,e)<38 and not c(s,D,e,false)then
i=i or e.production
m=m+1
if i and m>=2 then s.secondClaim=true;break end
end
end
end
local j=w.lift
local m=j and s.own[j.car]
if j and not m then o(s,300);return end
if not j then


if s.frame<(w.liftAfter or 0)then return end
local G,r,M,H
local B=I and not next(s.carriers)


local A=l(s,D,nil)
if B and A and U.between(D,A)>20 and s.cash.credits>=900 then s.wantLift=I end
for _,u in ipairs(s.units)do
if s.engineers[u.id]then
local e=l(s,u,u.id)
if e then
local d=U.between(u,e)
local C=c(s,u,e,false)
if B and d>12 and(C or d>18)then s.wantLift=I end
for id,cap in pairs(s.carriers)do
local v=s.own[id]
local J=v and s.air>0 and((K.units[v.type]or{}).role=='aa')and(s.count[v.type]or 0)<2
if v and not J and not(w.gunner and w.gunner.car==id)and v.mode~='repair'and not s.unloads[id]and
(g(s,u.id,'board',id)or cap.seats and U.between(u,v)<12)and not c(s,u,v,false)then
local i=d-U.between(u,v)-cap.travel*U.between(v,e)-3+(C and 14 or 0)
if c(s,v,e,cap.flies and'air'or true)then i=i-80 end
if i>0 and d>5 and(not H or i>H)then G,r,M,H=v,u,e,i end
end
end
end
end
end
if not G then


for _,v in ipairs(s.units)do
if v.mode=='repair'and s.carriers[v.id]and not g(s,v.id,'repair_vehicle')then
local e=l(s,v,nil)
if e and U.between(v,e)<24 and not c(s,v,e,true)then
w.lift={car=v.id,phase='drive',goal=e,since=s.frame};break
end
end
end
return
end
m=G
j={phase='pickup',eng=r.id,car=m.id,goal=M,since=s.frame}
w.lift=j
end
local B=s.own[j.eng]
local i=s.liftTargets[U.cell(j.goal.x,j.goal.y)]
if i and i.type==j.goal.type then j.goal=i else i=nil end
local r=i and not c(s,i,i,false)
if j.phase=='pickup'then
if not B and j.boarded and(g(s,m.id,'unload')or m.mode=='repair')then
j.phase,j.since='drive',s.frame
elseif not B or not r or s.frame-j.since>520 then
if B and not r then w.units[B.id].retreatUntil=s.frame+160 end
o(s,300);return
end
end
if j.phase=='drive'then
local A=s.carriers[m.id]or K.unknownTransport
if not r or c(s,m,j.goal,A.flies and'air'or true)or(m.health or 100)<45 or s.frame-j.since>1200 then
j.phase='return'
end
elseif j.phase=='drop'then
if not B then
for _,u in ipairs(s.units)do
if s.engineers[u.id]and not j.onFoot[u.id]and U.between(u,m)<=5 then B,j.eng=u,u.id;break end
end
end
if B then j.phase,j.since='capture',s.frame
elseif s.frame-j.since>150 then j.phase='return'end
end
if(j.phase=='drive'or j.phase=='return')and s.medics[m.id]then
local A,C
for _,a in ipairs(s.orders[m.id]or{})do
local v=a.kind=='repair_vehicle'and s.own[a.target]
if v and(v.health or 100)<80 and U.between(m,v)<14 and not c(s,m,v,true)then
local n=K.patientScore(v,U.between(m,v))
if not C or n>C then A,C=v,n end
end
end
if A and(j.phase=='return'or U.between(m,j.goal)>8 and C>28)then
j.patient=A.id
elseif j.patient and g(s,m.id,'repair_vehicle',j.patient)and s.own[j.patient]and(s.own[j.patient].health or 100)<95 and
U.between(m,s.own[j.patient])<15 and not c(s,m,s.own[j.patient],true)then

else j.patient=nil end
end
if j.phase=='capture'and(not B or not r or s.frame-j.since>220)then
if B and not r then w.units[B.id].retreatUntil=s.frame+160 end
o(s,320)
end
end

function L.intent(u,s)
local j=s.mem.lift
if not j or(j.car~=u.id and j.eng~=u.id)then return false end
local a
if u.id==j.eng then
if j.phase=='pickup'and(not j.boarded or s.frame-j.boarded>140)then
a=g(s,u.id,'board',j.car)
if not a and U.between(u,s.own[j.car])>3 then a=q(s,u,s.own[j.car])end
elseif j.phase=='capture'and U.between(u,j.goal)<=7 and not c(s,u,j.goal,false)then
if not j.captureSent or s.frame-j.captureSent>100 then a=g(s,u.id,'capture',j.goal.id)end
end
elseif j.phase=='pickup'and not j.boarded and not g(s,j.eng,'board',u.id)then

if s.frame-s.mem.units[u.id].born>150 then a=q(s,u,s.own[j.eng])end
elseif j.patient and(j.phase=='drive'or j.phase=='return')then
local h=s.mem.units[u.id]
if h.target~=j.patient or s.frame-h.sent>100 then a=g(s,u.id,'repair_vehicle',j.patient)end
elseif j.phase=='drive'then
if j.goal.id and U.between(u,j.goal)<=3.8 and not c(s,u,j.goal,false)then a=g(s,u.id,'unload')end
if not a then a=q(s,u,j.goal)end
elseif j.phase=='return'then
if U.between(u,s.mem.home)>7 then a=q(s,u,s.mem.home)
elseif u.mode=='repair'then o(s,450)
else a=g(s,u.id,'unload');if not a then o(s,450)end end
end
return true,a,148
end




function L.walk(u,s,h)
local p=s.mem.sites[h.site]
local e=l(s,u,u.id,true)
local m=h.target and h.captureSite and(s.mem.enemyBldgs[h.captureSite]or s.mem.sites[h.captureSite])
if m and s.frame-h.sent<420 and not s.enemy[h.target]and not s.siteAlias[h.target]and m.owner~='own'and not c(s,u,m,false)then


if not e or not e.production or U.between(u,m)<12 then return end
end
if not e and p and p.owner~='own'then e=p end
if e and not c(s,u,e,false)and(s.frame>=(h.retreatUntil or 0)or U.between(u,e)<4)then
local i=e.alias or e.id
local a=i and g(s,u.id,'capture',i)


local r=s.liftETA
if r and U.between(u,e)>15 and r<7*U.between(u,e)then return end
if a then
if h.target==i and s.frame-h.sent<320 then return end
return a,139
end
if not i and s.frame-h.sent>=45 then return q(s,u,e),90 end
end
if(not e or c(s,u,e,false))and s.repairCount==0 then
for _,a in ipairs(s.orders[u.id]or{})do
local v=a.kind=='board'and s.own[a.target]
local i=v and s.carriers[v.id]
if i and i.repairGunner and(s.air==0 or(s.count[v.type]or 0)>1)and not c(s,u,v,false)and not(s.mem.lift and s.mem.lift.car==v.id)then
for _,t in ipairs(s.units)do
if t.category=='vehicle'and(t.health or 100)<75 and U.between(t,v)<14 then
if h.target~=v.id or s.frame-h.sent>150 then return a,130 end
return
end
end
end
end
end


if(e and c(s,u,e,false))or c(s,u,u,false)or(h.target and not e)then
h.retreatUntil=s.frame+120
end
if s.frame<(h.retreatUntil or 0)and(U.between(u,s.mem.home)>4 or h.target)then
return q(s,u,s.mem.home,h.target~=nil),146
end
if not e and not h.target and s.frame>=(h.retreatUntil or 0)and s.frame<4200 then


local i,r
for _,v in ipairs(s.units)do
local w=s.mem.units[v.id]
if w and w.scoutGoal then
local d=U.between(v,s.mem.home)
if d>7 and(not r or d>r)then i,r=v,d end
end
end
if i and U.between(u,i)>6 and not c(s,u,i,false)then return q(s,u,i),78 end
end
end

function L.record(s,a)
local j=s.mem.lift
if not j then return end
if a.kind=='board'and a.unit==j.eng and a.target==j.car then j.boarded=s.frame end
if a.kind=='unload'and a.unit==j.car then
if j.phase=='return'then o(s,450);return end
j.phase,j.since,j.onFoot='drop',s.frame,{}
for _,u in ipairs(s.units)do j.onFoot[u.id]=true end
end
if a.kind=='capture'and a.unit==j.eng then j.captureSent=s.frame end
end
return L
end

__modules["tac.gunners"] = function()


local K=require('lib.knowledge')
local U=require('lib.util')
local G={}

local function g(s,e)
local f=s.blastValues[e.id]
if f~=nil then return f end
s.blastValues[e.id]=0
if K.targetClass(e)=='air'then return nil end
local c=0
for _,v in ipairs(s.contacts)do
if K.targetClass(v)~='air'and U.dist2(v.x,v.y,e.x,e.y)<=9 then
local i=K.units[v.type]or K.bldgs[v.type]
c=c+math.min(1200,i and i.cost or 200)*(v.category=='building'and.55 or.85)
end
end
if c<1250 then return nil end
for _,b in ipairs(s.buildings)do if U.between(b,e)<6 then return nil end end
for _,v in ipairs(s.units)do if v.id~=s.gunCar and U.between(v,e)<6 then return nil end end
s.blastValues[e.id]=c
return c
end

local function D(s,c)
local p=K.gunnerModes[c]
if p.blast then return s.blastPrize and 122 or 0 end
local m=s.threatMix
local n=m.inf+m.arm+m.air+math.min(2,m.bld)
if n==0 then return 0 end
local v=p.vs
return 55+26*((v.inf or 0)*m.inf+(v.arm or 0)*m.arm+(v.air or 0)*m.air+(v.bld or 0)*math.min(2,m.bld))/n+math.min(p.range,14)*.4
end

function G.prepare(s,l)
s.blastValues={}
local j=l.gunner
if j then
local c=s.own[j.car]
if not c or c.mode=='repair'then l.gunner=nil;return end
if not j.loaded then
if j.sent and not s.own[j.man]and s.unloads[j.car]then j.loaded=true;j.lastPrize=s.frame
elseif not s.own[j.man]or s.frame-j.start>420 then l.gunner=nil;l.gunRetry=s.frame+240;return end
elseif s.own[j.man]then l.gunner=nil;return end
s.gunCar=j.car
end
local f=s.offered.FV
local k={}
for id,cap in pairs(s.carriers)do
if cap.repairGunner and not s.medics[id]and not s.unloads[id]and not(l.lift and l.lift.car==id)then k[# k+1]=s.own[id]end
end
local r=s.count.NACNST and s.count.GACNST
if not j and# k==0 and not f and not r and not s.count.GACNST then return end
local o=r or j and K.gunnerModes[j.mode].blast or s.offered.IVAN or s.offered.CIVAN or s.offered.TERROR or s.count.IVAN or s.count.CIVAN or s.count.TERROR
if o then
for _,e in ipairs(s.contacts)do
local w=g(s,e)
if w and w>0 then s.blastPrize=w;break end
end
end
if j then return end
if l.gunRetry and s.frame<l.gunRetry then return end
local q,z,A,i,c
for t,mode in pairs(K.gunnerMode)do if s.count[t]or s.offered[t]then
local v=D(s,mode)

if s.air>0 and(s.count.FV or 0)<=1 and not K.gunnerModes[mode].vs.air then v=0 end
if v>=96 then
for _,u in ipairs(s.units)do if u.type==t then
for _,car in ipairs(k)do
local a=(s.boards[u.id]or{})[car.id]
local n=v-U.between(u,car)*1.2
if a and n>80 and(not z or n>z)then
q,z={car=car.id,man=u.id,mode=mode,start=s.frame},n
end
end
if# k==0 and f and(s.count.FV or 0)==0 and v>108 and(not c or v>c)then A,i,c='FV',600,v end
end end
local B=K.units[t]
if# k>0 and B and s.offered[t]and not s.count[t]and v>108 and(not c or v>c)then A,i,c=t,B.cost,v end
end
end end



local C=(s.count.FV or 0)+(s.queued.FV or 0)
if not q and# k==0 and r and s.blastPrize and f and s.offered.IVAN and C<2 and s.cash.credits>=2600 then
if not s.count.IVAN and not s.queued.IVAN then A,i='IVAN',K.units.IVAN.cost
elseif s.count.IVAN and not s.queued.FV then A,i='FV',K.transport.FV.buy end
end
if q then l.gunner=q;s.gunCar=q.car
elseif A and s.cash.credits>=i+800 then s.gunBuy,s.gunCost=A,i
elseif s.cash.credits>=2500 and s.count[l.faction.factory]then
for _,path in ipairs(K.mixedTech)do
local B=path.mode and(# k>0 or f)and D(s,path.mode)>104 or
not path.mode and(s.count.IVAN or s.count.SHK or s.count.VIRUS)
if path.yard~=l.faction.yard and s.count[path.yard]and B and not s.offered[path.product]then
for _,t in ipairs(path.needs)do
if not s.count[t]and(s.offered[t]or s.queued[t])then
if not s.queued[t]then s.gunBuy,s.gunCost=t,K.bldgs[t].cost end
break
end
end
if s.gunBuy then break end
end
end
end
end

function G.intent(s,u)
local j=s.mem.gunner
if not j then return false end
if not j.loaded then
if u.id==j.car then return true end
if u.id==j.man then
local a=(s.boards[u.id]or{})[j.car]
return true,(not j.sent or s.frame-j.sent>140)and a or nil,138
end
return false
end
if u.id~=j.car then return false end
local c=K.gunnerModes[j.mode]
local k,f
local h=s.mem.units[u.id]
for _,a in ipairs(s.orders[u.id]or{})do
local e=a.kind=='attack'and s.enemy[a.target]
if e and K.effect(c,e)>0 then
local d=U.between(u,e)
local i=c.blast and g(s,e)or 0
if not c.blast or i and i>=1250 then
local n=88+K.effect(c,e)*8+math.min(32,(i or 0)/85)+(100-(e.health or 100))*.18-d*.65
if n>60 and(not f or n>f)then k,f=a,n end
end
end
end
if k then
j.lastPrize=s.frame
if k.target==h.target and s.frame-h.sent<120 then return true end
return true,k,f
end




if c.blast and h.target and s.enemy[h.target]and(g(s,s.enemy[h.target])or 0)>=1250 then return true end
if c.blast and(h.target or s.frame-(j.lastPrize or s.frame)>200)then
if U.between(u,s.mem.home)<7 and s.frame-j.lastPrize>200 and s.unloads[u.id]then
local i=true
for _,e in ipairs(s.contacts)do if U.between(u,e)<9 then i=false;break end end
if i then return true,s.unloads[u.id],132 end
end
if not h.target and s.frame-h.sent<90 then return true end
local l,i
for _,a in ipairs(s.orders[u.id]or{})do
if a.kind=='move'then
local d=U.between(a,s.mem.home)
if not i or d<i then l,i=a,d end
end
end
return true,l,145
end
if not c.blast then

s.gunProfile={role='brawler',range=c.range,vs=c.vs,cost=600}
return false
end
return true
end

function G.record(s,a)
local j=s.mem.gunner
if not j then return end
if a.kind=='board'and a.unit==j.man and a.target==j.car then j.sent=s.frame end
if a.kind=='unload'and a.unit==j.car then s.mem.gunner=nil;s.mem.gunRetry=s.frame+400 end
end
return G
end

__modules["tac.miner_cashout"] = function()






























local U=require('lib.util')
local K=require('lib.knowledge')
local C={}



local m=240
local i=560
local n=200
local f=3

local function g(t)
local c=K.units[t]
return c and c.role=="miner"
end



local function o(s)
local e={}
for _,b in ipairs(s.buildings)do
local c=K.bldgs[b.type]
if c and c.kind=="refinery"then e[# e+1]=b end
end
return e
end

local function z(s)
local c=s.cash.credits
if c<100 then
for _,p in ipairs(s.production)do
if p.state=="building"or p.state=="paused"then return true end
end
end
if c<600 then
for _,p in ipairs(s.production)do
if(p.state=="building"or p.state=="paused")and(p.progress or 0)>0 then
local e=K.units[p.type]
if not(e and e.role=="miner")then return true end
end
end
end
return false
end



local function A(c,u)
local e=c.oreMap and c.oreMap[U.cell(u.x,u.y)]
return e~=nil
end




local function q(s,e,u,h)
if not e.cashoutDwell then e.cashoutDwell={}end
if A(e,u)then
local c=e.cashoutDwell[u.id]
if not c then
c=math.min(s.frame,h.moved)
e.cashoutDwell[u.id]=c
end
return s.frame-c
end
e.cashoutDwell[u.id]=nil
return 0
end

local function e(c,u)
for _,r in ipairs(c)do


if math.abs(u.x-(r.x+2))<=f and math.abs(u.y-(r.y+2))<=f then
return true
end
end
return false
end


function C.bids(s,c,J,H)



if not c.cashoutDwell then c.cashoutDwell={}end
local v={}
for _,u in ipairs(s.units)do
if g(u.type)then
v[u.id]=q(s,c,u,c.units[u.id]or{moved=s.frame})
end
end
for id in pairs(c.cashoutDwell)do
if not s.own[id]then c.cashoutDwell[id]=nil end
end
if not z(s)then return{}end
if not c.cashout then c.cashout={}end



local w=c.cashoutIncome and s.cash.credits>c.cashoutIncome
if w then c.cashoutIncome=nil end
local l=0
local j={}
for id,run in pairs(c.cashout)do
if not s.own[id]or s.frame-run.sent>=i or w then
c.cashout[id]=nil
else
l=l+1
j[run.ref]=true
end
end
if l>0 then return{}end

local B=o(s)
if# B==0 then return{}end

local G={}
for _,u in ipairs(s.units)do
if g(u.type)then
local h=c.units[u.id]
if h and s.frame-h.sent>=n and not e(B,u)then
local E=u.cargo and u.cargo>=2
local F=A(c,u)and(v[u.id]or 0)>=m
if E or F then


local k,I
for _,r in ipairs(B)do
if not j[r.id]then
local d=U.between(u,r)
if not I or d<I then k,I=r,d end
end
end
if k then
local D=H and H.order("enter",u.id,k.id)
if D then
G[# G+1]={
action={
id=D,kind="enter",
unit=u.id,target=k.id,
x=k.x,y=k.y,
},
priority=26,
}



break
end
end
end
end
end
end
return G
end



function C.record(s,c,a)
if a and a.kind=="enter"and a.unit and a.target then
if not c.cashout then c.cashout={}end
c.cashout[a.unit]={ref=a.target,sent=s.frame}
c.cashoutIncome=s.cash.credits
end
end

return C
end

__modules["tac.naval"] = function()


local U=require('lib.util')
local K=require('lib.knowledge')
local N={}
local B={LCRF=true,SAPC=true,YHVR=true}


local C={DEST=1000,CARRIER=2000,DRED=2000,BSUB=2000,SUB=1000}
local r={JUMPJET=600,ORCA=1200,BEAG=1200,DISK=1750,ZEP=2000}
local G={'JUMPJET','DEST','ORCA','BEAG','SUB','DISK','DRED','BSUB','CARRIER','ZEP'}
local function z(t)return(K.bldgs[t]or{}).kind=='dock'end
local function j(p)return U.cell(math.floor(p.x/8),math.floor(p.y/8))end

function N.prepare(s,o,i)
local n=o.naval or{coast={},visited={}}
o.naval=n
local c,d,A,D
for _,e in ipairs(s.contacts)do
if z(e.type)or B[e.type]then
local v=U.between(e,o.home)-(z(e.type)and 1000 or 0)
if not d or v<d then c,d=e,v end
if B[e.type]then n.ferry={x=e.x,y=e.y,frame=s.frame}end
elseif e.category=='building'then A=true;n.sawBase=true
elseif U.between(e,o.home)<18 then D=true end
end
if c then n.lastSea=s.frame end


local q=not A and(n.sawBase and s.frame>=4000 or s.frame>8000 and s.frame-o.lastEnemyContact>1800)
if not c and not n.lastSea and not q then return end
local g
for _,b in pairs(o.enemyBldgs)do
if z(b.type)then
if not g or b.frame>g.frame then g=b end
else A=true end
end
local f=c or g
if not f and n.ferry and s.frame-n.ferry.frame<450 then f=n.ferry end
if not f and(A or not q and s.frame-(n.lastSea or-10000)>3600)then return end
if s.frame>=(n.nextSurvey or 0)then
n.nextSurvey=s.frame+96
for _,p in ipairs(s.terrain)do
if p.kind==2 or p.kind==6 then
local k=j(p)
if not n.coast[k]or p.kind==6 then n.coast[k]={x=p.x,y=p.y,kind=p.kind}end
end
end
end
if not f and not next(n.coast)then return end
s.naval={goal=f,live=c,quiet=not D and not A}
if s.naval.quiet and(f or n.sawBase or n.lastSea)then


i.goal,i.stage,i.committed=o.home,o.home,false
end
local l,E,m
for _,u in ipairs(s.units)do
if r[u.type]or C[u.type]then
m=true
local v=U.between(u,f or s.rally)-(u.id==n.scout and 12 or 0)-(r[u.type]and 16 or 0)
if not E or v<E then l,E=u,v end
end
end
if l then
n.scout=l.id
if not f and(not n.leg or U.between(l,n.leg)<5 or s.frame-n.legFrame>280)then
if n.leg then n.visited[j(n.leg)]=s.frame end
local F,w
for k,p in pairs(n.coast)do
if U.between(l,p)>4 and s.frame-(n.visited[k]or-10000)>900 then
local v=-U.between(l,p)+(p.kind==6 and 8 or 0)
if not w or v>w or v==w and k<j(F)then F,w=p,v end
end
end
n.leg,n.legFrame=F,s.frame
elseif f then n.leg=nil end
end
if m or not s.naval.quiet or o.recovering or s.frame-o.openingOrder<20 then return end
for _,t in ipairs(G)do if s.queued[t]then return end end


for _,t in ipairs(G)do
local a=s.offered[t]
if a and not s.lanes[a.category]and s.cash.credits>=(r[t]or C[t])+(i.savingGoal or 0)
and(not i.build or i.priority<119)then i.build,i.priority=a,119;return end
end
if f and s.cash.credits>=2200+(i.savingGoal or 0)and(not i.build or i.priority<119)then
for _,t in ipairs({'GAYARD','NAYARD','YAYARD'})do
if s.offered[t]and not s.count[t]and not s.lanes.building then i.build,i.priority=s.offered[t],119;return end
end
end
end

function N.intent(s,u,m)
local q,n=s.naval,s.mem.naval
local w=r[u.type]
if not w and not C[u.type]then return false end
if m and m.stance=='defense'or s.engineers[u.id]then return false end
local h=s.mem.units[u.id]
local g=q.goal or n.leg
local i,c,f,l
for _,a in ipairs(s.orders[u.id]or{})do
local e=a.kind=='attack'and s.enemy[a.target]
if e and(z(e.type)or B[e.type])then
local v=126+(z(e.type)and 8 or 0)-math.min(10,U.between(e,u)*.1)
if not l or v>l then f,l=a,v end
elseif g and u.id==n.scout and(a.kind=='move'or a.kind=='attack_move')then
local o=U.between(u,g)-U.between(a,g)
if o>.3 and(not c or o>c)then i,c=a,o end
end
end
if f then
if h.target==f.target and s.frame-h.sent<160 then return true end
return true,f,l
end
if u.id~=n.scout then return false end
if not g then

for _,a in ipairs(s.orders[u.id]or{})do
if a.kind=='move'then
local k=j(a)
local v=(n.coast[k]and 0 or 5)+math.min(45,U.between(a,s.mem.home))*.15
-math.max(0,600-(s.frame-(n.visited[k]or-10000)))
if not c or v>c then i,c=a,v end
end
end
end
if not q.quiet and not q.live then return false end
if i and s.frame-h.sent>=24 and(not h.dst or U.between(u,h.dst)<2 or s.frame-h.sent>96)then
if not g then n.visited[j(u)]=s.frame end
return true,i,94
end
return true
end
return N
end









local j=require("lib.util")
local K=require("lib.knowledge")
local T=require("lib.state")
local N=require("lib.macro")
local al=require("lib.ops")
local sq=require("lib.squad")
local am=require("tac")

local f=T.newMemory()
local P=require('lib.objectives')
local ad=require('tac.engineer_lift')
local M=require('tac.gunners')
local X=require('tac.backdoor_watch')
local ae=require('tac.naval')
local Q=require('tac.miner_cashout')

return function(r)


local Y=r.frame()



local af=Y>36000 and 256 or Y>18000 and 96 or Y>15000 and 40 or Y>5000 and 24 or 8
if f.lastDecision and Y-f.lastDecision<af then return nil end
f.lastDecision=Y
local s=T.fold(r,f)
if not s then return nil end
s.mem=f
if not f.faction then return nil end
if not s.rally then return nil end
local A=f.faction

al.update(s,f)
ad.prepare(s,f,A)
M.prepare(s,f)
local o=N.plan(s,r,f,A)
if not o then return nil end
ae.prepare(s,f,o)
P.scouts(s,f,A,r)


local V=sq.assign(s,f,o)
local C={}
if V then
for _,group in pairs(V)do


if# group.ids>0 then
local c,g,n=0,0,0
for _,id in ipairs(group.ids)do
local m=s.own[id]
if m then c,g,n=c+m.x,g+m.y,n+1 end
end
if n>0 then
c,g=c/n,g/n
group.fightVerdict=sq.shouldFight(group.ids,s,f,c,g,group.stance)
end
end
for _,id in ipairs(group.ids)do
C[id]={squad=group,stance=group.stance}
end
end
end


local w={}
s.captureClaims={}
for _,u in ipairs(s.units)do
local h=f.units[u.id]
if s.engineers[u.id]and h.target and s.frame-h.sent<420 then
s.captureClaims[h.target]=u.id
end
end




local c={}
for _,b in ipairs(X.plan(s,f,A)or{})do
c[# c+1]=b
end


if o.build then
c[# c+1]={action=o.build,priority=o.priority}
end



if not f.holdCtl then f.holdCtl={}end
local Z=420
local z=(o.savingGoal or 0)>0 and s.cash.credits<(o.savingGoal or 0)
local aa=1500
local g,B=nil,false



local E={}
for _,p in ipairs(s.production)do
if p.state=='paused'then
local l=f.pauses and f.pauses[p.category]
E[p.category]=l and l.type==p.type and l.progress==p.progress and l
or{type=p.type,progress=p.progress,since=s.frame}
end
local l=p.category=="building"or p.category=="defense"
if l and p.state=="building"then
g=p
elseif not l and(p.state=="building"or p.state=="paused")then
B=true
end
end
f.pauses=E
local q=(s.queued[A.miner]or 0)>0
local function G(t)
return o.airCoverNeeded and(t==A.flak or t==A.aaInf)
end
local function v(t,l)
return o.agenda.protect[t]
end



local H=0
if f.home then
for _,e in ipairs(s.contacts or{})do
if e.category~="building"and j.between(e,f.home)<16 then
H=H+1
end
end
end
if H>=3 and s.cash.credits<Z and g and B then
for _,a in ipairs(r.actions("hold"))do
if a.kind=="hold"and a.category=="building"
and a.type==g.type then
c[# c+1]={action=a,priority=115}
break
end
end
end












if(g and s.cash.credits<500)or z then



local l={}
for _,p in ipairs(s.production)do




local D=p.category=="building"or p.category=="defense"
if not D and p.state=="building"and not l[p.type]then
local F=K.units[p.type]
local I=F and F.role=="miner"or p.category=='vehicle'and q or G(p.type)or v(p.type,p.progress)
if not I then
for _,a in ipairs(r.actions("hold"))do
if a.kind=="hold"and a.category==p.category
and a.type==p.type then
c[# c+1]={action=a,priority=114}
l[p.type]=true
break
end
end
end
end
end
end



for _,a in ipairs(r.actions('cancel'))do
local D=E[a.category]
if D and D.type==a.type and(a.category=='vehicle'or a.category=='infantry')then
local F=f.holdCtl[a.type]
local I=K.units[a.type]
local l=(s.count[A.miner]or 0)<4 or a.category=='vehicle'and q
if l and s.count[A.factory]and not(I and I.role=='miner')and not G(a.type)and not v(a.type,D.progress)
and(D.progress or 0)<65 and(not F or s.frame-F>=1000)
and(s.cash.credits<1100 or s.frame-D.since>=1000)
and(not D.retry or s.frame>=D.retry)then
c[# c+1]={action=a,priority=124}
end
end
end

















if s.contacts and# s.contacts>0 then
local l=0
if f.home then
for _,e in ipairs(s.contacts or{})do
if e.category~="building"and j.between(e,f.home)<16 then
l=l+1
end
end
end
if l>=3 then
for _,p in ipairs(s.production)do
if p.category=="building"and p.state=="paused"then
local D=K.bldgs[p.type]



local F=D and D.kind~="power"
and D.kind~="refinery"and D.kind~="production"
and D.kind~="conyard"






if F and(f.armorSpecHigh or 0)>=2
and(p.type==A.radar or p.type==A.tech)then
F=false
end
if F then
for _,a in ipairs(r.actions("cancel"))do
if a.kind=="cancel"and a.type==p.type and a.category=="building"then
c[# c+1]={action=a,priority=123}
j.log(r,"cancel-tech",p.type,p.progress or 0,"cash",s.cash.credits,
"rec",f.recovering and 1 or 0,"inv",l)
break
end
end
break
end
end
end
end
end



local ab=math.max(700,(o.savingGoal or 0)-200)
for _,a in ipairs(r.actions('resume'))do
local F=E[a.category]
if F and F.type==a.type then
local l=a.type==A.miner or a.category=='vehicle'and q
local I=a.category=='building'or a.category=='defense'
local D=l and 450 or math.min(aa,ab)
local J=v(a.type,F.progress)
if J then
D=math.min(D,math.max(400,K.units[a.type].cost*(100-(F.progress or 0))/100))
end
local L=s.cash.credits>=D
if L and(I or l or G(a.type)or J or not z)
and(not F.retry or s.frame>=F.retry)then
c[# c+1]={action=a,priority=l and 122 or J and 121 or 100}
end
end
end


if s.mcv and not s.yard and not(o.build and o.build.kind=="deploy")then
local h=f.units[s.mcv.id]
if h and s.frame-h.sent>=50 and(not h.dst or s.frame-h.moved>75 or j.between(s.mcv,h.dst)<1.5)then
local D={}
for _,p in ipairs(r.terrain())do D[j.cell(p.x,p.y)]=p.kind end
for _,a in ipairs(s.orders[s.mcv.id]or{})do
if a.kind=="move"then


local l=86
for x=a.x-1,a.x+2 do for y=a.y-1,a.y+2 do
local k=D[j.cell(x,y)]
l=l+(k==0 and 2 or k==nil and-2 or 0)
end end
if h.visits[j.cell(a.x,a.y)]then l=l-20 end
c[# c+1]={action=a,priority=l}
end
end
end
end


for _,a in ipairs(r.actions("repair"))do
local b=s.own[a.unit]
if b and b.health and b.health<=55 and s.cash.credits>=300 then
local l=K.bldgs[b.type]
local D=(l and l.kind=="defense")and 96 or 88
c[# c+1]={action=a,priority=D}
end
end




if(s.count[A.yard]or 0)>1 and j.between(f.home,s.rally)>=28 then
for _,a in ipairs(r.actions('sell'))do
local b=s.own[a.unit]
if b and b.type==A.yard and j.between(b,f.home)>24 then
c[# c+1]={action=a,priority=128}
break
end
end
end









do
local F=0
for _,u in ipairs(s.units)do
local l=K.units[u.type]
if l and l.role=="miner"then F=F+1 end
end





if F==0 and s.cash.credits<1350 and f.recovering then
local J,l
local L=(s.cash.powerOutput or 0)-(s.cash.powerDrain or 0)
for _,a in ipairs(r.actions("sell"))do
local D=K.bldgs[a.type]
local I=0
if D then



if D.kind=="radar"or D.kind=="tech"or D.kind=="repair"then
I=100+(D.cost or 0)/50
elseif D.kind=="power"and L>150 then
I=40
elseif D.kind=="defense"then
I=30
end
end
if not l or I>l then J,l=a,I end
end
if J and l>0 then
c[# c+1]={action=J,priority=119}
j.log(r,"scorched-sell",J.type,"cash",s.cash.credits)
end
end
end




local U=# s.units
local ag=math.min(U,math.max(6,math.floor(260/math.max(1,# s.contacts))))
local W=(f.slice or 0)%math.max(1,U)
for i=1,ag do
local u=s.units[1+(W+i-1)%U]
local l,a,p=ad.intent(u,s)
if not l then l,a,p=M.intent(s,u)end
if not l and s.naval then l,a,p=ae.intent(s,u,C[u.id])end
if not l then a,p=am.unitIntent(u,s,o,A,C[u.id],w)end
if a then c[# c+1]={action=a,priority=p}end
if a and a.kind=="attack"then w[a.target]=(w[a.target]or 0)+20 end
if a and a.kind=="capture"then s.captureClaims[a.target]=u.id end
end
f.slice=W+ag





local I={}
for _,u in ipairs(s.units)do
local h=f.units[u.id]
local ah,aj=s.frame-h.moved,s.frame-h.sent
local D=h.oreStep and aj<=480
local ai=D and h.dst and u.x==h.dst.x and u.y==h.dst.y
local J=s.harvesters[u.id]
local F=u.type=='CMIN'or u.type=='HARV'



local R=f.cashout and f.cashout[u.id]and s.frame-f.cashout[u.id].sent<560
if not R and(J or F)and(((h.moved==h.born or ah>=120)and aj>=240)or(D and h.moved>h.sent))then
local L,l,ac
local O=s.orders[u.id]or{}
for _,a in ipairs(O)do
if a.kind=="harvest"then
local k=j.cell(a.x,a.y)
local S=f.oreMap[k]
local d=j.between(u,a)-(S and S.gems and 8 or 0)
if(not L or d<l or d==l and k<ac)and not N.exposedOre(s,u,a)then
L,l,ac=a,d,k
end
end
end
if L then c[# c+1]={action=L,priority=20}
elseif not J and F and# O>0
and(ah>=360 and aj>=360 or ai and ah>=32)
and not f.oreMap[j.cell(u.x,u.y)]then


local S
for k,p in pairs(f.oreMap)do
local d=j.between(u,p)-(p.gems and 8 or 0)
if(not S or d<l or d==l and k<ac)and not N.exposedOre(s,u,p)then
S,l,ac=p,d,k
end
end
if S then
local ak=j.between(u,S)-0.5
l=nil
for _,a in ipairs(O)do
if a.kind=='move'then
local d,k=j.between(a,S),j.cell(a.x,a.y)
if d<=ak and(not l or d<l or d==l and k<ac)
and not N.exposedOre(s,u,a)then L,l,ac=a,d,k end
end
end
if L then I[L]=true;c[# c+1]={action=L,priority=19}end
end
end
end
end




for _,b in ipairs(Q.bids(s,f,A,r))do
c[# c+1]=b
end

if# c==0 then return nil end




table.sort(c,function(a,b)return a.priority>b.priority end)
local R=1
if r.limits then
local l=r.limits()
if l and l.maxOrdersPerStep then R=math.max(1,l.maxOrdersPerStep)end
end
local D,F={},{}
local J={}
for _,bid in ipairs(c)do
local a=bid.action
local L=a.unit
local l
if not L and(a.kind=="produce"or a.kind=="place"or a.kind=="cancel"
or a.kind=="hold"or a.kind=="resume")then







l="lane:"..(a.category or a.kind)
end
local O=L and D[L]or l and F[l]
if not O then
J[# J+1]=a
if L then D[L]=true end
if l then F[l]=true end
if# J>=R then break end
end
end


for _,a in ipairs(J)do

if a.unit then
local h=f.units[a.unit]
if h and(I[a]or h.oreStep)then h.oreStep=I[a]end
end
if a.kind=='hold'then f.holdCtl[a.type]=s.frame
elseif a.kind=='resume'or a.kind=='cancel'then
f.holdCtl[a.type]=nil
local l=E[a.category]
if l then l.retry=s.frame+64 end
end
T.recordOrder(s,f,a)
ad.record(s,a)
M.record(s,a)
Q.record(s,f,a)
end




for _,a in ipairs(J)do
if a.kind=="produce"or a.kind=="place"or a.kind=="hold"or a.kind=="resume"then
j.log(r,"f"..s.frame,a.kind,a.type or a.unit or"?","cash",s.cash.credits)
end
end
if s.frame%480==0 then
j.log(r,"hb f"..s.frame,"cash",s.cash.credits,"tanks",# s.tanks,
"units",# s.units,"save",o.savingGoal or 0)
end

if R>1 and# J>1 then
local l={}
for i,a in ipairs(J)do l[i]=a.id end
return l
end
return J[1].id
end
