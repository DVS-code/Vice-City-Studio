using System.IO.Compression;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>What the site says when it refuses something, in words for the user.</summary>
public sealed class SiteException(HttpStatusCode status, string message) : Exception(message)
{
    public HttpStatusCode Status { get; } = status;
}

public sealed record SharedMod(long Id, string Name, string Category, string Description);

/// <param name="MaxSize">the largest file the site takes, in bytes</param>
public sealed record SiteAccount(string Name, long MaxSize, IReadOnlyList<SharedMod> Mods);

/// <summary>Mods on vicecitymodz.com: sharing them, and the asset library. Nothing is looked up until the user opens the library or presses Share.</summary>
public static class Community
{
    public static string Site { get; } =
#if DEBUG
        Environment.GetEnvironmentVariable("VCS_SITE") is { Length: > 0 } test ? test.TrimEnd('/') :
#endif
        "https://vicecitymodz.com";

    /// <summary>The site's categories, as it names them and as they are shown.</summary>
    public static readonly (string Id, string Label)[] Categories = { ("cars", "Cars"), ("parts", "Parts"), ("liveries", "Liveries"), ("menus", "Menus"), ("characters", "Characters"), ("animations", "Animations"), ("other", "Other") };

    /// <summary>The site's category of plugins for this app. They are listed only when asked for, and shared on the site only.</summary>
    public const string PluginCategory = "plugins";

    public static string LabelOf(string category) => category == PluginCategory ? "Plugins" : Categories.FirstOrDefault(c => c.Id == category).Label;

    private static readonly HttpClient Http = Client();

    private static HttpClient Client()
    {
        var c = new HttpClient { Timeout = Timeout.InfiniteTimeSpan };
        c.DefaultRequestHeaders.UserAgent.ParseAdd("Vice-City-Studio");
        return c;
    }

