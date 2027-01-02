using System.Text.Json;

namespace RaArena;

internal static class GameDir
{
    private const string ConfigFile = "arena.local.json";

    // Arena commands are run from the project root, like the other default paths.
    public static string Resolve(string? cliValue, string? projectRoot = null, bool? ra2 = false)
    {
        projectRoot ??= Directory.GetCurrentDirectory();
        string configured = cliValue
            ?? Environment.GetEnvironmentVariable("RA_ARENA_GAME_DIR")
            ?? Environment.GetEnvironmentVariable("RA2_DIR")
            ?? ReadLocal(projectRoot)
            ?? throw new ArgumentException("Retail game directory is not configured. Pass --game DIR, " +
                "set RA_ARENA_GAME_DIR or RA2_DIR, or set gameDir in arena.local.json at the project root.");

        if (string.IsNullOrWhiteSpace(configured))
            throw new ArgumentException("The configured retail game directory is empty.");
        string directory = Path.GetFullPath(configured, projectRoot);
        if (!Directory.Exists(directory))
            throw new ArgumentException($"Retail game directory does not exist: {directory}");

        var files = Directory.EnumerateFiles(directory).Select(Path.GetFileName)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);
        if (ra2 == true || (ra2 is null && files.Contains("ra2.mix")))
        {
            if (!files.Contains("ra2.mix"))
                throw new ArgumentException($"Original RA2 requires ra2.mix in {directory}");
            return directory;
        }
        if (!files.Contains(Assets.GameExecutable) || !files.Contains(Assets.GameArchive))
            throw new ArgumentException($"Retail YR game directory must contain {Assets.GameExecutable} " +
                $"and {Assets.GameArchive}: {directory}");
        return directory;
    }

    private static string? ReadLocal(string projectRoot)
    {
        try
        {
            string json = File.ReadAllText(Path.Combine(projectRoot, ConfigFile));
            return JsonSerializer.Deserialize<LocalConfig>(json, Program.Json)?.GameDir
                ?? throw new JsonException("Expected an object with a string gameDir.");
        }
        catch (FileNotFoundException)
        {
            return null;
        }
        catch (JsonException ex)
        {
            throw new JsonException($"Invalid {ConfigFile}: {ex.Message}", ex);
        }
    }

    private sealed record LocalConfig(string? GameDir);
}
