"""Behavioral checks for pressure bots and evidence-only Iron counters.

Runs the real sandbox worker; each case starts a new bot. IDs and translated
coordinates have no relationship to the live acceptance maps.
"""
import copy
import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def entity(id, type, x, y, category="vehicle"):
    return dict(id=id, type=type, x=x, y=y, category=category, health=100)


def run(bot, name, steps, directory):
    path = directory / (name + ".json")
    path.write_text(json.dumps(dict(steps=steps)), encoding="utf-8")
    result = subprocess.run([sys.executable, "tools/mock-lua.py", "sparring/" + bot,
                             str(path), "--stats"], cwd=ROOT, capture_output=True, text=True)
    if result.returncode:
        raise AssertionError(f"{name}: {result.stdout}\n{result.stderr}")
    return name


def main():
    passed = []
    with tempfile.TemporaryDirectory(prefix="iron-cheese-") as tmp:
        directory = Path(tmp)
        for transport in ("SHAD", "FV", "HTK", "LCRF", "SAPC", "YHVR"):
            base = dict(frame=6000, rally=[100, 100], maxOrdersPerStep=8,
                        buildings=[entity("hq", "GACNST", 50, 50, "building"),
                                   entity("plant", "GAPOWR", 45, 45, "building")],
                        units=[entity("guard", "GGI", 54, 50, "infantry")],
                        enemies=[entity("transport", transport, 59, 50)],
                        actions=[dict(id="intercept", kind="attack", unit="guard", target="transport")],
                        expect=["intercept"])
            passed.append(run("iron", "interdict-" + transport, [base], directory))
            # Every specified carrier must board, deliver, unload, then capture.
            delivery = dict(frame=1000, rally=[100, 100],
                            buildings=[entity("hq", "GACNST", 50, 50, "building")],
                            units=[entity("eng", "ENGINEER", 50, 50, "infantry"),
                                   entity("car", transport, 51, 50)],
                            enemies=[entity("prize", "NAWEAP", 80, 80, "building")],
                            actions=[dict(id="board", kind="board", unit="eng", target="car"),
                                     dict(id="walk", kind="capture", unit="eng", target="prize")],
                            expect=["board"])
            steps = [delivery,
                     dict(frame=1016, units=[entity("car", transport, 51, 50)],
                          actions=[dict(id="deliver", kind="move", unit="car", x=60, y=60)], expect=["deliver"]),
                     dict(frame=1400, units=[entity("car", transport, 79, 80)],
                          actions=[dict(id="unload", kind="unload", unit="car")], expect=["unload"]),
                     dict(frame=1800, units=[entity("eng", "ENGINEER", 79, 80, "infantry")],
                          actions=[dict(id="steal", kind="capture", unit="eng", target="prize")], expect=["steal"])]
            passed.append(run("engirush", "delivery-" + transport, steps, directory))

        for type, expected in (("ENGINEER", ["salvage"]), ("E1", []), ("SHAD", [])):
            case = dict(frame=6000, rally=[100, 100], units=[],
                        buildings=[entity("hq", "GACNST", 50, 50, "building"),
                                   entity("plant", "GAPOWR", 40, 40, "building")],
                        enemies=[entity("intruder", type, 51, 50, "infantry")],
                        actions=[dict(id="salvage", kind="sell", unit="hq")], expect=expected)
            passed.append(run("iron", "doorstep-" + type, [case], directory))

        sea = json.loads((ROOT / "tools/mock-scenarios/iron-naval-lifeboat.json").read_text())["steps"][0]
        sea = copy.deepcopy(sea)
        sea["units"] += [entity("aa" + str(i), "AEGIS", 60 + i, 60, "naval") for i in range(4)]
        passed.append(run("iron", "aa-fleet-needs-striker", [sea], directory))

        # A ferry must wait for boarding to finish, then choose water away
        # from the pursuer. Land movement and a fresh capture offer compete.
        escape = dict(frame=6000, rally=[100, 100],
                      buildings=[entity("hq", "GACNST", 50, 50, "building")],
                      units=[entity("eng", "ENGINEER", 52, 50, "infantry"), entity("ferry", "LCRF", 54, 50)],
                      enemies=[entity("tank", "HTNK", 50, 50)],
                      terrain=[dict(x=65, y=50, kind=2), dict(x=55, y=50, kind=0)],
                      actions=[dict(id="embark", kind="board", unit="eng", target="ferry"),
                               dict(id="capture", kind="capture", unit="eng", target="tank")], expect=["embark"])
        escape_steps = [escape,
                        dict(frame=6032, actions=[dict(id="leave-too-soon", kind="move", unit="ferry", x=65, y=50)], expect=[]),
                        dict(frame=6200, units=[entity("ferry", "LCRF", 54, 50)],
                             actions=[dict(id="sea", kind="move", unit="ferry", x=65, y=50),
                                      dict(id="land", kind="move", unit="ferry", x=55, y=50)], expect=["sea"])]
        passed.append(run("sealife", "board-before-escape", escape_steps, directory))

        # Large placement streams retain the outer-sea scoring after the
        # nearest-land search optimization, across all shipyard families.
        for dx,dy in ((0,0),(173,-39)):
            for dock in ('GAYARD','NAYARD','YAYARD'):
                outer=dict(frame=3000,rally=[60+dx,60+dy],units=[],enemies=[],
                    buildings=[entity('hq','GACNST',50+dx,50+dy,'building')],
                    terrain=[dict(x=x+dx,y=y+dy,kind=2 if x<40 else 0)
                             for x in range(16,80) for y in range(16,80)],
                    actions=[dict(id=f'site{i}',kind='place',type=dock,category='building',
                                  x=20+i%16+dx,y=20+i//16+dy) for i in range(128)],expect=['site0'])
                passed.append(run('sealife',f'outer-yard-{dock}-{dx}',[outer],directory))

        # Reactive defense still wakes between two expensive dense passes.
        busy = dict(frame=6000, rally=[100, 100], maxOrdersPerStep=8,
                    buildings=[entity("hq", "GACNST", 50, 50, "building")],
                    units=[entity("guard", "E1", 52, 50, "infantry")],
                    enemies=[entity("distant"+str(i), "E1", 100+i, 100, "infantry") for i in range(70)],
                    actions=[], expect=[])
        urgent = dict(frame=6032, enemies=[entity("intruder", "ENGINEER", 53, 50, "infantry")],
                      actions=[dict(id="react-now", kind="attack", unit="guard", target="intruder")], expect=["react-now"])
        passed.append(run("iron", "urgent-between-dense-passes", [busy, urgent], directory))

        for bot in ("sealife", "demotruck", "airturtle", "kirov", "engirush"):
            steps = [dict(frame=0, units=[entity("m", "AMCV", 50, 50)], buildings=[],
                          actions=[dict(id="deploy", kind="deploy", unit="m")], expect=["deploy"]),
                     dict(frame=16, actions=[dict(id="cancel-deploy", kind="move", unit="m", x=55, y=50)], expect=[]),
                     dict(frame=200, units=[], buildings=[entity("hq", "GACNST", 50, 50, "building")],
                          economy=dict(credits=10000, powerOutput=0, powerDrain=0),
                          actions=[dict(id="power", kind="produce", category="building", type="NAPOWR"),
                                   dict(id="allied-power", kind="produce", category="building", type="GAPOWR")],
                          expect=["power" if bot in ("kirov", "demotruck") else "allied-power"])]
            passed.append(run(bot, "deploy-" + bot, steps, directory))
    print(json.dumps(dict(passed=len(passed), cases=passed), indent=2))


if __name__ == "__main__":
    main()

