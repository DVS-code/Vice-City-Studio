using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

public enum FileKind
{
    /// <summary>XML (menu layouts, metadata) or plain text.</summary>
    Code,
    /// <summary>A text table: labels and the words the game shows for them.</summary>
    Table,
    /// <summary>A texture dictionary or store: pictures.</summary>
    Textures
}

/// <summary>A file of the game that can be opened in the File Editor.</summary>
public sealed class GameFileRow
{
    public string Path { get; init; } = "";
    public string Name => Path[(Path.LastIndexOf('/') + 1)..];
    public string Folder => Path.LastIndexOf('/') is var i and > 0 ? Path[..i] : "";
    public string Glyph => GameFiles.KindOf(Path) switch { FileKind.Table => "", FileKind.Textures => "", _ => "" };
}

/// <summary>An opened game file: the form it is edited in, and where that form lies in a mod's folder.</summary>
/// <param name="Entry">its path in the game, archives included</param>
/// <param name="Stock">the game's own version in that form: a file, or a folder of pictures</param>
/// <param name="Form">what a mod's file is called after the entry: ".xml", ".json", "" (the file itself) or "/" (pictures)</param>
public sealed record GameFile(string Entry, FileKind Kind, string Stock, string Form)
{
    public string Name => Entry[(Entry.LastIndexOf('/') + 1)..];

    /// <summary>The edited version in a mod's folder; a folder for pictures.</summary>
    public string In(string modFolder) => Path.Combine(modFolder, Entry.Replace('/', Path.DirectorySeparatorChar)) + (Form == "/" ? "" : Form);

    internal static string? Revision(string path)
    {
        if (!System.IO.File.Exists(path)) return null;
        using var stream = System.IO.File.OpenRead(path);
        return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(stream));
    }

    internal static void CheckRevision(string path, string? expected)
    {
        if (Revision(path) != expected)
            throw new ToolException($"Another editor changed {Path.GetFileName(path)}. Reopen it to use the latest saved version.");
    }
}

/// <summary>
/// The game's files in forms people can edit. vicerpf converts an entry (XML, JSON, PNG), and takes the edited form back
/// when a mod is installed (third_party/vicerpf, src/unconvert.rs).
/// </summary>
public static class GameFiles
{
    private static AppSettings S => App.Settings;
    private static List<GameFileRow>? _all;
    private static string? _allOf;

    private static readonly HashSet<string> Tables = new() { "zldbmt", "pldbmt", "yldbmt" };
    private static readonly HashSet<string> Pictures = new() { "ztd", "ptd", "ytd", "ttpf" };
    private static readonly HashSet<string> Texts = new()
    {
        "zmt", "zmap", "ztyp", "pmt", "pmap", "ptyp", "ymt", "ymap", "ytyp", "meta", "xml", "txt", "dat", "json", "list", "ini", "csv", "zpm", "zkit"
    };

    private static string Extension(string path) => System.IO.Path.GetExtension(path).TrimStart('.').ToLowerInvariant();

    public static FileKind KindOf(string path) => Extension(path) is var e && Tables.Contains(e) ? FileKind.Table : Pictures.Contains(e) ? FileKind.Textures : FileKind.Code;

    public static bool CanEdit(string path) => Extension(path) is var e && (Tables.Contains(e) || Pictures.Contains(e) || Texts.Contains(e));

    /// <summary>The groups of the open dialog.</summary>
    public static readonly (string Name, Func<string, bool> Has)[] Groups =
    {
        ("All files", _ => true),
        ("Menus and HUD", p => p.Contains("/data/ui/")),
        ("Game text (English)", p => p.Contains("/lang/american")),
        ("Game text (all languages)", p => Tables.Contains(Extension(p))),
        ("Textures", p => Pictures.Contains(Extension(p))),
        ("Vehicles", p => p.Contains("vehicle") && !Pictures.Contains(Extension(p))),
        ("Weapons", p => p.Contains("weapon") && !Pictures.Contains(Extension(p))),
        ("Weather and light", p => p.Contains("timecycle") || p.Contains("weather")),
        ("Maps", p => Extension(p) is "zmap" or "ztyp" or "pmap" or "ptyp" or "ymap" or "ytyp"),
    };

