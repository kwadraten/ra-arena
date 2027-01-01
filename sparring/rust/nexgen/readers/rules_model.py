# SPDX-License-Identifier: GPL-3.0-only
# RA Arena 9b410e9, rules_model.py, adapted 2027-01-01 for offline map loading only.
MAX_BYTES = 8 * 1024 * 1024


def parse(data):
    # Keep exact section spelling: [VIRUS] and [Virus] refer to different objects.
    sections, history, issues = {}, {}, []
    section = None
    for line_no, raw in enumerate(data.decode("utf-8-sig").splitlines(), 1):
        line = raw.partition(";")[0].strip()
        if not line or line.startswith("//"):
            continue
        if line.startswith("[") and "]" in line:
            section = line[1 : line.index("]")].strip()
            sections.setdefault(section, {})
            history.setdefault(section, [])
        elif section is not None and "=" in line:
            key, value = map(str.strip, line.split("=", 1))
            if key.lower() in sections[section]:
                issues.append([line_no, "repeated_key", section, key])
            history[section].append([line_no, key, value])
            sections[section][key.lower()] = value
        else:
            issues.append([line_no, "unparsed"])
    return sections, history, issues


def enabled(attrs, key):
    return attrs.get(key, "").lower() in ("yes", "true", "1")
