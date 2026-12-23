using System.IO.Compression;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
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

/// <summary>Shares mods on vicecitymodz.com. Nothing is sent or looked up until the user presses Share.</summary>
public static class Community
{
    public static string Site { get; } =
#if DEBUG
        Environment.GetEnvironmentVariable("VCS_SITE") is { Length: > 0 } test ? test.TrimEnd('/') :
#endif
        "https://vicecitymodz.com";

    /// <summary>The site's categories, as it names them and as they are shown.</summary>
    public static readonly (string Id, string Label)[] Categories = { ("cars", "Cars"), ("parts", "Parts"), ("liveries", "Liveries"), ("menus", "Menus"), ("characters", "Characters"), ("animations", "Animations"), ("other", "Other") };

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
            catch (HttpRequestException) { }   // the connection comes and goes; the code runs out by itself
        }
    }

    public static async Task<SiteAccount> AccountAsync(string key, CancellationToken stop)
    {
        var me = (await AskAsync(HttpMethod.Get, "/api/me", key, null, Short, stop)).Body!;
        return new SiteAccount(me["name"]!.GetValue<string>(), me["maxSize"]!.GetValue<long>(), me["assets"]!.AsArray()
            .Select(a => new SharedMod(a!["id"]!.GetValue<long>(), a["name"]!.GetValue<string>(), a["category"]!.GetValue<string>(), a["description"]!.GetValue<string>())).ToList());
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
