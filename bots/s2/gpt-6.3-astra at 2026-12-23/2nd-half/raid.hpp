#pragma once
#include "core.hpp"

namespace tide {
// Project force before the opponent can cover both the water and its airfield.
// Reserve the first transport, then release it to ordinary landing duty.
struct Raid {
    enum Stage { Prepare, Muster, Crossing, Ashore } stage=Prepare;
    int rifles=0, engineers=0, escort=0, ordered=0, started=0, unloaded=-100;
    Pos dock;
    unordered_map<int,int> due;
    void go(World& w,const Unit& u, Pos p, bool aggressive=false) {
        if(!w.free(u) || w.tick<due[u.uid] || (u.moving && u.still<7 && u.dest.valid() && d2(u.dest,p)<7)) return;
        if(w.march(u,p,aggressive)) due[u.uid]=w.tick+6;
    }
    bool attacking(const World& w,const Unit& u) const {
        return d2(u.p,w.firstGuess)<30*30 && d2(u.p,w.home)>38*38;
    }
    void fight(World& w) {
        set<SV> claimed;
        for(const auto& u:w.units) if(attacking(w,u) && u.inf()) {
            bool eng=engineer(u.type),dog=u.type=="DOG",rad=u.type=="DESO";
            if(eng && u.mission=="Capture" && u.still<9) continue;
            const Unit *best=nullptr;
            double high=-1e6;
            for(const auto& e:w.enemies) {
                if(!attacking(w,e) || e.sea() || e.air()) continue;
                double d=dist(e.p,u.p),s=0;
                if(eng) {
                    if(!e.building || claimed.contains(e.id) || !w.candidate(u,"capture",e.id)) continue;
                    s=conyard(e.type)?180:e.type.ends_with("WEAP")?125:e.type.ends_with("REFN")?115:e.type=="GAAIRC"?110:65;
                } else if(e.inf()) s=(e.type.ends_with("DOG") || swimmer(e.type) || e.type=="DESO")?180:132;
                else if(dog || rad) continue;
                else if(e.building) {
                    if(!significant(e)) continue;
                    s=oneOf(e.type,{"GAPILL","NALASR","YAGGUN"})?140:oneOf(e.type,{"GAAIRC","GAPOWR","AMRADR"})?108:strategic(e.type)*.9;
                    if(claimed.contains(e.id)) s-=56;
                } else s=miner(e.type)?48:105;
                s+=.3*(100-e.hp)-d*6+(e.id==u.target?24:0);
                if(s>high) {high=s;best=&e;}
            }
            if(best) {
                if(eng) {
                    claimed.insert(best->id);
                    if(w.tick>=due[u.uid] && w.act(u,"capture",best->id)) due[u.uid]=w.tick+8;
                    continue;
                }
                if(u.target==best->id || w.attack(u,*best)) continue;
            }
            if(dist(u.p,w.firstGuess)>5) go(w,u,w.firstGuess,!eng);
        }
    }
    void run(World& w) {
        if(w.frame<1350 || w.frame>14000 || w.spawn<0) return;
        if(stage<=Muster && w.frame<4950 && w.count("CAOILD")>=2) {
            if(rifles<8) rifles+=w.produce("E2");
            else if(engineers<2) engineers+=w.produce("SENGINEER");
            else if(!escort) escort+=w.produce("DOG");
            if(!ordered && w.frame<3850) ordered+=w.produce("SAPC");
        }
        const Unit* transport=w.own("SAPC");
        if(stage>=Crossing) fight(w);
        if(!transport || w.frame>=10500) return;
        const Unit& ship=*transport;
        if(stage==Prepare) {
            started=w.frame;stage=Muster;
            static constexpr Pos ports[]={{50,93},{91,60},{126,95},{106,147}};
            dock=ports[w.spawn%4];
        }
        if(stage==Muster) {
            int n=ship.occupants;
            if(n>=12 || (n>=10 && w.frame-started>860) || (n>=6 && w.frame-started>1250) || (n>0 && w.frame-started>1700)) {
                stage=Crossing;started=w.frame;due[ship.uid]=0;
            } else {
                if(!n && d2(ship.p,dock)>6 && w.frame-started<500) { go(w,ship,dock);return; }
                for(const auto& u:w.units) if(u.inf() && !attacking(w,u) && u.type!="DESO" && w.tick>=due[u.uid]) {
                    if(u.mission=="Enter" && u.still<10) continue;
                    if(w.board(u,ship)) due[u.uid]=w.tick+8;
                }
                return;
            }
        }
        if(stage==Crossing) {
            if(!ship.occupants) {stage=Ashore;return;}
            if(ship.mission=="Unload") return;
            double d=dist(ship.p,w.firstGuess);
            if((d<=5 || (d<17 && ship.still>8)) && (w.cell(ship.p).pass&1) && w.tick-unloaded>6 && w.act(ship,"unload")) {
                unloaded=w.tick;return;
            }
            go(w,ship,toward(w.firstGuess,w.home,2));
        }
        if(stage==Ashore && dist(ship.p,dock)>6 && w.frame<9600) go(w,ship,dock);
    }
};
}
