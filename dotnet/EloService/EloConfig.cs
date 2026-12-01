using System.Text.Json;

namespace RaArenaElo;

public sealed class EloConfig
{
    public string DataDir { get; set; } = "elo-data";
    // Organizer-controlled staging root for official C++ bots (bot.json +
    // schemaVersion 1 win-x64 build.json + matching native bot.exe). Existing
    // configs keep working by pointing botsDir at their staging root; unbuilt
    // source trees and bare executables are rejected by discovery.
    public string BotsDir { get; set; } = "runtime/cpp-bots";
    // Official Elo input is opt-in: must be exactly "cpp". A config written for
    // an older format (missing or other value) is rejected loudly instead of being
    // silently re-interpreted as a C++ staging root.
    public string? BotKind { get; set; }
    public string? ArenaExe { get; set; }
    public string Mode { get; set; } = "ffa"; // "1v1" or "ffa"
    public int SeatsPerMatch { get; set; } = 7;
    public string Map { get; set; } = "plot";
    public string Rules { get; set; } = "full";
    public int StartingCredits { get; set; } = 10000;
    public int MaxGameMinutes { get; set; } = 35;
    public int IntervalFrames { get; set; } = 16;
    public int BotMs { get; set; } = 600;
    public int BotWallMs { get; set; } = 4000;
    public int WorkerMemoryMb { get; set; } = 256;
    public int RayonThreads { get; set; } = 2;
    public double InitialElo { get; set; } = 1500.0;
    public double KFactor { get; set; } = 32.0;
    public int SnapshotIntervalMinutes { get; set; } = 60;
    public int SnapshotEveryMatches { get; set; } = 10;
    public string? HttpPrefix { get; set; } = "http://localhost:8090/";
    public List<string> BotAllowlist { get; set; } = [];
    public List<string> BotDenylist { get; set; } = [];

    public static EloConfig LoadOrDefault(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
            return new EloConfig();
        string json = File.ReadAllText(path);
        return JsonSerializer.Deserialize<EloConfig>(json, EloJson.Options)
               ?? throw new InvalidDataException($"Invalid config JSON: {path}");
    }
}

public static class EloJson
{
    public static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = true,
    };

    public static readonly JsonSerializerOptions CompactOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = false,
    };
}

public sealed class BotRating
{
    public string Bot { get; set; } = "";
    public double Elo { get; set; } = 1500.0;
    public int Matches { get; set; }
    public int Wins { get; set; }
    public int Draws { get; set; }
    public int Losses { get; set; }
    public int Invalid { get; set; }
    public DateTimeOffset LastMatchAt { get; set; } = DateTimeOffset.MinValue;
}

public sealed class EloState
{
    public int CurrentEpoch { get; set; }
    public int TotalMatches { get; set; }
    public int MatchesSinceSnapshot { get; set; }
    public DateTimeOffset LastSnapshotAt { get; set; } = DateTimeOffset.UtcNow;
    public Dictionary<string, BotRating> Bots { get; set; } = new(StringComparer.Ordinal);
}

public sealed class MatchRecord
{
    public string MatchId { get; set; } = "";
    public DateTimeOffset Timestamp { get; set; }
    public string Mode { get; set; } = "";
    public string Map { get; set; } = "";
    public int Seed { get; set; }
    public string Status { get; set; } = "";
    public bool Ranked { get; set; }
    public string? Reason { get; set; }
    public string? StateHash { get; set; }
    public int GameTimeFrames { get; set; }
    public double GameTimeSeconds { get; set; }
    public double WallSeconds { get; set; }
    public List<string> Participants { get; set; } = [];
    public List<string> Winners { get; set; } = [];
    public Dictionary<string, double> EloBefore { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, double> EloAfter { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, double> EloDelta { get; set; } = new(StringComparer.Ordinal);
    public string? ReplayPath { get; set; }
    public long ReplayBytes { get; set; }
}

public sealed class SnapshotEntry
{
    public int Rank { get; set; }
    public int? PrevRank { get; set; }
    public int? RankDelta { get; set; }
    public bool IsNew { get; set; }
    public string Bot { get; set; } = "";
    public double Elo { get; set; }
    public double EloDelta { get; set; }
    public int Matches { get; set; }
    public int PeriodMatches { get; set; }
    public int Wins { get; set; }
    public int PeriodWins { get; set; }
    public int Draws { get; set; }
    public int Losses { get; set; }
    public string? HighlightWinMatchId { get; set; }
    public string? HighlightWinReplay { get; set; }
    public string? HighlightLossMatchId { get; set; }
    public string? HighlightLossReplay { get; set; }
}

public sealed class LeaderboardSnapshot
{
    public int Epoch { get; set; }
    public DateTimeOffset CreatedAt { get; set; }
    public DateTimeOffset PeriodStart { get; set; }
    public int PeriodMatchCount { get; set; }
    public int TotalMatchCount { get; set; }
    public string Mode { get; set; } = "";
    public string Map { get; set; } = "";
    public List<SnapshotEntry> Rankings { get; set; } = [];
}
