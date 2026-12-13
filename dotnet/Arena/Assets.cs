using System.Globalization;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace RaArena;

internal static class Assets
{
    private const string Marker = ".ra-arena-runtime.json";
    internal const string LegacyMarker = ".ht-arena-runtime.json";
    internal const string GameExecutable = "gamemd.exe";
    internal const string GameArchive = "ra2md.mix";
    private const string EngineSha256 = "7b8a068535d6af06845edf95ae829b113d00c02909330e16f197426cd7db94b6";
    private static readonly string[] Required = [
        GameExecutable, "ra2.mix", GameArchive, "language.mix", "langmd.mix",
        "syringe.exe", "cncnet-spawner.dll", "ddraw.dll",
    ];
    private static readonly HashSet<string> GameFiles = new(StringComparer.OrdinalIgnoreCase)
    {
        GameExecutable, "game.fnt", "binkw32.dll", "blowfish.dll", "ra2.mix", GameArchive,
        "language.mix", "langmd.mix", "multi.mix", "multimd.mix", "maps01.mix", "maps02.mix",
        "mapsmd03.mix", "movies01.mix", "movmd03.mix", "expandmd01.mix",
    };
    private static bool UpstreamFile(string n) =>
        n is "syringe.exe" or "ddraw.dll" or "cncnet-spawner.dll" or "spawner.xdp" or "spawner2.xdp"
        || n.StartsWith("expandspawn", StringComparison.Ordinal) && n.EndsWith(".mix", StringComparison.Ordinal);

    private const string GameIni = """
        [Intro]
        Play=no
        [MultiPlayer]
        ObserverMode=0
        [Video]
        ScreenWidth=800
        ScreenHeight=600
        Windowed=yes
        Video.Windowed=True
        [Options]
        WriteInstallationPathToRegistry=No
        [Debug]
        SkipCreateAppMutex=yes
        """;

    private const string DrawIni = """
        [ddraw]
        windowed=true
        fullscreen=false
        renderer=gdi
        maxfps=30
        handlemouse=false
        noactivateapp=true
        """;

