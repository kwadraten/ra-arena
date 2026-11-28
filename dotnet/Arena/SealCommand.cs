using System.Runtime.InteropServices;

namespace RaArena;

internal static class SealCommand
{
    public static string HostStub => Path.Combine(RunOptions.ProjectRoot(), "runtime", "sealed-stubs", RuntimeInformation.RuntimeIdentifier,
        OperatingSystem.IsWindows() ? "SealedBot.exe" : "SealedBot");

    public static void Run(Options opts, bool pack)
    {
        string source = Path.GetFullPath(opts.Required("bot"));
        string target = Path.GetFullPath(opts.Required("out"));
        string? entry = opts.Optional("entry");
        string? name = pack ? null : opts.Optional("name"), version = pack ? null : opts.Optional("version");
        string? stub = pack ? null : opts.Optional("stub");
        opts.CheckUnused();
        if (pack && !Path.GetExtension(target).Equals(".lua", StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Use a .lua output filename for pack");

        var payload = BotSource.Load(source, entry);
        if (pack) BotSource.Pack(payload, target);
        else
        {
            if (name is not null || version is not null)
                payload = new(payload.Metadata with { Name = name ?? payload.Metadata.Name, Version = version ?? payload.Metadata.Version },
                    payload.Entry, payload.DirectoryBot, new SortedDictionary<string, byte[]>(payload.Sources.ToDictionary(p => p.Key, p => p.Value), StringComparer.Ordinal));
            Seal(payload, target, stub ?? HostStub);
        }
        Console.WriteLine(target);
    }

    public static void Seal(BotPayload payload, string target, string stub)
    {
        if (!File.Exists(stub)) throw new ArgumentException("Sealed bot stub not found; see docs/sparring-deployment.md or pass --stub FILE");
        byte[] image = BotSource.ReadFile(stub, 256 * 1024 * 1024);
        SealedSlot.Fill(image, SealedPayload.Seal(payload));
        using var output = new FileStream(target, FileMode.CreateNew, FileAccess.Write);
        output.Write(image);
        if (!OperatingSystem.IsWindows())
            File.SetUnixFileMode(target, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
    }
}
