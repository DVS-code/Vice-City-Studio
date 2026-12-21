using System.Globalization;
using System.IO.Compression;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>One field of a plugin's form.</summary>
public sealed class PluginInput
{
    public string Id { get; set; } = "";
    public string Label { get; set; } = "";
    /// <summary>text, number, check, choice, file, folder, entry (a file of the game) or vehicle.</summary>
    public string Type { get; set; } = "text";
    public bool Required { get; set; }
    public JsonNode? Default { get; set; }
    public string Placeholder { get; set; } = "";
    /// <summary>choice: what can be picked.</summary>
    public List<string> Options { get; set; } = new();
    /// <summary>file and entry: the file types, without the dot.</summary>
    public List<string> Extensions { get; set; } = new();
    public double? Min { get; set; }
    public double? Max { get; set; }

    [JsonIgnore] public string Title => Label.Length > 0 ? Label : Id;
}

/// <summary>Something a plugin does, with the form it asks for first.</summary>
public sealed class PluginAction
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Description { get; set; } = "";
    public string Button { get; set; } = "Run";
    /// <summary>mod: what it writes goes into the open mod. files: it stays a folder. none.</summary>
    public string Output { get; set; } = "none";
    public List<PluginInput> Inputs { get; set; } = new();

    /// <summary>The field that takes a file of the game of this type.</summary>
    public PluginInput? EntryInput(string extension) =>
        Inputs.FirstOrDefault(i => i.Type == "entry" && i.Extensions.Contains(extension, StringComparer.OrdinalIgnoreCase));
}

/// <summary>A plugin: a folder with a plugin.json (docs/17-making-plugins.md).</summary>
public sealed class Plugin
{
    public int Api { get; set; }
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Version { get; set; } = "";
    public string Author { get; set; } = "";
    public string Description { get; set; } = "";
    public List<string> Run { get; set; } = new();
    public List<PluginAction> Actions { get; set; } = new();

    [JsonIgnore] public string Folder { get; set; } = "";
    /// <summary>Why it can't be used; null when it can.</summary>
    [JsonIgnore] public string? Problem { get; set; }

    [JsonIgnore] public bool Enabled => Problem == null && App.Settings.Plugins.Contains(Id);
    [JsonIgnore] public string ByLine => string.Join(" · ", new[] { Version.Length > 0 ? $"v{Version}" : "", Author }.Where(t => t.Length > 0));
}

/// <summary>The plugins on this PC: finding, checking, installing, turning on and removing them.</summary>
public static class Plugins
{
    /// <summary>The version of the rules between app and plugin that this app knows.</summary>
    public const int Api = 1;
    public const string Manifest = "plugin.json";

