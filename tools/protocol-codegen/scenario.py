"""Shared checks for the organizer's scenario reader and replay adjudicator."""
from action_model import require

NOTICE = "// Generated from protocol/transport/scenario.toml and protocol/messages.toml. Do not edit."


def generate(spec, model, messages, wasm):
    version = messages["match_info"]["version"]
    require(type(version) is int and type(spec.get("match_info_version")) is int
            and spec["match_info_version"] == model["match_info_version"] == version
            and messages["match_info"]["capability"] == f"match-info-v{version}",
            "incompatible public rules and scenario versions")
    require(all(model["states"][key] == messages["match_info"][key]
                for key in ("rules_state", "objective_state", "access")), "incompatible public states")
    numbers = {"schema", "match_info_version", "defense_version", "staged_version",
               "max_stages", "max_goals", "max_deadline_frame"}
    require(set(spec) == numbers | {"intermediate_boundary", "final_boundary", "combiners", "goals"}
            and all(type(spec[k]) is int for k in numbers)
            and spec["schema"] == 1 and (spec["defense_version"], spec["staged_version"]) == (1, 2)
            and spec["intermediate_boundary"] == "decision_frame" and spec["final_boundary"] == "logic_frame"
            and spec["combiners"] == ["all", "any"]
            and spec["goals"] == ["hold", "eliminate", "score", "protect", "capture"],
            "unsupported scenario schema")
    # The progress bitset is u8. One public slot is reserved for the combiner.
    layout = wasm.get("objective_strings")
    require(isinstance(layout, dict) and type(layout.get("entries")) is int
            and 1 <= spec["max_stages"] <= 8 and 1 <= spec["max_goals"] <= 8
            and spec["max_goals"] + 1 <= layout["entries"]
            and 1 <= spec["max_deadline_frame"] <= 216000, "unsafe scenario bounds")
    names = {"defense_version": ("DefenseVersion", "u8"), "staged_version": ("StagedVersion", "u8"),
             "max_stages": ("MaxStages", "usize"), "max_goals": ("MaxGoals", "usize"),
             "max_deadline_frame": ("MaxDeadlineFrame", "u64")}
    cs = [NOTICE, "namespace RaArena;", "", "internal static class ScenarioSchema", "{"]
    rs = [NOTICE]
    for key, (name, kind) in names.items():
        cs.append(f'    internal const int {name} = {spec[key]};')
        rs.append(f'pub(crate) const {key.upper()}: {kind} = {spec[key]};')
    rs.append(f'pub(crate) const MAX_COORDINATE: u16 = {messages["limits"]["coordinate_max"]};')
    cs.extend(["", "    internal static bool ValidShape(int version, bool phase, int? stages) =>",
               "        version == DefenseVersion && stages is null ||",
               "        version == StagedVersion && !phase && stages is > 0 and <= MaxStages;", "",
               "    internal static bool ValidBoundary(int frame, int deadline, int interval) =>",
               "        interval > 0 && (frame == deadline || frame % interval == 0);", "}", ""])
    rs.extend(["", "pub(crate) fn valid_shape(version: u8, phase: bool, stages: usize) -> bool {",
               "    (version == DEFENSE_VERSION && stages == 0)",
               "        || (version == STAGED_VERSION && !phase && (1..=MAX_STAGES).contains(&stages))",
               "}", "", "pub(crate) fn valid_boundary(frame: u64, deadline: u64, interval: u64) -> bool {",
               "    interval > 0 && (frame == deadline || frame.is_multiple_of(interval))", "}", ""])
    return "\n".join(cs), "\n".join(rs)
