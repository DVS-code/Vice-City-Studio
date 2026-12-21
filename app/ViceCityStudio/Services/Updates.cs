using System.Diagnostics;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <param name="Sha256">what GitHub says the file's digest is</param>
public sealed record Release(Version Version, string Notes, string Page, string Url, long Size, string Sha256);

/// <summary>New versions of the app, from its releases on GitHub. Nothing is looked up until the user asks for it.</summary>
public static class Updates
{
    public const string ReleasesPage = "https://github.com/DVS-code/Vice-City-Studio/releases";
    public const string DiscordPage = "https://discord.gg/xfcRJTG3Z6";

    private static string Api =>
#if DEBUG
        Environment.GetEnvironmentVariable("VCS_UPDATES") is { Length: > 0 } test ? test :
#endif
        "https://api.github.com/repos/DVS-code/Vice-City-Studio/releases/latest";

    private static readonly HttpClient Http = Client();

    private static HttpClient Client()
    {
        var c = new HttpClient { Timeout = Timeout.InfiniteTimeSpan };
        c.DefaultRequestHeaders.UserAgent.ParseAdd("Vice-City-Studio");
        c.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return c;
    }

    public static Version Current => typeof(App).Assembly.GetName().Version is { } v ? new Version(v.Major, v.Minor, Math.Max(0, v.Build)) : new Version(0, 0, 0);

    /// <summary>The newest release, whether it is newer than this version or not.</summary>
    public static async Task<Release> LatestAsync(CancellationToken stop)
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(stop);
        limit.CancelAfter(TimeSpan.FromSeconds(20));
        using var answer = await Http.GetAsync(Api, limit.Token);
        answer.EnsureSuccessStatusCode();
        var r = JsonNode.Parse(await answer.Content.ReadAsStringAsync(limit.Token))!;
        var tag = r["tag_name"]!.GetValue<string>();
        if (!Version.TryParse(tag.TrimStart('v', 'V'), out var v)) throw new InvalidDataException($"The newest release is called {tag}.");
        var setup = r["assets"]!.AsArray().FirstOrDefault(a => a!["name"]!.GetValue<string>().EndsWith("Setup.exe", StringComparison.OrdinalIgnoreCase))
            ?? throw new InvalidDataException("The newest release has no setup program.");
        var digest = setup["digest"]?.GetValue<string>() ?? "";
        return new Release(new Version(v.Major, v.Minor, Math.Max(0, v.Build)), r["body"]?.GetValue<string>() ?? "", r["html_url"]?.GetValue<string>() ?? ReleasesPage,
            setup["browser_download_url"]!.GetValue<string>(), setup["size"]!.GetValue<long>(), digest.StartsWith("sha256:") ? digest[7..] : "");
    }

    /// <summary>Downloads the release's setup program and makes sure it is the file that was published.</summary>
    public static async Task<string> DownloadAsync(Release r, IProgress<double> part, CancellationToken stop)
    {
        if (r.Sha256.Length != 64) throw new InvalidDataException("GitHub gives no checksum for this download.");
        var folder = Path.Combine(AppSettings.DataFolder, "updates");
        Directory.CreateDirectory(folder);
        foreach (var old in Directory.EnumerateFiles(folder, "Vice City Studio Setup*"))
            try { File.Delete(old); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        var to = Path.Combine(folder, $"Vice City Studio Setup {r.Version}.exe");
        var half = to + ".part";

        using var answer = await Http.GetAsync(r.Url, HttpCompletionOption.ResponseHeadersRead, stop);
        answer.EnsureSuccessStatusCode();
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        await using (var from = await answer.Content.ReadAsStreamAsync(stop))
        await using (var file = File.Create(half))
        {
            var buffer = new byte[1 << 17];
            long done = 0;
            for (int n; (n = await from.ReadAsync(buffer, stop).AsTask().WaitAsync(TimeSpan.FromSeconds(60), stop)) > 0;)
            {
                hash.AppendData(buffer, 0, n);
                await file.WriteAsync(buffer.AsMemory(0, n), stop);
                done += n;
                if (done > r.Size) break;
                part.Report((double)done / Math.Max(1, r.Size));
            }
        }
        if (!Convert.ToHexString(hash.GetHashAndReset()).Equals(r.Sha256, StringComparison.OrdinalIgnoreCase))
        {
            File.Delete(half);
            throw new InvalidDataException("The download is damaged. Try again.");
        }
        File.Move(half, to, true);
        return to;
    }

    /// <summary>Starts the setup program, which waits until this app is closed.</summary>
    public static void Start(string setup)
    {
        var here = AppContext.BaseDirectory.TrimEnd('\\');
        // a copy that wasn't installed is left alone: the setup program then asks where to install
        bool installed = File.Exists(Path.Combine(here, "files.txt")) && File.Exists(Path.Combine(here, "Uninstall.exe"));
        var p = new ProcessStartInfo(setup) { UseShellExecute = false };
        if (installed)
        {
            p.ArgumentList.Add("/dir=" + here);
            p.ArgumentList.Add("/update");
        }
        Process.Start(p);
    }

    public static void Open(string page) => Process.Start(new ProcessStartInfo(page) { UseShellExecute = true });
}
