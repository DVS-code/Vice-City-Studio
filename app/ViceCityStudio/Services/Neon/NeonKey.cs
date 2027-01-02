using System.Runtime.InteropServices;
using Windows.Security.Credentials;

namespace GTA6TechStudio.Services.Neon;

/// <summary>The user's own Claude API key, kept by Windows' Credential Manager: never in settings.json, a chat, a log or a report.</summary>
public static class NeonKey
{
    private const string User = "Claude API key";
#if DEBUG
    // a test app never gets at the key of the user of this PC
    private static readonly string Place = Environment.GetEnvironmentVariable("VCS_DATA") is { Length: > 0 } ? "Vice City Studio Neon (test)" : "Vice City Studio Neon";
#else
    private const string Place = "Vice City Studio Neon";
#endif

    private static PasswordCredential? Find()
    {
        // Retrieve throws when there is none
        try { return new PasswordVault().Retrieve(Place, User); }
        catch (COMException) { return null; }
    }

    public static string? Read()
    {
#if DEBUG
        // tests: a file that holds the key, read where it is
        if (Environment.GetEnvironmentVariable("VCS_NEON_KEYFILE") is { Length: > 0 } file)
            return System.Text.RegularExpressions.Regex.Match(File.ReadAllText(file), "sk-ant-[A-Za-z0-9_-]+") is { Success: true } m ? m.Value : null;
#endif
        if (Find() is not { } c) return null;
        c.RetrievePassword();
        return c.Password;
    }

    public static bool LooksRight(string key) => key.StartsWith("sk-ant-", StringComparison.Ordinal) && key.Length > 30 && !key.Any(char.IsWhiteSpace);

    public static void Write(string key) => new PasswordVault().Add(new PasswordCredential(Place, User, key));

    public static void Forget()
    {
        if (Find() is { } c) new PasswordVault().Remove(c);
    }
}
