"""Check locked RA Arena and VERA20K native dependency graphs with Cargo 1.98.0."""
import argparse
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
VERA = ROOT / "third_party/vera20k"
CORE = "vera20k-core"
SIM = "vera20k-sim"
LEAF = "vera20k-app-leaf"
EXT = "vera20k-wasm-ext"
ABI = EXT + "-abi"
LIVE = "ra-arena-live-replay"


def check(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def graph(package, offline, *features):
    manifest = VERA if package == "vera20k" else ROOT
    cmd = ["cargo", "tree", "--manifest-path", manifest / "Cargo.toml", "--locked",
           "-p", package, "--edges", "normal", "--prefix", "none", "--format", "{p}|{f}", *features]
    if offline:
        cmd.append("--offline")
    output = subprocess.check_output(cmd, cwd=ROOT, encoding="utf-8")
    paths = {CORE: VERA / "src", SIM: VERA / "src/sim", LEAF: VERA / "src/app/leaf",
             EXT: VERA / "crates/wasm-ext", ABI: VERA / "crates/wasm-ext/abi",
             LIVE: ROOT / "engines/vera/live-replay", "vera20k": VERA}
    result = {}
    for line in output.splitlines():
        spec, flags = line.removesuffix(" (*)").split("|", 1)
        name = spec.split()[0]
        if name in paths:
            check(spec.endswith(f"({paths[name]})"), f"unexpected source for {spec}")
        result.setdefault(name, set()).update(filter(None, flags.split(",")))
    check(ABI in result, f"missing ABI in {package}")
    print(package, *features, "verified locked dependency sources")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="require a populated Cargo cache")
    offline = parser.parse_args().offline
    for tool in ("cargo", "rustc"):
        version = subprocess.check_output([tool, "--version"], cwd=ROOT, text=True)
        check(version.split()[1] == "1.98.0", version)
    for package in ("ra-arena-vera", "vera-p0-spike", "ra-arena-wasm-worker"):
        deps = graph(package, offline)
        check(not any(n.startswith("vera20k-app-") for n in deps), f"{package} pulls in client")
        if package == "ra-arena-wasm-worker":
            check(EXT in deps and {CORE, SIM, LIVE}.isdisjoint(deps), "worker isolation")
        else:
            for name in (CORE, SIM):
                check({"test-support", "dev-overlays", "wasm"}.isdisjoint(deps[name]), name)
    for flags in (["--no-default-features"], ["--no-default-features", "--features", "arena"],
                  ["--features", "arena"]):
        deps = graph("vera20k", offline, *flags)
        arena = "arena" in flags
        check((LIVE in deps) == arena and ("arena" in deps[LEAF]) == arena, "arena propagation")
        check(EXT in deps, "desktop loader missing")
        for name in (CORE, SIM, LEAF):
            check(("dev-overlays" in deps[name]) == ("--no-default-features" not in flags),
                  f"overlay propagation to {name}")
    print("Verified native isolation, Arena viewer and overlay features")


if __name__ == "__main__":
    main()
