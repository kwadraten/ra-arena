#pragma once
#include "core.hpp"
namespace tide {

inline bool significant(const Unit& e) {
    return e.building && !e.type.ends_with("WALL") && !e.type.starts_with("CA") && !oneOf(e.type,{"GAGATE_A","GAGATE_B","NAPOST","NAFNCE"});
}
inline int strategic(SV type) {
    if(conyard(type) || mcv(type)) return 110;
    if(oneOf(type,{"YAPPET","GAWEAT","NAMISL","NANRCT","GACSPH","NAIRON"})) return 120;
    if(type.ends_with("WEAP") || type=="YAREFN") return 95;
    if(type.ends_with("REFN") || type.ends_with("TECH") || shipyard(type)) return 82;
    if(type.ends_with("POWR")) return 80;
    if(oneOf(type,{"NAHAND","GAPILE","YABRCK","AMRADR","GAAIRC","NARADR","NAPSIS"})) return 66;
    if(type.starts_with("CA") || type.ends_with("WALL")) return 3;
    return 40;
}

struct Support {
    unordered_map<int,int> lastRepair;
    int lastDeploy=-30, recon=0, lastSpy=-1000;
    Pos reconTarget(const World& w) const {
        if(!recon) return w.mode==Naval ? w.firstGuess : w.goal;
        const bool sea=w.mode==Naval || w.mode==Mega;
        const Pos center=sea?w.firstGuess:w.goal;
        int buildings=0;
        for(const auto& e:w.enemies) if(significant(e)) ++buildings;
        if(w.mode==Naval && w.starts.size()==4) {
            // Other islands' oil derricks also let a player place factories.
            // A surviving factory need not be anywhere near the initial yard.
            static constexpr Pos sites[4][3]={
                {{51,107},{56,99},{62,86}},{{85,51},{98,57},{109,59}},
                {{144,94},{135,99},{143,108}},{{85,136},{101,147},{109,136}}
            };
            int wanted=(w.spawn%2==0?3:2);
            if(recon==2 || recon==4 || (recon>=6 && (recon%2==0 || !buildings))) {
                int phase=recon==2?0:recon==4?1:(recon/2-1)%6;
                int island=phase%2?wanted-2:wanted;
                Pos q=sites[island][phase/2];
                if(!w.seen(q) || !buildings || recon<5) return q;
                for(int k=0;k<6;++k) {
                    q=sites[k%2?wanted-2:wanted][k/2];
                    if(!w.seen(q)) return q;
                }
            }
        }
        int radius=buildings>2 && recon<5 ? 8 : recon<5?14:21;
        Pos p=center;
        double best=-1e8;
        int width=w.mode==Battle?90:w.mode==Meat?65:w.mode==Mega?79:94;
        int ymax=w.mode==Battle?95:w.mode==Meat?61:w.mode==Mega?79:93;
        for(int x=-radius;x<=radius;x+=7) for(int y=-radius;y<=radius;y+=7) {
            Pos h=center+Pos{x,y};
            if(!h.valid() || h.x+h.y<width+12 || h.x+h.y>width+2*ymax-3 || abs(h.x-h.y)>width-7) continue;
            double n=-dist(h,center)*.44;
            for(int i=-6;i<=6;i+=2) for(int j=-6;j<=6;j+=2) {
                Pos q=h+Pos{i,j};
                if(q.x+q.y<width+8 || q.x+q.y>width+2*ymax || abs(q.x-q.y)>width-5) continue;
                if(!w.seen(q)) n+=1;
            }
            if(n>best) {best=n;p=h;}
        }
        if(!buildings && best<4 && recon%3==0 && w.starts.size()>1) {
            int i=(recon/3)%int(w.starts.size());
            if(i!=w.spawn && !w.seen(w.starts[i])) p=w.starts[i];
        }
        return p;
    }
    void deploy(World& w) {
        for(const auto& u:w.units) if(mcv(u.type) && u.mission!="Unload") {
            if(u.moving || w.tick<lastDeploy+4) continue;
            if(w.act(u,"deploy")) lastDeploy=w.tick;
            else if(u.still>=3) {
                static constexpr Pos offsets[]={{3,0},{-1,3},{-3,-1},{2,-3}};
                w.march(u,u.p+offsets[(w.tick/5)%4]);
            }
        }
    }
    void maintain(World& w) {
        for(const auto& q:w.prod) if(q.state=="paused" && w.cash>75) w.control("resume",q.type);
        if(w.cash<12 || (w.mode==Mega && w.frame<7700)) return;
        for(const Unit& b:w.buildings) {
            if(b.hp==100) { lastRepair.erase(b.uid); continue; }
            if(b.type.ends_with("WALL") || b["underConstruction"].boolean()) continue;
            if(lastRepair.count(b.uid) && w.tick-lastRepair[b.uid]<75) continue;
            if(w.act(b,"repair")) lastRepair[b.uid]=w.tick;
        }
    }
    void specials(World& w) {
        for(const auto& s:(*w.view)["superweapons"].array()) {
            SV t=s["type"].string();
            if(t.find("Nuke")!=SV::npos || t.find("MultiMissile")!=SV::npos) {
                Pos p=w.goal;
                double best=0;
                for(const auto& b:w.enemies) if(significant(b)) {
                    Pos h=b.p+Pos{1,1};
                    if(dist(h,w.home)<14) continue;
                    double z=0;
                    for(const auto& e:w.enemies) {
                        double d=dist(h,e.building?e.p+Pos{1,1}:e.p);
                        if(d<7) z+=(e.building?strategic(e.type):e.inf()?4:21)*max(0.15,1-d*0.15);
                    }
                    if(z>best) {best=z; p=h;}
                }
                if(w.fire(t,p)) return;
            } else if(t.find("Iron")!=SV::npos) {
                int best=0; Pos p;
                for(const Unit& u:w.units) {
                    if(u.cat!="vehicle" || miner(u.type) || mcv(u.type)) continue;
                    int total=0;
                    bool contact=false;
                    for(const Unit& e:w.enemies) if(d2(u.p,e.p)<145) {contact=true;break;}
                    if(!contact) continue;
                    for(const Unit& v:w.units) if(d2(v.p,u.p)<=2 && v.cat=="vehicle") total+=v.type=="APOC"?2:1;
                    if(total>best) { best=total; p=u.p; }
                }
                if(p.valid() && w.fire(t,p)) return;
            } else if(t.find("SpyPlane")!=SV::npos && w.tick-lastSpy>=6) {
                if(w.fire(t,reconTarget(w))) { recon++; lastSpy=w.tick; return; }
            }
        }
    }
};
}
