using System.Text.Json;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services.World;

namespace GTA6TechStudio.Services;

/// <summary>
/// Liveries (backend/src/livery.rs): a car's picture in five views, printed on its paint through the stickers' shader
/// of its own models. The picture goes into a store texture only props no map places use, as own models' pictures do.
/// </summary>
public static class Liveries
{
    private static AppSettings S => App.Settings;
    private const string Core = Vehicles.Core;
    /// <summary>The picture's size: the donor textures are this size.</summary>
    public const int Size = 1024;
    private static readonly string[] PropStores = Enumerable.Range(0, 4).Select(k => $"data/ttdb/props/ttdb_props_{k}_3.ttpf").ToArray();

    private static string WorkDir => Path.Combine(S.WorkFolder, "liveries");

    /// <summary>A view in the layout: its name and its car's box in the layout's pixels.</summary>
    public sealed record View(string Name, float[] Car);

    /// <summary>What a livery is laid on: the car's solid picture from its five sides, and the painted surfaces as a
    /// model of their own (<see cref="Skin"/>), which shows the livery's picture on the car in 3D.</summary>
    /// <param name="Own">the 3D model's materials that are a converted car's own livery, which a new one takes the place of</param>
    /// <param name="Glass">the car's windows, a mesh for each pane, for the window stickers</param>
    public sealed record Guide(string Png, string Skin, string Glass, int Width, int Height, List<View> Views, List<string> Own);

    /// <summary>The car from its five sides, kept until the game, the backend or the car's model is newer.</summary>
    /// <param name="own">a converted car saved on the vehicle, in place of the game's own</param>
    public static async Task<Guide> GuideAsync(VehicleInfo vehicle, SavedPartsMod? own = null)
    {
        var look = await CarLook.OfAsync(vehicle, own);
        var scene = await Vehicles.SceneAsync(vehicle, null, own, look);
        Directory.CreateDirectory(WorkDir);
        var png = Path.Combine(WorkDir, $"{NameOf(vehicle, own)}-layout.png");
        string json = Path.ChangeExtension(png, ".json"), skin = Path.ChangeExtension(png, ".skin.glb"), glass = Path.ChangeExtension(png, ".glass.glb");
        var newest = new[] { scene.Glb, ToolRunner.ToolPath(Core) }.Max(File.GetLastWriteTimeUtc);
        // the .json is written last; what the car was drawn with is beside it
        var drawn = json + ".look";
        if (!File.Exists(png) || !File.Exists(skin) || !File.Exists(json) || File.GetLastWriteTimeUtc(json) < newest || (File.Exists(drawn) ? await File.ReadAllTextAsync(drawn) : "") != look.Key)
        {
            if (File.Exists(json)) File.Delete(json);
            await File.WriteAllTextAsync(drawn, look.Key);
            var args = new List<string> { "livery-guide", vehicle.Models[0], "--game", S.GameFolder, "--car", scene.Glb, "--out", png };
            if (own?.PlainFileOf(vehicle.Models[0]) is { } file) args.AddRange(new[] { "--from", file });
            if (look.Upgrades is { Hide.Length: > 0 } on) args.AddRange(new[] { "--hide", string.Join(",", on.Hide) });
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Drawing {vehicle.Title}");
        }
        var node = JsonNode.Parse(await File.ReadAllTextAsync(json))!;
        return new(png, skin, glass, node["width"]!.GetValue<int>(), node["height"]!.GetValue<int>(), node["views"].Deserialize<List<View>>(Json) ?? new(), node["own"].Deserialize<List<string>>(Json) ?? new());
    }

    private static string NameOf(VehicleInfo vehicle, SavedPartsMod? own) => own == null ? vehicle.Name : $"{vehicle.Name}@{own.Name}";

