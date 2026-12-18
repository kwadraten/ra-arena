// Polaris — RA Arena C++20 bot (Soviet / Iraq). See economy.hpp / army.hpp for the strategy.
#include "ra_arena_bot.hpp"

#include "world.hpp"
#include "economy.hpp"
#include "army.hpp"

using ra_arena::Value;

namespace pol {

void superweapons(Bot& b, Orders& O, const Value& view);

std::vector<std::string> decide(Bot& b, const Value& view) {
    Orders O;
    b.log.clear();
    b.prod_view = &view["production"];
    b.actions = &view["actions"];
    b.tick = (int64_t)view["tick"].integer();
    b.frame = (int64_t)view["frame"].integer();
    b.max_orders = (int)view["maxOrdersPerStep"].integer(128);
    O.cap = b.max_orders;
    O.tick = b.tick;
    b.rx = (int)view["rally"][0].integer(100);
    b.ry = (int)view["rally"][1].integer(100);
    const Value& eco = view["economy"];
    if (!eco.is_null()) {
        b.credits = (int)eco["credits"].integer(0);
        b.power_out = (int)eco["powerOutput"].integer(0);
        b.power_drain = (int)eco["powerDrain"].integer(0);
    }

    parse_objects(view["units"], b.units);
    // register newly seen objects (stable aliases within a game) so their age is known
    for (const Obj& u : b.units) {
        auto it = b.state.find(std::string(u.id));
        if (it == b.state.end()) b.state[std::string(u.id)].first_seen_tick = (int)b.tick;
        else if (it->second.first_seen_tick == 0 && b.tick > 0) it->second.first_seen_tick = (int)b.tick;
    }
    parse_objects(view["enemies"], b.enemies);
    parse_objects(view["buildings"], b.buildings);
    parse_objects(view["neutralBuildings"], b.neutrals);
    update_map(b, view);
    update_base(b);
    update_memory(b);

    if (b.tick == 0) {
        for (const Obj& u : b.units) if (is_mcv(u.type)) { b.spawn_x = u.x; b.spawn_y = u.y; break; }
        for (const SpawnInfo& s : kSpawns)
            if (s.x == b.spawn_x && s.y == b.spawn_y) { b.map_name = s.map; b.enemy_x = s.ex; b.enemy_y = s.ey; break; }
        if (b.enemy_x < 0) { b.enemy_x = b.rx; b.enemy_y = b.ry; }
    }
    if (b.enemy_x < 0) { b.enemy_x = b.rx; b.enemy_y = b.ry; }
    if (!b.enemies.empty()) {
        for (const Obj& e : b.enemies)
            if (!e.is_building() && dist2(e.x, e.y, b.base_x, b.base_y) <= 25 * 25) { b.enemies_near_seen = true; break; }
    }
    // the construction yard defines the base: recompute the rally once it exists (the MCV may have walked)
    if (b.con_x >= 0 && !b.con_seen) { b.con_seen = true; b.rally_x = -1; }
    // rally point: a reachable cell on a ring around the base, as close to the enemy direction as possible.
    // If units repeatedly fail to reach it, try the next candidate (never behind the base).
    if (b.rally_x < 0 || b.rally_fail >= 3) {
        const double ex = b.enemy_x - b.base_x, ey = b.enemy_y - b.base_y;
        const double elen = std::sqrt(ex * ex + ey * ey) + 1e-9;
        const double ux = ex / elen, uy = ey / elen;
        int best_x = b.rally_x, best_y = b.rally_y, best_k = 999;
        for (int ring = 0; ring < 2 && best_k == 999; ++ring) {
            const int r = 6 - ring;
            for (int k = 0; k < 8; ++k) {
                // candidate order: 0 = straight at the enemy, then alternating sides (±45, ±90)
                static const int order[8] = {0, 1, 7, 2, 6, 3, 5, 4};
                const double a = order[k] * 0.78539816339744830;
                const double nx = ux * std::cos(a) - uy * std::sin(a), ny = ux * std::sin(a) + uy * std::cos(a);
                const int cx = (int)(b.base_x + nx * r + 0.5), cy = (int)(b.base_y + ny * r + 0.5);
                if (!in_map(cx, cy) || cx < 2 || cy < 2) continue;
                const int at = idx(cx, cy);
                if (b.explored[at] && !b.walkable[at]) continue;          // known impassable
                if (b.blocked[at]) continue;                                // tree / wall
                bool on_building = false;
                for (const Obj& bl : b.buildings) {
                    const TypeInfo* bt = type_info(bl.type);
                    const int bw = bt ? bt->w : 2, bh = bt ? bt->h : 2;
                    if (cx >= bl.x - 1 && cx <= bl.x + bw && cy >= bl.y - 1 && cy <= bl.y + bh) { on_building = true; break; }
                }
                if (on_building) continue;
                if (k == 0 || b.rally_fail >= 3) {
                    if (b.rally_fail >= 3 && cx == b.rally_x && cy == b.rally_y) continue;   // this one failed
                    best_x = cx; best_y = cy; best_k = k;
                    break;
                }
            }
        }
        if (best_k != 999) { b.rally_x = best_x; b.rally_y = best_y; }
        b.rally_fail = 0;
        b.rally_set_tick = (int)b.tick;
    }
    handle_mcv(b, O);
    economy(b, O);
    handle_harvesters(b, O);
    army(b, O);
    superweapons(b, O, view);

    b.logf(" cr=%d pw=%d/%d u=%d b=%d", b.credits, b.power_out, b.power_drain, (int)b.units.size(), (int)b.buildings.size());
    return O.out;
}

// Ready superweapons (listed in view["superweapons"] when charged). One shot per step. The host only accepts
// targets on cells that are currently visible to us, so every target is validated against this step's sample.
void superweapons(Bot& b, Orders& O, const Value& view) {
    auto visible_toward = [&](int gx, int gy) {
        // the currently visible cell closest to (gx,gy)
        int bx = -1, by = -1; long long bd = 1LL << 60;
        for (int y = std::max(0, gy - 60); y <= std::min(kMap - 1, gy + 60); ++y)
            for (int x = std::max(0, gx - 60); x <= std::min(kMap - 1, gx + 60); ++x) {
                if (!b.visible[idx(x, y)]) continue;
                const long long d = dist2(x, y, gx, gy);
                if (d < bd) { bd = d; bx = x; by = y; }
            }
        return std::make_pair(bx, by);
    };
    for (const Value& sw : view["superweapons"].array()) {
        const std::string type(sw["type"].string());
        const std::string target(sw["target"].string());
        if (target != "cell") continue;
        int tx = -1, ty = -1;
        if (type == "NukeSpecial") {
            // densest currently visible cluster of enemy buildings (production worth more)
            long long best = 0;
            for (const Mem& m : b.memory) {
                if (!m.building || !in_map(m.x, m.y) || !b.visible[idx(m.x, m.y)]) continue;
                long long score = 0;
                for (const Mem& n : b.memory) {
                    if (!n.building) continue;
                    const long long d = dist2(m.x, m.y, n.x, n.y);
                    if (d <= 4 * 4) score += (n.type.find("WEAP") != std::string::npos || n.type.find("CNST") != std::string::npos || n.type.find("REFN") != std::string::npos) ? 3 : 1;
                }
                if (score > best) { best = score; tx = m.x; ty = m.y; }
            }
            if (best < 3) continue;
        } else if (type == "SpyPlaneSpecial") {
            int gx = b.enemy_x, gy = b.enemy_y;
            for (const Mem& m : b.memory) if (m.building) { gx = m.x; gy = m.y; break; }
            std::tie(tx, ty) = visible_toward(gx, gy);
            if (tx < 0) continue;
        } else if (type == "ForceShieldSpecial") {
            if (b.last_threat_value < 500) continue;          // save it for a real attack
            std::tie(tx, ty) = visible_toward(b.base_x, b.base_y);
            if (tx < 0) continue;
        } else if (type == "IronCurtainSpecial") {
            int best_n = 0;
            for (const Obj& u : b.units) {
                if (!is_tank(u) || !in_map(u.x, u.y) || !b.visible[idx(u.x, u.y)]) continue;
                int n = 0;
                for (const Obj& v : b.units) if (is_tank(v) && dist2(u.x, u.y, v.x, v.y) <= 3 * 3) ++n;
                if (n > best_n) { best_n = n; tx = u.x; ty = u.y; }
            }
            if (best_n < 3 || (b.tick - b.last_threat_tick > 200 && !b.attacking)) continue;
        } else {
            continue;
        }
        if (!in_map(tx, ty) || !b.visible[idx(tx, ty)]) continue;
        if (O.full()) return;
        O.out.push_back("r:" + std::to_string(b.tick) + ":superweapon:" + type + ":" + std::to_string(tx) + ":" + std::to_string(ty));
        b.logf(" SW:%s@%d,%d", type.c_str(), tx, ty);
        return;
    }
}

}  // namespace pol