    /// <summary>Every file that can be edited. The list is kept in the work folder until an archive changes.</summary>
    public static async Task<List<GameFileRow>> AllAsync()
    {
        var game = S.GameFolder;
        if (_all != null && _allOf == game) return _all;
        var keep = Path.Combine(S.WorkFolder, "files", "list.txt");
        var newest = await Task.Run(() => Directory.EnumerateFiles(S.GameFolder, "*.rpf", SearchOption.AllDirectories).Select(File.GetLastWriteTimeUtc).DefaultIfEmpty().Max());
        if (!File.Exists(keep) || File.GetLastWriteTimeUtc(keep) < newest)
        {
            var found = await ToolRunner.RunAsync(Vicerpf.Exe, new[] { "--exe", S.GameExe, "find", S.GameFolder, "*" }, S.GameFolder);
            if (!found.Ok && found.StdOut.Length == 0) throw new ToolException(found.Combined);
            await Task.Run(() =>
            {
                var stores = Directory.EnumerateFiles(S.GameFolder, "*.ttpf", SearchOption.AllDirectories)
                    .Select(f => Path.GetRelativePath(S.GameFolder, f).Replace('\\', '/'));
                Directory.CreateDirectory(Path.GetDirectoryName(keep)!);
                File.WriteAllLines(keep, found.StdOut.Split('\n').Select(l => l.Trim()).Where(CanEdit).Concat(stores).Order(StringComparer.Ordinal));
            });
        }
        _all = (await File.ReadAllLinesAsync(keep)).Select(l => new GameFileRow { Path = l }).ToList();
        _allOf = game;
        return _all;
    }

    private static readonly Dictionary<string, List<GameFileRow>> Found = new();

    /// <summary>Every file of the game of these types (without the dot), also those the editors can't open.</summary>
    public static async Task<List<GameFileRow>> OfTypesAsync(IReadOnlyCollection<string> types)
    {
        // what can be edited is in the list that is kept: a search takes seconds a type
        if (types.All(t => CanEdit("x." + t))) return (await AllAsync()).Where(r => types.Contains(Extension(r.Path))).ToList();
        var list = new List<GameFileRow>();
        foreach (var type in types)
        {
            if (!Found.TryGetValue(type, out var rows))
            {
                var found = await ToolRunner.RunAsync(Vicerpf.Exe, new[] { "--exe", S.GameExe, "find", S.GameFolder, "*." + type }, S.GameFolder);
                if (!found.Ok && found.StdOut.Length == 0) throw new ToolException(found.Combined);
                Found[type] = rows = found.StdOut.Split('\n').Select(l => l.Trim()).Where(l => l.EndsWith("." + type, StringComparison.OrdinalIgnoreCase))
                    .Select(l => new GameFileRow { Path = l }).ToList();
            }
            list.AddRange(rows);
        }
        return list;
    }

