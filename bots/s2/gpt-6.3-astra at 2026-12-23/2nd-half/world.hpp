#pragma once
#include "core.hpp"

namespace tide {
void World::terrain() {
    mapPresent=(*view)["exploredTerrain"].is_array();
    for(Pos p:samples) grid[p.key()].visible=false;
    samples.clear();
    for(const auto& row:(*view)["exploredTerrain"].array()) {
        Pos p=xy(row);
        for(char c:row["cells"].string()) {
            if(p.valid()) {
                auto& cell=grid[p.key()];
                cell.visible=c>='g' && c<='r';
                if(cell.visible) cell.kind=c-'g';
                else if(c>='0' && c<='9') cell.kind=c-'0';
                else if(c=='a' || c=='b') cell.kind=c-'a'+10;
            }
            ++p.x;
        }
    }
    for(const auto& r:(*view)["terrain"].array()) {
        Pos p=xy(r);
        if(!p.valid()) continue;
        samples.push_back(p);
        auto& c=grid[p.key()];
        c.kind=r["kind"].integer(-1); c.gems=r["gems"].boolean();
        c.visible=true; c.sampled=tick;
        c.ore=r["ore"].integer(-1); c.pass=r["passable"].integer(c.pass);
        c.height=r["height"].integer(c.height); c.bridge=r["bridgeDeck"].integer(c.bridge);
        c.blocked=r["obstructed"].boolean();
    }
}

void World::locate() {
    for(const auto& u:units) if(mcv(u.type)) home=u.p;
    if(!home.valid()) for(const auto& b:buildings) if(conyard(b.type)) home=b.p+Pos{1,1};
    if(!home.valid()) return;
    auto id=cache.info()["mode"]["id"].string();
    string name(cache.info()["map"]["name"].string());
    for(char& c:name) if(c>='a' && c<='z') c-='a'-'A';
    vector<int> opposite;
    if(id.ends_with("meatgrind") || name.find("EGYPT")!=string::npos) {
        mode=Meat; center={66,66};
        starts={{22,72},{41,91},{62,111},{72,22},{91,41},{111,61}};
        opposite={5,4,3,2,1,0};
    } else if(id.ends_with("navalwar") || name.find("TSUNAMI")!=string::npos) {
        mode=Naval; center={96,96};
        starts={{56,99},{100,58},{134,98},{106,141}};
        opposite={2,3,0,1};
    } else if(id.ends_with("megawealth") || name.find("10S4")!=string::npos) {
        mode=Mega; center={82,82};
        starts={{125,81},{84,40},{44,87},{80,124}};
        opposite={2,3,0,1};
    } else {
        mode=Battle; center={99,99};
        starts={{39,82},{88,34},{151,119},{87,157},{50,121},{119,152},{146,76},{120,83}};
        opposite={6,3,4,1,2,1,0,3};
    }
    spawn=0;
    for(int i=1;i<(int)starts.size();i++) if(d2(home,starts[i])<d2(home,starts[spawn])) spawn=i;
    foe=opposite[spawn]; goal=firstGuess=starts[foe];
}

// Starting cells are public search hypotheses. Only sightings determine targets.
void World::scout() {
    if(starts.empty()) return;
    const Unit* primary=nullptr;
    for(auto& e:enemies) {
        if(conyard(e.type) || mcv(e.type)) { primary=&e; break; }
        if(!e.building || shipyard(e.type) || e.type.starts_with("CA") || e.type.ends_with("WALL")) continue;
        // Oil outposts on the middle island are targets, but not evidence
        // that the opposing construction yard moved there.
        if(mode==Mega && d2(e.p,center)<26*26) continue;
        if(!primary || d2(e.p,firstGuess)<d2(primary->p,firstGuess)) primary=&e;
    }
    if(primary) {
        if(!found || conyard(primary->type) || mcv(primary->type)) {
            for(int i=0;i<(int)starts.size();i++) if(d2(primary->p,starts[i])<d2(primary->p,starts[foe])) foe=i;
        }
        found=true; goal=primary->p; return;
    }
    if(!found && seen(goal) && (mode==Battle || mode==Meat)) {
        int best=-100000;
        for(int i=0;i<(int)starts.size();i++) {
            if(i==spawn || seen(starts[i])) continue;
            int score=int(1.2*dist(home,starts[i])-dist(starts[i],firstGuess));
            if(score>best) { best=score; foe=i; goal=starts[i]; }
        }
    }
}

void World::update(const Value& v) {
    view=&v;
    tick=v["tick"].integer(); frame=v["frame"].integer();
    cash=v["economy"]["credits"].integer(); power=v["economy"]["powerOutput"].integer();
    drain=v["economy"]["powerDrain"].integer(); spare=power-drain;
    limit=clamp(int(v["maxOrdersPerStep"].integer(1)),1,128);
    orders.clear(); actors.clear(); lanes.clear(); superUsed=false;
    counts.clear(); hostiles.clear(); objects.clear(); offers.clear(); byActor.clear();
    actions.clear(); prod.clear();
    for(auto& p:v["players"].array()) if(!p["own"].boolean() && !p["country"].string().empty()) country=p["country"].string();
    auto prev=move(tracks); tracks.clear();
    auto load=[&](SV name,vector<Unit>& out,bool own,bool structure) {
        out.clear(); out.reserve(v[name].array().size());
        for(const auto& r:v[name].array()) {
            Unit u;
            u.raw=&r; u.p=xy(r); u.id=r["id"].string(); u.type=r["type"].string(); u.cat=r["category"].string();
            u.hp=r["health"].integer(100); u.mission=r["mission"].string(); u.target=r["target"].string();
            u.building=structure || u.cat=="building" || u.cat=="defense";
            u.dest={int(r["destinationX"].integer(-1)),int(r["destinationY"].integer(-1))};
            u.moving=r["moving"].boolean(); u.ready=r["weaponReady"].boolean(true);
            u.canFire=r["canFireAtTarget"].boolean(); u.range=r["targetInRange"].boolean();
            u.deployed=r["deployed"].boolean(); u.occupants=r["occupants"].integer(-1);
            u.cargo=r["cargo"].integer(-1); u.vet=r["veterancy"].integer();
            if(own) {
                counts[u.type]++;
                // An alias is at most a hint to physical continuity. Never replay an old order.
                string key(u.id);
                auto i=prev.find(key);
                if(i!=prev.end() && i->second.type==u.type && d2(i->second.p,u.p)<=(structure?0:100)) {
                    u.uid=i->second.uid; u.still=(i->second.p==u.p)?i->second.still+1:0;
                } else u.uid=++nextUid;
                tracks.emplace(move(key),Track{string(u.type),u.p,u.uid,u.still});
            } else if(name=="enemies") hostiles[u.type]++;
            out.push_back(u);
        }
        for(const Unit& u:out) objects[u.id]=&u;
    };
    load("units",units,true,false); load("buildings",buildings,true,true);
    load("enemies",enemies,false,false); load("neutralBuildings",neutral,false,true);
    actions.reserve(v["actions"].array().size());
    for(const auto& a:v["actions"].array()) {
        actions.push_back({a["id"].string(), a["kind"].string(), a["unit"].string(),a["type"].string(),
                           a["category"].string(), a["target"].string(), xy(a)});
        auto& last=actions.back();
        if(last.kind=="produce") offers[last.type]=&last;
        if(!last.unit.empty()) byActor[last.unit].push_back(&last);
    }
    for(const auto& q:v["production"].array())
        prod.push_back({q["category"].string(),q["type"].string(),q["state"].string(),int(q["progress"].integer()),int(q["queued"].integer())});
    terrain();
    if(spawn==-1) locate();
    scout();
}
}
