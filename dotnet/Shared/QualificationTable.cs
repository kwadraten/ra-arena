namespace RaArena.Mixed;

// A reporting projection only. A row represents one controller in one seat,
// or a whole controlled team in one role. Fixed opponents never receive rows.
internal sealed class QualificationTable
{
    private sealed record Entry(int Round, string[] Bots, string Role, int? Team, string Result);
    private readonly List<Entry> entries = [];

    internal void Add(int round, IEnumerable<string> bots, string role, int? team, bool? win, bool timeout = false)
    {
        var members = bots.Order(StringComparer.Ordinal).ToArray();
        if (members.Length == 0) return;
        entries.Add(new(round, members, role, team, timeout ? "timeout" : win switch
        {
            null => "draw", true => "win", false => "loss"
        }));
    }

    internal object Report(string gameMode, string mapSha256, string rulesHash, string forcedOptionsSha256,
        int policyVersion, string policySha256, string format) => new
    {
        version = 1, gameMode, mapSha256, rulesHash, forcedOptionsSha256, policyVersion, policySha256, format,
        rows = entries.GroupBy(e => (e.Role, e.Team, Members: System.Text.Json.JsonSerializer.Serialize(e.Bots)))
            .Select(g => new
            {
                g.Key.Role, g.Key.Team, g.First().Bots, rounds = g.Select(e => e.Round),
                wins = g.Count(e => e.Result == "win"), losses = g.Count(e => e.Result == "loss"),
                draws = g.Count(e => e.Result == "draw"), timeouts = g.Count(e => e.Result == "timeout")
            })
    };
}
