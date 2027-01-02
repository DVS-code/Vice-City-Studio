using System.Text;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using WinUIEditor;

namespace GTA6TechStudio.Views;

/// <summary>Lua scripts of the mod: they run in the game, from a button of a menu or when the game starts.</summary>
public sealed partial class ScriptsPage : Page
{
    private string? _open;
    private bool _changed, _filling;

    private Editor E => Code.Editor;

    /// <summary>What "New script" offers: a name and a working script each.</summary>
    private static readonly (string Title, string File, string Text)[] Samples =
    {
        ("Empty", "script.lua", "game.notify(\"Hello from Vice City Studio\")\n"),
        ("Spawn a car", "spawn-car.lua", "-- puts a car in front of the player and gets in\nlocal car = vehicle.spawn(\"italirsx\")\nplayer.enter(car)\ngame.notify(\"Enjoy the ride\")\n"),
        ("Heal and repair", "fix-me.lua", "player.heal()\nplayer.wanted(0)\nif player.vehicle() then\n  vehicle.repair()\nend\ngame.notify(\"As good as new\")\n"),
        ("Go to the waypoint", "to-waypoint.lua", "if game.waypoint() then\n  player.to_waypoint()\nelse\n  game.notify(\"Set a waypoint on the map first\")\nend\n"),
        ("Night and rain", "night.lua", "game.time(23, 0)\ngame.weather(\"RAIN\")\n"),
        ("A key that does something", "start.lua", "-- start.lua runs by itself when the game has started\ngame.ready()\ngame.notify(\"Press F6 to repair your car\")\n\nwhile true do\n  if key_down(\"F6\") and player.vehicle() then\n    vehicle.repair()\n    game.notify(\"Repaired\")\n    wait(500)\n  end\n  wait(0)\nend\n"),
        ("On and off", "invincible.lua", "-- each press turns it on or off\nlocal on = load_saved(\"invincible\") ~= \"on\"\nplayer.invincible(on)\nsave(\"invincible\", on and \"on\" or \"off\")\ngame.notify(on and \"Invincible\" or \"Mortal again\")\n")
    };

    /// <summary>What "Insert" writes at the caret.</summary>
    private static readonly (string Group, (string Title, string Text)[] Items)[] Parts =
    {
        ("Screen", new[] { ("Notification", "game.notify(\"text\")\n"), ("Help text", "game.help(\"text\", 5000)\n"), ("Subtitle", "game.subtitle(\"text\", 4000)\n"), ("Big message", "game.message(\"title\", \"text\", 4)\n"), ("Open a website", "open_website(\"https://\")\n") }),
        ("World", new[] { ("Time of day", "game.time(12, 0)\n"), ("Stop the clock", "game.freeze_time(true)\n"), ("Weather", "game.weather(\"CLEAR\")\n"), ("Slow motion", "game.slow_motion(0.3)\n"), ("Traffic", "game.traffic(0)\n"), ("Waypoint", "local x, y = game.waypoint()\n"), ("Explosion", "game.explosion(x, y, z)\n") }),
        ("Player", new[] { ("Position", "local x, y, z = player.position()\n"), ("Teleport", "player.teleport(x, y, z)\n"), ("To the waypoint", "player.to_waypoint()\n"), ("Heal", "player.heal()\n"), ("Invincible", "player.invincible(true)\n"), ("Wanted level", "player.wanted(0)\n"), ("Give a weapon", "player.weapon(\"WEAPON_PISTOL\", 250)\n"), ("Put an outfit on", "player.outfit(\"3ba7edf3\")\n"),
            ("Play an animation", "player.animation(\"gameplay@locomotion@male_character@jason@special@dance@hiphop@solo@standing@idle@stance_neutral\", \"idle_lf\", true)\n"), ("Stop it", "player.animation()\n") }),
        ("Vehicles", new[] { ("Spawn", "local car = vehicle.spawn(\"italirsx\")\n"), ("Get in", "player.enter(car)\n"), ("Repair", "vehicle.repair()\n"), ("Flip upright", "vehicle.flip()\n"), ("Boost", "vehicle.boost(20)\n"), ("The car you are in", "local car = player.vehicle()\n") }),
        ("Script", new[] { ("Wait", "wait(1000)\n"), ("When the game is ready", "game.ready()\n"), ("If a key is held", "if key_down(\"F6\") then\n  \nend\n"), ("Again and again", "while true do\n  \n  wait(0)\nend\n"), ("Write into the log", "log(\"text\")\n"), ("Keep a value", "save(\"name\", \"value\")\n"), ("Read a kept value", "local value = load_saved(\"name\")\n"), ("Another script of the mod", "include(\"other.lua\")\n") })
    };

