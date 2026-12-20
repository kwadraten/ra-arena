#pragma once
#include "core.hpp"
#include "strike.hpp"
#include "flak.hpp"
#include "fleet.hpp"
#include "recon.hpp"
#include "armor.hpp"
namespace tigris {

struct Tactics {
    Turn& g;
    Memory& m;
    Fleet fleet;
    Recon recon;
    unordered_map<S,int> reserved;
    Tactics(Turn& t):g(t),m(g.mem),fleet(t),recon(t){}
    void spy(){
        for(auto& sw:g.v["superweapons"].array()){
            S type=sw["type"].string();if(sw["target"].string()!="cell")continue;
            P p;
            if(type=="SpyPlaneSpecial"){
                p=g.goal;
                if(!g.land){
                    constexpr P dirs[]={{0,0},{-4,0},{2,4},{2,-4},{6,4},{-6,5},{7,-6},{-5,-5},{0,9},{9,0},{-9,0},{0,-9}};
                    p=starts[g.mode][m.guess]+dirs[m.flights%12];
                    if(m.flights%2==0&&m.capital.valid()&&g.tick-m.lastCapital<620)p=m.capital;
                    if(!g.mainTarget&&m.flights%2){
                        int recent=-1;
                        for(auto& x:m.sites)if(x.seen>recent&&g.tick-x.seen<550){recent=x.seen;p=x.p;}
                    }
                    m.flights++;
                }else p=starts[g.mode][m.guess];
                if(!interior(g.mode,p))p=starts[g.mode][m.guess];
                m.lastSpy=g.tick;
            }else if(type=="NukeSpecial"&&g.mainTarget){
                p=nukeAim(g);
            }else if(type=="IronCurtainSpecial"){
                for(auto& u:g.units)if(u.t=="HTNK"&&dist(u.p,g.goal)<14){p=u.p;break;}
            }
            if(interior(g.mode,p)&&g.push(req::superweapon(g.tick,type,p.x,p.y)))break;
        }
    }
    P pickup(){constexpr P a[]={{120,82},{80,45},{49,83},{79,119}};return a[g.spawn];}
    P drop(){
        constexpr P a[]={{89,86},{78,77},{76,78},{90,87}};
        constexpr P alt[]={{82,81},{86,84},{78,77},{85,76},{90,83},{77,81},{95,76}};
        return m.seaCourse==0?a[g.spawn]:alt[(m.seaCourse-1)%7];
    }
    void ferry(const Unit& u){
        if(m.ferry==0){
            if(dist(u.p,pickup())>2.5&&g.tick-g.tr(u).born<150){g.march(u,pickup(),false);return;}
            m.ferry=1;m.lastBoard=g.tick;
        }
        if(m.ferry==1){
            if(g.count("SENGINEER")==0&&m.total("SENGINEER")>=m.needEngineers)m.ferry=2;
            else if(g.tick-m.lastBoard>85){m.ferry=2;}
            else return;
            m.sailing=g.tick;m.stuck=g.tick;
        }
        if(m.ferry==2){
            if(g.tick-max(m.stuck,g.tr(u).moved)>15 || g.tick-m.sailing>120){
                m.stuck=g.tick;m.sailing=g.tick;++m.seaCourse;
            }
            if(dist(u.p,drop())<=3.5||dist(u.p,{83,82})<8){
                if(g.tick-m.unloadTime>=10&&g.self(u,"unload")){m.unloadTime=g.tick;m.ferry=3;}
                else if(g.tick-m.unloadTime>=10)g.march(u,drop(),false);
            }else g.march(u,drop(),false);
        }else if(g.tick-m.unloadTime>24) {
            if(m.total("SENGINEER")<(m.relief?m.needEngineers+1:9)&&g.tick-m.sailing<120){
                m.ferry=2;m.stuck=g.tick;++m.seaCourse;
            }else if(g.tick-m.unloadTime>42)fleet.scout(u);
        }
    }
    unordered_set<int> assigned;
    void oilTeam(const Unit& u){
        if(m.ferry<2){
            auto boat=g.first("SAPC");
            if(boat&&m.ferry==1&&g.focus(u,*boat,"board",18))return;
            g.march(u,pickup(),false);return;
        }
        constexpr P sites[]={{72,73},{78,72},{71,79},{96,95},{90,96},{97,90}};
        P best;double score=1e9;
        for(auto p:sites){
            bool taken=assigned.contains(p.key());
            for(auto& b:g.buildings)if(b.t=="CAOILD"&&dist(p,b.p)<2)taken=true;
            if(taken)continue;
            double value=dist(u.p,p)-(g.tr(u).dest==p?18:0);
            if(value<score){score=value;best=p;}
        }
        if(!best.valid())return;
        assigned.insert(best.key());
        for(auto& e:g.neutral)if(e.t=="CAOILD"&&e.p==best&&g.focus(u,e,"capture",30))return;
        for(auto& e:g.enemies)if(e.t=="CAOILD"&&e.p==best&&g.focus(u,e,"capture",30))return;
        g.march(u,best,false);
    }
    void engineer(const Unit& u){
        auto& t=g.tr(u);
        if(g.wealth){oilTeam(u);return;}
        if(g.sea){
            if(g.raid()&&t.job>2){
                const Unit* best=nullptr;double score=-1e9;
                for(auto a:g.targeted[u.id])if((*a)["kind"].string()=="capture"){
                    auto e=g.object((*a)["target"].string());if(!e||!e->building||dist(e->p,u.p)>20)continue;
                    double val=(e->t.ends_with("CNST")?40:e->t.ends_with("WEAP")?32:e->t.ends_with("POWR")?23:important(e->t)?19:10)-dist(e->p,u.p);
                    if(g.diversion()&&e->t=="CAOILD")val+=45;
                    if(assigned.contains(e->p.key()))val-=55;
                    if(t.order=="capture"&&t.dest==e->p)val+=12;
                    if(val>score){score=val;best=e;}
                }
                if(best){assigned.insert(best->p.key());if(g.focus(u,*best,"capture",22))return;}
                g.march(u,g.goal,false);return;
            }
            auto aims=oils[g.spawn];P goal=aims[(t.job-1)%2];
            for(auto& b:g.buildings)if(b.t=="CAOILD"&&dist(b.p,goal)<2)goal=aims[t.job%2];
            const Unit* target=nullptr;
            for(auto& e:g.neutral)if(e.t=="CAOILD"&&(!target||dist(e.p,goal)<dist(target->p,goal)))target=&e;
            if(target&&dist(target->p,goal)<=2&&g.focus(u,*target,"capture",35))return;
            g.march(u,goal,false);
        }else{
            bool factories=g.enemy("GAWEAP")+g.enemy("GAAIRC")+g.enemy("AMRADR")>0;
            if(m.allied&&g.spawn==0&&g.count("E2")>10){
                for(auto& e:g.enemies)if((one(e.t,{"GAWEAP","GAAIRC","AMRADR"})||(!factories&&one(e.t,{"GAREFN","GAPILE"})))&&g.focus(u,e,"capture"))return;
            }
            for(auto& e:g.enemies)if(e.t.ends_with("CNST")&&t.job%2&&!g.screened(e)&&g.focus(u,e,"capture"))return;
            for(auto& e:g.enemies)if(e.t.ends_with("WEAP")&&g.focus(u,e,"capture"))return;
            for(auto& e:g.enemies)if(e.building&&!g.screened(e)&&g.focus(u,e,"capture"))return;
            g.march(u,g.fortified?toward(g.goal,g.home,7):g.goal,false);
        }
    }
    void zeppelin(const Unit& u){
        if(g.blockade()){
            auto& t=g.tr(u);
            int countdown=-1;
            for(auto& sw:g.v["superweaponTimers"].array())if(sw["type"].string()=="NukeSpecial")countdown=sw["framesRemaining"].integer();
            if(g.count("ZEP")>=8 || (g.count("ZEP")>=3&&countdown>=0&&countdown<1820)||g.frame>97000||!g.count("NATECH")||!g.count("CAOILD"))m.sortieUntil=g.tick+35;
            if(g.tick<m.sortieUntil||dist(g.home,u.p)>19||g.tick-t.born>850)t.phase=1;
            if(!t.phase){
                P p=toward(g.home,starts[g.mode][m.guess],11)+P{3*(t.job%3-1),3*((t.job/3)%3-1)};
                if(dist(u.p,p)>2.0)g.march(u,p,false);
                return;
            }
        }
        const Unit* choice=nullptr;double best=1e9;
        for(auto& e:g.enemies)if((e.building&&!e.t.ends_with("WALL"))||mcv(e.t)){
            double val=dist(u.p,e.p)+e.hp*.035-(aa(e.t)?9:e.t.ends_with("CNST")?6:important(e.t)?3:0);
            if(g.blockade()){
                if(e.t.ends_with("POWR")||e.t=="NANRCT")val-=14;
                if(e.t.ends_with("CNST"))val-=6;
                if(e.t=="CAOILD")val+=45;
            }
            if(val<best){best=val;choice=&e;}
        }
        if(choice&&g.focus(u,*choice,"attack",36))return;
        g.march(u,choice?choice->center():recon.destination(u),false);
    }
    void sea(const Unit& u){
        if(g.convoyRisk()&&u.t=="HYD"&&g.frame<7200){
            P p=g.tr(u).job%2?P{106,82}:P{101,70};
            if(g.frame<2800)p={111,84};
            if(dist(u.p,p)>2)g.march(u,p,false);
            return;
        }
        if(u.t=="SAPC"){
            if(g.wealth&&g.tr(u).job==m.ferryNumber)ferry(u);
            else if(g.raid()&&g.tr(u).job==1)fleet.convoy(u);
            else fleet.scout(u);
        }
        else if(u.t=="DRED")fleet.battery(u);
        else fleet.screen(u);
    }
    void salvo(const Unit& u){
        double best=-1e8;
        const Unit* target=nullptr;
        for(auto& e:g.enemies)if(e.building){
            double d=dist(u.p,e.center());
            double val= (one(e.t,{"YABRCK","YAPSYT","YAGGUN","GTGCAN","TESLA"})?50:
                        e.t.ends_with("CNST")?38:important(e.t)?34:turret(e.t)?32:15)-e.hp*.08;
            val-=.6*d+max(0.,d-17)*1.8;
            if(d>5.5&&d<17.8)val+=18;
            if(val>best){best=val;target=&e;}
        }
        if(target){
            if(dist(u.p,target->p)<5){g.march(u,toward(u.p,g.home,7),false);return;}
            if(g.focus(u,*target,"attack",48))return;
        }
        if(dist(u.p,g.goal)>16)g.march(u,toward(g.goal,u.p,13),false);
    }
    void pressure(){
        if(!g.land||g.frame<5480)return;
        int value=0,front=0;
        for(auto& u:g.units){
            if(miner(u.t)||mcv(u.t)||air(u.t)||eng(u.t)||u.t=="V3")continue;
            value+=u.t=="HTNK"?6:u.t=="HTK"||u.t=="DESO"?3:1;
            if(dist(u.p,g.goal)<16)front++;
        }
        if(front>3)m.lastPush=g.tick;
        if(g.mode!=Ice||!g.mainTarget||(!g.count("NAWEAP")&&!g.count("NAHAND"))){m.regroup=-1;return;}
        if(m.regroup<0&&g.tick>=m.advanceUntil&&g.tick-m.lastPush>24&&front<2&&value<14)m.regroup=g.tick;
        if(m.regroup>=0&&(value>=18||g.tick-m.regroup>150||g.enemies.size()<5||g.frame>=92000)){
            m.regroup=-1;m.advanceUntil=g.tick+165;
        }
    }
    bool combat(const Unit& u){
        bool dog=u.t=="DOG", tank=u.t=="HTNK", gun=u.t=="E2", flak=aa(u.t);
        const Unit* target=nullptr;double best=-1e9;
        double range=dog?1.5:tank?5.75:gun?4:u.t=="DESO"?6:5;
        for(auto& e:g.enemies){
            if(dog&&!e.inf)continue;
            if(u.t=="DRON"&&e.building)continue;
            if(u.t=="DESO"&&e.building)continue;
            if(g.fortified&&u.inf&&e.t.ends_with("CNST"))continue;
            if(air(e.t)&&!flak)continue;
            if(ship(e.t)&&!tank)continue;
            double d=dist(u.p,e.center());
            if(d>15 || (e.building&&d>12))continue;
            double val=-(d*1.35+max(0.,d-range)*3.5)+(100-e.hp)*.05;
            if(e.building){
                if(turret(e.t))val+=e.t=="NABNKR"?12:38;
                else if(one(e.t,{"NAHAND","GAPILE","YABRCK"}))val+=29;
                else if(e.t.ends_with("CNST"))val+=19;
                else if(e.t.ends_with("WEAP"))val+=8;
                else if(important(e.t))val+=6;
                else if(e.t.ends_with("WALL"))val-=25;
            }else if(e.inf){
                val+=tank?14:28;
                if(eng(e.t))val+=17;
                if(one(e.t,{"DOG","ADOG","SNIPE","DESO","YURI","GGI","SHK"}))val+=10;
                if(one(e.t,{"YURI","YURIPR","VIRUS"}))val+=13;
                if(e.t=="FLAKT")val+=14;
                if(u.t=="DESO"||flak)val+=18;
            }else if(air(e.t))val+=49;
            else if(miner(e.t))val+=e.t=="HARV"?16:6;
            else val+=tank?36:22;
            if(e.t=="HTK"||e.t=="DRON")val+=13;
            // With the infantry production already gone, prevent an exposed
            // construction yard from rebuilding while we chase the survivors.
            if(g.mode==Egypt&&gun&&m.soviet&&!g.armorPlan()&&g.enemy("NAHAND")==0&&g.frame>2000){
                if(e.t=="NACNST"&&d<=7)val+=19;
                if(e.t=="HARV"&&d<=4.5)val+=23;
            }
            if(d<=range+0.5)val+=10;
            if(tracked(u,e))val+=6;
            if(!e.building && reserved[e.id]>=(e.inf?110:miner(e.t)?1000:370)*max(5,e.hp)/100)val-=8;
            if(val>best){best=val;target=&e;}
        }
        if(!target)return false;
        if(g.focus(u,*target,"attack",target->building?28:10)){
            reserved[target->id]+=dog?100:tank?(target->inf?20:90):gun?12:24;
            return true;
        }
        return g.march(u,target->center(),true);
    }
    bool tracked(const Unit& u,const Unit& e){auto& t=g.tr(u);return t.order=="attack"&&t.targetType==e.t&&d2(t.dest,e.p)<2&&g.tick-t.sent<5;}
    void mining(const Unit& u){
        if(u.t!="HARV")return;
        auto& r=g.tr(u);
        // A war miner under attack can clear a crowd by driving through it.
        if(g.land&&!m.mobilized&&g.localGround>=5&&g.tick-r.sent>5&&u.hp>35&&dist(u.p,g.home)<10){
            int nearby=0;double best=8;P p;
            for(auto& e:g.enemies)if(one(e.t,{"E1","E2","INIT","FLAKT","ENGINEER","SENGINEER","YENGINEER"})){
                auto d=dist(u.p,e.p);if(d<8)nearby++;
                if(d<best){best=d;p=e.p;}
            }
            if(nearby>=4&&best<6&&p.valid()&&dist(g.home,p)<13){
                if(g.march(u,toward(u.p,p,best+1.5),false,8))return;
            }
        }
        if(g.tick-max(r.work,r.born)<24||g.tick-r.sent<30||u.cargo>=40)return;
        Action best=nullptr;double value=1e9;
        for(auto a:g.byKind["harvest"])if((*a)["unit"].string()==u.id){
            P p=pos(*a);double s=dist(p,u.p)+.22*dist(g.home,p);
            if(find(g.gems.begin(),g.gems.end(),p)!=g.gems.end())s-=6;
            if(s<value){value=s;best=a;}
        }
        if(g.act(best)){r.sent=g.tick;r.order="harvest";}
    }
    bool radiation(const Unit& u){
        auto& r=g.tr(u);
        if(u.t!="DESO"){
            if(g.tick<m.radUntil&&u.inf&&d2(m.hotZone,u.p)<120){
                P escape=toward(m.hotZone,u.p,13);
                if(d2(m.hotZone,u.p)<3)escape=toward(m.hotZone,g.home,13);
                if(!interior(g.mode,escape))escape=g.home;
                g.march(u,escape,false);return true;
            }
            return false;
        }
        int foe=0,friendly=0,coming=0;
        for(auto& e:g.enemies)if(e.inf&&!air(e.t)&&e.t!="DESO"){
            if(d2(e.p,u.p)<55)++foe;
            if(d2(e.p,u.p)<122)++coming;
        }
        for(auto& x:g.units)if(x.inf&&x.t!="DESO"&&d2(x.p,u.p)<90)++friendly;
        if(r.phase==1){
            if(d2(r.dest,u.p)>4){r.phase=0;return false;}
            if(g.tick-r.since>26 && (!coming||g.tick-r.since>100) && g.self(u,"deploy")){
                r.phase=0;r.since=g.tick;r.order="resume";r.sent=g.tick;
            }
            m.hotZone=u.p;m.radUntil=g.tick+26;
            if(dist(u.p,g.home)<18)m.shelterUntil=g.tick+24;
            return true;
        }
        bool interceptWave=(m.columns||m.mobilized)&&g.frame<=6100&&coming>=7&&foe>=2;
        if((interceptWave||(foe>=3&&(foe>friendly*2||(foe>=7&&foe>friendly)||(foe>=6&&g.localGround>=10))))&&g.tick-r.since>45&&g.self(u,"deploy")){
            r.phase=1;r.since=g.tick;r.order="deploy";r.dest=u.p;r.sent=g.tick;
            m.hotZone=u.p;m.radUntil=g.tick+27;
            if(dist(u.p,g.home)<18)m.shelterUntil=g.tick+24;
            return true;
        }
        return false;
    }
    void army(const Unit& u){
        if(g.raid()&&m.patrol>=2&&dist(u.p,g.home)>25){
            if(!combat(u))g.march(u,g.goal,true);
            return;
        }
        if(!g.land&&u.t=="DOG"&&g.localGround==0){
            constexpr P shore[]={{48,88},{86,63},{126,90},{107,151}};
            constexpr P pier[]={{117,84},{76,45},{54,82},{83,116}};
            P p=g.sea?shore[g.spawn]:pier[g.spawn];
            if(g.sea&&g.tr(u).job>1){constexpr P back[]={{69,78},{82,58},{127,109},{100,130}};p=back[g.spawn];}
            if(g.wealth&&m.ferry==1){
                auto boat=g.first("SAPC");
                if(boat&&g.focus(u,*boat,"board",16))return;
            }
            if(g.wealth&&m.ferry>=2&&dist(g.home,u.p)>15){
                if(combat(u))return;
                p=(g.tick/90)%2?P{77,76}:P{94,91};
            }else if(g.count("NAYARD")&&(!g.wealth||m.ferry>=2))p=toward(g.home,g.goal,4);
            if(dist(u.p,p)>1.4)g.march(u,p,false);
            return;
        }
        auto& tr=g.tr(u);
        if(g.land&&radiation(u))return;
        if(g.mode==Egypt&&g.spawn==1&&g.frame<2900&&m.soviet&&u.t=="E2"&&
           (g.enemy("NALASR")||m.infantryRush)&&g.count("E2")<18){
            double closest=1e9;
            for(auto& e:g.enemies)if(!e.building)closest=min(closest,dist(e.p,u.p));
            if(closest>5.2){
                P p=toward(g.home,g.goal,7)+P{tr.serial%3-1,(tr.serial/3)%3-1};
                if(d2(u.p,p)>2)g.march(u,p,false);
                return;
            }
        }
        if(g.mode==Ice&&m.infantryRush&&g.frame<3792&&u.t!="DOG"&&u.t!="DESO"){
            double closest=1e9;
            for(auto& e:g.enemies)closest=min(closest,dist(e.p,u.p));
            if(closest>6){
                P p=toward(g.home,g.goal,u.t=="FLAKT"?4:-3)+P{tr.serial%5-2,(tr.serial/5)%5-2};
                if(d2(u.p,p)>4)g.march(u,p,false);
                return;
            }
        }
        if(combat(u))return;
        if(!g.land){
            if(g.alarm&&g.localGround&&dist(g.alarm->p,g.home)<15)g.march(u,g.alarm->p,true);
            else if(one(u.t,{"FLAKT","HTK","E2","DOG"})){
                P p=toward(g.home,g.goal,3)+P{tr.serial%3-1,(tr.serial/3)%3-1};
                if(dist(u.p,p)>3)g.march(u,p,true);
            }
            return;
        }
        P p=recon.destination(u);
        if(g.fortified){
            // A march to the sealed centre is not a path to the perimeter.
            constexpr P rim[]={{-7,4},{-6,6},{-5,8},{-9,3},{-7,6},{-6,4}};
            auto a=rim[tr.serial%6];
            if(g.home.x>g.goal.x)a.x=-a.x;
            if(g.home.y<g.goal.y)a.y=-a.y;
            p=g.goal+a;
            if(!interior(g.mode,p))p=toward(g.goal,g.home,8);
        }
        if(g.alarm&&dist(u.p,g.home)<24&&dist(g.alarm->p,g.home)<17)p=g.alarm->p;
        else if(u.t=="DOG"){
            if(g.mode==Ice&&g.spawn==1&&m.soviet&&g.frame<1440&&tr.job<=3){
                p={57,64};if(dist(p,u.p)<2)return;
            }
            g.march(u,p,false);return;
        }else if(m.wave<0||(m.regroup>=0&&dist(g.home,u.p)<25)){
            p=toward(g.home,g.goal,m.wave<0?min(18.,dist(g.home,g.goal)*.29):11.);
            p=p+P{(tr.serial*3)%7-3,(tr.serial/2)%5-2};
            if(dist(u.p,p)<2)return;
        }
        g.march(u,p,true);
    }
    void run(){
        spy();
        if(m.wave<0&&(g.count("E2")>=(g.mode==Egypt?10:20)||g.frame>=2390))m.wave=g.tick;
        pressure();
        Armor armor(g);
        for(auto& u:g.units){
            if(miner(u.t)){mining(u);continue;}
            if(mcv(u.t)||one(u.t,{"SPYP","DMISL","V3ROCKET","BPLN"}))continue;
            if(fleet.marine(u))continue;
            if(one(u.t,{"HTK","FLAKT","HYD"})&&intercept(g,u))continue;
            if(m.mobilized&&m.breakthrough<0&&radiation(u))continue;
            if(armor.run(u))continue;
            if(eng(u.t))engineer(u);
            else if(u.t=="V3")salvo(u);
            else if(u.t=="ZEP")zeppelin(u);
            else if(ship(u.t))sea(u);
            else army(u);
        }
    }
};
} // namespace tigris
