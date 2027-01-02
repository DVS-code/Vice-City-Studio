using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using GTA6TechStudio.Views;

namespace GTA6TechStudio.Services.Neon;

/// <param name="Who">you, neon, note (what it says while it works), did, asked, problem or report (its text is the .zip)</param>
/// <param name="Pictures">the files the user added</param>
public sealed record NeonLine(string Who, string Text, IReadOnlyList<string>? Pictures = null);

/// <summary>A chat with Neon, kept as a file of its own. What was sent stays as it was: the API refuses a history that was changed.</summary>
public sealed class NeonChat
{
    private static string Folder => Path.Combine(AppSettings.DataFolder, "neon", "chats");
    private string FilePath => Path.Combine(Folder, $"{Id}.json");

    public string Id { get; private init; } = $"{DateTime.Now:yyyyMMdd-HHmmss}-{Random.Shared.Next(0x10000):x4}";
    public string Title { get; private set; } = "New chat";
    public DateTime Changed { get; private set; } = DateTime.Now;
    public NeonModel Model { get; private init; } = NeonModel.All[0];
    public double Cost { get; private set; }
    public List<NeonLine> Lines { get; } = new();
    public bool Running { get; private set; }

    /// <summary>How hard it thinks. A chat keeps it: changed on the way, all that was said would be paid for again.</summary>
    internal string Effort { get; set; } = "medium";

    private string _system = "";
    private JsonArray _tools = new();
    private readonly JsonArray _messages = new();
    private CancellationTokenSource? _stop;

    /// <summary>A line was added.</summary>
    public event Action<NeonLine>? Added;
    /// <summary>More of what Neon is writing, or null when that is over (its line comes then). True for a note.</summary>
    public event Action<bool, string?>? Writing;
    /// <summary>What it is at, or null when it has finished.</summary>
    public event Action<string?>? Doing;

    private readonly NeonScreen _screen = new();
    private readonly NeonFiles _files;
    private readonly NeonAsk _ask;

    private NeonChat(NeonAsk ask)
    {
        _ask = async (title, detail) =>
        {
            Say("asked", $"{title}\n{detail}");
            _stop!.Token.ThrowIfCancellationRequested();
            bool yes = await ask(title, detail);
            _stop.Token.ThrowIfCancellationRequested();
            Say("asked", yes ? "You allowed it." : "You said no.");
            return yes;
        };
        _files = new(_ask);
    }

    public static NeonChat New(NeonModel model, NeonAsk ask)
    {
        var tabs = ShellPage.Pages.Keys.Concat(Plugins.Enabled.Select(p => ShellPage.PluginTag + p.Id)).ToList();
        return new(ask) { Model = model, _system = NeonTools.Instructions(typeof(App).Assembly.GetName().Version?.ToString(3) ?? "", tabs), _tools = NeonTools.All(tabs) };
    }

    // ---------- keeping ----------

    public static List<(string Id, string Title, DateTime Changed, double Cost)> Saved()
    {
        var all = new List<(string, string, DateTime, double)>();
        if (!Directory.Exists(Folder)) return all;
        foreach (var f in Directory.EnumerateFiles(Folder, "*.json"))
            try
            {
                // its head holds what the list shows
                using var s = File.OpenRead(f);
                var head = new byte[Math.Min(s.Length, 2048)];
                s.ReadExactly(head);
                var line = Encoding.UTF8.GetString(head);
                line = line[..line.IndexOf('\n')];
                var o = JsonNode.Parse(line)!;
                all.Add((Path.GetFileNameWithoutExtension(f), (string)o["title"]!, (DateTime)o["changed"]!, (double)o["cost"]!));
            }
            catch (Exception ex) when (ex is IOException or JsonException or InvalidOperationException or FormatException or ArgumentException or NullReferenceException) { App.Log($"neon: {Path.GetFileName(f)}: {ex.Message}"); }
        return all.OrderByDescending(c => c.Item3).ToList();
    }

