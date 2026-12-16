"""Stream an Ares schema-2 exchange audit. See ../rules/EXCHANGE.md."""
import argparse
from collections import Counter, defaultdict
import csv
from hashlib import sha256
import json
from pathlib import Path

# The requested comparison cohorts, not a unit valuation table.
SPECIAL = set("""CLEG YURI PTROOP YURIPR MIND TELE CAOS DRON SQD DOG ADOG YDOG YADOG IVAN
CIVAN TERROR DTRUCK CARRIER V3 DRED SPY ENGINEER SENGINEER YENGINEER SREF CMIN AMCV SMCV PCV
LCRF SAPC YHVR SHK GHOST TANY CCOMAND DESO BORIS DEST BSUB DISK FV YAPSYT YAGGUN NABNKR NATBNK""".split())
COLUMNS = "a b a_model b_model conventional trials conditional".split()
TRIAL = "lostHpA lostHpB proportionalCostA proportionalCostB fallA fallB firedA firedB missA missB".split()
SCENARIOS = "close5 close12 hold12 cross12 retreat12 intercept12".split()
ACTIVE = {"direct", "crush_only"}
PRICED = ACTIVE | {"immune", "utility", "no_channel"}
DEFER = {"conditional", "unsupported", "unknown_body"}
SPAWN = "spawn_envelope"
STATUS = {"None","Frenzy","Lift","Erase","Charge","Strike","Drain"}
ARMOR = set("none flak plate light medium heavy wood steel concrete special_1 special_2".split())


def require(condition, label):
    if not condition:
        raise ValueError(label)


def uint(x, low=0, high=2**31-1):
    return type(x) is int and low <= x <= high


def check_header(h, digest, entities):
    require(h["schema"] == 2 and h["source"] == digest, "schema/source mismatch")
    require(h["model"] == sha256(digest.encode("ascii")).hexdigest(), "expected unlayered model")
    require((h["columns"], h["scenarios"], h["trialColumns"]) ==
            (COLUMNS, SCENARIOS, TRIAL), "column or scenario order")
    require((h["step"], h["horizon"]) == (4,640), "unsupported time scale")
    rows = h["catalog"]
    require(1 <= len(rows) <= 1024 and [s["id"] for s in rows] == sorted(entities), "catalog order")
    for s in rows:
        ref = entities[s["id"]]
        name = "catalog " + s["id"]
        require(s["register"] == ref["kind"] and s["defined"] is (ref["evidence"] != "undefined"), name)
        if s["defined"]:
            require(s["building"] is (ref["kind"] == "BuildingTypes"), name)
        hp = ref["hp"] if (ref["armor"] or "").lower() in ARMOR and ref["hp"] else None
        require((s["hp"], s["price"]) == (hp, ref["cost"]), name + " body/price")
        require(s["hp"] is None or uint(s["hp"],1), name)
        require(s["price"] is None or uint(s["price"]), name)
        require(uint(s["speed"],0,255) and uint(s["capacity"],0,32) and uint(s["leash"]), name)
        require(s["primary"] in STATUS and s["secondary"] in STATUS, name)
        require(len(s["suicideSlots"]) == 2 and all(type(x) is bool for x in s["suicideSlots"]), name)
        for key in ("air","naval","control","parasite","immuneToControl","immuneToParasite","crush","passive"):
            require(type(s[key]) is bool, name + " " + key)
        for key in ("oreLoad","gemsLoad","discountPer1000","queue"):
            require(s[key] is None or uint(s[key]), name + " " + key)
        require(s["stages"] is None or all(len(stage)==4 and all(type(i) is int for i in stage)
                                          for stage in s["stages"]), name)
        require(len(s["fragments"]) == 2 and all(f is None or len(f)==3 and all(uint(x,1) for x in f)
                                                for f in s["fragments"]), name)


