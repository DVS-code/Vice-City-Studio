using System.ComponentModel;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>One choice in a part slot: a part, or nothing.</summary>
public sealed class PartChoice
{
    public CharacterPart? Part { get; init; }
    public string Title => Part == null ? "None" : string.IsNullOrWhiteSpace(Part.Label) ? Part.Name : Part.Label;
    public string Model => Part?.Name ?? "Wear none";
    public string Label => Part == null ? "(none)" : string.IsNullOrWhiteSpace(Part.Label) ? Part.Name : $"{Part.Label}  ·  {Part.Name}";
}

/// <summary>A slot (head, hair, top, ...): one of its parts is worn, or none.</summary>
public sealed class PartGroup : INotifyPropertyChanged
{
    public string Title { get; init; } = "";
    public List<PartChoice> Choices { get; init; } = new();

    /// <summary>What is worn of it, for the list of categories.</summary>
    public string Worn => _also.Count == 0 ? Selected?.Title ?? "None" : $"{Selected?.Title} and {_also.Count} more";

    /// <summary>What an outfit wears of it beyond <see cref="Selected"/>: a shirt under another top.</summary>
    private readonly List<PartChoice> _also = new();

    /// <summary>All that is worn of it.</summary>
    public IEnumerable<ulong> Offsets => new[] { Selected }.Concat(_also).Where(c => c?.Part != null).Select(c => c!.Part!.Offset);

    /// <summary>Wears those of <paramref name="parts"/> that are of this kind.</summary>
    /// <param name="or">what is worn when none is; null: nothing</param>
    public void Wear(ICollection<ulong> parts, PartChoice? or = null)
    {
        var on = Choices.Where(c => c.Part != null && parts.Contains(c.Part.Offset)).ToList();
        _also.Clear();
        Selected = on.FirstOrDefault() ?? or ?? Choices[0];
        _also.AddRange(on.Skip(1));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Worn)));
    }

    private PartChoice? _selected;
    public PartChoice? Selected
    {
        get => _selected;
        set
        {
            // Bound two-way to a ComboBox: announcing an unchanged value makes the two set each other until the stack
            // overflows. The ComboBox also pushes null while its list is torn down; "(none)" is a choice, never null.
            if (value == null || ReferenceEquals(_selected, value)) return;
            _selected = value;
            if (value.Part == null) _also.Clear();
            else _also.Remove(value);
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Selected)));
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Worn)));
        }
    }

    public event PropertyChangedEventHandler? PropertyChanged;
}

public sealed partial class CharactersPage : Page
{
    private static List<CharacterInfo>? _all;
    private CharacterInfo? _current;
    private CharacterParts? _parts;
    private List<PartGroup> _groups = new();

