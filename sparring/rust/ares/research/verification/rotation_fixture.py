"""Observe rotation with a paired run and --ablate rotation.

Example in Ares: python -B research/verification/league.py --fixture rotation-rhino
--side 0 --enemy-side 6 --opponent script --no-shroud --credits 1000 --frames 640
--mode yr:battle --record-economy --entry direct --out ../../../runs/ares-rotation-rhino-a
Only the starting formation, transfer triggers and health differ from the local map.
"""
# Each row names a preset. Health is the engine map fraction, out of 256.
# The first tank is exposed. A narrow retreat lane is left behind it.
SWAPS = {
    "rotation-rhino": ("HTNK", 5, 114, 256, 2),
    "rotation-mirror": ("MTNK", 5, 92, 256, 2),
    "rotation-edge": ("HTNK", 6, 70, 256, 2),
    "rotation-attack": ("MTNK", 6, 52, 256, 2),
    "rotation-wing": ("HTNK", 5, 118, 256, 3),
    "rotation-cross": ("MTNK", 5, 100, 256, 3),
    "rotation-pair": ("HTNK", 5, 130, 256, 4),
    "rotation-pressure": ("MTNK", 5, 120, 256, 4),
    "rotation-healthy": ("HTNK", 5, 256, 256, 2),
    "rotation-finish": ("MTNK", 5, 92, 30, 3),
    "rotation-lone": ("HTNK", 5, 114, 256, 1),
    "rotation-no-relief": ("MTNK", 5, 92, 256, -2),
    # Hold-out family. Change only the exposed tank's initial health. The
    # original six positions stay fixed. At 65% against one shooter and
    # 90% against two, a first ordinary volley should still leave a mobile
    # decision window above the emergency preservation threshold.
    "rotation-mid-rhino": ("HTNK", 5, 172, 256, 2),
    "rotation-mid-mirror": ("MTNK", 5, 172, 256, 2),
    "rotation-mid-wing": ("HTNK", 5, 172, 256, 3),
    "rotation-mid-cross": ("MTNK", 5, 172, 256, 3),
    "rotation-mid-pair": ("HTNK", 5, 230, 256, 4),
    "rotation-mid-pressure": ("MTNK", 5, 230, 256, 4),
}

# Small independent engagements. The first four positions are a translation
# and mirror of a dense formation, not an engine trace. Stock visibility,
# projectile, movement and transfer rules are unchanged. The exposed shooter
# and spread-out formation are counterfactuals to the protected firing line.
_COLUMN = (("HTNK", 42, 76, 256), ("HTNK", 42, 74, 231),
           ("HTNK", 42, 75, 180), ("HTNK", 40, 77, 218))
_GUARDS = (("MTNK", 40, 80, 244), ("MTNK", 33, 82, 256),
           ("MTNK", 39, 86, 256), ("MTNK", 38, 85, 256))
_REAR = ("SREF", 35, 83, 256)
_PICKET = (("GGI", 37, 76, 26), ("GGI", 36, 75, 256), ("GGI", 35, 75, 256),
           ("E1", 35, 76, 256), ("E1", 34, 75, 256), ("E1", 33, 74, 256),
           ("E1", 36, 76, 256))
_REINFORCED = ((*_GUARDS, ("MTNK", 39, 79, 256), ("MTNK", 38, 80, 256),
                 ("SREF", 36, 82, 256), *_PICKET))
_FAR = (("HTNK", 42, 73, 256), ("HTNK", 46, 76, 231),
        ("HTNK", 44, 80, 180), ("HTNK", 40, 77, 218))
# One exposed vehicle in front of a reserve. Do not force the other seat
# to pursue. The audit distinguishes emergence from a stationary hold.
_RESERVE = (("MTNK", 50, 78, 256), ("MTNK", 50, 76, 256), ("MTNK", 51, 80, 256))
_EXPOSED = (("HTNK", 40, 77, 218), *_RESERVE)
_SENTRY = ("SREF", 34, 77, 256)
_REAR_MIX = (("MTNK", 42, 76, 256), ("MTNK", 42, 74, 231), ("MTNK", 42, 75, 180))
_NEAR_LINE = (("SREF", 39, 77, 256), *_GUARDS, *_PICKET)
# Same short-range vehicle line. Vary only the additional firepower,
# public HP, or a second friendly group. No standoff shooter or tower.
_MEET = (("MTNK", 40, 80, 256), ("MTNK", 39, 79, 256),
         ("MTNK", 38, 80, 256), ("MTNK", 39, 75, 256))