    private const long MaxSize = 2L << 30;
    private static readonly string[] Types = { "text", "number", "check", "choice", "file", "folder", "entry", "vehicle" };
    private static readonly string[] Outputs = { "none", "mod", "files" };
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNameCaseInsensitive = true, AllowTrailingCommas = true, ReadCommentHandling = JsonCommentHandling.Skip
    };

    private static List<Plugin>? _all;

    /// <summary>Raised when a plugin came, went, or was turned on or off.</summary>
    public static event Action? Changed;

    public static string Folder => AppSettings.PluginsFolder;

    /// <summary>What comes with the app: the helper for Python plugins, and the example new plugins start from.</summary>
    public static string SdkFolder => Path.Combine(ToolRunner.ToolsFolder, "plugins", "sdk");
    private static string ExampleFolder => Path.Combine(ToolRunner.ToolsFolder, "plugins", "example");

    public static List<Plugin> All => _all ??= Read();
    public static IEnumerable<Plugin> Enabled => All.Where(p => p.Enabled);

    public static void Reload()
    {
        _all = null;
        Changed?.Invoke();
    }

    /// <summary>What turned-on plugins do with a file of the game of this type.</summary>
    public static List<(Plugin Plugin, PluginAction Action)> For(string extension) =>
        Enabled.SelectMany(p => p.Actions.Where(a => a.EntryInput(extension) != null).Select(a => (p, a))).ToList();

    private static List<Plugin> Read()
    {
        var list = new List<Plugin>();
        if (!Directory.Exists(Folder)) return list;
        foreach (var folder in Directory.GetDirectories(Folder).Order(StringComparer.OrdinalIgnoreCase))
        {
            // one that is being installed has a dot first
            if (Path.GetFileName(folder).StartsWith('.') || !File.Exists(Path.Combine(folder, Manifest))) continue;
            var p = ReadOne(folder);
            if (p.Problem == null && list.Any(o => o.Problem == null && o.Id == p.Id)) p.Problem = $"Another plugin has the id \"{p.Id}\".";
            list.Add(p);
        }
        return list.OrderBy(p => p.Name, StringComparer.CurrentCultureIgnoreCase).ToList();
    }

    /// <summary>Reads a plugin's folder. What is wrong with it is in <see cref="Plugin.Problem"/>.</summary>
    private static Plugin ReadOne(string folder)
    {
        Plugin p;
        try
        {
            p = JsonSerializer.Deserialize<Plugin>(File.ReadAllText(Path.Combine(folder, Manifest)), Json) ?? throw new JsonException("it is empty");
            p.Folder = folder;
            p.Problem = Check(p);
        }
        catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException or NotSupportedException or ArgumentException or NullReferenceException)
        {
            p = new Plugin { Folder = folder, Problem = $"{Manifest} can't be read: {ex.Message}" };
        }
        if (string.IsNullOrWhiteSpace(p.Name)) p.Name = Path.GetFileName(folder);
        return p;
    }

    private static bool IsValidId(string id) => Regex.IsMatch(id, @"\A[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?\z");

    /// <summary>"python" or "dotnet", which run the file named after them; null when the plugin is an .exe.</summary>
    public static string? RunnerOf(Plugin p) => p.Run[0] is "python" or "dotnet" ? p.Run[0] : null;

    /// <summary>The .exe, .py or .dll of a plugin: a file in its own folder.</summary>
    public static string ProgramOf(Plugin p) => Path.GetFullPath(Path.Combine(p.Folder, p.Run[RunnerOf(p) == null ? 0 : 1]));

    private static string? Check(Plugin p)
    {
        // the version first: a newer plugin may use words this app doesn't know
        if (p.Api < 1) return "\"api\" is missing. It has to be 1.";
        if (p.Api > Api) return "It needs a newer Vice City Studio.";
        if (!IsValidId(p.Id)) return "\"id\" has to be small letters, digits and dashes.";
        if (p.Run.Count == 0 || p.Run.Any(string.IsNullOrEmpty)) return "\"run\" is missing: the program to start.";
        if (RunnerOf(p) is { } runner && p.Run.Count < 2) return $"\"run\" names no file after \"{runner}\".";
        var program = ProgramOf(p);
        if (!program.StartsWith(Path.GetFullPath(p.Folder) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) return "\"run\" has to be in the plugin's folder.";
        if (RunnerOf(p) == null && !program.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) return "\"run\" has to start with \"python\" or \"dotnet\", or be an .exe.";
        if (!File.Exists(program)) return $"{Path.GetFileName(program)} is missing.";
        if (p.Actions.Count == 0) return "\"actions\" is empty: it does nothing.";
        if (p.Actions.Select(a => a.Id).Distinct().Count() != p.Actions.Count) return "Two actions have the same id.";
        foreach (var a in p.Actions)
        {
            if (a.Id.Length == 0 || a.Name.Length == 0) return "An action has no \"id\" or no \"name\".";
            if (!Outputs.Contains(a.Output)) return $"{a.Name}: \"output\" is one of {string.Join(", ", Outputs)}.";
            if (a.Inputs.Select(i => i.Id).Distinct().Count() != a.Inputs.Count) return $"{a.Name}: two inputs have the same id.";
            foreach (var i in a.Inputs)
            {
                if (i.Id.Length == 0) return $"{a.Name}: an input has no \"id\".";
                if (!Types.Contains(i.Type)) return $"{a.Name}, {i.Id}: \"type\" is one of {string.Join(", ", Types)}.";
                if (i.Type == "choice" && i.Options.Count == 0) return $"{a.Name}, {i.Id}: a choice needs \"options\".";
                i.Extensions = i.Extensions.Select(e => e.TrimStart('*', '.').ToLowerInvariant()).ToList();
                if (i.Extensions.Any(e => e.Length == 0 || !e.All(char.IsLetterOrDigit))) return $"{a.Name}, {i.Id}: \"extensions\" are file types, like \"png\".";
            }
        }
        return null;
    }

    public static void Enable(Plugin plugin, bool on)
    {
        var list = App.Settings.Plugins;
        if (on == list.Contains(plugin.Id)) return;
        if (on) list.Add(plugin.Id); else list.Remove(plugin.Id);
        App.Settings.Save();
        Changed?.Invoke();
    }

    /// <summary>
    /// Unpacks a .zip next to the plugins and reads it there; nothing of it runs. <see cref="FinishInstall"/> puts it in
    /// its place, <see cref="CancelInstall"/> takes it away again.
    /// </summary>
    public static Plugin Unpack(string zip)
    {
        var at = Path.Combine(Folder, $".install-{Guid.NewGuid():N}");
        Directory.CreateDirectory(at);
        try
        {
            using (var archive = ZipFile.OpenRead(zip))
            {
                if (archive.Entries.Sum(e => e.Length) > MaxSize) throw new ToolException("It is too large for a plugin.");
                archive.ExtractToDirectory(at);   // refuses entries that lead out of the folder
            }
            // the files themselves, or one folder with them
            var root = File.Exists(Path.Combine(at, Manifest)) ? at
                : Directory.GetDirectories(at).FirstOrDefault(d => File.Exists(Path.Combine(d, Manifest)))
                  ?? throw new ToolException($"This .zip isn't a plugin: there is no {Manifest} in it.");
            var plugin = ReadOne(root);
            return plugin.Problem == null ? plugin : throw new ToolException(plugin.Problem);
        }
        catch
        {
            TryDelete(at);
            throw;
        }
    }

    public static void CancelInstall(Plugin unpacked) => TryDelete(UnpackedRoot(unpacked));

    /// <summary>The plugin an unpacked one would take the place of.</summary>
    public static Plugin? Installed(string id) => All.FirstOrDefault(p => p.Problem == null && p.Id == id);

    /// <summary>Puts an unpacked plugin in its place, instead of the one with its id, and turns it on.</summary>
    public static void FinishInstall(Plugin unpacked)
    {
        var old = Installed(unpacked.Id);
        if (old != null && PluginRun.Of(old.Id) is { Running: true }) throw new ToolException($"{old.Name} is running. Stop it first.");
        var root = UnpackedRoot(unpacked);
        var target = old?.Folder ?? Path.Combine(Folder, unpacked.Id);
        if (old == null && Directory.Exists(target)) throw new ToolException($"There is already a folder {target}. Move it away first.");
        string? aside = null;
        if (old != null)
        {
            aside = Path.Combine(Folder, $".old-{Guid.NewGuid():N}");
            Directory.Move(target, aside);
        }
        try { Directory.Move(unpacked.Folder, target); }
        catch
        {
            if (aside != null) Directory.Move(aside, target);
            throw;
        }
        if (aside != null) TryDelete(aside);
        TryDelete(root);
        if (!App.Settings.Plugins.Contains(unpacked.Id)) App.Settings.Plugins.Add(unpacked.Id);
        App.Settings.Save();
        Reload();
    }

    private static string UnpackedRoot(Plugin p) =>
        Path.GetFileName(p.Folder).StartsWith(".install-") ? p.Folder : Path.GetDirectoryName(p.Folder)!;

    /// <summary>Moves a plugin's folder to the recycle bin.</summary>
    public static async Task RemoveAsync(Plugin plugin)
    {
        if (PluginRun.Of(plugin.Id) is { Running: true }) throw new ToolException($"{plugin.Name} is running. Stop it first.");
        var folder = await Windows.Storage.StorageFolder.GetFolderFromPathAsync(plugin.Folder);
        await folder.DeleteAsync(Windows.Storage.StorageDeleteOption.Default);
        // a broken one may say the id of one that stays
        if (plugin.Problem == null && App.Settings.Plugins.Remove(plugin.Id)) App.Settings.Save();
        Reload();
    }

    /// <summary>Starts a plugin of one's own: a copy of the example under a new name, turned on.</summary>
    public static Plugin Create(string name)
    {
        var id = Regex.Replace(name.Trim().ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');
        if (id.Length > 60) id = id[..60].Trim('-');
        if (!IsValidId(id)) throw new ToolException("The name needs some letters or digits (a to z, 0 to 9).");
        var target = Path.Combine(Folder, id);
        if (Directory.Exists(target) || All.Any(p => p.Id == id)) throw new ToolException($"There is already a plugin \"{id}\".");
        var manifest = JsonNode.Parse(File.ReadAllText(Path.Combine(ExampleFolder, Manifest)))!.AsObject();
        manifest["id"] = id;
        manifest["name"] = name.Trim();
        manifest["version"] = "0.1.0";
        manifest["author"] = "";
        Directory.CreateDirectory(target);
        foreach (var f in Directory.GetFiles(ExampleFolder))
            if (Path.GetFileName(f) != Manifest) File.Copy(f, Path.Combine(target, Path.GetFileName(f)));
        File.WriteAllText(Path.Combine(target, Manifest), manifest.ToJsonString(new JsonSerializerOptions
        {
            WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping
        }));
        App.Settings.Plugins.Add(id);
        App.Settings.Save();
        Reload();
        return All.First(p => p.Id == id);
    }

    private static void TryDelete(string folder)
    {
        try { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"plugins: {folder} stays: {ex.Message}"); }
    }

    /// <summary>What the form holds for a field, as the plugin gets it; throws with what is wrong with it.</summary>
    public static JsonNode? ValueOf(PluginInput input, string text)
    {
        if (input.Type == "check") return text == "true";
        if (input.Type != "text") text = text.Trim();
        if (input.Type is "file" or "folder") text = text.Trim('"');
        if (text.Length == 0)
        {
            if (input.Required) throw new ToolException($"{input.Title} is still empty.");
            return null;
        }
        switch (input.Type)
        {
            case "number":
                if (!double.TryParse(text, NumberStyles.Float, CultureInfo.CurrentCulture, out var n) && !double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out n)
                    || !double.IsFinite(n)) throw new ToolException($"{input.Title} has to be a number.");
                if (n < input.Min) throw new ToolException($"{input.Title} has to be {input.Min} or more.");
                if (n > input.Max) throw new ToolException($"{input.Title} has to be {input.Max} or less.");
                return n == Math.Floor(n) && Math.Abs(n) < 1e15 ? JsonValue.Create((long)n) : JsonValue.Create(n);
            case "file" when !File.Exists(text): throw new ToolException($"{input.Title}: there is no file {text}");
            case "folder" when !Directory.Exists(text): throw new ToolException($"{input.Title}: there is no folder {text}");
            case "choice" when !input.Options.Contains(text): throw new ToolException($"{input.Title}: pick one of the choices.");
        }
        return text;
    }
}
