#pragma once
#include "support.hpp"

namespace tide {
// A second route to victory when anti-air units can shoot down a whole
// volley. Drones can fight in the desolators' field without taking damage.
struct Beachhead {
    enum Stage { Muster, Sailing, Return } stage=Muster;
    Pos dock, beach;
    int shipId=-1, started=0, trips=0, lastOrder=-1, lastUnload=-100;
    int relocations=0;
    int dronesWanted=0, troopsWanted=0;
    bool active=false, assault=false;
    unordered_map<int,int> instructed;

    Pos staging(const World& w,Pos from) const {
        const Unit* barracks=w.own("NAHAND");
        Pos p=barracks?barracks->p+Pos{1,2}:w.home;
        Pos best=p;
        double score=-1e9;
        for(int dx=-6;dx<=6;dx++) for(int dy=-6;dy<=6;dy++) {
            Pos q=p+Pos{dx,dy}; const auto& c=w.cell(q);
            if(c.blocked || c.pass<0 || !(c.pass&1)) continue;
            int open=0;
            for(int x=-1;x<=1;x++) for(int y=-1;y<=1;y++) {
                const auto& n=w.cell(q+Pos{x,y});
                if((n.pass&1) && !n.blocked) open++;
            }
            double s=open-dist(q,p)-.25*dist(q,from)-(c.kind==5?2:0);
            if(s>score) {score=s;best=q;}
        }
        return best;
    }
    void travel(World& w,const Unit& u,Pos p) {
        if(w.tick<lastOrder+10 || (u.moving && u.still<8 && u.dest.valid() && d2(u.dest,p)<16)) return;
        if(w.march(u,p)) lastOrder=w.tick;
    }
    void fight(World& w) {
        set<SV> tagged;
        for(const auto& u:w.units) {
            if(!oneOf(u.type,{"DESO","DRON","SHK","BORIS"}) || d2(u.p,w.home)<32*32) continue;
            const Unit* target=nullptr;
            double best=-1e8;
            for(const auto& e:w.enemies) {
                if(e.sea() || e.air()) continue;
                if((u.type=="DRON" || u.type=="DESO") && e.building) continue;
                double s=e.building?strategic(e.type)*.7:miner(e.type)?40:oneOf(e.type,{"HTK","FV","YTNK"})?95:60;
                s-=dist(u.p,e.p)*4;
                if(tagged.count(e.id)) s-=55;
                if(e.id==u.target) s+=12;
                if(s>best) {best=s;target=&e;}
            }
            if(u.type=="DESO") {
                bool close=target && d2(u.p,target->p)<60;
                if(u.deployed) {
                    if(!close && w.tick>instructed[u.uid]+15 && w.act(u,"deploy")) instructed[u.uid]=w.tick;
                    continue;
                }
                if(close && w.tick>=instructed[u.uid]+5 && w.act(u,"deploy")) {instructed[u.uid]=w.tick;continue;}
            }
            if(target) {
                if(u.type=="DRON") tagged.insert(target->id);
                if(u.target==target->id || w.attack(u,*target)) continue;
            }
            if(!u.moving && w.tick>=instructed[u.uid]+8 && w.march(u,target?target->p:w.goal,true)) instructed[u.uid]=w.tick;
        }
    }
    void run(World& w) {
        if(w.frame<13200 || unsigned(w.foe)>=4) return;
        int flak=0,forts=0;
        for(const auto& e:w.enemies) {
            flak+=oneOf(e.type,{"HTK","FV","GGI","YTNK","FLAKT","NAFLAK","NASAM","YAGGUN"});
            forts+=significant(e);
        }
        if(w.count("DRED")>=2 && (flak>=5 || w.frame>=20800)) active=true;
        if(!active) return;
        fight(w);
        if(trips>=6 || (w.frame>24000 && !forts && w.count("DRED")<3)) return;
        const Unit* boat=w.own("SAPC");
        if(!boat) {
            if(w.cash>=1050 && w.count("DRED")>=2) w.produce("SAPC");
            return;
        }
        const Unit& ship=*boat;
        if(ship.uid!=shipId || stage==Return) {
            shipId=ship.uid; stage=Muster; started=w.frame;relocations=0;
            dock=staging(w,ship.p);
            static constexpr Pos landing[]={{60,101},{101,60},{129,99},{106,136}};
            beach=trips%2==0?landing[w.foe]:w.firstGuess;
            assault=trips%3==2 && flak<4;
            dronesWanted=assault?0:4;
            troopsWanted=assault?9:4;
            for(auto& u:w.units) if(d2(u.p,w.home)<32*32) {
                if(u.type=="DRON") dronesWanted--;
                if(u.type=="SHK" || u.type=="DESO") troopsWanted--;
            }
        }
        int elapsed=w.frame-started;
        if(stage==Muster) {
            if(w.cash>550 && dronesWanted>0 && w.produce("DRON")) dronesWanted--;
            if(w.cash>550 && troopsWanted>0 && w.produce(assault?"SHK":"DESO")) troopsWanted--;
            int n=ship.occupants,used=ship["passengerSizeUsed"].integer(n);
            if(n==0 && d2(ship.p,dock)>4 && elapsed<1650) { travel(w,ship,dock); return; }
            if(used<11 && n<8 && (n<3 || elapsed<2900) && (n<1 || elapsed<4600)) {
                for(const auto& u:w.units) if(oneOf(u.type,{"DRON","SHK","DESO"}) && d2(w.home,u.p)<32*32) {
                    if(u.mission=="Enter" && u.still<12) continue;
                    if(w.tick>=instructed[u.uid]+8 && w.board(u,ship)) instructed[u.uid]=w.tick;
                }
                if(elapsed>2000 && n==0) {
                    double score=1e8;
                    Pos want=lerp(w.home,w.entrance(),.4);
                    for(Pos q:w.samples) {
                        if(d2(ship.p,q)<20 || d2(q,w.home)>18*18 || w.cell(q).blocked || !(w.cell(q).pass&1)) continue;
                        double cost=dist(q,ship.p)+.65*dist(q,want);
                        if(cost<score) {dock=q;score=cost;}
                    }
                    ++relocations;
                    if(relocations<=2) {dronesWanted=max(dronesWanted,2-w.count("DRON"));troopsWanted=max(troopsWanted,2-w.count("DESO"));}
                    started=w.frame;
                }
                return;
            }
            stage=Sailing; started=w.frame; elapsed=0;lastOrder=-100;
        }
        if(stage==Sailing) {
            if(ship.occupants==0) {++trips;stage=Return;return;}
            if(ship.mission=="Unload") return;
            if(d2(ship.p,beach)<25 || (d2(ship.p,w.firstGuess)<26*26 && ship.still>8 && (w.cell(ship.p).pass&1))) {
                if(w.tick-lastUnload>=8 && w.act(ship,"unload")) {lastUnload=w.tick;return;}
            }
            if(elapsed>3400 && ship.still>10) beach=w.firstGuess;
            travel(w,ship,beach);
        }
    }
};
}
