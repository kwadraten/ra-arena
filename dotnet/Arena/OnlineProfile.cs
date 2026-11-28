using System.ComponentModel;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace RaArena;

internal static class OnlineProfile
{
    private const string Bridge = "ArenaBridge.dll";
    private const string Flag = "arena-online.flag";
    private const string Definitions = "Resources/ClientDefinitions.ini";
    private const string Receipt = "ra-arena-online-backup/install.json";
    private const string Backup = "ra-arena-online-backup/ClientDefinitions.ini";
    private sealed record InstallReceipt(string BridgeHash, string? OriginalHash, string? InstalledHash);

    internal static void Install(string root, string bridge)
    {
        CheckRoot(root);
        RequireIdle(root);
        if (!File.Exists(bridge)) throw new ArgumentException("Build the current ArenaBridge.dll before installing");
        string receipt = Path.Combine(root, Receipt), definitions = Path.Combine(root, Definitions);
        foreach (string entry in new[] { Path.GetDirectoryName(receipt)!, Path.Combine(root, Bridge), Path.Combine(root, Flag) })
            if (Path.Exists(entry)) throw new ArgumentException($"Preserve or restore the existing {Path.GetFileName(entry)} first");
        byte[]? original = null, patched = null;
        if (File.Exists(definitions))
        {
            CheckNoLink(Path.GetDirectoryName(definitions)!);
            CheckNoLink(definitions);
            original = File.ReadAllBytes(definitions);
            string text = new UTF8Encoding(false, true).GetString(original);
            patched = Encoding.UTF8.GetBytes(PatchDefinitions(text));
        }
        else if (!IsStaged(root))
            throw new ArgumentException("Use a dedicated YR client copy or an Arena-staged runtime");

        byte[] dll = File.ReadAllBytes(bridge);
        if (dll.AsSpan().IndexOf("arena-online-seat.txt\0"u8) < 0 || dll.AsSpan().IndexOf("arena-online-active.txt\0"u8) < 0)
            throw new InvalidDataException("ArenaBridge.dll lacks the online seat gate; rebuild it from the current source");
        Directory.CreateDirectory(Path.GetDirectoryName(receipt)!);
        if (original is not null) Put(Path.Combine(root, Backup), original, replace: false);
        Assets.WriteJson(receipt, new InstallReceipt(Hash(dll), original is null ? null : Hash(original), patched is null ? null : Hash(patched)));
        Put(Path.Combine(root, Flag), [], replace: false);
        Put(Path.Combine(root, Bridge), dll, replace: false);
        if (patched is not null) Put(definitions, patched, replace: true);
    }

    internal static bool IsStaged(string root) => File.Exists(Path.Combine(root, ".ra-arena-runtime.json")) ||
        File.Exists(Path.Combine(root, ".ht-arena-runtime.json"));

    internal static void Restore(string root)
    {
        CheckRoot(root);
        RequireIdle(root);
        string receipt = Path.Combine(root, Receipt), bridge = Path.Combine(root, Bridge), flag = Path.Combine(root, Flag);
        var state = ReadReceipt(root);
        string definitions = Path.Combine(root, Definitions), backup = Path.Combine(root, Backup);
        RequireHashOrAbsent(bridge, state.BridgeHash);
        RequireHashOrAbsent(flag, Hash([]));
        if (state.OriginalHash is { } original)
        {
            CheckNoLink(Path.GetDirectoryName(definitions)!);
            CheckNoLink(definitions);
            CheckNoLink(backup);
            byte[] bytes = File.ReadAllBytes(backup);
            string hash = Assets.FileHash(definitions);
            if (Hash(bytes) != original || hash != original && hash != state.InstalledHash)
                throw new InvalidDataException("Client definitions or backup changed; restore the original manually");
            if (hash != original) Put(definitions, bytes, replace: true);
        }
        File.Delete(bridge);
        File.Delete(flag);
        File.Move(receipt, Path.ChangeExtension(receipt, ".restored.json"));
    }

