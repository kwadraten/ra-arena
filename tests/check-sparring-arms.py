#!/usr/bin/env python3
"""Check staged C++ sparring decisions with synthetic v2 observations."""

import argparse
import json
import subprocess
from pathlib import Path


def actor(alias, unit_type, category, x, y):
    return dict(id=alias, type=unit_type, category=category, x=x, y=y, health=100)


def offer(offer_id, kind, **fields):
    return dict(id=offer_id, kind=kind, **fields)


def observation(**fields):
    view = dict(tick=3, frame=9000, maxOrdersPerStep=16, rally=[45, 30],
                economy=dict(credits=12000, powerOutput=300, powerDrain=100),
                units=[], buildings=[], enemies=[], terrain=[], production=[], neutralBuildings=[], actions=[])
    view.update(fields)
    return view


def decide_steps(executable, views):
    stream = "BOOT\n" + "".join(f"{json.dumps(view)}\n" for view in views)
    result = subprocess.run([str(executable)], input=stream,
                            text=True, capture_output=True, check=True, timeout=10)
    ready, *replies = map(json.loads, result.stdout.splitlines())
    if ready.get("type") != "ready" or len(replies) != len(views) or any(
            reply.get("type") != "act" or reply.get("tick") != view["tick"] for view, reply in zip(views, replies)):
        raise ValueError(f"{executable}: invalid v2 response: {result.stdout}")
    return [reply.get("actionIds", [reply.get("actionId")]) for reply in replies]


def expect(executable, view, wanted=(), forbidden=()):
    orders = decide_steps(executable, [view])[0]
    if not set(wanted).issubset(orders) or set(forbidden).intersection(orders):
        raise ValueError(f"{executable.parent.name}: wanted {wanted}, forbidden {forbidden}, got {orders}")


def stardust_wall(executable):
    wall = dict(x=32, y=30, kind=4, overlay="GAWALL")
    terrain = [dict(x=x, y=30, kind=0) for x in range(30, 46) if x != wall["x"]] + [wall]
    breach = offer("a3_1", "force_attack", unit="u1", x=32, y=30)
    contact = offer("a3_2", "force_attack", unit="u1", x=32, y=30, target="n1")
    view = observation(units=[actor("u1", "MTNK", "vehicle", 31, 30)],
                       enemies=[actor("e1", "GAPOWR", "building", 44, 30)],
                       terrain=terrain, actions=[contact, breach])
    expect(executable, view, wanted=("a3_1",), forbidden=("a3_2",))
    expect(executable, dict(view, actions=[breach, offer("a3_3", "sell_wall", x=32, y=30)]),
           forbidden=("a3_1",))
    rock = dict(wall, kind=3, overlay="ROCK1")
    expect(executable, dict(view, terrain=terrain[:-1] + [rock]), forbidden=("a3_1",))
    expect(executable, dict(view, enemies=[dict(view["enemies"][0], x=33)]), wanted=("a3_1",))


def deployment(executable, all_modes=False):
    hostile = [actor("e1", "E2", "infantry", 33, 30), actor("e2", "E2", "infantry", 34, 30)]
    allied = actor("u2", "E1", "infantry", 31, 31)
    desolator = actor("u1", "DESO", "infantry", 30, 30)
    action = offer("a3_deploy", "deploy", unit="u1", type="DESO")
    ready = observation(units=[desolator], enemies=hostile, actions=[action])
    expect(executable, dict(ready, units=[desolator, allied]), forbidden=("a3_deploy",))
    later = dict(ready, tick=4, frame=9016, units=[desolator, allied],
                 actions=[dict(action, id="a4_retract")])
    first, second = decide_steps(executable, [ready, later])
    if "a3_deploy" not in first or "a4_retract" not in second:
        raise ValueError(f"{executable.parent.name}: DESO deploy/retract failed: {first}, {second}")

    guardian = actor("u1", "GGI", "infantry", 30, 30)
    expect(executable, dict(ready, units=[guardian], enemies=[actor("e1", "HTNK", "vehicle", 37, 30)],
                            actions=[dict(action, type="GGI")]), wanted=("a3_deploy",))
    rifle = actor("u1", "E1", "infantry", 30, 30)
    expect(executable, dict(ready, units=[rifle], actions=[dict(action, type="E1")]), wanted=("a3_deploy",))
    if not all_modes:
        return

    cases = [
        ("YURI", "infantry", [dict(hostile[0], x=31), dict(hostile[1], x=30, y=31)], []),
        ("YURIPR", "infantry", [dict(hostile[0], x=31), dict(hostile[1], x=30, y=31)], []),
        ("CAOS", "vehicle", [dict(hostile[0], x=31), hostile[1] | {"x": 32}], []),
        ("SCHP", "vehicle", [actor("e1", "GAREFN", "building", 40, 30)], []),
        ("SMIN", "vehicle", [], [dict(x=31, y=30, kind=5)]),
    ]
    for unit_type, category, targets, terrain in cases:
        view = observation(units=[actor("u1", unit_type, category, 30, 30)], enemies=targets, terrain=terrain,
                           actions=[dict(action, type=unit_type)])
        expect(executable, view, wanted=("a3_deploy",))
    helicopter = actor("u1", "SCHD", "vehicle", 30, 30)
    expect(executable, dict(ready, units=[helicopter], enemies=[actor("e1", "HTNK", "vehicle", 32, 30)],
                            actions=[dict(action, type="SCHD")]), wanted=("a3_deploy",))