int main() {
    pol::Bot bot;
    ra_arena::detail::platform_binary_stdio();
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    std::string line;
    for (;;) {
        const auto st = ra_arena::detail::read_line(std::cin, line, ra_arena::kMaxObservationBytes);
        if (st == ra_arena::detail::line_status::eof) return 0;
        if (st == ra_arena::detail::line_status::truncated) return ra_arena::detail::fail("protocol_error", "incomplete final line");
        if (st == ra_arena::detail::line_status::too_long) return ra_arena::detail::fail("protocol_error", "oversized line before BOOT");
        if (line.empty()) continue;
        if (line == "BOOT") break;
        return ra_arena::detail::fail("protocol_error", "expected BOOT");
    }
    ra_arena::detail::write_line("{\"type\":\"ready\",\"protocolVersion\":2,\"name\":\"polaris\",\"version\":\"1.0.0\"}");
    for (;;) {
        const auto st = ra_arena::detail::read_line(std::cin, line, ra_arena::kMaxObservationBytes);
        if (st == ra_arena::detail::line_status::eof) return 0;
        if (st == ra_arena::detail::line_status::truncated) return ra_arena::detail::fail("protocol_error", "incomplete final line");
        if (st == ra_arena::detail::line_status::too_long) return ra_arena::detail::fail("protocol_error", "observation exceeds 1 MiB");
        if (line.empty()) continue;
        Value view;
        try {
            view = ra_arena::detail::parser(line).run();
        } catch (const ra_arena::detail::parse_error&) {
            return ra_arena::detail::fail("protocol_error", "invalid observation");
        }
        if (view["tick"].kind() != Value::Kind::Int || view["tick"].integer() < 0)
            return ra_arena::detail::fail("protocol_error", "tick is not a non-negative integer");
        const int64_t max_orders = view["maxOrdersPerStep"].integer(-1);
        if (max_orders < 1 || max_orders > 128)
            return ra_arena::detail::fail("protocol_error", "maxOrdersPerStep out of range");
        std::vector<std::string> orders;
        try {
            orders = pol::decide(bot, view);
        } catch (const std::exception& e) {
            return ra_arena::detail::fail("runtime_error", e.what());
        } catch (...) {
            return ra_arena::detail::fail("runtime_error", "decide threw");
        }
        if (orders.size() > (size_t)max_orders) return ra_arena::detail::fail("runtime_error", "orders exceed maxOrdersPerStep");
        std::string out = "{\"type\":\"act\",\"tick\":" + std::to_string(view["tick"].integer()) + ",\"actionIds\":[";
        for (size_t i = 0; i < orders.size(); ++i) {
            if (i) out += ',';
            ra_arena::detail::append_json_string(out, orders[i]);
        }
        out += "],\"log\":[";
        ra_arena::detail::append_json_string(out, bot.log);
        out += "]}";
        if (out.size() > ra_arena::kMaxReplyBytes) {
            out = "{\"type\":\"act\",\"tick\":" + std::to_string(view["tick"].integer()) + ",\"actionIds\":[";
            for (size_t i = 0; i < orders.size(); ++i) { if (i) out += ','; ra_arena::detail::append_json_string(out, orders[i]); }
            out += "]}";
        }
        if (out.size() > ra_arena::kMaxReplyBytes) return ra_arena::detail::fail("runtime_error", "act reply exceeds 16 KiB");
        ra_arena::detail::write_line(out);
    }
}
