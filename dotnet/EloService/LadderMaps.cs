using System.Text.Json;

namespace RaArenaElo;

internal static class LadderMaps
{
    internal sealed record Entry(string File, string Mode, int[][] Diagonals);
    internal static readonly Dictionary<string, Entry> Public = Load();

    private static Dictionary<string, Entry> Load()
    {
        using var json = typeof(LadderMaps).Assembly.GetManifestResourceStream("ladder-maps.json")!;
        return JsonSerializer.Deserialize<Dictionary<string, Entry>>(json, EloJson.Options)!
            .Values.ToDictionary(m => m.File, StringComparer.OrdinalIgnoreCase);
    }

    // Only the organizer's config contains paths to the four two-start maps.
    internal static void Validate(EloConfig config)
    {
        if (config.Mode != "1v1" || config.SeatsPerMatch != 2 || config.MatchMapCapacity ||
            config.Maps.Count != 8 || config.Maps.Select(Path.GetFileName).Distinct(StringComparer.OrdinalIgnoreCase).Count() != 8 ||
            config.MapModes.Count != 8 || config.GameModePool.Count != 0)
            throw new InvalidOperationException("Long-term ladder needs eight distinct maps with explicit modes and two seats");
        var hidden = new List<string>();
        foreach (string map in config.Maps)
        {
            if (!config.MapModes.TryGetValue(map, out string? mode))
                throw new InvalidOperationException("Missing ladder map mode");
            if (Public.TryGetValue(map, out var entry))
            {
                if (entry.Mode != mode) throw new InvalidOperationException("Wrong public ladder mode");
                continue;
            }
            if (!Path.IsPathFullyQualified(map) || !File.Exists(map))
                throw new InvalidOperationException("Hidden ladder maps require existing absolute file paths");
            hidden.Add(mode);
        }
        if (hidden.Count != 4 || hidden.Count(m => m == "yr:battle") != 2 || hidden.Count(m => m == "yr:navalwar") != 2)
            throw new InvalidOperationException("Expected two hidden maps per ladder mode");
    }

    internal static int[] Starts(string map, int seed)
    {
        int[][] pairs = Public.TryGetValue(map, out var entry) ? entry.Diagonals : [[0, 1]];
        int draw = new Random(seed).Next(pairs.Length * 2);
        int[] pair = pairs[draw / 2];
        return draw % 2 == 0 ? [pair[0], pair[1]] : [pair[1], pair[0]];
    }
}
