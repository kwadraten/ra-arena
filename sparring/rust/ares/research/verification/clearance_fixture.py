"""Synthetic PCOFDUNE gaps for advance placement. See verification/README.md.

Add a line of deposits to the edge of the first build ring. A short gap
admits a 2x2 power plant after clearing a single obstructing cell. Unit
orders and use of the resulting placement are left entirely to the seat.
"""
CLEARANCE = {"clear-ore":"MTNK", "clear-gem":"MTNK", "clear-bypass":"MTNK",
             "clear-art":"MTNK", "clear-empty":"FV","clear-thin":"MTNK"}


def prepare_clearance(data, m, fixture, replace_section):
    from atlas import unpack
    from clearance_probe import pack
    if (fixture not in CLEARANCE or m.get("Units") or m.get("AP") or m.get("OverlayTypes")
            or m["Waypoints"].get("0") != "81056"):
        raise ValueError("unexpected clearance layout")
    cells = [(x,76) for x in range(52,63) if x%2==0]
    if fixture=="clear-bypass":
        cells.remove((58,76))
    for key in ("OverlayPack","OverlayDataPack"):
        grid=unpack(m[key])
        for x,y in cells:
            n = x+512*y
            if key=="OverlayPack" and grid[n]!=255:
                raise ValueError("clearance ring occupied")
            if key=="OverlayPack":
                grid[n]=27 if fixture=="clear-gem" else 102
            else:
                grid[n]=0 if fixture=="clear-thin" else 11
        encoded=pack(grid)
        if unpack(encoded)!=grid:
            raise ValueError("bad overlay compression")
        data=replace_section(data,key,encoded)
    code=CLEARANCE[fixture]
    data=replace_section(data,"Units",{0:f"<human player>,{code},256,61,78,0,Guard,None,0,-1,0,-1,1,1"})
    if fixture=="clear-art":
        data=replace_section(data,"AP",{"AnimList":"XGRYSML2"})
    return data
