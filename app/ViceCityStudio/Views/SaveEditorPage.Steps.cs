using System.Text.Json.Nodes;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static GTA6TechStudio.Views.SaveUi;

namespace GTA6TechStudio.Views;

// Steps 1 (connect), 2 (get your save) and 4 (send back) for each platform, and the help page.
public sealed partial class SaveEditorPage
{
    private bool _signingIn;
    private string _foundPs5 = "";
    private JsonNode? _ps5Entries;
    private bool _ps5Power;
    private string? _saveRoot;
    private RuntimeHost? _rootHost;
    private string? SelectedRoot => _rootHost == App.Settings.Host ? _saveRoot : null;
    private bool UseDarnerList => SelectedRoot == null && App.Settings.Host == RuntimeHost.Darner;

    private static List<string> Containers(string root)
    {
        if (!Directory.Exists(root)) throw new DirectoryNotFoundException($"Save folder is missing: {root}");
        root = Path.GetFullPath(root);
        if (File.Exists(Path.Combine(root, "manifest"))) root = Directory.GetParent(root)!.FullName;
        var options = new EnumerationOptions { RecurseSubdirectories = true, MaxRecursionDepth = 4, IgnoreInaccessible = false };
        return Directory.EnumerateDirectories(root, "SARC*~*", options).Prepend(root)
            .Where(p => System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(p), @"^SARC\d{4}~[a-fA-F0-9]{16}$"))
            .OrderBy(p => p, StringComparer.OrdinalIgnoreCase).ToList();
    }

    private void SelectRoot(string path)
    {
        _saveRoot = Path.GetFullPath(path);
        _rootHost = App.Settings.Host;
        Go("get");
    }

    private void DrawStep()
    {
        StepBody.Children.Clear();
        var cards = _step switch
        {
            "connect" => IsPc ? PcConnect() : IsXbox ? XboxConnect() : Ps5Connect(),
            "get" => IsPc ? PcGet() : IsXbox ? XboxGet() : Ps5Get(),
            "send" => IsPc ? PcSend() : IsXbox ? XboxSend() : Ps5Send(),
            _ => Help()
        };
        foreach (var c in cards) StepBody.Children.Add(c);
    }

    // ---------- PC port (Darner) ----------

    private IEnumerable<UIElement> PcConnect()
    {
        var pc = _app.At("pc");
        yield return Btn("Choose PC saves folder…", async () => { if (await PickFolderAsync() is { } path) SelectRoot(path); });
        if (!UseDarnerList)
        {
            yield return Text(SelectedRoot ?? $"Choose the saves folder for {App.Settings.Host}.");
            yield break;
        }
        int n = pc.At("saves").Count();
        yield return Text("Nothing to sign in to");
        var (card, body) = Card("PC port save folder", Pill(n > 0 ? "Found" : "Not found", n > 0 ? "Ok" : ""));
        body.Children.Add(new TextBlock { Text = pc.At("root").S(), Style = (Style)Application.Current.Resources["LogTextStyle"] });
        body.Children.Add(Text(n > 0 ? $"{n} story save{(n == 1 ? "" : "s")} found."
            : pc.At("found").B() ? "The folder is there, but it holds no story save yet. Start the game through darner and play until it saves."
            : "No PC port save folder on this PC. Start the game through darner and play until it saves, then check again."));
        body.Children.Add(Row(false, Btn("Check again", () => Try(async () =>
        {
            await RefreshAsync();
            bool found = _app.At("pc").At("saves").Count() > 0;
            Say(found ? "PC port saves found." : "Still no PC port saves.", !found);
        })), Btn("Next: get your save", () => Go("get"), n > 0)));
        yield return card;
    }

    private IEnumerable<UIElement> PcGet()
    {
        if (!UseDarnerList)
        {
            yield return Btn("Choose PC saves folder…", async () => { if (await PickFolderAsync() is { } path) SelectRoot(path); });
            if (SelectedRoot is { } root)
            {
                List<string> paths = new();
                string message = root;
                try { paths = Containers(root); if (paths.Count == 0) message = $"No supported story save containers in {root}"; }
                catch (Exception ex) { message = ex.Message; }
                yield return Text(message);
                foreach (var path in paths)
                    yield return Btn(Path.GetRelativePath(root, path) == "." ? Path.GetFileName(path) : Path.GetRelativePath(root, path),
                        () => OpenAsync("/api/pc/open", new { path }, path));
            }
            yield return OpenAnyCard("Open any save file or folder", "Open an individual save version or a decrypted save.");
            yield break;
        }
        yield return Text("Pick the save to edit");
        var (card, body) = Card("PC port saves on this PC");
        var saves = _app.At("pc").At("saves").Each().ToList();
        if (saves.Count == 0) body.Children.Add(Muted("No PC port saves found. Start the game through darner and play until it saves."));
        foreach (var s in saves)
        {
            var right = new List<FrameworkElement>();
            if (_app.At("loadedPlatform").S() == "pc" && _app.At("src").At("path").S() == s.At("path").S()) right.Add(Pill("Open now", "Accent"));
            right.Add(Btn("Open", () => OpenAsync("/api/pc/open", new { path = s.At("path").S() }), true));
            body.Children.Add(Item($"{SlotName(s.At("slot").S(), s.At("autosave").B())} · {PlainTitle(s)}",
                $"Saved {s.At("saved").S()} · version {s.At("version").S()}", right.ToArray()));
        }
        yield return card;
        yield return OpenAnyCard("Open any save file or folder", "A decrypted PS5 save, an Xbox download or a PC port save folder");
    }

    private IEnumerable<UIElement> PcSend()
    {
        yield return Text("Saved as a new version: the one you had stays");
        var (card, body) = Card("Save your changes");
        if (!_app.At("loaded").B() || _app.At("loadedPlatform").S() != "pc")
            body.Children.Add(Muted("Open a PC port save and edit it first. To bring a PS5 save over, open it and use Edit › Convert."));
        else
            body.Children.Add(Row(true, Text($"Open now: {SlotName(_app.At("loadedSlot").S())}"), Btn(_pickedPcFolder == null ? "Save to the PC port" : "Save to the picked folder", () => WritePcAsync("install", null, "send"), true)));
        body.Children.Add(Log("send"));
        body.Children.Add(Steps("Close the game and its launcher.", _pickedPcFolder == null ? "Save. The PC port's save folder is backed up first." : "Save. The picked PC port save folder is backed up first.", "Start the game through the same launcher and load the save."));
        body.Children.Add(Muted("To undo: close the game and delete the new version folder"));
        yield return card;
    }

    private Task WritePcAsync(string where, string? dest, string log) => Try(async () =>
    {
        bool install = where == "install";
        string? picked = install ? _pickedPcFolder : null;
        if (install && picked == null && App.Settings.Host != RuntimeHost.Darner)
            throw new ToolException("Open the target PC save from its own folder first, or export to a folder.");
        if (install && picked != null)
        {
            var slot = _info.At("slot").S();
            var matches = Containers(picked).Where(p => Path.GetFileName(p).StartsWith(slot + "~", StringComparison.OrdinalIgnoreCase)).ToList();
            if (matches.Count != 1) throw new ToolException($"Choose the specific {slot} container before saving. Found {matches.Count} in {picked}.");
            picked = matches[0];
        }
        string writeWhere = picked == null ? where : "export";
        string? writeDest = picked ?? dest;
        if (install && !await App.ConfirmAsync("Save to the PC port?",
            picked == null
                ? "Adds this save to the PC port as a new version.\n\nClose the game and its launcher first. The PC port's save folder is backed up before anything is written."
                : $"Saves this version into the picked folder:\n{picked}\n\nClose the game and its launcher first. That folder is backed up before anything is written.", "Save")) return;
        string? backup = picked == null ? null : BackupPcFolder(picked);
        var r = await SaveTool.PostAsync("/api/pc/write", new { where = writeWhere, dest = writeDest });
        var message = $"{(picked == null ? (install ? "Added to the PC port" : "Saved") : "Saved to the picked PC port folder")} as version {r.At("number").S()} of {(r.At("slot").S() == "SARC0015" ? "the autosave" : r.At("slot").S())}.";
        var text = message + "\n" + r.At("folder").S() +
            (backup is { Length: > 0 } ? $"\nBackup of the picked PC port save: {backup}" : r.At("backup").S() is { Length: > 0 } b ? $"\nBackup of the PC port save: {b}" : "") +
            (install ? "\nTo undo: close the game and delete that version folder." : "");
        if (picked != null && r.At("folder").S() is { Length: > 0 } exported)
            await SaveTool.PostAsync("/api/pc/open", new { path = exported });
        await LoadSaveAsync();
        SetLog(log, text);
        await RefreshAsync();
        if (_step == "edit") await ShowTabAsync(_tab);
        Say(message);
    });

    // ---------- any file ----------

    private UIElement OpenAnyCard(string title, string about)
    {
        var box = new TextBox { PlaceholderText = "Path to a save ZIP or folder" };
        var body = Stack(10, Muted(about), Row(true, box,
            Btn("ZIP…", async () => { if (await PickZipAsync() is { } p) box.Text = p; }),
            Btn("Folder…", async () => { if (await PickFolderAsync() is { } p) box.Text = p; }),
            Btn("Open", async () =>
            {
                if (box.Text.Trim().Length == 0) Say("Pick the save first.", true);
                else
                {
                    var path = box.Text.Trim().Trim('"');
                    var picked = Directory.Exists(path) ? Path.GetFullPath(path) : null;
                    await OpenAsync("/api/load", new { path }, picked);
                }
            }, true)));
        return Fold(title, body);
    }

    private Task OpenAsync(string path, object body, string? pickedPcFolder = null) => Try(async () =>
    {
        if (!await MayDropEditsAsync("Open another save?")) return;
        await SaveTool.PostAsync(path, body);
        await OpenedAsync();
        _pickedPcFolder = _info?.At("platform").S() == "pc" ? pickedPcFolder : null;
    });

    private static string BackupPcFolder(string source)
    {
        source = Path.GetFullPath(source);
        if (!Directory.Exists(source)) throw new DirectoryNotFoundException($"The picked PC port save folder no longer exists: {source}");
        var name = new DirectoryInfo(source).Name;
        var target = Path.Combine(AppSettings.DataFolder, "Save Backups", DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fff"), name);
        Directory.CreateDirectory(target);
        foreach (var file in Directory.EnumerateFiles(source, "*", SearchOption.AllDirectories))
        {
            var copy = Path.Combine(target, Path.GetRelativePath(source, file));
            Directory.CreateDirectory(Path.GetDirectoryName(copy)!);
            File.Copy(file, copy, overwrite: false);
        }
        return target;
    }

#if DEBUG
    /// <summary>A value typed on the money tab, after another tab was looked at, and after the second save was opened.</summary>
    internal async Task<string> TestTypedAsync(string root)
    {
        while (_starting) await Task.Delay(100);
        SelectRoot(root);
        var paths = Containers(root);
        await OpenAsync("/api/pc/open", new { path = paths[0] }, paths[0]);
        Go("edit");
        NumberBox Savings() => Find(TabHost).First(b => Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(b) == "Family Savings");
        static IEnumerable<NumberBox> Find(DependencyObject o)
        {
            if (o is NumberBox box) { yield return box; yield break; }
            for (int i = 0; i < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(o); i++)
                foreach (var b in Find(Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(o, i))) yield return b;
        }
        async Task<double> Shown() { await ShowTabAsync("money"); await Task.Delay(600); return Savings().Value; }
        double was = await Shown();
        Savings().Value = was - 5;
        await ShowTabAsync("player");
        await Task.Delay(400);
        double back = await Shown();
        await OpenAsync("/api/pc/open", new { path = paths[1] }, paths[1]);
        double other = await Shown();
        await OpenAsync("/api/pc/open", new { path = paths[0] }, paths[0]);
        return $"was {was}, typed {was - 5}, after another tab {back}, in the other save {other}, the first opened again {await Shown()}";
    }

    internal async Task<string> TestPcAsync(string root)
    {
        while (_starting) await Task.Delay(100);
        SelectRoot(root);
        var path = Containers(root).First();
        await OpenAsync("/api/pc/open", new { path }, path);
        if (_pickedPcFolder != path) throw new InvalidOperationException(Toast.Message);
        await SaveTool.PostAsync("/api/setammo", new { value = 117 });
        Go("send");
        await WritePcAsync("install", null, "send");
        if (Toast.Severity == InfoBarSeverity.Error) throw new InvalidOperationException(Toast.Message);
        return $"{_info.At("slot").S()} reopened at version {_info.At("pcVersion").S()} in {path}";
    }
#endif

    // ---------- PlayStation 5 ----------

    private IEnumerable<UIElement> Ps5Connect()
    {
        yield return Text("Once only: sign in, then pair your PS5");
        bool signedIn = _app.At("signedIn").B(), paired = _app.At("paired").B();
        var console = _app.At("console");

        var (account, a) = Card("GarlicSaves account", Pill(signedIn ? "Signed in" : "Not signed in", signedIn ? "Ok" : ""));
        a.Children.Add(Muted("A PS5 locks every save to its console. GarlicSaves unlocks and locks it again on a volunteer PS5, so you don't need a jailbroken one. " +
                             "Your save file and PSN account ID are sent to their service for this. The account is free."));
        if (signedIn)
            a.Children.Add(Row(true, Text($"Signed in as {Or(_app.At("user").S(), "your account")}."), Btn("Sign out", () => Try(async () =>
            {
                await SaveTool.PostAsync("/api/garlic/signout");
                await RefreshAsync();
            }))));
        else
        {
            a.Children.Add(Text("No account yet? Create a free one at garlicsaves.com/register"));
            a.Children.Add(Btn("Sign in", () => SignInAsync(a, "/api/garlic/signin", "/api/garlic/poll",
                "garlicsaves.com opened in your browser. Check that the code there matches, then approve:"), true));
        }
        yield return account;

        var (ps5, p) = Card("Your PS5", Pill(console == null ? "Not found" : paired ? "Paired" : "Needs pairing", console == null ? "" : paired ? "Ok" : "Warn"));
        p.Children.Add(Muted("This PC and the PS5 must be on the same home network. Turn the PS5 on and leave it on the home screen. " +
                             "Its IP: Settings › Network › Connection Status › View Connection Status › IPv4 Address."));
        var ip = new TextBox { PlaceholderText = "or type its IP, e.g. 192.168.1.20", Width = 260, Text = _foundPs5 };
        p.Children.Add(Row(false, Btn("Find my PS5", () => Try(async () =>
        {
            _foundPs5 = ip.Text.Trim();
            _app = await SaveTool.PostAsync("/api/ps5/discover", new { ip = _foundPs5 });
            ShowPlatform();
            DrawStep();
            if (_app.At("consoles").Count() == 0) Say("No PS5 answered. Check that it's on and on the same network, or type its IP.", true);
        }), true), ip));
        foreach (var c in _app.At("consoles").Each())
        {
            var host = c.At("hostId").S();
            FrameworkElement right = console.At("hostId").S() == host ? Pill("Selected", "Accent") : Btn("Use this PS5", () => Try(async () =>
            {
                _app = await SaveTool.PostAsync("/api/ps5/select", new { hostId = host });
                ShowPlatform();
                DrawStep();
            }));
            p.Children.Add(Item(c.At("name").S(), $"{c.At("host").S()} · firmware {c.At("firmwarePretty").S()} · ID {host}", right));
        }
        if (console != null && !paired)
        {
            p.Children.Add(Text("Pair this PS5 once. Click Pair, then on the PS5 open Settings › System › System Software › Data Transfer › Continue and choose GarlicTransfer Pairing. " +
                                "The PS5 then stays on “Preparing to transfer”. That's expected: back out with Circle."));
            var pair = Btn("Pair", () => RunJobAsync("/api/ps5/pair", new { }, "Waiting for your PS5…"), true);
            pair.IsEnabled = signedIn;
            p.Children.Add(signedIn ? pair : Row(false, pair, Muted("Sign in first: pairing uses GarlicSaves.")));
        }
        yield return ps5;
    }

    /// <summary>A device sign-in: shows the code, then asks until it is approved in the browser.</summary>
    private async Task SignInAsync(StackPanel card, string start, string poll, string about)
    {
        if (_signingIn) return;
        _signingIn = true;
        try
        {
            var r = await SaveTool.PostAsync(start);
            card.Children.Clear();
            card.Children.Add(Text(about));
            card.Children.Add(new TextBlock { Text = r.At("user_code").S(), FontFamily = new("Consolas"), FontSize = 28, IsTextSelectionEnabled = true });
            if (Uri.TryCreate(r.At("verification_uri").S(), UriKind.Absolute, out var page) && page.Scheme == Uri.UriSchemeHttps)
                card.Children.Add(new HyperlinkButton { Content = "Open the page again", NavigateUri = page });
            var wait = TimeSpan.FromSeconds(Math.Max(3, r.At("interval").I()));
            // a code is good for a quarter of an hour; without an end the button did nothing any more
            var until = DateTime.UtcNow.AddSeconds(r.At("expires_in").I() is > 0 and var s ? s : 900);
            while (SaveTool.Running)
            {
                await Task.Delay(wait);
                if (DateTime.UtcNow > until)
                {
                    Say("The code has run out. Sign in again.", true);
                    break;
                }
                if ((await SaveTool.PostAsync(poll)).At("status").S() != "authorized") continue;
                Say("Signed in.");
                break;
            }
        }
        catch (Exception ex)
        {
            Say(Friendly(ex.Message), true);
        }
        finally
        {
            _signingIn = false;
        }
        await Try(RefreshAsync);
    }

    private static string KindName(string kind) => kind switch { "autosave" => "Autosave", "manual" => "Manual save", _ => "Other" };
    private static string KindAbout(string kind) => kind switch { "autosave" => "your latest progress", "manual" => "the slot you saved yourself", _ => "profile and settings" };

    private IEnumerable<JsonNode?> Ps5Files => _app.At("library").Each().SelectMany(e => e.At("files").Each()).Where(f => f.At("kind").S() != "other");

    private IEnumerable<UIElement> Ps5Get()
    {
        yield return Text("The original is backed up first");
        var (download, d) = Card("Download from PS5");
        d.Children.Add(Steps("In GTA VI, save your game, then quit to the PS5 home screen.", "Click Connect to PS5. If asked, press the PS5 power button until it beeps."));
        d.Children.Add(Btn("Connect to PS5", async () =>
        {
            if (!_app.At("signedIn").B() || !_app.At("paired").B())
            {
                Say("Finish step 1 first: sign in and pair your PS5.", true);
                Go("connect");
                return;
            }
            _ps5Entries = null;
            await RunJobAsync("/api/ps5/browse", new { }, "Connecting to your PS5…", _ => { _ps5Entries = null; _ps5Power = false; if (_step == "get") DrawStep(); return Task.CompletedTask; }, ev =>
            {
                switch (ev.At("type").S())
                {
                    case "powerRequired": _ps5Power = true; break;
                    case "entries": _ps5Power = false; _ps5Entries = ev.At("entries"); break;
                    case "downloaded":
                        Say("Downloaded. Finishing up; the PS5 will restart.");
                        _ = Try(() => SaveTool.PostAsync("/api/ps5/finish"));
                        break;
                    default: return;
                }
                if (_step == "get") DrawStep();
            });
        }, true));
        if (_ps5Power)
            d.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = "Press the PS5 power button now.", Message = "Hold it until it beeps, then let go." });
        if (_ps5Entries != null)
        {
            var found = _ps5Entries.Each().Where(x => x.At("gta6").B()).ToList();
            if (found.Count == 0)
            {
                d.Children.Add(Bold("No GTA VI save found for this PS5 user. The PS5 only has one once the game has saved:"));
                d.Children.Add(Steps("Start GTA VI and play until the first autosave (the spinning icon in the corner), or save in a safehouse.",
                    "Quit to the PS5 home screen: close the game, don't just switch apps.", "Click Connect to PS5 again."));
                d.Children.Add(Muted("The PS5 user signed in must be the one who plays GTA VI. Another user? Pair again in step 1 with that user signed in."));
            }
            foreach (var x in found)
            {
                var id = x.At("id");
                d.Children.Add(Item("Grand Theft Auto VI",
                    $"{x.At("title").S()} · {(x.At("size").Num() ?? 0) / 1048576:F0} MB{(x.At("downloaded").B() ? " · downloaded before" : "")}",
                    Btn("Download", () => Try(() => SaveTool.PostAsync("/api/ps5/download", new JsonObject { ["entryIds"] = new JsonArray(id?.DeepClone()) })), true)));
            }
        }
        yield return download;

        var (library, l) = Card("Saves on this PC");
        var files = Ps5Files.ToList();
        if (_app.At("console") == null) l.Children.Add(Muted("Select your PS5 in step 1 to see its saves."));
        else if (files.Count == 0) l.Children.Add(Muted("Nothing downloaded yet."));
        else
            foreach (var f in files)
            {
                var path = f.At("path").S();
                var kind = f.At("kind").S();
                var right = new List<FrameworkElement>();
                if (f.At("edited").B()) right.Add(Pill("Edited, ready to send", "Warn"));
                if (_app.At("src").At("file").S() == path) right.Add(Pill("Open now", "Accent"));
                if (f.At("edited").B())
                    right.Add(Btn("Restore original", () => Try(async () =>
                    {
                        if (!await App.ConfirmAsync("Restore the original?", "Puts the untouched original back. Your edit stays in the Edited folder.", "Restore")) return;
                        _app = await SaveTool.PostAsync("/api/flow/restore", new { path });
                        DrawStep();
                    })));
                right.Add(Btn("Open", () => Try(async () =>
                {
                    if (await MayDropEditsAsync("Open another save?"))
                        await RunJobAsync("/api/flow/open", new { path }, "Unlocking your save…", ok => ok ? OpenedAsync() : Task.CompletedTask);
                }), true));
                l.Children.Add(Item(KindName(kind), $"{KindAbout(kind)} · {f.At("file").S()}", right.ToArray()));
            }
        yield return library;

        var entry = _app.At("library").Each().FirstOrDefault(e => e.At("files").Each().Any(f => f.At("kind").S() != "other"));
        if (entry != null && _app.At("console") != null)
            yield return BatchCard("/api/batch", "entryId", entry.At("entryId"),
                entry.At("files").Each().Where(f => f.At("kind").S() != "other").Select(f => KindName(f.At("kind").S())).ToList(),
                "Takes a few minutes. Then send them in step 4.");
        yield return OpenAnyCard("Open a save file instead", "A decrypted save ZIP or folder (PS5, Xbox or PC port).");
    }

    private IEnumerable<UIElement> Ps5Send()
    {
        yield return Text("Lock the edited save for your account, then send it");
        var (save, s) = Card("1 · Save your changes for PS5");
        s.Children.Add(Muted("Your original stays backed up"));
        if (!_app.At("loaded").B()) s.Children.Add(Muted("Open and edit a save first."));
        else if (_app.At("src") == null) s.Children.Add(Muted("This save was opened from a file, not your PS5 library, so there is nothing to send."));
        else
        {
            var kind = _app.At("src").At("name").S() == "sdimg_sce_sdmemory" ? "autosave" : "manual";
            s.Children.Add(Row(true, Text($"Open now: {KindName(kind)}"), Btn("Save for PS5",
                () => RunJobAsync("/api/flow/save", new { }, "Rebuilding and locking your save…", ok => { if (ok) Say("Saved. Now send it to your PS5."); return Task.CompletedTask; }), true)));
            s.Children.Add(Muted("Edited more than one save? Save each here, then send once."));
        }
        yield return save;

        var (send, t) = Card("2 · Send to PS5");
        t.Children.Add(Steps(
            "Delete GTA VI's saved data on the PS5: Settings › Saved Data and Game/App Settings › Saved Data (PS5) › Console Storage › Delete. The PS5 won't overwrite existing saves. Your originals are backed up on this PC.",
            "Turn off auto-upload of saves for GTA VI while testing, so the cloud copy doesn't replace your edit.",
            "Click Send to PS5, then on the PS5 open Settings › System › System Software › Data Transfer › Continue and choose GTA6 Save Tool."));
        int edited = Ps5Files.Count(f => f.At("edited").B());
        var button = Btn("Send to PS5", async () =>
        {
            var entry = _app.At("library").Each().FirstOrDefault(e => e.At("files").Each().Any(f => f.At("edited").B()));
            if (entry == null) return;
            if (!await App.ConfirmAsync("Send to PS5?", "Have you deleted GTA VI's saved data on the PS5? It won't overwrite existing saves.", "Send")) return;
            await RunJobAsync("/api/ps5/upload", new JsonObject { ["entryId"] = entry.At("entryId")?.DeepClone() }, "Waiting for your PS5. Open Data Transfer and choose “GTA6 Save Tool”.",
                ok => { if (ok) Say("Sent. Load the save in GTA VI."); return Task.CompletedTask; });
        }, true);
        button.IsEnabled = edited > 0;
        t.Children.Add(Row(false, button, Muted(edited > 0 ? $"{edited} edited save{(edited == 1 ? "" : "s")} ready." : "Nothing saved for PS5 yet.")));
        yield return send;
    }

    // ---------- the same edits for every slot of a download ----------

    private UIElement BatchCard(string path, string idName, JsonNode? id, List<string> slots, string then)
    {
        CheckBox fix = Check("Fix BuckMe if frozen"), fill = Check("Fill to the game's limits"), over = Check("Allow BuckMe above the limit"),
            player = Check("Max stats and skills"), ammo = Check("Max ammo"), cheats = Check("All cheats"), challenges = Check("All 80 challenges"),
            wardrobe = Check("Full clothing catalogue", "experimental"), tattoos = Check("All tattoos", "experimental"), shops = Check("Known clothing in shops");
        var amount = new NumberBox { Minimum = 0, Maximum = 999_999_999, PlaceholderText = "optional", Header = "BuckMe amount" };
        static bool On(CheckBox c) => c.IsChecked == true;
        static string[] Both(CheckBox c) => On(c) ? new[] { "L", "J" } : Array.Empty<string>();

        var apply = Btn("Apply to every slot", async () =>
        {
            if (!await App.ConfirmAsync("Edit every slot?", "Applies these edits to every slot of this download. Your originals stay backed up.", "Apply")) return;
            var recipe = new
            {
                fix_buckme = On(fix), money_max = On(fill), over_limit = On(over),
                @checking = double.IsNaN(amount.Value) ? (long?)null : (long)amount.Value,
                max_player = On(player), max_ammo = On(ammo),
                unlocks = new { cheats = On(cheats), challenges = On(challenges), wardrobe_all = Both(wardrobe), tattoos_all = Both(tattoos), shop_clothes = On(shops) }
            };
            var body = new JsonObject { [idName] = id?.DeepClone(), ["recipe"] = System.Text.Json.JsonSerializer.SerializeToNode(recipe) };
            await RunJobAsync(path, body, "Editing every slot…", async ok =>
            {
                if (!ok) return;
                Say("Every slot edited. Send them in step 4.");
                await LoadSaveAsync();
            });
        }, true);
        return Fold($"Edit every slot at once ({slots.Count}: {string.Join(", ", slots)})", Stack(12,
            Muted("Nothing is saved unless every slot passes the checks. " + then),
            Columns(240, Stack(4, Bold("Money"), fix, fill, over, amount), Stack(4, Bold("Player"), player, ammo), Stack(4, Bold("Unlocks"), cheats, challenges, wardrobe, tattoos, shops)),
            apply));
    }

    // ---------- Xbox ----------

    private IEnumerable<UIElement> XboxConnect()
    {
        yield return Text("Use the Microsoft account that plays GTA VI");
        bool signedIn = _app.At("xbox").At("signedIn").B();
        var (account, a) = Card("Microsoft / Xbox account", Pill(signedIn ? "Signed in" : "Not signed in", signedIn ? "Ok" : ""));
        a.Children.Add(Muted("Uses Microsoft's normal device sign-in: you approve it on microsoft.com/link. The sign-in is kept on this PC in %APPDATA%\\GTA6SaveTool; Sign out removes it."));
        if (signedIn)
            a.Children.Add(Row(true, Text($"Signed in as {Or(_app.At("xbox").At("gamertag").S(), "your Xbox profile")}."), Btn("Sign out", () => Try(async () =>
            {
                await SaveTool.PostAsync("/api/xbox/signout");
                await RefreshAsync();
            }))));
        else
            a.Children.Add(Btn("Sign in with Microsoft", () => SignInAsync(a, "/api/xbox/signin", "/api/xbox/poll",
                "microsoft.com/link opened in your browser. Enter this code there and approve:"), true));
        yield return account;

        var (before, b) = Card("Before you start");
        b.Children.Add(Steps("Play GTA VI on your Xbox (or Xbox PC) with an internet connection so the latest save is in the cloud.", "Quit the game completely before downloading or uploading."));
        var check = Btn("Check cloud access", () => RunJobAsync("/api/xbox/check", new { }, "Checking your Xbox cloud saves (read-only)…", ok =>
        {
            if (!ok) return Task.CompletedTask;
            JobDetails.IsChecked = true;
            JobLogScroll.Visibility = Visibility.Visible;
            Say("Check finished. Details has the result.");
            return Task.CompletedTask;
        }));
        check.IsEnabled = signedIn;
        b.Children.Add(check);
        b.Children.Add(Muted("Changes nothing"));
        yield return before;
    }

    private IEnumerable<UIElement> XboxGet()
    {
        yield return Text("Download, then open the slot to edit. Everything is backed up first.");
        var (download, d) = Card("Download from Xbox cloud");
        d.Children.Add(Row(false, Btn("Download my saves", async () =>
        {
            if (!_app.At("xbox").At("signedIn").B())
            {
                Say("Sign in to Xbox first.", true);
                Go("connect");
                return;
            }
            await RunJobAsync("/api/xbox/download", new { }, "Downloading your GTA VI cloud saves…");
        }, true), Muted("Takes a few seconds. Quit GTA VI first.")));
        yield return download;

        var (library, l) = Card("Saves on this PC");
        var downloads = _app.At("xbox").At("library").Each().ToList();
        if (downloads.Count == 0) l.Children.Add(Muted("Nothing downloaded yet."));
        foreach (var (dl, i) in downloads.Take(3).Select((x, i) => (x, i)))
        {
            var folder = dl.At("folder").S();
            l.Children.Add(Muted($"{(i == 0 ? "Latest" : "Earlier")} download · {dl.At("when").S()} · {dl.At("account").S()}"));
            foreach (var s in dl.At("slots").Each())
            {
                var slot = s.At("slot").S();
                var right = new List<FrameworkElement>();
                if (s.At("uploaded").B()) right.Add(Pill("Uploaded", "Ok"));
                else if (s.At("edited").B()) right.Add(Pill("Edited, ready to upload", "Warn"));
                if (_app.At("src").At("folder").S() == folder && _app.At("loadedSlot").S() == slot) right.Add(Pill("Open now", "Accent"));
                if (s.At("edited").B())
                    right.Add(Btn("Discard edit", () => Try(async () =>
                    {
                        if (!await App.ConfirmAsync("Discard the edit?", $"The edited copy of {slot} is moved to Backups.", "Discard")) return;
                        await SaveTool.PostAsync("/api/xbox/discard", new { folder, slot });
                        await RefreshAsync();
                        Say("Edit discarded. Open the slot again to start from the download.");
                    })));
                right.Add(Btn("Open", () => OpenAsync("/api/xbox/open", new { folder, slot }), i == 0));
                l.Children.Add(Item($"{SlotName(slot, s.At("autosave").B())} · {PlainTitle(s)}", $"Saved {s.At("saved").S()}", right.ToArray()));
            }
        }
        yield return library;
        if (downloads.Count > 0)
            yield return BatchCard("/api/xbox/batch", "folder", downloads[0].At("folder"),
                downloads[0].At("slots").Each().Select(s => SlotName(s.At("slot").S(), s.At("autosave").B())).ToList(), "Then upload each edited slot in step 4.");
        yield return OpenAnyCard("Open an XBsync download instead", "A ZIP or folder downloaded with XBsync (slot folders with “Save Game Data” and “Save Game Header”).");
    }

    private IEnumerable<UIElement> XboxSend()
    {
        yield return Text("Upload is experimental: Xbox may refuse it, and your cloud save then stays as it was. Test it on a save you can afford to lose.");
        var (save, s) = Card("1 · Save your changes");
        if (!_app.At("loaded").B() || _app.At("loadedPlatform").S() != "xbox") s.Children.Add(Muted("Open an Xbox save and edit it first."));
        else
            s.Children.Add(Row(true, Text($"Open now: {SlotName(_app.At("loadedSlot").S())}"), Btn("Save changes", () => Try(async () =>
            {
                var r = await SaveTool.PostAsync("/api/xbox/save");
                await RefreshAsync();
                Say($"Saved {r.At("slot").S()}. A copy is in {r.At("zip").S()}");
            }), true)));
        yield return save;

        var (upload, u) = Card("2 · Upload to Xbox cloud");
        u.Children.Add(Steps("Quit GTA VI on every device signed in to this account.",
            "Upload. The current cloud copy is backed up first.",
            "Start GTA VI. If the console offers a choice between local and cloud data, pick the cloud copy. If the old save still loads, delete the game's local saved data on the console (Manage game › Saved data) so it pulls the cloud copy."));
        var force = Check("Replace the slot even if the cloud copy changed since I downloaded it", "For restoring an older save.");
        u.Children.Add(force);
        bool signedIn = _app.At("xbox").At("signedIn").B(), any = false;
        foreach (var dl in _app.At("xbox").At("library").Each())
            foreach (var x in dl.At("slots").Each().Where(x => x.At("edited").B() && !x.At("uploaded").B()))
            {
                any = true;
                string folder = dl.At("folder").S(), slot = x.At("slot").S();
                var b = Btn("Upload", async () =>
                {
                    if (!await App.ConfirmAsync($"Replace {slot} in your Xbox cloud saves?",
                        "Your edited copy takes its place. The current cloud copy is backed up first and the upload is verified. Make sure GTA VI is closed everywhere.", "Upload")) return;
                    await RunJobAsync("/api/xbox/upload", new { folder, slot, force = force.IsChecked == true }, "Uploading to Xbox cloud…",
                        ok => { if (ok) Say($"Uploaded. Start GTA VI and load {slot}."); return Task.CompletedTask; });
                }, true);
                b.IsEnabled = signedIn;
                u.Children.Add(Item($"{SlotName(slot, x.At("autosave").B())} · {PlainTitle(x)}", $"{dl.At("account").S()} · from {dl.At("when").S()}", b));
            }
        if (!any) u.Children.Add(Muted("Nothing saved for upload yet."));
        else if (!signedIn) u.Children.Add(Muted("Sign in to Xbox in step 1 to upload."));
        yield return upload;
    }

    // ---------- help ----------

    private IEnumerable<UIElement> Help()
    {
        var (help, h) = Card("Help");
        h.Children.Add(Btn("Open the documentation", () => ShellPage.Current.Navigate(typeof(DocsPage), "saves")));
        h.Children.Add(Muted($"Backups: {_app.At("data").S()}"));
        yield return help;

        var (credits, c) = Card("Credits");
        c.Children.Add(Text("PS5 transfer: GarlicTransfer by earthonion (GPL-3.0). Unlock and lock: GarlicSaves volunteers. Save research: gta-vi-save-tools, Save Garage by NotHGM, CoreyLyu76 and NinjaSaves' public option list. " +
            "Cheat unlock mapping: GTA-VI-61-CheatCodes-Unlocker by EizoVoid (GPL-3.0). Clothing names confirmed with the public name lists of ahmed605 (GTA6-StringsDatabase) and asm512 (gta6-name-recovery), both MIT. " +
            "The save engine is free software under GPL-3.0 and isn't affiliated with Rockstar Games or Sony."));
        c.Children.Add(Text("Wardrobe catalogue, saved outfits, vehicle records, weapon recipes and the Progress page: Based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage). " +
            "This tool includes a modified version of parts of Save Garage's data and code; it is not the official Save Garage, and NotHGM doesn't make, check or support it."));
        c.Children.Add(Row(false,
            new HyperlinkButton { Content = "github.com/NotHGM/save-garage", NavigateUri = new Uri("https://github.com/NotHGM/save-garage") },
            new HyperlinkButton { Content = "Support Save Garage", NavigateUri = new Uri("https://savegarage.dev/support") }));
        c.Children.Add(Text("Vehicle builds: part lists from the SaveRift native vehicle catalog (Copyright 2026 SaveRift contributors, Apache-2.0) and Neon Tide by NeonTideVI (GPL-3.0-or-later), as collected by Save Garage. " +
            "Saved outfits: Save Garage's ready-made outfits; the blue fursuit from gta6-fursuit-save by v.victory (GPL-3.0-or-later). " +
            "Progress page: Save Garage's own save engine (version 1.56.2), copied with only its imports changed, from the source of After Hours Save Lab (an unofficial modified version of Save Garage)."));
        c.Children.Add(Muted($"Licences, notices and the full credits: {SaveTool.Folder}"));
        c.Children.Add(Btn("Open that folder", () => { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(SaveTool.Folder) { UseShellExecute = true }); }));
        yield return credits;
    }
}