    public static NeonChat Open(string id, NeonAsk ask)
    {
        var parts = File.ReadAllText(Path.Combine(Folder, id + ".json")).Split('\n', 2);
        var head = JsonNode.Parse(parts[0])!;
        var body = JsonNode.Parse(parts[1])!;
        var chat = new NeonChat(ask)
        {
            Id = id, Title = (string)head["title"]!, Changed = (DateTime)head["changed"]!, Cost = (double)head["cost"]!,
            Model = NeonModel.Of((string?)body["model"]), _system = (string)body["system"]!, _tools = (JsonArray)body["tools"]!.DeepClone(), Effort = (string?)body["effort"] ?? "medium"
        };
        foreach (var l in (JsonArray)body["lines"]!) chat.Lines.Add(new((string)l!["who"]!, (string)l["text"]!, (l["pictures"] as JsonArray)?.Select(p => (string)p!).ToList()));
        foreach (var m in (JsonArray)body["messages"]!) chat._messages.Add(m!.DeepClone());
        chat.AnswerOpenCalls("The app was closed before this was done.");
        return chat;
    }

    public static void Delete(string id) => File.Delete(Path.Combine(Folder, id + ".json"));

    private void Save()
    {
        Changed = DateTime.Now;
        var head = new JsonObject { ["title"] = Title, ["changed"] = Changed, ["cost"] = Cost }.ToJsonString();
        var body = new JsonObject
        {
            ["model"] = Model.Id, ["effort"] = Effort, ["system"] = _system, ["tools"] = _tools.DeepClone(),
            ["lines"] = new JsonArray(Lines.Select(l =>
            {
                var o = new JsonObject { ["who"] = l.Who, ["text"] = l.Text };
                if (l.Pictures != null) o["pictures"] = new JsonArray(l.Pictures.Select(p => (JsonNode?)p).ToArray());
                return (JsonNode?)o;
            }).ToArray()),
            ["messages"] = _messages.DeepClone()
        }.ToJsonString();
        try
        {
            Directory.CreateDirectory(Folder);
            File.WriteAllText(FilePath + ".tmp", head + "\n" + body);
            File.Move(FilePath + ".tmp", FilePath, true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"neon: chat not saved: {ex.Message}"); }
    }

    private void Say(string who, string text, IReadOnlyList<string>? pictures = null)
    {
        var line = new NeonLine(who, text, pictures);
        Lines.Add(line);
        Added?.Invoke(line);
    }

    /// <summary>The chat as text, for a report.</summary>
    public string Text() => string.Join("\n\n", Lines.Select(l => $"{l.Who switch { "you" => "USER", "neon" => "NEON", "note" => "neon, working", "did" => "  did", "asked" => "  approval", "problem" => "  problem", _ => "  " + l.Who }}: {l.Text}{(l.Pictures is { } p ? $" (added: {string.Join(", ", p.Select(Path.GetFileName))})" : "")}"));

    /// <summary>The pictures the user added, as they were sent, for a report.</summary>
    private List<byte[]> UserPictures() => _messages.Where(m => (string?)m!["role"] == "user" && m["content"] is JsonArray).SelectMany(m => (JsonArray)m!["content"]!)
        .Where(b => (string?)b!["type"] == "image").Select(b => Convert.FromBase64String((string)b!["source"]!["data"]!)).ToList();

    // ---------- talking ----------

    public void Stop() => _stop?.Cancel();

    private JsonObject Body() => new()
    {
        ["model"] = Model.Id,
        ["max_tokens"] = 64000,
        ["stream"] = true,
        ["system"] = _system,
        ["tools"] = _tools.DeepClone(),
        ["messages"] = _messages.DeepClone(),
        ["cache_control"] = new JsonObject { ["type"] = "ephemeral" },
        ["output_config"] = new JsonObject { ["effort"] = Effort },
        ["context_management"] = new JsonObject { ["edits"] = new JsonArray(new JsonObject
        {
            ["type"] = "compact_20260112",
            // Haiku's price goes up fivefold past 100,000
            ["trigger"] = new JsonObject { ["type"] = "input_tokens", ["value"] = Model.Id.Contains("haiku") ? 85_000 : 150_000 }
        }) }
    };

    private const string Betas = "compact-2026-01-12";

    private (JsonObject Body, string Betas) Request()
    {
        var body = Body();
        if (!Model.Fallback) return (body, Betas);
        // another model takes over when this one's safeguards decline by mistake; and its notes while it works are shown
        body["fallbacks"] = "default";
        body["thinking"] = new JsonObject { ["type"] = "adaptive", ["display"] = "updates" };
        return (body, Betas + ",server-side-fallback-2026-07-01,thinking-display-updates-2026-08-18");
    }

