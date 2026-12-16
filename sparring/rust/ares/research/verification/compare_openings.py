"""Compare two complete trusted opening runs. Reject changed inputs or incomplete pairs."""
import argparse
from collections import Counter
import json
from pathlib import Path
from openings import MAPS, summarize


def read(path):
    if path.stat().st_size>2**20:
        raise ValueError(path)
    return json.loads(path.read_text(encoding="utf-8-sig"))


def identity(d,atlas):
    cfg=read(d/"config.json")
    bots=cfg.pop("bots")
    manifest=read(d/"match/manifest.json")
    for seat in ("a","b"):
        args=bots[seat]["args"]
        if atlas:
            info=read(d/"atlas.json")
            if args[:3]!=["--atlas",str(d/"atlas.json"),info["source"]+"-"+info["rules"]]:
                raise ValueError("atlas settings differ")
            args=args[3:]
        if args!=["--metrics",str(d/(seat+".tsv"))]:
            raise ValueError("unexpected options")
    result=read(d/"match/results.jsonl")
    if result["faults"] or result["reason"]!="maxFrames reached" or result["frames"]!=[cfg["maxFrames"]]*2:
        raise ValueError(d)
    return cfg,manifest["bots"],manifest["hostVersion"],manifest["roundHashes"]


def paired(left,right):
    counts=[Counter(),Counter()]
    for name in MAPS:
        for i in range(5):
            a,b=[root/(name+"-"+str(i)) for root in (left,right)]
            plain=identity(a,False)
            if plain!=identity(b,True):
                raise ValueError(("unmatched",a,b))
            for seat in ("a","b"):
                for count,d in zip(counts,(a,b)):
                    first,frames=summarize(d/(seat+".tsv"))
                    if frames!=list(range(0,plain[0]["maxFrames"],16)):
                        raise ValueError(("missing frames",d))
                    count.update(first.keys())
                    count["seats"]+=1
    return list(map(dict,counts))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("public",type=Path)
    p.add_argument("atlas",type=Path)
    args=p.parse_args()
    print(json.dumps(paired(args.public.resolve(),args.atlas.resolve()),indent=2))
