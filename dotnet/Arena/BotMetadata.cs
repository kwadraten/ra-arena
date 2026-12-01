namespace RaArena;

internal static class BotMetadata
{
    public static bool ValidName(string? value) => value is { Length: >= 1 and <= 32 } &&
        value.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-');

    public static bool ValidVersion(string? value) => value is null ||
        (value.Length is >= 1 and <= 64 && !value.Any(char.IsControl) && BotProtocol.Utf8.GetByteCount(value) <= 256);

    public static bool ValidSides(int[]? value) => value is { Length: >= 1 and <= 10 } &&
        value.All(s => s is >= 0 and <= 9);
}
