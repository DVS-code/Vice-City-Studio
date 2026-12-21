using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using GTA6TechStudio.Models;
using SDX = SharpDX;

namespace GTA6TechStudio.Services;

/// <summary>A vehicle's changed wheels, as every vehicle tool shows them.</summary>
/// <param name="Key">the same as long as they look the same</param>
/// <param name="Parts">the parts of the vehicle's first version with the changes</param>
/// <param name="Models">the folder of the mod's own rims and tyres, or null</param>
/// <param name="Colours">the rim's three colours as RRGGBB; null where the metal's stays</param>
/// <param name="Layers">which of them each of the 256 pieces of a rim takes; -1: none</param>
public sealed record ShownWheels(string Key, IReadOnlyList<string> Parts, string? Models, int?[] Colours, int[] Layers)
{
    /// <summary>The paint for gta6ts-core vehicle-finish (backend/src/vehicle.rs, Rims): linear, as glTF has colours.</summary>
    public string Rims()
    {
        static double Linear(int c) => c / 255.0 is var s && s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
        return JsonSerializer.Serialize(new { colours = Colours.Select(c => c is { } x ? new[] { Linear(x >> 16 & 255), Linear(x >> 8 & 255), Linear(x & 255), 1 } : null), layers = Layers });
    }
}

/// <summary>
/// The wheels the vehicle tools show. What the Wheels tab changes is seen on the vehicle in all of them, saved or not: there is one
/// <see cref="WheelMod"/> of the mod being edited for the whole app.
/// </summary>
public static class CarWheels
{
    private static Task<WheelMod>? _live;
    private static readonly Dictionary<string, (string Stamp, WheelMod Mod)> Others = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The wheels of the mod being edited; <paramref name="again"/>: read anew, without what isn't saved.</summary>
    public static Task<WheelMod> LiveAsync(Action<string>? say = null, bool again = false)
    {
        if (again || _live == null || _live.IsFaulted || _live.IsCanceled) _live = WheelMod.OpenAsync(say);
        return _live;
    }

    /// <summary>They are read, as far as they are.</summary>
    public static WheelMod? Live => _live is { IsCompletedSuccessfully: true } l ? l.Result : null;

    /// <summary>Another mod is being edited, or its files were changed elsewhere.</summary>
    public static void Drop() => _live = null;

    public static bool SameFolder(string a, string b) => string.Equals(Path.GetFullPath(a), Path.GetFullPath(b), StringComparison.OrdinalIgnoreCase);

    /// <summary>The mod whose wheels <paramref name="vehicle"/> is shown with, or null when they are the game's. A converted car (<paramref name="car"/>)
    /// has those of its own mod; where that has none, or the ones being edited aren't saved yet, those of the mod being edited.</summary>
    public static async Task<WheelMod?> ModOfAsync(string vehicle, SavedPartsMod? car)
    {
        var live = _live != null ? await LiveAsync() : WheelMod.MayHave(EditMod.Folder) ? await LiveAsync() : null;
        if (car != null && !SameFolder(car.Folder, EditMod.Folder))
        {
            if (live?.IsUnsaved(vehicle) != true && WheelMod.MayHave(car.Folder) && await OtherAsync(car.Folder) is var own && own.IsChanged(vehicle)) return own;
        }
        return live?.IsChanged(vehicle) == true ? live : null;
    }

    public static async Task<ShownWheels?> OfAsync(VehicleInfo vehicle, SavedPartsMod? car)
    {
        try { return (await ModOfAsync(vehicle.Name, car))?.Shown(vehicle.Name); }
        catch (Exception ex)
        {
            // the car is shown all the same
            App.Log($"wheels of {vehicle.Name}: {ex.Message}");
            return null;
        }
    }

    /// <summary>The wheels of a mod that isn't the one being edited, read again when its files changed.</summary>
    private static async Task<WheelMod> OtherAsync(string folder)
    {
        var stamp = WheelMod.StampOf(folder);
        if (Others.TryGetValue(folder, out var known) && known.Stamp == stamp) return known.Mod;
        var mod = await WheelMod.OpenAsync(null, folder);
        Others[folder] = (stamp, mod);
        return mod;
    }

    internal static string KeyOf(string text) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(text)))[..10].ToLowerInvariant();

    // ---- drawing them ----

    private static readonly SemaphoreSlim Gate = new(1);

    /// <summary>The wheels alone as the vehicle's most detailed model has them: a rim and a tyre for every wheel, in turn, in their colours.</summary>
    public static async Task<ViewScene> SceneAsync(VehicleInfo vehicle, ShownWheels wheels)
    {
        var entry = vehicle.Models.First();
        var root = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheels");
        await Gate.WaitAsync();
        try
        {
            var result = await Vicerpf.WheelsAsync(entry, wheels.Parts, root, wheels.Models);
            var glb = Path.Combine(root, Backend.NormalizePath(entry)) + ".glb";
            if (!result.Ok || !File.Exists(glb)) throw new ToolException(result.Combined);
            return await Task.Run(() => Painted(SceneBuilder.Build(GltfDocument.Load(glb)), wheels));
        }
        finally { Gate.Release(); }
    }

    private static ViewScene Painted(ViewScene scene, ShownWheels wheels)
    {
        var metal = new ViewMaterial { Name = "rim", BaseColor = new SDX.Color4(0.62f, 0.63f, 0.65f, 1) };
        var tyre = new ViewMaterial { Name = "tyre", BaseColor = new SDX.Color4(0.16f, 0.16f, 0.165f, 1) };
        var done = new ViewScene { Bounds = scene.Bounds, SourcePath = scene.SourcePath };
        done.Materials.AddRange(new[] { metal, tyre });
        done.Materials.AddRange(wheels.Colours.Select((c, i) => c is { } x ? new ViewMaterial { Name = $"rim colour {i + 1}", BaseColor = new SDX.Color4((x >> 16 & 255) / 255f, (x >> 8 & 255) / 255f, (x & 255) / 255f, 1) } : metal));
        // a rim's materials are named after the number of their piece
        int LookOf(ViewMesh m) => m.Mesh % 2 != 0 ? 1
            : int.TryParse(scene.Materials[m.MaterialIndex].Name.Split("shader")[^1], out int piece) && piece is >= 0 and < 256 && wheels.Layers[piece] is var l and >= 0 ? 2 + l : 0;
        foreach (var m in scene.Meshes)
            done.Meshes.Add(new ViewMesh { Name = m.Name, Piece = $"wheel {m.Mesh + 1}", Mesh = m.Mesh, Primitive = m.Primitive, MaterialName = m.MaterialName, Geometry = m.Geometry, MaterialIndex = LookOf(m), Transparent = m.Transparent });
        return done;
    }
}