    /// <summary>The livery's layers over the car's layout, and the livery's own picture as the build prints it.</summary>
    public static async Task<(Guide Guide, string Png, string Picture)> PreviewAsync(VehicleInfo vehicle, LiveryProject project, string folder, SavedPartsMod? own = null)
    {
        var guide = await GuideAsync(vehicle, own);
        var plan = Plan(vehicle, project, folder, null);
        var name = NameOf(vehicle, own);
        var file = Path.Combine(WorkDir, $"{name}-plan.json");
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        // a new file each time, so the page's image shows the new one
        foreach (var old in Directory.EnumerateFiles(WorkDir, $"{name}-preview-*.png")) { try { File.Delete(old); } catch (IOException) { } }
        var png = Path.Combine(WorkDir, $"{name}-preview-{DateTime.Now.Ticks}.png");
        var picture = Path.Combine(WorkDir, $"{name}-picture.png");
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-compose", "--plan", file, "--over", guide.Png, "--out", png, "--picture", picture }), "Drawing the livery");
        return (guide, png, picture);
    }

    private static JsonObject Plan(VehicleInfo vehicle, LiveryProject project, string folder, (string Texture, string Out)? into)
    {
        var plan = new JsonObject
        {
            ["entries"] = new JsonArray(vehicle.Models.Select(m => (JsonNode)m).ToArray()),
            ["size"] = Size,
            ["layers"] = new JsonArray(project.Layers.Select(l => (JsonNode)new JsonObject
            {
                ["file"] = LiveryProject.PathOf(folder, l), ["view"] = l.View, ["x"] = l.X, ["y"] = l.Y, ["size"] = l.Size,
                ["turn"] = l.Turn, ["strength"] = l.Strength, ["mirror"] = l.Mirror, ["cover"] = l.Cover, ["enabled"] = l.Enabled,
            }).ToArray()),
        };
        if (into is { } i) { plan["texture"] = i.Texture; plan["textureOut"] = i.Out; }
        return plan;
    }

    /// <summary>What a build did, model by model.</summary>
    /// <summary>A built livery. <c>CloseOnly</c>: only the car's most detailed model carries it, which the game draws only
    /// with the camera right at the car (its middle model, drawn from a few metres away, has nothing to print with).</summary>
    public sealed record Built(List<string> Lines, int Added, List<string> Files, bool CloseOnly);