_PINCER = (*_MEET, ("MTNK", 38, 76, 256), ("MTNK", 38, 74, 256),
           ("MTNK", 38, 77, 256), ("MTNK", 39, 73, 256))
_HELP = (("HTNK", 43, 77, 256), ("HTNK", 43, 74, 256),
         ("HTNK", 43, 75, 256), ("HTNK", 43, 76, 256))
_HEAVY = tuple(("APOC", x, y, hp) for _, x, y, hp in _COLUMN)
_HEAVY_FRONT = tuple(("APOC", x, y, 170) for _, x, y, _ in _COLUMN[:3])


def _road(team):
    # Put both sides well away from the starting yards. Preserve relative
    # weapon ranges and spacing while changing the direction of the exit.
    return tuple((u, y-1, x+1, hp) for u, x, y, hp in team)


SCREENS = {
    "rotation-screen": (_COLUMN, (_REAR, *_GUARDS)),
    "rotation-spread": (_FAR, (_REAR, *_GUARDS)),
    "rotation-no-prism": (_COLUMN, _GUARDS),
    "rotation-lone-prism": (_COLUMN, (_REAR,)),
    "rotation-light-screen": (_COLUMN, (_REAR, _GUARDS[0])),
    "rotation-dense-screen": (_COLUMN, (_REAR, ("SREF", 36, 82, 256), *_GUARDS)),
    "rotation-close-prism": (_COLUMN, (("SREF", 39, 77, 256),)),
    "rotation-hurt-prism": (_COLUMN, (("SREF", 39, 77, 80), *_GUARDS[:2])),
    "rotation-five-screen": ((*_COLUMN, ("HTNK", 43, 77, 256)), (_REAR, *_GUARDS)),
    "rotation-line": (_COLUMN, (_REAR, *_GUARDS, *_PICKET)),
    # Keep both flanks and production present while varying only the
    # distance to (and, in one case, the health of) the rear vehicle.
    "rotation-line-close": (_COLUMN, (("SREF", 39, 77, 256), *_GUARDS, *_PICKET)),
    "rotation-line-hurt": (_COLUMN, (("SREF", 39, 77, 80), *_GUARDS, *_PICKET)),
    "rotation-line-gap": (_COLUMN, (("SREF", 37, 78, 256), *_GUARDS, *_PICKET)),
    "rotation-line-lure": (_EXPOSED, (_SENTRY, *_PICKET)),
    "rotation-line-lure-led": (_EXPOSED, (("SREF", 36, 82, 256), *_PICKET, *_GUARDS[1:3])),
    "rotation-line-lure-low": ((("HTNK", 40, 77, 100), *_RESERVE), (_SENTRY, *_PICKET)),
    "rotation-line-lure-post": (_EXPOSED, (_SENTRY,)),
    "rotation-line-lure-pair": ((("HTNK", 40, 77, 180), ("HTNK", 41, 76, 231), *_RESERVE),
                                (_SENTRY,)),
    "rotation-line-outpost": (_EXPOSED, (("SREF", 45, 77, 256),)),
    "rotation-line-exposed": (_EXPOSED, (("SREF", 45, 77, 256), *_PICKET)),
    "rotation-line-unreachable": ((("HTNK", 42, 74, 180),), (_REAR, *_GUARDS, *_PICKET)),
    "rotation-line-tail": ((("HTNK", 40, 77, 218), *_REAR_MIX), _NEAR_LINE),
    # Isolate earlier damage to the point vehicle, a longer interval
    # before it is hit, and a spare flank shooter at the same front.
    "rotation-line-tail-low": ((("HTNK", 40, 77, 180), *_REAR_MIX), _NEAR_LINE),
    "rotation-line-tail-wide": ((("HTNK", 41, 77, 218), *_REAR_MIX), _NEAR_LINE),
    "rotation-line-tail-spare": ((("HTNK", 40, 77, 218), *_REAR_MIX, ("MTNK", 42, 77, 244)), _NEAR_LINE),
    "rotation-line-five": ((*_COLUMN, ("HTNK", 43, 77, 256)), (_REAR, *_GUARDS, *_PICKET)),
    "rotation-line-no-prism": (_COLUMN, (*_GUARDS, *_PICKET)),
    "rotation-line-spread": (_FAR, (_REAR, *_GUARDS, *_PICKET)),
    "rotation-strong": (_COLUMN, (_REAR, *_REINFORCED)),
    "rotation-strong-five": ((*_COLUMN, ("HTNK", 43, 77, 256)), (_REAR, *_REINFORCED)),
    "rotation-field-meet": (_COLUMN, _MEET),
    "rotation-field-pincer": (_COLUMN, _PINCER),
    "rotation-field-damaged": (_COLUMN, tuple((u, x, y, 52) for u, x, y, _ in _PINCER)),
    "rotation-field-decoys": (_COLUMN, _PICKET),
    "rotation-field-ambush": (_COLUMN, (*_PINCER, *_PICKET)),
    "rotation-field-aid": ((*_COLUMN, *_HELP), _PINCER),
    "rotation-field-thin": (_COLUMN[:2], _MEET),
    # Stock APOC lacks OpportunityFire. It can answer a visible threat
    # only while stopped. Do not override its ROF, burst, or movement.
    "rotation-stop-close": (_HEAVY, (("SREF", 39, 77, 256), *_MEET)),
    "rotation-stop-flank": (_HEAVY_FRONT, (("SREF", 39, 77, 256), *_PINCER)),
    "rotation-stop-far": (_HEAVY_FRONT, (_REAR, *_PINCER)),
    "rotation-stop-hurt": (_HEAVY_FRONT, (("SREF", 39, 77, 80), *_PINCER)),
    "rotation-stop-line": (_HEAVY_FRONT, _NEAR_LINE),
    "rotation-stop-road": (_road(_HEAVY), _road(_NEAR_LINE)),
    "rotation-stop-road-low": (_road(_HEAVY_FRONT), _road(_NEAR_LINE)),
    "rotation-stop-road-hurt": (_road(_HEAVY_FRONT), _road((("SREF", 39, 77, 80), *_GUARDS, *_PICKET))),
    "rotation-stop-road-mixed": (_road((*_HEAVY_FRONT, _COLUMN[-1])), _road(_NEAR_LINE)),
    "rotation-stop-road-far": (_road(_HEAVY_FRONT), _road((_REAR, *_GUARDS, *_PICKET))),
    # Long-lived targets for execution checks. The enemy is free to move.
    # Distinguish a clear duel, closing, ambiguous neighbors, multiple
    # shooters, and a building needing more than one firing cycle.
    "rotation-fire-lock": (_COLUMN[:1], (("APOC", 38, 76, 256),)),
    "rotation-fire-closing": (_COLUMN[:2], (("APOC", 33, 76, 256),)),
    "rotation-fire-pair": (_COLUMN[:2], (("APOC", 38, 76, 256), ("APOC", 38, 75, 256))),
    "rotation-fire-focus": (_COLUMN[:3], (("APOC", 38, 76, 256),)),
    "rotation-fire-factory": (_COLUMN[:2], ()),
    # Close to the home base where falling back has a different cost.
    # Compare a stationary shooter against an equal and a cheaper vehicle,
    # and ask whether adding a second shooter makes a repeat unnecessary.
    "rotation-stay-home": ((("APOC", 52, 79, 256),), (("HTNK", 48, 79, 256),)),
    "rotation-stay-cross": ((("APOC", 52, 79, 256),), (("APOC", 48, 79, 256),)),
    "rotation-stay-base": ((("HTNK", 52, 79, 256),), (("HTNK", 48, 79, 256),)),
    "rotation-stay-duo": ((("APOC", 52, 79, 256), ("APOC", 52, 78, 256)),
                          (("APOC", 48, 79, 256),)),
    "rotation-stay-approach": ((("APOC", 52, 79, 256),), (("APOC", 46, 79, 256),)),
    "rotation-stay-siege": ((("APOC", 39, 78, 256),), ()),
    "rotation-stay-short": ((("APOC", 38, 78, 256),), ()),
    "rotation-stay-edge": ((("APOC", 40, 78, 256),), ()),
    "rotation-stay-far": ((("APOC", 41, 78, 256),), ()),
    "rotation-stay-light": ((("HTNK", 39, 78, 256),), ()),
    "rotation-stay-battery": ((("APOC", 39, 78, 256), ("APOC", 39, 77, 256)), ()),
    "rotation-stay-guard": ((("APOC", 39, 78, 256),), (("MTNK", 39, 82, 256),)),
    # Cheaper shooters with no guaranteed target lock. A second infantry
    # contact challenges the one-to-one matching guard.
    "rotation-stay-infantry": ((("E2", 39, 78, 256),), (("GGI", 39, 81, 256),)),
    "rotation-stay-crowd": ((("E2", 39, 78, 256),),
                            (("GGI", 39, 81, 256), ("GGI", 39, 82, 256))),
    "rotation-stay-troop": ((("E2", 39, 78, 256),), (("MTNK", 39, 81, 256),)),
    "rotation-stay-volley": ((("FLAKT", 39, 78, 256), ("FLAKT", 39, 77, 256)),
                             (("MTNK", 39, 81, 256),)),
    "rotation-stay-escort": ((("APOC", 39, 78, 256), ("E2", 39, 77, 256)),
                             (("MTNK", 39, 81, 256),)),
    "rotation-stay-armor": ((("APOC", 39, 78, 256),), (("MTNK", 39, 81, 256),)),
}
ROTATIONS = {**SWAPS, **SCREENS}
FACTORY = ("GAWEAP", 34, 78, 256)
POSTS = {name: (("GAPILL", 35, 75, 256), ("GAPILL", 35, 77, 256))
         for name in ("rotation-line-lure-post", "rotation-line-lure-pair", "rotation-line-outpost")}