    public CharactersPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_all == null) await LoadAsync();
    }

    private async Task LoadAsync()
    {
        if (!App.Settings.GameFolderValid)
        {
            CountText.Text = "Set up the game first";
            return;
        }
        LoadingPanel.Visibility = Visibility.Visible;
        LoadText.Text = "Reading the characters… The first time takes about a minute.";
        LoadProgress.IsIndeterminate = true;
        var progress = new Progress<ScanProgress>(p =>
        {
            LoadProgress.IsIndeterminate = false;
            LoadProgress.Value = p.Percent;
            LoadText.Text = p.Phase == "index" ? GameIndex.Says(GameIndex.People) : $"{p.Label} of packs.rpf… {p.Percent:0}%";
        });
        try
        {
            _all = await Backend.CharactersAsync(progress);
            ApplyFilter();
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not list the characters", ex.Message);
        }
        finally
        {
            LoadingPanel.Visibility = Visibility.Collapsed;
        }
    }

    private void ApplyFilter()
    {
        if (_all == null) return;
        var text = SearchBox.Text?.Trim() ?? "";
        string? kind = KindFilter.SelectedIndex switch { 0 => "character", 1 => "model", 2 => "animal", _ => null };
        var list = _all
            .Where(c => kind == null || c.Kind == kind)
            .Where(c => text.Length == 0 || c.Name.Contains(text, StringComparison.OrdinalIgnoreCase) ||
                        (c.Display?.Contains(text, StringComparison.OrdinalIgnoreCase) ?? false))
            .ToList();
        CharacterList.ItemsSource = list;
        CountText.Text = $"{list.Count:N0} of {_all.Count:N0}";
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => ApplyFilter();

    private void KindFilter_SelectionChanged(object sender, SelectionChangedEventArgs e) => ApplyFilter();

    private async void Reload_Click(object sender, RoutedEventArgs e)
    {
        _all = null;
        await LoadAsync();
    }

    private async void CharacterList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CharacterList.SelectedItem is not CharacterInfo character) return;
        _current = character;
        DetailTitle.Text = character.Title;
        DetailSubtitle.Text = character.Subtitle;
        GroupList.ItemsSource = null;
        OutfitBox.ItemsSource = null;
        PartsNote.Text = "";
        PartsBusy.IsActive = true;
        SetActionsEnabled(false);
        try
        {
            var parts = await Backend.CharacterPartsAsync(character.Name);
            if (_current != character) return;
            _parts = parts;
            BuildGroups(parts);
            var outfits = new List<string> { "Own parts only (often just the head)" };
            outfits.AddRange(parts.Outfits.Select((o, i) => $"{i + 1}. {o.Label}"));
            OutfitBox.ItemsSource = outfits;
            // The first outfit is a whole look; the parts named after a character are often just its head.
            OutfitBox.SelectedIndex = outfits.Count > 1 ? 1 : 0;
            PartsNote.Text = parts.OutfitsNote ?? "";
            SetActionsEnabled(true);
        }
        catch (Exception ex)
        {
            if (_current != character) return;
            PartsNote.Text = ex.Message;
            // A character whose parts do not list can still be assembled in its default look.
            SetActionsEnabled(true);
        }
        finally
        {
            if (_current == character) PartsBusy.IsActive = false;
        }
    }

    private void BuildGroups(CharacterParts parts)
    {
        _groups = parts.Parts
            .GroupBy(p => p.Group)
            .Select(g =>
            {
                var choices = new List<PartChoice> { new() };
                choices.AddRange(g.Select(p => new PartChoice { Part = p }));
                return new PartGroup
                {
                    Title = Capitalize(g.Key),
                    Choices = choices,
                    Selected = choices.FirstOrDefault(c => c.Part?.Default == true) ?? choices[0]
                };
            })
            .ToList();
        GroupList.ItemsSource = _groups;
    }

    private static string Capitalize(string s) => s.Length == 0 ? s : char.ToUpperInvariant(s[0]) + s[1..];

    private void OutfitBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_parts == null || OutfitBox.SelectedIndex < 0) return;
        if (OutfitBox.SelectedIndex == 0)
        {
            foreach (var g in _groups) g.Wear(Array.Empty<ulong>(), g.Choices.FirstOrDefault(c => c.Part?.Default == true));
            return;
        }
        var look = _parts.Outfits[OutfitBox.SelectedIndex - 1];
        var worn = look.Parts.ToHashSet();
        foreach (var g in _groups)
            // An outfit that says nothing about hair: the character keeps its own.
            g.Wear(worn, g.Title is "Hair" or "Beard" ? g.Choices.FirstOrDefault(c => c.Part?.Default == true) : null);
    }

    private IEnumerable<ulong>? SelectedParts()
    {
        if (_groups.Count == 0) return null;
        return _groups.SelectMany(g => g.Offsets).ToList();
    }

    private void SetActionsEnabled(bool on) => ViewButton.IsEnabled = ExportButton.IsEnabled = TargetButton.IsEnabled = on;

    private async Task<string?> AssembleAsync(bool hair = true)
    {
        if (_current == null) return null;
        ActionBusy.IsActive = true;
        ActionText.Text = $"Assembling {_current.Name}…";
        SetActionsEnabled(false);
        try
        {
            // The colours come from other archives, read the first time.
            var progress = new Progress<ScanProgress>(p => { if (ActionBusy.IsActive) ActionText.Text = p.Phase == "index" ? GameIndex.Says(GameIndex.People) : $"Reading the colours, only the first time… {p.Percent:0}%"; });
            return await Backend.CharacterGlbAsync(_current.Name, SelectedParts(), Math.Max(0, OutfitBox.SelectedIndex - 1), hair, progress);
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not assemble the character", ex.Message);
            return null;
        }
        finally
        {
            ActionBusy.IsActive = false;
            ActionText.Text = "";
            SetActionsEnabled(true);
        }
    }

    private async void View_Click(object sender, RoutedEventArgs e)
    {
        var glb = await AssembleAsync();
        if (glb != null && _current != null) ViewportPage.Open(glb, _current.Title, ViewportPage.GameSlot);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (_current == null) return;
        var picker = new FileSavePicker { SuggestedFileName = _current.Name };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("glTF binary", new List<string> { ".glb" });
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        var glb = await AssembleAsync();
        if (glb == null) return;
        try
        {
            await Task.Run(() => GltfDocument.Load(glb).SaveGlb(file.Path));
            await App.ShowMessageAsync("Exported", $"Saved {file.Path} (rigged, textures embedded).");
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Export failed", ex.Message);
        }
    }

    private async void Target_Click(object sender, RoutedEventArgs e)
    {
        if (_current == null) return;
        var glb = await AssembleAsync(hair: false);
        if (glb == null) return;
        ConverterPage.SetTarget(_current.Name, glb);
        ShellPage.Current.Navigate(typeof(ConverterPage));
    }

#if DEBUG
    internal async Task<string> TestAsync(string name, int outfit)
    {
        for (int i = 0; i < 900 && _all == null; i++) await Task.Delay(100);
        KindFilter.SelectedIndex = 3;
        CharacterList.SelectedItem = _all!.First(c => c.Name == name);
        for (int i = 0; i < 1200 && (PartsBusy.IsActive || !ViewButton.IsEnabled); i++) await Task.Delay(100);
        OutfitBox.SelectedIndex = outfit;
        View_Click(this, null!);
        for (int i = 0; i < 1800 && ActionBusy.IsActive; i++) await Task.Delay(100);
        return string.Join("; ", _groups.Where(g => g.Selected?.Part != null).Select(g => $"{g.Title}: {g.Worn}"));
    }
#endif
}
