using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace RaArena;

// Organizer-selected file. Only a small, closed subset of TOML is accepted.
// No script, include, string interpolation or directory discovery.
internal sealed record ScenarioFile(string Path, string Sha256)
{
    internal ArenaConfig Resolve(ArenaConfig cfg, string directory)
    {
        if (cfg.Defense is not null || string.IsNullOrEmpty(Path) ||
            !Path.EndsWith(".arena.toml", StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Select a single .arena.toml scenario or inline defense");
        var bytes = BoundedFile.ReadAllBytes(System.IO.Path.GetFullPath(Path, directory), 8192);
        if (Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant() != Sha256)
            throw new ArgumentException("Scenario digest differs from reviewed declaration");
        var declaration = Parse(new UTF8Encoding(false, true).GetString(bytes), cfg.GameMode);
        return cfg with { Defense = declaration.Policy, ScenarioOptionsHash = declaration.Options };
    }

    internal static (DefensePolicy Policy, string Options) Parse(string text, string? mode)
    {
        var fields = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string line in text.Replace("\r\n", "\n").Split('\n'))
        {
            string row = line.Trim(' ', '\t');
            if (row.Length == 0 || row.StartsWith('#')) continue;
            var match = Regex.Match(row, """\A([a-zA-Z][a-zA-Z0-9]*)[ \t]*=[ \t]*("[a-z0-9:]+"|0|[1-9][0-9]*)\z""",
                RegexOptions.NonBacktracking);
            if (!match.Success || !fields.TryAdd(match.Groups[1].Value, match.Groups[2].Value))
                throw new ArgumentException("Invalid or duplicate scenario field");
        }

        string ReadString(string key) =>
            fields.Remove(key, out var value) && value.StartsWith('"') ? value[1..^1] :
                throw new ArgumentException($"Missing or invalid scenario string {key}");
        int Number(string key) =>
            fields.Remove(key, out var value) && int.TryParse(value, out int n) ? n :
                throw new ArgumentException($"Missing or invalid scenario number {key}");

        if (ReadString("objective") != "defense" || ReadString("gameMode") != mode ||
            ReadString("visibility") != "public")
            throw new ArgumentException("Scenario requires public defense and matching gameMode");
        string hash = ReadString("forcedOptionsSha256");
        int version = Number("version");
        ScenarioStage[]? stages = null;
        if (version == ScenarioSchema.StagedVersion)
        {
            var groups = new List<ScenarioStage>();
            while (groups.Count < ScenarioSchema.MaxStages && fields.ContainsKey($"stage{groups.Count + 1}"))
            {
                string name = $"stage{groups.Count + 1}";
                var goals = new List<ScenarioGoal>();
                while (goals.Count < ScenarioSchema.MaxGoals && fields.ContainsKey($"{name}goal{goals.Count + 1}"))
                {
                    var parts = ReadString($"{name}goal{goals.Count + 1}").Split(':');
                    goals.Add(parts switch
                    {
                        ["hold" or "eliminate"] => new(parts[0]),
                        ["score", var points] when int.TryParse(points, out int p) => new("score", p),
                        ["capture" or "protect", var x, var y] when int.TryParse(x, out int a)
                            && int.TryParse(y, out int b) => new(parts[0], X: a, Y: b),
                        _ => throw new ArgumentException("Invalid stage goal"),
                    });
                }
                groups.Add(new(Number(name + "end"), ReadString(name), [.. goals]));
            }
            stages = [.. groups];
        }
        var policy = new DefensePolicy(version, ReadString("mapSha256"), ReadString("rulesHash"),
            Number("defendingTeam"), Number("deadlineFrame"), fields.ContainsKey("phaseFrame") ? Number("phaseFrame") : null, stages);
        if (!ScenarioSchema.ValidShape(version, policy.PhaseFrame.HasValue, stages?.Length))
            throw new ArgumentException("Invalid defense version or stages");
        if (fields.Count != 0 || hash.Length != 64 || !hash.All(char.IsAsciiHexDigit))
            throw new ArgumentException("Unknown scenario field or invalid forced options digest");
        // Map, rules, clock and both actual teams use the same checks as inline policies.
        return (policy, hash);
    }
}