LINES = {name for name in SCREENS if name.startswith(("rotation-line", "rotation-strong"))}
LINES.update(("rotation-fire-factory", "rotation-stay-siege", "rotation-stay-short",
              "rotation-stay-edge", "rotation-stay-far", "rotation-stay-light",
              "rotation-stay-battery", "rotation-stay-guard"))


def prepare_rotation(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in ROTATIONS or layout.get("0") != "81056" or layout.get("1") != "54082"
            or any(m.get(k) for k in ("Infantry", "Units", "MTNK", "HTNK", "105mm", "120mm", "AP"))):
        raise ValueError("unexpected rotation site or rule override")
    if fixture in SCREENS and any(m.get(k) for k in
                                  ("SREF", "Comet", "CometFragment", "SuperComet", "LaserWH",
                                   "GAWEAP", "GAPILL", "E1", "E2", "FLAKT", "GGI", "APOC", "120mmx", "ApocAP")):
        raise ValueError("unexpected projectile override")
    parts = {k: dict(m.get(k, {})) for k in ("Units", "Triggers", "Events", "Actions", "Tags")}
    if fixture in SCREENS:
        actors = [(seat, *body) for seat, team in enumerate(SCREENS[fixture]) for body in team]
        if fixture in LINES:
            parts.update(Structures=dict(m.get("Structures", {})), Infantry={})
            actors.append((1, *FACTORY))
            actors.extend((1, *body) for body in POSTS.get(fixture, ()))
    else:
        kind, distance, health, target, count = SWAPS[fixture]
        members = [(42, 76, health), (43, 77, 256 if count > 0 else 85),
                   (43, 74, 256), (44, 78, 256)]
        actors = [(0, "MTNK", *p) for p in members[:abs(count)]]
        actors.append((1, kind, 42-distance, 76, target))
        if count == 4:
            actors.append((1, kind, 42-distance, 75, 256))
    for i, (seat, code, x, y, hp) in enumerate(actors, 1):
        event, tag = (f"F1B7{i:02X}{j:02X}" for j in (1, 2))
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,Rotate{i},0,1,1,1,0"),
            ("Events", event, "1,13,0,0"),
            ("Actions", event, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,Rotate{i},{event}"),
        ]:
            if any(k.casefold() == key.casefold() for k in parts[section]):
                raise ValueError("occupied rotation trigger")
            parts[section][key] = value
        if code in ("E1", "E2", "FLAKT", "GGI"):
            key = str(len(parts.setdefault("Infantry", {})))
            parts["Infantry"][key] = f"Neutral,{code},{hp},{x},{y},0,Sleep,0,{tag},0,-1,0,1,1"
        elif code in ("GAWEAP", "GAPILL"):
            key = str(max(map(int, parts["Structures"]), default=0)+1)
            parts["Structures"][key] = f"Neutral,{code},{hp},{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
        else:
            parts["Units"][str(i-1)] = (
                f"Neutral,{code},{hp},{x},{y},{64+128*seat},Sleep,{tag},0,-1,0,-1,1,1")
    for name, contents in parts.items():
        data = replace_section(data, name, contents)
    return data