    private static JsonObject Result(string id, JsonNode content, bool wrong = false)
    {
        var r = new JsonObject { ["type"] = "tool_result", ["tool_use_id"] = id, ["content"] = content };
        if (wrong) r["is_error"] = true;
        return r;
    }

    /// <summary>Every call of a tool needs its answer before anything else can be said.</summary>
    private void AnswerOpenCalls(string why)
    {
        if (_messages.LastOrDefault() is not JsonObject last || (string?)last["role"] != "assistant") return;
        var calls = ((JsonArray)last["content"]!).Where(b => (string?)b!["type"] == "tool_use").Select(b => (string)b!["id"]!).ToList();
        if (calls.Count > 0) _messages.Add(new JsonObject { ["role"] = "user", ["content"] = new JsonArray(calls.Select(c => (JsonNode?)Result(c, why, true)).ToArray()) });
    }

    /// <summary>Sends what the user says, and lets Neon work until it has finished.</summary>
    public async Task SendAsync(string text, string key, IReadOnlyList<NeonPicture>? pictures = null)
    {
        if (Running) return;
        Running = true;
        _stop = new();
        _snaps = null;
        FileWindows.Working = true;
        var files = new List<string>();
        foreach (var p in pictures ?? Array.Empty<NeonPicture>())
            try { files.Add(await NeonPictures.KeepAsync(p)); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"neon: picture not kept: {ex.Message}"); }
        if (Lines.Count == 0) Title = (text.Length > 0 ? text : pictures?.Any(p => p.Sound != null) == true ? "Sound" : "Picture").ReplaceLineEndings(" ") is var t && t.Length > 60 ? t[..60].TrimEnd() + "…" : t;
        Say("you", text, files.Count > 0 ? files : null);
        Doing?.Invoke("Thinking…");
        var said = new JsonArray();
        foreach (var p in (pictures ?? Array.Empty<NeonPicture>()).Where(p => p.Sound == null)) said.Add(Image(p.Jpeg, "image/jpeg"));
        if (text.Length > 0) said.Add(Words(text));
        said.Add(Words($"(From the app, not the user: the open tab is {ShellPage.Current.TabName}, the open mod is \"{EditMod.Name}\", the mods folder is {App.Settings.ProjectsFolder}.{(files.Count > 0 ? $" The user's files, in this order, are saved as: {string.Join("; ", files)}." : "")})"));
        _messages.Add(new JsonObject { ["role"] = "user", ["content"] = said });
        Save();
        try { await WorkAsync(key, _stop.Token); }
        catch (OperationCanceledException) { AnswerOpenCalls("The user pressed Stop."); Say("problem", "Stopped."); }
        catch (NeonException ex) { AnswerOpenCalls("Not done."); Say("problem", ex.Message); if (ex.Key) KeyWrong?.Invoke(); }
        catch (Exception ex)
        {
            App.Log($"neon: {ex}");
            AnswerOpenCalls("Not done.");
            Say("problem", $"Something went wrong: {ex.Message}");
        }
        finally
        {
            Writing?.Invoke(false, null);
            Running = false;
            FileWindows.Working = false;
            FileWindows.Next = null;
            Save();
            Doing?.Invoke(null);
        }
    }

    /// <summary>The key was refused.</summary>
    public event Action? KeyWrong;

    private async Task WorkAsync(string key, CancellationToken stop)
    {
        double begun = Cost;
        for (int step = 1, goingOn = 0; ; step++)
        {
            if (step % 60 == 0 && !await _ask("Let Neon go on?", $"It has taken {step} steps for this, about ${Cost - begun:0.00}.")) return;
            Doing?.Invoke("Thinking…");
            var (body, betas) = Request();
            var answer = await NeonClient.SendAsync(key, body, betas, (note, more) => Writing?.Invoke(note, more), () => Writing?.Invoke(false, null), stop);
            Writing?.Invoke(false, null);
            Cost += NeonClient.Cost(Model, answer["usage"] as JsonObject);
            var content = (JsonArray)answer["content"]!;
            var why = (string?)answer["stop_reason"];
            if (content.Count > 0 && why != "refusal") _messages.Add(new JsonObject { ["role"] = "assistant", ["content"] = content.DeepClone() });
            // text with sources comes in pieces
            var words = "";
            void Spoken()
            {
                if (!string.IsNullOrWhiteSpace(words)) Say("neon", words.Trim());
                words = "";
            }
            foreach (var b in content)
            {
                if ((string?)b!["type"] == "text") { words += (string?)b["text"]; continue; }
                Spoken();
                if ((string?)b["type"] == "thinking" && (string?)b["thinking"] is { } note && !string.IsNullOrWhiteSpace(note)) Say("note", note.Trim());
                else if ((string?)b["type"] == "server_tool_use") Say("did", (string?)b["name"] == "web_search" ? $"Searched the web for \"{b["input"]?["query"]}\"" : $"Read {b["input"]?["url"]}");
            }
            Spoken();
            Save();
            switch (why)
            {
                case "tool_use": break;
                case "pause_turn" when goingOn++ < 5: continue;
                case "refusal": Say("problem", "Claude declined this. Put it another way, or start a new chat."); return;
                case "max_tokens": AnswerOpenCalls("The answer was cut off before this was complete. Nothing was done."); Say("problem", "The answer was cut off. Ask Neon to go on."); return;
                case "model_context_window_exceeded": AnswerOpenCalls("Not done."); Say("problem", "This chat is full. Start a new one."); return;
                default: AnswerOpenCalls("Not done."); return;
            }
            var results = new JsonArray();
            foreach (var call in content.Where(b => (string?)b!["type"] == "tool_use"))
            {
                var id = (string)call!["id"]!;
                try { results.Add(Result(id, await RunAsync((string)call["name"]!, (JsonObject)call["input"]!, key, stop))); }
                catch (OperationCanceledException)
                {
                    // what was done stays told
                    foreach (var left in content.Where(b => (string?)b!["type"] == "tool_use").Skip(results.Count)) results.Add(Result((string)left!["id"]!, "The user pressed Stop.", true));
                    _messages.Add(new JsonObject { ["role"] = "user", ["content"] = results });
                    throw;
                }
                catch (Exception ex)
                {
                    if (ex is not (NeonToolException or ToolException or IOException or UnauthorizedAccessException)) App.Log($"neon: {call["name"]}: {ex}");
                    results.Add(Result(id, ex.Message.Length > 0 ? ex.Message : ex.GetType().Name, true));
                }
            }
            _messages.Add(new JsonObject { ["role"] = "user", ["content"] = results });
            Save();
        }
    }

    // ---------- doing ----------

    private static JsonObject Words(string t) => new() { ["type"] = "text", ["text"] = t };
    private static JsonObject Image(byte[] data, string type) => new() { ["type"] = "image", ["source"] = new JsonObject { ["type"] = "base64", ["media_type"] = type, ["data"] = Convert.ToBase64String(data) } };

    private void Did(string text)
    {
        Say("did", text);
        Doing?.Invoke(text);
    }

    /// <summary>What a step brought about, once the app has come to rest.</summary>
    private async Task<JsonNode> OutcomeAsync(string done, CancellationToken stop)
    {
        bool rested = await _screen.SettleAsync(20, stop);
        var missed = FileWindows.Missed;
        FileWindows.Missed = null;
        return new[] { done, missed == null ? "" : $"It asked for {missed}, and nothing was named: call choose_file, then click again.", _screen.Changes(), rested ? "" : "The app is still busy: use wait." }
            .Where(s => s.Length > 0).Aggregate((a, b) => a + "\n" + b);
    }

    internal async Task<JsonNode> RunAsync(string tool, JsonObject input, string? key, CancellationToken stop)
    {
        stop.ThrowIfCancellationRequested();
        if (input.ContainsKey("INVALID_JSON")) throw new NeonToolException("The input was no valid JSON. Send it again.");
        T? Get<T>(string name) => input[name] is JsonValue v && v.TryGetValue(out T? got) ? got : input[name] == null ? default : throw new NeonToolException($"{name} has the wrong form.");
        string Need(string name) => Get<string>(name) ?? throw new NeonToolException($"{name} is missing.");
        string? Maybe(string name) => Get<string>(name) is { Length: > 0 } s ? s : null;
        double Number(string name, double other) => input[name] == null ? other : Get<double>(name) is var n && double.IsFinite(n) ? n : throw new NeonToolException($"{name} has the wrong form.");
        int Whole(string name) => input[name] == null ? throw new NeonToolException($"{name} is missing.") : (int)Number(name, 0);
        static string Short(string s) => s.Length > 120 ? s[..120] + "…" : s;

        switch (tool)
        {
            case "open_tab":
            {
                var tab = Need("tab");
                Did($"Opened {ShellPage.Current.OpenTab(tab)}");
                await _screen.SettleAsync(20, stop);
                return _screen.Read();
            }
            case "read_tab": Doing?.Invoke("Reading the tab…"); return _screen.Read(Maybe("find"));
            case "click":
            {
                var e = _screen.Of(Whole("number"));
                var name = NeonScreen.NameOf(e);
                if (NeonScreen.MustAsk(e) is { } question && !await _ask(question, About(name))) throw new NeonToolException("The user said no.");
                await SnapAsync();
                Did($"Pressed \"{Short(name)}\"");
                await _screen.ClickAsync(e, stop);
                return await OutcomeAsync("Pressed.", stop);
            }
            case "set":
            {
                var e = _screen.Of(Whole("number"));
                var value = Need("value");
                if (NeonScreen.MustAsk(e, value) is { } question && !await _ask(question, "")) throw new NeonToolException("The user said no.");
                await SnapAsync();
                // the name may be one of a mod that is there, or takes what the open mod holds along
                if (NeonScreen.NamesMod(e) && ModInstaller.NameOf(value) is var named && ModInstaller.IsValidName(named)) await SnapAsync(named);
                Did($"Set \"{Short(NeonScreen.NameOf(e))}\" to {Short(value)}");
                await _screen.SetAsync(e, value, stop);
                return await OutcomeAsync("Set.", stop);
            }
            case "pick":
            {
                var e = _screen.Of(Whole("number"));
                if (NeonScreen.MustAsk(e, Need("text")) is { } question && !await _ask(question, "")) throw new NeonToolException("The user said no.");
                await SnapAsync();
                var picked = await _screen.PickAsync(e, Need("text"), stop);
                Did($"Chose \"{Short(picked)}\"");
                return await OutcomeAsync($"Chosen: {picked}", stop);
            }
            case "wait":
            {
                Doing?.Invoke("Waiting for the app…");
                bool rested = await _screen.SettleAsync(Math.Clamp(Whole("seconds"), 1, 300), stop);
                return (rested ? "The app is done.\n" : "The app is still busy.\n") + _screen.Changes() + "\n" + _screen.News();
            }
            case "picture":
                Did("Took a picture");
                return new JsonArray(Image(await _screen.PictureAsync(), "image/jpeg"));
            case "turn_view":
                NeonScreen.View().Turn((float)Number("right", 0), (float)Number("up", 0), (float)Number("nearer", 1));
                Did("Turned the view");
                await Task.Delay(250, stop);
                return "Turned.";
            case "click_picture":
            {
                var (view, at, control) = _screen.At(Number("x", -1), Number("y", -1));
                if (control != null)
                {
                    var name = NeonScreen.NameOf(control);
                    if (NeonScreen.MustAsk(control) is { } question && !await _ask(question, About(name))) throw new NeonToolException("The user said no.");
                    await SnapAsync();
                    Did($"Pressed \"{Short(name)}\"");
                    await _screen.ClickAsync(control, stop);
                    return await OutcomeAsync($"Pressed \"{name}\".", stop);
                }
                await SnapAsync();
                view!.ClickAt(at);
                Did("Clicked in the view");
                return await OutcomeAsync("Clicked in the 3D view.", stop);
            }
            case "choose_file":
            {
                bool saving = Get<bool>("saving");
                var real = saving ? await _files.SavingAsync(Need("path")) : await _files.ReadableAsync(Need("path"));
                if (!saving && !File.Exists(real) && !Directory.Exists(real)) throw new NeonToolException("There is no such file or folder.");
                FileWindows.Next = real;
                return $"The next file window takes {real}";
            }
            case "read_code": Did("Read the code"); return NeonScreen.ReadCode((int)Number("from_line", 1), Maybe("find"));
            case "edit_code":
            {
                await SnapAsync();
                var code = NeonScreen.EditCode(Get<string>("old") ?? "", Need("new"));
                Did("Wrote code");
                bool lua = ShellPage.Current.TabContent is ScriptsPage;
                return "Written into the editor, not saved yet." + (!lua ? "" : await ScriptCheck.RunAsync(code, "script") is { } wrong ? $"\nMistakes:\n{wrong}" : " No mistakes found in the way it is written; only the game shows whether it does the right thing.");
            }
            case "guide":
            {
                var name = Maybe("name") ?? "";
                Did(name.Length > 0 ? $"Read the guide \"{Short(name)}\"" : "Looked at the guides");
                return await NeonFiles.GuideAsync(name, stop);
            }
            case "list_files": Did($"Looked in {Short(Need("path"))}"); return await _files.ListAsync(Need("path"), Maybe("find"));
            case "read_file":
            {
                Did($"Read {Short(Need("path"))}");
                var (text, picture, type) = await _files.ReadAsync(Need("path"), (int)Number("from", 0));
                return picture != null ? new JsonArray(Image(picture, type)) : text!.Length > 0 ? text : "(an empty file)";
            }
            case "unpack_sounds": Doing?.Invoke("Reading the sounds…"); Did($"Looked into {Short(Path.GetFileName(Need("path")))}"); return await _files.UnpackSoundsAsync(Need("path"), Maybe("find"));
            case "write_file": await SnapAsync(); return await ScriptedAsync(After(await _files.WriteAsync(Need("path"), Need("text"))));
            case "replace_in_file": await SnapAsync(); return await ScriptedAsync(After(await _files.ReplaceAsync(Need("path"), Need("old"), Need("new"))));
            case "move_file": await SnapAsync(); return After(await _files.MoveAsync(Need("from"), Need("to"), Get<bool>("copy")));
            case "delete_file": await SnapAsync(); return After(await _files.DeleteAsync(Need("path")));
            case "zip":
            {
                if (input["from"] is not JsonArray from || from.Any(f => f is not JsonValue v || !v.TryGetValue(out string? _))) throw new NeonToolException("from has the wrong form.");
                Doing?.Invoke("Making a .zip…");
                return After(await _files.ZipAsync(from.Select(f => (string)f!).ToList(), Need("to")));
            }
            case "unzip": Doing?.Invoke("Unpacking…"); return After("Unpacked " + await _files.UnzipAsync(Need("path"), Need("to")));
            case "download":
                return After(await _files.DownloadAsync(Need("url"), Maybe("name"), Known(Need("url")), t => Doing?.Invoke(t), stop));
            case "check_up":
                Did(Maybe("mod") is { } which ? $"Checked {Short(which)} and the setup" : "Checked the setup and the mods");
                return await NeonCheck.RunAsync(Maybe("mod"));
            case "read_log":
            {
                bool loader = Need("which") == "loader";
                if (loader && (App.Settings.ModsFolderError is { } wrong || !File.Exists(Vicerpf.LoaderLog))) throw new NeonToolException("The mod loader has written no log yet.");
                Did(loader ? "Read the loader's log" : "Read the app's log");
                return NeonReport.Clean(NeonReport.Tail(loader ? Vicerpf.LoaderLog : App.LogPath, 24_000), key);
            }
            case "make_report":
            {
                Doing?.Invoke("Making the report…");
                var file = await NeonReport.MakeAsync(Need("title"), Need("body"), Text(), UserPictures(), key);
                Say("report", file);
                return $"Made: {file}. The user sees it with a button to the support channel. They look at it and post it themselves.";
            }
            default: throw new NeonToolException("There is no such tool.");
        }
        // a script that was written as a file
        async Task<string> ScriptedAsync(string done)
        {
            if (!Need("path").EndsWith(".lua", StringComparison.OrdinalIgnoreCase)) return done;
            var (text, _, _) = await _files.ReadAsync(Need("path"), 0);
            return done + (await ScriptCheck.RunAsync(text ?? "", "script") is { } wrong ? $"\nMistakes:\n{wrong}" : "\nNo mistakes found in the way it is written.");
        }
        string After(string done)
        {
            Did(done);
            return done;
        }
    }

    /// <summary>What a question adds: which mod it is about, where the question doesn't say so itself.</summary>
    private static string About(string name) =>
        ShellPage.Current.TabContent is ModManagerPage or SetupPage or PluginsPage or PluginPage or SaveEditorPage ? ""
        : name.Contains("install", StringComparison.OrdinalIgnoreCase) && App.Settings.ModsFolderError == null ? $"Mod: {NeonScreen.ModHere()}\nInto: {App.Settings.ModsFolder}" : $"Mod: {NeonScreen.ModHere()}";

    /// <summary>Whether an address comes from the user or a web search: one made up here could carry something out.</summary>
    private bool Known(string url) => _messages.Any(m =>
        (string?)m!["role"] == "user" && m["content"] is JsonArray said && said.Any(b => (string?)b!["type"] == "text" && ((string?)b["text"])?.Contains(url) == true)
        || m["content"] is JsonArray all && all.Where(b => (string?)b!["type"] == "web_search_tool_result").Any(b => b!["content"] is JsonArray found && found.Any(f => (string?)f!["url"] == url)));

#if DEBUG
    /// <summary>Tests: a tool without Claude.</summary>
    internal async Task<string> TestToolAsync(string tool, string input)
    {
        _stop = new();
        _snaps = null;
        FileWindows.Working = true;
        try
        {
            var got = await RunAsync(tool, (JsonObject)JsonNode.Parse(input)!, "the-key-of-a-test", _stop.Token);
            return got is JsonValue v ? (string)v! : $"picture of {((string)got[0]!["source"]!["data"]!).Length * 3 / 4} bytes";
        }
        catch (Exception ex) when (ex is not OperationCanceledException) { return $"REFUSED {ex.GetType().Name}: {ex.Message}"; }
        finally { FileWindows.Working = false; }
    }
#endif

    // ---------- taking it back ----------

    /// <summary>The mods Neon's last work touched, as they were before it: their names, and the copies. An empty copy: there was no such mod.</summary>
    public static List<(string Mod, string Copy)> Before { get; } = new();

    private string? _snaps;

    /// <summary>Keeps a copy of the open mod before it is first changed in this work.</summary>
    private async Task SnapAsync(string? which = null)
    {
        if (_snaps == null) Before.Clear();
        var mod = which ?? NeonScreen.ModHere();
        var folder = ModInstaller.FolderOf(mod);
        if (Before.Any(b => b.Mod.Equals(mod, StringComparison.OrdinalIgnoreCase))) return;
        var all = Path.Combine(AppSettings.DataFolder, "neon", "before");
        bool first = _snaps == null;
        _snaps ??= Path.Combine(all, DateTime.Now.ToString("yyyy-MM-dd HH-mm-ss-fff"));
        var to = Path.Combine(_snaps, mod);
        try
        {
            if (await Task.Run(() =>
            {
                if (first && Directory.Exists(all)) foreach (var old in Directory.GetDirectories(all).OrderDescending().Skip(4)) Directory.Delete(old, true);
                if (Directory.Exists(folder) && new DirectoryInfo(folder).EnumerateFiles("*", SearchOption.AllDirectories).Sum(f => f.Length) > 1L << 30) return false;
                Directory.CreateDirectory(to);
                if (Directory.Exists(folder)) NeonFiles.CopyFolder(folder, to);
                return true;
            })) Before.Add((mod, to));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"neon: no copy of {mod}: {ex.Message}"); }
    }

    /// <summary>Puts the mods back as they were saved before Neon's last work; what they are now is kept beside the removed files.</summary>
    public static async Task UndoAsync()
    {
        var open = EditMod.Name;
        foreach (var (mod, copy) in Before.ToList())
        {
            var folder = ModInstaller.FolderOf(mod);
            await EditMod.RunAsync(async () => await Task.Run(() =>
            {
                if (Directory.Exists(folder))
                {
                    NeonFiles.CopyFolder(folder, NeonFiles.Aside(folder));
                    // the folder itself stays: what is open in it may hold it
                    foreach (var f in Directory.EnumerateFiles(folder)) File.Delete(f);
                    foreach (var d in Directory.EnumerateDirectories(folder)) Directory.Delete(d, true);
                }
                NeonFiles.CopyFolder(copy, folder);
                if (!Directory.EnumerateFileSystemEntries(folder).Any()) Directory.Delete(folder);
            }));
        }
        bool touched = Before.Any(b => b.Mod.Equals(open, StringComparison.OrdinalIgnoreCase));
        Before.Clear();
        if (touched) await EditMod.ReloadAsync();
    }
}
