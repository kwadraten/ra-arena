#pragma once
#include "support.hpp"
namespace tide {

struct Economy {
    int dogs=0, recruits=0, tankOrders=0, droneOrders=0;
    int lastAir=-10000, lastInf=-10000, lastDanger=-10000, lastHalt=-10000;
    int broke=0,lastSale=-100, lastEngineers=-10000;
    bool liquidate(World& w,SV type) {
        for(auto& b:w.buildings) if(b.type==type && !b["underConstruction"].boolean() && w.act(b,"sell")) {
            lastSale=w.tick;return true;
        }
        return false;
    }
    void salvage(World& w,int refs,int mines,int fac) {
        if(w.cash>=80 || w.count("CAOILD") || (mines && refs)) { broke=0;return; }
        if(++broke<15 || w.tick-lastSale<12 || w.frame<2400) return;
        if(!w.count("NACNST") && (!refs || !fac)) return;
        // No full loads can arrive. Recover the last miner rather than
        // waiting for income with three unfinished purchases on the books.
        for(auto& q:w.prod) if(q.type!="HARV" && q.type!="NAREFN" && q.type!="NAPOWR" && q.progress>2)
            if(w.control("cancel",q.type)) return;
        if(fac>1 && liquidate(w,"NAWEAP")) return;
        if(liquidate(w,"NAINDP") || liquidate(w,"NAIRON") || liquidate(w,"NAMISL")) return;
        if(liquidate(w,"NATECH") || liquidate(w,"NARADR") || liquidate(w,"NAFLAK")) return;
        if(refs>1 && liquidate(w,"NAREFN")) return;
        if(w.spare>=150 && liquidate(w,"NAPOWR")) return;
        if(refs && fac && w.pending("HARV") && w.buildings.size()>=4) liquidate(w,"NACNST");
    }
    void run(World& w) {
        int inf=0,air=0,danger=0,vehicles=0,aa=0,nearInf=0,nearArmor=0;
        bool pillbox=false, fort=false, dog=false;
        for(const auto& e:w.enemies) {
            bool near=d2(e.p,w.home)<28*28;
            if(e.inf()) { inf++; dog|=e.type.ends_with("DOG"); if(near) ++nearInf; }
            if(engineer(e.type) && d2(e.p,w.home)<40*40) lastEngineers=w.frame;
            if(oneOf(e.type,{"ZEP","JUMPJET","DISK","BEAG","ORCA","SHAD","SCHP"})) air++;
            if(e.cat=="vehicle" && !miner(e.type)) {vehicles++;if(near) ++nearArmor;}
            if(!e.building && !e.type.ends_with("DOG") && !e.sea() && near) danger++;
            if(oneOf(e.type,{"NAFLAK","NASAM","YAGGUN","FV","HTK","YTNK"})) aa++;
            if(oneOf(e.type,{"NALASR","GAPILL","NABNKR","YAGGUN"})) pillbox=true;
            if(oneOf(e.type,{"YAPSYT","ATESLA","TESLA","GTGCAN","YABUNK","GAGAP","GAPRIS"})) fort=true;
        }
        int lightInf=w.enemyCount("E2")+w.enemyCount("E1")+w.enemyCount("INIT");
        // Don't resume the second refinery just because the scout was killed.
        if(w.frame<6000 && lightInf>=12 && !w.enemyCount("SHK") && w.enemyCount("FLAKT")<3 && vehicles<3)
            w.rushUntil=max(w.rushUntil,w.frame+2150);
        if(w.rushUntil && nearInf>=9 && w.frame<9500) w.rushUntil=max(w.rushUntil,w.frame+900);
        bool infThreat=w.frame<w.rushUntil && w.count("DESO")<2 && !w.siegeUntil;
        if(inf>=6) lastInf=w.frame;
        // A massed combined-arms opening hits before a normal second factory
        // can pay off. Hold the exits with radiation-immune units instead.
        if(w.frame<6100 && ((inf>=13 && (w.enemyCount("SHK") || w.enemyCount("FLAKT")>=3 || vehicles>=2)) ||
                            (vehicles>=5 && w.frame<5850)))
            w.siegeUntil=max(w.siegeUntil,11500);
        if(w.besieged() && danger>=5 && w.frame<21000) w.siegeUntil=max(w.siegeUntil,w.frame+2300);
        const bool siege=w.besieged();
        if(air) lastAir=w.frame;
        if(danger>=2) lastDanger=w.frame;
        bool defense=w.frame-lastDanger<600;
        bool needAA=w.frame-lastAir<3500;
        int refs=w.count("NAREFN"), mines=w.count("HARV"), fac=w.count("NAWEAP");
        salvage(w,refs,mines,fac);
        int tanks=w.count("HTNK")+w.count("APOC");
        int soldiers=w.count("E2");
        bool lab=w.count("NATECH"), radar=w.count("NARADR");
        bool needRadar=siege || fort || (w.frame-lastInf<2000 && (inf>=8 || !vehicles || defense)) || needAA;
        bool full=w.mode==Battle;
        int cash=w.cash;
        if(infThreat) {
            if(const Prod* q=w.queue("building"); refs>0 && q && q->type=="NAREFN" && q->progress<90 && !radar)
                w.control("cancel",q->type);
            if(const Prod* q=w.queue("vehicle"); q && q->type=="HARV" && mines>refs && q->progress<90)
                w.control("cancel",q->type);
        }
        if(cash<90 && danger>=6 && w.frame-lastHalt>1600) {
            if(const Prod* q=w.queue("building"); q && q->progress>=20 && q->progress<85 &&
                ((q->type=="NAWEAP" && fac) || (q->type=="NAREFN" && mines>=4) ||
                 q->type=="NAINDP" || q->type=="NATECH")) {
                if(w.control("cancel",q->type)) lastHalt=w.frame;
            }
        }
        auto make=[&](SV t,int drain=0) {
            if(w.spare<drain && drain>0 && w.count("NAPOWR")+w.count("NANRCT")>0)
                return w.produce(lab && w.offered("NANRCT")?"NANRCT":"NAPOWR");
            return w.produce(t);
        };
        if(!w.busy("building")) {
            if(!w.power || w.spare<0) make(lab && w.offered("NANRCT")?"NANRCT":"NAPOWR");
            else if(!refs) make("NAREFN",50);
            else if(!w.count("NAHAND")) make("NAHAND",10);
            else if(!fac && !mines) make("NAREFN",50);
            else if(!fac) make("NAWEAP",25);
            else if(!mines) { /* vehicle queue first */ }
            else if(infThreat) {
                if(!radar) make("NARADR",50);
            }
            else if(siege && !radar && cash>=900) make("NARADR",50);
            else if(refs<2 && (mines<2 || cash>1500 || (siege && mines>=3))) make("NAREFN",50);
            else if(!radar && needRadar && cash>650) make("NARADR",50);
            else if(siege && cash<3500) { /* keep funds for the current fight */ }
            else if((defense || w.frame-lastHalt<1000) && cash<2800) { /* pay for units first */ }
            else if(refs<3 && mines<5 && cash>1400 && (!defense || tanks>2)) make("NAREFN",50);
            else if(cash>1700 && fac<2 && mines>=4) make("NAWEAP",25);
            else if(refs<4 && mines>=5 && cash>2400 && !defense) make("NAREFN",50);
            else if(!radar && (full || inf>3) && cash>1550 && mines>=3) make("NARADR",50);
            else if(full && radar && !lab && cash>2050 && mines>=4 && tanks>=3) make("NATECH",100);
            else if(lab && !w.count("NANRCT") && cash>1500) make("NANRCT");
            else if(lab && !w.count("NAINDP") && cash>2400) make("NAINDP",200);
            else if(fac<4 && cash>2050 && mines>=4) make("NAWEAP",25);
            else if(fac<7 && cash>3600) make("NAWEAP",25);
        }
        if(!w.busy("defense") && mines && refs) {
            if(needAA && w.count("NAFLAK")<min(3,1+air/2) && w.spare>=50 && cash>850) w.produce("NAFLAK");
            else if(w.frame-lastEngineers<700 && !w.count("NALASR") && !w.count("NABNKR") && cash>=450) w.produce("NALASR");
            else if(siege && !w.count("NABNKR") && cash>550) w.produce("NABNKR");
            else if(w.siegeUntil && w.count("NABNKR")<2 && mines>=4 && cash>1800 && w.frame>9500 && w.frame<25000) w.produce("NABNKR");
            else if(siege && radar && w.count("NALASR")<1 && cash>1300 && w.count("DESO")>=2) w.produce("NALASR");
            else if(defense && !siege && nearInf>=4 && w.count("NALASR")<2 && cash>390 && (w.count("DESO")==0 || nearInf>=12)) w.produce("NALASR");
            else if(lab && w.spare>=200 && !w.count("NAMISL") && cash>3900) w.produce("NAMISL");
            else if(lab && w.spare>=200 && !w.count("NAIRON") && cash>3100) w.produce("NAIRON");
        }
        if(!w.busy("infantry") && (mines || w.frame<3050 || !fac)) {
            if(infThreat && radar && w.produce("DESO")) return;
            if(!dogs || (dogs<2 && !w.found && w.frame>=1500 && !w.count("DOG") && !defense && cash>=900)) dogs+=w.produce("DOG");
            else if(recruits<3 && w.frame<3000 && cash>1700) recruits+=w.produce("E2");
            else if(w.frame-lastEngineers<250 && !w.count("DOG") && cash>=200) dogs+=w.produce("DOG");
            else if(siege && recruits<5 && cash>770 && w.frame<6000) recruits+=w.produce("E2");
            else if(w.siegeUntil && w.count("NABNKR")>=2 && recruits<10 && soldiers<5 && cash>600) recruits+=w.produce("E2");
            else if(needAA && radar && w.count("FLAKT")<min(4,air+1) && cash>340) w.produce("FLAKT");
            else if(siege && radar && w.count("DESO")<5 && (w.count("DESO")<2 || (cash>500 && mines>=3))) w.produce("DESO");
            else if(w.siegeUntil && radar && w.frame<31000 && w.count("DESO")<2 && cash>350) w.produce("DESO");
            else if(radar && w.count("DESO")<min(3,1+inf/5) && cash>600 && (inf>=3 || (cash>1500 && w.count("DESO")==0))) w.produce("DESO");
            else if(!siege && defense && cash>550 && soldiers<6 && inf && !dog && !w.count("DESO") && !radar) w.produce("E2");
            else if(w.frame>5300 && soldiers<18 && cash>4000 && (mines>=4 || !fac) && !pillbox && !w.enemyCount("DESO")) w.produce("E2");
            else if(dogs<6 && !w.found && w.count("DOG")==0 && w.frame>4000 && cash>800 && !defense && mines>=3) dogs+=w.produce("DOG");
            else if(!fac && !w.count("NACNST") && cash>=100 && soldiers<65) w.produce("E2");
        }
        if(!w.busy("vehicle")) {
            if(infThreat && mines) {
                if(w.count("HTK")<1 && (cash>1350 || (nearInf>5 && !radar))) w.produce("HTK");
                return;
            }
            int targetMines=min(full?7:9,max(4,refs*2+1));
            int coming=mines+w.pending("NAREFN");
            if(refs && (!mines || (coming<(siege?3:4) && (!defense || (siege && mines<2)) && (mines<=1 || w.frame<5000 || tankOrders>0)) ||
                        (w.siegeUntil && coming<5 && cash>1050 && w.count("DESO")>=2 && nearArmor<3) ||
                        (coming<targetMines && cash>1400 && !defense && tankOrders>=3 && (coming<6 || tankOrders>=8)))) {
                if(w.produce("HARV")) return;
            }
            if(needAA && w.count("HTK")<min(6,max(w.enemyCount("ZEP")?4:2,air)) && w.produce("HTK")) return;
            if(siege && !needAA) {
                if(w.count("DESO")<2 && !nearArmor) return;
                if(w.count("DRON")<2 && (cash>650 || nearArmor>=2) && w.produce("DRON")) ++droneOrders;
                else if((w.enemyCount("DRON") || w.frame>9100) && w.count("HTNK")<4 && w.produce("HTNK")) ++tankOrders;
                else if(w.count("DRON")<4 && cash>900 && w.produce("DRON")) ++droneOrders;
                return;
            }
            if((full || w.country=="Alliance") && (w.enemyCount("GAAIRC") || w.enemyCount("AMRADR")) &&
               tanks>=2 && !w.count("HTK") && !defense && w.produce("HTK")) return;
            if(nearInf>=5 && !nearArmor && w.count("HTK")<(nearInf>=10?2:1) && w.produce("HTK")) return;
            if(!defense && lab && aa<3 && w.count("ZEP")<2 && cash>1550 && tanks>=3 && w.produce("ZEP")) return;
            if(!defense && full && (fort || (pillbox && tanks>=7 && (w.spawn!=3 || vehicles<4))) && tanks>=3 && w.count("V3")<2 && w.produce("V3")) return;
            if(!inf && vehicles>3 && w.count("DRON")<2 && tanks>1 && droneOrders<tankOrders/3 && w.produce("DRON")) { ++droneOrders; return; }
            if(cash>=100 || mines || w.count("CAOILD")) {
                if(w.produce("HTNK")) ++tankOrders;
            }
        }
    }
};
}
