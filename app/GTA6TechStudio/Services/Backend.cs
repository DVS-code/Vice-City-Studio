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

    private static Action<string>? ProgressSink(IProgress<ScanProgress>? progress)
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
        return node["characters"].Deserialize<List<CharacterInfo>>(Json) ?? new();
    }

    public static async Task<CharacterParts> CharacterPartsAsync(string name)
    {
        var args = Common("character-parts");
        args.Add(name);
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), $"Reading the parts of {name}");
        return node.Deserialize<CharacterParts>(Json) ?? new CharacterParts();
    }

    /// <summary>Character <paramref name="name"/> as one rigged GLB, wearing <paramref name="parts"/> (default look when null).</summary>
    public static async Task<string> CharacterGlbAsync(string name, IEnumerable<ulong>? parts, bool skeletonOnly = false)
    {
        var args = Common("character-glb");
        args.Add(name);
        if (parts != null)
        {
            args.Add("--parts");
            args.Add(string.Join(",", parts.Select(p => p.ToString(CultureInfo.InvariantCulture))));
        }
        if (skeletonOnly) args.Add("--skeleton");
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), $"Assembling {name}");
        return NormalizePath(node["glb"]!.GetValue<string>());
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
    /// Writes the vertex positions (and normals) of <paramref name="glb"/>, vicerpf's glTF of the entry edited, back into
    /// the decoded entry <paramref name="entry"/> (virtual block <paramref name="virt"/> bytes) as <paramref name="output"/>,
    /// at the same length. Returns the backend's report (vertices matched, moved, ...).
    /// </summary>
    public static async Task<JsonNode> ModelImportAsync(string entry, ulong virt, string glb, string output)
    {
        var args = new List<string> { "model-import", entry, "--virt", virt.ToString(CultureInfo.InvariantCulture), "--gltf", glb, "--out", output };
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Importing the edited glTF");
        return node["report"]!;
    }

    /// <summary>
    /// Puts the meshes of <paramref name="glb"/> (any topology: vertices added or removed) into the decoded entry
    /// <paramref name="entry"/>'s own buffers as <paramref name="output"/>, at the same length; each new vertex takes
    /// its skin and other data from the nearest old vertex. Returns the backend's report (refused geometries say why).
    /// </summary>
    public static async Task<JsonNode> ModelReplaceAsync(string entry, ulong virt, string glb, string output)
    {
        var args = new List<string> { "model-replace", entry, "--virt", virt.ToString(CultureInfo.InvariantCulture), "--gltf", glb, "--out", output };
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, args), "Writing the new mesh");
        return node["report"]!;
    }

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