    public static bool IsWithin(string parent, string child)
    {
        string relative = Path.GetRelativePath(parent, child);
        return relative == "." || !Path.IsPathRooted(relative) && relative != ".."
               && !relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal);
    }

    public static string FileHash(string path)
    {
        using var stream = File.OpenRead(path);
        return Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
    }

    public static string RuntimeHash(string root)
    {
        CheckRuntime(root);
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        foreach (var file in RuntimeFiles(root).OrderBy(f => f.Name, StringComparer.Ordinal))
        {
            hash.AppendData(Encoding.UTF8.GetBytes(file.Name + "\0"));
            hash.AppendData(Convert.FromHexString(FileHash(file.FullName)));
        }
        return Convert.ToHexString(hash.GetHashAndReset()).ToLowerInvariant();
    }

    internal static bool HasRuntimeMarker(string root) =>
        File.Exists(Path.Combine(root, Marker)) || File.Exists(Path.Combine(root, LegacyMarker));

    private static void CheckRuntime(string root)
    {
        if (!HasRuntimeMarker(root))
            throw new ArgumentException("Stage a private YR runtime first; refusing an original installation");
        var names = RuntimeFiles(root).Select(f => f.Name.ToLowerInvariant()).ToHashSet();
        if (Required.Any(name => !names.Contains(name)) ||
            FileHash(Path.Combine(root, GameExecutable)) != EngineSha256)
            throw new ArgumentException("Runtime requires the supported YR 1.001 executable and required files");
        if (Directory.EnumerateFiles(root).Any(f =>
                Path.GetFileName(f).StartsWith("htesport", StringComparison.OrdinalIgnoreCase)))
            throw new ArgumentException("Hongtu-proprietary components cannot be used in the arena runtime");
    }

    private static IEnumerable<FileInfo> RuntimeFiles(string root) =>
        new DirectoryInfo(root).EnumerateFiles().Where(f => GameFiles.Contains(f.Name) ||
            UpstreamFile(f.Name.ToLowerInvariant()) || f.Name.Equals("rulesmd.ini", StringComparison.OrdinalIgnoreCase));

    public static void Stage(string original, string upstream, string output)
    {
        if (IsWithin(original, output) || IsWithin(upstream, output) || Directory.Exists(output))
            throw new ArgumentException("The runtime output must be a new directory outside both sources");
        if (!Directory.Exists(original) || !Directory.Exists(upstream))
            throw new ArgumentException("Both the licensed game directory and the unpacked upstream directory must exist");
        var assets = new DirectoryInfo(original).EnumerateFiles()
            .Where(f => f.Length > 0 && GameFiles.Contains(f.Name))
            .Concat(new DirectoryInfo(upstream).EnumerateFiles()
                .Where(f => f.Length > 0 && UpstreamFile(f.Name.ToLowerInvariant()))).ToArray();
        if (!Required.All(n => assets.Any(f => f.Name.Equals(n, StringComparison.OrdinalIgnoreCase))) ||
            FileHash(assets.Single(f => f.Name.Equals(GameExecutable, StringComparison.OrdinalIgnoreCase)).FullName)
                != EngineSha256)
            throw new ArgumentException("Missing expected YR 1.001 or public runtime files");
        Directory.CreateDirectory(output);
        foreach (var asset in assets)
            asset.CopyTo(Path.Combine(output, asset.Name.ToLowerInvariant()));
        File.WriteAllText(Path.Combine(output, Marker), "{\"format\":1}\n", Encoding.ASCII);
        WriteGameSettings(output);
    }

    public static void ProvisionSeats(string source, string bridge, string[] seats)
    {
        foreach (var path in seats)
            Directory.CreateDirectory(path);
        foreach (var file in RuntimeFiles(source))
        {
            string name = file.Name.ToLowerInvariant();
            PlaceSharedAsset(file.FullName, name, seats, linkSource: name != "rulesmd.ini");
        }
        // Build output and editable rule overrides are snapshotted once per run.
        PlaceSharedAsset(bridge, "arenabridge.dll", seats, linkSource: false);
        foreach (var path in seats)
        {
            File.WriteAllText(Path.Combine(path, Marker), "{\"format\":1}\n", Encoding.ASCII);
            File.WriteAllText(Path.Combine(path, "arena-rich.flag"), "1\n", Encoding.ASCII);
            // Opt the bridge into the trailing harvester cargo column; this
            // controller's parser accepts it. The bridge omits the field
            // without the flag, so controllers predating the column keep
            // parsing the same rows they always did.
            File.WriteAllText(Path.Combine(path, "arena-cargo.flag"), "1\n", Encoding.ASCII);
            File.WriteAllText(Path.Combine(path, "arena-sdk.flag"), "4\n", Encoding.ASCII);
            File.WriteAllText(Path.Combine(path, "arena-gems.flag"), "", Encoding.ASCII);
            WriteGameSettings(path);
        }
    }

    private static void PlaceSharedAsset(string source, string name, string[] seats, bool linkSource)
    {
        // Even if the runtime is on another volume, subsequent seats can link to the first.
        string first = Path.Combine(seats[0], name);
        if (!linkSource || !TryHardLink(source, first))
            File.Copy(source, first);
        foreach (var path in seats.Skip(1))
        {
            string target = Path.Combine(path, name);
            if (!TryHardLink(first, target))
                File.Copy(first, target);
        }
    }

    internal static bool TryHardLink(string source, string target) =>
        OperatingSystem.IsWindows() && (File.GetAttributes(source) & FileAttributes.ReparsePoint) == 0 &&
        CreateHardLinkW(target, source, IntPtr.Zero);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CreateHardLinkW(string newFileName, string existingFileName, IntPtr reserved);

    private static void WriteGameSettings(string directory)
    {
        File.WriteAllText(Path.Combine(directory, "ra2md.ini"), GameIni + "\n", Encoding.ASCII);
        File.WriteAllText(Path.Combine(directory, "ddraw.ini"), DrawIni + "\n", Encoding.ASCII);
    }

    public static int[] ReserveLoopbackPorts()
    {
        using var first = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp);
        using var second = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp);
        first.Bind(new IPEndPoint(IPAddress.Any, 0));
        second.Bind(new IPEndPoint(IPAddress.Any, 0));
        return [((IPEndPoint)first.LocalEndPoint!).Port, ((IPEndPoint)second.LocalEndPoint!).Port];
    }

    public static void PrepareSeat(string root, MapInput map, ArenaConfig cfg, Round round,
                                   int[] ports, int i)
    {
        foreach (var file in Directory.EnumerateFiles(root))
        {
            string name = Path.GetFileName(file).ToLowerInvariant();
            if (name is "arena-command.txt" or "arena-view.txt" or "arena-view.tmp" or "stats.dmp"
                or "arena-native.log" or "except.txt" ||
                name.StartsWith(".arena-command-", StringComparison.Ordinal) ||
                name.StartsWith("sync", StringComparison.Ordinal) && name.EndsWith(".txt", StringComparison.Ordinal))
                File.Delete(file);
        }
        WriteGameSettings(root);
        File.WriteAllBytes(Path.Combine(root, "spawnmap.ini"), map.Bytes);
        File.WriteAllText(Path.Combine(root, "spawn.ini"), SpawnText(cfg, round, ports, i), Encoding.ASCII);
    }

    internal static string SpawnText(ArenaConfig cfg, Round round, int[] ports, int i) =>
        FormattableString.Invariant($"""
        [Settings]
        Name=Arena{i + 1}
        Scenario=spawnmap.ini
        UIGameMode=Battle
        UIMapName=Arena
        PlayerCount={(cfg.Skirmish ? 1 : 2)}
        AIPlayers={(cfg.Skirmish ? 1 : 0)}
        Side={cfg.Side}
        Color={i}
        IsSpectator=No
        GameID={round.GameId}
        Seed={round.Seed}
        Port={ports[i]}
        Host={(i == 0 ? "Yes" : "No")}
        GameMode=1
        GameSpeed={cfg.GameSpeed}
        Credits={cfg.StartingCredits}
        UnitCount={cfg.UnitCount}
        Bases={(cfg.FullGame ? "Yes" : "No")}
        ShortGame={((cfg.ShortGame ?? cfg.FullGame) ? "Yes" : "No")}
        FogOfWar={(cfg.FogOfWar == true ? "Yes" : "No")}
        DefeatedBecomesObserver=No
        CoachMode=No
        DisableChat=Yes
        Ra2Mode=No
        AlliesAllowed=No
        Crates={(cfg.Crates ? "Yes" : "No")}
        Superweapons={(cfg.FullGame && cfg.Superweapons ? "Yes" : "No")}
        MCVRedeploy={(cfg.FullGame && cfg.McvRedeploy == true ? "Yes" : "No")}
        Protocol=2
        FrameSendRate=4
        WriteStatistics=Yes

        {OpponentText(cfg, ports, i)}
        [SpawnLocations]
        Multi1={round.Waypoint(cfg, 0)}
        Multi2={round.Waypoint(cfg, 1)}

        """).ReplaceLineEndings("\r\n");

    private static string OpponentText(ArenaConfig cfg, int[] ports, int seat) =>
        cfg.NativeAiSide is { } side ? FormattableString.Invariant($"""
        [HouseCountries]
        Multi2={side}
        [HouseColors]
        Multi2=1
        [HouseHandicaps]
        Multi2=0

        """) : FormattableString.Invariant($"""
        [Other1]
        Name=Arena{2 - seat}
        Side={cfg.Side}
        Color={1 - seat}
        IsSpectator=No
        Ip=127.0.0.1
        Port={ports[1 - seat]}

        """);

    public static void WriteJson(string path, object data)
    {
        using var stream = new FileStream(path, FileMode.CreateNew, FileAccess.Write);
        JsonSerializer.Serialize(stream, data, new JsonSerializerOptions(Program.Json) { WriteIndented = true });
    }
}