    /// <summary>
    /// Writes the car's models with the livery, and its picture, into the mod's folder. Fails when the mod changes the
    /// car's models another way (the Part Editor's parts), which the livery's models would take the place of.
    /// With <paramref name="own"/>, a converted car whose mod <paramref name="folder"/> is, the livery goes on its models;
    /// they are kept without it beside the mod's parts, for the next build and to take it off again.
    /// </summary>
    public static async Task<Built> BuildAsync(VehicleInfo vehicle, LiveryProject project, string folder, SavedPartsMod? own = null)
    {
        if (!project.Layers.Any(l => l.Enabled)) throw new InvalidOperationException("Add a picture first.");
        var parts = Path.Combine(folder, PartProject.FileName);
        if (own == null && File.Exists(parts))
        {
            var (car, _, changed, _) = PartProject.Read(parts);
            if (car == vehicle.Name && changed.Length > 0)
                throw new InvalidOperationException($"This mod also changes {vehicle.Title}'s parts in the Part Editor, and both write the same model files. Pick its converted model under Model, or make the livery in another mod.");
        }
        if (project.Texture == null || project.Store == null)
        {
            var donor = await FreeTextureAsync(folder, vehicle.Name) ?? throw new InvalidOperationException("No texture is left for a livery's picture.");
            project.Texture = donor.Texture;
            project.Store = donor.Store;
        }
        var picture = Path.Combine(folder, project.Store.Replace('/', Path.DirectorySeparatorChar), project.Texture + ".png");
        var plan = Plan(vehicle, project, folder, (project.Texture, picture));
        var file = Path.Combine(WorkDir, $"{NameOf(vehicle, own)}-build.json");
        Directory.CreateDirectory(WorkDir);
        if (own != null)
        {
            // saved before the Part Editor wrote down which files are its own: without that it would not keep the livery
            PartProject.OwnFiles(folder, onlyNew: true);
            var models = new JsonObject();
            foreach (var entry in vehicle.Models)
            {
                if (own.FileOf(entry) is not { } model) continue;
                var plain = own.BaseOf(model);
                if (!File.Exists(plain))
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(plain)!);
                    File.Copy(model, plain);
                }
                models[entry] = new JsonObject { ["from"] = plain, ["out"] = model };
            }
            if (models.Count == 0) throw new InvalidOperationException($"{own.Name} holds no models. Save it again in the Part Editor.");
            plan["own"] = models;
            plan["entries"] = new JsonArray(models.Select(m => (JsonNode)m.Key).ToArray());
        }
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        // the last build's models go first: one the car no longer gets a livery in must not stay
        TakeOut(project, folder);
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-build", "--game", S.GameFolder, "--plan", file, "--out", folder }), $"Building {vehicle.Title}'s livery");
        var lines = new List<string>();
        var files = new List<string> { Path.GetRelativePath(folder, picture).Replace('\\', '/') };
        int added = 0;
        foreach (var e in node["entries"] as JsonArray ?? new())
        {
            var name = Path.GetFileName((string?)e!["entry"]);
            if (e["out"] is { } o) files.Add(Path.GetRelativePath(folder, (string)o!).Replace('\\', '/'));
            var levels = (e["levels"] as JsonArray ?? new()).Select(l => l!["added"] is { } a ? $"{a.GetValue<int>()} triangles" : (string?)l["note"] ?? "").ToList();
            added += (e["levels"] as JsonArray ?? new()).Sum(l => l!["added"]?.GetValue<int>() ?? 0);
            lines.Add(e["note"] is { } n ? $"{name}: {(string?)n}" : $"{name}: {string.Join("; ", levels)}");
        }
        project.Built = files;
        await project.SaveAsync(folder);
        return new Built(lines, added, files, (string?)node["reach"] == "close");
    }

    /// <summary>Takes the livery out of the mod: its models, its picture and its project.</summary>
    public static void Remove(LiveryProject project, string folder)
    {
        TakeOut(project, folder);
        // a converted car's models are its own again
        foreach (var f in project.Built)
            if (BaseIn(folder, f) is { } plain && File.Exists(plain)) File.Delete(plain);
        var file = LiveryProject.FileOf(folder, project.Vehicle);
        if (File.Exists(file)) File.Delete(file);
    }

    private static string BaseIn(string folder, string built) => Path.Combine(folder, "vcs-sources", "livery-base", built.Replace('/', Path.DirectorySeparatorChar));

    /// <summary>Takes away what the last build wrote: a converted car's models go back to what they were.</summary>
    private static void TakeOut(LiveryProject project, string folder)
    {
        foreach (var f in project.Built)
        {
            var path = Path.Combine(folder, f.Replace('/', Path.DirectorySeparatorChar));
            if (File.Exists(BaseIn(folder, f))) File.Copy(BaseIn(folder, f), path, overwrite: true);
            else if (File.Exists(path)) File.Delete(path);
        }
    }

    /// <summary>The store textures the liveries of a mod's folder take: the Livery Editor's and a converted car's.</summary>
    public static IEnumerable<string> TexturesIn(string folder) =>
        LiveryProject.AllIn(folder).Select(p => p.Texture).OfType<string>().Concat(ConvertedIn(folder) is { } d ? new[] { d.Texture } : Array.Empty<string>());

    /// <summary>Where a mod keeps the texture its converted car's livery picture (the car's own, from Forza) went into.</summary>
    private static string ConvertedFile(string folder) => Path.Combine(folder, "vcs-sources", "livery.json");

    /// <summary>The texture a mod's converted car's livery took, or null.</summary>
    public static Donor? ConvertedIn(string folder)
    {
        try { return File.Exists(ConvertedFile(folder)) ? JsonSerializer.Deserialize<Donor>(File.ReadAllText(ConvertedFile(folder)), Json) : null; }
        catch (Exception ex) when (ex is IOException or JsonException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>
    /// The plan part of a converted car's livery (parts.rs <c>livery</c>): the texture the mod had for it, or a free
    /// one, with its picture's file in <paramref name="build"/>, which is kept there too.
    /// </summary>
    public static async Task<JsonObject> ConvertedPlanAsync(string folder, string build)
    {
        var donor = ConvertedIn(folder) ?? await FreeTextureAsync(folder, "") ?? throw new InvalidOperationException("No texture is left for the car's livery picture.");
        var file = ConvertedFile(build);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, JsonSerializer.Serialize(donor, Json));
        return new JsonObject
        {
            ["texture"] = donor.Texture,
            ["size"] = donor.Width,
            ["textureOut"] = Path.Combine(build, donor.Store.Replace('/', Path.DirectorySeparatorChar), donor.Texture + ".png"),
        };
    }

    private static Dictionary<string, Donor?>? _donors;

    /// <summary>A store texture's store, size and format (DXGI).</summary>
    public sealed record Donor(string Texture, string Store, int Width, int Height, int Format);

    /// <summary>
    /// A texture for a livery's picture: a base colour map only props no map places use (the game never shows it), in a
    /// props store, <see cref="Size"/> square, in a format with alpha (BC3 or BC7), taken by no other livery or own
    /// model of the mods in the projects folder. Any of them: the first would be the same one in mods made on two PCs.
    /// Null when there is none left.
    /// </summary>
    public static async Task<Donor?> FreeTextureAsync(string folder, string vehicle)
    {
        var taken = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            foreach (var mod in Directory.EnumerateDirectories(S.ProjectsFolder).Append(folder))
            {
                taken.UnionWith(OwnModels.TexturesIn(mod));
                if (ConvertedIn(mod) is { } converted) taken.Add(converted.Texture);
                foreach (var p in LiveryProject.AllIn(mod))
                    if (!(Path.GetFullPath(mod).Equals(Path.GetFullPath(folder), StringComparison.OrdinalIgnoreCase) && p.Vehicle == vehicle) && p.Texture != null)
                        taken.Add(p.Texture);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        var known = Path.Combine(WorkDir, "donors.json");
        if (_donors == null)
        {
            try { _donors = File.Exists(known) ? JsonSerializer.Deserialize<Dictionary<string, Donor?>>(await File.ReadAllTextAsync(known)) : null; }
            catch (JsonException) { }
            _donors ??= new();
        }
        Dictionary<string, Donor?> read = _donors;
        var unseen = (await Backend.MapTexturesAsync("levels.rpf/levels/americas/props/")).Select(t => t.Texture).Where(t => !taken.Contains(t)).ToArray();
        var mixed = unseen.ToArray();
        Random.Shared.Shuffle(mixed);
        async Task<Donor?> FirstAsync(string[] textures, int tries)
        {
            foreach (var texture in textures)
            {
                if (!read.TryGetValue(texture, out var donor))
                {
                    if (--tries < 0) break;
                    donor = await ReadDonorAsync(texture);
                    read[texture] = donor;
                }
                if (donor is { Width: Size, Height: Size, Format: 77 or 78 or 98 or 99 }) return donor;
            }
            return null;
        }
        try
        {
            // should none of those tried at random do, then in the list's order
            return await FirstAsync(mixed, 60) ?? await FirstAsync(unseen, 200);
        }
        finally
        {
            Directory.CreateDirectory(WorkDir);
            await File.WriteAllTextAsync(known, JsonSerializer.Serialize(read));
        }
    }

    /// <summary>A store texture's size and format, from vicerpf's DDS of it.</summary>
    private static async Task<Donor?> ReadDonorAsync(string texture)
    {
        var tmp = Path.Combine(WorkDir, "dds");
        foreach (var store in PropStores)
        {
            var full = Path.Combine(S.GameFolder, store.Replace('/', Path.DirectorySeparatorChar));
            await Vicerpf.ConvertDdsAsync(full + "/" + texture, tmp);
            var dds = Path.Combine(tmp, Path.GetFileName(store), texture + ".dds");
            if (!File.Exists(dds)) continue;
            try
            {
                var b = new byte[148];
                await using (var f = File.OpenRead(dds)) _ = await f.ReadAsync(b);
                int h = BitConverter.ToInt32(b, 12), w = BitConverter.ToInt32(b, 16);
                int format = b[84] == 'D' && b[85] == 'X' && b[86] == '1' && b[87] == '0' ? BitConverter.ToInt32(b, 128) : 0;
                return new Donor(texture, store, w, h, format);
            }
            finally { File.Delete(dds); }
        }
        return null;
    }

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
}
