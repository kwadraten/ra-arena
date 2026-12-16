"""Post-match checks for both *fixture* seats. Never imported by the player.

An order and a subsequent health change are separate observations. No claim
about the cause of a disappearance or the exact repair bill is made.
"""
from collections import Counter
from itertools import zip_longest

from campaign_fixture import delay, deployment
from impact import STEP


# Track facilities that were not issued by the intervention, notably a
# deployed yard and the first barracks. Civilian scenery is not a producer.
FACILITIES = frozenset(("GACNST", "NACNST", "YACNST", "GAWEAP", "NAWEAP", "YAWEAP",
                        "GAPILE", "NAHAND", "YABRCK", "GAREFN", "NAREFN", "YAREFN",
                        "GAPOWR", "NAPOWR", "YAPOWR", "GAAIRC", "AMRADR",
                        "NATECH", "GATECH", "YATECH", "NANRCT", "CAOILD"))


def verify_guard(ledger, fixture):
    troops, buildings = deployment(fixture)
    defenders = sorted([code, x, y, 100] for owner, code, x, y in troops
                       if owner and not delay(fixture, (owner, code, x, y)))
    sites = sorted([code, x, y, 100] for owner, code, x, y in buildings if owner)
    counts = dict(Counter(unit[0] for unit in defenders), SMCV=1)
    if (sorted(r[1:5] for r in ledger["roster"]) != defenders
            or sorted(r[:4] for r in ledger["assets"]) != sites
            or ledger["units"] != counts):
        raise ValueError("missing or changed defending force")


def economy(ledger):
    return dict(cash=ledger["balance"], power=[ledger["output"], ledger["drain"]],
                queues=[r[:4] for r in ledger.get("queues", [])],
                refineries=sum(r[0] in ("NAREFN", "GAREFN", "YAREFN") for r in ledger["assets"]),
                harvesters=sum(ledger["units"].get(v, 0) for v in ("HARV", "CMIN", "SMIN")))


def scheduled(fixture):
    waves = {}
    for unit in deployment(fixture)[0]:
        trigger = delay(fixture, unit)
        if not trigger:
            continue
        seat, code, x, y = unit
        wave = waves.setdefault((seat, code, trigger),
                                dict(seat=seat, code=code, trigger=trigger, sites=[]))
        wave["sites"].append([x, y])
    return list(waves.values())


