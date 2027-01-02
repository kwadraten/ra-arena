using System.Diagnostics;
using System.Text.Json;

namespace RaArena;

internal sealed record MapCatalog(string Alias, string Filename, int[] Starts, int[] Rally,
    string? CommunitySha256 = null, bool CommunityMcvRedeploy = true)
{
    private static readonly MapCatalog[] Maps = [
        new("ice", "XMP32S8.MAP", [0, 6], [100, 100]),
        new("hail-mary", "XHAILMARY.MAP", [0, 1], [84, 85]),
        new("egypt", "TOUROFEGYPT.MAP", [1, 4], [66, 66]),
        new("dune", "PCOFDUNE.MAP", [0, 1], [69, 68]),
        new("b2", "XTN04T2.MAP", [0, 1], [88, 88]),
        new("plot", "YiKuaiDi.yrm", [0, 4], [52, 52],
            "e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821"),
        new("plot-ore", "YiKuaiDiOre.yrm", [0, 4], [52, 52],
            "ae35dbad1f3c269edac49dc7008778034cb6752700ff869fb8e2249cf48f85b2", CommunityMcvRedeploy: false),
    ];

    public bool IsRetail => CommunitySha256 is null;

    public static MapCatalog? Find(string? name) => Maps.FirstOrDefault(map =>
        map.Alias.Equals(name, StringComparison.OrdinalIgnoreCase));

    public string CommunityPath(string root)
    {
        string path = Path.Combine(root, "runtime", "maps", Filename);
        if (!File.Exists(path))
            throw new ArgumentException($"Map '{Alias}' needs {path}. See docs/evaluation.md for the required community map.");
        if (!Assets.FileHash(path).Equals(CommunitySha256, StringComparison.Ordinal))
            throw new ArgumentException($"Map '{Alias}' expected SHA-256 {CommunitySha256}: {path}. Use --map FILE for another variant.");
        return path;
    }

    public ArenaConfig Defaults(ArenaConfig config) => config with
    {
        Waypoints = config.ExplicitWaypoints ?? (int[])Starts.Clone(),
        Rally = config.ExplicitRally ?? (int[])Rally.Clone(),
        McvRedeploy = config.McvRedeploy ?? (IsRetail ? null : CommunityMcvRedeploy),
    };
}

// Use the VERA core's MIX implementation (including encrypted indexes), not a
// separate decoder that can drift from the loader's choice of archive entry.
internal static class RetailMap
{
    public static async Task<string> ResolveAsync(string host, string game, string name, string? output,
        CancellationToken ct, bool ra2 = false)
    {
        var info = VeraBackend.StartInfo(host, "retail-map", "--name", name, "--ra2-dir", game);
        if (ra2) info.ArgumentList.Add("--ra2");
        info.RedirectStandardError = true;
        if (output is not null)
        {
            info.ArgumentList.Add("--out");
            info.ArgumentList.Add(output);
        }
        using var process = Process.Start(info) ?? throw new InvalidOperationException("VERA map reader did not start");
        var stdout = process.StandardOutput.ReadToEndAsync(ct);
        var stderr = process.StandardError.ReadToEndAsync(ct);
        try
        {
            await process.WaitForExitAsync(ct);
            if (process.ExitCode != 0)
                throw new ArgumentException($"Could not read retail map {name}: {(await stderr).Trim()}");
            using var json = JsonDocument.Parse(await stdout);
            string? hash = json.RootElement.GetProperty("source_sha256").GetString();
            if (hash is null || hash.Length != 64 || !hash.All(char.IsAsciiHexDigit))
                throw new InvalidDataException("Invalid retail map SHA-256 from VERA map reader");
            return hash;
        }
        finally
        {
            VeraBackend.Stop(process);
        }
    }
}

// Only the stock row is passed to the host. A room never supplies an INI path.
internal sealed record StockLayer(int OriginalRow, string OverrideFile, string OverrideSha256, string[] IncludeSha256)
{
    internal static StockLayer Read(JsonElement data, StockMode selected)
    {
        var layer = data.Deserialize<StockLayer>(Program.Json);
        static bool Digest(string? s) => s is { Length: 64 } && s.All(char.IsAsciiHexDigit);
        if (layer is null || layer.OriginalRow != selected.OriginalRow || layer.OverrideFile != selected.OverrideFile ||
            !Digest(layer.OverrideSha256) || layer.IncludeSha256 is null || !layer.IncludeSha256.All(Digest))
            throw new InvalidDataException($"Invalid VERA stock layer for {selected.Id}");
        return layer;
    }

    internal void Verify(JsonElement effective)
    {
        if (effective.GetProperty("overrideSha256").GetString() != OverrideSha256 ||
            !effective.GetProperty("includeSha256").EnumerateArray().Select(h => h.GetString()).SequenceEqual(IncludeSha256))
            throw new InvalidDataException("Loaded VERA mode layer differs from preflight");
    }
}

// Stock row numbers are stable engine identifiers. External list indexes are unrelated.
internal sealed record StockMode(string Id, int OriginalRow, string Class, string OverrideFile)
{
    private string Domain => Id[..Id.IndexOf(':')];

