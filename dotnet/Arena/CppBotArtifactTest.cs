using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text.Json;

namespace RaArena;

internal static class CppBotArtifactTest
{
    internal static void Run()
    {
        if (RuntimeInformation.ProcessArchitecture != Architecture.X64 ||
            !(OperatingSystem.IsWindows() || OperatingSystem.IsLinux())) return;
        string target = CppBotArtifact.Target;
        string root = Directory.CreateTempSubdirectory("ra-arena-cpp-fixture-").FullName;
        try
        {
            string executable = Path.Combine(root, target == "win-x64" ? "bot.exe" : "bot");
            string metadata = Path.Combine(root, "bot.json"), receipt = Path.Combine(root, "build.json");
            const string validMetadata = """{"language":"cpp","name":"cpp-fixture","version":"0.1","sides":[2,6],"sources":["main.cpp"]}""";
            File.WriteAllText(metadata, validMetadata);
            // Header-only synthetic file, deliberately not executable. This tests
            // artifact parsing, not launch, signatures, or sandbox enforcement.
            byte[] image = ImageHeader(target);
            File.WriteAllBytes(executable, image);
            string hash = Convert.ToHexString(SHA256.HashData(image)).ToLowerInvariant();
            var build = new CppBuildReceipt(1, target, new string('a', 64), hash, "fixture");
            File.WriteAllText(receipt, JsonSerializer.Serialize(build, Program.Json));
            var artifact = CppBotArtifact.Load(root, hash);
            if (!artifact.Metadata.Sides.SequenceEqual([2, 6]) || artifact.Metadata.Name != "cpp-fixture" ||
                artifact.Build.BinarySha256 != hash)
                throw new InvalidOperationException("C++ staged metadata or fingerprint was lost");
            var recorded = build with { SdkSha256 = new string('b', 64), DefinitionSha256 = new string('c', 64) };
            File.WriteAllText(receipt, JsonSerializer.Serialize(recorded, Program.Json));
            var loaded = CppBotArtifact.Load(root);
            if (loaded.Build != recorded || loaded.ReceiptSha256 != Assets.FileHash(receipt))
                throw new InvalidOperationException("C++ receipt fingerprints were lost");
            foreach (var bad in new[] { recorded with { SdkSha256 = null }, recorded with { DefinitionSha256 = null },
                recorded with { SdkSha256 = "bad" }, recorded with { DefinitionSha256 = "bad" } })
            {
                File.WriteAllText(receipt, JsonSerializer.Serialize(bad, Program.Json));
                Reject(() => CppBotArtifact.Load(root), "incomplete C++ SDK fingerprints");
            }
            File.WriteAllText(receipt, JsonSerializer.Serialize(build, Program.Json));
            Reject(() => CppBotArtifact.Load(root, new string('0', 64)), "pinned hash mismatch");
            if (target == "win-x64")
            {
                var excessiveStack = (byte[])image.Clone();
                BinaryPrimitives.WriteUInt64LittleEndian(excessiveStack.AsSpan(160), 8 * 1024 * 1024 + 1);
                string excessiveHash = Convert.ToHexString(SHA256.HashData(excessiveStack)).ToLowerInvariant();
                File.WriteAllBytes(executable, excessiveStack);
                File.WriteAllText(receipt, JsonSerializer.Serialize(build with { BinarySha256 = excessiveHash }, Program.Json));
                Reject(() => CppBotArtifact.Load(root), "PE stack reserve over 8 MiB");
                File.WriteAllBytes(executable, image);
                File.WriteAllText(receipt, JsonSerializer.Serialize(build, Program.Json));
            }
            File.WriteAllText(metadata, validMetadata.Replace("[2,6]", "[2,2]", StringComparison.Ordinal));
            Reject(() => CppBotArtifact.Load(root), "duplicate factions");
            File.WriteAllText(metadata, validMetadata.Replace("main.cpp", "../escape.cpp", StringComparison.Ordinal));
            Reject(() => CppBotArtifact.Load(root), "parent traversal in source path");
            File.WriteAllText(metadata, validMetadata);
            string otherTarget = target == "win-x64" ? "linux-x64" : "win-x64";
            byte[] otherImage = ImageHeader(otherTarget);
            string otherHash = Convert.ToHexString(SHA256.HashData(otherImage)).ToLowerInvariant();
            File.WriteAllBytes(executable, otherImage);
            var foreignBuild = build with { Target = otherTarget, BinarySha256 = otherHash };
            File.WriteAllText(receipt, JsonSerializer.Serialize(foreignBuild, Program.Json));
            Reject(() => CppBotArtifact.Load(root, otherHash), "other platform's target");
            File.WriteAllText(receipt, JsonSerializer.Serialize(foreignBuild with { Target = target }, Program.Json));
            Reject(() => CppBotArtifact.Load(root, otherHash), "other platform's image with matching receipt and pin");
            File.WriteAllText(receipt, JsonSerializer.Serialize(build, Program.Json));
            image[^1] ^= 0xff;
            File.WriteAllBytes(executable, image);
            Reject(() => CppBotArtifact.Load(root), "changed executable bytes");
        }
        finally { Directory.Delete(root, recursive: true); }
    }

    private static byte[] ImageHeader(string target)
    {
        byte[] image = new byte[176];
        if (target == "win-x64")
        {
            "MZ"u8.CopyTo(image);
            BinaryPrimitives.WriteInt32LittleEndian(image.AsSpan(60), 64);
            "PE\0\0"u8.CopyTo(image.AsSpan(64));
            BinaryPrimitives.WriteUInt16LittleEndian(image.AsSpan(68), 0x8664);
            BinaryPrimitives.WriteUInt16LittleEndian(image.AsSpan(84), 88);
            BinaryPrimitives.WriteUInt16LittleEndian(image.AsSpan(86), 2);
            BinaryPrimitives.WriteUInt16LittleEndian(image.AsSpan(88), 0x20b);
            BinaryPrimitives.WriteUInt64LittleEndian(image.AsSpan(160), 8 * 1024 * 1024);
        }
        else
        {
            "\u007fELF\u0002\u0001"u8.CopyTo(image);
            image[16] = 2;
            image[18] = 0x3e;
        }
        return image;
    }

    private static void Reject(Action action, string label)
    {
        try { action(); }
        catch (InvalidDataException) { return; }
        throw new InvalidOperationException($"C++ artifact unexpectedly accepted {label}");
    }
}
