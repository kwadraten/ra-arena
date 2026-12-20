#pragma once
#include "core.hpp"
namespace tigris {

constexpr S powerPlant="NAPOWR", barracks="NAHAND", refinery="NAREFN", factory="NAWEAP", radar="NARADR", yard="NAYARD", lab="NATECH";
constexpr S nuclear="NANRCT", missile="NAMISL", curtain="NAIRON", sentry="NALASR";

struct Industry {
    Turn& g;
    Memory& m;
    int money,watts,plants,refs,men,wf,tech,scan,nHarv,navy;
    Industry(Turn& turn):g(turn),m(g.mem){
        money=g.cash;watts=g.power;plants=n(powerPlant);refs=n(refinery);men=n(barracks);wf=n(factory);tech=n(lab);scan=n(radar);nHarv=n("HARV");navy=n(yard);
    }
    int n(S t) const{return g.count(t);}
    // A failed crossing can strand all cash in half-paid queues. Reclaim those
    // credits and send another small party while the yard is still usable.
    void recover(){
        if(g.wealth&&!m.maxOils&&!m.relief&&men&&navy&&g.frame>2980){
            bool sunk=m.total("SAPC")&&!n("SAPC")&&m.ferry<3;
            bool wiped=m.ferry>=3&&!n("SENGINEER")&&g.tick-m.unloadTime>48;
            if(n("SENGINEER")&&g.ferryLanded())sunk=false;
            if(sunk||wiped){
                m.relief=g.tick;m.ferry=0;m.seaCourse=1;m.unloadTime=-100;
                m.ferryNumber=n("SAPC")?m.total("SAPC"):m.total("SAPC")+1;
                m.needEngineers=m.total("SENGINEER")+max(0,2-n("SENGINEER"));
            }
        }
        if(m.relief&&!m.maxOils&&m.ferry<2){
            int need=(m.ferryNumber>m.total("SAPC")?900:0)+500*max(0,m.needEngineers-m.total("SENGINEER"));
            for(auto a:g.byKind["cancel"]){
                S t=(*a)["type"].string();
                if(t!=yard&&t!="SAPC"&&t!="SENGINEER"&&t!=barracks)g.act(a);
            }
            if(need>money&&g.tick-m.lastSale>=12){
                for(auto t:{factory,radar,powerPlant})if(auto b=g.first(t);b&&(t!=powerPlant||plants>1)&&g.self(*b,"sell")){
                    m.lastSale=g.tick;break;
                }
            }
        }
        if(g.land&&!nHarv&&!n("CAOILD")&&g.frame>5400&&money<70&&g.tick-m.lastSale>40&&g.buildings.size()>2){
            bool waiting=false;
            for(auto& [_,p]:g.lanes)if(one((*p)["type"].string(),{"HARV","NAREFN"})&&(*p)["state"].string()!="paused")waiting=true;
            if(!waiting)for(auto t:{lab,curtain,missile,radar,factory,sentry,barracks}){
                if(t==factory&&wf<=1)continue;
                if(t==barracks&&men<=1)continue;
                auto b=g.first(t);
                if(b&&g.self(*b,"sell")){m.lastSale=g.tick;break;}
            }
        }
    }
    P yardSide() const {
        if(g.sea){constexpr P coast[]={{43,85},{87,69},{121,86},{108,155}};return coast[g.spawn];}
        if(g.wealth){constexpr P coast[]={{114,88},{73,49},{57,88},{89,110}};return coast[g.spawn];}
        return g.goal;
    }
    double placeScore(S t,P a){
        P p=a+P{1,1},home=g.home;
        double best=0;
        if(t==yard){
            double v=-dist(p,yardSide())-0.35*dist(p,g.goal);
            if(g.seaRace()&&g.tick-m.yardThreat<=280){
                double close=32;
                for(auto& e:g.enemies)if(ship(e.t))close=min(close,dist(p,e.p));
                v+=min(24.,close)*3;
            }
            return v;
        }
        if(g.sea && g.bridgehead()&&t=="TESLA")return -dist(p,g.goal)-0.5*dist(p,m.beach);
        if(g.robotDefense()&&t=="TESLA"&&navy){
            auto port=g.first(yard)->center();
            P aim=(n("TESLA")?toward(home,g.goal,4):toward(port,home,4));
            return -dist(aim,p)-.1*dist(p,home);
        }
        if(g.sea && g.bridgehead()&&t==powerPlant && n("TESLA"))return -dist(g.goal,p)-dist(p,m.beach)*.2;
        if(g.wealth&&(t==powerPlant||t==barracks)&&!navy)return -dist(p,yardSide());
        if(g.armorPlan()&&g.spawn<2){
            if(t==sentry&&m.mobilized){
                P aim=g.spawn==0?P{27,74}:P{36,85};
                return -dist(a,aim);
            }
            if(t==refinery){
                constexpr P pad[2][3]={{{21,77},{25,74},{30,76}},{{43,96},{35,89},{48,97}}};
                return -dist(a,pad[g.spawn][min(2,refs)]);
            }
            if(t==factory)return -dist(a,g.spawn==0?P{19,68}:P{44,89});
        }
        if(g.mode==Ice&&m.columns&&g.frame<6100){
            if(t==barracks)return -dist(p,toward(home,g.goal,2));
            if(t==sentry)return -dist(p,toward(home,g.goal,7));
        }
        if(t==refinery){
            double close=24;
            P dock=a+P{1,3};
            for(auto& q:g.ore){double d=dist(dock,q);close=min(close,d);best+=6/(d*d+8);}
            for(auto& q:g.gems){double d=dist(dock,q);best+=14/(d*d+10);}
            best-=2*close+dist(p,home)*.14;
            if(g.mode==Ice && g.spawn==0 && !refs)best-=1.2*dist(p,P{45,74});
            if(g.mode==Ice && g.spawn==1 && !refs)best-=2*dist(p,P{95,34});
            if(g.mode==Egypt&&g.spawn==1&&m.soviet&&g.enemy("NALASR")>=1&&!refs)
                best-=6*dist(p,P{45,96});
            if(g.sea&&!refs){constexpr P mines[]={{55,89},{94,59},{141,91},{110,132}};best-=2.3*dist(p,mines[g.spawn]);}
            if(g.seaRace()&&refs==1)best-=3*dist(p,g.spawn==0?P{63,88}:P{98,54});
        }else if(t==sentry||t=="TESLA"||t=="NAFLAK"){
            P aim=g.alarm?g.alarm->p:toward(home,g.goal,g.wealth?3:7);
            if(t==sentry&&g.mode==Egypt&&g.spawn==1&&m.soviet&&g.frame<3200){
                constexpr P line[]={{33,82},{36,80},{37,84}};
                return -dist(p,line[min(n(sentry),2)]);
            }
            if(g.wealth&&dist(aim,home)>10)aim=toward(home,aim,5);
            best=-dist(p,aim)-.45*dist(p,home);
        }else if(t==barracks&&g.sea)best=-2*dist(p,oils[g.spawn][0]);
        else if(g.sea&&!navy&&t==radar)best=-2*dist(p,yardSide());
        else if(t==factory||t==barracks)best=-1.4*dist(p,g.goal)-.28*dist(home,p);
        else if(t==powerPlant&&!plants)best=-dist(p,g.sea?yardSide():g.goal);
        else if(g.sea&&!navy)best=-dist(p,yardSide());
        else best=-abs(dist(p,home)-6)*.75+dist(p,g.goal)*.2;
        double nearest=10;
        for(auto& b:g.buildings){
            double d=dist(p,b.center());nearest=min(d,nearest);
            if(b.t==refinery || b.t==factory || b.t==barracks){
                P exit=b.p+(b.t==refinery?P{1,3}:P{1,2});
                if(dist(p,exit)<3.1)best-=20;
                if(dist(p,exit)<4.1)best-=3;
            }
        }
        best+=.4*nearest;
        if(t!=refinery)for(auto& q:g.ore)if(d2(p,q)<10)best-=.25;
        return best;
    }
    void maintain(){
        for(auto& u:g.units)if(mcv(u.t)){
            if(!g.self(u,"deploy") && g.tick-g.tr(u).born>6){
                P target=toward(g.home,g.goal,3+3*((g.tick/24)%3));g.march(u,target,false);
            }
        }
        if((g.land||g.raid())&&n("NACNST")>0){
            for(auto& b:g.buildings)if(dist(g.home,b.p)>24&&
                    (b.t.ends_with("CNST")||b.t.ends_with("WEAP"))&&g.frame<8200&&
                    (b.t!="NACNST"||n("NACNST")>1)&&(b.t!=factory||n(factory)>1)){
                // An isolated captured plant cannot hold out against its old garrison.
                int danger=0;for(auto& e:g.enemies)if(!e.building&&dist(e.p,b.p)<10)danger++;
                if(danger>=2||b.hp<60)g.self(b,"sell");
            }
        }
        for(auto a:g.byKind["repair"]){
            auto* b=g.object((*a)["unit"].string());if(!b||!b->building)continue;
            if(b->hp>=100||money<20||(g.wealth&&b->hp>60))continue;
            if(!m.repairs.count(b->p.key())||g.tick-m.repairs[b->p.key()]>120){if(g.act(a))m.repairs[b->p.key()]=g.tick;}
        }
        for(auto& b:g.buildings)if(b.hp>=100)m.repairs.erase(b.p.key());
        for(auto& [c,p]:g.lanes){
            S state=(*p)["state"].string(),t=(*p)["type"].string();
            if(state=="ready"&&(c=="building"||c=="defense")){
                double best=-1e8;Action choice=nullptr;
                for(auto a:g.byKind["place"])if((*a)["type"].string()==t){
                    double value=placeScore(t,pos(*a));if(value>best){best=value;choice=a;}
                }
                if(choice&&g.act(choice)){m.blocked[string(t)]=0;continue;}
                int& delay=m.blocked[string(t)];
                if(++delay>7){
                    for(auto a:g.byKind["cancel"])if((*a)["type"].string()==t && g.act(a)){
                        delay=0;if(t==yard){m.yardFail++;m.noYardUntil=g.tick+35;}
                    }
                }
            }else if(state=="paused"&&money>=20){
                for(auto a:g.byKind["resume"])if((*a)["type"].string()==t)g.act(a);
            }
        }
    }
    S structure(){
        if(!plants&&!n(nuclear))return powerPlant;
        if(!men)return barracks;
        if(g.wealth){
            if(!g.blockade()&&!navy&&g.tick>=m.noYardUntil&&m.yardFail<4&&(!m.maxOils||g.localBoats<3||money>2200))return yard;
            if(!scan)return radar;
            if(!wf)return factory;
            if(watts<100&&!tech)return powerPlant;
            if(!tech)return lab;
            if(g.blockade()&&!n(nuclear))return nuclear;
            if(watts<0&&money>100)return powerPlant;
            if(money>2500&&n("CAOILD")>=3&&g.frame>16000&&!n(nuclear))return nuclear;
            return {};
        }
        if(!refs)return refinery;
        if(watts<0)return tech?nuclear:powerPlant;
        if(g.armorPlan()){
            if(m.mobilized&&!scan&&g.frame<4700)return radar;
            if(g.spawn==0&&m.soviet&&!wf&&!m.mobilized)return factory;
            if(refs<2)return watts<50?powerPlant:refinery;
            if(!wf)return watts<25?powerPlant:factory;
            if(refs<3&&money>=(m.allied?1300:1750)&&n("HTNK")>=(m.allied?2:3))return watts<50?powerPlant:refinery;
            if(wf<3&&money>=2400)return watts<25?powerPlant:factory;
            if(g.enemyAir&&money>=1600&&!scan)return watts<50?powerPlant:radar;
            return {};
        }
        if(g.sea){
            if(!navy&&!m.yardFail&&g.spawn<=1)return yard;
            if(g.seaRace()&&navy&&refs<2)return watts<50?(tech?nuclear:powerPlant):refinery;
            if(g.seaRace()&&watts<50&&!scan)return powerPlant;
            if(!scan)return radar;
            if(!navy&&g.tick>=m.noYardUntil)return yard;
            if(watts<25)return powerPlant;
            if(!wf)return factory;
            // A fast amphibious opening endangers the launch cell itself.
            // Secure local production before spending another 2000 on tech.
            if(g.robotDefense()&&g.frame<11000&&!tech&&g.seaRace()){
                if(watts<100)return powerPlant;
                if(refs<3&&g.frame>=6200&&money>680)return refinery;
                if(nHarv<3||n("SUB")<3||money<800)return {};
            }
            if(!tech){if(watts<100)return powerPlant;return lab;}
            if(g.seaRace()&&nHarv<4&&refs<3&&money>1600)return watts<50?nuclear:refinery;
            if(g.seaRace()&&money>2000&&g.frame>9000&&navy<2&&g.tick>=m.noYardUntil)return watts<20?nuclear:yard;
            if(g.bridgehead()&&watts<75)return nuclear;
            if(refs<2&&money>820&&(n("DRED")||g.frame>8800)){if(watts<50)return nuclear;return refinery;}
            if(navy<2&&money>1400&&m.noYardUntil<=g.tick&&n("DRED")>=2&&g.frame>10200)return yard;
            if(!navy||money>4000){
                if(watts<50&&!n(nuclear))return nuclear;
                if(refs<3)return refinery;
                if(navy<2&&g.tick>=m.noYardUntil)return yard;
            }
            return {};
        }
        if(m.airBase&&!wf&&money>300&&refs>=2)return watts<25?powerPlant:factory;
        if(!scan&&((g.mode==Ice&&(g.enemyAir||m.infantryRush))||
            (g.mode==Egypt&&g.frame<3000&&m.infantryRush&&g.enemyInf>=7))&&money>550)return watts<50?powerPlant:radar;
        if(g.mode==Ice && g.frame<3960 && !m.allied && g.spawn!=1 && m.highInf>=3)return {};
        if(refs<2&&money>=650){if(watts<50)return powerPlant;return refinery;}
        if(!wf && money>700)return factory;
        if(g.fortified&&!scan&&g.mode==Ice&&money>500)return watts<50?powerPlant:radar;
        if(!scan&&g.tick-m.psiSeen<150&&money>520)return watts<50?powerPlant:radar;
        if(g.frame>7100&&nHarv<3&&refs<3&&money>1100&&g.localGround<3&&m.noContact<240)return watts<50?powerPlant:refinery;
        if(watts<25 && money>900)return tech?nuclear:powerPlant;
        if(!scan&&(money>2200||(g.enemyInf>=6&&money>1000)))return watts<50?powerPlant:radar;
        if(refs<3&&money>2400&&nHarv<=3)return watts<50?powerPlant:refinery;
        if(wf<2&&money>=2700)return factory;
        if(g.mode==Ice){
            if(!tech&&scan&&money>2600)return watts<100?powerPlant:lab;
            if(tech&&!n(nuclear)&&money>1600)return nuclear;
            if(tech&&n(nuclear)&&!n(missile)&&money>4000)return missile;
            if(tech&&n(nuclear)&&!n(curtain)&&money>4200)return curtain;
        }
        if(wf<4&&money>4200)return factory;
        return {};
    }
    void soldiers(){
        if(!men)return;
        // A scouting pack that has actually reached an undefended barracks
        // can cover an engineer before the first armed miner appears.
        if(g.mode==Egypt&&g.frame>=1248&&g.frame<1910&&!g.armorPlan()&&
           n("DOG")>=2&&g.enemyInf<=3&&!m.total("SENGINEER")&&g.enemy("NAHAND")&&
           !g.enemy("NALASR")&&!g.enemy("NABNKR")&&m.capital.valid()){
            int cover=0;
            for(auto& u:g.units)if(u.t=="DOG"&&dist(u.p,m.capital)<8)++cover;
            if(cover>=2){g.produce("SENGINEER");return;}
        }
        if(g.armorPlan()){
            if(m.mobilized&&scan&&!n("DESO")&&(m.total("DESO")==0||(g.localGround>=5&&money>350))){g.produce("DESO");return;}
            if(m.mobilized&&g.frame<4130)return;
            if(!g.busy("infantry")&&(m.total("E2")<7 || (money>1500&&wf&&n("HTNK")>=3&&n("E2")<20) || (money>400&&g.localGround>=6&&n("E2")<11)))g.produce("E2");
            return;
        }
        if(g.busy("infantry")){
            bool staging=(m.infantryRush&&g.mode==Ice&&m.total("E2")>=10)||(m.airBase&&m.total("E2")>=22);
            if(g.mode==Egypt&&m.infantryRush&&m.total("E2")>=16&&g.frame>1850)staging=true;
            if(g.land&&!staging&&(m.total("E2")<21||m.total("E2")>=24)&&m.total("E2")<45&&money>300&&g.frame<4000)g.queueOne("E2");
            return;
        }
        if(g.sea){
            if(!m.total("DOG")){g.produce("DOG");return;}
            if(n("CAOILD")+n("SENGINEER")<2&&m.total("SENGINEER")<(g.raid()?2:4)&&money>=400){g.produce("SENGINEER");return;}
            if(g.raid()&&g.frame<3600&&m.patrol<2){
                if(m.total("E2")<(g.diversion()?4:7)){g.produce("E2");return;}
                if(m.total("SENGINEER")<(g.diversion()?4:5)){g.produce("SENGINEER");return;}
            }
            if(!navy&&m.yardFail&&m.total("DOG")<2){g.produce("DOG");return;}
            if(g.frame-m.mechFrame<(g.outerPort()?2400:2600)&&g.localGround>0&&n("SHK")<3&&money>360)g.produce("SHK");
            else if(g.localGround&&g.enemyInf&&n("E2")<10&&money>250)g.produce("E2");
            return;
        }
        if(g.wealth){
            if(!m.total("DOG")){g.produce("DOG");return;}
            if(m.total("SENGINEER")<6&&g.frame<3072&&m.ferry<2){g.produce("SENGINEER");return;}
            if(scan&&n("FLAKT")<(g.localAir?4:2)&&money>310&&m.total("FLAKT")<8)g.produce("FLAKT");
            else if(g.localGround&&n("E2")<8&&money>100)g.produce("E2");
            return;
        }
        if(m.total("DOG")<(g.mode==Ice&&g.spawn==1&&m.soviet?4:3)){g.produce("DOG");return;}
        if(m.airBase&&m.total("E2")>=22&&g.frame<10000&&g.localGround<3){
            if(scan&&g.enemyAir&&n("FLAKT")<2&&money>700)g.produce("FLAKT");
            return;
        }
        if(g.fortified&&!g.localGround&&n("E2")>15)return;
        if(g.tick<m.shelterUntil&&n("DESO"))return;
        if(m.columns&&scan&&g.frame<5700&&money>120&&g.enemyInf>=5&&n("DESO")==0&&m.total("DESO")<3){
            g.produce("DESO");return;
        }
        if(g.mode==Egypt&&m.infantryRush&&m.total("E2")>=17&&g.frame>1950&&g.frame<3000&&!scan&&g.enemyInf>4)return;
        if(m.infantryRush&&g.frame<4350&&(g.mode==Ice||scan)){
            if(scan&&m.total("DESO")==0&&money>180){if(g.produce("DESO"))return;}
            if(scan&&m.total("FLAKT")<4&&money>420){if(g.produce("FLAKT"))return;}
            if(g.mode==Ice&&m.total("E2")>=11)return;
        }
        if(g.tick-m.psiSeen<120&&g.frame>5000&&money>=330&&n("DOG")<3&&g.enemy("YURI")&&m.total("DOG")<14){g.produce("DOG");return;}
        if(g.mode==Ice&&scan&&money>200){
            if(g.enemyAir&&n("FLAKT")<4){if(g.produce("FLAKT"))return;}
            if(g.enemyInf>=4&&!m.total("DESO")){if(g.produce("DESO"))return;}
            if(g.enemyInf>=3&&n("FLAKT")<4&&m.total("FLAKT")<6){if(g.produce("FLAKT"))return;}
        }
        if(g.frame<4250&&m.total("E2")>=22&&m.total("SENGINEER")<2&&money>700&&g.mainTarget&&!g.fortified
          && (g.mode==Egypt||(!m.infantryRush&&(g.enemyInf<5||(g.enemyInf<8&&n("DOG")>=1))))){g.produce("SENGINEER");return;}
        if(m.total("E2")<(g.mode==Egypt?34:m.infantryRush?11:46)&&money>100){g.produce("E2");return;}
        if(scan&&money>=800&&g.enemyInf>2&&g.tick-m.psiSeen>120&&n("DESO")<min(4,1+g.enemyInf/5)){g.produce("DESO");return;}
        if(scan&&g.enemyAir&&n("FLAKT")<3&&money>=380){g.produce("FLAKT");return;}
        if((money>1600 || (g.localGround&&money>250)||(!wf&&g.frame<3800&&money>130))&&n("E2")<38&&g.units.size()<66)g.produce("E2");
    }
    void vehicles(){
        if(g.busy("vehicle")||!wf)return;
        if(g.wealth){
            if(m.defendAir&&n("HTK")<min(5,m.defendAir)&&money>200)g.produce("HTK");
            else if(g.blockade()){
                // After repeated failed flights, fund the silo first. Preserve
                // replacement airships until there are enough for one sortie.
                bool funded=n(missile)||g.frame-m.siegeStart>10500||!n("NACNST");
                if(tech&&funded&&money>160&&n("ZEP")<10)g.produce("ZEP");
            }
            else if(tech&&money>350&&n("ZEP")<4&&(!navy||m.total("ZEP")<2||g.dangerBoats>0||money>2500||n("DRED")>=2))g.produce("ZEP");
            return;
        }
        if(nHarv==0&&refs&&money>200){g.produce("HARV");return;}
        if(g.armorPlan()&&money>70&&g.units.size()<70){
            if(m.total("DRON")<1&&m.total("HTNK")==0&&(g.spawn==1||m.allied)){if(g.produce("DRON"))return;}
            if(!m.allied&&g.enemyInf>5&&m.total("HTNK")>=3&&m.total("HTK")<2&&g.produce("HTK"))return;
            if(g.enemyAir&&n("HTK")<2&&g.produce("HTK"))return;
            if(m.mobilized&&g.enemyInf>6&&!m.total("HTK")&&g.produce("HTK"))return;
            if(n("HTNK")>=4&&g.enemyTanks>=3&&n("DRON")<2&&g.produce("DRON"))return;
            g.produce("HTNK");return;
        }
        if(g.sea){
            if(g.seaRace()&&nHarv<3&&money>=390&&g.shipsNearDock==0)g.produce("HARV");
            else if(nHarv==1&&money>800)g.produce("HARV");
            else if(nHarv<4&&money>1750&&tech&&n("DRED"))g.produce("HARV");
            else if(m.defendAir&&n("HTK")<3&&money>700)g.produce("HTK");
            return;
        }
        if(money<100||g.units.size()>72||(g.units.size()>36&&m.seenBase>=0&&m.noContact>150))return;
        if(m.airBase&&m.total("HTK")<1&&g.produce("HTK"))return;
        if((g.enemyAir||g.tick-m.lastAir<160)&&n("HTK")<clamp(g.enemyAir,2,6)){if(g.produce("HTK"))return;}
        if(g.fortified&&scan&&g.mode==Ice&&n("V3")<3&&g.produce("V3"))return;
        if(g.tick-m.psiSeen<180){
            if(scan&&g.mode==Ice&&g.mainTarget&&n("V3")<4&&(n("V3")<2||n("DRON")>=2)){
                if(g.produce("V3"))return;
            }
            if(n("DRON")<8&&g.produce("DRON"))return;
        }
        if(g.mode==Ice&&scan&&g.frame>7000&&g.mainTarget&&n("V3")<2&&n("HTNK")>=2&&(g.enemy("TESLA")+g.enemy("GTGCAN")+g.enemy("GAPILL")+g.enemy("NALASR")>1||g.frame>12500)){
            if(g.produce("V3"))return;
        }
        if(nHarv<4 && nHarv<refs+2&&money>1650&&n("HTNK")>=3&&!g.threats){if(g.produce("HARV"))return;}
        if(tech&&money>2500&&n("ZEP")<3&&n("HTNK")>=4){if(g.produce("ZEP"))return;}
        if(g.enemyInf>4&&n("HTK")<2&&(n("HTNK")>0||g.enemyInf>8)){if(g.produce("HTK"))return;}
        if(!g.produce("HTNK")&&!g.produce("APOC"))g.produce("HTK");
    }
    void vessels(){
        if(!navy||g.busy("naval")||money<250||g.blockade())return;
        if(g.wealth){
            if(m.total("SAPC")==0)g.produce("SAPC");
            else if(g.convoyRisk()&&scan&&m.total("HYD")<2&&g.frame<4460)g.produce("HYD");
            else if(g.dangerBoats&&n("SUB")<min(7,g.dangerBoats+1)&&money>=440)g.produce("SUB");
            else if(tech&&money>650&&n("DRED")<4&&(m.total("DRED")==0||g.dangerBoats==0||n("SUB")>=g.dangerBoats))g.produce("DRED");
            else if(m.total("DRED")&&m.lastBase>=0&&m.noContact>200&&!n("SAPC")&&money>1200&&m.total("SAPC")<5)g.produce("SAPC");
            return;
        }
        int cover=max(m.coverBoats,min(16,2+g.dangerBoats+g.enemy("BSUB")));
        if(g.robotDefense()&&scan&&g.frame<15600){
            if(n("HYD")<1&&n("SUB")>=2&&g.produce("HYD"))return;
            if(n("SUB")<4&&money>=350&&g.produce("SUB"))return;
        }
        if(!g.outerPort()&&g.tick-m.swimmers<450&&scan&&n("HYD")<2&&money>320&&n("SUB")>=1){g.produce("HYD");return;}
        if(g.seaRace()){
            bool airScreen=g.enemy("DEST")||g.enemy("ASW")||g.enemy("CARRIER");
            if(m.total("SUB")<2){g.produce("SUB");return;}
            if(!m.total("SAPC")&&g.shipsNearDock==0){g.produce("SAPC");return;}
            if(airScreen&&scan&&n("HYD")<min(4,1+n("SUB")/3)&&n("SUB")>=2){g.produce("HYD");return;}
            if(g.surfaceFight()||m.soviet){
                int need=g.surfaceFight()?min(13,max(5,cover+1)):3;
                if(n("SUB")<need&&money>=340){g.produce("SUB");return;}
            }
            if(!tech||money<390)return;
        }
        if(g.raid()&&!m.total("SAPC")){g.produce("SAPC");return;}
        if(n("SUB")<2||(m.coverBoats&&n("SUB")<cover&&money>400)){g.produce("SUB");return;}
        if(!m.total("SAPC")&&money>1800){g.produce("SAPC");return;}
        if(tech&&n("DRED")<3&&(money>750||!m.total("DRED")||nHarv>=3)){g.produce("DRED");return;}
        if(g.dangerBoats&&n("SUB")<min(16,2+g.enemyBoats)&&money>950){g.produce("SUB");return;}
        if(tech&&!n("SAPC")&&money>1450&&g.frame>11500&&(!g.mainTarget||m.total("SAPC")<3)&&m.total("SAPC")<14){g.produce("SAPC");return;}
        if(scan&&n("HYD")<2&&money>950&&(g.enemy("CARRIER")||g.enemy("DEST")||g.enemyAir>1)){g.produce("HYD");return;}
        if(tech&&n("DRED")<(g.mainTarget?14:7)&&money>1150)g.produce("DRED");
        else if(money>3000&&n("SUB")<7)g.produce("SUB");
    }
    void run(){
        recover();
        maintain();
        if(m.relief&&!m.maxOils&&m.ferry<3){
            if(m.total("SAPC")<m.ferryNumber)g.produce("SAPC");
            if(m.total("SENGINEER")<m.needEngineers&&m.ferry<2&&money>80)g.produce("SENGINEER");
            return;
        }
        if(!g.busy("building")&&money>=80){auto t=structure();if(!t.empty())g.produce(t);}
        if(!g.busy("defense")&&men){
            if(g.sea&&g.frame-m.mechFrame<3000&&scan&&n("TESLA")<(n(nuclear)&&!g.outerPort()?2:1)&&money>540&&watts>=75)g.produce("TESLA");
            else if(g.bridgehead()&&g.sea&&scan&&n("TESLA")<4&&money>480&&watts>=75)g.produce("TESLA");
            else if(tech&&n(nuclear)&&!g.sea&&!n(missile)&&money>(g.blockade()?200:3400)&&watts>=200)g.produce(missile);
            else if(g.localAir&&n("NAFLAK")<2&&money>950&&watts>=50&&(!g.wealth||tech))g.produce("NAFLAK");
            else if((g.localGround||g.mode==Egypt||(g.wealth&&m.allied&&m.maxOils>=3&&money>1600&&tech))&&money>=500&&n(sentry)<(g.armorPlan()?(m.mobilized&&g.frame<4300?3:1):g.localGround>2?3:1))g.produce(sentry);
        }
        soldiers();vehicles();vessels();
    }
};
} // namespace tigris
