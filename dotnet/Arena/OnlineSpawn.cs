using System.Globalization;
using System.Net;
using System.Text;

namespace RaArena;

internal sealed record OnlineSpawn(string Name, int? SourceIndex, string Map, int Seed, int GameSpeed, bool Skirmish,
    bool LoopbackLan, bool Ranked)
{
    internal static OnlineSpawn Read(string root)
    {
        using var input = new FileStream(Path.Combine(root, "spawn.ini"), FileMode.Open, FileAccess.Read, FileShare.Read);
        if (input.Length is < 1 or > 256 * 1024) throw new InvalidDataException("spawn.ini size is out of range");
        using var text = new StreamReader(input, new UTF8Encoding(false, true));
        return Parse(text.ReadToEnd());
    }

    internal static OnlineSpawn Parse(string text)
    {
        var sections = new Dictionary<string, Dictionary<string, string>>(StringComparer.OrdinalIgnoreCase);
        Dictionary<string, string>? current = null;
        foreach (string raw in text.Split('\n'))
        {
            string line = raw.Split(';', 2)[0].Trim().TrimStart('\uFEFF');
            if (line.Length == 0 || line.StartsWith('#')) continue;
            if (line.StartsWith('[') && line.EndsWith(']'))
            {
                string section = line[1..^1].Trim();
                current = new(StringComparer.OrdinalIgnoreCase);
                if (section.Length == 0 || !sections.TryAdd(section, current))
                    throw new InvalidDataException("Empty or duplicate spawn.ini section");
                continue;
            }
            int equals = line.IndexOf('=');
            if (current is null || equals < 1 || !current.TryAdd(line[..equals].Trim(), line[(equals + 1)..].Trim()))
                throw new InvalidDataException("Malformed or duplicate spawn.ini entry");
        }

        if (!sections.TryGetValue("Settings", out var local)) throw new InvalidDataException("Missing spawn.ini [Settings]");
        if (Enabled(local, "IsSinglePlayer") || !string.Equals(local.GetValueOrDefault("Scenario"), "spawnmap.ini", StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Expected a spawner skirmish or multiplayer match using spawnmap.ini");
        if (Enabled(local, "IsSpectator")) throw new InvalidDataException("The local seat is a spectator");
        int count = Number(local, "PlayerCount", 1, 8);
        int ai = Number(local, "AIPlayers", 0, 8 - count, 0);
        var peers = new List<Dictionary<string, string>>();
        for (int i = 1; i < count; i++)
            peers.Add(sections.TryGetValue($"Other{i}", out var peer) ? peer : throw new InvalidDataException("Missing peer in spawn.ini"));
        if (sections.Keys.Count(s => s.StartsWith("Other", StringComparison.OrdinalIgnoreCase)) != peers.Count)
            throw new InvalidDataException("spawn.ini peer count disagrees with PlayerCount");
        string name = NameOf(local);
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { name };
        var sources = new HashSet<int>();
        int? source = SourceOf(local, count);
        if (source is { } own) sources.Add(own);
        foreach (var peer in peers)
        {
            if (!names.Add(NameOf(peer)) || SourceOf(peer, count) is { } index && !sources.Add(index))
                throw new InvalidDataException("Ambiguous spawn.ini names or SourceIndex entries");
        }

        string[] rankKeys = ["Ranked", "IsRanked", "Ladder", "IsLadder", "LadderGame", "QuickMatch", "IsQuickMatch", "Tournament"];
        bool ranked = sections.Values.Any(values => rankKeys.Any(key => Enabled(values, key))) ||
            new[] { local.GetValueOrDefault("GameMode", ""), local.GetValueOrDefault("UIGameMode", "") }.Any(mode =>
                System.Text.RegularExpressions.Regex.IsMatch(mode, @"\b(ladder|ranked|quick\s*match)\b",
                    System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant));
        bool network = sections.Keys.Any(s => s.StartsWith("Tunnel", StringComparison.OrdinalIgnoreCase) ||
            s.StartsWith("Relay", StringComparison.OrdinalIgnoreCase)) ||
            new[] { "Online", "Internet", "WOL", "CnCNet" }.Any(key => Enabled(local, key));
        bool skirmish = count == 1 && ai > 0 && !network;
        bool lan = count > 1 && !network && peers.All(p =>
            IPAddress.TryParse(p.GetValueOrDefault("Ip"), out var address) && IPAddress.IsLoopback(address) &&
            Number(p, "Port", 1, 65535, 0) != 0);
        string map = local.GetValueOrDefault("UIMapName", "spawnmap.ini");
        return new(name, source, map.Any(char.IsControl) ? "spawnmap.ini" : map,
            Number(local, "Seed", int.MinValue, int.MaxValue, 0), Number(local, "GameSpeed", 0, 6, 3), skirmish, lan, ranked);
    }

    internal void Authorize(bool allowOnline, bool engineInternet = false)
    {
        if (Ranked) throw new InvalidDataException("Ranked, ladder and quick-match games are refused");
        if ((engineInternet || !Skirmish && !LoopbackLan) && !allowOnline)
            throw new InvalidDataException("This session requires --allow-online; use an authorized private room");
    }

    private static int? SourceOf(Dictionary<string, string> values, int count) =>
        values.ContainsKey("SourceIndex") ? Number(values, "SourceIndex", 0, count - 1) : null;

    private static string NameOf(Dictionary<string, string> values) =>
        values.GetValueOrDefault("Name") is { Length: >= 1 and <= 64 } name && !name.Any(char.IsControl)
            ? name : throw new InvalidDataException("Missing or invalid participant name in spawn.ini");

    private static bool Enabled(Dictionary<string, string> values, string key) =>
        values.TryGetValue(key, out var value) && value.ToLowerInvariant() is not ("0" or "false" or "no" or "off");

    private static int Number(Dictionary<string, string> values, string key, int min, int max, int? fallback = null)
    {
        if (!values.TryGetValue(key, out var raw) && fallback is { } n) return n;
        if (!int.TryParse(raw, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out int value) || value < min || value > max)
            throw new InvalidDataException($"Invalid spawn.ini {key}");
        return value;
    }
}
