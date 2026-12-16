"""Offline index and selected YR field checks. See OBJECTS.md for scope."""
from argparse import ArgumentParser
from collections import Counter
from pathlib import Path
import re

from check_hypotheses import fields, read

MAPS = {"PCOFDUNE", "XHAILMARY", "TOUROFEGYPT", "XMP32S8"}
YARDS = {"GACNST", "NACNST", "YACNST"}
REGISTRIES = {"infantrytypes", "vehicletypes", "aircrafttypes", "buildingtypes"}


def catalog(text):
    rows = {}
    sources = Counter()
    for line in text.splitlines():
        if not line.startswith("|") or line.startswith(("|ID|", "|---")):
            continue
        if not line.endswith("|") or line.count("|") != 7:
            raise ValueError(f"bad row {line[:40]}")
        key, names, edition, source, condition, experiment = line[1:-1].split("|")
        if key in rows or not re.fullmatch("[A-Z0-9_]+", key):
            raise ValueError(f"bad or duplicate ID {key}")
        if " / " not in names or "。" not in experiment:
            raise ValueError(f"missing bilingual name or counterfactual {key}")
        if edition not in ("共", "Y", "图") or (edition == "图") != (key in MAPS):
            raise ValueError(f"bad edition {key}")
        if not re.fullmatch(r"\[[策类条索]\]\(https://[^\s()]+\)", source):
            raise ValueError(f"bad source {key}")
        if key not in MAPS and not re.fullmatch(r"[a-zA-Z0-9]+=[^=]+", condition):
            raise ValueError(f"bad condition {key}")
        rows[key] = condition
        sources[source[1]] += 1
    if len(rows) != 140 or not (MAPS | YARDS) <= rows.keys():
        raise ValueError("incomplete baseline")
    return rows, sources


def registered(data):
    section = ""
    ids = set()
    for raw in data.decode("latin1").splitlines():
        line = raw.split(";", 1)[0].strip()
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1].lower()
        elif section in REGISTRIES and "=" in line:
            ids.add(line.split("=", 1)[1].strip().upper())
    return ids


def mismatches(rows, data):
    get = fields(data)

    def value(key, attribute):
        try:
            return get(key, attribute)
        except ValueError:
            return "<missing or conflicting>"

    expected = MAPS | YARDS
    for key in registered(data):
        tech = value(key, "TechLevel")
        if (tech.isascii() and tech.isdigit() and len(tech) < 5 and int(tech) <= 10
                or key.startswith("CA") and value(key, "Capturable").lower() == "yes"):
            expected.add(key)
    errors = [f"{k} coverage mismatch" for k in sorted(expected ^ rows.keys())]
    for key, check in rows.items():
        if key in MAPS:
            continue
        attr, want = check.split("=")
        got = value(key, attr)
        if got != want:
            errors.append(f"{key}.{attr} expected {want}, got {got}")
    return errors


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path)
    args = parser.parse_args()
    rows, counts = catalog(read(Path(__file__).with_name("OBJECTS.md")).decode("utf-8"))
    print("catalog", len(rows), dict(counts))
    if args.rules is None:
        print("SKIP rules comparison without --rules")
    elif not args.rules.is_file():
        raise SystemExit("SKIP no rules file at supplied path")
    else:
        errors = mismatches(rows, read(args.rules))
        if errors:
            raise SystemExit("\n".join(errors[:25]))
        print("matched", len(rows) - len(MAPS), "selected object fields")


if __name__ == "__main__":
    main()