    /// <summary>Opens a file of the game in the form it is edited in.</summary>
    public static async Task<GameFile> OpenAsync(string entry)
    {
        var root = Path.Combine(S.WorkFolder, "files", "stock");
        var at = Path.Combine(root, entry.Replace('/', Path.DirectorySeparatorChar));
        var archive = Path.Combine(S.GameFolder, entry[..(entry.IndexOf(".rpf", StringComparison.OrdinalIgnoreCase) is var i and >= 0 ? i + 4 : entry.Length)].Replace('/', Path.DirectorySeparatorChar));
        var newest = new[] { archive, ToolRunner.ToolPath(Vicerpf.Exe) }.Max(File.GetLastWriteTimeUtc);
        bool Fresh(string path) => File.Exists(path) && File.GetLastWriteTimeUtc(path) > newest;

        GameFile? Have()
        {
            if (Fresh(at + ".json")) return new(entry, FileKind.Table, at + ".json", ".json");
            if (Fresh(at + ".xml")) return new(entry, FileKind.Code, at + ".xml", ".xml");
            if (KindOf(entry) == FileKind.Textures && Directory.Exists(at) && Directory.GetLastWriteTimeUtc(at) > newest) return new(entry, FileKind.Textures, at, "/");
            return Fresh(at) ? new(entry, FileKind.Code, at, "") : null;
        }

        if (entry.EndsWith(".ttpf", StringComparison.OrdinalIgnoreCase)) return new(entry, FileKind.Textures, at, "/");
        if (Have() is { } kept) return kept;
        var full = Path.Combine(S.GameFolder, entry.Replace('/', Path.DirectorySeparatorChar));
        var begun = DateTime.UtcNow;
        var converted = await Vicerpf.ConvertTogetherAsync(full, root);
        // a folder keeps its old time when the pictures in it are written again
        if (KindOf(entry) == FileKind.Textures && Directory.Exists(at) && Directory.EnumerateFiles(at).Any(f => File.GetLastWriteTimeUtc(f) >= begun.AddSeconds(-2)))
            Directory.SetLastWriteTimeUtc(at, DateTime.UtcNow);
        if (Have() is { } file) return file;

        // a text file of the game's own has no other form
        var own = Path.Combine(S.WorkFolder, "files", "raw", Guid.NewGuid().ToString("N"));
        var raw = await Vicerpf.ExtractAsync(full, own);
        if (Directory.Exists(own))
        {
            if (Directory.EnumerateFiles(own, "*", SearchOption.AllDirectories).FirstOrDefault() is { } one)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(at)!);
                File.Move(one, at, true);
            }
            Directory.Delete(own, true);
        }
        if (!File.Exists(at)) throw new ToolException(Reason(converted.Combined + "\n" + raw.Combined, entry));
        if (!await Task.Run(() => IsText(at)))
        {
            File.Delete(at);
            throw new ToolException(Reason(converted.Combined, entry));
        }
        File.SetLastWriteTimeUtc(at, DateTime.UtcNow);
        return new(entry, FileKind.Code, at, "");
    }

    /// <summary>One texture of a texture store (data/ttdb/...ttpf) as a PNG, by its name. Null when the store has none of that name.</summary>
    public static async Task<string?> StoreTextureAsync(string store, string name)
    {
        if (name.AsSpan().IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) return null;
        var root = Path.Combine(S.WorkFolder, "files", "textures");
        var png = Path.Combine(root, Path.GetFileName(store), name + ".png");
        var full = Path.Combine(S.GameFolder, store.Replace('/', Path.DirectorySeparatorChar));
        if (!File.Exists(png) || File.GetLastWriteTimeUtc(png) < File.GetLastWriteTimeUtc(full)) await Vicerpf.ConvertAsync(full + "/" + name, root);
        return File.Exists(png) ? png : null;
    }

    private static string Reason(string said, string entry) =>
        // files converted together are told together: this one's own line first
        said.Split('\n').Select(l => l.Trim()).Where(l => l.Contains("not converted:") || l.StartsWith("error"))
            .OrderByDescending(l => l.Contains(entry[(entry.LastIndexOf('/') + 1)..], StringComparison.OrdinalIgnoreCase)).FirstOrDefault() ?? $"{entry[(entry.LastIndexOf('/') + 1)..]} is in a format that can't be edited yet.";

    private static bool IsText(string path)
    {
        var bytes = File.ReadAllBytes(path);
        if (bytes.Contains((byte)0)) return false;
        try { new UTF8Encoding(false, true).GetString(bytes); return true; }
        catch (ArgumentException) { return false; }
    }

    /// <summary>The words of a text table, by label (or by 0x and the label's hash when its name isn't known).</summary>
    public static async Task<Dictionary<string, string>> ReadTableAsync(string json)
    {
        await using var s = File.OpenRead(json);
        return await JsonSerializer.DeserializeAsync<Dictionary<string, string>>(s) ?? new();
    }

    /// <summary>Writes changed words. Labels that are left out keep the game's own words.</summary>
    public static async Task WriteTableAsync(string json, IEnumerable<KeyValuePair<string, string>> changed)
    {
        var o = new JsonObject();
        foreach (var (k, v) in changed) o[k] = v;
        Directory.CreateDirectory(Path.GetDirectoryName(json)!);
        await File.WriteAllTextAsync(json, o.ToJsonString(new JsonSerializerOptions
        {
            WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping
        }));
    }
}

