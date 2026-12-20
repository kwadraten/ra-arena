#include "bot.hpp"

#include <limits>
#include <unordered_set>

namespace citadel {
namespace {

template<class... S>
bool oneOf(Text what, S... options) { return ((what == options) || ...); }

Cell readCell(const Value& v) {
    return {int(v["x"].integer(-1)), int(v["y"].integer(-1))};
}

int index(Cell p) { return p.y*Map::side+p.x; }

constexpr std::array<Cell,8> directions{{{1,0},{0,1},{-1,0},{0,-1},{1,1},{-1,1},{-1,-1},{1,-1}}};

bool pass(int k, Domain d) {
    if (k < 0) return false;
    if (d == Domain::Air) return true;
    if (d == Domain::Water) return k == 2;
    if (d == Domain::Amphibious && k == 2) return true;
    return k == 0 || k == 1 || (k >= 5 && k <= 11);
}

void collectObjects(const Value& list, std::vector<Object>& out) {
    out.reserve(list.array().size());
    for (const auto& o : list.array()) {
        out.push_back({o["id"].string(), o["type"].string(), o["category"].string(),
                       o["mode"].string(), o["owner"].string(), readCell(o),
                       int(o["health"].integer(100)), int(o["cargo"].integer(-1)),
                       int(o["occupants"].integer(-1)), int(o["capacity"].integer(-1)),
                       int(o["veterancy"].integer()), -1, &o});
    }
}

bool isCY(Text t) { return oneOf(t, "GACNST", "NACNST", "YACNST"); }
bool isPrimaryBase(Text t) {
    return isCY(t) || oneOf(t, "GAWEAP", "NAWEAP", "YAWEAP", "GAYARD", "NAYARD", "YAYARD",
                            "GAREFN", "NAREFN", "YAREFN", "GAPILE", "NAHAND", "YABRCK");
}
bool sameMovement(Text a, Text b) {
    return a == b || (oneOf(a,"march","move") && oneOf(b,"march","move")) ||
           (oneOf(a,"attack_move","attack_march") && oneOf(b,"attack_move","attack_march"));
}
bool isProduct(Text k) { return oneOf(k,"place","produce","cancel","hold","resume"); }
bool isMove(Text k) { return oneOf(k,"move","attack_move","march","attack_march"); }

} // namespace

bool Object::can(Text capability) const {
    if (!raw) return false;
    for (const auto& v : (*raw)["capabilities"].array()) if (v.string() == capability) return true;
    return false;
}

Map::Map() { kinds.fill(-1); }

void Map::update(const Value& view, int frame) {
    const auto& rows = view["exploredTerrain"];
    hasExplored = rows.is_array();
    visibility.fill(0);
    dynamic.fill(0);
    ore.clear();
    gems.clear();
    const auto& tiles = view["terrain"].array();
    ore.reserve(tiles.size()/8);
    bool changed = false;
    const auto learn = [&](Cell p, int k, bool sight) {
        const int i = index(p);
        visibility[i] = sight;
        if (kinds[i] == k) return;
        if (kinds[i] < 0) {
            ++known;
            minX = std::min(minX, p.x); minY = std::min(minY, p.y);
            maxX = std::max(maxX, p.x); maxY = std::max(maxY, p.y);
            minSum = std::min(minSum,p.x+p.y); maxSum = std::max(maxSum,p.x+p.y);
            minDiff = std::min(minDiff,p.x-p.y); maxDiff = std::max(maxDiff,p.x-p.y);
        }
        if (pass(kinds[i],Domain::Land) != pass(k,Domain::Land) ||
            pass(kinds[i],Domain::Water) != pass(k,Domain::Water)) changed = true;
        kinds[i] = static_cast<std::int8_t>(k);
    };

    for (const auto& row : rows.array()) {
        const int y = int(row["y"].integer(-1)), left = int(row["x"].integer(-1));
        if (!Cell{left,y}.valid()) continue;
        const auto chars = row["cells"].string();
        const int n = int(std::min<std::size_t>(chars.size(),side-left));
        for (int j = 0; j < n; ++j) {
            const auto c = ra_arena::decode_explored_cell(chars[j]);
            if (c.kind >= 0) learn({left+j,y}, c.kind, c.visible);
        }
    }
    for (const auto& t : tiles) {
        const Cell p = readCell(t);
        const int k = int(t["kind"].integer(-1));
        if (!p.valid() || k < 0 || k > 11) continue;
        learn(p, k, true);
        const auto object = t["object"].string(), overlay = t["overlay"].string();
        const bool obstacle = object.starts_with("TREE") || object.starts_with("ROCK") ||
            object.starts_with("TIBTRE") || overlay.starts_with("ROCK") ||
            oneOf(overlay,"GAWALL","NAWALL","GAFWLL","CAFNCB","CAFNCW","YAWALL");
        const bool bridge = overlay.find("BRIDGE") != Text::npos || overlay.starts_with("BRIDG");
        const bool gem = k == 5 && t["gems"].boolean();
        dynamic[index(p)] = 1 | (obstacle ? 2 : 0) | (bridge ? 8 : 0) | (gem ? 16 : 0);
        if (k == 5) {
            ore.push_back(p);
            if (gem) gems.push_back(p);
        }
    }
    if (!known || (!changed && frame%128 != 0) || (frame >= 64 && frame%64 != 0)) return;

    groundGroups.fill(0);
    waterGroups.fill(0);
    std::vector<int> queue;
    queue.reserve(known);
    const auto flood = [&](Domain kind, auto& groups) {
        std::uint16_t group = 0;
        for (int y = minY; y <= maxY; ++y) for (int x = minX; x <= maxX; ++x) {
            const int i = y*side+x;
            if (groups[i] || !passable({x,y},kind)) continue;
            if (group == 65535) return;
            ++group;
            queue.clear();
            queue.push_back(i);
            groups[i] = group;
            for (std::size_t j = 0; j < queue.size(); ++j) {
                const int px = queue[j]%side, py = queue[j]/side;
                for (const auto [dx,dy] : directions) {
                    const Cell q{px+dx,py+dy};
                    if (!q.valid() || groups[index(q)] || !passable(q,kind)) continue;
                    if (dx && dy && !passable({px+dx,py},kind) && !passable({px,py+dy},kind)) continue;
                    groups[index(q)] = group;
                    queue.push_back(index(q));
                }
            }
        }
    };
    flood(Domain::Land,groundGroups);
    flood(Domain::Water,waterGroups);
    frontier.clear();
    for (int y = minY; y <= maxY; y += 4) for (int x = minX; x <= maxX; x += 4) {
        const Cell c{x,y};
        if (kind(c) < 0 || blocked(c)) continue;
        int gaps = 0;
        for (const auto [dx,dy] : directions) {
            const Cell q{x+6*dx,y+6*dy};
            gaps += (interior(q) && kind(q) < 0);
        }
        if (gaps >= 2) frontier.push_back(c);
    }
}

bool Map::passable(Cell p, Domain d) const {
    if (!p.valid()) return false;
    if (d == Domain::Land && (dynamic[index(p)] & 8)) return true;
    return pass(kind(p),d);
}

bool Map::contains(Cell p) const {
    if (!p.valid()) return false;
    if (kind(p) >= 0) return true;
    if (centralOrders && hasExplored) {
        const int c=(width+height)/2;
        if (std::abs(p.x-c)+std::abs(p.y-c)<=std::min(width,height)/2-7) return true;
    }
    // Both axes of the isometric playable rectangle must have been bounded
    // by actual observations. Interior fog may still be strategically useful.
    return p.x+p.y > minSum && p.x+p.y < maxSum && p.x-p.y > minDiff && p.x-p.y < maxDiff;
}

bool Map::interior(Cell p) const {
    if (!p.valid()) return false;
    if (kind(p) >= 0 || width <= 32 || height <= 32) return true;
    const int sum = p.x+p.y;
    return sum >= width+8 && sum <= width+2*height-12 && std::abs(p.x-p.y) <= width-7;
}

int Map::component(Cell p, Domain d, int snap) const {
    if (!p.valid() || d == Domain::Amphibious || d == Domain::Air) return 0;
    const auto& groups = d == Domain::Water ? waterGroups : groundGroups;
    if (auto id = groups[index(p)]) return id;
    int id = 0, best = 100;
    for (int dx = -snap; dx <= snap; ++dx) for (int dy = -snap; dy <= snap; ++dy) {
        const Cell q{p.x+dx,p.y+dy};
        const int ds = dx*dx+dy*dy;
        if (q.valid() && ds < best && groups[index(q)]) { id = groups[index(q)]; best = ds; }
    }
    return id;
}

bool Map::connected(Cell a, Cell b, Domain d) const {
    if (d == Domain::Air || d == Domain::Amphibious) return true;
    const int left = component(a,d), right = component(b,d);
    return !left || !right || left == right;
}

Cell Map::nearby(Cell desired, Domain d, int radius, Cell from) const {
    if (!desired.valid()) return {};
    const int origin = component(from,d);
    const int range = std::clamp(radius,0,36);
    Cell best;
    int score = std::numeric_limits<int>::min();
    for (int dx = -range; dx <= range; ++dx) for (int dy = -range; dy <= range; ++dy) {
        const Cell q{desired.x+dx, desired.y+dy};
        if (!passable(q,d) || (d != Domain::Air && blocked(q))) continue;
        const int g = component(q,d,0);
        if (origin && g && g != origin) continue;
        const int s = -8*(dx*dx+dy*dy) - (from.valid() ? dist(q,from) : 0) + (visible(q) ? 3 : 0);
        if (s > score) { best = q; score = s; }
    }
    return best;
}

Cell Map::explore(Cell from, Cell goal, Domain d, int salt) const {
    if (!from.valid() || !known) return {};
    const int group = component(from,d);
    const int phaseX = (salt & 1), phaseY = ((salt >> 1) & 1);
    const int step = 2;
    Cell best;
    int bestFrontier = 0;
    int bestScore = std::numeric_limits<int>::min();
    const int r = d == Domain::Water || d == Domain::Air ? 26 : 22;
    for (int y = std::max(minY, from.y-r)+phaseY; y <= std::min(maxY,from.y+r); y+=step) {
        for (int x = std::max(minX, from.x-r)+phaseX; x <= std::min(maxX,from.x+r); x+=step) {
            const Cell q{x,y};
            const int ds = dist(from,q);
            if (ds < 6 || !passable(q,d) || blocked(q)) continue;
            const int g = component(q,d,0);
            if (group && g && g != group) continue;
            int frontier = 0;
            for (auto [dx,dy] : directions) {
                const Cell near{x+3*dx,y+3*dy}, far{x+7*dx,y+7*dy};
                if (interior(near) && kind(near) < 0) frontier += 3;
                else if (interior(far) && kind(far) < 0) ++frontier;
            }
            const int towards = goal.valid() ? dist(from,goal)-dist(q,goal) : 0;
            const auto jitter = (static_cast<unsigned>(x*7879+y*12049) ^ (static_cast<unsigned>(salt)*13033u)) % 11;
            int s = frontier*8 + 4*towards - ds + static_cast<int>(jitter);
            if (ds < 8) s -= 12;
            if (s > bestScore) { bestScore = s; best = q; bestFrontier = frontier; }
        }
    }
    if (bestFrontier < 3) {
        for (const Cell q : frontier) {
            const int ds = dist(from,q);
            if (ds < 8 || !passable(q,d) || blocked(q)) continue;
            const int g = component(q,d,0);
            if (group && g && g != group) continue;
            const int towards = goal.valid() ? std::clamp(dist(from,goal)-dist(q,goal),-24,24) : 0;
            const int s = 90 + 2*towards - ds/2 + ((q.x*97+q.y*137+(salt&255))%13);
            if (s > bestScore) { bestScore = s; best = q; }
        }
    }
    return best;
}

Cell Map::probe(Cell from, Cell goal, Domain d, Cell previous, int salt, bool wide) const {
    if (!centralOrders || !hasExplored || !from.valid()) return {};
    const int c=(width+height)/2, r=std::min(width,height)/2-7;
    if (!goal.valid()) goal={c,c};
    const int spacing=wide?5:6;
    const unsigned bucket=static_cast<unsigned>(salt);
    const int offsetX=int(bucket%5), offsetY=int((bucket/5)%5);
    const int left=wide?std::min(c-r,minX):c-r, right=wide?std::max(c+r,maxX):c+r;
    const int top=wide?std::min(c-r,minY):c-r, bottom=wide?std::max(c+r,maxY):c+r;
    float best=-1e9f;
    Cell target;
    for (int y=top+offsetY;y<=bottom;y+=spacing) for (int x=left+offsetX;x<=right;x+=spacing) {
        const Cell p{x,y};
        if ((wide ? !contains(p) : std::abs(x-c)+std::abs(y-c)>r) || kind(p)>=0 ||
            dist(from,p)<11 || dist(previous,p)<7) continue;
        int good=0, incompatible=0;
        for (auto [dx,dy] : directions) {
            const Cell q{x+4*dx,y+4*dy};
            if (kind(q)<0) ++good;
            else if (!passable(q,d)) ++incompatible;
        }
        const float score=good*1.65f-incompatible*4.f - (wide?.37f:.7f)*dist(goal,p)-.23f*dist(from,p) +
            float((static_cast<unsigned>(x*2089+y*5963)^(bucket*2911u))%31)*.42f;
        if (score>best) { best=score; target=p; }
    }
    return best>(wide?-44.f:-38.f) ? target : Cell{};
}

void State::bind(std::vector<Object>& units, std::vector<Object>& buildings, int frame) {
    // Short-lived, geometry-based mission tracking. Wire aliases are never stored.
    constexpr int shift = 3, side = 512 >> shift;
    std::array<int,side*side> heads;
    heads.fill(-1);
    std::vector<int> next(tracks.size(),-1), empty;
    const auto bucket = [&](Cell p) { return (p.y>>shift)*side + (p.x>>shift); };
    for (int j = int(tracks.size())-1; j >= 0; --j) {
        const auto& t = tracks[j];
        if (frame-t.seen > 80 || !t.mem.position.valid()) {
            empty.push_back(j);
            continue;
        }
        const int b = bucket(t.mem.position);
        next[j] = heads[b];
        heads[b] = j;
    }
    const auto adopt = [&](Object& o, int j) {
        auto& t = tracks[j];
        if (t.mem.position != o.p) { t.mem.lastMoved = frame; t.mem.deployed = false; }
        if (o.mode == "deployed") t.mem.deployed = true;
        if (o.hp < t.mem.hp) t.mem.lastHurt = frame;
        t.mem.hp = o.hp;
        if (o.cargo>=0 && o.cargo!=t.mem.cargo) t.mem.lastLoaded=frame;
        t.mem.cargo=o.cargo;
        t.mem.position = o.p;
        t.seen = frame;
        o.track = j;
    };
    const auto match = [&](Object& o, int reach) {
        if (o.track >= 0 || !o.p.valid()) return;
        const int minbx = std::max(0,o.p.x-reach)>>shift, maxbx = std::min(511,o.p.x+reach)>>shift;
        const int minby = std::max(0,o.p.y-reach)>>shift, maxby = std::min(511,o.p.y+reach)>>shift;
        int best = -1, value = 10000;
        for (int by = minby; by <= maxby; ++by) for (int bx = minbx; bx <= maxbx; ++bx) {
            int inspected = 0;
            for (int j = heads[by*side+bx]; j >= 0 && inspected++ < 135; j = next[j]) {
                const auto& t = tracks[j];
                if (t.seen == frame || t.type != o.type || dist(t.mem.position,o.p) > reach) continue;
                const int elapsed = frame-t.seen;
                const int score = 16*d2(o.p,t.mem.position) + elapsed/8 +
                    (t.mem.destination.valid() && dist(o.p,t.mem.destination)<dist(t.mem.position,t.mem.destination) ? -3 : 0);
                if (score < value) { best = j; value = score; }
            }
        }
        if (best >= 0) adopt(o,best);
    };
    for (auto& o : buildings) match(o,0);
    for (auto& o : units) match(o,0);
    for (auto& o : units) match(o,isAir(o) ? 10 : 5);
    const auto birth = [&](Object& o) {
        if (o.track >= 0 || !o.p.valid()) return;
        Track t;
        t.type = o.type;
        t.mem.position = o.p;
        t.mem.hp = o.hp;
        t.mem.cargo = o.cargo;
        t.mem.deployed = o.mode == "deployed";
        t.mem.birth = t.mem.lastMoved = t.seen = frame;
        if (!empty.empty()) {
            o.track = empty.back();
            empty.pop_back();
            tracks[o.track] = std::move(t);
        } else {
            o.track = int(tracks.size());
            tracks.push_back(std::move(t));
        }
    };
    for (auto& o : buildings) birth(o);
    for (auto& o : units) birth(o);
}

World::World(const Value& v, const MatchCache& cache, State& s)
    : view(v), rules(cache), state(s), map(s.map) {
    frame = int(v["frame"].integer()); tick = int(v["tick"].integer());
    maxOrders = std::clamp(int(v["maxOrdersPerStep"].integer(1)),0,128);
    credits = int(v["economy"]["credits"].integer());
    powerOutput = int(v["economy"]["powerOutput"].integer());
    powerDrain = int(v["economy"]["powerDrain"].integer());
    power = powerOutput-powerDrain;
    const auto modeName = cache.info()["mode"]["id"].string();
    const auto mapName = cache.info()["map"]["name"].string();
    if (modeName == "meatgrind" || (modeName.empty() && mapName == "TOUROFEGYPT.MAP")) mode = Mode::Meat;
    if (modeName == "navalwar" || (modeName.empty() && oneOf(mapName,"XTsunami.MAP","XTSUNAMI.MAP"))) mode = Mode::Naval;
    if (modeName == "megawealth" || (modeName.empty() && mapName == "XMP10S4.MAP")) mode = Mode::Wealth;
    superweapons = cache.options()["superWeapons"].boolean(true);
    rally = {int(v["rally"][std::size_t(0)].integer(-1)), int(v["rally"][std::size_t(1)].integer(-1))};
    const auto& mapInfo = cache.info()["map"];
    const int width = int(mapInfo["width"].integer()), height = int(mapInfo["height"].integer());
    if (mapInfo["coordinates"].string() == "rx-ry" && width > 32 && height > 32) {
        state.map.width = width;
        state.map.height = height;
        state.map.centralOrders = oneOf(mapName,"XMP32S8.MAP","TOUROFEGYPT.MAP","TourOfEgypt.MAP",
                                       "XTsunami.MAP","XTSUNAMI.MAP","XMP10S4.MAP");
        const Cell center{(width+height)/2,(width+height)/2};
        // An unconfigured host rally can be far out toward one corner on the
        // smaller maps. Use the center of the published isometric dimensions.
        if (center.valid() && (!rally.valid() || dist(rally,center) > 12)) rally = center;
    }

    collectObjects(v["units"], units); collectObjects(v["buildings"], buildings);
    collectObjects(v["enemies"], enemies); collectObjects(v["neutralBuildings"], neutrals);
    state.bind(units,buildings,frame);
    state.map.update(v,frame);
    for (const auto* row : {&buildings,&enemies,&neutrals}) for (const auto& b : *row) {
        if (!isBuilding(b) || !b.p.valid()) continue;
        const Cell size=footprint(b.type);
        for (int iy=0;iy<size.y;++iy) for (int ix=0;ix<size.x;++ix) {
            const Cell p{b.p.x+ix,b.p.y+iy};
            if (p.valid()) state.map.dynamic[index(p)]|=32;
        }
    }
    byId.reserve(units.size()+buildings.size()+enemies.size()+neutrals.size());
    for (const auto* list : {&units,&buildings,&enemies,&neutrals})
        for (const auto& o : *list) if (!o.id.empty()) byId.emplace(o.id,&o);

    actions.reserve(v["actions"].array().size());
    for (const auto& a : v["actions"].array()) {
        actions.push_back({a["id"].string(), a["kind"].string(), a["type"].string(), a["category"].string(),
                           a["unit"].string(), a["target"].string(), readCell(a)});
    }
    actorActions.reserve(actions.size());
    for (const auto& a : actions) {
        if (!a.actor.empty()) actorActions.emplace(a.actor,&a);
        if (a.kind == "produce") offers.try_emplace(a.type,&a);
    }
    for (const auto& u : units) if (u.track>=0 && oneOf(u.type,"E1","GGI")) {
        auto& mem=state.tracks[u.track].mem;
        if (frame-mem.deployedAt<64 || u.mode=="deployed") continue;
        bool mobile=false, toggle=false, gun=false;
        const auto [first,last]=actorActions.equal_range(u.id);
        for (auto i=first;i!=last;++i) {
            const auto k=i->second->kind;
            mobile|=oneOf(k,"move","attack_move");
            toggle|=k=="deploy";
            gun|=k=="force_attack" || k=="attack";
        }
        if (mobile) mem.deployed=false;
        else if (toggle && gun) mem.deployed=true;
    }
    for (const auto& p : v["production"].array()) {
        production.push_back({p["type"].string(),p["category"].string(),p["state"].string(),
                              int(p["progress"].integer()),int(p["queued"].integer())});
    }
    for (const auto& pl : v["players"].array()) {
        if (!pl["own"].boolean() && !pl["defeated"].boolean()) {
            enemyCountry = pl["country"].string();
            break;
        }
    }

    const Object* yard = nullptr;
    for (const auto& b : buildings)
        if (isCY(b.type) && (!yard || dist(state.home,b.p) < dist(state.home,yard->p))) yard = &b;
    if (yard) state.home = yard->p;
    if (!state.home.valid()) for (const auto& u : units) if (isMcv(u.type)) { state.home = u.p; break; }
    if (!state.home.valid() && !buildings.empty()) state.home = buildings.front().p;
    if (!state.home.valid() && !units.empty()) state.home = units.front().p;
    home = state.home.valid() ? state.home : rally;

    const Object* bestBase = nullptr;
    int bestBaseScore = -10000;
    int contactDistance = 1024;
    landThreat = airThreat = navalThreat = 0;
    danger.reserve(enemies.size());
    for (const auto& e : enemies) {
        const Danger threat{e.p,strength(e,Domain::Land),strength(e,Domain::Water),strength(e,Domain::Air)};
        danger.push_back(threat);
        if (isPrimaryBase(e.type) || isMcv(e.type)) {
            const int score = (isCY(e.type) ? 1000 : isMcv(e.type) ? 700 : 500) - dist(home,e.p);
            if (score > bestBaseScore) { bestBase = &e; bestBaseScore = score; }
        } else if (frame>=14500 && isBuilding(e)) {
            const int score=(e.type=="CAOILD"?58:e.type.ends_with("POWR")?192:115)-dist(home,e.p)/2;
            if (score>bestBaseScore) { bestBase=&e; bestBaseScore=score; }
        }
        const int d = dist(home,e.p);
        const bool groundStrategy = mode==Mode::Battle || mode==Mode::Meat;
        const bool contact = groundStrategy ? isCombat(e) && !isAir(e) && !isBuilding(e) &&
            e.type!="DOG" && e.type!="ADOG" : !isBuilding(e) && !isAir(e) && (isShip(e) || isCombat(e));
        if (d >= (groundStrategy?19:22) && d < contactDistance && e.p.valid() && contact) {
            state.enemyContact = e.p;
            state.contactSeen = frame;
            contactDistance = d;
        }
        if (d <= 19) {
            if (isAir(e)) airThreat += std::max(.3f,threat.land);
            else if (isShip(e)) navalThreat += std::max(.35f,threat.water);
            else if (!isBuilding(e) || d <= 12) landThreat += threat.land * (d <= 10 ? 1.25f : 1.f);
            if (isEngineer(e.type) && d <= 8) landThreat += 1.1f;
        }
    }
    if (bestBase) { state.enemyBase = bestBase->p; state.enemySeen = frame; }
    else if (frame-state.enemySeen > 160 && map.visible(state.enemyBase) && map.sampled(state.enemyBase)) state.enemyBase = {};
    enemyBaseKnown = state.enemyBase.valid() && frame-state.enemySeen <= 6400;
    enemyBase = enemyBaseKnown ? state.enemyBase : (rally.valid() ? rally : state.enemyContact);
    underAttack = landThreat >= 1.2f || airThreat >= 0.8f || navalThreat >= 1.5f;
    for (const auto& b : buildings)
        if (b.hp < 65 && frame-memory(b).lastHurt < 144 && dist(home,b.p) <= 18 && isPrimaryBase(b.type)) underAttack = true;
}

const Object* World::object(Text id) const {
    const auto it = byId.find(id);
    return it == byId.end() ? nullptr : it->second;
}
const Action* World::offer(Text type) const {
    const auto it = offers.find(type);
    return it == offers.end() ? nullptr : it->second;
}
const Production* World::lane(Text category) const {
    const Production* result = nullptr;
    for (const auto& p : production) {
        if (p.category != category) continue;
        if (p.state != "queued") return &p;
        result = &p;
    }
    return result;
}
const Memory& World::memory(const Object& o) const {
    static const Memory none;
    return o.track >= 0 && o.track < int(state.tracks.size()) ? state.tracks[o.track].mem : none;
}
int World::count(Text type) const {
    int n = 0;
    for (const auto* g : {&buildings,&units}) for (const auto& o : *g) n += (o.type == type);
    return n;
}
int World::enemyCount(Text type) const {
    return int(std::count_if(enemies.begin(),enemies.end(),[&](const auto& o) { return o.type == type; }));
}
int World::queued(Text type) const {
    int n = 0;
    for (const auto& p : production) if (p.type == type) n += std::max(0,p.queued)+(p.state!="queued");
    return n;
}
int World::price(Text type) const {
    if (const auto* rule = rules.type(type); rule && (*rule)["price"].integer(-1) >= 0)
        return int((*rule)["price"].integer());
    static constexpr std::pair<Text,int> prices[] = {
        {"GAPOWR",800},{"GAREFN",2000},{"GAPILE",500},{"GAWEAP",2000},{"GAAIRC",1000},{"GAYARD",1000},
        {"GATECH",2000},{"GTGCAN",2000},{"GAPILL",500},{"NASAM",1000},{"ATESLA",1500},{"GADEPT",800},
        {"GAOREP",2500},{"GACSPH",2500},{"GAWEAT",5000},{"GAROBO",600},{"GASPYSAT",1500},{"GAGAP",1000},
        {"ENGINEER",500},{"ADOG",200},{"E1",200},{"GGI",400},{"GHOST",1000},{"TANY",1500},{"SPY",1000},
        {"CLEG",1500},{"JUMPJET",600},{"MTNK",700},{"MGTK",1000},{"SREF",1200},{"BFRT",2000},{"FV",600},
        {"AMCV",3000},{"CMIN",1400},{"ROBO",600},{"DEST",1000},{"DLPH",500},{"AEGIS",1200},{"CARRIER",2000},
        {"LCRF",900},{"ORCA",1200},{"SHAD",1000}
    };
    for (auto [code,p] : prices) if (type == code) return p;
    return 1000;
}

float World::threat(Cell p, int radius, Domain target) const {
    if (!p.valid()) return 0;
    float value = 0;
    const float falloff=.45f/std::max(1,radius);
    for (const auto& e : danger) {
        const int d = dist(p,e.p);
        if (d <= radius) value += (target==Domain::Air?e.air:target==Domain::Water?e.water:e.land)*(1.2f-falloff*d);
    }
    return value;
}

bool isMcv(Text t) { return oneOf(t,"AMCV","SMCV","PCV"); }
bool isHarvester(Text t) { return oneOf(t,"CMIN","HARV","SMIN"); }
bool isEngineer(Text t) { return oneOf(t,"ENGINEER","SENGINEER","YENGINEER"); }
bool isBuilding(const Object& o) {
    return oneOf(o.category,"building","defense","structure") || isPrimaryBase(o.type) ||
           (o.type.starts_with("CA") && o.type != "CARRIER");
}
bool isAir(const Object& o) {
    return oneOf(o.category,"aircraft","air") ||
        oneOf(o.type,"ORCA","BEAG","JUMPJET","ZEP","DISK","SHAD","SCHP","SPYP","BPLN","HORNET","ASW","CMISL","DMISL");
}
bool isShip(const Object& o) {
    return o.category == "naval" || oneOf(o.type,"DEST","AEGIS","CARRIER","DLPH","LCRF","DRED","SUB","HYD","BSUB","SAPC","YHVR");
}
bool isCombat(const Object& o) {
    if (isMcv(o.type) || isHarvester(o.type) || isEngineer(o.type) ||
        oneOf(o.type,"SPY","LCRF","SAPC","YHVR","SHAD","SPYP","BPLN","HORNET","ASW","DMISL","CMISL","SLAV")) return false;
    if (isBuilding(o)) return oneOf(o.type,"GTGCAN","NASAM","GAPILL","ATESLA","NALASR","TESLA","NAFLAK","YAGGUN","YAPSYT","NABNKR");
    return !o.type.empty();
}
Domain domain(const Object& o) {
    if (isAir(o)) return Domain::Air;
    if (oneOf(o.type,"GHOST","TANY","ROBO","LCRF","SAPC","YHVR","SEAL")) return Domain::Amphibious;
    if (isShip(o)) return Domain::Water;
    return Domain::Land;
}

Cell footprint(Text t) {
    if (t.ends_with("CNST") || t.ends_with("YARD")) return {4,4};
    if (t.ends_with("WEAP")) return {5,3};
    if (oneOf(t,"GAREFN","NAREFN")) return {4,3};
    if (oneOf(t,"GAPILE","GAAIRC","GATECH","YATECH")) return {3,2};
    if (t=="YABRCK") return {2,3};
    if (t=="NATECH") return {3,3};
    if (oneOf(t,"GAPILL","NASAM","TESLA","NALASR","NAFLAK","ATESLA")) return {1,1};
    return {2,2};
}

int buildingDistance(Cell p,const Object& b) {
    if (!p.valid() || !b.p.valid()) return 1024;
    const Cell size=footprint(b.type);
    return dist(p,{std::clamp(p.x,b.p.x,b.p.x+size.x-1),std::clamp(p.y,b.p.y,b.p.y+size.y-1)});
}

namespace {
bool sapperContact(const Map& map, Cell from, const Object& b) {
    if (!map.sampled(b.p) || !from.valid() || d2(from,b.p)>22 || buildingDistance(from,b)>1) return false;
    return b.type.ends_with("YARD") ? map.passable(from,Domain::Amphibious) : map.passable(from,Domain::Land);
}
}

Cell approachBuilding(const World& w,const Object& actor,const Object& b) {
    if (!b.p.valid()) return {};
    const auto d=domain(actor);
    const auto size=footprint(b.type);
    Cell best;
    float value=-1e9f;
    for (int y=b.p.y-2;y<b.p.y+size.y+2;++y) for (int x=b.p.x-2;x<b.p.x+size.x+2;++x) {
        const Cell c{x,y};
        const int edge=buildingDistance(c,b);
        if (edge==0 || !w.map.passable(c,d) || w.map.blocked(c) || !w.map.connected(actor.p,c,d)) continue;
        if (oneOf(actor.type,"GHOST","TANY") && !sapperContact(w.map,c,b)) continue;
        bool occupied=false;
        for (const auto* list : {&w.enemies,&w.buildings,&w.neutrals}) {
            for (const auto& n : *list) if (isBuilding(n) && buildingDistance(c,n)==0) { occupied=true; break; }
            if (occupied) break;
        }
        if (occupied) continue;
        const float score=-.70f*dist(actor.p,c)-4.0f*edge-4.0f*w.threat(c,6)+
            (w.map.passable(c,Domain::Land)?2.7f:0.f);
        if (score>value) { best=c; value=score; }
    }
    return best;
}

float strength(const Object& o, Domain target) {
    const Text t = o.type;
    if (!isCombat(o)) return 0;
    float s = .45f;
    if (target == Domain::Air) {
        if (oneOf(t,"NASAM","NAFLAK","AEGIS")) s = 2.4f;
        else if (oneOf(t,"FV","HTK","FLAKT","GGI","HYD","APOC","YAGGUN","DISK")) s = .85f;
        else return 0;
    } else if (target == Domain::Water) {
        if (oneOf(t,"DEST","SUB","DLPH")) s = 1.1f;
        else if (t == "BSUB") s = 2.35f;
        else if (oneOf(t,"CARRIER","GHOST","TANY","ORCA","BEAG")) s = 1.7f;
        else if (oneOf(t,"AEGIS","DRED","ADOG","DOG")) return 0;
        else if (t == "GTGCAN") s = 1.55f;
        else if (isShip(o) || isBuilding(o)) return 0;
    } else {
        if (oneOf(t,"NASAM","NAFLAK","AEGIS","SUB","DLPH")) return 0;
        if (oneOf(t,"ADOG","DOG")) s = .22f;
        else if (oneOf(t,"E1","E2","INIT")) s = .36f;
        else if (t == "GGI") s = o.mode == "deployed" ? .86f : .55f;
        else if (oneOf(t,"HTK","FV","MGTK","ROBO")) s = .78f;
        else if (oneOf(t,"MTNK","LTNK")) s = 1.f;
        else if (oneOf(t,"HTNK","SREF","GHOST","TANY","ZEP","ORCA","BEAG","SCHP","DISK")) s = 1.55f;
        else if (oneOf(t,"YURI","YURIPR","BFRT","APOC","MIND","YTNK","TELE","DESO")) s = 1.85f;
        else if (oneOf(t,"DEST","HYD")) s = 1.2f;
        else if (oneOf(t,"DRED","BSUB","CARRIER")) s = 2.0f;
        else if (t == "GTGCAN") s = 3.2f;
        else if (oneOf(t,"ATESLA","TESLA","YAPSYT")) s = 1.7f;
    }
    return s*(.38f + .0062f*std::clamp(o.hp,0,100))*(o.veterancy >= 2 ? 1.50f : o.veterancy == 1 ? 1.15f : 1.f);
}

bool Orders::fresh(const Object& actor, Text kind, Cell p, Text targetType, int cooldown) const {
    if (cooldown <= 0) return true;
    const auto& m = w_.memory(actor);
    if (w_.frame-m.issued >= cooldown || !sameMovement(m.order,kind) || m.targetType != targetType) return true;
    if (!p.valid() || !m.destination.valid()) return p.valid() != m.destination.valid();
    return dist(m.destination,p) > (isMove(kind) ? 2 : 1);
}

bool Orders::candidate(const Action& a, int priority, int cost, int cooldown) {
    if (a.id.empty() || a.kind == "wait" || cost > std::max(0,w_.credits)) return false;
    const Object* actor = a.actor.empty() ? nullptr : w_.object(a.actor);
    if (!a.actor.empty() && (!actor || actor->track < 0)) return false;
    const auto* target = a.target.empty() ? nullptr : w_.object(a.target);
    const Cell p = target ? target->p : a.p;
    const Text tt = target ? target->type : Text{};
    if (actor && !fresh(*actor,a.kind,p,tt,cooldown)) return false;
    proposals_.push_back({actor,a.id,a.kind,a.category,a.target,tt,p,priority,std::max(0,cost),false});
    return true;
}

bool Orders::cell(const Object& requested, Text kind, Cell p, int priority, int cooldown) {
    const auto* canonical = w_.object(requested.id);
    if (!canonical) return false;
    const auto& actor = *canonical;
    if (!p.valid() || actor.track < 0 || !actor.can(kind) || !fresh(actor,kind,p,{},cooldown)) return false;
    if (oneOf(kind,"march","attack_march")) {
        if (!w_.map.sampled(p) && (!w_.map.hasExplored || !w_.map.contains(p))) return false;
    } else if (oneOf(kind,"move","attack_move","guard_cell")) {
        if (!w_.map.visible(p) && !w_.map.sampled(p)) return false;
    } else return false;
    if (isMove(kind) && w_.map.visible(p) && !w_.map.passable(p,domain(actor)) &&
        !w_.map.nearby(p,domain(actor),2,actor.p).valid()) return false;
    proposals_.push_back({&actor,{},kind,{},{},{},p,priority,0,false});
    return true;
}

bool Orders::target(const Object& requested, Text kind, const Object& to, int priority, int cooldown) {
    const auto* canonical = w_.object(requested.id);
    const auto* destination = w_.object(to.id);
    if (!canonical || !destination) return false;
    const auto& actor = *canonical;
    const auto& target = *destination;
    if (actor.track < 0 || target.id.empty() || !actor.can(kind) ||
        !fresh(actor,kind,target.p,target.type,cooldown)) return false;
    const bool owned = target.track >= 0;
    const bool enemy = !owned && std::any_of(w_.enemies.begin(),w_.enemies.end(),[&](const auto& e){ return &e == &target; });
    if (oneOf(kind,"guard_target","enter","recycle")) {
        if (!owned || (kind != "guard_target" && !isBuilding(target))) return false;
    } else if (kind == "garrison") {
        if (enemy || !isBuilding(target) || target.capacity <= 0 || target.occupants >= target.capacity) return false;
    } else if (oneOf(kind,"plant_c4","attack_move_target")) {
        if (!enemy || (kind == "plant_c4" && !isBuilding(target))) return false;
        if (kind == "plant_c4") {
            const auto [first,last]=w_.actorActions.equal_range(actor.id);
            for (auto it=first;it!=last;++it) if (it->second->kind==kind && it->second->target==target.id)
                return candidate(*it->second,priority,0,cooldown);
            if (target.hp<=0 || !sapperContact(w_.map,actor.p,target)) return false;
        }
    } else if (!oneOf(kind,"move_target","set_archive")) return false;
    proposals_.push_back({&actor,{},kind,{},target.id,target.type,target.p,priority,0,false});
    return true;
}

bool Orders::self(const Object& requested, Text kind, int priority, int cooldown) {
    const auto* canonical = w_.object(requested.id);
    if (!canonical) return false;
    const auto& actor = *canonical;
    if (actor.track < 0 || !actor.can(kind) || !fresh(actor,kind,{}, {},cooldown)) return false;
    if (!oneOf(kind,"stop","scatter","guard","primary_factory","power_toggle")) return false;
    proposals_.push_back({&actor,{},kind,{},{},{},{},priority,0,false});
    return true;
}

bool Orders::attack(const Object& actor, const Object& target, int priority, int cooldown) {
    const auto [first,last] = w_.actorActions.equal_range(actor.id);
    for (auto it = first; it != last; ++it) {
        const auto* a = it->second;
        if (a->kind == "attack" && a->target == target.id) return candidate(*a,priority,0,cooldown);
    }
    return false;
}

bool Orders::march(const Object& actor, Cell p, int priority, bool aggressive, int cooldown) {
    if (!p.valid() || p == actor.p) return false;
    if (aggressive && cell(actor,"attack_march",p,priority,cooldown)) return true;
    if (aggressive && actor.can("attack_march") && !fresh(actor,"attack_march",p,{},cooldown)) return false;
    if (!aggressive && cell(actor,"march",p,priority,cooldown)) return true;
    if (!aggressive && actor.can("march") && !fresh(actor,"march",p,{},cooldown)) return false;
    const Text kind = aggressive ? "attack_move" : "move";
    const auto [first,last] = w_.actorActions.equal_range(actor.id);
    for (auto it = first; it != last; ++it)
        if (it->second->kind == kind && it->second->p == p) return candidate(*it->second,priority,0,cooldown);
    if (cell(actor,kind,p,priority,cooldown)) return true;
    if (aggressive && !actor.can("attack_march") && !actor.can("attack_move"))
        return cell(actor,"march",p,priority,cooldown);
    return false;
}

bool Orders::super(Text type, Cell p, int priority) {
    for (const auto& s : w_.view["superweapons"].array()) {
        if (s["type"].string() != type) continue;
        if (s["target"].string() == "cell") {
            if (!w_.map.contains(p)) return false;
        } else if (s["target"].string() == "none") p = {};
        else return false;
        proposals_.push_back({nullptr,{},type,{},{},{},p,priority,0,true});
        return true;
    }
    return false;
}

std::vector<std::string> Orders::finish() {
    std::vector<std::string> out;
    std::stable_sort(proposals_.begin(),proposals_.end(),[](const auto& a, const auto& b){ return a.priority>b.priority; });
    std::unordered_set<Text> actors, lanes, exclusiveTargets, usedIds;
    std::vector<Cell> placements, walls;
    int budget = std::max(0,w_.credits), bytes = 80;
    bool fired = false, removedBuilding = false;
    for (const auto& p : proposals_) {
        if (int(out.size()) >= w_.maxOrders) break;
        if (p.cost > budget || (p.weapon && fired)) continue;
        const Text kind = p.kind;
        const Text actor = p.actor ? p.actor->id : Text{};
        const Text lane = isProduct(kind) ? p.category : Text{};
        if (removedBuilding && !lane.empty()) continue;
        const bool exclusive = oneOf(kind,"capture","engineer_repair","plant_c4","detonate") && !p.target.empty();
        if ((!actor.empty() && actors.contains(actor)) || (!lane.empty() && lanes.contains(lane)) ||
            (exclusive && exclusiveTargets.contains(p.target)) || (!p.id.empty() && usedIds.contains(p.id))) continue;
        if (kind == "place" && std::any_of(placements.begin(),placements.end(),[&](Cell c){return dist(c,p.p)<5;})) continue;
        if (kind == "sell_wall" && std::find(walls.begin(),walls.end(),p.p)!=walls.end()) continue;
        // The engine validates the old observation; don't mix placement/production
        // with intentionally removing a building in the same batch.
        if (oneOf(kind,"sell","undeploy") && !lanes.empty()) continue;
        std::string id;
        if (!p.id.empty()) id = p.id;
        else if (p.weapon) id = p.p.valid() ? ra_arena::request::superweapon(w_.tick,kind,p.p.x,p.p.y)
                                          : ra_arena::request::superweapon(w_.tick,kind);
        else {
            id = "r:"+std::to_string(w_.tick)+":"+std::string(kind)+":"+std::string(actor);
            if (!p.target.empty()) { id += ':'; id += p.target; }
            else if (p.p.valid()) id += ":"+std::to_string(p.p.x)+":"+std::to_string(p.p.y);
            if (id.size() > 96) continue;
        }
        bytes += int(id.size())+4;
        if (bytes > 15000) break;
        out.push_back(std::move(id));
        if (!actor.empty()) actors.insert(actor);
        if (!lane.empty()) lanes.insert(lane);
        if (!p.id.empty()) usedIds.insert(p.id);
        if (exclusive) exclusiveTargets.insert(p.target);
        if (kind == "place") placements.push_back(p.p);
        if (kind == "sell_wall") walls.push_back(p.p);
        removedBuilding |= oneOf(kind,"sell","undeploy");
        fired |= p.weapon;
        budget -= p.cost;
        if (p.actor && p.actor->track >= 0) {
            auto& mem = w_.state.tracks[p.actor->track].mem;
            if (kind == "deploy" && !isMcv(p.actor->type)) {
                mem.deployed = !mem.deployed;
                mem.deployedAt=w_.frame;
            }
            mem.issuedFrom = p.actor->p;
            mem.issued = w_.frame;
            mem.destination = p.p;
            mem.order = kind;
            mem.targetType = p.targetType;
        }
    }
    return out;
}

} // namespace citadel
