#pragma once
#include "core.hpp"

namespace tide {
// The two unoccupied plateaux have another pair of derricks and a build
// radius. A small party sails before the first battle group is complete.
struct Expedition {
    enum Phase { Ready, Loading, Sail, Unload, Patrol } phase=Ready;
    int target=-1, ordered=0, craft=0, started=0, lastUnload=-50;
    unordered_map<int,int> job, due;
    static constexpr Pos derrick[4][2]={{{50,106},{51,109}},{{86,49},{84,52}},{{143,93},{145,96}},{{100,149},{83,136}}};
    static constexpr Pos drop[4]={{54,104},{86,54},{142,96},{99,143}};
    void command(World& w,const Unit& u,Pos p,int gap=7) {
        if(due[u.uid]>w.tick || (u.moving && u.still<8 && u.dest.valid() && d2(p,u.dest)<9)) return;
        if(w.march(u,p)) due[u.uid]=w.tick+gap;
    }
    bool remote(const World& w,const Unit& u) const {
        return dist(u.p,drop[target])<32 && dist(u.p,w.home)>31;
    }
    void capture(World& w) {
        bool taken[2]={};
        for(auto& b:w.buildings) if(b.type=="CAOILD") for(int j=0;j<2;j++) taken[j]|=b.p==derrick[target][j];
        for(auto& u:w.units) if(engineer(u.type) && remote(w,u)) {
            if(!job.count(u.uid)) continue;
            int j=job[u.uid]; if(!taken[j]) taken[j]=true; else job.erase(u.uid);
        }
        for(auto& u:w.units) if(remote(w,u)) {
            if(engineer(u.type)) {
                if(!job.count(u.uid)) {
                    int j=d2(u.p,derrick[target][0])<=d2(u.p,derrick[target][1])?0:1;
                    if(taken[j]) j=1-j;
                    if(taken[j]) continue;
                    taken[j]=true; job[u.uid]=j;
                }
                if(due[u.uid]>w.tick || ((u.mission=="Capture" || u.mission=="Enter") && u.still<13)) continue;
                Pos q=derrick[target][job[u.uid]];
                const Unit* b=nullptr;
                for(auto& e:w.neutral) if(e.type=="CAOILD" && e.p==q) b=&e;
                for(auto& e:w.enemies) if(e.type=="CAOILD" && e.p==q) b=&e;
                if(b && w.act(u,"capture",b->id)) due[u.uid]=w.tick+12;
                else command(w,u,q,6);
            } else if(u.type=="DOG") {
                const Unit* best=nullptr;
                for(auto& e:w.enemies) if(e.inf() && remote(w,e) && (!best || dist(u.p,e.p)<dist(u.p,best->p))) best=&e;
                if(best && u.target!=best->id) w.attack(u,*best);
                else if(!best && dist(u.p,drop[target])>5) command(w,u,drop[target]);
            }
        }
    }
    bool run(World& w) {
        if(w.frame<1980 || unsigned(w.spawn)>=4) return false;
        if(target<0) target=(w.spawn%2==0?1:2);
        if(phase==Ready && (!w.count("NAYARD") && w.frame>4400)) return false;
        if(w.frame>11200) {capture(w);return false;}
        if(ordered<2 && w.count("CAOILD")>=2 && w.produce("SENGINEER")) ++ordered;
        if(!craft && w.count("NAYARD") && w.produce("SAPC")) ++craft;
        const Unit* u=w.own("SAPC");
        if(!u) return true;
        if(phase==Ready) {started=w.frame;phase=Loading;}
        if(phase==Loading) {
            auto barr=w.own("NAHAND");
            Pos dest=barr?barr->p+Pos{1,3}:w.home;
            bool sailing=u->occupants>=3 || (u->occupants>=2 && w.count("SENGINEER")==0 && w.frame-started>=320) ||
                         (u->occupants>0 && w.frame-started>1470);
            if(!sailing) {
                if(!u->occupants && dist(u->p,dest)>4 && w.frame-started<730) {command(w,*u,dest);return true;}
                for(auto& a:w.units) if((engineer(a.type) || a.type=="DOG") && w.tick>=due[a.uid] && !remote(w,a)) {
                    if(a.mission=="Enter" && a.still<8) continue;
                    if(w.board(a,*u)) due[a.uid]=w.tick+9;
                }
                return true;
            }
            phase=Sail; started=w.frame; due[u->uid]=0;
        }
        if(phase==Sail || phase==Unload) {
            if(u->occupants==0) phase=Patrol;
            else if(u->mission!="Unload") {
                if(remote(w,*u) && (w.cell(u->p).pass&1) && (dist(u->p,drop[target])<=4 || u->still>9 || w.frame-started>1780)) {
                    if(w.tick>lastUnload+8 && w.act(*u,"unload")) {phase=Unload;lastUnload=w.tick;}
                } else command(w,*u,drop[target]);
            }
        }
        capture(w);
        if(phase==Patrol && w.frame>7400 && dist(u->p,w.home)>25) command(w,*u,lerp(w.home,w.coast(),.78));
        return true;
    }
};
}
