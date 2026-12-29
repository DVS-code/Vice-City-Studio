using System.Security.Cryptography;

namespace GTA6TechStudio.Services;

/// <summary>
/// A texture of a mod's own in one of the game's texture stores. Its key starts with "VCS" (564353), which none of the
/// game's 357,115 does, and the rest is chosen at random, so no two mods have the same one. A mod made before 0.6.5 has its pictures in
/// the place of textures the game doesn't show; those keep their files' names.
/// </summary>
public static class StoreTexture
{
    private const string Mark = "564353";

    /// <summary>A set of stores: <c>{0}</c> is the store's number.</summary>
    public sealed record Set(string Stores, int Count);
    public static readonly Set Vehicles = new("data/ttdb/vehicles/ttdb_vehicles_loose_{0}_1.ttpf", 2);
    public static readonly Set Props = new("data/ttdb/props/ttdb_props_{0}_3.ttpf", 4);

    /// <summary>A new key and the store it goes into: the one its last bits say, as the game looks for it there only.</summary>
    public static (string Texture, string Store) New(Set set)
    {
        var key = Mark + Convert.ToHexString(RandomNumberGenerator.GetBytes(5)).ToLowerInvariant();
        var of = Convert.ToInt32(key[^1..], 16) % set.Count;
        return (key, string.Format(System.Globalization.CultureInfo.InvariantCulture, set.Stores, of));
    }

    /// <summary>Whether a texture is a mod's own, not one of the game's that it takes the place of.</summary>
    public static bool IsNew(string texture) => texture.StartsWith(Mark, StringComparison.OrdinalIgnoreCase);

    /// <summary>The picture's file in a mod's folder.</summary>
    public static string FileIn(string folder, string store, string texture) =>
        Path.Combine(folder, store.Replace('/', Path.DirectorySeparatorChar), texture + (IsNew(texture) ? ".new.png" : ".png"));

    /// <summary>The file of a new texture that isn't colours (bumps, shine): a DDS says what format it is, a picture is taken for colours.</summary>
    public static string DdsIn(string folder, string store, string texture) =>
        Path.Combine(folder, store.Replace('/', Path.DirectorySeparatorChar), texture + ".new.dds");
}
