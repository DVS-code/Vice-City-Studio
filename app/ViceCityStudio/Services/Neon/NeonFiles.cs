using System.IO.Compression;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services.Neon;

/// <summary>Asks the user; false when they say no.</summary>
public delegate Task<bool> NeonAsk(string title, string detail);

/// <summary>
/// Files for Neon. It reads freely in the folders of Vice City Studio and the game, and makes new files among the mods; for anything else, and
/// before a file is overwritten, removed or downloaded, the user is asked. The game's own folder is never written to. What is overwritten or
/// removed is kept in <see cref="Kept"/>.
/// </summary>
public sealed class NeonFiles(NeonAsk ask)
{
    private static string Mods => App.Settings.ProjectsFolder;
    private static string Home => Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(Path.GetFullPath(Mods))) ?? Mods;
    public static string Downloads => Path.Combine(Home, "Neon downloads");
    public static string Pictures => Path.Combine(Home, "Neon pictures");
    public static string Sounds => Path.Combine(Home, "Neon sounds");
    public static bool InSounds(string path) => Within(Path.GetFullPath(path), Sounds);
    public static string Reports => Path.Combine(Home, "Neon reports");
    public static string Kept => Path.Combine(AppSettings.DataFolder, "neon", "kept");

    /// <summary>Folders outside that the user let it read in this chat.</summary>
    private readonly HashSet<string> _allowed = new(StringComparer.OrdinalIgnoreCase);

    private static IEnumerable<string> Free() => new[] { Mods, Downloads, Pictures, Sounds, Reports, App.Settings.WorkFolder, App.Settings.GameFolder, App.Settings.ModsFolderError == null ? App.Settings.ModsFolder : "",
        Path.Combine(AppContext.BaseDirectory, "docs"), Path.Combine(AppContext.BaseDirectory, "data") }.Where(f => !string.IsNullOrWhiteSpace(f));

    private static bool Within(string path, string folder)
    {
        folder = Path.TrimEndingDirectorySeparator(Path.GetFullPath(folder));
        return path.Equals(folder, StringComparison.OrdinalIgnoreCase) || path.StartsWith(folder + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>The full path, with links on the way followed: where it really leads is what counts.</summary>
    public static string Real(string path)
    {
        path = Environment.ExpandEnvironmentVariables(path.Trim().Trim('"'));
        if (!Path.IsPathFullyQualified(path)) path = Path.Combine(Mods, path);
        path = Path.TrimEndingDirectorySeparator(Path.GetFullPath(path));
        if (path.StartsWith(@"\\", StringComparison.Ordinal)) throw new NeonToolException("Only folders of this PC.");
        // a colon after the drive's is a hidden stream of a file
        if (path.IndexOf(':', 2) >= 0) throw new NeonToolException("That is no path of a file.");
        for (int hops = 0; hops < 20; hops++)
        {
            string? link = null, target = null;
            for (var at = path; at != null && Path.GetPathRoot(at) != at; at = Path.GetDirectoryName(at))
            {
                FileSystemInfo info = Directory.Exists(at) ? new DirectoryInfo(at) : new FileInfo(at);
                if (!info.Exists || info.LinkTarget == null) continue;
                (link, target) = (at, info.ResolveLinkTarget(true)?.FullName ?? throw new NeonToolException("That link leads nowhere."));
                break;
            }
            if (link == null) return path;
            path = Path.GetFullPath(target + path[link.Length..]);
        }
        throw new NeonToolException("That link leads in circles.");
    }

    /// <summary>A path it may read; asks for the folder when it is a new one.</summary>
    public async Task<string> ReadableAsync(string path)
    {
        var real = Real(path);
        if (Within(real, Path.Combine(AppSettings.DataFolder, "neon")) && !Within(real, Kept)) throw new NeonToolException("Neon's own chats aren't read.");
        if (Free().Concat(_allowed).Append(AppSettings.DataFolder).Any(f => Within(real, f))) return real;
        var folder = Directory.Exists(real) ? real : Path.GetDirectoryName(real) ?? real;
        if (!await ask("Let Neon read this folder in this chat?", folder)) throw new NeonToolException("The user said no to reading there.");
        _allowed.Add(folder);
        return real;
    }

    private static bool NeverWritten(string real) =>
        App.Settings.GameFolder is { Length: > 0 } game && Within(real, game) && !(App.Settings.ModsFolderError == null && Within(real, App.Settings.ModsFolder))
        || Within(real, AppSettings.DataFolder) && !Within(real, App.Settings.WorkFolder)
        || Within(real, AppContext.BaseDirectory)
        || new[] { Environment.SpecialFolder.Windows, Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86, Environment.SpecialFolder.Startup, Environment.SpecialFolder.CommonStartup }
            .Any(f => Environment.GetFolderPath(f) is { Length: > 0 } p && Within(real, p));

    /// <summary>A path it may write; asks when it lies outside the mods, or a file is there already.</summary>
    public async Task<string> WritableAsync(string path, string what)
    {
        var real = Real(path);
        if (NeverWritten(real)) throw new NeonToolException("Nothing is ever written there: it belongs to the game, Windows or a program.");
        bool there = File.Exists(real), outside = !new[] { Mods, Downloads, Reports }.Any(f => Within(real, f));
        if ((there || outside) && !await ask(there ? $"{what}, in place of the file that is there?" : $"{what}, outside your mod folders?", real)) throw new NeonToolException("The user said no.");
        Directory.CreateDirectory(Path.GetDirectoryName(real)!);
        return real;
    }

    /// <summary>A path that a page of the app will save to.</summary>
    public async Task<string> SavingAsync(string path)
    {
        var real = await WritableAsync(path, "Save a file");
        Keep(real);
        return real;
    }

    /// <summary>Puts a copy of a file aside before it changes.</summary>
    private static void Keep(string real)
    {
        if (!File.Exists(real)) return;
        var to = Aside(real);
        File.Copy(real, to);
    }

    internal static string Aside(string real)
    {
        var folder = Path.Combine(Kept, DateTime.Now.ToString("yyyy-MM-dd HH-mm-ss-fff"));
        for (int i = 2; Directory.Exists(folder); i++) folder = Path.Combine(Kept, DateTime.Now.ToString("yyyy-MM-dd HH-mm-ss-fff") + $"-{i}");
        Directory.CreateDirectory(folder);
        return Path.Combine(folder, Path.GetFileName(real));
    }

    public static string Size(long bytes) => bytes < 1024 ? $"{bytes} B" : bytes < 1 << 20 ? $"{bytes / 1024.0:0.#} KB" : bytes < 1 << 30 ? $"{bytes / 1048576.0:0.#} MB" : $"{bytes / 1073741824.0:0.##} GB";

    public async Task<string> ListAsync(string path, string? find)
    {
        var real = await ReadableAsync(path);
        if (File.Exists(real) && Path.GetExtension(real).Equals(".zip", StringComparison.OrdinalIgnoreCase))
        {
            using var zip = ZipFile.OpenRead(real);
            var inside = zip.Entries.Where(e => find == null || e.FullName.Contains(find, StringComparison.OrdinalIgnoreCase)).ToList();
            return $"{real}: {zip.Entries.Count} entries\n" + string.Join("\n", inside.Take(300).Select(e => $"{e.FullName} ({Size(e.Length)})")) + (inside.Count > 300 ? $"\n… {inside.Count - 300} more: use find" : "");
        }
        if (!Directory.Exists(real)) throw new NeonToolException("There is no such folder.");
        var all = find == null
            ? new DirectoryInfo(real).EnumerateFileSystemInfos()
            : new DirectoryInfo(real).EnumerateFileSystemInfos("*", new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint })
                .Where(f => Path.GetRelativePath(real, f.FullName).Contains(find, StringComparison.OrdinalIgnoreCase));
        var some = await Task.Run(() => all.Take(301).ToList());
        return some.Count == 0 ? "(nothing)" : $"{real}:\n" + string.Join("\n", some.Take(300).OrderBy(f => f is FileInfo).ThenBy(f => f.FullName, StringComparer.OrdinalIgnoreCase)
            .Select(f => Path.GetRelativePath(real, f.FullName) + (f is FileInfo i ? $" ({Size(i.Length)}, {i.LastWriteTime:yyyy-MM-dd HH:mm})" : "\\"))) + (some.Count > 300 ? "\n… more: use find" : "");
    }

    /// <summary>A text, a part at a time; the picture itself for a picture.</summary>
    public async Task<(string? Text, byte[]? Picture, string Type)> ReadAsync(string path, int from)
    {
        var real = await ReadableAsync(path);
        if (!File.Exists(real)) throw new NeonToolException("There is no such file.");
        // always made anew: a picture the API refuses would spoil the rest of the chat
        if (NeonPictures.IsOne(real)) return (null, (await NeonPictures.FromFileAsync(real)).Jpeg, "image/jpeg");
        if (AudioFiles.IsOne(real)) throw new NeonToolException("That is a sound: unpack_sounds tells what is in it.");
        const int part = 40_000;
        using var file = new FileStream(real, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        var head = new byte[Math.Min(file.Length, 4096)];
        file.ReadExactly(head);
        if (head.Contains((byte)0)) throw new NeonToolException($"That is no text: {Size(file.Length)}, begins with {Convert.ToHexString(head.AsSpan(0, Math.Min(16, head.Length)))}.");
        if (file.Length > 200_000_000) throw new NeonToolException("The file is too large to read.");
        file.Position = 0;
        var text = await new StreamReader(file).ReadToEndAsync();
        if (from < 0) from = Math.Max(0, text.Length + from);
        from = Math.Min(from, text.Length);
        var some = text.Substring(from, Math.Min(part, text.Length - from));
        return (from + some.Length < text.Length || from > 0 ? $"(characters {from} to {from + some.Length} of {text.Length})\n{some}" : some, null, "text/plain");
    }

    /// <summary>Makes .wav files of a sound or of all in a bank, in a new folder among Neon's sounds.</summary>
    public async Task<string> UnpackSoundsAsync(string path, string? find)
    {
        var real = await ReadableAsync(path);
        if (!File.Exists(real)) throw new NeonToolException("There is no such file.");
        if (new[] { ".bnk", ".wem", ".pck" }.Contains(Path.GetExtension(real), StringComparer.OrdinalIgnoreCase)) throw new NeonToolException("That is a sound of Wwise, which can't be read: it has to be saved as .wav first.");
        if (!AudioFiles.IsOne(real)) throw new NeonToolException("That is no sound or bank that can be read.");
        var stem = Path.Combine(Sounds, Path.GetFileNameWithoutExtension(real).TrimEnd(' ', '.'));
        var to = stem;
        for (int i = 2; Directory.Exists(to) || File.Exists(to); i++) to = $"{stem} ({i})";
        try
        {
            var (kind, all, missing) = await AudioFiles.UnpackAsync(real, to);
            var some = all.Where(s => find == null || s.Name.Contains(find, StringComparison.OrdinalIgnoreCase)).ToList();
            return $"A {kind} with {all.Count + missing.Count} sound{(all.Count + missing.Count == 1 ? "" : "s")}, unpacked as .wav into {to}:\n"
                + string.Join("\n", some.Take(300).Select(s => FormattableString.Invariant($"{Path.GetFileName(s.File)} ({s.Seconds:0.##} s, {(s.Channels == 1 ? "mono" : "stereo")})"))) + (some.Count > 300 ? $"\n… {some.Count - 300} more: use find" : "")
                + (missing.Count > 0 ? $"\n{missing.Count} can't be read, such as {string.Join("; ", missing.Take(3))}" : "");
        }
        catch (ToolException ex)
        {
            if (Directory.Exists(to) && !Directory.EnumerateFileSystemEntries(to).Any()) Directory.Delete(to);
            throw new NeonToolException(ex.Message);
        }
    }

    public async Task<string> WriteAsync(string path, string text)
    {
        var real = await WritableAsync(path, "Write a file");
        Keep(real);
        await File.WriteAllTextAsync(real + ".neon", text, new UTF8Encoding(false));
        File.Move(real + ".neon", real, true);
        return $"Written: {real}";
    }

    public async Task<string> ReplaceAsync(string path, string old, string text)
    {
        var real = await ReadableAsync(path);
        if (!File.Exists(real)) throw new NeonToolException("There is no such file.");
        var all = await File.ReadAllTextAsync(real);
        int times = old.Length == 0 ? 0 : all.Split(old).Length - 1;
        if (times != 1) throw new NeonToolException(times == 0 ? "The file hasn't got that text." : $"The file has that text {times} times: give more of it.");
        return await WriteAsync(real, all.Replace(old, text));
    }

    public async Task<string> MoveAsync(string from, string to, bool copy)
    {
        var source = await ReadableAsync(from);
        bool folder = Directory.Exists(source);
        if (!folder && !File.Exists(source)) throw new NeonToolException("There is no such file or folder.");
        if (!copy && (NeverWritten(source) || Free().Any(f => Path.TrimEndingDirectorySeparator(Path.GetFullPath(f)).Equals(source, StringComparison.OrdinalIgnoreCase)))) throw new NeonToolException("That stays where it is. Copy it instead.");
        if (Directory.Exists(Real(to))) to = Path.Combine(to, Path.GetFileName(source));
        if (folder && (Directory.Exists(Real(to)) || Within(Real(to), source))) throw new NeonToolException("A folder can't go there: it is there already, or inside itself.");
        bool outside = !copy && !new[] { Mods, Downloads, Reports }.Any(f => Within(source, f));
        if (outside && !await ask("Move this away, outside your mod folders?", source)) throw new NeonToolException("The user said no.");
        var target = await WritableAsync(to, copy ? "Copy a file here" : "Move a file here");
        await Task.Run(() =>
        {
            if (!folder)
            {
                Keep(target);
                if (copy) File.Copy(source, target, true); else File.Move(source, target, true);
                return;
            }
            if (!copy && Path.GetPathRoot(source)!.Equals(Path.GetPathRoot(target), StringComparison.OrdinalIgnoreCase)) { Directory.Move(source, target); return; }
            CopyFolder(source, target);
            if (!copy) Directory.Delete(source, true);
        });
        return $"{(copy ? "Copied" : "Moved")} to {target}";
    }

    internal static void CopyFolder(string from, string to)
    {
        Directory.CreateDirectory(to);
        foreach (var f in Directory.EnumerateFiles(from)) File.Copy(f, Path.Combine(to, Path.GetFileName(f)));
        foreach (var d in Directory.EnumerateDirectories(from).Where(d => new DirectoryInfo(d).LinkTarget == null)) CopyFolder(d, Path.Combine(to, Path.GetFileName(d)));
    }

    public async Task<string> DeleteAsync(string path)
    {
        var real = Real(path);
        bool folder = Directory.Exists(real);
        if (!folder && !File.Exists(real)) throw new NeonToolException("There is no such file or folder.");
        if (NeverWritten(real) || Path.GetPathRoot(real) == real || Free().Any(f => Within(Path.GetFullPath(f), real))) throw new NeonToolException("That can't be removed.");
        if (folder && App.Settings.ModsFolderError == null && Within(real, App.Settings.ModsFolder)) throw new NeonToolException("Installed mods are removed in the Mod Manager.");
        var many = folder ? Directory.EnumerateFiles(real, "*", SearchOption.AllDirectories).Count() : 1;
        if (!await ask(folder ? $"Remove this folder with its {many} files?" : "Remove this file?", real)) throw new NeonToolException("The user said no.");
        var to = Aside(real);
        await Task.Run(() =>
        {
            bool near = Path.GetPathRoot(real)!.Equals(Path.GetPathRoot(to), StringComparison.OrdinalIgnoreCase);
            if (!folder) File.Move(real, to);
            else if (near) Directory.Move(real, to);
            else { CopyFolder(real, to); Directory.Delete(real, true); }
        });
        return $"Removed. It is kept in {to}";
    }

    public async Task<string> ZipAsync(IReadOnlyList<string> from, string to)
    {
        if (from.Count == 0) throw new NeonToolException("Name what goes into it.");
        var sources = new List<string>();
        foreach (var f in from) sources.Add(await ReadableAsync(f));
        if (sources.FirstOrDefault(s => !File.Exists(s) && !Directory.Exists(s)) is { } missing) throw new NeonToolException($"There is no {missing}.");
        if (!to.EndsWith(".zip", StringComparison.OrdinalIgnoreCase)) to += ".zip";
        var target = await WritableAsync(to, "Make a .zip");
        if (sources.Any(s => Within(target, s))) throw new NeonToolException("The .zip can't lie in the folder it is made of.");
        Keep(target);
        int count = await Task.Run(() =>
        {
            int n = 0;
            using (var zip = ZipFile.Open(target + ".neon", ZipArchiveMode.Create))
                foreach (var s in sources)
                    if (File.Exists(s)) { zip.CreateEntryFromFile(s, Path.GetFileName(s)); n++; }
                    else foreach (var f in Directory.EnumerateFiles(s, "*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint }))
                        { zip.CreateEntryFromFile(f, $"{Path.GetFileName(s)}/{Path.GetRelativePath(s, f).Replace('\\', '/')}"); n++; }
            File.Move(target + ".neon", target, true);
            return n;
        });
        return $"{target}: {count} files, {Size(new FileInfo(target).Length)}";
    }

    public async Task<string> UnzipAsync(string path, string to)
    {
        var real = await ReadableAsync(path);
        if (!File.Exists(real)) throw new NeonToolException("There is no such file.");
        var folder = Real(to);
        if (Directory.Exists(folder) && Directory.EnumerateFileSystemEntries(folder).Any()) throw new NeonToolException("Unpack into a new or empty folder.");
        if (File.Exists(folder)) throw new NeonToolException("There is a file of that name.");
        folder = await WritableAsync(folder, "Unpack a .zip");
        return await Task.Run(() =>
        {
            using var zip = ZipFile.OpenRead(real);
            long room = new DriveInfo(Path.GetPathRoot(folder)!).AvailableFreeSpace, total = zip.Entries.Sum(e => e.Length);
            if (total > 50L << 30 || total > room / 2) throw new NeonToolException($"It unpacks to {Size(total)}, which is too much.");
            long written = 0;
            string To(ZipArchiveEntry e) => Path.GetFullPath(Path.Combine(folder, e.FullName));
            if (zip.Entries.Any(e => !Within(To(e), folder) || To(e).IndexOf(':', 2) >= 0)) throw new NeonToolException("The .zip has a file that leads out of its folder. Nothing was unpacked.");
            foreach (var e in zip.Entries)
            {
                var file = To(e);
                if (e.FullName.EndsWith('/') || e.FullName.EndsWith('\\')) { Directory.CreateDirectory(file); continue; }
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                // it may hold more than it says
                using var source = e.Open();
                using var target = new FileStream(file, FileMode.CreateNew);
                var some = new byte[1 << 16];
                for (int n; (n = source.Read(some)) > 0; target.Write(some, 0, n))
                    if ((written += n) > total) throw new NeonToolException("The .zip holds more than it says. It was not unpacked to its end.");
            }
            return $"{zip.Entries.Count} entries, {Size(total)}, in {folder}";
        });
    }

    // ---------- the web ----------

    private static readonly HttpClient Http = new(new HttpClientHandler { AllowAutoRedirect = false }) { Timeout = Timeout.InfiniteTimeSpan };

    /// <summary>Downloads a file once the user has seen its name, where it comes from and its size.</summary>
    /// <param name="known">whether the address came from the user or a page, and wasn't made up</param>
    public async Task<string> DownloadAsync(string url, string? name, bool known, Action<string> say, CancellationToken stop)
    {
        static Uri Check(Uri? u) => u is { IsAbsoluteUri: true, Scheme: "https", HostNameType: UriHostNameType.Dns } && u.Host.Contains('.') && !u.Host.EndsWith(".local", StringComparison.OrdinalIgnoreCase) && u.UserInfo.Length == 0
            ? u : throw new NeonToolException("Only https addresses of the web.");
        Uri.TryCreate(url, UriKind.Absolute, out var at);
        at = Check(at);
        // asking a server already tells it the address, and what may be written in it
        if (!known && !await ask("Look up this file on the web?", $"{at}\nYou are asked again before it is downloaded.")) throw new NeonToolException("The user said no.");
        HttpResponseMessage answer;
        using var time = CancellationTokenSource.CreateLinkedTokenSource(stop);
        time.CancelAfter(TimeSpan.FromMinutes(1));
        try
        {
            for (int hops = 0; ; hops++)
            {
                var get = new HttpRequestMessage(HttpMethod.Get, at);
                get.Headers.UserAgent.ParseAdd("Vice-City-Studio");
                answer = await Http.SendAsync(get, HttpCompletionOption.ResponseHeadersRead, time.Token);
                if ((int)answer.StatusCode is < 300 or >= 400 || answer.Headers.Location is not { } next) break;
                answer.Dispose();
                if (hops == 8) throw new NeonToolException("The address leads on and on.");
                at = Check(new Uri(at, next));
            }
        }
        catch (HttpRequestException ex) { throw new NeonToolException($"Not reached: {ex.Message}"); }
        catch (OperationCanceledException) when (!stop.IsCancellationRequested) { throw new NeonToolException("The site doesn't answer."); }
        time.CancelAfter(Timeout.InfiniteTimeSpan);
        using (answer)
        {
            if (!answer.IsSuccessStatusCode) throw new NeonToolException($"The site answered {(int)answer.StatusCode}.");
            if (answer.Content.Headers.ContentType?.MediaType == "text/html") throw new NeonToolException("That is a web page, not a file. Find the file's own address, or have the user download it.");
            var given = name ?? answer.Content.Headers.ContentDisposition?.FileNameStar ?? answer.Content.Headers.ContentDisposition?.FileName?.Trim('"') ?? WebUtility.UrlDecode(at.Segments[^1]);
            given = Regex.Replace(Path.GetFileName(given.Replace('/', '\\')), "[\\x00-\\x1f<>:\"|?*]", "_").Trim(' ', '.');
            if (given.Length == 0) given = "download";
            if (given.Length > 120) given = given[^120..];
            long? size = answer.Content.Headers.ContentLength;
            bool program = Regex.IsMatch(given, @"\.(exe|dll|asi|msi|bat|cmd|ps1|vbs|js|jar|scr|com|lnk|py|reg|hta)$", RegexOptions.IgnoreCase);
            if (!await ask($"Download {given}?", $"From: {at.Host}\nSize: {(size is { } s ? Size(s) : "not said")}\nAddress: {at}{(program ? "\nThis is a program: only take it from someone you trust." : "")}")) throw new NeonToolException("The user said no to the download.");
            if (size > new DriveInfo(Path.GetPathRoot(Path.GetFullPath(Downloads))!).AvailableFreeSpace / 2) throw new NeonToolException("There isn't room for it.");
            Directory.CreateDirectory(Downloads);
            var file = Path.Combine(Downloads, given);
            for (int i = 2; File.Exists(file); i++) file = Path.Combine(Downloads, $"{Path.GetFileNameWithoutExtension(given)} ({i}){Path.GetExtension(given)}");
            long had = 0;
            try
            {
                await using (var from = await answer.Content.ReadAsStreamAsync(stop))
                await using (var to = new FileStream(file + ".part", FileMode.Create))
                {
                    var some = new byte[1 << 17];
                    var told = DateTime.UtcNow;
                    for (int n; (n = await from.ReadAsync(some, stop)) > 0;)
                    {
                        await to.WriteAsync(some.AsMemory(0, n), stop);
                        had += n;
                        if (had > (size ?? 20L << 30)) throw new NeonToolException("It is larger than the site said. It was not kept.");
                        if ((DateTime.UtcNow - told).TotalSeconds < 0.5) continue;
                        told = DateTime.UtcNow;
                        say($"Downloading {given}: {Size(had)}{(size is { } all ? $" of {Size(all)}" : "")}");
                    }
                }
                if (size is { } whole && had != whole) throw new NeonToolException("The download broke off.");
                File.Move(file + ".part", file);
                // Windows then treats it as a file from the web
                try { await File.WriteAllTextAsync(file + ":Zone.Identifier", "[ZoneTransfer]\r\nZoneId=3\r\n", CancellationToken.None); } catch (IOException) { }
            }
            catch (HttpRequestException) { throw new NeonToolException("The download broke off."); }
            finally { if (File.Exists(file + ".part")) File.Delete(file + ".part"); }
            return $"Downloaded: {file} ({Size(had)})";
        }
    }

    private static readonly Dictionary<string, string> Guides = new();

    /// <summary>A guide of vicecitymodz.com as text, or the app's own copy of it when the site can't be reached.</summary>
    public static async Task<string> GuideAsync(string name, CancellationToken stop)
    {
        name = name.Trim().ToLowerInvariant();
        name = name[(name.LastIndexOf('/') + 1)..];
        if (!Regex.IsMatch(name, "^[a-z0-9-]*$")) throw new NeonToolException("There is no such guide.");
        if (Guides.TryGetValue(name, out var had)) return had;
        var own = Directory.Exists(Path.Combine(AppContext.BaseDirectory, "docs")) ? Directory.GetFiles(Path.Combine(AppContext.BaseDirectory, "docs"), "*.md") : Array.Empty<string>();
        static string Short(string f) => Regex.Replace(Path.GetFileNameWithoutExtension(f), "^[0-9]+-", "");
        // the same guides as on the site, but those that go with this version
        if (own.FirstOrDefault(f => Short(f) == name) is { } here) return Guides[name] = await File.ReadAllTextAsync(here, stop);
        string? text = null;
        try
        {
            using var time = CancellationTokenSource.CreateLinkedTokenSource(stop);
            time.CancelAfter(TimeSpan.FromSeconds(12));
            using var get = new HttpRequestMessage(HttpMethod.Get, $"https://vicecitymodz.com/guides{(name.Length > 0 && name != "guides" ? "/" + name : "")}");
            get.Headers.UserAgent.ParseAdd("Vice-City-Studio");
            using var answer = await Http.SendAsync(get, time.Token);
            if (answer.IsSuccessStatusCode) text = Plain(await answer.Content.ReadAsStringAsync(time.Token));
        }
        catch (Exception ex) when (ex is HttpRequestException or OperationCanceledException or IOException && !stop.IsCancellationRequested) { App.Log($"neon: guide {name}: {ex.Message}"); }
        if (text is { Length: > 200 }) return Guides[name] = text;
        return $"There is no guide \"{name}\". These are there: {string.Join(", ", own.Select(Short))}";
    }

    /// <summary>A page's main part without its tags; headings, lists and links stay readable.</summary>
    internal static string Plain(string html)
    {
        var main = Regex.Match(html, "<main.*?</main>", RegexOptions.Singleline);
        var s = main.Success ? main.Value : html;
        s = Regex.Replace(s, "<(script|style|svg|nav|noscript).*?</\\1>", "", RegexOptions.Singleline);
        s = Regex.Replace(s, "\\s+", " ");
        s = Regex.Replace(s, "<a [^>]*href=\"(/guides/[^\"]+)\"[^>]*>(.*?)</a>", "$2 ($1)");
        s = Regex.Replace(s, "<h([1-3])[^>]*>", m => "\n\n" + new string('#', m.Groups[1].Value[0] - '0') + " ");
        s = Regex.Replace(s, "<li[^>]*>", "\n- ");
        s = Regex.Replace(s, "</(p|div|h[1-6]|ul|ol|tr|pre|section|figure)>|<br ?/?>", "\n");
        s = WebUtility.HtmlDecode(Regex.Replace(s, "<[^>]+>", ""));
        return Regex.Replace(Regex.Replace(s, "[ \\t]+", " "), "\\s*\\n\\s*(?=\\n)", "\n").Trim();
    }
}
