"""Build an independent local roster with the official RA Arena C++ builder.
From an x64 developer environment:
python -B research/verification/entrants.py --out ../../../runtime/ares/entrants --jobs 2
Outputs are private. Only the referee starts an entrant.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
from openings import ROOT

DEST=ROOT/"runtime/ares"


def submissions(folder):
    """Yield submission directories below season and half folders.

    A folder that holds sources without bot.json is still yielded, so roster
    reports it instead of silently dropping an opponent.
    """
    for entry in sorted(folder.iterdir(),key=lambda d:d.name.casefold()):
        if not entry.is_dir():
            continue
        if entry.is_symlink():
            raise ValueError("submission must not be a link")
        if (entry/"bot.json").is_file() or any(entry.glob("*.cpp")):
            yield entry
        else:
            yield from submissions(entry)


def roster(sources):
    rows=[]
    for entry in submissions(sources):
        row=dict(directory=entry.relative_to(sources).as_posix(),key=f"entrant{len(rows)+1:02d}")
        try:
            meta=json.loads((entry/"bot.json").read_bytes().decode("utf8"))
            name,sides=meta["name"],meta["sides"]
            if (meta["language"]!="cpp" or not isinstance(name,str) or not name or
                not isinstance(sides,list) or not 1<=len(sides)<=10 or
                not all(type(i) is int and 0<=i<10 for i in sides) or len(set(sides))!=len(sides)):
                raise ValueError("invalid manifest")
            row.update(name=name,sides=sides)
        except (OSError,KeyError,TypeError,ValueError) as e:
            row.update(state="metadata_failure",error=str(e))
        rows.append(row)
    if not rows:
        raise ValueError("no submissions")
    return rows


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def verify(path,row):
    proof=json.loads((path/"build.json").read_text(encoding="utf8"))
    meta=json.loads((path/"bot.json").read_text(encoding="utf8"))
    if proof.get("target") not in ("win-x64","linux-x64"):
        raise ValueError("unexpected staged target")
    binary=path/("bot.exe" if proof["target"]=="win-x64" else "bot")
    if (proof["binarySha256"]!=digest(binary) or meta["name"]!=row["name"] or
            meta["sides"]!=row["sides"]):
        raise ValueError("build receipt mismatch")
    return proof


def load_roster(path):
    path=path.resolve()
    if not path.is_relative_to(DEST.resolve()):
        raise ValueError("expected local Ares stage")
    data=json.loads((path/"entrants.json").read_text(encoding="utf8"))
    if data["schema"]!=1 or not data["entries"]:
        raise ValueError("unrecognized roster")
    result={}
    for r in data["entries"]:
        key=r["key"]
        if not re.fullmatch(r"entrant[0-9]{2,5}",key) or key in result:
            raise ValueError("invalid or duplicate key")
        if r["state"]!="ready":
            raise ValueError(f"{key} unavailable, review the build report")
        if (path/key).resolve().parent!=path or verify(path/key,r)!=r["receipt"]:
            raise ValueError("modified stage")
        result[key]=r
    return result


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out",required=True,type=Path)
    ap.add_argument("--jobs",choices=range(1,5),type=int,default=1)
    a=ap.parse_args()
    dest=a.out.resolve()
    if not dest.is_relative_to(DEST.resolve()) or dest==DEST.resolve():
        ap.error("use a new directory in runtime/ares")
    rows=roster(ROOT/"bots")
    dest.mkdir(parents=True)
    def compile_one(row):
        if "state" in row:
            return
        key=row["key"]
        path=dest/key
        try:
            with (dest/(key+".log")).open("xb") as file:
                r=subprocess.run([sys.executable,"-X","utf8","-B",str(ROOT/"tools/build-cpp-bot.py"),
                                  "--bot",str(ROOT/"bots"/row["directory"]),"--out",str(path)],
                                  cwd=ROOT,stdout=file,stderr=subprocess.STDOUT,timeout=900)
            if r.returncode:
                raise ValueError(f"builder exit {r.returncode}")
            row.update(receipt=verify(path,row),state="ready")
        except (ValueError,KeyError,OSError,subprocess.SubprocessError) as e:
            row.update(state="build_failure",error=str(e))
        print(key,row["name"],row["state"],flush=True)
    with ThreadPoolExecutor(max_workers=a.jobs) as pool:
        list(pool.map(compile_one,rows))
    with (dest/"entrants.json").open("x",encoding="utf8") as f:
        json.dump(dict(schema=1,entries=rows),f,ensure_ascii=False,indent=2)
    if any(r["state"]!="ready" for r in rows):
        raise SystemExit(1)


if __name__=="__main__":
    main()
