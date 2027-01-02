using System.Buffers.Binary;
using System.IO.Compression;

namespace RaArena;

// Draw directly on the viewer's BGRA buffer. A fixed pixel font keeps label
// metrics identical on headless Linux and Windows without installed fonts.
internal sealed class FrameCanvas(byte[] bgra, int width, int height)
{
    private static readonly uint[] Colors =
        [0x72ddff, 0xff9682, 0xbfacff, 0x9bea82, 0xffce68, 0xff9bdf, 0x68fddd, 0xffffff];
    private readonly List<(int Left, int Top, int Right, int Bottom)> _occupied = [];

    internal void Caption(string text) => Place(12, 10, text, 0xffffff, [0, 0, width, height], [0]);

    internal bool Label(FrameCommand.VisibleObject obj, double[] viewport)
    {
        if (obj.Seat is < 1 or > 8 || obj.Screen is not [var x, var y])
            throw new InvalidDataException("Invalid seat or screen position");
        string text = $"P{obj.Seat} {obj.Type}  {obj.Hp} HP  ({obj.Cell[0]},{obj.Cell[1]})";
        return Place(x, y, text, Colors[obj.Seat - 1], viewport, obj.Mobile ? [-36, 10] : [-58, 18]);
    }

    private bool Place(double x, double y, string text, uint color, double[] area, ReadOnlySpan<int> offsets)
    {
        int left = Math.Max(0, (int)Math.Ceiling(area[0])), top = Math.Max(0, (int)Math.Ceiling(area[1]));
        int right = Math.Min(width, (int)Math.Floor(area[0] + area[2]));
        int bottom = Math.Min(height, (int)Math.Floor(area[1] + area[3]));
        int w = text.Sum(Advance) + 10;
        const int h = 22;
        if (w > right - left || x < left || x >= right) return false;
        int a = Math.Clamp((int)Math.Round(x - w / 2d), left, right - w);
        foreach (int offset in offsets)
        {
            int b = (int)Math.Round(y + offset);
            if (b < top || b + h > bottom ||
                _occupied.Any(r => a < r.Right && a + w > r.Left && b < r.Bottom && b + h > r.Top)) continue;
            _occupied.Add((a, b, a + w, b + h));
            Draw(a + 5, b + 4, text, 0x080c12, 2);
            Draw(a + 5, b + 4, text, color, 0);
            return true;
        }
        return false;
    }

    private static int Advance(char c) => c switch { ' ' => 6, '.' or ',' or ':' => 6, _ => 12 };

    private void Draw(int x, int y, string text, uint color, int outline)
    {
        foreach (char c in text)
        {
            int glyph = Alphabet.IndexOf(c);
            if (glyph < 0) glyph = Alphabet.IndexOf(char.ToUpperInvariant(c));
            ulong bits = Font[Math.Max(0, glyph)];
            for (int row = 0; row < 7; ++row)
            {
                int line = (int)(bits >> (6 * (6 - row))) & 31;
                for (int col = 0; line != 0; ++col, line >>= 1)
                {
                    if ((line & 1) == 0) continue;
                    int px = x + col * 2, py = y + row * 2;
                    for (int yy = py - outline; yy < py + 2 + outline; ++yy)
                    for (int xx = px - outline; xx < px + 2 + outline; ++xx)
                    {
                        int i = 4 * (yy * width + xx);
                        bgra[i] = (byte)color;
                        bgra[i + 1] = (byte)(color >> 8);
                        bgra[i + 2] = (byte)(color >> 16);
                    }
                }
            }
            x += Advance(c);
        }
    }

