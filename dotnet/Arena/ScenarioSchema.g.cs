// Generated from protocol/transport/scenario.toml and protocol/messages.toml. Do not edit.
namespace RaArena;

internal static class ScenarioSchema
{
    internal const int DefenseVersion = 1;
    internal const int StagedVersion = 2;
    internal const int MaxStages = 8;
    internal const int MaxGoals = 8;
    internal const int MaxDeadlineFrame = 216000;

    internal static bool ValidShape(int version, bool phase, int? stages) =>
        version == DefenseVersion && stages is null ||
        version == StagedVersion && !phase && stages is > 0 and <= MaxStages;

    internal static bool ValidBoundary(int frame, int deadline, int interval) =>
        interval > 0 && (frame == deadline || frame % interval == 0);
}
