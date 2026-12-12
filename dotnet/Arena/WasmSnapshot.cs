using System.Security.Cryptography;

namespace RaArena;

// The host chooses the worker. A seat supplies only its bounded module bytes.
internal sealed record WasmSnapshot(string Worker, string WorkerHash, byte[] Bytes, string ModuleHash)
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
        return new(worker, Convert.ToHexString(SHA256.HashData(image)).ToLowerInvariant(), module, hash);
    }
}
