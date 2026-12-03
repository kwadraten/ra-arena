using System.Buffers.Binary;

namespace RaArena.Build;

internal static class WinX64BotImage
{
    private const ulong MaxStackBytes = 8 * 1024 * 1024;

    internal static bool IsNative(Stream file)
    {
        Span<byte> dos = stackalloc byte[64];
        if (file.Length < dos.Length) return false;
        file.ReadExactly(dos);
        if (!dos[..2].SequenceEqual("MZ"u8)) return false;

        int offset = BinaryPrimitives.ReadInt32LittleEndian(dos[60..]);
        // PE signature and COFF header (24 bytes), then the PE32+ optional header
        // through SizeOfStackCommit (88 bytes).
        Span<byte> pe = stackalloc byte[112];
        if (offset < dos.Length || offset > file.Length - pe.Length) return false;
        file.Position = offset;
        file.ReadExactly(pe);
        ushort characteristics = BinaryPrimitives.ReadUInt16LittleEndian(pe[22..]);
        if (!pe[..4].SequenceEqual("PE\0\0"u8) ||
            BinaryPrimitives.ReadUInt16LittleEndian(pe[4..]) != 0x8664 ||
            BinaryPrimitives.ReadUInt16LittleEndian(pe[20..]) < 88 ||
            (characteristics & 0x2002) != 0x0002 ||
            BinaryPrimitives.ReadUInt16LittleEndian(pe[24..]) != 0x020b)
            return false;

        ulong reserve = BinaryPrimitives.ReadUInt64LittleEndian(pe[96..]);
        ulong commit = BinaryPrimitives.ReadUInt64LittleEndian(pe[104..]);
        if (reserve > MaxStackBytes || commit > MaxStackBytes)
            throw new InvalidDataException("PE main thread stack exceeds 8 MiB");
        return true;
    }
}