def stardust_ground(executable):
    terrain = [dict(x=x, y=y, kind=0) for x in range(25, 52) for y in range(24, 38)]
    rifle = dict(actor("u1", "E1", "infantry", 36, 30), capabilities=["garrison", "march", "guard"])
    miner = dict(actor("u2", "HARV", "vehicle", 35, 30), capabilities=["march", "attack_march"])
    post = dict(actor("n1", "CASTL01", "building", 41, 30), capacity=10)
    home = actor("u3", "GACNST", "building", 30, 30)
    quiet = observation(terrain=terrain, buildings=[home], units=[rifle, miner], neutralBuildings=[post])
    entry = "r:3:garrison:u1:n1"
    expect(executable, quiet, wanted=(entry,))
    first, next_step = decide_steps(executable, [quiet, dict(quiet, tick=4, frame=9016)])
    if first != [entry] or any(":u1:" in order or ":u2:" in order for order in next_step):
        raise ValueError(f"Stardust must preserve the garrison order and leave miners alone: {first}, {next_step}")

    armor = [actor("e1", "HTNK", "vehicle", 38, 30), actor("e2", "HTNK", "vehicle", 41, 31)]
    for yard, power, refinery, factory, defense in (
        ("GACNST", "GAPOWR", "GAREFN", "GAWEAP", "GTGCAN"),
        ("NACNST", "NAPOWR", "NAREFN", "NAWEAP", "TESLA"),
        ("YACNST", "YAPOWR", "YAREFN", "YAWEAP", "YAPSYT"),
    ):
        buildings = [actor(f"u{i+3}", t, "building", 30, 30 + i)
                     for i, t in enumerate((yard, power, refinery, factory))]
        actions = [offer("a3_tower", "produce", category="defense", type=defense)]
        wanted = ["a3_tower"]
        if yard == "NACNST":
            actions += [offer("a3_drone", "produce", category="vehicle", type="DRON")]
            wanted += ["a3_drone"]
        expect(executable, observation(terrain=terrain, buildings=buildings, enemies=armor, actions=actions), wanted=wanted)