def verify_arrivals(waves, now, seats):
    """Validate the actual holder, count and position, not just a contact near the front."""
    for wave in waves:
        seat, code = wave["seat"], wave["code"]
        ledger = seats[seat]
        deadline = ((15 * wave["trigger"] + STEP - 1) // STEP) * STEP
        if now > deadline:
            continue
        roster = [r for r in ledger["roster"] if r[1] == code]
        if ledger["units"].get(code, 0) != len(roster):
            raise ValueError("incomplete transfer ledger")
        present = {(u[2], u[3]) for u in roster if u[4] == 100}
        at_sites = sum(tuple(p) in present for p in wave["sites"])
        if now < deadline:
            if at_sites == len(wave["sites"]):
                raise ValueError("reserve already on the receiving side")
            wave["before"] = len(roster)
            continue
        fresh = len(roster) - wave.get("before", len(roster))
        if at_sites != len(wave["sites"]) or fresh <= 0:
            raise ValueError("reserve did not arrive at the assigned sites")
        wave.update(at=now, after=len(roster), net_gain=fresh, occupied_sites=at_sites)


def after_arrival(wave, row, enemy):
    """Observed formations and real orders around a verified transfer.

    Actor reassociation and damage can change role counts; this does not
    attribute all post-transfer losses to a single group.
    """
    start = wave.get("at")
    if start is None:
        return
    now = row["frame"]
    decision = row.get("operation") or {}
    assignments = [u for u in row.get("fronts", {}).get("units", []) if u[1] == "MTNK"]
    roster = [u for u in row["ledger"]["roster"] if u[1] == "MTNK"]
    if now - start in (0, 16, 48, 80, 128, 160, 240, 320):
        posts = [a for a in row["ledger"]["assets"] if a[0] in ("GACNST", "GAREFN", "GAWEAP")]
        close = sum(any((u[2] - a[1]) ** 2 + (u[3] - a[2]) ** 2 <= 100 for a in posts)
                    for u in roster)
        wave.setdefault("response", []).append(dict(
            frame=now, alive=len(roster), near_base=close,
            roles=dict(Counter(u[5] for u in assignments)),
            orders=sum(bool(u[10]) for u in assignments),
            attack_requests=sum(r[0] == "MTNK" for r in row["ledger"]["attacks"]),
            required=decision.get("required"), available=decision.get("available"),
            relief=decision.get("resistance", {}).get("movement", {}).get("returning")))
    if decision.get("event") == "repulsed":
        wave.setdefault("repulsed", now)
    if "campaign_launch" in row.get("skills", []):
        wave.setdefault("next_launch", now)
    if "next_launch" in wave and now > wave["next_launch"] and decision.get("active"):
        wave.setdefault("next_accepted", now)
        if decision.get("resistance", {}).get("engaged"):
            wave.setdefault("next_contact", now)
    if "next_contact" not in wave:
        return
    hits = [r for r in row["ledger"]["attacks"]
            if r[0] == "MTNK" and r[3] in FACILITIES]
    if hits:
        wave.setdefault("first_new_attack", now)
    if "first_new_attack" not in wave:
        return
    sites = {tuple(a[:3]): a[3] for a in enemy["assets"]}
    for attack in hits:
        key = tuple(attack[3:6])
        if key in sites:
            wave.setdefault("objectives", {}).setdefault(str(key), dict(site=list(key), initial=sites[key]))
    for item in wave.get("objectives", {}).values():
        hp = sites.get(tuple(item["site"]))
        if hp is None:
            item.setdefault("absent", now)
        elif hp < item["initial"]:
            item.setdefault("damaged", now)
            item["minimum"] = min(hp, item.get("minimum", 100))


def measured(rows, defenders, fixture, horizon):
    """Join aligned synthetic player diaries, never native opponent traces."""
    troops, buildings = deployment(fixture)
    sites = {(code, x, y): dict(asset=[code, x, y]) for owner, code, x, y in buildings if owner}
    prism = any(owner and code == "SREF" for owner, code, *_ in troops)
    if prism:
        sites[("SREF",)] = dict(asset=["SREF"])
    count = 0
    paused, peak = Counter(), Counter()
    comparison = None
    waves = scheduled(fixture)
    for i, (own, other) in enumerate(zip_longest(rows, defenders)):
        now = i * STEP
        if (own is None or other is None or own["frame"] != now or other["frame"] != now
                or own["ledger"]["schema"] != 1 or other["ledger"]["schema"] != 1):
            raise ValueError("fixture seats missing or reordered")
        enemy = other["ledger"]
        count += 1
        if not now:
            continue
        if now == STEP:
            verify_guard(enemy, fixture)
        verify_arrivals(waves, now, (own["ledger"], enemy))
        for wave in waves:
            after_arrival(wave, own, enemy)
        decision = own.get("operation") or {}
        resistance = decision.get("resistance", {})
        if (comparison is None and decision.get("objective") and resistance.get("known")
                and resistance.get("movement")):
            comparison = dict(frame=now, goal=decision["objective"], horizon=now+256,
                              predicted_mobile=resistance["mobile"],
                              movement=resistance["movement"], observed=[])
        if comparison and now <= comparison["horizon"]:
            x, y = comparison["goal"]
            close = sum(1 for r in enemy["roster"] if r[1] in ("HTNK", "MTNK", "LTNK")
                        and (r[2]-x)**2 + (r[3]-y)**2 <= 144)
            comparison["observed"].append([now, close])
        for q in enemy.get("queues", []):
            if q[3] == "paused":
                paused[q[1]] += 1
            if type(q[2]) is int:
                peak[q[1]] = max(q[2], peak[q[1]])
        health = {tuple(r[:3]): r[3] for r in enemy["assets"]}
        for key in health:
            if key[0] in FACILITIES and key not in sites and len(sites) < 96:
                sites[key] = dict(asset=list(key), first_observed=now)
        if prism:
            rest = [r[4] for r in enemy["roster"] if r[1] == "SREF"]
            if enemy["units"].get("SREF", 0) != len(rest):
                raise ValueError("incomplete defender roster")
            if rest:
                health[("SREF",)] = min(rest)
        for key, note in sites.items():
            n = len(key)
            hits = sum(tuple(r[3:3+n]) == key for r in own["ledger"]["attacks"])
            if hits:
                note.setdefault("first_attack", now)
                note["offers_sent"] = note.get("offers_sent", 0) + hits
                note["peak_same_tick"] = max(note.get("peak_same_tick", 0), hits)
            for r in enemy["intents"]:
                if r[0] in ("sell", "repair", "engineer_repair") and tuple(r[1:1+n]) == key:
                    note.setdefault("first_" + r[0], now)
            hp = health.get(key)
            if hp is None:
                if "first_absent" not in note:
                    note.update(first_absent=now, when_absent=economy(enemy))
                elif now == note["first_absent"] + STEP:
                    note["after_absence"] = economy(enemy)
                if len(key) == 3 and any(r[0] == "produce" and r[1] == key[0]
                                         for r in enemy.get("build", [])):
                    note.setdefault("first_rebuild_request", now)
            elif type(hp) is not int or not 0 <= hp <= 100:
                raise ValueError("invalid fixture health")
            else:
                if "first_absent" in note:
                    note.setdefault("first_return", now)
                if hp < 100:
                    note.setdefault("first_damage", now)
                note["minimum_seen"] = min(note.get("minimum_seen", 100), hp)
            note["final_hp"] = hp
    if count < 3 or not (count-1)*STEP < horizon <= count*STEP:
        raise ValueError("truncated fixture pair")
    if any("at" not in wave for wave in waves):
        raise ValueError("observation ended before transfer")
    return dict(targets=list(sites.values()), initial_contact=comparison, transfers=waves,
                final_balance=enemy["balance"],
                final_power=[enemy["output"], enemy["drain"]], final_units=enemy["units"],
                final_economy=economy(enemy), paused_ticks=dict(paused), peak_progress=dict(peak))
