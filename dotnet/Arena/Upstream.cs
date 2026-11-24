using System.IO.Compression;
using System.Security.Cryptography;

namespace RaArena;

internal static class Upstream
{
    private const int MaxArchiveBytes = 8_000_000;
    private sealed record Release(string Archive, string Repository, string Tag,
                                  string Asset, string Sha256, string Member)
    {
        public string Url => $"https://github.com/{Repository}/releases/download/{Tag}/{Asset}";
    }

    private static readonly Release[] Releases = [
        new("spawner.zip", "CnCNet/yrpp-spawner", "v0.0.0.17", "CnCNet-Spawner-v0.0.0.17.zip",
            "41b61d590fc48c28924f0d3b8a5655f78fb7ee9efa4a02b0061f2b99acc99f1c", "CnCNet-Spawner.dll"),
        new("syringe.zip", "Phobos-developers/SyringeEx", "v0.1.0.4", "Syringe-v0.1.0.4.zip",
            "0cbc8723c7f0c6ba0c91bf6f0cd6945f6afe533b7a60c0c09c625c10bb2d9f88", "Syringe.exe"),
        new("ddraw.zip", "FunkyFr3sh/cnc-ddraw", "v7.1.0.0", "cnc-ddraw.zip",
            "0b13ab89a64c9918189b1dadd449ef6ed3cb3b7b19cabd96d8adbd95505bb908", "ddraw.dll"),
    ];

    public static async Task ProvisionAsync(string output, string? archives)
    {
        if (Directory.Exists(output) || File.Exists(output))
            throw new ArgumentException("The upstream output must be a new directory");
        using var client = archives is null ? new HttpClient
        {
            Timeout = TimeSpan.FromSeconds(25),
            MaxResponseContentBufferSize = MaxArchiveBytes,
        } : null;
        var payload = new Dictionary<string, byte[]>();
        foreach (var release in Releases)
        {
            byte[] bytes = client is null
                ? ReadArchive(Path.Combine(archives!, release.Archive))
                : await DownloadAsync(client, release);
            if (!SHA256.HashData(bytes).AsSpan().SequenceEqual(Convert.FromHexString(release.Sha256)))
                throw new InvalidDataException($"Public artifact digest mismatch: {release.Asset}");
            using var zip = new ZipArchive(new MemoryStream(bytes, writable: false), ZipArchiveMode.Read);
            var member = zip.GetEntry(release.Member)
                ?? throw new InvalidDataException($"Missing {release.Member} in {release.Asset}");
            using var entry = member.Open();
            using var buffer = new MemoryStream();
            entry.CopyTo(buffer);
            payload.Add(release.Member, buffer.ToArray());
        }

        // Only publish after every archive has been verified and unpacked successfully.
        Directory.CreateDirectory(output);
        foreach (var (name, bytes) in payload)
        {
            using var file = new FileStream(Path.Combine(output, name), FileMode.CreateNew, FileAccess.Write);
            file.Write(bytes);
        }
    }

    private static byte[] ReadArchive(string path)
    {
        using var file = File.OpenRead(path);
        if (file.Length is < 1 or > MaxArchiveBytes)
            throw new InvalidDataException($"Invalid public artifact size: {path}");
        var bytes = new byte[(int)file.Length];
        file.ReadExactly(bytes);
        return bytes;
    }

    private static async Task<byte[]> DownloadAsync(HttpClient client, Release release)
    {
        try
        {
            return await client.GetByteArrayAsync(release.Url);
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException)
        {
            throw new IOException($"Could not download {release.Url}: {ex.Message}", ex);
        }
    }
}
