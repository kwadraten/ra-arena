"""Read the parameter registry from an Ares binary via `--describe`. No hand-copied lists."""
import json
import re
import subprocess

_LIMIT = 1 << 20
_TIMEOUT = 30
_cache = {}


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


class Registry:
    """Validated copy of the binary's parameter registry."""
    __slots__ = ("digest", "modules", "styles", "planners", "params", "constraints")

    def default(self, name):
        return self.params[name]["default"]

    def bounds(self, name):
        s = self.params[name]
        return s["min"], s["max"]

    def check_ablate(self, names):
        for name in names:
            check(name in self.modules, f"unknown ablation {name}")

    def check_tune(self, pairs):
        """Validate name=value strings or (name, value) pairs against the
        registry. Values merge over defaults before constraint checks."""
        values = {k: s["default"] for k, s in self.params.items()}
        seen = set()
        for item in pairs:
            if isinstance(item, str):
                name, _, raw = item.partition("=")
            else:
                name, raw = item
            check(name in self.params, f"unknown param {name}")
            check(name not in seen, f"duplicate param {name}")
            seen.add(name)
            if isinstance(item, str):
                check(re.fullmatch(r"-?[0-9]{1,10}", raw or ""), f"bad value {item}")
                value = int(raw)
            else:
                check(type(raw) is int, f"bad value for {name}")
                value = raw
            low, high = self.bounds(name)
            check(low <= value <= high, f"out of range {name}={value}")
            values[name] = value
        for a, b in self.constraints:
            check(values[a] <= values[b], f"violated constraint {a}<={b}")
        return values


def parse(doc):
    """Validate one decoded --describe document and return a Registry."""
    check(type(doc) is dict and doc.get("format") == 1, "bad describe format")
    check(re.fullmatch(r"[0-9a-f]{64}", str(doc.get("registry"))), "bad registry digest")
    reg = Registry()
    for key in ("modules", "styles", "planners"):
        seq = doc.get(key)
        check(type(seq) is list and all(type(x) is str for x in seq), f"bad {key}")
        setattr(reg, key, tuple(seq))
    check(len(set(reg.modules)) == len(reg.modules), "duplicate module")
    params = {}
    for spec in doc.get("params") or ():
        check(type(spec) is dict, "bad param spec")
        name = spec.get("name")
        check(type(name) is str and name and name not in params, f"bad param {name}")
        for field in ("default", "min", "max"):
            check(type(spec.get(field)) is int, f"bad {name}.{field}")
        check(spec["min"] <= spec["default"] <= spec["max"], f"unbounded {name}")
        check(spec.get("scale") in ("linear", "log"), f"bad scale {name}")
        check(spec.get("module") is None or spec.get("module") in reg.modules,
              f"unknown module for {name}")
        check(type(spec.get("unit")) is str and type(spec.get("doc")) is str, f"bad spec {name}")
        params[name] = spec
    constraints = doc.get("constraints") or ()
    reg.constraints = []
    for pair in constraints:
        check(type(pair) is list and len(pair) == 2 and pair[0] != pair[1]
              and all(x in params for x in pair), f"bad constraint {pair}")
        reg.constraints.append(tuple(pair))
        check(params[pair[0]]["default"] <= params[pair[1]]["default"],
              f"defaults violate {pair}")
    reg.digest = doc["registry"]
    reg.params = params
    return reg


def load(bot, timeout=_TIMEOUT):
    """Run `bot --describe` once per path and cache the parsed registry."""
    key = str(bot)
    if key not in _cache:
        job = subprocess.run([key, "--describe"], capture_output=True, timeout=timeout)
        check(job.returncode == 0 and len(job.stdout) <= _LIMIT, f"describe failed {bot}")
        _cache[key] = parse(json.loads(job.stdout.decode("utf-8-sig")))
    return _cache[key]
