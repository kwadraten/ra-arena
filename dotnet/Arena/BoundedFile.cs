namespace RaArena;

internal static class BoundedFile
{
    internal static byte[] ReadAllBytes(string path, int maxBytes)
    {
        using var input = File.OpenRead(path);
        long size = input.Length;
        if (size > maxBytes) throw new InvalidDataException($"Input exceeds {maxBytes} bytes");
        var bytes = new byte[(int)size];
        input.ReadExactly(bytes);
        if (input.ReadByte() != -1) throw new InvalidDataException("Input changed while reading");
        return bytes;
    }
}
