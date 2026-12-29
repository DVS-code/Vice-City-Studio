using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>
/// gta6ts-core: OpenVI's formats adapter over SixNG's decoders. Assembles rigged characters, exports models to GLB
/// and textures to PNG. Everything it writes goes to the work folder.
/// </summary>
public static class Backend
{
    private const string Exe = "gta6ts-core.exe";
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };

    private static AppSettings S => App.Settings;

    private static List<string> Common(string command) =>
        new() { command, "--game", S.GameFolder, "--work", S.WorkFolder };

    internal static Action<string>? ProgressSink(IProgress<ScanProgress>? progress)
    {
        if (progress == null) return null;
        return line =>
        {
            try
            {
                if (JsonNode.Parse(line)?["progress"] is JsonObject p)
                {
                    progress.Report(new ScanProgress(
                        p["phase"]?.GetValue<string>() ?? "",
                        p["done"]?.GetValue<ulong>() ?? 0,
                        p["total"]?.GetValue<ulong>() ?? 0));
                }
            }
            catch (JsonException)
            {
            }
        };
    }

    public static async Task<List<CharacterInfo>> CharactersAsync(IProgress<ScanProgress>? progress = null)
    {
        var result = await ToolRunner.RunAsync(Exe, Common("characters"), onStdErrLine: ProgressSink(progress));
        var node = ToolRunner.ParseJson(result, "Listing characters");
        var all = node["characters"].Deserialize<List<CharacterInfo>>(Json) ?? new();
        // the two one plays have no name in their own files, and come first
        foreach (var (name, display) in new[] { ("player_story000_00", "Lucia"), ("player_story000_01", "Jason") })
            if (all.Find(c => c.Name == name) is { } one) { one.Display ??= display; all.Remove(one); all.Insert(0, one); }
        return all;
    }

    public static async Task<CharacterParts> CharacterPartsAsync(string name)
    {
        var args = Common("character-parts");
        args.Add(name);
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), $"Reading the parts of {name}");
        return node.Deserialize<CharacterParts>(Json) ?? new CharacterParts();
    }

    /// <summary>
    /// Character <paramref name="name"/> as one rigged GLB, wearing <paramref name="parts"/> (default look when null) in the
    /// colours of its outfit <paramref name="outfit"/>.
    /// </summary>
    public static async Task<string> CharacterGlbAsync(string name, IEnumerable<ulong>? parts, int outfit, bool hair, IProgress<ScanProgress>? progress = null)
    {
        var args = Common("character-glb");
        args.Add(name);
        if (parts != null)
        {
            args.Add("--parts");
            args.Add(string.Join(",", parts.Select(p => p.ToString(CultureInfo.InvariantCulture))));
        }
        args.AddRange(new[] { "--outfit", outfit.ToString(CultureInfo.InvariantCulture) });
        if (!hair) args.Add("--no-hair");
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args, onStdErrLine: ProgressSink(progress)), $"Assembling {name}");
        return NormalizePath(node["glb"]!.GetValue<string>());
    }

    /// <summary>Writes an OBJ, with its materials' pictures in it, as the .glb <paramref name="glb"/>. What is returned: the pictures it couldn't read.</summary>
    public static async Task<List<string>> ObjGlbAsync(string obj, string glb)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[] { "obj-glb", obj, "--out", glb }), $"Reading {Path.GetFileName(obj)}");
        return node["unread"]?.AsArray().Select(n => n!.GetValue<string>()).ToList() ?? new();
    }

    public static async Task<List<MaterialReport>> MaterialsAsync(string glb)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[] { "materials", glb }), "Reading materials");
        return node["materials"].Deserialize<List<MaterialReport>>(Json) ?? new();
    }

    /// <summary>Copies a GLB and the textures it points at into <paramref name="folder"/>.</summary>
    public static async Task<string> CopyGlbAsync(string archive, ulong offset, string folder, string name)
    {
        var args = Common("save-model");
        args.AddRange(new[] { archive, offset.ToString(CultureInfo.InvariantCulture), "--out", folder, "--name", name });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Saving the model");
        return NormalizePath(node["out"]!.GetValue<string>());
    }

    /// <summary>
    /// Saves a map model, a member of a drawable dictionary too (its place from 1 in the key's upper 24 bits), with its
    /// pictures in <c>textures/</c> beside it. Gives the file, the member's own name (null for a whole drawable) and how
    /// many pictures came with it.
    /// </summary>
    public static async Task<(string Glb, string? Member, int Textures)> SaveMapModelAsync(string archive, ulong key, string folder, string name)
    {
        var args = Common("save-model");
        args.AddRange(new[] { archive, key.ToString(CultureInfo.InvariantCulture), "--out", folder, "--name", name });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Saving the model");
        return (NormalizePath(node["out"]!.GetValue<string>()), node["member"]?.GetValue<string>(), node["textures"]?.GetValue<int>() ?? 0);
    }

    /// <summary>
    /// Writes an edited glTF of a model (vicerpf's of the same entry) into the decoded entry. Where only points were
    /// moved all else of the model stays; a rebuilt mesh takes the place of the old one ("rebuilt").
    /// </summary>
    /// <summary>
    /// Builds a .glb of the user's own into a copy of <paramref name="carrier"/> (a drawable of levels.rpf), written beside it
    /// in <paramref name="folder"/> as <paramref name="name"/>.zdr. Tells its box in the game's space and its ids.
    /// </summary>
    /// <summary>Builds a .glb into a copy of <paramref name="carrier"/>, written as <paramref name="instead"/>'s drawable (a prop no map places).</summary>
    /// <param name="look">a store's texture the .glb's picture goes into (<c>--texture</c>), its size, and that picture's file</param>
    public static async Task<JsonNode> MapOwnAsync(string glb, string name, string carrier, string folder, string? instead, (string Texture, uint Width, uint Height, string Picture)? look = null, OwnPiece? piece = null, string? bumps = null, string? shine = null)
    {
        var args = new List<string> { "map-own", "--game", S.GameFolder, "--gltf", glb, "--name", name, "--carrier", carrier, "--out", folder };
        if (instead != null) args.AddRange(new[] { "--as", instead });
        if (piece is { Collision: true })
        {
            args.Add("--collision");
            if (piece.Box is { } b) args.AddRange(new[] { "--box", string.Join(",", b.Select(v => v.ToString("R", CultureInfo.InvariantCulture))) });
        }
        else if (piece != null)
        {
            args.AddRange(new[] { "--material", piece.Material?.ToString(CultureInfo.InvariantCulture) ?? "none", "--part", piece.Part.ToString(CultureInfo.InvariantCulture) });
            if (piece.Joined) args.Add("--joined");
            if (piece.Cutout) args.Add("--cutout");
        }
        // how it looks beyond its colours: each a store's texture and the file it goes into, <hash>=<file>
        if (piece is { Kind: not "plain" }) args.AddRange(new[] { "--kind", piece.Kind });
        if (bumps != null) args.AddRange(new[] { "--bumps", bumps });
        if (shine != null) args.AddRange(new[] { "--shine", shine });
        if (look is { } l) args.AddRange(new[] { "--texture", l.Texture, "--size", $"{l.Width}x{l.Height}", "--picture", l.Picture });
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), $"Building {name}");
    }

    /// <summary>The rim (or the tyre) of a model in the place of the game's wheel model <paramref name="model"/>, written into the mod <paramref name="folder"/> (see <c>wheel-build</c>).</summary>
    /// <param name="mesh">only the meshes of this name (a converted Forza car's WheelLF)</param>
    /// <param name="face">"low" or "high": the end of the model's axle its face is at, when that is known (Forza's: high); null finds it</param>
    public static async Task<JsonNode> WheelBuildAsync(string glb, string model, bool tyre, string? mesh, bool flip, string folder, string? face = null, int[]? paints = null)
    {
        var args = new List<string> { "wheel-build", "--game", S.GameFolder, "--model", glb, "--as", model, "--out", folder };
        if (tyre) args.Add("--tyre");
        if (flip) args.Add("--flip");
        if (mesh != null) args.AddRange(new[] { "--mesh", mesh });
        if (face != null) args.AddRange(new[] { "--face", face });
        if (paints != null) args.AddRange(new[] { "--paints", string.Join(',', paints) });
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), tyre ? "Building the tyre" : "Building the rim");
    }

    /// <summary>One material of an own model (or a part of it, when one drawable can't hold it), built as a drawable of its own (see <c>map-own-pieces</c>).</summary>
    /// <param name="Box">what of the model the piece that carries its collision makes solid, its low corner and its high one; null: all of its box</param>
    /// <param name="Kind">plain, bumpy, glass or glow: the shader of the game it is drawn with</param>
    public sealed record OwnPiece(int? Material, int Part, bool Cutout, bool Collision, float[]? Box = null, bool Joined = false, string Kind = "plain", bool Bumps = false, bool Shine = false);

    /// <summary>What an own model is built in, how many of its materials there is no room for, and those whose picture is stretched.</summary>
    public sealed record OwnPieces(List<OwnPiece> Pieces, int Materials, int Left, List<string> Stretched);

    /// <summary>The pieces an own model is built in: first those that carry its collision and draw nothing, then those of its materials.</summary>
    /// <param name="solid">none, box or boxes</param>
    public static async Task<OwnPieces> MapOwnPiecesAsync(string glb, string solid)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[] { "map-own-pieces", "--gltf", glb, "--solid", solid }), "Reading the model's materials");
        return new(node["pieces"]!.AsArray().Select(p => new OwnPiece(p!["material"]?.GetValue<int>(), p["part"]!.GetValue<int>(), p["cutout"]!.GetValue<bool>(), p["collision"]?.GetValue<bool>() == true, p["box"].Deserialize<float[]>(), p["joined"]?.GetValue<bool>() == true,
                p["kind"]?.GetValue<string>() ?? "plain", p["bumps"]?.GetValue<bool>() == true, p["shine"]?.GetValue<bool>() == true)).ToList(),
            node["materials"]!.GetValue<int>(), node["left"]!.GetValue<int>(), node["stretched"]!.AsArray().Select(n => n!.GetValue<string>()).ToList());
    }

    /// <summary>What a .glb of several objects is made of: a .glb for each different mesh, written to <paramref name="folder"/>, and which of them stands where (Y up).</summary>
    public sealed record SceneParts(List<(string File, string Name)> Models, List<(int Model, System.Numerics.Matrix4x4 At)> Places, int Different);

    /// <summary>Takes a .glb apart (see <c>map-scene</c>); without places it is one object, or too many different ones.</summary>
    public static async Task<SceneParts> MapSceneAsync(string glb, string folder)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[] { "map-scene", "--gltf", glb, "--out", folder }), "Reading the model's objects");
        return new(node["models"]!.AsArray().Select(m => (m!["file"]!.GetValue<string>(), m["name"]!.GetValue<string>())).ToList(), node["places"]!.AsArray().Select(p =>
        {
            var v = p!["at"]!.AsArray().Select(x => (float)x!.GetValue<double>()).ToArray();
            return (p["model"]!.GetValue<int>(), new System.Numerics.Matrix4x4(v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10], v[11], v[12], v[13], v[14], v[15]));
        }).ToList(), node["different"]!.GetValue<int>());
    }

    /// <summary>The props of an archive in levels.rpf placed a few times, with their placements (see <c>map-donors</c>).</summary>
    public static async Task<JsonNode> MapDonorsAsync(string archive)
    {
        var args = Common("map-donors");
        args.AddRange(new[] { "--archive", archive });
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Finding props no map places");
    }

    public static async Task<JsonNode> ModelEditAsync(string entry, ulong virt, string glb, string output)
    {
        var args = new List<string> { "model-edit", entry, "--virt", virt.ToString(CultureInfo.InvariantCulture), "--gltf", glb, "--out", output };
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Writing the edited glTF");
    }

    /// <summary>
    /// Writes other UVs into a decoded model: those <paramref name="edited"/> has in place of <paramref name="stock"/>'s,
    /// which is vicerpf's glTF of it, or of the same thing for another distance.
    /// </summary>
    public static async Task<JsonNode> WriteUvsAsync(string entry, ulong virt, string stock, string edited, string output) =>
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[]
        {
            "model-uv", entry, "--virt", virt.ToString(CultureInfo.InvariantCulture), "--before", stock, "--gltf", edited, "--out", output
        }), "Writing the UVs");

    /// <summary>The glTF with the UVs a decoded model has, and which primitives are its own (a car's glTF has wheels too).</summary>
    public static async Task<JsonNode> ReadUvsAsync(string entry, ulong virt, string stock, string output, bool other = false) =>
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[]
        {
            "model-uv-read", entry, "--virt", virt.ToString(CultureInfo.InvariantCulture), "--before", stock, "--out", output
        }), other ? "Reading the mod's version" : "Reading the UVs");

    public static async Task<JsonNode> ArchivesAsync()
    {
        var result = await ToolRunner.RunAsync(Exe, new[] { "archives", "--game", S.GameFolder });
        return ToolRunner.ParseJson(result, "Listing archives");
    }

    public static string NormalizePath(string path) => path.Replace('/', Path.DirectorySeparatorChar);
}

public sealed record ScanProgress(string Phase, ulong Done, ulong Total)
{
    public double Percent => Total == 0 ? 0 : Done * 100.0 / Total;
    public string Label => Phase switch
    {
        "carving" => "Scanning archive",
        "naming" => "Recovering names",
        _ => Phase
    };
}
