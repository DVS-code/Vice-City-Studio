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
    /// <summary>The picture's size: of a texture of its own, and of one of the game's that liveries took before 0.6.5.</summary>
    private const int Size = 2048, OldSize = 1024;

    private static string WorkDir => Path.Combine(S.WorkFolder, "liveries");

    /// <summary>A view in the layout: its name and its car's box in the layout's pixels.</summary>
    /// <param name="Paint">its paint's box</param>
    public sealed record View(string Name, float[] Car, float[] Paint);

    /// <summary>What a livery is laid on: the car's solid picture from its five sides, and the painted surfaces as a
    /// model of their own (<see cref="Skin"/>), which shows the livery's picture on the car in 3D.</summary>
    /// <param name="Own">the 3D model's materials that are a converted car's own livery, which a new one takes the place of</param>
    /// <param name="Glass">the car's windows, a mesh for each pane, for the window stickers</param>
    public sealed record Guide(string Png, string Skin, string Glass, int Width, int Height, List<View> Views, List<string> Own)
    {
        /// <summary>Where each view's paint is on a picture of the whole layout (<see cref="LiveryLayer.Sheet"/>).</summary>
        public float[][] Sheet => Views.Select(v => new[] { v.Paint[0] / Width, v.Paint[1] / Height, v.Paint[2] / Width, v.Paint[3] / Height }).ToArray();
    }

    /// <summary>The layout as a picture to paint a livery on.</summary>
    public static async Task TemplateAsync(Guide guide, string file) =>
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-template", "--over", guide.Png, "--out", file }), "Saving the template");

    /// <summary>The car from its five sides, kept until the game, the backend or the car's model is newer.</summary>
    /// <param name="own">a converted car saved on the vehicle, in place of the game's own</param>
    /// <param name="windows">the livery goes on the windows too</param>
    public static async Task<Guide> GuideAsync(VehicleInfo vehicle, SavedPartsMod? own = null, bool windows = false)
    {
        var look = await CarLook.OfAsync(vehicle, own);
        var scene = await Vehicles.SceneAsync(vehicle, null, own, look);
        Directory.CreateDirectory(WorkDir);
        var png = Path.Combine(WorkDir, $"{NameOf(vehicle, own)}{(windows ? "+windows" : "")}-layout.png");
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
            if (windows) args.Add("--windows");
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
        var guide = await GuideAsync(vehicle, own, project.Windows);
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

    /// <summary>A livery the shops sell as the game has it, over the car's layout, and its picture for the car in 3D; <c>Shown</c>: it is
    /// more than the car's own paint.</summary>
    public static async Task<(Guide Guide, string Png, string Picture, bool Shown)> ShopPreviewAsync(VehicleInfo vehicle, ShopLivery shop, bool windows)
    {
        var guide = await GuideAsync(vehicle, null, windows);
        var folder = Path.Combine(WorkDir, "shop");
        Directory.CreateDirectory(folder);
        var picture = Path.Combine(folder, $"{vehicle.Name}@{shop.Look}.png");
        string look = Path.ChangeExtension(picture, ".look.json"), done = Path.ChangeExtension(picture, ".done");
        var text = JsonSerializer.Serialize(shop, Json);
        var newest = new[] { ToolRunner.ToolPath(Core), Path.Combine(S.GameFolder, "levels.rpf"), Path.Combine(S.GameFolder, "packs.rpf") }.Max(File.GetLastWriteTimeUtc);
        // the .done is written last
        if (!File.Exists(picture) || !File.Exists(done) || File.GetLastWriteTimeUtc(done) < newest || !File.Exists(look) || await File.ReadAllTextAsync(look) != text)
        {
            if (File.Exists(done)) File.Delete(done);
            await File.WriteAllTextAsync(look, text);
            var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-shop", vehicle.Models[0], "--game", S.GameFolder, "--look", look, "--out", picture }), $"Drawing {shop.Name}");
            await File.WriteAllTextAsync(done, node["shown"]!.GetValue<int>().ToString(System.Globalization.CultureInfo.InvariantCulture));
        }
        var name = NameOf(vehicle, null);
        var file = Path.Combine(WorkDir, $"{name}-plan.json");
        await File.WriteAllTextAsync(file, new JsonObject { ["entries"] = new JsonArray(), ["picture"] = picture }.ToJsonString());
        // a new file each time, as PreviewAsync's
        foreach (var old in Directory.EnumerateFiles(WorkDir, $"{name}-preview-*.png")) { try { File.Delete(old); } catch (IOException) { } }
        var png = Path.Combine(WorkDir, $"{name}-preview-{DateTime.Now.Ticks}.png");
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-compose", "--plan", file, "--over", guide.Png, "--out", png }), $"Drawing {shop.Name}");
        return (guide, png, picture, await File.ReadAllTextAsync(done) != "0");
    }

    private static JsonObject Plan(VehicleInfo vehicle, LiveryProject project, string folder, (string Texture, string Out)? into)
    {
        var plan = new JsonObject
        {
            ["entries"] = new JsonArray(vehicle.Models.Select(m => (JsonNode)m).ToArray()),
            ["size"] = project.Texture is { } t && !StoreTexture.IsNew(t) ? OldSize : Size,
            ["windows"] = project.Windows,
            ["layers"] = new JsonArray(project.Layers.Select(l => (JsonNode)new JsonObject
            {
                ["file"] = LiveryProject.PathOf(folder, l), ["view"] = l.View, ["x"] = l.X, ["y"] = l.Y, ["size"] = l.Size,
                ["turn"] = l.Turn, ["strength"] = l.Strength, ["mirror"] = l.Mirror, ["cover"] = l.Cover, ["enabled"] = l.Enabled,
                ["sheet"] = JsonSerializer.SerializeToNode(l.Sheet ?? Array.Empty<float[]>()),
            }).ToArray()),
        };
        if (into is { } i) { plan["texture"] = i.Texture; plan["textureOut"] = i.Out; }
        return plan;
    }

    /// <summary>A built livery and what was done, model by model. <c>CloseOnly</c>: only the car's most detailed model carries it, which the game draws only
    /// with the camera right at the car (its middle model, drawn from a few metres away, has nothing to print with). <c>Missed</c>: how much of the paint that
    /// should carry it is without, 0 to 1, where that is the most: the game's models hold only so many triangles.</summary>
    public sealed record Built(List<string> Lines, int Added, List<string> Files, bool CloseOnly, double Missed = 0);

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
            (project.Texture, project.Store) = StoreTexture.New(StoreTexture.Vehicles);
        var liveries = own is { AddOn: null } && !project.Windows ? await ShopLiveries.AllAsync(vehicle.Name) : new();
        if (liveries.Where(l => l.TakesPicture).OrderBy(l => l.Sold ? 0 : 1).ThenBy(l => l.Kind == "design" ? 1 : 0).FirstOrDefault() is { } shown)
            return await InPaintAsync(vehicle, project, folder, own!, shown, liveries);
        await OutOfPaintAsync(project, folder);
        var picture = StoreTexture.FileIn(folder, project.Store, project.Texture);
        var plan = Plan(vehicle, project, folder, (project.Texture, picture));
        var file = Path.Combine(WorkDir, $"{NameOf(vehicle, own)}-build.json");
        Directory.CreateDirectory(WorkDir);
        if (own != null)
        {
            PutOwn(plan, vehicle, folder, own);
        }
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-build", "--game", S.GameFolder, "--plan", file, "--out", folder }), $"Building {vehicle.Title}'s livery");
        var lines = new List<string>();
        var files = new List<string> { Path.GetRelativePath(folder, picture).Replace('\\', '/') };
        int added = 0;
        double missed = 0;
        foreach (var e in node["entries"] as JsonArray ?? new())
        {
            var name = Path.GetFileName((string?)e!["entry"]);
            if (e["out"] is { } o) files.Add(Path.GetRelativePath(folder, (string)o!).Replace('\\', '/'));
            var levels = (e["levels"] as JsonArray ?? new()).Select(l => l!["added"] is { } a ? $"{a.GetValue<int>()} triangles" : (string?)l["note"] ?? "").ToList();
            added += (e["levels"] as JsonArray ?? new()).Sum(l => l!["added"]?.GetValue<int>() ?? 0);
            foreach (var l in (e["levels"] as JsonArray ?? new()).Where(l => l!["skipped"] != null))
                if ((double)l!["skipped"]! is var no and > 0) missed = Math.Max(missed, no / (no + (double)l["added"]!));
            lines.Add(e["note"] is { } n ? $"{name}: {(string?)n}" : $"{name}: {string.Join("; ", levels)}");
        }
        // a model of the last build that the car no longer gets a livery in must not stay
        TakeOut(project.Built.Except(files, StringComparer.OrdinalIgnoreCase), folder);
        project.Built = files;
        await project.SaveAsync(folder);
        return new Built(lines, added, files, (string?)node["reach"] == "close", missed);
    }

    /// <summary>Has a plan print on a converted car's own models, which are kept without the livery beside the mod's parts.</summary>
    private static void PutOwn(JsonObject plan, VehicleInfo vehicle, string folder, SavedPartsMod own)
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

    /// <summary>
    /// Puts the livery in the paint of a converted car, which shows it at every distance: its models get the livery's layout, one of the car's looks
    /// (<paramref name="shown"/>) the picture, and every version of the car that look, as another livery of the game's would lie on the paint anyhow.
    /// </summary>
    private static async Task<Built> InPaintAsync(VehicleInfo vehicle, LiveryProject project, string folder, SavedPartsMod own, ShopLivery shown, List<ShopLivery> liveries)
    {
        if (project.Mask == null || project.MaskStore == null) (project.Mask, project.MaskStore) = StoreTexture.New(StoreTexture.Vehicles);
        string picture = StoreTexture.FileIn(folder, project.Store!, project.Texture!), mask = StoreTexture.FileIn(folder, project.MaskStore, project.Mask);
        Directory.CreateDirectory(WorkDir);
        var plan = Plan(vehicle, project, folder, null);
        PutOwn(plan, vehicle, folder, own);
        var file = Path.Combine(WorkDir, $"{NameOf(vehicle, own)}-build.json");
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-wrap", "--game", S.GameFolder, "--plan", file, "--picture", picture, "--mask", mask }), $"Building {vehicle.Title}'s livery");
        var data = DataChanges.Read(folder, ShopLiveries.EntryOf(vehicle.Name));
        foreach (var (at, value) in shown.With(project.Texture!, project.Mask)) data.Values[at] = value;
        data.Write(folder, ShopLiveries.EntryOf(vehicle.Name));
        await WearAsync(folder, vehicle.Name, liveries, shown);
        project.InPaint = shown.Look;
        var lines = new List<string>();
        var files = new[] { picture, mask }.Select(f => Path.GetRelativePath(folder, f).Replace('\\', '/')).ToList();
        int added = 0;
        double missed = 0;
        foreach (var e in node["entries"] as JsonArray ?? new())
        {
            files.Add(Path.GetRelativePath(folder, (string)e!["out"]!).Replace('\\', '/'));
            var levels = (e["levels"] as JsonArray ?? new()).Select(l => (Added: l!["added"]!.GetValue<int>(), Skipped: l["skipped"]!.GetValue<int>())).ToList();
            added += levels.Sum(l => l.Added);
            foreach (var l in levels.Where(l => l.Skipped > 0)) missed = Math.Max(missed, (double)l.Skipped / (l.Skipped + l.Added));
            lines.Add($"{Path.GetFileName((string?)e["entry"])}: in the paint of {string.Join("; ", levels.Select(l => $"{l.Added} triangles"))}");
        }
        TakeOut(project.Built.Except(files, StringComparer.OrdinalIgnoreCase), folder);
        project.Built = files;
        await project.SaveAsync(folder);
        return new Built(lines, added, files, false, missed);
    }

    /// <summary>Gives every version of a car the livery <paramref name="shown"/> in place of its own, or (null) its own back.</summary>
    private static async Task WearAsync(string folder, string vehicle, List<ShopLivery> liveries, ShopLivery? shown)
    {
        uint of = Vehicles.Joaat(vehicle);
        var data = await VehicleData.GetAsync();
        // with the parts that say a car has none: of several the game takes the first
        var all = liveries.Select(l => Convert.ToUInt32(l.Part, 16)).Concat(data.Liveries).ToHashSet();
        var changes = new VehicleChanges(folder, vehicle, null);
        var to = changes.Of(of);
        foreach (var r in data.Recipes.Where(r => r.Vehicle == of))
        {
            var at = $"B411FA7E[{r.Name:X8}]/E89B8540";
            var now = to.Lists.TryGetValue(at, out var list) ? list.Now.Select(h => Convert.ToUInt32(h[2..], 16)).ToArray() : r.Parts;
            var parts = (shown != null ? new[] { Convert.ToUInt32(shown.Part, 16) } : r.Parts.Where(all.Contains)).Concat(now.Where(p => !all.Contains(p))).ToArray();
            to.Lists.Remove(at);
            if (!parts.ToHashSet().SetEquals(r.Parts)) to.Lists[at] = (DataChanges.Hashes(r.Parts), DataChanges.Hashes(parts));
        }
        await changes.SaveAsync();
    }

    /// <summary>Takes back what <see cref="InPaintAsync"/> changed in the car's data.</summary>
    private static async Task OutOfPaintAsync(LiveryProject project, string folder)
    {
        if (project.InPaint is not { } look) return;
        ForgetLook(project.Vehicle, look, folder);
        await WearAsync(folder, project.Vehicle, await ShopLiveries.AllAsync(project.Vehicle), null);
        project.InPaint = null;
    }

    private static void ForgetLook(string vehicle, string look, string folder)
    {
        var entry = ShopLiveries.EntryOf(vehicle);
        var data = DataChanges.Read(folder, entry);
        foreach (var at in data.Values.Keys.Where(k => k.StartsWith(ShopLivery.At(look), StringComparison.Ordinal)).ToList()) data.Values.Remove(at);
        data.Write(folder, entry);
    }

    /// <summary>
    /// Puts the livery in the place of one the shops sell: its picture in the car's own livery layout and the mask of where it shows,
    /// both new textures, and the change of the car's look that names them. The car's models stay as they are.
    /// </summary>
    public static async Task<Built> WrapAsync(VehicleInfo vehicle, LiveryProject project, ShopLivery shop, string folder)
    {
        if (!project.Layers.Any(l => l.Enabled)) throw new InvalidOperationException("Add a picture first.");
        if (project.Texture == null || project.Store == null) (project.Texture, project.Store) = StoreTexture.New(StoreTexture.Vehicles);
        if (project.Mask == null || project.MaskStore == null) (project.Mask, project.MaskStore) = StoreTexture.New(StoreTexture.Vehicles);
        string picture = StoreTexture.FileIn(folder, project.Store, project.Texture), mask = StoreTexture.FileIn(folder, project.MaskStore, project.Mask);
        Directory.CreateDirectory(WorkDir);
        var file = Path.Combine(WorkDir, $"{vehicle.Name}@{shop.Look}-build.json");
        await File.WriteAllTextAsync(file, Plan(vehicle, project, folder, null).ToJsonString());
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "livery-wrap", "--game", S.GameFolder, "--plan", file, "--picture", picture, "--mask", mask }), $"Building {vehicle.Title}'s livery");
        var data = DataChanges.Read(folder, ShopLiveries.EntryOf(vehicle.Name));
        foreach (var (at, value) in shop.With(project.Texture, project.Mask)) data.Values[at] = value;
        data.Write(folder, ShopLiveries.EntryOf(vehicle.Name));
        project.Built = new[] { picture, mask }.Select(f => Path.GetRelativePath(folder, f).Replace('\\', '/')).ToList();
        await project.SaveAsync(folder);
        int shown = node["shown"]!.GetValue<int>();
        var lines = new List<string> { $"{vehicle.Name}, {shop.Name}: {shown} of {node["panels"]} texels show it, {node["shared"]} are on two panels" };
        return new Built(lines, shown, project.Built, false);
    }

    /// <summary>Takes the livery out of the mod: its models, its picture and its project.</summary>
    public static async Task RemoveAsync(LiveryProject project, string folder)
    {
        TakeOut(project.Built, folder);
        await OutOfPaintAsync(project, folder);
        if (project.Look is { } look) ForgetLook(project.Vehicle, look, folder);
        // a converted car's models are its own again
        foreach (var f in project.Built)
            if (BaseIn(folder, f) is { } plain && File.Exists(plain)) File.Delete(plain);
        var file = LiveryProject.FileOf(folder, project.Vehicle, project.Look);
        if (File.Exists(file)) File.Delete(file);
    }

    private static string BaseIn(string folder, string built) => Path.Combine(folder, "vcs-sources", "livery-base", built.Replace('/', Path.DirectorySeparatorChar));

    /// <summary>Takes away what the last build wrote: a converted car's models go back to what they were.</summary>
    private static void TakeOut(IEnumerable<string> built, string folder)
    {
        foreach (var f in built.ToList())
        {
            var path = Path.Combine(folder, f.Replace('/', Path.DirectorySeparatorChar));
            if (File.Exists(BaseIn(folder, f))) File.Copy(BaseIn(folder, f), path, overwrite: true);
            else if (File.Exists(path)) File.Delete(path);
        }
    }

    /// <summary>Where a mod keeps the texture its converted car's livery picture (the car's own, from Forza) went into.</summary>
    private static string ConvertedFile(string folder) => Path.Combine(folder, "vcs-sources", "livery.json");

    /// <summary>The texture a mod's converted car's livery took, or null.</summary>
    public static Donor? ConvertedIn(string folder)
    {
        try { return File.Exists(ConvertedFile(folder)) ? JsonSerializer.Deserialize<Donor>(File.ReadAllText(ConvertedFile(folder)), Json) : null; }
        catch (Exception ex) when (ex is IOException or JsonException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>
    /// The plan part of a converted car's livery (parts.rs <c>livery</c>): the texture the mod had for it, or a new
    /// one, with its picture's file in <paramref name="build"/>, which is kept there too.
    /// </summary>
    public static async Task<JsonObject> ConvertedPlanAsync(string folder, string build)
    {
        var donor = ConvertedIn(folder);
        if (donor == null)
        {
            var (texture, store) = StoreTexture.New(StoreTexture.Vehicles);
            donor = new(texture, store, Size, Size, 99);
        }
        var file = ConvertedFile(build);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, JsonSerializer.Serialize(donor, Json));
        return new JsonObject
        {
            ["texture"] = donor.Texture,
            ["size"] = donor.Width,
            ["textureOut"] = StoreTexture.FileIn(build, donor.Store, donor.Texture),
        };
    }

    /// <summary>A store texture's store, size and format (DXGI).</summary>
    public sealed record Donor(string Texture, string Store, int Width, int Height, int Format);

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
}