    public ScriptsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, () => { Reload(null); return Task.CompletedTask; });
        foreach (var (title, file, text) in Samples)
        {
            var item = new MenuFlyoutItem { Text = title };
            item.Click += async (_, _) => await AddAsync(file, text);
            NewMenu.Items.Add(item);
        }
        foreach (var (group, items) in Parts)
        {
            var sub = new MenuFlyoutSubItem { Text = group };
            foreach (var (title, text) in items)
            {
                var item = new MenuFlyoutItem { Text = title };
                item.Click += (_, _) => Insert(text);
                sub.Items.Add(item);
            }
            InsertMenu.Items.Add(sub);
        }
        Code.Loaded += (_, _) => Colors();
        Code.ActualThemeChanged += (_, _) => Colors();
        Code.SyntaxHighlightingApplied += (_, _) => Colors();
        E.StyleNeeded += (_, _) => Highlight();
        E.SavePointLeft += (_, _) => { if (!_filling) SetChanged(true); };
        E.SavePointReached += (_, _) => { if (!_filling) SetChanged(false); };
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_changed) await SaveAsync();
        Reload(e.Parameter as string ?? _open);
    }

    private static string FolderNow => ModActions.ScriptsIn(EditMod.Folder);

    private void SetChanged(bool changed)
    {
        _changed = changed;
        Mod.Unsaved = changed;
    }

    /// <summary>Shows the scripts of the mod, and opens one.</summary>
    private void Reload(string? open)
    {
        _filling = true;
        Mod.Note = null;
        var all = ModActions.Scripts(EditMod.Folder);
        ScriptList.ItemsSource = all;
        NoneText.Visibility = all.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        int at = open == null ? -1 : all.FindIndex(s => s.Equals(open, StringComparison.OrdinalIgnoreCase));
        if (at < 0 && all.Count > 0) at = 0;
        ScriptList.SelectedIndex = at;
        _open = at < 0 ? null : all[at];
        Code.Visibility = _open == null ? Visibility.Collapsed : Visibility.Visible;
        EmptyText.Visibility = _open == null ? Visibility.Visible : Visibility.Collapsed;
        RenameButton.IsEnabled = DeleteButton.IsEnabled = InsertButton.IsEnabled = _open != null;
        E.SetText(_open == null ? "" : File.ReadAllText(Path.Combine(FolderNow, _open)).ReplaceLineEndings("\n"));
        E.EmptyUndoBuffer();
        E.SetSavePoint();
        _filling = false;
        SetChanged(false);
        Highlight();
    }

    private async void ScriptList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || ScriptList.SelectedItem is not string next || next == _open) return;
        await SaveAsync();
        Reload(next);
    }

    private async Task SaveAsync()
    {
        if (!_changed || _open == null) return;
        Directory.CreateDirectory(FolderNow);
        var (text, file) = (E.GetText(E.Length), _open);
        await File.WriteAllTextAsync(Path.Combine(FolderNow, file), text, new UTF8Encoding(false));
        ModActions.Refresh(EditMod.Folder);
        E.SetSavePoint();
        SetChanged(false);
        Mod.Note = await ScriptCheck.RunAsync(text, file) is { } wrong ? $"{file}: {wrong}" : null;
    }

    private async Task AddAsync(string file, string text)
    {
        await SaveAsync();
        var name = file;
        for (int i = 2; File.Exists(Path.Combine(FolderNow, name)); i++) name = $"{Path.GetFileNameWithoutExtension(file)}-{i}.lua";
        Directory.CreateDirectory(FolderNow);
        await File.WriteAllTextAsync(Path.Combine(FolderNow, name), text, new UTF8Encoding(false));
        ModActions.Refresh(EditMod.Folder);
        EditMod.Raise();
        Reload(name);
    }

    private void Insert(string text)
    {
        E.ReplaceSel(text);
        Code.Focus(FocusState.Programmatic);
    }

    private async void Rename_Click(object sender, RoutedEventArgs e)
    {
        if (_open == null) return;
        var box = new TextBox { Text = Path.GetFileNameWithoutExtension(_open) };
        box.SelectAll();
        var dialog = new ContentDialog { XamlRoot = XamlRoot, Title = "Rename the script", Content = box, PrimaryButtonText = "Rename", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary) await RenameAsync(box.Text.Trim());
    }

    private async Task RenameAsync(string name)
    {
        if (name.EndsWith(".lua", StringComparison.OrdinalIgnoreCase)) name = name[..^4];
        if (_open == null || name.Length == 0 || name.Any(c => !(char.IsLetterOrDigit(c) && c < 128) && c is not ('-' or '_' or ' ')))
        {
            Mod.Show(InfoBarSeverity.Warning, "Not renamed", "Letters, digits, - and _ only.");
            return;
        }
        await SaveAsync();
        name += ".lua";
        var to = Path.Combine(FolderNow, name);
        if (File.Exists(to) && !name.Equals(_open, StringComparison.OrdinalIgnoreCase)) { Mod.Show(InfoBarSeverity.Warning, "Not renamed", $"There is a {name} already."); return; }
        File.Move(Path.Combine(FolderNow, _open), to);
        // the buttons that run it go along
        ModActions.Write(EditMod.Folder, ModActions.Read(EditMod.Folder).Select(a => a.Kind == "lua" && a.Value == _open ? a with { Value = name } : a));
        ModActions.Refresh(EditMod.Folder);
        Reload(name);
    }

    private async void Delete_Click(object sender, RoutedEventArgs e)
    {
        if (_open == null || !await App.ConfirmAsync("Delete this script?", _open, "Delete")) return;
        File.Delete(Path.Combine(FolderNow, _open));
        _changed = false;
        ModActions.Refresh(EditMod.Folder);
        EditMod.Raise();
        Reload(null);
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        await SaveAsync();
    }

    /// <summary>The loader's log, its lines about scripts and buttons only.</summary>
    private async void Log_Click(object sender, RoutedEventArgs e)
    {
        string text;
        try
        {
            using var r = new StreamReader(new FileStream(Vicerpf.LoaderLog, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete));
            text = string.Join("\n", (await r.ReadToEndAsync()).Split('\n').Where(l => l.Contains("script") || l.Contains("button") || l.Contains("menu event") || l.Contains("  opened")).TakeLast(300));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { text = ""; }
        var box = new TextBox { Text = text.Length == 0 ? "Nothing yet. Start the game with the mod installed." : text, IsReadOnly = true, AcceptsReturn = true, FontFamily = new("Consolas"), FontSize = 12, Height = 420, Width = 760 };
        ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        var dialog = new ContentDialog { XamlRoot = XamlRoot, Title = "Log", Content = box, CloseButtonText = "Close" };
        dialog.Resources["ContentDialogMaxWidth"] = 900.0;
        await dialog.ShowAsync();
    }

    // ---- colours of the code ----

    private const int Plain = 0, Word = 1, Text = 2, Comment = 3, Number = 4, Own = 5;
    private static readonly HashSet<string> Words = new("and break do else elseif end false for function goto if in local nil not or repeat return then true until while".Split(' '));
    private static readonly HashSet<string> Names = new("game player vehicle entity native wait log print save load_saved include key_down open_website to_float string table math os".Split(' '));

    private void Colors()
    {
        bool dark = Code.ActualTheme != ElementTheme.Light;
        static int Bgr(int rgb) => (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16;
        E.StyleSetFore(Word, Bgr(dark ? 0xC586C0 : 0xAF00DB));
        E.StyleSetFore(Text, Bgr(dark ? 0xCE9178 : 0xA31515));
        E.StyleSetFore(Comment, Bgr(dark ? 0x6A9955 : 0x008000));
        E.StyleSetFore(Number, Bgr(dark ? 0xB5CEA8 : 0x098658));
        E.StyleSetFore(Own, Bgr(dark ? 0x4EC9B0 : 0x267F99));
        Highlight();
    }

    private void Highlight()
    {
        var b = Encoding.UTF8.GetBytes(E.GetText(E.Length));
        E.StartStyling(0, 0);
        static bool Letter(byte c) => c is >= (byte)'a' and <= (byte)'z' or >= (byte)'A' and <= (byte)'Z' or (byte)'_' or >= 128;
        static bool Digit(byte c) => c is >= (byte)'0' and <= (byte)'9';
        for (int i = 0; i < b.Length;)
        {
            int from = i, style = Plain;
            byte c = b[i];
            int Long(int at)   // the end of [[…]] or [=[…]=] that starts here; -1 when none does
            {
                int k = at + 1;
                while (k < b.Length && b[k] == '=') k++;
                if (b[at] != '[' || k >= b.Length || b[k] != '[') return -1;
                var close = Encoding.ASCII.GetBytes("]" + new string('=', k - at - 1) + "]");
                int end = b.AsSpan(k + 1).IndexOf(close);
                return end < 0 ? b.Length : k + 1 + end + close.Length;
            }
            if (c == '-' && i + 1 < b.Length && b[i + 1] == '-')
            {
                style = Comment;
                int end = i + 2 < b.Length ? Long(i + 2) : -1;
                if (end >= 0) i = end;
                else while (i < b.Length && b[i] != '\n') i++;
            }
            else if (c == '[' && Long(i) is >= 0 and var done) { style = Text; i = done; }
            else if (c is (byte)'"' or (byte)'\'')
            {
                style = Text;
                for (i++; i < b.Length && b[i] != c && b[i] != '\n'; i++) if (b[i] == '\\') i++;
                i = Math.Min(b.Length, i + 1);
            }
            else if (Digit(c)) { style = Number; while (i < b.Length && (Digit(b[i]) || Letter(b[i]) || b[i] == '.')) i++; }
            else if (Letter(c))
            {
                while (i < b.Length && (Letter(b[i]) || Digit(b[i]))) i++;
                var w = Encoding.UTF8.GetString(b, from, i - from);
                style = Words.Contains(w) ? Word : Names.Contains(w) && (from == 0 || b[from - 1] != '.') ? Own : Plain;
            }
            else i++;
            E.SetStyling(i - from, style);
        }
    }

#if DEBUG
    public async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "new": await AddAsync(Samples[int.Parse(a[2])].File, Samples[int.Parse(a[2])].Text); break;
            case "insert": Insert(a[2].Replace("\\n", "\n")); break;
            case "rename": await RenameAsync(a[2]); break;
            case "save": EditMod.Name = a[2]; Reload(null); return $"{EditMod.Name}";
            case "install": return $"{await Mod.SaveAsync()} {await ModInstaller.InstallAsync(EditMod.Folder)}";
        }
        await Task.Delay(800);
        return $"{EditMod.Name}: {string.Join(", ", ModActions.Scripts(EditMod.Folder))}; open {_open}, changed {_changed}, {E.Length} bytes";
    }
#endif
}