    private static async Task<(HttpStatusCode Status, JsonNode? Body)> AskAsync(HttpMethod method, string path, string? key, HttpContent? content, TimeSpan limit, CancellationToken stop)
    {
        using var time = CancellationTokenSource.CreateLinkedTokenSource(stop);
        time.CancelAfter(limit);
        using var ask = new HttpRequestMessage(method, Site + path) { Content = content };
        if (key != null) ask.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key);
        using var answer = await Http.SendAsync(ask, time.Token);
        var text = await answer.Content.ReadAsStringAsync(time.Token);
        JsonNode? body = null;
        try { body = JsonNode.Parse(text); } catch (JsonException) { }
        if (!answer.IsSuccessStatusCode)
            throw new SiteException(answer.StatusCode, (body as JsonObject)?["error"]?.GetValue<string>() ?? $"The site answered {(int)answer.StatusCode}. Try again later.");
        return (answer.StatusCode, body);
    }

    private static readonly TimeSpan Short = TimeSpan.FromSeconds(30);
    private static StringContent Json(JsonObject o) => new(o.ToJsonString(), Encoding.UTF8, "application/json");

    /// <summary>Asks for a code, has the user confirm it on the site, where Discord logs them in, and waits for that. Gives the key for this PC.</summary>
    /// <param name="show">gets the code and the page to confirm it on</param>
    public static async Task<string> ConnectAsync(Action<string, string> show, CancellationToken stop)
    {
        var start = (await AskAsync(HttpMethod.Post, "/api/device", null, null, Short, stop)).Body!;
        var device = start["device"]!.GetValue<string>();
        var code = start["code"]!.GetValue<string>();
        show(code, $"{Site}/connect?code={Uri.EscapeDataString(code)}");
        while (true)
        {
            await Task.Delay(2000, stop);
            try
            {
                var (status, body) = await AskAsync(HttpMethod.Post, "/api/device/token", null, Json(new JsonObject { ["device"] = device }), Short, stop);
                if (status == HttpStatusCode.OK) return body!["token"]!.GetValue<string>();
            }
            catch (Exception ex) when (ex is HttpRequestException || (ex is OperationCanceledException && !stop.IsCancellationRequested)) { }   // the connection comes and goes; the code runs out by itself
        }
    }

    public static async Task<SiteAccount> AccountAsync(string key, CancellationToken stop)
    {
        var me = (await AskAsync(HttpMethod.Get, "/api/me", key, null, Short, stop)).Body!;
        return new SiteAccount(me["name"]!.GetValue<string>(), me["maxSize"]!.GetValue<long>(), me["assets"]!.AsArray()
            .Select(a => new SharedMod(a!["id"]!.GetValue<long>(), a["name"]!.GetValue<string>(), a["category"]!.GetValue<string>(), a["description"]!.GetValue<string>())).ToList());
    }

    public static string PageOf(long id) => $"{Site}/assets/{id}";

    /// <summary>A page of the asset library, and whether there is another. The key, when there is one, brings the user's own ratings.</summary>
    public static async Task<(List<LibraryMod> Mods, bool More)> BrowseAsync(string? key, string category, string sort, string search, int page, bool mine, CancellationToken stop)
    {
        var path = $"/api/assets?cat={category}&sort={sort}&page={page}&q={Uri.EscapeDataString(search)}{(mine ? "&mine=1" : "")}";
        var o = (await AskAsync(HttpMethod.Get, path, key, null, Short, stop)).Body!;
        return (o["assets"]!.AsArray().Select(a => new LibraryMod(a!["id"]!.GetValue<long>(), a["name"]!.GetValue<string>(), a["author"]!.GetValue<string>(), a["category"]!.GetValue<string>(),
            a["description"]!.GetValue<string>(), a["picture"]?.GetValue<string>() is { } p ? Site + p : null, a["size"]!.GetValue<long>(), a["sha256"]!.GetValue<string>(), a["downloads"]!.GetValue<long>(),
            a["rating"]!.GetValue<double>(), a["ratings"]!.GetValue<int>(), a["myStars"]!.GetValue<int>(), a["mine"]!.GetValue<bool>(), a["scripts"]!.GetValue<bool>(), a["actions"]!.GetValue<bool>(),
            a["plugin"]?.GetValue<string>(), a["version"]?.GetValue<string>())).ToList(),
            o["more"]!.GetValue<bool>());
    }

    /// <summary>Gives a mod 1 to 5 stars. Returns its average and how many rated it.</summary>
    public static async Task<(double Average, int Count)> RateAsync(string key, long id, int stars, CancellationToken stop)
    {
        var o = (await AskAsync(HttpMethod.Post, $"/api/assets/{id}/rate", key, Json(new JsonObject { ["stars"] = stars }), Short, stop)).Body!;
        return (o["average"]!.GetValue<double>(), o["ratings"]!.GetValue<int>());
    }

    /// <summary>Downloads a mod's .zip and makes sure it is the file the library lists.</summary>
    public static async Task DownloadAsync(LibraryMod mod, string? key, string to, IProgress<double> part, CancellationToken stop)
    {
        using var ask = new HttpRequestMessage(HttpMethod.Get, $"{Site}/assets/{mod.Id}/download");
        if (key != null) ask.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key);
        using var answer = await Http.SendAsync(ask, HttpCompletionOption.ResponseHeadersRead, stop).WaitAsync(TimeSpan.FromSeconds(60), stop);
        if (!answer.IsSuccessStatusCode)
            throw new SiteException(answer.StatusCode, answer.StatusCode == HttpStatusCode.NotFound ? "It is no longer in the library." : "The file is not reachable. Try again later.");
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        await using (var from = await answer.Content.ReadAsStreamAsync(stop))
        await using (var file = File.Create(to))
        {
            var buffer = new byte[1 << 17];
            long done = 0;
            for (int n; (n = await from.ReadAsync(buffer, stop).AsTask().WaitAsync(TimeSpan.FromSeconds(60), stop)) > 0;)
            {
                if ((done += n) > mod.Size) break;
                hash.AppendData(buffer, 0, n);
                await file.WriteAsync(buffer.AsMemory(0, n), stop);
                part.Report((double)done / Math.Max(1, mod.Size));
            }
        }
        if (!Convert.ToHexString(hash.GetHashAndReset()).Equals(mod.Sha256, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("The download is damaged, or the mod was just updated. Refresh and try again.");
    }

    /// <summary>Makes the key useless on the site too.</summary>
    public static Task DisconnectAsync(string key, CancellationToken stop) => AskAsync(HttpMethod.Post, "/api/device/disconnect", key, null, Short, stop);

    /// <summary>What of a mod's folder is shared: what gets installed, so its manifest, the files that lists, and its scripts and actions. The
    /// pictures and models it was made from stay on this PC.</summary>
    public static List<string> FilesOf(string folder)
    {
        var root = Path.GetFullPath(folder).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        var files = new List<string>();
        const string manifest = "vicerpf-mod.json";
        if (File.Exists(root + manifest))
        {
            files.Add(manifest);
            foreach (var f in JsonNode.Parse(File.ReadAllText(root + manifest))?["files"]?.AsArray() ?? new JsonArray())
            {
                var name = f!.GetValue<string>().Replace('\\', '/');
                var full = Path.GetFullPath(Path.Combine(root, name));
                if (!full.StartsWith(root, StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException($"{name} is not in the mod's folder.");
                if (!File.Exists(full)) throw new FileNotFoundException($"{name} is missing. Save the mod again.");
                files.Add(name);
            }
        }
        var own = Path.Combine(root, "vcs");
        if (Directory.Exists(own)) files.AddRange(Directory.EnumerateFiles(own, "*", SearchOption.AllDirectories).Select(f => Path.GetRelativePath(root, f).Replace('\\', '/')));
        return files.Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }

    /// <summary>What a mod would tell others about this PC: its files that name the Windows user or a folder of theirs, each with what it says.</summary>
    public static List<string> Private(string folder, CancellationToken stop = default) => Private(folder, Environment.UserName, Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), stop);

    public static List<string> Private(string folder, string user, string home, CancellationToken stop = default)
    {
        var found = new List<string>();
        // a path as it is, with / for \\, and as JSON and Lua write it; any user's folder counts, not only this one's
        string[] looks = { home, home.Replace('\\', '/'), home.Replace("\\", "\\\\"), ":\\Users\\", ":/Users/", ":\\\\Users\\\\" };
        var bytes = looks.Where(l => l.Length > 3).SelectMany(l => new[] { Encoding.UTF8.GetBytes(l.ToLowerInvariant()), Encoding.Unicode.GetBytes(l.ToLowerInvariant()) }).ToArray();
        foreach (var f in FilesOf(folder))
        {
            stop.ThrowIfCancellationRequested();
            var data = File.ReadAllBytes(Path.Combine(folder, f));
            bool text = data.Length < 4 << 20 && Array.IndexOf(data, (byte)0) < 0;
            // the name by itself only in texts: in a model it would be chance
            if (text && user.Length > 2 && System.Text.RegularExpressions.Regex.IsMatch(Encoding.UTF8.GetString(data), $@"(?<!\w){System.Text.RegularExpressions.Regex.Escape(user)}(?!\w)", System.Text.RegularExpressions.RegexOptions.IgnoreCase))
            {
                found.Add($"{f}: your Windows user name");
                continue;
            }
            for (int i = 0; i < data.Length; i++) if (data[i] is >= (byte)'A' and <= (byte)'Z') data[i] += 32;
            if (bytes.Any(b => data.AsSpan().IndexOf(b) >= 0)) found.Add($"{f}: a folder of a Windows user");
        }
        return found;
    }

    /// <summary>Packs the mod into a .zip that has one folder, named as the mod, for Install mod folder.</summary>
    public static void Pack(string folder, string to, IProgress<double> part, CancellationToken stop)
    {
        var files = FilesOf(folder);
        if (files.Count == 0) throw new InvalidDataException("There is no mod in this folder.");
        var top = new DirectoryInfo(folder).Name;
        long all = Math.Max(1, files.Sum(f => new FileInfo(Path.Combine(folder, f)).Length)), done = 0;
        using var zip = ZipFile.Open(to, ZipArchiveMode.Create);
        var buffer = new byte[1 << 17];
        foreach (var f in files)
        {
            using var from = File.OpenRead(Path.Combine(folder, f));
            using var into = zip.CreateEntry($"{top}/{f}", CompressionLevel.Fastest).Open();
            for (int n; (n = from.Read(buffer)) > 0;)
            {
                stop.ThrowIfCancellationRequested();
                into.Write(buffer, 0, n);
                part.Report((double)(done += n) / all);
            }
        }
    }

    /// <summary>Sends a packed mod in parts. Gives its page.</summary>
    /// <param name="replaces">the shared mod this is a new version of, null for a new one</param>
    public static async Task<string> UploadAsync(string key, string zip, string name, string category, string description, string? picture, long? replaces, IProgress<double> part, CancellationToken stop)
    {
        await using var file = File.OpenRead(zip);
        var about = new JsonObject { ["name"] = name, ["category"] = category, ["description"] = description, ["size"] = file.Length };
        if (replaces != null) about["asset"] = replaces;
        var up = (await AskAsync(HttpMethod.Post, "/api/uploads", key, Json(about), Short, stop)).Body!;
        var id = up["id"]!.GetValue<string>();
        int size = up["partSize"]!.GetValue<int>(), parts = up["parts"]!.GetValue<int>();
        if (picture != null)
            await AskAsync(HttpMethod.Put, $"/api/uploads/{id}/picture", key, new ByteArrayContent(await File.ReadAllBytesAsync(picture, stop)), TimeSpan.FromMinutes(5), stop);

        var buffer = new byte[size];
        for (int i = 0; i < parts; i++)
        {
            int n = await file.ReadAtLeastAsync(buffer, size, throwOnEndOfStream: false, stop);
            for (int tries = 1; ; tries++)
            {
                try
                {
                    await AskAsync(HttpMethod.Put, $"/api/uploads/{id}/{i}", key, new ByteArrayContent(buffer, 0, n), TimeSpan.FromMinutes(14), stop);
                    break;
                }
                // a part can be sent again: it goes to the same place
                catch (Exception ex) when (tries < 4 && !stop.IsCancellationRequested
                    && ex is HttpRequestException or OperationCanceledException or SiteException { Status: HttpStatusCode.Conflict or >= HttpStatusCode.InternalServerError })
                {
                    await Task.Delay(TimeSpan.FromSeconds(2 * tries), stop);
                }
            }
            part.Report((i + 1.0) / parts);
        }
        var made = (await AskAsync(HttpMethod.Post, $"/api/uploads/{id}/finish", key, null, TimeSpan.FromMinutes(5), stop)).Body!;
        return $"{Site}/assets/{made["id"]!.GetValue<long>()}";
    }
}