    internal static void Verify(string root)
    {
        CheckRoot(root);
        var receipt = ReadReceipt(root);
        string bridge = Path.Combine(root, Bridge), flag = Path.Combine(root, Flag);
        CheckNoLink(bridge);
        CheckNoLink(flag);
        if (Assets.FileHash(bridge) != receipt.BridgeHash || new FileInfo(flag).Length != 0)
            throw new InvalidDataException("The installed online bridge or marker has changed");
        if (receipt.InstalledHash is { } installed && Assets.FileHash(Path.Combine(root, Definitions)) != installed)
            throw new InvalidDataException("Client definitions changed after installation");
    }

    internal static string PatchDefinitions(string text)
    {
        var sections = Regex.Matches(text, @"(?im)^[\uFEFF \t]*\[([^\r\n\]]+)\][ \t]*(?:;[^\r\n]*)?\r?$");
        var settings = sections.Cast<Match>().Where(m => m.Groups[1].Value.Trim().Equals("Settings", StringComparison.OrdinalIgnoreCase)).ToArray();
        if (settings is not [var header]) throw new InvalidDataException("Expected one client [Settings] section");
        int start = header.Index + header.Length;
        int end = sections.Cast<Match>().FirstOrDefault(m => m.Index > header.Index)?.Index ?? text.Length;
        string block = text[start..end];
        var launch = Regex.Matches(block, @"(?im)^[ \t]*GameExecutableNames[ \t]*=[ \t]*Syringe\.exe[ \t]*\r?$");
        var parameter = Regex.Matches(block, @"(?im)^[ \t]*ExtraCommandLineParams[ \t]*=[ \t]*([^\r\n]+)");
        bool usesLauncher = Regex.IsMatch(block, @"(?im)^[ \t]*GameLauncherExecutableName[ \t]*=[ \t]*\S");
        if (usesLauncher || launch.Count != 1 || parameter.Count != 1 ||
            !parameter[0].Groups[1].Value.Contains("-i=CnCNet-Spawner.dll", StringComparison.OrdinalIgnoreCase) ||
            parameter[0].Groups[1].Value.Contains(Bridge, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Expected the official Syringe/ExtraCommandLineParams client layout");
        return text.Insert(start + parameter[0].Groups[1].Index, "-i=ArenaBridge.dll ");
    }

    private static InstallReceipt ReadReceipt(string root)
    {
        string file = Path.Combine(root, Receipt);
        CheckNoLink(Path.GetDirectoryName(file)!);
        CheckNoLink(file);
        return JsonSerializer.Deserialize<InstallReceipt>(File.ReadAllBytes(file), Program.Json)
            ?? throw new InvalidDataException("Missing Arena online install receipt");
    }

    private static void RequireHashOrAbsent(string path, string hash)
    {
        if (!Path.Exists(path)) return;
        CheckNoLink(path);
        if (Assets.FileHash(path) != hash) throw new InvalidDataException($"Preserving modified {Path.GetFileName(path)}");
    }

    private static string Hash(byte[] bytes) => Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes)).ToLowerInvariant();

    private static void Put(string path, byte[] data, bool replace)
    {
        string temp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            using (var file = new FileStream(temp, FileMode.CreateNew, FileAccess.Write)) file.Write(data);
            File.Move(temp, path, replace);
        }
        finally { File.Delete(temp); }
    }

    private static void CheckRoot(string root)
    {
        if (!Directory.Exists(root) || Path.GetPathRoot(root)?.TrimEnd('\\') == root.TrimEnd('\\'))
            throw new ArgumentException("--game-dir must be an existing dedicated game directory");
        CheckNoLink(root);
    }

    private static void CheckNoLink(string path)
    {
        if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
            throw new ArgumentException($"Refusing linked path {path}");
    }

    internal static void RequireIdle(string root)
    {
        foreach (var process in Process.GetProcesses())
            using (process)
            {
                if (process.Id == Environment.ProcessId) continue;
                string? path;
                try { path = process.MainModule?.FileName; }
                catch (Exception e) when (e is Win32Exception or InvalidOperationException or NotSupportedException) { continue; }
                if (path is not null && Assets.IsWithin(root, path))
                    throw new InvalidOperationException("Close processes running from this game directory before changing its profile");
            }
    }
}
