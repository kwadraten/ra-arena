"""Check that each public hypothesis has exactly one implementation status."""
from collections import Counter
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent


def check():
    sources=[]
    for name in ["README.md","FORMATION.md"]:
        content=(HERE/name).read_text(encoding="utf8")
        if name=="FORMATION.md":
            content=content.split("## 已运行的合成对照")[0]
        sources.extend(re.findall(r"^\| ([A-Z]\d\d) \|",content,re.M))
    ledger=[]
    totals=Counter()
    for row in (HERE/"COVERAGE.md").read_text(encoding="utf8").splitlines():
        if not row.startswith("| "):
            continue
        _,state,ids,_=row.split("|",3)
        if state.strip()=="状态":
            continue
        if state.strip() not in {"已观察","部分","待实现","受限"}:
            raise ValueError(state)
        ledger.extend(ids.split())
        totals[state.strip()]+=len(ids.split())
    if len(set(sources))!=len(sources) or not sources or Counter(sources)!=Counter(ledger):
        raise ValueError((Counter(sources)-Counter(ledger),Counter(ledger)-Counter(sources)))
    return len(sources),dict(totals)


if __name__=="__main__":
    print(check())
