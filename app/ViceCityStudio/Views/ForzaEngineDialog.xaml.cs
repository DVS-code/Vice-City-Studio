using System.Text.RegularExpressions;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>Picks an engine of the user's Forza Horizon 6, of a sound mod's or of the game's own sounds.</summary>
public sealed partial class ForzaEngineDialog : ContentDialog
{
    public sealed record Kind(string? Code, string Title);
    public sealed record Pack(string Title, EnginePack Of);

    private readonly EngineSound? _now;
    private readonly string? _zip;
    private ForzaEngine _found = new();
    /// <summary>What the car itself is heard with in Forza.</summary>
    private EngineSound? _own;
    private string? _ownPops;

    /// <summary>The backfire of the car itself, when that is what was picked.</summary>
    public string? Pops => KindBox.SelectedItem is Kind { Code: null } ? _ownPops : null;
    private int _asked;

    /// <param name="now">what the car has now, to start with</param>
    /// <param name="folder">the converted car's mod, to put it on; null when there is none</param>
    public ForzaEngineDialog(string? folder)
    {
        InitializeComponent();
        bool onCar = folder != null;
        _now = folder == null ? null : EngineSounds.Of(folder);
        _zip = folder == null ? null : EngineSounds.CarOf(folder);
        CarBox.Visibility = onCar ? Visibility.Visible : Visibility.Collapsed;
        bool both = Forza.HasModdedSounds;
        SourceBox.Visibility = both ? Visibility.Visible : Visibility.Collapsed;
        Vanilla = !both || _now?.Vanilla == true;
        SourceBox.SelectedIndex = Vanilla ? 1 : 0;
    }

    private bool Vanilla { get; set; }

    /// <summary>Whether it is for the car's mod as well.</summary>
    public bool OnCar => CarBox.IsChecked == true;

    /// <summary>What was picked; null: nothing.</summary>
    public async Task<EngineSound?> PickAsync()
    {
        var reading = ReadAsync();
        var done = await ShowAsync();
        await reading;
        return done == ContentDialogResult.Primary ? Chosen : null;
    }

    // the car's own keeps its exhaust upgrades
    internal EngineSound? Chosen => KindBox.SelectedItem is Kind { Code: null } ? _own : (EngineBox.SelectedItem as Pack)?.Of is not { } engine ? null
        : _now is { Engine: { } had } now && Same(had, engine) && now.Exhaust is { } pipe && Same(pipe, (ExhaustBox.SelectedItem as Pack)?.Of) ? now with { Vanilla = Vanilla }
        : new(engine.File, (ExhaustBox.SelectedItem as Pack)?.Of.File, null, EngineSounds.IntakeOf(engine.File, _found.Packs), null, null, Vanilla);

    private static bool Same(string file, EnginePack? pack) => Path.GetFileNameWithoutExtension(file).Equals(pack?.Name, StringComparison.OrdinalIgnoreCase);

