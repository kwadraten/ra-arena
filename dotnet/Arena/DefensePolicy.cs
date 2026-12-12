using System.Text.Json.Serialization;

namespace RaArena;

internal sealed record DefenseDecision(int Frame, int Stage, int? WinningTeam, string Reason);

internal sealed record DefensePolicy(
    int Version, string MapSha256, string RulesHash, [property: JsonRequired] int Team,
    int DeadlineFrame, int? PhaseFrame = null)
{
    internal void Validate(ArenaConfig cfg, Round round)
    {
        if (Version != 1 || Team is < 0 or > 1 || DeadlineFrame is < 1 or > 216000 ||
            PhaseFrame is { } phase && (phase <= 0 || phase >= DeadlineFrame) ||
            DeadlineFrame > MatchLimits.Resolve(cfg, 45, null).MaxFrames ||
            MapSha256 is not { Length: 64 } || RulesHash is not { Length: 16 } ||
            !(MapSha256 + RulesHash).All(c => char.IsAsciiHexDigit(c) && !char.IsUpper(c)))
            throw new ArgumentException("Invalid defense version, team, clock or lowercase map/rules digest");
        if (round.Seats is not { } seats || !seats.Select(s => s.Team).ToHashSet().SetEquals([0, 1]))
            throw new ArgumentException("Defense requires exactly teams 0 and 1");
    }

    internal int Stage(int frame) => PhaseFrame is { } phase && frame >= phase ? 2 : 1;

    internal MatchInfo Project(MatchInfo opening, int? seatTeam, int frame)
    {
        bool defending = seatTeam == Team;
        int stage = Stage(frame);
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
        if (result.Decision is not { } d || d.Frame != frame || d.Stage != Stage(frame) ||
            result.Status != "finished" || result.Reason != "Arena defense" || rules != RulesHash ||
            frame < 1 || frame > DeadlineFrame ||
            !(d.Reason switch
            {
                "held_until_deadline" => frame == DeadlineFrame && d.WinningTeam == Team,
                "defenders_lost" => d.WinningTeam == 1 - Team,
                "mutual_loss" => d.WinningTeam is null,
                _ => false
            }) || !result.WinningSeats.SequenceEqual(Enumerable.Range(0, round.Bots.Length)
                .Where(i => d.WinningTeam is not null && round.Team(i) == d.WinningTeam).Select(Tournament.Seat)))
            throw new InvalidDataException("Inconsistent Arena defense result");
    }
}
