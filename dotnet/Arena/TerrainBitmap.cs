using System.Buffers;
using System.Buffers.Binary;
using System.Text;

namespace RaArena;

// Encodes exactly the terrain projected for this seat, including sample gaps.
internal static class TerrainBitmap
{
    internal static byte[]? TryEncode(TerrainCell[] cells)
    {
        if (cells.Length == 0) return new byte[8];
        if (cells.Length > 4096) return null;
        int left = 511, top = 511, right = 0, bottom = 0, previous = -1;
        foreach (var cell in cells)
        {
            int key = cell.Y * 512 + cell.X;
            if ((uint)cell.X >= 512 || (uint)cell.Y >= 512 || (uint)cell.Kind > 11 || key <= previous)
                return null;
            previous = key;
            left = Math.Min(left, cell.X);
            top = Math.Min(top, cell.Y);
            right = Math.Max(right, cell.X);
            bottom = Math.Max(bottom, cell.Y);
        }
        int width = right - left + 1, height = bottom - top + 1;
        int maskSize = (width * height + 7) / 8;
        var bitmap = new byte[8 + maskSize];
        BinaryPrimitives.WriteUInt16LittleEndian(bitmap.AsSpan(0), (ushort)left);
        BinaryPrimitives.WriteUInt16LittleEndian(bitmap.AsSpan(2), (ushort)top);
        BinaryPrimitives.WriteUInt16LittleEndian(bitmap.AsSpan(4), (ushort)width);
        BinaryPrimitives.WriteUInt16LittleEndian(bitmap.AsSpan(6), (ushort)height);
        var payload = new ArrayBufferWriter<byte>(bitmap.Length + cells.Length);
        foreach (var cell in cells)
        {
            int index = (cell.Y - top) * width + cell.X - left;
            bitmap[8 + index / 8] |= (byte)(1 << (index % 8));
        }
        payload.Write(bitmap);
        foreach (var cell in cells)
        {
            int flags = cell.Kind | (cell.Gems.HasValue ? 0x10 : 0) | (cell.Gems == true ? 0x20 : 0) |
                        (cell.Object is not null ? 0x40 : 0) | (cell.Overlay is not null ? 0x80 : 0);
            WriteByte(payload, (byte)flags);
            if (cell.Object is { } obj) WriteToken(payload, obj);
            if (cell.Overlay is { } overlay) WriteToken(payload, overlay);
        }
        return payload.WrittenSpan.ToArray();
    }

    private static void WriteToken(ArrayBufferWriter<byte> payload, string token)
    {
        if (token.Length is < 1 or > 23 || token.Any(c => c is < '!' or > '~'))
            throw new InvalidDataException("Invalid grid token");
        WriteByte(payload, (byte)token.Length);
        payload.Advance(Encoding.ASCII.GetBytes(token, payload.GetSpan(token.Length)));
    }

    private static void WriteByte(ArrayBufferWriter<byte> payload, byte value)
    {
        payload.GetSpan(1)[0] = value;
        payload.Advance(1);
    }
}
