#pragma once
#include "core.hpp"

namespace tide {
// The causeways onto each plateau make excellent early warning positions.
// An amphibious passenger carrier is a threat before it starts unloading.
struct Coastguard {
    int raid=-100000, swimmerAlert=-100000, armorAlert=-100000, lastHostile=-100000;
    int lastTrain=-1000, produced=0;
    Pos harbor;
    struct State { int next=0, toggle=-100; Pos p; };
    unordered_map<int,State> troop;
    void walk(World& w,const Unit& u,Pos p,bool assault=false) {
        auto& t=troop[u.uid];
        if(!w.free(u) || w.tick<t.next || (u.moving && u.still<7 && d2(t.p,p)<9)) return;
        if(w.march(u,p,assault)) {t.p=p; t.next=w.tick+6;}
    }
    void run(World& w) {
        if(w.frame<2550 || !w.home.valid()) return;
        Pos base=w.home, edge=w.entrance();
        bool sov=w.country=="Russians" || w.enemyCount("SAPC") || w.enemyCount("TTNK");
        bool ally=w.alliedFoe();
        int infantry=0,armor=0;
        const Unit *primary=nullptr; double best=-1e8;
        for(const auto& e:w.enemies) {
            if(e.building || e.air() || (e.sea() && !ferryType(e.type))) continue;
            double d=dist(e.p,base);
            if(ferryType(e.type)) {
                if(d<46) raid=w.frame;
                if(d>17) continue;
            }
            if(swimmer(e.type)) swimmerAlert=w.frame;
            if(oneOf(e.type,{"TTNK","ROBO","TNKD","HTK","FV"}) && d<37) armorAlert=w.frame;
            if(d>30) continue;
            lastHostile=w.frame;
            if(e.inf()) ++infantry;
            if(!e.inf() && !ferryType(e.type)) ++armor;
            double z=-d+(swimmer(e.type)?36:engineer(e.type)?18:e.type=="TTNK"?12:0);
            if(z>best) {best=z;primary=&e;}
        }
        bool hot=w.frame-lastHostile<650, inbound=w.frame-raid<1700;
        int rad=w.count("DESO"), dogs=w.count("DOG");
        bool divers=ally && (!w.korea() || w.frame-swimmerAlert<4500);
        if(auto yard=w.own("NAYARD")) harbor=yard->p+Pos{2,2};
        int need=(sov || divers || !ally || inbound || hot || w.frame-swimmerAlert<3000)?2:1;
        if(w.frame>=15200 && !inbound && !hot && !sov && !divers) need=0;
        if(!w.busy("infantry")) {
            if(w.count("NARADR") && rad<need && (inbound || hot || w.cash>420 || (sov && rad==0))) {
                if(w.produce("DESO")) ++produced;
            } else if((infantry>=3 || inbound) && !rad && w.cash>135 && w.count("E2")<7) w.produce("E2");
            else if(divers && w.frame<4900 && !rad && !dogs && !produced && w.cash>900 && w.tick-lastTrain>30) {
                if(w.produce("DOG")) lastTrain=w.tick;
            }
        }
        int guns=w.count("NALASR");
        if((divers && w.frame>3100 && w.frame<6000 && guns<1 && w.cash>900) ||
           ((hot || inbound) && guns<2 && w.cash>320)) w.produce("NALASR");
        if(w.count("NAWEAP") && w.cash>400 && (armor || (sov && w.frame>9500) || w.frame-armorAlert<1500) &&
           w.count("DRON")<(armor?min(5,armor+1):1) && w.count("HARV")>=2) w.produce("DRON");
        int at=0;
        // The barracks exit is also the embarkation point on the eastern
        // plateau. Do not irradiate the engineers while they board.
        bool loading=false;
        for(const auto& v:w.units) if(d2(v.p,base)<23*23 &&
            (engineer(v.type) || (v.type=="SAPC" && (v.occupants>0 || w.frame<6000 || w.frame>=13000)))) loading=true;
        for(const Unit& u:w.units) {
            if(!w.free(u) || d2(base,u.p)>32*32 || !oneOf(u.type,{"DESO","DOG","E2","DRON","HTK"})) continue;
            if(u.type=="DESO") {
                int slot=at++;
                if((slot>=need || u.mission=="Enter") && !hot && w.frame>13000) continue;
                Pos hold=slot%2==0?edge:lerp(w.home,edge,.28);
                if(divers && harbor.valid() && slot==1) {
                    double cost=1e8;
                    for(int i=-10;i<=10;i++) for(int j=-10;j<=10;j++) {
                        Pos q=harbor+Pos{i,j}; auto& c=w.cell(q);
                        if(c.pass<0 || !(c.pass&1) || c.blocked || d2(q,base)>26*26) continue;
                        double s=dist(q,harbor)+dist(q,edge)*.17;
                        if(s<cost) { cost=s; hold=q; }
                    }
                }
                int close=0;
                for(const Unit& e:w.enemies) if(!e.air() && !e.building && d2(u.p,e.p)<92 && !oneOf(e.type,{"ROBO","DRON","DESO","HARV"})) ++close;
                auto& s=troop[u.uid];
                bool clear=loading && !inbound && !hot && !close;
                if(u.deployed) {
                    if(!close && w.tick-s.toggle>14 && (clear || d2(u.p,hold)>14 || (!divers && w.korea()) || !need) && w.act(u,"deploy")) s.toggle=w.tick;
                    continue;
                }
                if(!clear && (close>=2 || (close && primary && primary->inf()) || ((divers || !w.korea()) && d2(u.p,hold)<=4)) && w.tick-s.toggle>6 && w.act(u,"deploy")) {
                    s.toggle=w.tick; continue;
                }
                if(primary && primary->inf() && d2(primary->p,u.p)<110) {
                    if(u.target!=primary->id) w.attack(u,*primary);
                } else if(d2(u.p,hold)>4 && !u.range) walk(w,u,hold);
                continue;
            }
            if(u.type=="DOG") {
                if(primary && primary->inf() && d2(primary->p,u.p)<26*26) {
                    if(u.target!=primary->id && !w.attack(u,*primary)) walk(w,u,primary->p,true);
                } else if(rad==0 && d2(u.p,edge)>12) walk(w,u,edge);
                continue;
            }
            if(u.type=="DRON") {
                if(!hot) continue;
                const Unit* victim=nullptr;
                for(const auto& e:w.enemies) if(!e.air() && !e.building && !e.inf() && !e.sea() && e.type!="DRON" && d2(e.p,base)<24*24 &&
                    (!victim || d2(e.p,u.p)<d2(victim->p,u.p))) victim=&e;
                if(victim && u.target!=victim->id) w.attack(u,*victim);
                continue;
            }
            if(!primary || (u.type=="HTK" && (!primary->inf() || u.range))) continue;
            if(primary->id!=u.target && !w.attack(u,*primary) && !u.range) walk(w,u,primary->p,true);
        }
    }
};
}