/// <summary>The mod the File Editor and the Menu Editor save into.</summary>
public static class EditMod
{
    public static event Action? Changed;

    /// <summary>Where a long step of a save tells what it is doing (the Mod bar shows it while it saves); any thread.</summary>
    public static Action<string>? Said { get; set; }

    /// <summary>What the busy texts of saving and installing said, for the tests (`said` takes them); Debug builds only.</summary>
    internal static readonly System.Collections.Concurrent.ConcurrentQueue<string> Trail = new();

    [System.Diagnostics.Conditional("DEBUG")]
    internal static void Leave(string text) => Trail.Enqueue(text);

    public static string Name
    {
        get => ModInstaller.IsValidName(App.Settings.EditMod) ? App.Settings.EditMod : "my-mod";
        set
        {
            if (value == App.Settings.EditMod || !ModInstaller.IsValidName(value)) return;
            App.Settings.EditMod = value;
            App.Settings.Save();
            Changed?.Invoke();
        }
    }

    public static string Folder => ModInstaller.FolderOf(Name);

    /// <summary>The game files the mod changes, by their paths in the game.</summary>
    public static List<string> Files()
    {
        return new SortedSet<string>(Paths(), StringComparer.OrdinalIgnoreCase).ToList();
    }

    private static IEnumerable<string> Paths()
    {
        if (!Directory.Exists(Folder)) yield break;
        foreach (var f in Directory.EnumerateFiles(Folder, "*", SearchOption.AllDirectories))
        {
            var path = Path.GetRelativePath(Folder, f).Replace('\\', '/');
            if (!path.Contains('/') || ModActions.IsProjectDirectory(path.Split('/')[0])) continue;
            // the editors' lists of changes are of the file they are named after
            if (path.EndsWith(".vcsadd", StringComparison.OrdinalIgnoreCase)) path = path[..^7];
            else if (path.EndsWith(".png", StringComparison.OrdinalIgnoreCase) || path.EndsWith(".dds", StringComparison.OrdinalIgnoreCase)) path = path[..path.LastIndexOf('/')];
            else if ((path.EndsWith(".xml") || path.EndsWith(".json")) && GameFiles.CanEdit(path[..path.LastIndexOf('.')])) path = path[..path.LastIndexOf('.')];
            yield return path;
        }
    }

    /// <summary>Whether the mod holds anything: files of the game, scripts or what buttons do.</summary>
    public static bool HasContent => Paths().Any() || ModActions.Any(Folder);

    public static void Raise() => Changed?.Invoke();

    /// <summary>What the pages do when another mod is opened: save into the old one, then read what they show from the new one.</summary>
    // Required pages stay alive when the frame evicts optional views. Keep one binding
    // per editor, and snapshot before awaiting so navigation cannot invalidate a save.
    private static readonly Dictionary<Type, (Func<Task<bool>> Save, Func<Task> Reload)> Pages = new();
    /// <summary>What each page has that isn't saved, in a word or two; null when there is nothing.</summary>
    internal static readonly Dictionary<Type, Func<string?>> Open = new();
    /// <param name="save">saves what isn't saved yet; false when there was nothing</param>
    internal static void Register(Type page, Func<Task<bool>> save, Func<Task> reload) => Pages[page] = (save, reload);