    private async void Source_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (SourceBox.SelectedIndex < 0 || Vanilla == (SourceBox.SelectedIndex == 1)) return;
        Vanilla = SourceBox.SelectedIndex == 1;
        await ReadAsync();
    }

    internal async Task ReadAsync()
    {
        int asked = ++_asked;
        IsPrimaryButtonEnabled = false;
        Hint.Text = "Reading Forza's engines…";
        try
        {
            var found = await EngineSounds.PacksAsync(Vanilla);
            var look = _zip == null ? null : await EngineSounds.LookAsync(_zip, Vanilla);
            var own = look?.Whole(Vanilla);
            if (asked != _asked) return;
            (_found, _own, _ownPops) = (found, own, look?.Backfire);
            Hint.Text = found.Packs.Count == 0 ? "Forza Horizon 6 wasn't found on this PC." : "";
            bool first = KindBox.SelectedItem == null, wasOwn = KindBox.SelectedItem is Kind { Code: null };
            var had = (EngineBox.SelectedItem as Pack)?.Of.Name ?? Path.GetFileNameWithoutExtension(_now?.Engine);
            var kinds = found.Packs.Where(p => IsEngine(p.Name)).Select(p => Code(p.Name)).Distinct().Select(c => new Kind(c, KindName(c)))
                .OrderBy(k => k.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
            if (own != null) kinds.Insert(0, new(null, "This car's own in Forza"));
            KindBox.ItemsSource = kinds;
            KindBox.SelectedItem = own != null && (first || wasOwn) ? kinds[0] : kinds.FirstOrDefault(k => had != null && k.Code == Code(had)) ?? kinds.FirstOrDefault();
            if (had != null && (EngineBox.ItemsSource as List<Pack>)?.FirstOrDefault(p => p.Of.Name.Equals(had, StringComparison.OrdinalIgnoreCase)) is { } same) EngineBox.SelectedItem = same;
        }
        catch (Exception ex)
        {
            App.Log($"Forza engines: {ex}");
            if (asked == _asked) Hint.Text = ex.Message;
        }
    }

    /// <summary>For the test commands: which sounds, and what the lists hold.</summary>
    internal async Task<string> TestAsync(bool vanilla)
    {
        if (SourceBox.Visibility == Visibility.Visible) SourceBox.SelectedIndex = vanilla ? 1 : 0;
        for (int i = 0; i < 100 && Hint.Text.StartsWith("Reading"); i++) await Task.Delay(100);
        return $"{(SourceBox.Visibility == Visibility.Visible ? "asks" : "doesn't ask")}, {(Vanilla ? "vanilla" : "modded")}; kinds: {string.Join(" / ", ((List<Kind>)KindBox.ItemsSource).Select(k => k.Title))}; {Chosen}";
    }

    private void Kind_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (KindBox.SelectedItem is not Kind kind) return;
        EngineBox.Visibility = ExhaustBox.Visibility = kind.Code == null ? Visibility.Collapsed : Visibility.Visible;
        if (kind.Code == null)
        {
            IsPrimaryButtonEnabled = true;
            return;
        }
        List<Pack> Of(string end) => _found.Packs.Where(p => p.Name.EndsWith(end, StringComparison.OrdinalIgnoreCase) && Code(p.Name) == kind.Code)
            .Select(p => new Pack(PackName(p.Name), p)).OrderBy(p => p.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
        ExhaustBox.ItemsSource = Of("_Exh");
        EngineBox.ItemsSource = Of("_Eng");
        EngineBox.SelectedIndex = 0;
    }

    private void Engine_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        IsPrimaryButtonEnabled = EngineBox.SelectedItem != null;
        if (EngineBox.SelectedItem is not Pack engine || ExhaustBox.ItemsSource is not List<Pack> all || all.Count == 0) return;
        if (_now is { Engine: { } had, Exhaust: { } pipe } && Same(had, engine.Of) && all.FirstOrDefault(p => Same(pipe, p.Of)) is { } own)
        {
            ExhaustBox.SelectedItem = own;
            return;
        }
        // the exhaust most like it
        var words = engine.Of.Name[..^4].Split('_');
        ExhaustBox.SelectedItem = all.MaxBy(p => p.Of.Name[..^4].Split('_').Zip(words).TakeWhile(w => w.First.Equals(w.Second, StringComparison.OrdinalIgnoreCase)).Count());
    }

    private static bool IsEngine(string name) => name.EndsWith("_Eng", StringComparison.OrdinalIgnoreCase);

    /// <summary><c>G_V6TTM_Asian_Sport_1_Eng</c>: V6TT, the cylinders and what feeds them. The last letter (classic, modern, vintage) isn't told apart.</summary>
    private static string Code(string name)
    {
        var word = name.Split('_').ElementAtOrDefault(1) ?? "";
        return word.Length > 2 ? word[..^1] : word;
    }

    [GeneratedRegex(@"^([A-Z]+)(\d+)([A-Z]*)$")]
    private static partial Regex Parts();

    private static string KindName(string code)
    {
        if (Parts().Match(code) is not { Success: true } m) return code;
        var (shape, n, feed) = (m.Groups[1].Value, m.Groups[2].Value, m.Groups[3].Value);
        var engine = shape switch { "E" => "Electric", "R" => $"Rotary, {n} rotors", "F" => $"Flat {n}", _ => $"{shape}{n}" };
        return engine + (feed.StartsWith("TT") ? ", twin turbo" : feed.StartsWith('T') ? ", turbo" : feed.StartsWith("SC") ? ", supercharged" : "");
    }

    /// <summary><c>G_V6TTM_Asian_Sport_1_Eng</c> as "Asian Sport 1 (modern)".</summary>
    private static string PackName(string name)
    {
        var words = name.Split('_');
        var age = words.ElementAtOrDefault(1)?.LastOrDefault() switch { 'M' => " (modern)", 'C' => " (classic)", 'V' => " (vintage)", _ => "" };
        return string.Join(" ", words.Skip(2).SkipLast(1)) + age;
    }
}