    public static StockMode Resolve(string id) => id switch
    {
        "ra2:battle" => new(id, 1, "Battle", "MPBattle.ini"),
        "ra2:freeforall" => new(id, 2, "FreeForAll", "MPFreeForAll.ini"),
        "ra2:cooperative" => new(id, 3, "Cooperative", "MPCoop.ini"),
        "ra2:megawealth" => new(id, 5, "ManBattle", "MPMW.ini"),
        "ra2:duel" => new(id, 6, "ManBattle", "MPDuel.ini"),
        "ra2:meatgrind" => new(id, 7, "ManBattle", "MPMeat.ini"),
        "ra2:navalwar" => new(id, 8, "ManBattle", "MPNaval.ini"),
        "yr:battle" => new(id, 1, "Battle", "MPBattleMD.ini"),
        "yr:freeforall" => new(id, 2, "FreeForAll", "MPFreeForAllMD.ini"),
        "yr:cooperative" => new(id, 3, "Cooperative", "MPCoopMD.ini"),
        "yr:megawealth" => new(id, 5, "ManBattle", "MPMWMD.ini"),
        "yr:duel" => new(id, 6, "ManBattle", "MPDuelMD.ini"),
        "yr:meatgrind" => new(id, 7, "ManBattle", "MPMeatMD.ini"),
        "yr:navalwar" => new(id, 8, "ManBattle", "MPNavalMD.ini"),
        "yr:teamgame" => new(id, 9, "Battle", "MPTeamMD.ini"),
        _ => throw new ArgumentException($"Unsupported gameMode '{id}'")
    };

    internal MatchInfo Opening(JsonElement root, ArenaConfig cfg, int seats)
    {
        var effective = root.GetProperty("mode");
        Verify(effective, cfg);
        string name = root.GetProperty("name").GetString() ?? "";
        int width = root.GetProperty("width").GetInt32(), height = root.GetProperty("height").GetInt32();
        string theater = root.GetProperty("theater").GetString() ?? "";
        if (name.Length is < 1 or > 255 || name.Any(c => char.IsControl(c) || c is '/' or '\\'))
            throw new InvalidDataException("Invalid public map name");
        if (width is < 1 or > 512 || height is < 1 or > 512 ||
            theater.Length is < 1 or > 32 || !theater.All(c => char.IsAsciiLetterOrDigit(c) || c == '_'))
            throw new InvalidDataException("Invalid public map dimensions or theater");
        var options = new GameOptions(effective.GetProperty("startingCredits").GetInt32(),
            effective.GetProperty("unitCount").GetInt32(), effective.GetProperty("bases").GetBoolean(),
            effective.GetProperty("techLevel").GetInt32(), effective.GetProperty("shortGame").GetBoolean(),
            effective.GetProperty("superWeapons").GetBoolean(), effective.GetProperty("mcvRedeploy").GetBoolean(),
            effective.GetProperty("allyChangeAllowed").GetBoolean(), effective.GetProperty("buildOffAlly").GetBoolean(),
            effective.GetProperty("shroud").GetBoolean(), effective.GetProperty("fogOfWar").GetBoolean());
        var mode = cfg.LandRush ? new GameModeInfo("cncnet", "landrush", Class, OriginalRow)
                                : new GameModeInfo(Domain, Id[(Domain.Length + 1)..], Class, OriginalRow);
        return new(1, 0, new(name, width, height, "rx-ry", theater), mode,
            seats, "competitor", options, options, "unknown", [], cfg.UnverifiedObjective ? "unknown" : "none",
            cfg.UnverifiedObjective ? [new("custom", "custom", 1, "unknown", "declared")] : []);
    }

    public void Verify(JsonElement? effective, ArenaConfig cfg)
    {
        if (effective is not { ValueKind: JsonValueKind.Object } v ||
            v.GetProperty("namespace").GetString() != Domain ||
            (v.TryGetProperty("landRushSha256", out var pin) ? pin.GetString() : null) !=
                (cfg.LandRush ? LobbySelection.LandRushSha256 : null) ||
            v.GetProperty("originalRow").GetInt32() != OriginalRow ||
            v.GetProperty("class").GetString() != Class || v.GetProperty("overrideFile").GetString() != OverrideFile ||
            !v.TryGetProperty("overrideSha256", out var layer) ||
            layer.GetString() is not { Length: 64 } digest || !digest.All(char.IsAsciiHexDigit) ||
            !v.TryGetProperty("includeSha256", out var includes) || includes.ValueKind != JsonValueKind.Array ||
            includes.EnumerateArray().Any(item => item.GetString() is not { Length: 64 } h || !h.All(char.IsAsciiHexDigit)) ||
            v.GetProperty("startingCredits").GetInt32() != cfg.StartingCredits ||
            v.GetProperty("unitCount").GetInt32() != cfg.UnitCount ||
            v.GetProperty("bases").GetBoolean() != cfg.FullGame ||
            v.GetProperty("shortGame").GetBoolean() != (cfg.ShortGame ?? cfg.FullGame) ||
            v.GetProperty("superWeapons").GetBoolean() != cfg.Superweapons ||
            v.GetProperty("mcvRedeploy").GetBoolean() != (cfg.McvRedeploy ?? false) ||
            v.GetProperty("fogOfWar").GetBoolean() != (cfg.FogOfWar ?? false) ||
            v.GetProperty("crates").GetBoolean() != cfg.Crates ||
            v.GetProperty("shroud").GetBoolean() != cfg.Shroud || v.GetProperty("allyChangeAllowed").GetBoolean())
            throw new InvalidDataException($"Loaded VERA mode or room options differ from {Id}");
    }
}
