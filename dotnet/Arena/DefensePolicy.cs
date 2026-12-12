using System.Text.Json.Serialization;

namespace RaArena;

internal sealed record DefenseDecision(int Frame, int Stage, int? WinningTeam, string Reason);

internal sealed record ScenarioGoal(string Kind,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] int? Points = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] int? X = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] int? Y = null)
{
    internal bool Valid => (Kind, Points, X, Y) is ("hold" or "eliminate", null, null, null)
        or ("score", > 0, null, null) or ("protect" or "capture", null, >= 0 and <= BotProtocol.MaxCoordinate, >= 0 and <= BotProtocol.MaxCoordinate);
}

internal sealed record ScenarioStage(int UntilFrame, string Require, ScenarioGoal[] Goals);

internal sealed record DefensePolicy(
    int Version, string MapSha256, string RulesHash, [property: JsonRequired] int Team,
    int DeadlineFrame, int? PhaseFrame = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] ScenarioStage[]? Stages = null)
{
    internal void Validate(ArenaConfig cfg, Round round)
    {
        if (!ScenarioSchema.ValidShape(Version, PhaseFrame.HasValue, Stages?.Length) ||
            Team is < 0 or > 1 || DeadlineFrame is < 1 or > ScenarioSchema.MaxDeadlineFrame ||
            PhaseFrame is { } phase && (phase <= 0 || phase >= DeadlineFrame) ||
            DeadlineFrame > MatchLimits.Resolve(cfg, 45, null).MaxFrames ||
            MapSha256 is not { Length: 64 } || RulesHash is not { Length: 16 } ||
            !(MapSha256 + RulesHash).All(c => char.IsAsciiHexDigit(c) && !char.IsUpper(c)))
            throw new ArgumentException("Invalid defense version, team, clock or lowercase map/rules digest");
        if (Stages is not null)
        {
            int previous = 0;
            foreach (var stage in Stages)
            {
                if (stage is null || stage.UntilFrame <= previous ||
                    !ScenarioSchema.ValidBoundary(stage.UntilFrame, DeadlineFrame, cfg.IntervalFrames) ||
                    stage.Require is not ("all" or "any") || stage.Goals is not { Length: > 0 and <= ScenarioSchema.MaxGoals } goals ||
                    goals.Any(g => g is not { Valid: true }) || goals.Distinct().Count() != goals.Length)
                    throw new ArgumentException("Invalid scenario stage or goal");
                previous = stage.UntilFrame;
            }
            if (previous != DeadlineFrame) throw new ArgumentException("Last stage must end on deadline");
        }
        if (round.Seats is not { } seats || !seats.Select(s => s.Team).ToHashSet().SetEquals([0, 1]))
            throw new ArgumentException("Defense requires exactly teams 0 and 1");
    }

    // A decision at frame N includes events from N. An observation at N
    // describes the stage that will process the next committed frame.
    internal int Stage(int frame) => Stages is not null ? 1 + Stages.Count(s => s.UntilFrame <= frame) : PhaseFrame is { } phase && frame >= phase ? 2 : 1;

    internal MatchInfo Project(MatchInfo opening, int? seatTeam, int frame)
    {
        bool defending = seatTeam == Team;
        int stage = Stage(frame);
        if (Stages is not null)
        {
            var group = Stages[stage - 1];
            var objectives = new List<Objective> {
                new($"s{stage}", group.Require, stage, "active", "arena", DeadlineFrame: group.UntilFrame)
            };
            var sites = Stages.Take(stage).SelectMany(s => s.Goals).Where(g => g.X.HasValue)
                .Select(g => (g.X, g.Y)).Distinct().ToList();
            foreach (var goal in group.Goals)
            {
                string? target = goal.X.HasValue ? $"site{1 + sites.IndexOf((goal.X, goal.Y))}" : goal.Points?.ToString();
                objectives.Add(new($"s{stage}g{objectives.Count}", goal.Kind, stage, "active", "arena",
                    target, group.UntilFrame));
            }
            return opening with { Role = defending ? "defender" : "attacker", ObjectiveState = "available",
                Objectives = [.. objectives] };
        }
        bool changes = PhaseFrame is not null && stage == 1;
        return opening with
        {
            Role = defending ? "defender" : "attacker",
            ObjectiveState = "available",
            Objectives = [new("defense", changes ? "phase_transition" : defending ? "hold" : "eliminate",
                stage, "active", "arena", DeadlineFrame: changes ? PhaseFrame : DeadlineFrame)]
        };
    }

    internal void Verify(Outcome result, Round round, int frame, string? rules)
    {
        if (result.Decision is not { } d || d.Frame != frame || frame < 1 || frame > DeadlineFrame || d.Stage != Stage(Stages is null ? frame : frame - 1) ||
            result.Status != "finished" || result.Reason != "Arena defense" || rules != RulesHash ||
            !(d.Reason switch
            {
                "stages_completed" => Stages is not null && frame == DeadlineFrame && d.WinningTeam == Team,
                "stage_failed" => Stages is not null && Stages[d.Stage - 1].UntilFrame == frame && d.WinningTeam == 1 - Team,
                "held_until_deadline" => Stages is null && frame == DeadlineFrame && d.WinningTeam == Team,
                "defenders_lost" => d.WinningTeam == 1 - Team,
                "mutual_loss" => d.WinningTeam is null,
                _ => false
            }) || !result.WinningSeats.SequenceEqual(Enumerable.Range(0, round.Bots.Length)
                .Where(i => d.WinningTeam is not null && round.Team(i) == d.WinningTeam).Select(Tournament.Seat)))
            throw new InvalidDataException("Inconsistent Arena defense result");
    }
}