    /// <summary>Saves the car that is open in the Part Editor when it isn't saved: the folder of its mod, or what went wrong;
    /// neither when there was nothing to save.</summary>
    internal static Func<Action<string>, Task<(string? Folder, string? Wrong)>>? SaveCar { get; set; }

    /// <summary>Takes the wheels of a converted car that isn't saved yet out of the open mod: they are the car's, whichever mod is open.
    /// What it returns puts them back into the one that is open then.</summary>
    internal static Func<Func<Task>?>? HoldCarWheels { get; set; }

    /// <summary>Whether an editor other than the Part Editor has something that isn't saved.</summary>
    internal static bool EditorsOpen => Open.Any(o => o.Key != typeof(Views.PartsPage) && o.Value() != null);

    /// <summary>Saves what the editors have open and checks the mod. Null when good, else what is wrong.</summary>
    internal static async Task<string?> SaveAllAsync()
    {
        string? wrong = null;
        await RunAsync(async () =>
        {
            await SaveEditorsAsync();
            if (HasContent) wrong = await ModInstaller.PackageAsync(Folder, Name);
        });
        if (wrong == null) ModActions.Refresh(Folder);
        Raise();
        return wrong;
    }

    private static bool _busy;
    internal static bool Busy => _busy;
    internal static Task RunAsync(Func<Task<bool>> operation) => RunAsync(async () => { _ = await operation(); });
    internal static async Task RunAsync(Func<Task> operation)
    {
        using (Hold()) await operation();
    }

    /// <summary>Keeps the mods' folders for one operation until it is disposed; throws while another has them.</summary>
    internal static IDisposable Hold()
    {
        if (_busy) throw new ToolException("Another editor is saving or opening this mod. Try again when it finishes.");
        _busy = true;
        return new Held();
    }

    private sealed class Held : IDisposable
    {
        private bool _done;
        public void Dispose()
        {
            if (_done) return;
            _done = true;
            _busy = false;
        }
    }

    /// <summary>Saves what the editors have open; whether there was anything to save.</summary>
    internal static async Task<bool> SaveEditorsAsync()
    {
        bool any = false;
        foreach (var page in Pages.Values.ToArray()) any |= await page.Save();
        return any;
    }

    public static bool Exists(string name) => Directory.Exists(ModInstaller.FolderOf(name));

    /// <summary>Goes on under a new name, with everything the mod holds. False when there was nothing to take along.</summary>
    public static async Task<bool> CopyToAsync(string name)
    {
        var (from, whole) = (Folder, ModInstaller.FolderOf(name));
        bool some = Directory.Exists(from) && Directory.EnumerateFileSystemEntries(from).Any();
        if (some)
            await RunAsync(() => Task.Run(() =>
            {
                // under its name only once it is whole
                var part = $"{whole}.copying-{Guid.NewGuid():N}";
                try
                {
                    Directory.CreateDirectory(part);
                    foreach (var f in Directory.EnumerateFiles(from, "*", SearchOption.AllDirectories))
                    {
                        var path = Path.GetRelativePath(from, f);
                        if (path == "vicerpf-mod.json") continue; // it holds the old name; saving writes a new one
                        var to = Path.Combine(part, path);
                        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                        File.Copy(f, to);
                    }
                    Directory.Move(part, whole);
                }
                finally { if (Directory.Exists(part)) Directory.Delete(part, true); }
            }));
        Name = name;
        return some;
    }