def conditions(c, a, b, ma, mb):
    require(isinstance(c,dict) and not c.keys()-{
        "status","control","parasite","sortie","service","rider","selfDestructs","otherSelfDestructs"
    }, "unknown conditional branch")
    for tag,obj,mode in (("selfDestructs",a,ma),("otherSelfDestructs",b,mb)):
        if tag in c:
            require(c[tag] is True and any(obj["suicideSlots"]) and mode=="direct", tag)
    require(len(c.keys() & {"sortie","control","parasite","status"}) <= 1, "multiple active effects")
    if ma == SPAWN:
        require("sortie" in c, "launcher without child estimate")
    if "sortie" in c:
        s=c["sortie"]
        require(uint(s["children"],1,16) and s["events"] in (1,5) and uint(s["damagePerEvent"],1)
                and uint(s["hp"],1) and uint(s["reload"]) and uint(s["regenerate"],1), "child profile")
        cap = min(b["hp"], s["children"]*s["events"]*s["damagePerEvent"])
        require(s["intercepted"] == 0 and s["allArrive"] == cap, "child bound")
    if "control" in c:
        require(ma=="conditional","control accounted twice")
        x=c["control"]
        require(not b["immuneToControl"] and 0 < x["slots"] == a["capacity"]
                and x["limit"] == a["leash"] and x["release"] == 0
                and x["temporary"] == b["price"], "control bound")
    if "parasite" in c:
        require(ma=="conditional","parasite accounted twice")
        x=c["parasite"]
        require(not b["immuneToParasite"] and not b["building"], "parasite host")
        if x.get("bite"):
            require(b["register"]=="InfantryTypes" and x["hpBound"]==b["hp"], "bite cap")
        else:
            require(uint(x["damage"],1) and uint(x["period"],1), "parasite tick")
            if "cullPercent" in x:
                require((x["firstUpdate"],x["period"],x["cullPercent"]) == (70,40,25), "rookie grapple")
            else:
                require(x["firstUpdate"]==1,"first bite")
    if "status" in c:
        x=c["status"]
        require(x["name"] in STATUS-{"None"} and uint(x["range"],1) and uint(x["min"],0,x["range"])
                and (x["updates"] is None or uint(x["updates"],1)), "channel bounds")
    if "service" in c:
        x=c["service"]
        require(b["building"] and x["cost"]==a["price"] and x["stolen"] is None, "service cash")
        require(x["captured"] in (0,b["price"]) and uint(x["blackout"]), "service capture")
        net = 2*x["captured"]-x["cost"] if x["captured"] else None
        require(net == x["netHeldEnemy"], "held asset")
        if x["netRepairAt25"] is not None:
            require(x["netRepairAt25"] == b["price"]*75//100-x["cost"], "repair net")
    if "rider" in c:
        x=c["rider"]
        require(uint(x["range"]) and x["status"] in STATUS and x["slot"] in
                {"Damage","Repair","Control","Parasite","Other"}, "rider")


def trial(t, a, b, c, modes):
    require(isinstance(t,list) and len(t)==10, "trial shape")
    for j,s in enumerate((a,b)):
        hp,cost,fall,fired,miss=t[j::2]
        require(uint(hp,0,s["hp"]), "HP loss")
        expected = hp*s["price"]//s["hp"] if s["price"] else None
        require(cost==expected and (cost is None or uint(cost)), "proportional cost")
        require((fall is not None)==(hp==s["hp"]) and
                (fall is None or uint(fall,0,640) and fall%4==0), "death time")
        require(uint(fired,0,161) and uint(miss,0,fired), "launch count")
        if fired:
            require(modes[j] in ("direct",SPAWN), "unarmed launch")
            if c.get(("selfDestructs","otherSelfDestructs")[j]):
                require(fired==1 and fall is not None and miss==0, "self-destruction")


def check_row(row,index,cat):
    require(type(row) is list and len(row)==7, "row shape")
    i,j,ma,mb,priced,trials,conditional=row
    require(uint(i) and uint(j) and (i,j)==divmod(index,len(cat)), "row order")
    a,b=cat[i],cat[j]
    modes={ma,mb}
    require(modes <= PRICED | DEFER | {SPAWN}, "model label")
    require(priced is (modes<=PRICED and bool(modes & ACTIVE)), "conventional flag")
    require(("unknown_body" in modes)==(a["hp"] is None or b["hp"] is None), "unknown body")
    require(isinstance(trials,list) and len(trials)==6, "trial count")
    require(conditional is None or type(conditional) is dict, "conditional shape")
    c=conditional or {}
    if c:
        conditions(c,a,b,ma,mb)
    if modes & DEFER:
        require(all(t is None for t in trials), "conditional must not become zero")
    if SPAWN not in modes:
        require(trials[5]==trials[2], "intercept without child")
    for t in trials:
        if t is not None:
            trial(t,a,b,c,(ma,mb))
    return a["id"],b["id"],c


class Cohort:
    def __init__(self, ids):
        self.ids = ids
        self.metrics = defaultdict(Counter)
        self.cross = Counter()
        self.examples = []

    def observe(self, key, p0, row, cond):
        a,b = key
        py,nominal,legacy = p0
        ma,trials = row[2],row[5]
        tag = next((k for k in ("status","control","sortie","parasite","selfDestructs") if k in cond), "-")
        self.cross[f"{py}/{ma}/{tag}"] += 1
        counts = self.metrics[a]
        counts["pairs"] += 1
        counts["p0_nominal_ratio"] += nominal
        counts["p0_primary_ratio"] += legacy
        counts["rust_conventional"] += row[4]
        flags=set()
        for i,t in enumerate(trials):
            if t is None:
                continue
            flags.add("simulated")
            if None not in (t[2],t[3]):
                flags.add("priced")
            if t[2] and t[3]:
                flags.add("two_losses")
            if not t[3]:
                continue
            flags.add("any_enemy_debit")
            enemy_trigger = cond.get("otherSelfDestructs") and t[7]
            if t[6]:
                flags.add("with_launch")
            if t[6] or ma=="crush_only":
                flags.add("launch_or_crush")
                if not enemy_trigger:
                    flags.add("no_enemy_trigger")
            elif enemy_trigger:
                flags.add("unopposed_self_destruction")
                if len(self.examples)<12:
                    self.examples.append([a,b,SCENARIOS[i],t])
        counts.update(flags)

    def summary(self):
        totals=sum(self.metrics.values(), Counter())
        sources={k:sum(bool(m[k]) for m in self.metrics.values()) for k in totals}
        missing=lambda k: sorted(a for a in self.ids if not self.metrics[a][k])
        return dict(size=len(self.ids),pairs_by_metric=totals,sources_by_metric=sources,
                    without_launch_or_crush=missing("launch_or_crush"),
                    only_unopposed=sorted(a for a in self.ids if self.metrics[a]["unopposed_self_destruction"]
                                            and not self.metrics[a]["launch_or_crush"]),
                    self_destruct_examples=self.examples,crosswalk=self.cross,by_source=dict(self.metrics))


def read_baseline(path, entities, sources, targets):
    names=list(entities)
    retained={}
    n=0
    with path.open(encoding="utf-8-sig",newline="") as stream:
        for row in csv.DictReader(stream):
            i,j=divmod(n,len(names))
            a,b=row["a"],row["b"]
            require(i<len(names) and (a,b)==(names[i],names[j]),f"P0 row {n}")
            n+=1
            if a in sources and b in targets:
                retained[a,b]=(row["a_mode"],bool(row["ratio_b_over_a"]),bool(row["legacy_primary_ratio"]))
    require(n==len(names)**2,"incomplete P0")
    return retained


def verify(audit, ini, p0, special=SPECIAL):
    digest=sha256(ini.read_bytes()).hexdigest()
    reference=json.loads((p0/"mechanisms.json").read_bytes())
    require(reference["schema"]==1 and reference["sha256"]==digest,"P0 source mismatch")
    entities=reference["entities"]
    require(1<=len(entities)<=1024,"catalog size")
    candidates={k for k,s in entities.items() if s["kind"]!="BuildingTypes"
                and "candidate" in s["countries"].values()}
    cohorts={"candidate":Cohort(candidates),"special":Cohort(set(entities)&special)}
    retained=read_baseline(p0/"matrix.csv",entities,candidates|special,candidates)
    totals,models=Counter(),Counter()
    binary=sha256()
    with audit.open("rb") as stream:
        header=stream.readline(4194304)
        binary.update(header)
        h=json.loads(header)
        check_header(h,digest,entities)
        cat=h["catalog"]
        for index in range(len(cat)**2):
            line=stream.readline(65536)
            binary.update(line)
            try:
                require(line and len(line)<65536, "truncated or oversized record")
                row=json.loads(line)
                a,b,c=check_row(row,index,cat)
            except (TypeError,IndexError,KeyError,ValueError) as exc:
                raise ValueError(f"row {index}, indices {divmod(index,len(cat))}: {exc}") from exc
            totals["rows"]+=1
            totals["computed_trials"]+=sum(t is not None for t in row[5])
            totals["conditional_rows"]+=bool(c)
            totals["null_trials"]+=sum(t is None for t in row[5])
            models[row[2]]+=1
            if (a,b) in retained:
                for cohort in cohorts.values():
                    if a in cohort.ids:
                        cohort.observe((a,b),retained[a,b],row,c)
        require(not stream.read(1),"extra rows")
    return dict(schema=1,audit_sha256=binary.hexdigest(),rules_sha256=digest,model=h["model"],
                totals=totals,models=models,missing_special=sorted(special-set(entities)),
                **{key:v.summary() for key,v in cohorts.items()})


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    for name in ("ini","p0","audit","out"):
        ap.add_argument("--"+name,type=Path,required=True)
    args=ap.parse_args()
    report=verify(args.audit,args.ini,args.p0)
    with args.out.open("x",encoding="utf8") as dest:
        json.dump(report,dest,indent=2,sort_keys=True)
    print(report["totals"])
    for key in ("candidate","special"):
        print(key,report[key]["size"],report[key]["sources_by_metric"])


if __name__=="__main__":
    main()
