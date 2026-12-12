using System.Security.Cryptography;

namespace RaArena;

// The host chooses the worker. A seat supplies only its bounded module bytes.
internal sealed record WasmSnapshot(string Worker, string WorkerHash, byte[] Bytes, string ModuleHash, WasmBuild? Build)
{
    public static WasmSnapshot Load(BotSpec spec)
    {
        var worker = Path.Combine(RunOptions.ProjectRoot(), "target", "release", "ra-arena-wasm-worker.exe");
        if (!File.Exists(worker))
            throw new InvalidOperationException("Build ra-arena-wasm-worker in the release profile before running WASM seats");
        byte[] module = BoundedFile.ReadAllBytes(spec.Path, 8 << 20);
        if (!module.AsSpan().StartsWith("\0asm\u0001\0\0\0"u8))
            throw new InvalidDataException("Expected a WebAssembly v1 module");
        string hash = Convert.ToHexString(SHA256.HashData(module)).ToLowerInvariant();
        if (spec.Sha256 is not null && !hash.Equals(spec.Sha256, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("WASM module SHA-256 mismatch");
        using var image = File.OpenRead(worker);
        string workerHash = Convert.ToHexString(SHA256.HashData(image)).ToLowerInvariant();
        return new(worker, workerHash, module, hash, spec.ReceiptSha256 is { } pin
            ? WasmBuild.Read(spec.Path, pin, hash, workerHash) : null);
    }
}

// A pinned local reproduction record, never a ranking credential.
internal sealed record WasmBuild(int Version, string Abi, string Profile, string SourceSha256,
    string SdkSha256, string DefinitionSha256, string ModuleSha256, string WorkerSha256,
    string MoonSha256, string CompilerSha256, string Toolchain)
{
    internal static WasmBuild Read(string path, string pin, string module, string worker)
    {
        var raw = BoundedFile.ReadAllBytes(Path.Combine(Path.GetDirectoryName(Path.GetFullPath(path))!, "build.json"), 8192);
        if (!Convert.ToHexString(SHA256.HashData(raw)).Equals(pin, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("WASM receipt digest mismatch");
        var build = System.Text.Json.JsonSerializer.Deserialize<WasmBuild>(raw, Program.Json);
        if (build is not { Version: 1, Abi: "vera:sim@1.0", Profile: "moonbit-wasm-release", Toolchain.Length: > 0 and <= 128 } ||
            build.Toolchain.Any(c => !char.IsAscii(c) || char.IsControl(c)) ||
            build.ModuleSha256 != module || build.WorkerSha256 != worker ||
            new[] { build.SourceSha256, build.CompilerSha256, build.MoonSha256 }.Any(
                h => h is not { Length: 64 } || !h.All(c => char.IsAsciiHexDigit(c) && !char.IsUpper(c))))
            throw new InvalidDataException("Invalid or incompatible WASM receipt");

        string sdk = Path.Combine(RunOptions.ProjectRoot(), "examples", "moonbit-sdk");
        string Digest(string file) => Convert.ToHexString(SHA256.HashData(
            BoundedFile.ReadAllBytes(Path.Combine(sdk, file), 4 << 20))).ToLowerInvariant();
        string[] files = ["abi.mbt", "moon.mod", "moon.pkg", "opening/moon.pkg", "sdk.mbt"];
        string index = string.Concat(files.Select(name => $"{Digest(name)}  {name}\n"));
        if (build.DefinitionSha256 != Digest("arena.toml") ||
            build.SdkSha256 != Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(index))).ToLowerInvariant())
            throw new InvalidDataException("Local MoonBit SDK differs from pinned build");
        return build;
    }
}
