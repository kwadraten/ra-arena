#include "bot.hpp"

#include <memory>

namespace citadel {
namespace {

bool ready(const World& w, Text type) {
    for (const auto& item : w.view["superweapons"].array()) if (item["type"].string() == type) return true;
    return false;
}

float stormValue(const Object& o) {
    const Text t = o.type;
    if (!isBuilding(o)) return isHarvester(t) ? 1.3f : 0.9f + strength(o)*.6f;
    if (t == "NAMISL" || t == "YAPPET" || t == "GAWEAT" || t == "YAGNTC" || t == "NAIRON" || t == "GACSPH") return 5.2f;
    if (t.ends_with("CNST")) return 5.5f;
    if (t.ends_with("WEAP") || t.ends_with("YARD")) return 3.7f;
    if (t == "NAPOWR" || t == "NANRCT" || t == "GAPOWR" || t == "YAPOWR") return 3.6f;
    if (t.ends_with("REFN") || t == "GTGCAN") return 3.f;
    return t == "CAOILD" ? 1.f : 1.7f;
}

bool square(const Map& m, Cell c, bool onLand) {
    for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx) {
        const Cell q{c.x+dx,c.y+dy};
        if (m.kind(q) < 0 || (onLand && (!m.passable(q,Domain::Land) || m.blocked(q)))) return false;
    }
    return true;
}

bool chronoVehicle(const Object& u) {
    return u.category == "vehicle" && isCombat(u) && u.type != "MGTK" && u.type != "FV";
}

struct Superweapons {
    Cell chronoFrom, chronoTo;

    Cell landing(const World& w, Cell origin) const {
        Cell best;
        float value = -1e9f;
        int examined = 0;
        for (const auto& b : w.enemies) {
            if (!isBuilding(b) || b.type == "CAOILD" || dist(origin,b.p) < 25) continue;
            if (++examined > 32) break;
            for (int dy = -9; dy <= 9; dy+=3) for (int dx = -9; dx <= 9; dx+=3) {
                const Cell c{b.p.x+dx,b.p.y+dy};
                const int distance = dist(c,b.p);
                if (distance < 4 || !square(w.map,c,true)) continue;
                bool crowded = false;
                for (const auto* g : {&w.buildings,&w.enemies,&w.neutrals}) {
                    for (const auto& o : *g) if (isBuilding(o) && dist(o.p,c)<=3) { crowded = true; break; }
                    if (crowded) break;
                }
                if (crowded) continue;
                const float threat = w.threat(c,9);
                const float score = 2.3f*stormValue(b) - threat*3.2f - .40f*distance;
                if (score > value) { best = c; value = score; }
            }
        }
        return value > -1.0f ? best : Cell{};
    }

    void decide(const World& w, Orders& orders) {
        if (ready(w,"ChronoWarpSpecial")) {
            if (!chronoTo.valid() || !square(w.map,chronoTo,true) || w.threat(chronoTo,8)>5.0f)
                chronoTo = landing(w,chronoFrom);
            if (!chronoTo.valid()) chronoTo = chronoFrom;
            if (square(w.map,chronoTo,false) && orders.super("ChronoWarpSpecial",chronoTo,985)) return;
        }

        if (ready(w,"LightningStormSpecial")) {
            Cell best;
            float value = 0;
            int count = 0;
            for (const auto& target : w.enemies) {
                if (count >= 72 || (!isBuilding(target) && !isCombat(target))) continue;
                ++count;
                for (const Cell shift : std::array<Cell,5>{{{0,0},{2,0},{-2,0},{0,2},{0,-2}}}) {
                    const Cell c{target.p.x+shift.x,target.p.y+shift.y};
                    if (w.map.kind(c)<0) continue;
                    float score = 0;
                    for (const auto& e : w.enemies) {
                        const int ds = d2(c,e.p);
                        if (ds <= 49) score += stormValue(e)*(1.10f - ds/72.f);
                    }
                    for (const auto* list : {&w.units,&w.buildings}) for (const auto& o : *list) {
                        const int ds = d2(c,o.p);
                        if (ds <= 49) score -= stormValue(o)*(1.45f - ds/62.f);
                    }
                    if (score > value) { value = score; best = c; }
                }
            }
            if (value >= (w.frame > 80000 ? 1.4f : 3.8f) && orders.super("LightningStormSpecial",best,960)) return;
        }

        if (ready(w,"ChronoSphereSpecial") && w.enemyBaseKnown && w.units.size() >= 4 && !w.underAttack) {
            float bestValue = 0;
            Cell source;
            int n = 0;
            for (const auto& u : w.units) {
                if (!chronoVehicle(u) || dist(u.p,w.enemyBase)<27 || n++>=80) continue;
                if (!square(w.map,u.p,false)) continue;
                float value = 0;
                for (const auto& near : w.units) if (dist(u.p,near.p)<=1) {
                    if (chronoVehicle(near)) value += near.type == "SREF" ? 1.7f : 1.f;
                    if (isHarvester(near.type) || isMcv(near.type)) value -= 5.f;
                }
                if (value > bestValue) { bestValue = value; source = u.p; }
            }
            if (bestValue >= 3.0f) {
                const auto dest = landing(w,source);
                if (dest.valid() && orders.super("ChronoSphereSpecial",source,815)) {
                    chronoFrom = source;
                    chronoTo = dest;
                    return;
                }
            }
        }

        for (const Text type : {"ParaDropSpecial","AmerParaDropSpecial"}) if (ready(w,type)) {
            Cell c = w.map.nearby(w.enemyBase,Domain::Land,10);
            const Cell flank = w.map.nearby(between(w.home,w.enemyBase,.65),Domain::Land,12,w.home);
            if (!c.valid() || w.threat(c,9,Domain::Air) > 1.0f || w.threat(c,7) > 4.f) c = flank;
            if (!c.valid()) c = w.map.nearby(w.home,Domain::Land,8);
            if (c.valid() && orders.super(type,c,795)) return;
        }
    }
};

} // namespace
} // namespace citadel

int main() {
    ra_arena::MatchCache cache;
    auto state = std::make_unique<citadel::State>();
    citadel::Superweapons supers;
    return ra_arena::run([&](const ra_arena::Value& view) {
        const citadel::World world(view,cache,*state);
        citadel::Orders orders(world);
        citadel::base(world,orders);
        citadel::economy(world,orders);
        citadel::ground(world,orders);
        citadel::fleet(world,orders);
        supers.decide(world,orders);
        return orders.finish();
    }, {.name="Citadel",.version="2.0.0",.cache=&cache});
}
