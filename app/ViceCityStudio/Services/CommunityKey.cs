using System.Runtime.InteropServices;
using Windows.Security.Credentials;

namespace GTA6TechStudio.Services;

/// <summary>The key vicecitymodz.com gave this PC, kept by Windows' Credential Manager and not in settings.json, which people share.</summary>
public static class CommunityKey
{
    private const string User = "Vice City Studio";

    private static PasswordCredential? Find()
    {
        // Retrieve throws when there is none
        try { return new PasswordVault().Retrieve(Community.Site, User); }
        catch (COMException) { return null; }
    }

    public static string? Read()
    {
        if (Find() is not { } c) return null;
        c.RetrievePassword();
        return c.Password;
    }

    public static void Write(string key) => new PasswordVault().Add(new PasswordCredential(Community.Site, User, key));

    public static void Forget()
    {
        if (Find() is { } c) new PasswordVault().Remove(c);
    }
}
