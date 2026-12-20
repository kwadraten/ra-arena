#include "bot.hpp"

namespace citadel {
namespace {

template<class... Ts>
bool among(Text t,Ts... codes) { return ((t==codes)||...); }

enum class Class { Foot, Armor, Building, Air, Ship };
Class targetClass(const Object& u) {
    if (isBuilding(u)) return Class::Building;
    if (isAir(u)) return Class::Air;
    if (isShip(u)) return Class::Ship;
    return u.category=="infantry" ? Class::Foot : Class::Armor;
}

struct Gun {
    float foot=.7f, armor=1.f, structure=.9f, air=0.f, ship=.3f;
    float range=5.f;
    float against(Class c) const {
        if (c==Class::Foot) return foot;
        if (c==Class::Armor) return armor;
        if (c==Class::Building) return structure;
        if (c==Class::Air) return air;
        return ship;
    }
};

Gun weapon(const World& w,const Object& u) {
    const auto t=u.type;
    const bool deployed=w.memory(u).deployed || u.mode=="deployed";
    if (among(t,"ADOG","DOG")) return {2.7f,0,0,0,0,1.5f};
    if (t=="E1") return deployed ? Gun{1.9f,.35f,.58f,0,0,5} : Gun{1.25f,.2f,.42f,0,0,4};
    if (t=="GGI") return deployed ? Gun{.35f,2.15f,1.1f,2.15f,.75f,8} : Gun{1.1f,.3f,.32f,0,0,3.5f};
    if (t=="FV") return {.68f,.65f,.62f,2.0f,.5f,6};
    if (t=="SREF") return {1.5f,.91f,2.6f,0,.4f,10};
    if (t=="MGTK") return {1.5f,1.55f,.72f,0,.55f,7};
    if (t=="BFRT") return {1.6f,1.f,.6f,.4f,.4f,6};
    if (t=="ROBO") return {.56f,1.2f,1.1f,0,.35f,5};
    if (among(t,"GHOST","TANY")) return {3.f,0,0,0,.2f,6};
    if (t=="ORCA" || t=="BEAG") return {.82f,1.45f,1.65f,0,1.f,6};
    if (t=="JUMPJET") return {2.15f,.63f,.92f,0,.48f,5};
    if (t=="GTGCAN") return {1.65f,2.1f,1.38f,0,1.1f,15};
    if (t=="GAPILL") return {2.05f,.4f,.32f,0,0,5.5f};
    if (t=="NASAM") return {0,0,0,3.0f,0,12};
    if (t=="ATESLA") return {1.f,1.65f,1.f,0,.65f,7};
    return {};
}

float assetValue(const Object& e) {
    const Text t=e.type;
    if (isEngineer(t)) return 2.55f;
    if (isHarvester(t)) return 2.40f;
    if (isMcv(t)) return 3.9f;
    if (among(t,"YURIPR","MIND","YURI","YTNK","YAPSYT","DESO")) return 3.05f;
    if (among(t,"GTGCAN","TESLA","ATESLA","SREF","BFRT","APOC","DRED","BSUB")) return 2.85f;
    if (among(t,"V3","HTK","TTNK")) return t=="V3" ? 3.85f : 2.52f;
    if (isBuilding(e)) {
        if (t.ends_with("CNST") || among(t,"GAWEAT","NAMISL","NAIRON","YAPPET","YAGNTC","GACSPH")) return 4.1f;
        if (t.ends_with("WEAP") || t.ends_with("REFN") || t.ends_with("YARD")) return 2.9f;
        if (t.ends_with("POWR") || t=="NANRCT") return 2.45f;
        if (t=="CAOILD") return 1.8f;
        return 1.85f;
    }
    return isCombat(e) ? 1.85f : 1.f;
}

float eDistance(Cell a,Cell b) { return std::sqrt(float(d2(a,b))); }

const Action* actionFor(const World& w,const Object& u,Text kind) {
    const auto [a,z]=w.actorActions.equal_range(u.id);
    for (auto i=a;i!=z;++i) if (i->second->kind==kind) return i->second;
    return nullptr;
}

bool movingMission(const World& w,const Object& u,Cell desired,int age,int epsilon=4) {
    const auto& m=w.memory(u);
    return among(m.order,"march","move","attack_march","attack_move") && w.frame-m.issued<age &&
        w.frame-m.lastMoved<120 && dist(m.destination,desired)<=epsilon && dist(u.p,m.destination)>2;
}

bool isLandFight(const World& w) {
    return w.mode==Mode::Battle || w.mode==Mode::Meat;
}

const Object* nearestAnchor(const World& w,Cell p,int maxDist) {
    const Object* best=nullptr;
    int bd=1024;
    for (const auto& b : w.buildings) {
        if (b.type!="GAPILL" && b.type!="GTGCAN") continue;
        if (!b.p.valid() || !w.map.connected(p,b.p,Domain::Land)) continue;
        const int limit=maxDist>=0 ? maxDist : (b.type=="GTGCAN" ? 13 : 9);
        const int d=dist(p,b.p);
        if (d<=limit && d<bd) { bd=d; best=&b; }
    }
    return best;
}

Cell anchorPosition(const World& w,const Object& u,Cell anchor,Cell threat) {
    if (!anchor.valid()) return {};
    Cell best;
    float bs=-1e9f;
    for (int dy=-3;dy<=3;++dy) for (int dx=-3;dx<=3;++dx) {
        const int r2=dx*dx+dy*dy;
        if (r2<2 || r2>10) continue;
        const Cell q{anchor.x+dx,anchor.y+dy};
        if (!w.map.passable(q,Domain::Land) || w.map.blocked(q) ||
            !w.map.connected(anchor,q,Domain::Land)) continue;
        bool occupied=false;
        for (const auto& b : w.buildings) if (buildingDistance(q,b)==0) { occupied=true; break; }
        if (occupied) continue;
        float score=-.85f*dist(q,u.p)-.45f*float(r2)-.55f*w.threat(q,5);
        if (threat.valid()) score-=.16f*dist(q,threat);
        if (score>bs) { bs=score; best=q; }
    }
    return best;
}

Cell safeAdvance(const World& w,const Object& u,Cell dest) {
    if (!dest.valid()) return dest;
    const int d=dist(u.p,dest);
    if (d<=10) return dest;
    const Cell mid=between(u.p,dest,std::min(1.0,7.0/std::max(1,d)));
    if (!mid.valid() || w.threat(mid,6)<2.1f) return dest;
    Cell best=mid;
    float bestScore=w.threat(mid,6)+.28f*dist(mid,dest);
    const int dx=dest.x-u.p.x, dy=dest.y-u.p.y;
    const int len=std::max(1,std::abs(dx)+std::abs(dy));
    const int px=-dy*3/len, py=dx*3/len;
    if (px==0 && py==0) return dest;
    const int sides[2]={-1,1}, mags[2]={1,2};
    for (int side : sides) for (int mag : mags) {
        const Cell q{mid.x+side*px*mag,mid.y+side*py*mag};
        if (!q.valid() || !w.map.passable(q,Domain::Land) || w.map.blocked(q) ||
            !w.map.connected(u.p,q,Domain::Land)) continue;
        const float score=w.threat(q,6)+.28f*dist(q,dest)+.12f*dist(q,mid);
        if (score<bestScore-.35f) { bestScore=score; best=q; }
    }
    return best==mid ? dest : best;
}

bool walk(const World& w,Orders& o,const Object& u,Cell p,int priority,bool attack,int cooldown) {
    if (!p.valid() || p==u.p || movingMission(w,u,p,cooldown*3)) return false;
    if (w.memory(u).deployed && among(u.type,"E1","GGI")) {
        if (w.frame-w.memory(u).deployedAt<260 || dist(u.p,p)<4) return false;
        if (const auto* d=actionFor(w,u,"deploy")) return o.candidate(*d,priority+6,0,112);
    }
    return o.march(u,p,priority,attack,cooldown);
}

struct Posture {
    Cell goal, defense, bridgehead, gather, anchor, trail;
    bool push=false, sweep=false, defending=false, homeContested=false;
    float homeForce=0, force=0, goalHostile=0;
    int fighters=0;
};

Posture posture(const World& w) {
    Posture s;
    s.goal=w.enemyBaseKnown ? w.enemyBase : w.rally;
    s.defense=w.home;
    s.sweep=w.frame>14500;
    int soon=2000;
    float hostile=0, hostileTotal=0, nearHomeHostile=0;
    for (const auto& u : w.units) {
        if (!isCombat(u) || among(u.type,"ADOG","DOG") || domain(u)==Domain::Water ||
            (w.mode==Mode::Naval && among(u.type,"TANY","GHOST"))) continue;
        s.force+=strength(u);
        ++s.fighters;
        if (dist(w.home,u.p)<17) s.homeForce+=strength(u);
    }
    for (const auto& b : w.buildings) if (isCombat(b) && w.power>=0) s.homeForce+=strength(b)*.8f;
    const Object* chosen=nullptr;
    for (const auto& e : w.enemies) {
        const int d=dist(w.home,e.p);
        hostileTotal+=strength(e);
        if (isLandFight(w) && d<=14 && isCombat(e) && !isAir(e) && !isShip(e) &&
            domain(e)==Domain::Land) nearHomeHostile+=strength(e);
        if (isAir(e)) continue;
        if (d<=21 && (isCombat(e) || isEngineer(e.type)) &&
            (!isShip(e) || w.mode!=Mode::Naval) && w.map.connected(w.home,e.p,Domain::Land)) {
            const int t=d*6-(isEngineer(e.type)?30:0);
            if (t<soon) { s.defense=e.p; soon=t; }
        }
        if (w.enemyBaseKnown && dist(w.enemyBase,e.p)<=26) hostile+=strength(e);
        if (!w.enemyBaseKnown && (isHarvester(e.type) || (isBuilding(e) && (e.type!="CAOILD" || s.sweep)))) {
            if (!chosen || assetValue(e)>assetValue(*chosen)) chosen=&e;
        }
    }
    s.goalHostile=hostile;
    if (isLandFight(w) && w.home.valid()) {
        int best=1e9;
        for (const auto& b : w.buildings) {
            if (b.type!="GAPILL" && b.type!="GTGCAN") continue;
            if (!b.p.valid() || !w.map.connected(w.home,b.p,Domain::Land)) continue;
            const int score=2*dist(b.p,w.home)+(s.defense.valid()?dist(b.p,s.defense):0);
            if (score<best) { best=score; s.anchor=b.p; }
        }
    }
    if (chosen) s.goal=chosen->p;
    if (!chosen && !w.enemyBaseKnown && isLandFight(w) && w.state.enemyContact.valid() &&
        w.frame-w.state.contactSeen<8650 && dist(w.home,w.state.enemyContact)>=17) {
        s.trail=w.state.enemyContact;
        const int d=dist(w.home,s.trail);
        const auto guess=between(w.home,s.trail,1.0+24.0/std::max(12,d));
        s.goal=guess.valid()&&w.map.interior(guess)?guess:s.trail;
    }
    if (!s.goal.valid() && w.state.enemyContact.valid()) s.goal=w.state.enemyContact;
    s.homeContested=isLandFight(w) && nearHomeHostile>=1.05f && s.homeForce<nearHomeHostile*1.35f;
    s.defending=s.homeContested ||
        (soon<130 && w.landThreat>.8f && (s.force<7.5f || w.landThreat>s.homeForce*.68f)) ||
        (w.landThreat>=3.f && s.homeForce<2.f);
    if (w.home.valid() && s.goal.valid()) {
        const Object* mine=nullptr;
        for (const auto& u : w.units)
            if (isHarvester(u.type) && (!mine || dist(u.p,w.home)<dist(mine->p,w.home))) mine=&u;
        const int d=dist(w.home,s.goal);
        const Cell direction=between(w.home,s.goal,std::min(.65,9.0/std::max(d,1)));
        const Cell cover=mine && dist(w.home,mine->p)<20 ? between(direction,mine->p,.60) : direction;
        s.bridgehead=w.map.nearby(cover,Domain::Land,7,w.home);
        const double step=std::min({.50,23.0/std::max(1,d),std::max(0.,double(d-12)/std::max(1,d))});
        const Cell here=w.map.nearby(between(w.home,s.goal,step),Domain::Land,9,w.home);
        if (here.valid() && w.threat(here,10)<3.3f) s.gather=here;
    }
    if (!s.bridgehead.valid()) s.bridgehead=w.home;
    if (!s.gather.valid()) s.gather=s.bridgehead;
    if (isLandFight(w) && (s.defending || s.homeContested) && w.home.valid()) {
        const Cell cover=s.anchor.valid() ? s.anchor :
            (s.defense.valid() && dist(s.defense,w.home)<=24 ? between(w.home,s.defense,.55) : w.home);
        const Cell g=w.map.nearby(cover,Domain::Land,4,w.home);
        if (g.valid()) s.gather=g;
        if (s.anchor.valid()) {
            const Cell b=w.map.nearby(s.anchor,Domain::Land,4,w.home);
            if (b.valid()) s.bridgehead=b;
        }
    }

    float staged=0, pressing=0;
    int bodies=0;
    for (const auto& u : w.units) {
        if ((!isCombat(u) || isShip(u) || among(u.type,"ADOG","DOG")) ||
            (w.mode==Mode::Naval && domain(u)==Domain::Amphibious)) continue;
        const float force=strength(u);
        if (dist(u.p,s.gather)<=12) { staged+=force; ++bodies; }
        if (w.enemyBaseKnown && dist(u.p,s.goal)<=21) pressing+=force;
    }
    const float baseNeed=w.mode==Mode::Wealth ? 3.0f : w.mode==Mode::Meat ? 4.5f : 4.4f;
    const float need=w.enemyBaseKnown ? std::clamp(hostile*1.14f,baseNeed,11.0f) : baseNeed;
    const bool opening=w.enemyBaseKnown && hostile<1.0f && staged>=2.0f && w.frame>4200;
    const bool lateLand=isLandFight(w) && w.frame>14500 && s.force>=1.8f &&
        s.force>=1.35f*std::max(hostileTotal,.35f) && (chosen || w.enemyBaseKnown);
    const bool drive=(w.frame>84000 && s.force>=1.15f) || lateLand ||
        (s.sweep && (chosen || w.enemyBaseKnown) && s.force>=1.0f && hostileTotal<.85f);
    const bool search=isLandFight(w) && w.frame>12000 && !w.enemyBaseKnown && !chosen &&
        s.force>=3.f && hostileTotal<1.4f;
    if (!s.defending && ((staged>=need && bodies>=4) || opening || pressing>=std::max(3.2f,need*.72f) || drive || search))
        w.state.landPushUntil=w.frame+1550;
    if (w.mode==Mode::Battle && !s.defending && w.frame<22600 && s.force>=4.2f &&
        (!w.enemyBaseKnown || hostile<s.force*1.4f || s.force>=10.0f))
        w.state.landPushUntil=std::max(w.state.landPushUntil,w.frame+930);
    if (s.defending && w.landThreat>=2.8f) w.state.landPushUntil=std::min(w.state.landPushUntil,w.frame);
    s.push=!s.defending && w.frame<w.state.landPushUntil && s.force>=(drive?.8f:1.5f);
    if (w.mode==Mode::Naval && w.enemyBaseKnown && !w.map.connected(w.home,s.goal,Domain::Land)) s.push=false;
    return s;
}

struct Selection { const Action* action=nullptr; const Object* target=nullptr; float score=-1e9f; };

Selection selectTarget(const World& w,const Object& actor,Gun gun,const Posture& s,
                       const std::unordered_map<Text,float>& reserved,bool stationary) {
    Selection best;
    const bool foot=among(actor.type,"E1","GGI");
    const auto [first,last]=w.actorActions.equal_range(actor.id);
    for (auto it=first;it!=last;++it) {
        const auto* a=it->second;
        const bool forceShot=a->kind=="force_attack" && stationary && foot;
        if (a->kind!="attack" && !forceShot) continue;
        const Object* e=nullptr;
        if (!a->target.empty()) {
            e=w.object(a->target);
            if (forceShot && e) {
                bool enemy=false;
                for (const auto& n : w.enemies) if (&n==e) { enemy=true; break; }
                if (!enemy) e=nullptr;
            }
        } else if (forceShot && a->p.valid()) {
            for (const auto& n : w.enemies) if (n.p==a->p && !isAir(n)) { e=&n; break; }
        }
        if (!e || !e->p.valid()) continue;
        const Class cls=targetClass(*e);
        const float effectiveness=gun.against(cls);
        const float d=eDistance(actor.p,e->p);
        if (effectiveness<=0 || (actor.type=="GTGCAN" && d<2.95f)) continue;
        if (cls==Class::Ship && among(e->type,"BSUB","SUB","SQD","DLPH")) continue;
        if (stationary && d>gun.range+(foot?.55f:1.1f)) continue;
        const bool heli=cls==Class::Air;
        if (!stationary && !isAir(actor) && !heli && cls!=Class::Ship &&
            !w.map.connected(actor.p,e->p,domain(actor)) && d>gun.range+1.f) continue;
        if (actor.type=="GGI" && !w.memory(actor).deployed && cls==Class::Air) continue;
        if (!s.push && !stationary && d>gun.range+3.f && !isEngineer(e->type) &&
            (dist(e->p,w.home)>23 || !s.defending)) continue;
        if (s.defending && !stationary && !isAir(actor) && !isEngineer(e->type) &&
            d>gun.range+1.8f && dist(e->p,w.home)>8) continue;
        if (actor.type=="ORCA" && w.threat(e->p,8,Domain::Air)>=2.7f && e->hp>=55) continue;
        if (actor.type=="JUMPJET" && w.threat(e->p,7,Domain::Air)>=1.8f && d>4.7f) continue;
        float score=assetValue(*e)*18.f + effectiveness*15.f - d*(stationary?2.8f:2.9f);
        if (d<=gun.range+.2f) score+=53.f;
        else score-=(d-gun.range)*3.2f;
        if (isCombat(*e) && !isBuilding(*e) && d<gun.range+2.0f) score+=32.f;
        if (s.defending && dist(w.home,e->p)<16) score+=18.f;
        if (isEngineer(e->type) && dist(e->p,w.home)<14) score+=54.f;
        if (isEngineer(e->type) && dist(e->p,w.home)<8) score+=44.f;
        if (w.mode==Mode::Wealth && isEngineer(e->type) && (actor.type=="GHOST" || actor.type=="TANY" || actor.type=="JUMPJET")) {
            bool racing=false;
            for (const auto& n : w.neutrals) if (n.type=="CAOILD" && dist(e->p,n.p)<=8) { racing=true; break; }
            if (racing || (w.frame<5400 && dist(e->p,w.rally)<=23)) score+=90.f;
        }
        if (cls==Class::Air && gun.air>=1.2f) score+=25.f;
        if (e->type=="V3" && (actor.type=="JUMPJET" || actor.type=="MTNK") && w.threat(e->p,7,Domain::Air)<1.6f) score+=49.f;
        if (cls==Class::Building && actor.type=="SREF") score+=29.f;
        if (s.push && isHarvester(e->type) && w.threat(e->p,6)<1.5f) score+=21.f;
        if (!s.push && !stationary && cls==Class::Building && d>gun.range) score-=27.f;
        if (among(e->type,"MIND","YURIPR","YURI") && actor.category=="vehicle") score+=29.f;
        if (actor.type=="GTGCAN") {
            for (const auto& n : w.enemies)
                if (&n!=e && !isAir(n) && d2(n.p,e->p)<=5) score+=isCombat(n)?23.f:10.f;
            for (const auto& n : w.units) if (d2(n.p,e->p)<=5) score-=15.f;
        }
        score+=(100-e->hp)*.38f;
        auto booking=reserved.find(e->id);
        if (booking!=reserved.end()) {
            const float capacity=(.38f+e->hp/100.f)*(cls==Class::Building?5.5f:cls==Class::Foot?1.25f:2.4f);
            if (booking->second>=capacity) score-=std::min(72.f,27.f+booking->second*4.5f);
        }
        const auto& m=w.memory(actor);
        if (m.order=="attack" && m.targetType==e->type && dist(m.destination,e->p)<=2) score+=24.f;
        if (score>best.score) best={a,e,score};
    }
    return best;
}

Cell formation(const World& w,const Object& u,Cell goal,int radius) {
    if (!goal.valid()) return {};
    unsigned seed=static_cast<unsigned>(u.track+1)*0x9e3779b9u;
    seed^=seed>>16;
    const int width=w.units.size()>=24 ? 9 : 5;
    const int dx=int(seed%width)-width/2, dy=int((seed>>8)%width)-width/2;
    const Cell slot{goal.x+dx,goal.y+dy};
    const auto d=domain(u);
    const auto open=[&](Cell c) {
        if (!c.valid() || !w.map.passable(c,d) || w.map.blocked(c) || !w.map.connected(u.p,c,d)) return false;
        return d==Domain::Air || !w.map.occupied(c);
    };
    const auto first=w.map.nearby(slot,d,radius,u.p);
    if (open(first)) return first;
    Cell best;
    int score=1000000;
    for (int y=-4;y<=4;++y) for (int x=-4;x<=4;++x) {
        const Cell c{slot.x+x,slot.y+y};
        const int s=x*x+y*y+dist(c,u.p)/3;
        if (s<score && open(c)) { best=c; score=s; }
    }
    return best;
}

Cell safePosition(const World& w,const Object& u,Cell home) {
    Cell best;
    float value=-1e9f;
    for (int dx=-7;dx<=7;dx+=2) for (int dy=-7;dy<=7;dy+=2) {
        if (dx*dx+dy*dy<10) continue;
        const Cell q{u.p.x+dx,u.p.y+dy};
        if (!w.map.passable(q,domain(u)) || w.map.blocked(q) || !w.map.connected(u.p,q,domain(u))) continue;
        const float score=-5.3f*w.threat(q,7)-.31f*dist(home,q)-.22f*dist(u.p,q);
        if (score>value) { value=score; best=q; }
    }
    return best;
}

bool deployInf(const World& w,Orders& o,const Object& u,bool want,int priority) {
    if (!among(u.type,"GGI","E1") || want==w.memory(u).deployed) return false;
    const int hold=want ? 90 : 260;
    if (w.frame-w.memory(u).deployedAt<hold) return false;
    if (const auto* a=actionFor(w,u,"deploy")) return o.candidate(*a,priority,0,112);
    return false;
}

void scout(const World& w,Orders& o,const Object& u,const Posture& s,
           std::unordered_map<Text,float>& reserved) {
    const auto chosen=selectTarget(w,u,weapon(w,u),s,reserved,false);
    if (chosen.target && (isEngineer(chosen.target->type) || dist(u.p,chosen.target->p)<=7)) {
        if (o.candidate(*chosen.action,827,0,60)) reserved[chosen.target->id]+=1.8f;
        return;
    }
    const auto& m=w.memory(u);
    if (w.frame-m.issued<370 && w.frame-m.lastMoved<145 && m.destination.valid() && dist(u.p,m.destination)>3) return;
    Cell goal=s.goal;
    if (w.mode==Mode::Wealth && w.frame<6500) goal=w.rally;
    if (w.mode==Mode::Naval && !w.has("GAYARD") && w.state.portWater.valid()) {
        if (w.state.portApproach.valid() && w.map.connected(u.p,w.state.portApproach,Domain::Land) &&
            dist(u.p,w.state.portApproach)>4) {
            walk(w,o,u,w.state.portApproach,617,false,124);
            return;
        }
        goal=w.state.portWater;
    } else if (w.mode==Mode::Naval && !w.has("GAYARD") && w.home.valid() && w.frame>1990) {
        static constexpr std::array<Cell,4> fan{{{13,26},{26,-8},{-8,-26},{-25,14}}};
        const auto shift=fan[(w.frame/730)%fan.size()];
        const Cell head{w.home.x+shift.x,w.home.y+shift.y};
        if (head.valid()) goal=head;
    }
    if (w.mode==Mode::Naval && w.enemyBaseKnown && !w.map.connected(u.p,goal,Domain::Land)) goal=w.rally;
    Cell p;
    if ((w.mode==Mode::Battle || w.mode==Mode::Meat) && !w.enemyBaseKnown && w.frame>=1850) {
        if (!s.trail.valid() && w.frame>4200 && w.rally.valid() && w.home.valid()) {
            const Cell far{2*w.rally.x-w.home.x,2*w.rally.y-w.home.y};
            if (far.valid()) goal=far;
        }
        p=w.map.probe(u.p,goal,Domain::Land,m.destination, u.track+(w.frame/760)*7);
    }
    if (!p.valid()) p=w.map.explore(u.p,goal,Domain::Land,u.track);
    if (p.valid() && w.threat(p,7)<2.f) walk(w,o,u,p,610,false,140);
}

void guardEngineerRoute(const World& w,Orders& o,const Object& u,const Posture& s,
                        std::unordered_map<Text,float>& reserved) {
    const Object* engineer=nullptr;
    for (const auto& e : w.enemies) if (isEngineer(e.type) && dist(e.p,w.home)<=22 && w.map.connected(e.p,u.p,Domain::Land)) {
        if (!engineer || dist(e.p,w.home)<dist(engineer->p,w.home)) engineer=&e;
    }
    if (engineer) {
        if (o.attack(u,*engineer,917,68)) { reserved[engineer->id]+=2.1f; return; }
        if (w.memory(u).order=="attack" && w.memory(u).targetType==engineer->type && w.frame-w.memory(u).issued<104) return;
        const auto p=w.map.nearby(between(engineer->p,w.home,.34),Domain::Land,4,u.p);
        walk(w,o,u,p,879,true,74);
        return;
    }
    const Cell approach=between(w.home,s.defending?s.defense:s.bridgehead,.43);
    const auto p=w.map.nearby(approach,Domain::Land,5,u.p);
    if (dist(u.p,p)>3) walk(w,o,u,p,647,false,115);
}

bool interdictEngineer(const World& w,Orders& o,const Object& u,const Posture& s,
                       std::unordered_map<Text,float>& reserved) {
    (void)s;
    if (!isLandFight(w)) return false;
    const bool foot=among(u.type,"E1","GGI");
    const bool deployed=foot && w.memory(u).deployed;
    const Object* eng=nullptr;
    float best=-1e9f;
    for (const auto& e : w.enemies) {
        if (!isEngineer(e.type) || !e.p.valid()) continue;
        const int dh=dist(e.p,w.home);
        if (dh>22) continue;
        const int du=dist(u.p,e.p);
        const int reach=foot?12:17;
        if (du>reach || !w.map.connected(u.p,e.p,Domain::Land)) continue;
        if (dh>16 && du>8) continue;
        const float score=-1.5f*float(dh)-.7f*float(du);
        if (score>best) { best=score; eng=&e; }
    }
    if (!eng) return false;
    const float d=eDistance(u.p,eng->p);
    const auto booking=reserved.find(eng->id);
    const float booked=booking==reserved.end()?0.f:booking->second;
    const auto& um=w.memory(u);
    if (um.order=="attack" && um.targetType==eng->type && dist(um.destination,eng->p)<=3 &&
        w.frame-um.issued<48) return true;
    if (deployed) {
        if (d<=6.2f) return false;
        if (dist(eng->p,w.home)>10 || d>9.f) return false;
        if (w.frame-w.memory(u).deployedAt<260) return false;
        for (const auto& e : w.enemies)
            if (isCombat(e) && !isEngineer(e.type) && e.p!=eng->p && dist(e.p,u.p)<=7) return false;
    }
    if (booked>=2.4f && d>3.5f) return false;
    if (o.attack(u,*eng,856,72)) {
        reserved[eng->id]+=2.1f;
        return true;
    }
    if (deployed && (dist(eng->p,w.home)>9 || d>8.f)) return false;
    const Cell intercept=between(eng->p,w.home,.28);
    const Cell step=w.map.nearby(intercept,Domain::Land,3,u.p);
    if (!step.valid() || dist(u.p,step)<=1) {
        if (d<=2.2f && o.attack(u,*eng,856,60)) { reserved[eng->id]+=2.1f; return true; }
        return false;
    }
    if (walk(w,o,u,step,857,true,64)) { reserved[eng->id]+=1.2f; return true; }
    return false;
}

void commando(const World& w,Orders& o,const Object& u,const Posture& s,
              std::unordered_map<Text,float>& reserved) {
    const auto chosen=selectTarget(w,u,weapon(w,u),s,reserved,false);
    if (chosen.target && dist(u.p,chosen.target->p)<=6 &&
        (isEngineer(chosen.target->type) || w.threat(u.p,6)>0.f)) {
        if (o.candidate(*chosen.action,819,0,64)) reserved[chosen.target->id]+=2.3f;
        return;
    }
    if (w.mode==Mode::Wealth && w.frame<5650) {
        const Object* well=nullptr;
        float best=-1e9f;
        for (const auto& n : w.neutrals) {
            if (n.type!="CAOILD" || w.map.connected(w.home,n.p,Domain::Land)) continue;
            float score=-.45f*dist(u.p,n.p)-.7f*dist(w.rally,n.p)-1.5f*w.threat(n.p,7);
            for (const auto& e : w.enemies) if (isEngineer(e.type) && dist(e.p,n.p)<=8) score+=8.0f;
            if (score>best) { best=score; well=&n; }
        }
        if (well) {
            const auto watch=w.map.nearby(between(well->p,u.p,.12),Domain::Amphibious,5,u.p);
            if (watch.valid() && dist(watch,u.p)>3 && walk(w,o,u,watch,739,true,124)) return;
        }
    }
    if (u.can("plant_c4")) {
        const Object* b=nullptr;
        float value=-1e9f;
        for (const auto& e : w.enemies) {
            if (!isBuilding(e)) continue;
            const float v=22.f*assetValue(e)-eDistance(u.p,e.p)-13.f*w.threat(e.p,5);
            if (v>value) { value=v; b=&e; }
        }
        if (b && buildingDistance(u.p,*b)<=2 && (b->type.ends_with("YARD") || w.map.passable(u.p,Domain::Land))) {
            const auto& m=w.memory(u);
            if (m.order=="plant_c4" && dist(m.destination,b->p)<=1 && w.frame-m.issued<165) return;
            if (o.target(u,"plant_c4",*b,860,164)) return;
        }
        if (b && walk(w,o,u,approachBuilding(w,u,*b),683,false,100)) return;
    }
    const auto& m=w.memory(u);
    if (w.frame-m.issued<480 && w.frame-m.lastMoved<150 && dist(u.p,m.destination)>3) return;
    const bool wide=w.mode==Mode::Wealth && !w.enemyBaseKnown && w.frame>7300;
    auto p=w.map.probe(u.p,s.goal,Domain::Amphibious,m.destination,u.track+w.frame/860,wide);
    if (!p.valid()) p=w.map.explore(u.p,s.goal,Domain::Amphibious,u.track+(wide?w.frame/970:0));
    walk(w,o,u,p,590,false,122);
}

bool crush(const World& w,Orders& o,const Object& u) {
    if (u.type!="ROBO" || u.hp<40 || w.mode!=Mode::Naval) return false;
    std::array<const Object*,72> foot{};
    int n=0;
    float armor=0;
    for (const auto& e : w.enemies) {
        if (dist(u.p,e.p)>8) continue;
        if (e.category=="infantry" && !among(e.type,"GGI","BRUTE","YURI","DESO") && n<int(foot.size())) foot[n++]=&e;
        else if (e.category=="vehicle" && !isEngineer(e.type)) armor+=strength(e);
        else if (among(e.type,"GTGCAN","ATESLA","TESLA","YAPSYT")) armor+=1.6f;
    }
    if (n<3 || armor>=2.7f) return false;
    const auto& m=w.memory(u);
    if (m.order=="move" && w.frame-m.issued<75 && w.frame-m.lastMoved<60 && dist(u.p,m.destination)>1) return true;
    float best=2.7f;
    const Action* chosen=nullptr;
    const auto [first,last]=w.actorActions.equal_range(u.id);
    for (auto it=first;it!=last;++it) {
        const auto* a=it->second;
        if (a->kind!="move" || !w.map.passable(a->p,domain(u)) || w.map.blocked(a->p)) continue;
        const int x=a->p.x-u.p.x,y=a->p.y-u.p.y, length=x*x+y*y;
        if (length<9) continue;
        float score=-.17f*w.threat(a->p,5);
        for (int i=0;i<n;++i) {
            const int dx=foot[i]->p.x-u.p.x,dy=foot[i]->p.y-u.p.y;
            const int dot=dx*x+dy*y, cross=dx*y-dy*x;
            if (dot>=0 && dot<=length+2 && cross*cross<=length+4) score+=isEngineer(foot[i]->type)?2.4f:1.0f;
        }
        if (score>best) { best=score; chosen=a; }
    }
    return chosen && o.candidate(*chosen,852,0,60);
}

void fight(const World& w,Orders& o,const Object& u,const Posture& s,
           std::unordered_map<Text,float>& reserved,bool scoutSlot) {
    const auto t=u.type;
    if (among(t,"ADOG","DOG")) { scout(w,o,u,s,reserved); return; }
    if (among(t,"GHOST","TANY")) { commando(w,o,u,s,reserved); return; }
    const Gun gun=weapon(w,u);
    const bool turret=isBuilding(u);
    const bool foot=among(t,"GGI","E1"), plane=among(t,"ORCA","BEAG");
    const bool inCover=dist(u.p,w.home)<16;
    const bool land=isLandFight(w);
    const auto& mem=w.memory(u);
    if (crush(w,o,u)) return;
    const Object* anchor=(land && foot) ? nearestAnchor(w,u.p,-1) : nullptr;
    const bool anchored=anchor!=nullptr;
    if (land && !turret && !isAir(u) && !isShip(u) && interdictEngineer(w,o,u,s,reserved)) return;
    bool wantDeploy=false;
    int closeFoot=0;
    float nearEnemy=999.f, nearArmor=999.f, nearAir=999.f;
    if (foot) {
        for (const auto& e : w.enemies) {
            if (!isCombat(e) && !isEngineer(e.type)) continue;
            const float ed=eDistance(u.p,e.p);
            const Class cls=targetClass(e);
            if (t=="GGI") {
                if (cls==Class::Armor && !isBuilding(e)) nearArmor=std::min(nearArmor,ed);
                if (cls==Class::Air) nearAir=std::min(nearAir,ed);
                if (!isBuilding(e) && ed<=9.5f) nearEnemy=std::min(nearEnemy,ed);
                if ((cls==Class::Armor || cls==Class::Air || cls==Class::Ship) && ed<=7.8f) wantDeploy=true;
            } else {
                if (e.category=="infantry" && ed<=5.0f) ++closeFoot;
                if (!isBuilding(e) && !isAir(e) && !isShip(e) && ed<=7.5f) nearEnemy=std::min(nearEnemy,ed);
            }
        }
        if (t=="GGI") {
            if (mem.deployed) {
                wantDeploy = nearArmor<=8.8f || nearAir<=8.8f || (anchored && nearEnemy<=9.0f) ||
                    (s.defending && nearEnemy<=9.5f) || (land && nearEnemy<=8.5f) ||
                    w.frame-mem.deployedAt<180;
            } else {
                wantDeploy = wantDeploy || (land && (anchored || s.defending || inCover) && nearEnemy<=7.8f);
            }
        } else {
            if (mem.deployed) {
                wantDeploy = nearEnemy<=6.0f || (closeFoot>=2 && nearEnemy<=6.2f) ||
                    (land && anchored && nearEnemy<=6.2f) || (land && s.defending && nearEnemy<=6.4f) ||
                    w.frame-mem.deployedAt<200;
            } else {
                wantDeploy = (closeFoot>=2 && nearEnemy<=5.0f) ||
                    (land && (anchored || s.defending || (inCover && w.landThreat>0.9f)) && nearEnemy<=5.0f);
            }
        }
        if (wantDeploy && !mem.deployed && deployInf(w,o,u,true,842)) return;
    }

    const bool stationary=turret || (foot && mem.deployed);
    const auto chosen=selectTarget(w,u,gun,s,reserved,stationary);
    const auto* e=chosen.target;
    const float d=e ? eDistance(u.p,e->p) : 999.f;
    if (!turret && !isAir(u) && u.hp<=27 && (!e || e->hp>=37 || d>gun.range+.5f)) {
        const float threat=w.threat(u.p,7);
        const bool holdGround=land && (s.defending || (inCover && (anchored || s.defense.valid())));
        if (!holdGround && threat>1.4f && (!inCover || w.landThreat>3.7f)) {
            const auto escape=safePosition(w,u,s.bridgehead);
            if (escape.valid() && w.threat(escape,7)+.75f<threat && walk(w,o,u,escape,852,false,68)) return;
        }
    }
    if (e && (!foot || !mem.deployed || d<=gun.range+.55f)) {
        const bool close=d<=gun.range+1.f;
        const int priority=turret?790:close?808:isEngineer(e->type)?836:plane?765:742;
        const int cd=turret?120:(land && foot && mem.deployed?96:(plane?270:close?55:112));
        if (o.candidate(*chosen.action,priority,0,cd))
            reserved[e->id]+=gun.against(targetClass(*e));
        if (close || turret || plane || s.push || s.defending) return;
    }
    if (foot && mem.deployed && !e &&
        (land ? (nearEnemy<=gun.range+1.2f || wantDeploy || s.defending) : (wantDeploy || s.defending))) {
        const auto [first,last]=w.actorActions.equal_range(u.id);
        for (auto i=first;i!=last;++i) {
            const auto* a=i->second;
            if (a->kind!="force_attack") continue;
            const auto* n=w.object(a->target);
            if (n && std::any_of(w.enemies.begin(),w.enemies.end(),[&](const auto& x){return &x==n;}) &&
                gun.against(targetClass(*n))>.55f && eDistance(u.p,n->p)<=gun.range+1.f &&
                o.candidate(*a,780,0,96)) return;
            if (!n && a->p.valid() &&
                std::none_of(w.units.begin(),w.units.end(),[&](const auto& x){return x.p==a->p;}) &&
                std::any_of(w.enemies.begin(),w.enemies.end(),[&](const auto& x){return x.p==a->p && !isAir(x);}) &&
                eDistance(u.p,a->p)<=gun.range+1.f &&
                o.candidate(*a,773,0,96)) return;
        }
    }
    if (turret || plane) return;
    if (foot && mem.deployed && wantDeploy) return;
    if (t=="JUMPJET" && !s.defending && (w.mode==Mode::Wealth || scoutSlot) && (!w.enemyBaseKnown || s.sweep)) {
        if (!(w.frame-mem.issued<490 && w.frame-mem.lastMoved<145 && dist(u.p,mem.destination)>3)) {
            Cell goal=s.goal;
            const bool wide=w.mode==Mode::Wealth && !w.enemyBaseKnown && w.frame>6000;
            if (wide && w.rally.valid()) {
                static constexpr std::array<Cell,4> quadrant{{{23,22},{-22,23},{-23,-22},{22,-23}}};
                const auto offset=quadrant[(unsigned(u.track)+unsigned(w.frame/1400))&3];
                goal={w.rally.x+offset.x,w.rally.y+offset.y};
            }
            auto dest=w.map.probe(u.p,goal,Domain::Air,mem.destination,u.track+(w.frame/570)*11,wide);
            if (!dest.valid()) dest=w.map.explore(u.p,goal,Domain::Air,u.track+(wide?w.frame/1000:0));
            walk(w,o,u,dest,635,true,175);
        }
        return;
    }

    Cell destination;
    if (s.defending && s.defense.valid() && dist(s.defense,w.home)<=24 &&
        (inCover || dist(u.p,s.defense)<30)) {
        const int incoming=dist(w.home,s.defense);
        Cell line=between(w.home,s.defense,std::min(.68,10.0/std::max(1,incoming)));
        const Object* bestAnchor=nullptr;
        int bestAnchorDist=999;
        for (const auto& b : w.buildings) {
            if (b.type!="GAPILL" && b.type!="GTGCAN") continue;
            if (dist(b.p,s.defense)<=12 && dist(b.p,line)<=8) {
                const int ad=dist(b.p,line);
                if (ad<bestAnchorDist) { bestAnchorDist=ad; bestAnchor=&b; }
            }
        }
        if (foot && bestAnchor) {
            const Cell slot=anchorPosition(w,u,bestAnchor->p,s.defense);
            destination=slot.valid()?slot:formation(w,u,bestAnchor->p,4);
        } else {
            if (bestAnchor) line=between(line,bestAnchor->p,.65);
            destination=formation(w,u,line,6);
        }
    } else if (s.push && s.goal.valid()) {
        const bool decisive=s.goalHostile<1.05f || s.force>=6.5f;
        int friends=0;
        if (land && foot && !decisive && dist(u.p,w.home)<16) {
            for (const auto& n : w.units) {
                if (&n==&u || !isCombat(n) || isAir(n) || isShip(n) || domain(n)!=Domain::Land) continue;
                if (dist(n.p,u.p)<=8) { ++friends; if (friends>=2) break; }
            }
        }
        if (land && foot && !decisive && dist(u.p,w.home)<16 && friends<2) {
            if (s.anchor.valid()) {
                const Cell slot=anchorPosition(w,u,s.anchor,s.defense.valid()?s.defense:s.goal);
                destination=slot.valid()?slot:formation(w,u,s.anchor,4);
            } else {
                destination=formation(w,u,s.gather.valid()?s.gather:w.home,5);
            }
        } else {
            if (w.enemyBaseKnown || !w.enemies.empty()) {
                Cell goal=s.goal;
                if (t=="SREF" && dist(u.p,goal)>11) goal=between(goal,u.p,7.5/dist(u.p,goal));
                destination=formation(w,u,goal,t=="SREF"?7:11);
            }
            if (!destination.valid() || (!w.enemyBaseKnown && dist(u.p,destination)<9)) {
                if (land && s.trail.valid() && dist(u.p,s.trail)>11) {
                    const auto head=w.map.nearby(s.trail,domain(u),7,u.p);
                    if (head.valid()) destination=formation(w,u,head,6);
                }
                if (t=="ROBO" && w.mode==Mode::Naval) {
                    if (w.frame-mem.issued<440 && w.frame-mem.lastMoved<140 && dist(u.p,mem.destination)>3) return;
                    destination=w.map.probe(u.p,s.goal,Domain::Amphibious,mem.destination,u.track+(w.frame/650)*9);
                }
                if (land && s.sweep && !s.trail.valid() && !w.enemyBaseKnown && w.enemies.empty()) {
                    // Scout several routes rather than accumulating the entire
                    // army on the first frontier or a choke near our own base.
                    if (w.frame-mem.issued<600 && w.frame-mem.lastMoved<176 &&
                        dist(u.p,mem.destination)>4 && (mem.order=="march" || mem.order=="attack_march")) return;
                    const auto center=w.rally.valid()?w.rally:w.home;
                    static constexpr std::array<Cell,8> fan{{{31,0},{22,22},{0,31},{-22,22},{-31,0},{-22,-22},{0,-31},{22,-22}}};
                    const auto offset=fan[(unsigned(u.track)+unsigned(w.frame/1720))&7];
                    const Cell aim{center.x+offset.x,center.y+offset.y};
                    auto prospect=w.map.probe(u.p,aim,domain(u),mem.destination,u.track+(w.frame/1700)*7);
                    if (!prospect.valid()) prospect=w.map.explore(u.p,aim,domain(u),u.track+w.frame/1720);
                    if (prospect.valid()) destination=prospect;
                }
                if (!destination.valid()) destination=w.map.explore(u.p,s.goal,domain(u),u.track);
            }
            if (land && destination.valid()) destination=safeAdvance(w,u,destination);
        }
    } else if (scoutSlot && !w.enemyBaseKnown && w.frame>2550 && w.landThreat<1.1f) {
        destination=w.map.explore(u.p,s.goal,domain(u),u.track);
    } else if (s.gather.valid()) {
        destination=formation(w,u,s.gather,7);
        if (land && foot && (w.frame-mem.birth<1400 || dist(u.p,w.home)<14)) {
            if (s.anchor.valid()) {
                const Cell slot=anchorPosition(w,u,s.anchor,s.defense.valid()?s.defense:s.goal);
                if (slot.valid()) destination=slot;
            } else if (s.defending || w.landThreat>1.0f) {
                const Cell cover=s.defense.valid()?between(w.home,s.defense,.55):w.home;
                const Cell slot=formation(w,u,cover,4);
                if (slot.valid()) destination=slot;
            }
        }
        if (!w.enemyBaseKnown && dist(u.p,w.home)>20 && !s.defending) return;
    }

    if (destination.valid() && dist(u.p,destination)>=3) {
        if (foot && mem.deployed) {
            if (wantDeploy) return;
            if (land && anchored && dist(u.p,destination)<=6 && w.threat(u.p,8)<2.5f) return;
        }
        walk(w,o,u,destination,s.defending?715:s.push?651:566,true,s.push?116:144);
    } else if (foot && mem.deployed && !e && !wantDeploy &&
               (s.defending || s.push || w.threat(u.p,10)>0.9f)) {
        deployInf(w,o,u,false,714);
    }
}

} // namespace

void ground(const World& w,Orders& o) {
    const Posture s=posture(w);
    std::unordered_map<Text,float> reserved;
    const Object* guard=nullptr;
    int dogs=0;
    for (const auto& u : w.units) if (among(u.type,"ADOG","DOG")) {
        ++dogs;
        if (!guard || dist(u.p,w.home)<dist(guard->p,w.home)) guard=&u;
    }
    const bool closeEngineer=std::any_of(w.enemies.begin(),w.enemies.end(),[&](const Object& u){return isEngineer(u.type) && dist(u.p,w.home)<22;});
    if (dogs<2 && !closeEngineer) guard=nullptr;
    const bool hasScout=dogs>(guard?1:0);
    bool scouting=hasScout;
    bool airScout=false;
    Posture amphib=s;
    if (w.mode==Mode::Naval) {
        const int robots=w.count("ROBO");
        int front=0, armorRisk=0;
        for (const auto& u : w.units) front+=u.type=="ROBO" && dist(u.p,w.home)>=18;
        for (const auto& e : w.enemies) armorRisk+=e.type=="GGI" || e.type=="TESLA" || e.type=="GTGCAN" || e.type=="ATESLA";
        amphib.push=robots>=std::min(6,3+armorRisk/4) || front>=2 ||
            (robots>=2 && w.count("GHOST")+w.count("TANY")>=2) ||
            (w.frame>=15500 && s.goalHostile<1.05f && w.enemyBaseKnown);
        amphib.defending=false;
    }
    for (const auto& b : w.buildings) if (isCombat(b)) fight(w,o,b,s,reserved,false);
    const std::size_t limit=std::min<std::size_t>(126,w.units.size());
    const std::size_t start=limit<w.units.size()?static_cast<std::size_t>(w.tick)*83u%w.units.size():0;
    for (std::size_t i=0;i<limit;++i) {
        const auto& u=w.units[(start+i)%w.units.size()];
        if (!isCombat(u) || isShip(u) || (w.mode==Mode::Naval && among(u.type,"GHOST","TANY"))) continue;
        if (&u==guard) { guardEngineerRoute(w,o,u,s,reserved); continue; }
        bool scoutSlot=u.type=="JUMPJET" ? !airScout : !scouting && !isAir(u) && !w.memory(u).deployed;
        if (isLandFight(w) && among(u.type,"E1","GGI") &&
            (w.frame<5200 || dist(u.p,w.home)<12 || w.landThreat>0.8f)) scoutSlot=false;
        if (u.type=="JUMPJET") airScout=true;
        else if (scoutSlot) scouting=true;
        fight(w,o,u,w.mode==Mode::Naval && u.type=="ROBO" ? amphib : s,reserved,scoutSlot);
    }
}

} // namespace citadel