    /// <summary>Opens another mod, or starts an empty one.</summary>
    public static Task OpenAsync(string name) => RunAsync(async () =>
    {
        if (!ModInstaller.IsValidName(name)) throw new ToolException("Invalid mod name.");
        // the old mod is checked when something more went into it, not each time another one is opened
        var old = Name;
        var wheels = HoldCarWheels?.Invoke();
        string? error;
        try { error = (await SaveEditorsAsync() || !File.Exists(Path.Combine(Folder, "vicerpf-mod.json"))) && HasContent ? await ModInstaller.PackageAsync(Folder, old) : null; }
        catch
        {
            if (wheels != null) await wheels();
            throw;
        }
        Name = name;
        await ReloadEditorsAsync(wheels);
        // it is saved all the same: a mod with something wrong in it must not keep one from opening another
        if (error != null) _ = App.ShowMessageAsync($"\"{old}\" is saved, but has a problem", error);
    });

    /// <summary>The files of the open mod were replaced: the editors read them again.</summary>
    internal static Task ReloadAsync() => RunAsync(ReloadEditorsAsync);

    /// <summary>A mod's folder was deleted: when it is the open one, the editors show an empty mod, and don't save the old one again.</summary>
    internal static async Task GoneAsync(string folder)
    {
        if (string.Equals(Path.GetFullPath(folder), Path.GetFullPath(Folder), StringComparison.OrdinalIgnoreCase))
        {
            try { await ReloadEditorsAsync(); }
            catch (ToolException ex) { App.Log($"editors after a mod was deleted: {ex.Message}"); }
        }
        Changed?.Invoke();
    }

    private static Task ReloadEditorsAsync() => ReloadEditorsAsync(null);

    /// <param name="wheels">puts the open car's wheels back, when they were taken out already</param>
    internal static async Task ReloadEditorsAsync(Func<Task>? wheels)
    {
        wheels ??= HoldCarWheels?.Invoke();
        CarWheels.Drop();
        // before the pages read the mod, so that they show them
        if (wheels != null) await wheels();
        var errors = new List<string>();
        foreach (var (type, page) in Pages.ToArray())
        {
            try { await page.Reload(); }
            catch (Exception ex) { errors.Add($"{type.Name}: {ex.Message}"); }
        }
        if (errors.Count != 0) throw new ToolException(string.Join("\n", errors));
    }

    /// <summary>Copies files laid out like the game into the mod <paramref name="name"/>, over what it has for them.</summary>
    public static Task AddAsync(string name, string from, IReadOnlyCollection<string> files) => OnUi(async () => { while (_busy) await Task.Delay(200); await RunAsync(async () =>
    {
        // what is open in the editors is saved first, or it would be written over the new files later
        bool open = name.Equals(Name, StringComparison.OrdinalIgnoreCase);
        if (open) await SaveEditorsAsync();
        var folder = ModInstaller.FolderOf(name);
        await Task.Run(() =>
        {
            foreach (var f in files)
            {
                var to = Path.Combine(folder, f);
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                File.Copy(Path.Combine(from, f), to, true);
            }
        });
        if (open) await ReloadEditorsAsync();
        Changed?.Invoke();
    }); });

    private static Task OnUi(Func<Task> work)
    {
        var queue = App.MainWindow.DispatcherQueue;
        if (queue.HasThreadAccess) return work();
        var done = new TaskCompletionSource();
        async void Run()
        {
            try { await work(); done.SetResult(); }
            catch (Exception ex) { done.SetException(ex); }
        }
        if (!queue.TryEnqueue(Run)) done.SetCanceled();
        return done.Task;
    }

    /// <summary>A name no mod has yet.</summary>
    public static string FreeName()
    {
        for (int i = 1; ; i++)
            if ((i == 1 ? "my-mod" : $"my-mod-{i}") is var name && name != Name && !Exists(name)) return name;
    }

    /// <summary>Takes a file's edits out of the mod.</summary>
    public static void Revert(GameFile file)
    {
        var at = file.In(Folder);
        if (file.Form == "/") { if (Directory.Exists(at)) Directory.Delete(at, true); }
        else if (File.Exists(at)) File.Delete(at);
        if (DataChanges.FileIn(Folder, file.Entry) is var list && File.Exists(list))
        {
            File.Delete(list);
            CarWheels.Drop();
        }
        Changed?.Invoke();
    }
}
