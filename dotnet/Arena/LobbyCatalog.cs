using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace RaArena;

// Organizer-only declarations. Never pass lobby text or spawn data to BotView.
internal sealed record LobbyMode(string Tag, int? ListIndex, int? SpawnRow, string? MapCodeIni,
    string? ForcedOptions, string? ForcedSpawnOptions, bool ExtraSpawnOptions, bool UnverifiedObjective);

internal sealed record LobbyMap(string Entry, bool Listed, int? MinPlayers, int? MaxPlayers,
    Dictionary<int, int> Waypoints, LobbyMode[] Modes, string? ForcedOptions, string? ForcedSpawnOptions, int[]? FixedSlots)
{
    public int? CompetitorSeats => FixedSlots is null || MaxPlayers is null ? null :
        Math.Min(MaxPlayers.Value, Waypoints.Count) - FixedSlots.Length;
    public int[]? FixedWaypoints => FixedSlots?.Select(n => n - 1).ToArray();
}

internal sealed record LobbyCatalog(string Sha256, LobbyMode[] Modes, LobbyMap[] Maps)
{
    // The slot numbers are reviewed declarations for this exact catalog. Never
    // infer reservations from the title, filename, player count or briefing.
    internal const string Reviewed = "57790ed006fadc41dd00dc09e168bfb7518ffe6847ee545a56a3056b57f90429";
    private static int[]? Slots(string digest, string entry) => digest != Reviewed ? null : entry switch
    {
        @"Maps\Yuri's Revenge\Survival\2_hard_survival_razer" => [3],
        @"Maps\Yuri's Revenge\Survival\4_get_to_the_chopper_dctanxman" => [5],
        _ => null
    };

    internal LobbyMap Find(string entry) => Maps.SingleOrDefault(row => row.Entry == entry) ??
        throw new InvalidDataException("Use an exact external catalog section name");

    internal static LobbyCatalog Read(string file) => Parse(BoundedFile.ReadAllBytes(file, 4 << 20));