internal sealed record MapInput(byte[] Bytes, string Hash)
{
    private static readonly Regex Section = new(@"(?im)^[ \t]*\[[^\]\r\n]+\][ \t]*\r?$");

    public static MapInput Read(string path, int[] required)
    {
        using var file = File.OpenRead(path);
        if (file.Length is < 1 or > 32_000_000)
            throw new ArgumentException("Invalid map size");
        var bytes = new byte[(int)file.Length];
        file.ReadExactly(bytes);
        string text = Encoding.Latin1.GetString(bytes);
        var range = WaypointSection(text);
        foreach (int number in required)
            if (WaypointRegex(number).Matches(text[range]).Count != 1)
                throw new ArgumentException($"The map needs exactly one starting waypoint {number}");
        return new(bytes, Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant());
    }

    private static Range WaypointSection(string input)
    {
        var sections = Section.Matches(input);
        int index = -1;
        for (int i = 0; i < sections.Count; i++)
        {
            if (!sections[i].Value.Trim().Equals("[Waypoints]", StringComparison.OrdinalIgnoreCase))
                continue;
            if (index >= 0)
                throw new ArgumentException("Map has repeated [Waypoints] sections");
            index = i;
        }
        if (index < 0)
            throw new ArgumentException("Map has no [Waypoints] section");
        return (sections[index].Index + sections[index].Length)..(index + 1 < sections.Count
            ? sections[index + 1].Index : input.Length);
    }

    private static Regex WaypointRegex(int n) => new($@"(?m)^([ \t]*{n}[ \t]*=[ \t]*)[0-9]+(?=[ \t]*(?:;[^\r\n]*)?\r?$)");

    public static (int X, int Y) Point(string value)
    {
        if (value.Split(',') is not [var sx, var sy] || !int.TryParse(sx, out int x) ||
            !int.TryParse(sy, out int y) || x is < 0 or > 511 || y is < 0 or > 511)
            throw new ArgumentException("Expected X,Y coordinates in 0..511");
        return (x, y);
    }

    public static void Derive(string source, string outPath, (int X, int Y) one, (int X, int Y) two)
    {
        if (one == two)
            throw new ArgumentException("Starting waypoints must differ");
        var map = Read(source, [0, 1]);
        string text = Encoding.Latin1.GetString(map.Bytes);
        var (start, length) = WaypointSection(text).GetOffsetAndLength(text.Length);
        string waypoints = WaypointRegex(0).Replace(text.Substring(start, length),
            m => m.Groups[1].Value + (one.Y * 1000 + one.X).ToString(CultureInfo.InvariantCulture));
        waypoints = WaypointRegex(1).Replace(waypoints,
            m => m.Groups[1].Value + (two.Y * 1000 + two.X).ToString(CultureInfo.InvariantCulture));
        using var output = new FileStream(outPath, FileMode.CreateNew, FileAccess.Write);
        output.Write(Encoding.Latin1.GetBytes(text[..start] + waypoints + text[(start + length)..]));
    }
}