    // Each row is a five-bit mask, leftmost pixel first.
    private const string Alphabet = "? 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ.,:()-_+/#xel";
    private static readonly ulong[] Font =
    [
        Glyph(14,17,16,8,4,0,4), 0,
        Glyph(14,17,25,21,19,17,14), Glyph(4,6,4,4,4,4,14), Glyph(14,17,16,8,4,2,31),
        Glyph(15,16,16,14,16,16,15), Glyph(8,12,10,9,31,8,8), Glyph(31,1,1,15,16,16,15),
        Glyph(14,1,1,15,17,17,14), Glyph(31,16,8,4,2,2,2), Glyph(14,17,17,14,17,17,14),
        Glyph(14,17,17,30,16,16,14),
        Glyph(14,17,17,31,17,17,17), Glyph(15,17,17,15,17,17,15), Glyph(30,1,1,1,1,1,30),
        Glyph(15,17,17,17,17,17,15), Glyph(31,1,1,15,1,1,31), Glyph(31,1,1,15,1,1,1),
        Glyph(30,1,1,29,17,17,30), Glyph(17,17,17,31,17,17,17), Glyph(14,4,4,4,4,4,14),
        Glyph(28,8,8,8,8,9,6), Glyph(17,9,5,3,5,9,17), Glyph(1,1,1,1,1,1,31),
        Glyph(17,27,21,21,17,17,17), Glyph(17,19,19,21,25,25,17), Glyph(14,17,17,17,17,17,14),
        Glyph(15,17,17,15,1,1,1), Glyph(14,17,17,17,21,9,22), Glyph(15,17,17,15,5,9,17),
        Glyph(30,1,1,14,16,16,15), Glyph(31,4,4,4,4,4,4), Glyph(17,17,17,17,17,17,14),
        Glyph(17,17,17,17,17,10,4), Glyph(17,17,17,21,21,21,10), Glyph(17,17,10,4,10,17,17),
        Glyph(17,17,10,4,4,4,4), Glyph(31,16,8,4,2,1,31),
        Glyph(0,0,0,0,0,3,3), Glyph(0,0,0,0,3,2,1), Glyph(0,3,3,0,3,3,0),
        Glyph(8,4,2,2,2,4,8), Glyph(2,4,8,8,8,4,2), Glyph(0,0,0,31,0,0,0),
        Glyph(0,0,0,0,0,0,31), Glyph(0,4,4,31,4,4,0), Glyph(16,16,8,4,2,1,1),
        Glyph(10,10,31,10,31,10,10), Glyph(0,0,17,10,4,10,17),
        Glyph(0,0,14,17,31,1,30), Glyph(6,4,4,4,4,4,14),
    ];

    private static ulong Glyph(ulong a, ulong b, ulong c, ulong d, ulong e, ulong f, ulong g) =>
        a << 36 | b << 30 | c << 24 | d << 18 | e << 12 | f << 6 | g;

    internal void Save(string path)
    {
        using var file = File.Open(path, FileMode.CreateNew, FileAccess.Write);
        file.Write([137, 80, 78, 71, 13, 10, 26, 10]);
        Span<byte> header = stackalloc byte[13];
        header.Clear();
        BinaryPrimitives.WriteInt32BigEndian(header, width);
        BinaryPrimitives.WriteInt32BigEndian(header[4..], height);
        header[8] = 8;
        header[9] = 2; // RGB, 8 bits per channel
        Chunk(file, "IHDR"u8, header);
        using var data = new MemoryStream();
        using (var zip = new ZLibStream(data, CompressionLevel.Fastest, leaveOpen: true))
        {
            byte[] row = new byte[1 + 3 * width]; // PNG filter 0
            for (int y = 0, i = 0; y < height; ++y)
            {
                for (int j = 1; j < row.Length; j += 3, i += 4)
                {
                    row[j] = bgra[i + 2];
                    row[j + 1] = bgra[i + 1];
                    row[j + 2] = bgra[i];
                }
                zip.Write(row);
            }
        }
        Chunk(file, "IDAT"u8, data.GetBuffer().AsSpan(0, (int)data.Length));
        Chunk(file, "IEND"u8, []);
    }

    private static void Chunk(Stream file, ReadOnlySpan<byte> kind, ReadOnlySpan<byte> data)
    {
        Span<byte> word = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(word, data.Length);
        file.Write(word);
        file.Write(kind);
        file.Write(data);
        uint crc = uint.MaxValue;
        foreach (byte b in kind) crc = Crc[(byte)(crc ^ b)] ^ (crc >> 8);
        foreach (byte b in data) crc = Crc[(byte)(crc ^ b)] ^ (crc >> 8);
        BinaryPrimitives.WriteUInt32BigEndian(word, ~crc);
        file.Write(word);
    }

    private static readonly uint[] Crc = Enumerable.Range(0, 256).Select(n =>
    {
        uint value = (uint)n;
        for (int i = 0; i < 8; ++i) value = (value >> 1) ^ ((value & 1) == 0 ? 0 : 0xedb88320u);
        return value;
    }).ToArray();
}