    internal static LobbyCatalog Parse(byte[] bytes)
    {
        string digest = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        string text = new UTF8Encoding(false, true).GetString(bytes).TrimStart('\uFEFF');
        var sections = new Dictionary<string, Dictionary<string, string>>(StringComparer.OrdinalIgnoreCase);
        Dictionary<string, string>? active = null;
        using var reader = new StringReader(text);
        while (reader.ReadLine()?.Trim() is { } line)
        {
            if (line.Length == 0 || line[0] is ';' or '#') continue;
            if (line.Length > 8192) throw new InvalidDataException("Oversized catalog line");
            if (line[0] == '[' && line[^1] == ']')
            {
                string key = line[1..^1].Trim();
                active = new(StringComparer.OrdinalIgnoreCase);
                if (key.Length is < 1 or > 512 || sections.Count >= 8192 || !sections.TryAdd(key, active))
                    throw new InvalidDataException("Duplicate or invalid catalog section");
                continue;
            }
            int equals = line.IndexOf('=');
            if (active is null || equals <= 0 || active.Count >= 8192 ||
                !active.TryAdd(line[..equals].Trim(), line[(equals + 1)..].Trim()))
                throw new InvalidDataException("Duplicate or invalid catalog field");
        }

        if (!sections.TryGetValue("GameModes", out var names) || !sections.TryGetValue("MultiMaps", out var list))
            throw new InvalidDataException("Expected CnCNet GameModes and MultiMaps sections");
        var listed = list.Values.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var modes = new Dictionary<string, LobbyMode>(StringComparer.OrdinalIgnoreCase);
        string? Get(string? section, string key) =>
            section is null ? null : sections.GetValueOrDefault(section)?.GetValueOrDefault(key);
        static int? Number(string? raw) => int.TryParse(raw, out var n) && n >= 0 ? n : null;
        LobbyMode Mode(string tag, int? index)
        {
            string? spawn = Get(tag, "ForcedSpawnIniOptions");
            int? row = Number(Get(spawn, "GameMode"));
            bool known = (tag, row) is ("Battle", 1) or ("Free For All", 2) or ("Megawealth", 5)
                or ("Meat Grinder", 7) or ("Naval War", 8) or ("Team Alliance", 9);
            return new(tag, index, row, Get(tag, "MapCodeIniName"),
                Get(tag, "ForcedOptions"), spawn, spawn is not null && (!sections.TryGetValue(spawn, out var fields) ||
                    fields.Keys.Any(k => !k.Equals("GameMode", StringComparison.OrdinalIgnoreCase))),
                index is null || !known);
        }
        foreach (var (key, tag) in names)
        {
            if (Number(key) is not { } index || tag.Length == 0 || modes.Count >= 256 ||
                modes.Values.Any(m => m.ListIndex == index) || !modes.TryAdd(tag, Mode(tag, index)))
                throw new InvalidDataException("Invalid lobby mode list");
        }
        var maps = new List<LobbyMap>();
        foreach (string name in sections.Keys.Where(n => n.StartsWith(@"Maps\", StringComparison.OrdinalIgnoreCase)))
        {
            var points = new Dictionary<int, int>();
            for (int i = 0; i < 8; i++)
                if (Number(Get(name, $"Waypoint{i}")) is { } cell) points.Add(i, cell);
            var tags = (Get(name, "GameModes") ?? "").Split(',', StringSplitOptions.TrimEntries |
                StringSplitOptions.RemoveEmptyEntries).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
            if (tags.Length > 128) throw new InvalidDataException("Too many lobby mode declarations");
            string? minimum = Get(name, "MinPlayers");
            if (minimum is not null && Number(minimum) is null)
                throw new InvalidDataException($"Invalid catalog MinPlayers in {name}");
            maps.Add(new(name, listed.Contains(name), Number(minimum), Number(Get(name, "MaxPlayers")),
                points, tags.Select(tag => modes.GetValueOrDefault(tag) ?? Mode(tag, null)).ToArray(),
                Get(name, "ForcedOptions"), Get(name, "ForcedSpawnIniOptions"), Slots(digest, name)));
        }
        return new(digest, modes.Values.ToArray(), maps.ToArray());
    }
}

internal sealed record LobbySelection(string Path, string Sha256, string Entry, string Tag, string MapSha256,
    bool AllowUnsupported = false, string? LandRushIni = null)
{
    internal const string LandRushSha256 = "ec1b1ce372872974e0e6b40deae23260797f68cfe85a3789962af474b9e3f332";

    internal LobbyMap Resolve(ArenaConfig cfg, string directory)
    {
        var catalog = LobbyCatalog.Read(System.IO.Path.GetFullPath(Path, directory));
        if (catalog.Sha256 != Sha256 || !Mixed.Policy.Digest(MapSha256))
            throw new InvalidDataException("Catalog version or map pin is invalid");
        var map = catalog.Find(Entry);
        var mode = map.Modes.SingleOrDefault(m => m.Tag == Tag);
        if (mode is null || !map.Listed || cfg.GameMode is null || !cfg.Multi || !cfg.FullGame)
            throw new InvalidDataException("Catalog requires a listed map, declared tag and explicit multi-seat full mode");
        if (mode.SpawnRow is { } row && row != StockMode.Resolve(cfg.GameMode).OriginalRow)
            throw new InvalidDataException("Lobby spawn row differs from requested engine mode");
        if (LandRushIni is not null)
        {
            if (Sha256 != LobbyCatalog.Reviewed || Tag != "Land Rush" || mode.MapCodeIni != "Land Rush.ini" ||
                mode.SpawnRow != 6 || cfg.Defense is not null || cfg.Scenario is not null ||
                cfg.FixedCount != 0 || AllowUnsupported ||
                mode.ForcedOptions is not null || mode.ExtraSpawnOptions || map.ForcedOptions is not null ||
                map.ForcedSpawnOptions is not null)
                throw new InvalidDataException("Land Rush requires the reviewed directory and stock room settings");
            var code = BoundedFile.ReadAllBytes(System.IO.Path.GetFullPath(LandRushIni, directory), 4096);
            if (!Convert.ToHexString(SHA256.HashData(code)).Equals(LandRushSha256, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("Land Rush map code differs from reviewed version");
        }
        else if (!AllowUnsupported && (mode.UnverifiedObjective || mode.SpawnRow is null || mode.MapCodeIni is not null ||
            mode.ForcedOptions is not null || mode.ExtraSpawnOptions || map.ForcedOptions is not null ||
            map.ForcedSpawnOptions is not null))
            throw new InvalidDataException("Unsupported lobby rules require explicit experimental opt-in");
        if (map.FixedSlots is { } expected && !(cfg.FixedAi ?? []).Select(ai => ai?.Slot ?? 0).Order().SequenceEqual(expected))
            throw new InvalidDataException("Reserved AI slots differ from reviewed catalog");
        return map;
    }

    internal void Verify(LobbyMap map, JsonElement actual)
    {
        if (actual.GetProperty("sourceSha256").GetString() != MapSha256 ||
            actual.GetProperty("maxSeats").GetInt32() != map.MaxPlayers ||
            !actual.TryGetProperty("startCells", out var cells) || cells.GetArrayLength() != map.Waypoints.Count)
            throw new InvalidDataException("Catalog map, capacity or start count differs from loaded map");
        if (LandRushIni is not null && (!actual.TryGetProperty("catalogCandidates", out var candidates) ||
            !candidates.EnumerateArray().Any(row => row.GetProperty("source").GetString() == "pkt" &&
                row.GetProperty("modeTags").EnumerateArray().Any(tag => tag.GetString() == "duel"))))
            throw new InvalidDataException("Land Rush requires a retail Duel map");
        var distinct = new HashSet<int>();
        foreach (var cell in cells.EnumerateArray())
        {
            int index = cell.GetProperty("waypoint").GetInt32();
            if (!map.Waypoints.TryGetValue(index, out int packed) || !distinct.Add(packed) ||
                packed % 1000 != cell.GetProperty("x").GetInt32() ||
                packed / 1000 != cell.GetProperty("y").GetInt32())
                throw new InvalidDataException("Catalog start cell differs from loaded map");
        }
    }
}