def turtle_walls(executable):
    # Create a clear map around home (30,30) with a 2-cell vertical choke at x=38, y in {30,31}
    # bounded by cliffs (kind=3) at x=38, y=29 and y=32 (and extending up/down so necks() finds it).
    terrain = []
    for y in range(20, 42):
        for x in range(20, 50):
            blocked = (x == 38 and (y <= 29 or y >= 32))
            terrain.append(dict(x=x, y=y, kind=3 if blocked else 0))
    yard = actor("u1", "GACNST", "building", 30, 30)
    buildings = [
        yard,
        actor("u2", "GAPOWR", "building", 27, 30),
        actor("u3", "GAPILE", "building", 30, 34),
        actor("u4", "GAREFN", "building", 32, 36),
        actor("u5", "GAWEAP", "building", 31, 27),
        actor("u6", "GAPILL", "building", 35, 30),
    ]
    # 1) Hold posture: should place GAWALL at the choke cell (38,30)
    place_wall = offer("a3_wall", "place", type="GAWALL", category="defense", x=38, y=30)
    view_hold = observation(
        frame=1600,
        buildings=buildings,
        terrain=terrain,
        actions=[place_wall],
        players=[dict(name="turtle", country="French", own=True)],
    )
    expect(executable, view_hold, wanted=("a3_wall",))

    # 2) Advance posture with army pushing toward enemy beyond the choke: should sell_wall at the gate door
    tanks = [actor(f"t{i}", "MTNK", "vehicle", 33 + (i % 3), 29 + (i // 3)) for i in range(10)]
    enemy = actor("e1", "NACNST", "building", 46, 30)
    sell_a = offer("a3_sell30", "sell_wall", x=38, y=30)
    sell_b = offer("a3_sell31", "sell_wall", x=38, y=31)
    view_adv = observation(
        frame=10000,
        buildings=buildings,
        units=tanks,
        enemies=[enemy],
        terrain=terrain,
        actions=[sell_a, sell_b],
        players=[dict(name="turtle", country="French", own=True)],
    )
    orders = decide_steps(executable, [view_adv])[0]
    if not ({"a3_sell30", "a3_sell31"} & set(orders)) or {"a3_sell30", "a3_sell31"} <= set(orders):
        raise ValueError(f"turtle: expected exactly one gate door sell_wall, got {orders}")


def mcv_opening(executable, mcv_type, country=None):
    mcv = dict(actor("u1", mcv_type, "vehicle", 30, 30), capabilities=["march"])
    terrain = [dict(x=x, y=y, kind=0) for x in range(33, 37) for y in range(29, 33)]
    start = observation(tick=0, frame=0, units=[mcv], terrain=terrain)
    if country:
        start["players"] = [dict(name=executable.parent.name, country=country, own=True)]
    moving = dict(start, tick=4, frame=64, units=[dict(mcv, x=32)])
    deploy = offer("a8_deploy", "deploy", unit="u1", type=mcv_type)
    arrived = dict(start, tick=8, frame=128, units=[dict(mcv, x=34)], actions=[deploy])
    first, en_route, last = decide_steps(executable, [start, moving, arrived])
    if first != ["r:0:march:u1:34:30"] or en_route not in ([], ["wait"]) or last != ["a8_deploy"]:
        raise ValueError(f"{executable.parent.name}: MCV should march, complete the move and deploy: "
                         f"{first}, {en_route}, {last}")


def turtle_opening(executable):
    power = offer("a3_power", "produce", type="GAPOWR", category="building")
    yard = actor("u1", "GACNST", "building", 30, 30)
    expect(executable, observation(frame=128, buildings=[yard], actions=[power]), wanted=("a3_power",))

    buildings = [yard, actor("u2", "GAPOWR", "building", 27, 30),
                 actor("u3", "GAPILE", "building", 30, 34), actor("u4", "GAREFN", "building", 32, 36),
                 actor("u5", "GAWEAP", "building", 31, 27), actor("u6", "GAAIRC", "building", 26, 34)]
    cannon = offer("a3_cannon", "produce", type="GTGCAN", category="defense")
    view = observation(buildings=buildings, actions=[cannon],
                       terrain=[dict(x=x, y=y, kind=0) for x in range(25, 51) for y in range(24, 38)],
                       players=[dict(name="turtle", country="French", own=True)])
    expect(executable, view, wanted=("a3_cannon",))
    expect(executable, dict(view, actions=[power, cannon], economy=dict(credits=4500, powerOutput=160, powerDrain=100)),
           wanted=("a3_power",), forbidden=("a3_cannon",))

    # OpenRA separate MCV expansion: with GADEPT + secondary ore patch at (56, 30), should produce AMCV
    ore_terrain = [dict(x=x, y=y, kind=5 if (54 <= x <= 58 and 28 <= y <= 32) else 0)
                   for x in range(24, 62) for y in range(24, 38)]
    exp_buildings = buildings + [actor("u7", "GADEPT", "building", 28, 26), actor("u8", "GAPILL", "building", 35, 30)]
    exp_units = [actor("m1", "CMIN", "vehicle", 33, 35), actor("m2", "CMIN", "vehicle", 34, 35),
                 actor("t1", "MTNK", "vehicle", 36, 30), actor("t2", "MTNK", "vehicle", 36, 32)]
    mcv_offer = offer("a3_mcv", "produce", type="AMCV", category="vehicle")
    exp_view = observation(frame=9500, buildings=exp_buildings, units=exp_units, terrain=ore_terrain,
                           economy=dict(credits=3200, powerOutput=400, powerDrain=200),
                           actions=[mcv_offer],
                           players=[dict(name="turtle", country="French", own=True)])
    expect(executable, exp_view, wanted=("a3_mcv",))


def neutral_oil(executable, yard, engineer):
    terrain = [dict(x=x, y=y, kind=0) for x in range(28, 41) for y in range(28, 36)]
    view = observation(buildings=[actor("u1", yard, "building", 30, 30)], terrain=terrain,
                       units=[actor("u2", engineer, "infantry", 34, 32)],
                       neutralBuildings=[actor("n1", "CAOILD", "building", 36, 32)],
                       actions=[offer("a3_1", "capture", unit="u2", target="n1", x=36, y=32)])
    expect(executable, view, wanted=("a3_1",))


def iron_ferry(executable):
    terrain = [dict(x=x, y=y, kind=2 if 31 <= x <= 43 else 0)
               for x in range(27, 49) for y in range(27, 37)]
    home = actor("u1", "NACNST", "building", 28, 30)
    site = actor("n1", "CAOILD", "building", 45, 30)
    carrying = actor("u3", "SAPC", "naval", 32, 30)
    engineer = actor("u2", "SENGINEER", "infantry", 30, 30)
    common = dict(buildings=[home], terrain=terrain, neutralBuildings=[site])
    views = [
        observation(**common, units=[engineer, carrying],
                    actions=[offer("a3_1", "board", unit="u2", target="u3", x=32, y=30)]),
        observation(**common, frame=9064, tick=4, units=[dict(carrying, x=35)],
                    actions=[offer("a4_1", "move", unit="u3", x=40, y=30)]),
        observation(**common, frame=9128, tick=5, units=[dict(carrying, x=42)],
                    actions=[offer("a5_1", "unload", unit="u3")]),
        observation(**common, frame=9192, tick=6, units=[dict(carrying, x=42), dict(engineer, x=44)],
                    actions=[offer("a6_1", "capture", unit="u2", target="n1", x=45, y=30)]),
    ]
    orders = decide_steps(executable, views)
    for step, actual in enumerate(orders, start=3):
        if f"a{step}_1" not in actual:
            raise ValueError(f"Iron ferry step {step}: {actual}")


def iron_capture_defense(executable):
    home = actor("u1", "NACNST", "building", 30, 30)
    power = actor("u2", "NAPOWR", "building", 34, 31)
    barracks = actor("u3", "NAHAND", "building", 29, 35)
    enemy = actor("e1", "GACNST", "building", 41, 39)
    refinery_offer = offer("a3_1", "produce", type="NAREFN", category="building")
    barracks_offer = offer("a3_2", "produce", type="NAHAND", category="building")
    view = observation(frame=560, buildings=[home, power], enemies=[enemy], actions=[refinery_offer, barracks_offer])
    expect(executable, view, wanted=("a3_2",), forbidden=("a3_1",))
    expect(executable, dict(view, enemies=[dict(enemy, x=68)]), wanted=("a3_1",), forbidden=("a3_2",))
    dog = offer("a3_3", "produce", type="DOG", category="infantry")
    rifle = offer("a3_4", "produce", type="E2", category="infantry")
    expect(executable, dict(view, buildings=[home, power, barracks], actions=[dog, rifle]), wanted=("a3_3",))


def combined_arms(executable, faction):
    yard, power, refinery, barracks, factory, airfield, dock, aircraft, ship = faction
    buildings = [actor(f"u{i}", unit_type, "building", 29 + i, 30)
                 for i, unit_type in enumerate((yard, power, refinery, barracks, factory, airfield))]
    water = [dict(x=x, y=y, kind=2) for x in range(29, 42) for y in range(34, 41)]
    build_dock = offer("a3_1", "produce", type=dock, category="building")
    build_air = offer("a3_2", "produce", type=aircraft, category="aircraft" if aircraft == "ORCA" else "vehicle")
    view = observation(frame=1000, buildings=buildings, terrain=water, actions=[build_dock, build_air])
    expect(executable, view, wanted=("a3_1", "a3_2"))
    expect(executable, dict(view, terrain=water[:7]), forbidden=("a3_1",))
    pond = [dict(x=x, y=y, kind=2) for x in range(27, 29) for y in range(26, 29)]
    placements = [offer("a3_7", "place", type=dock, category="building", x=28, y=27),
                  offer("a3_8", "place", type=dock, category="building", x=33, y=36)]
    expect(executable, dict(view, terrain=water + pond, actions=placements),
           wanted=("a3_8",), forbidden=("a3_7",))

    buildings = buildings + [actor("u6", dock, "building", 31, 35)]
    target = actor("e1", "DEST", "naval", 36, 36)
    shore = actor("e2", "NAREFN", "building", 34, 32)
    fleet = actor("u7", ship, "naval", 34, 36)
    bomber = actor("u8", aircraft, "aircraft" if aircraft == "ORCA" else "vehicle", 35, 32)
    build_ship = offer("a3_3", "produce", type=ship, category="naval")
    shot = offer("a3_4", "attack", unit="u7", target="e1", x=36, y=36)
    strike = offer("a3_5", "attack", unit="u8", target="e2", x=34, y=32)
    view = observation(buildings=buildings, units=[fleet, bomber], enemies=[target, shore], terrain=water,
                       actions=[build_ship, shot, strike])
    expect(executable, view, wanted=("a3_3", "a3_4", "a3_5"))
    if ship == "SUB":
        wrong_target = offer("a3_6", "attack", unit="u7", target="e3", x=34, y=33)
        land_vehicle = actor("e3", "HTNK", "vehicle", 34, 33)
        expect(executable, dict(view, units=[fleet], enemies=[land_vehicle], actions=[wrong_target]), forbidden=("a3_6",))


def cleanup_remnants(executable):
    tank = actor("u1", "HTNK", "vehicle", 30, 30)
    rival = [dict(actor(f"r{i}", "HTNK", "vehicle", 44, 31 + i), owner="rival") for i in range(3)]
    weak = dict(actor("b1", "GAPILE", "building", 50, 33), owner="weak", health=25)
    attack_rival = offer("a3_rival", "attack", unit="u1", target="r0")
    attack_remnant = offer("a3_remnant", "attack", unit="u1", target="b1")
    view = observation(units=[tank], enemies=[*rival, weak], actions=[attack_rival, attack_remnant])
    next_building = dict(weak, id="b2", type="GAPOWR", x=51)
    attack_next = offer("a5_next", "attack", unit="u1", target="b2")
    orders = decide_steps(executable, [
        view,
        dict(view, tick=4, frame=9016),
        dict(view, tick=5, frame=9032, enemies=[*rival, next_building], actions=[attack_rival, attack_next]),
    ])
    if (orders[0][:1] != ["a3_remnant"] or {"a3_remnant", "a3_rival"}.intersection(orders[1])
            or orders[2][:1] != ["a5_next"]):
        raise ValueError(f"{executable.parent.name}: bad per-house cleanup or order persistence: {orders}")


def country_doctrines(stage):
    # Supply competing offers in the same lane to expose country-specific priorities.
    allied = ("GACNST", "GAPOWR", "GAPILE", "GAREFN", "GAWEAP", "GAAIRC", "GATECH")
    soviet = ("NACNST", "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NATECH")
    for name, country, buildings, lane, wanted, alternative in (
        ("stardust", "Alliance", allied, "infantry", "JUMPJET", "GGI"),
        ("themelios", "French", allied, "vehicle", "SREF", "MGTK"),
        ("themelios", "Arabs", soviet, "infantry", "DESO", "E2"),
        ("iron", "Confederation", soviet, "infantry", "TERROR", "E2"),
        ("iron", "Russians", soviet, "vehicle", "TTNK", "HTNK"),
    ):
        view = observation(
            players=[dict(name="home", country=country, own=True)],
            buildings=[actor(f"b{i}", kind, "building", 30 + 3 * i, 30) for i, kind in enumerate(buildings)],
            actions=[offer("a3_fallback", "produce", type=alternative, category=lane),
                     offer("a3_doctrine", "produce", type=wanted, category=lane)],
        )
        expect((stage / name / "bot.exe").resolve(strict=True), view,
               wanted=("a3_doctrine",), forbidden=("a3_fallback",))


def veterancy(executable):
    elite = dict(actor("u1", "HTNK", "vehicle", 30, 30), veterancy=3,
                 capabilities=["move", "enter", "guard"])
    rookie = dict(actor("u2", "HTNK", "vehicle", 29, 30), veterancy=0)
    veteran = dict(actor("u3", "HTNK", "vehicle", 25, 30), veterancy=1)
    remnant = dict(actor("e1", "GAPOWR", "building", 49, 30), owner="weak")
    attacks = [offer(f"a3_{unit['id']}", "attack", unit=unit["id"], target="e1")
               for unit in (elite, rookie, veteran)]
    cleanup = observation(units=[elite, rookie, veteran], enemies=[remnant], actions=attacks,
                          maxOrdersPerStep=1)
    expect(executable, cleanup, wanted=("a3_u3",), forbidden=("a3_u1", "a3_u2"))

    enemy = actor("e1", "HTNK", "vehicle", 35, 30)
    shot = offer("a3_fire", "attack", unit="u1", target="e1")
    screening = offer("a3_screen", "attack_move", unit="u2", x=34, y=30)
    retreat = offer("a3_retreat", "move", unit="u1", x=25, y=30)
    battle = observation(units=[elite, rookie], enemies=[enemy], actions=[shot, screening, retreat])
    expect(executable, battle, wanted=("a3_screen", "a3_retreat"), forbidden=("a3_fire",))
    expect(executable, dict(battle, units=[elite, dict(rookie, x=34)]),
           wanted=("a3_fire",), forbidden=("a3_retreat",))

    depot = actor("d1", "NADEPT", "building", 25, 30)
    wounded = dict(elite, health=60)
    repair = observation(units=[wounded], buildings=[depot])
    expect(executable, repair, wanted=("r:3:enter:u1:d1",))
    expect(executable, dict(repair, units=[dict(wounded, veterancy=1)]), forbidden=("r:3:enter:u1:d1",))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", type=Path, required=True)
    args = parser.parse_args()
    allied = ("GACNST", "GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "GAAIRC", "GAYARD", "ORCA", "DEST")
    soviet = ("NACNST", "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NARADR", "NAYARD", "SCHP", "SUB")
    yuri = ("YACNST", "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "NAPSIS", "YAYARD", "DISK", "BSUB")
    for name, faction in (("stardust", allied), ("themelios", allied), ("iron", soviet)):
        executable = (args.stage / name / "bot.exe").resolve(strict=True)
        mcv_type, country = {"stardust": ("AMCV", "Alliance"),
                             "themelios": ("AMCV", "French"),
                             "iron": ("SMCV", "Confederation")}[name]
        mcv_opening(executable, mcv_type)
        mcv_opening(executable, mcv_type, country)
        cleanup_remnants(executable)
        veterancy(executable)
        deployment(executable, all_modes=name == "stardust")
        if name == "stardust":
            stardust_wall(executable)
            stardust_ground(executable)
        if name == "iron":
            iron_ferry(executable)
            iron_capture_defense(executable)
        neutral_oil(executable, faction[0], "SENGINEER" if name == "iron" else "ENGINEER")
        combined_arms(executable, faction)
        if name == "themelios":
            combined_arms(executable, yuri)
        print(f"{name}: synthetic decision checks passed")
    turtle = args.stage / "turtle" / "bot.exe"
    if turtle.is_file():
        mcv_opening(turtle.resolve(), "AMCV", "French")
        cleanup_remnants(turtle.resolve())
        veterancy(turtle.resolve())
        turtle_opening(turtle.resolve())
        turtle_walls(turtle.resolve())
        print("turtle: opening, powered defense, and perimeter wall checks passed")
    country_doctrines(args.stage)
    print("five country doctrine priorities passed")


if __name__ == "__main__":
    main()
