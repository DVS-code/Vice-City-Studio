using System.Collections.ObjectModel;
using System.ComponentModel;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

public sealed class OutfitRow(Outfit outfit) : INotifyPropertyChanged
{
    public Outfit Outfit { get; } = outfit;
    public string Title => $"Outfit {Outfit.Number}";
    public string Id => Outfit.Id;
    public string CopyText => $"Copy id {Outfit.Id} for scripts";
    public string Detail => Outfit.Label.Length > 0 ? Outfit.Label : "No clothes";

    private double _mark;
    public double Mark
    {
        get => _mark;
        set { if (_mark == value) return; _mark = value; PropertyChanged?.Invoke(this, new(nameof(Mark))); }
    }

    public event PropertyChangedEventHandler? PropertyChanged;
}

/// <summary>A piece that is worn: the game's, another in its place, one added, or one taken off.</summary>
public sealed class PieceRow
{
    public OutfitPiece? Stock { get; init; }
    /// <summary>What is worn; null: it is taken off.</summary>
    public Wear? Now { get; init; }
    public bool Changed { get; init; }
    public bool Own => Now?.Own == true;
    public string Slot => Now?.Slot ?? Stock?.Slot ?? "";
    public string Label => Now?.Label ?? Stock!.Label;
    public string Kind => Now == null ? $"{OutfitsPage.Title(Slot)}, taken off" : OutfitsPage.Title(Slot);
    public double Mark => Changed ? 1 : 0;
    public double Strength => Now == null ? 0.5 : 1;
    public Brush Swatch => OutfitsPage.Paint(Now == null ? null : Now.Colour ?? Now.Colours?.FirstOrDefault(c => c != null) ?? Now.StockColour, Now?.Colour == null ? Now?.Colours : null);
}

/// <summary>Dresses the game's characters: other clothes, other colours, and clothes from outside the game.</summary>
public sealed partial class OutfitsPage : Page
{
    private readonly OutfitEdits _edits = new();
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private GroupModel3D? _model;
    private SDX.BoundingBox _bounds;
    private string? _glb;

    private List<OutfitPerson> _people = new();
    private OutfitPerson? _person;
    private Wardrobe? _wardrobe;
    private readonly ObservableCollection<OutfitRow> _rows = new();
    private List<PieceRow> _pieces = new();
    private List<Garment> _closet = new();
    private bool _filling;
    private bool _opened;

    private int _wanted, _shown;
    private bool _showing, _frame;

    public OutfitsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
        OutfitList.ItemsSource = _rows;
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += () => { if (_model != null) _orbit.Frame(_bounds); };
        Loaded += (_, _) => EnsureViewport();
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
        _edits.Altered += Altered;
        Mod.Save = SaveAsync;
        EditMod.Pages.Add((SaveAsync, () => { _edits.Load(EditMod.Folder); return Task.CompletedTask; }));
        _edits.Load(EditMod.Folder);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_opened || !App.Settings.GameFolderValid) return;
        _opened = true;
        Busy("Reading who has outfits…");
        try
        {
            _people = await Outfits.PeopleAsync(Busy);
            PersonBox.IsEnabled = true;
            var first = _edits.People.Select(n => _people.FirstOrDefault(p => p.Name == n)).FirstOrDefault(p => p != null) ?? _people.FirstOrDefault();
            if (first != null) await OpenAsync(first);
        }
        catch (Exception ex)
        {
            _opened = false;
            Fail("The outfits can't be read", ex);
        }
        finally
        {
            Busy(null);
        }
    }

    // ---------- kinds of clothes ----------

    /// <summary>What pieces are called and sorted under, by how the game's slot names begin.</summary>
    private static readonly (string Start, string Title, string Category)[] Kinds =
    {
        ("top", "Top", "Tops"), ("outer", "Jacket or coat", "Jackets and coats"), ("full", "Full outfit", "Full outfits"), ("bottom", "Trousers or skirt", "Trousers and skirts"),
        ("feet", "Shoes", "Shoes"), ("sock", "Socks", "Shoes"), ("hat", "Hat", "Hats"), ("gloves", "Gloves", "Gloves"), ("hair", "Hair", "Hair"),
        ("beard", "Beard", "Beards"), ("mustache", "Moustache", "Beards"), ("stubble", "Stubble", "Beards"), ("chops", "Sideburns", "Beards"),
        ("gilet", "Vest", "Vests and armour"), ("vest", "Vest", "Vests and armour"), ("apron", "Apron", "Vests and armour"), ("armor", "Armour", "Vests and armour"), ("suspenders", "Braces", "Vests and armour"),
        ("shades", "Sunglasses", "Glasses"), ("specs", "Glasses", "Glasses"), ("goggles", "Goggles", "Glasses"),
        ("mask", "Mask", "Masks and scarves"), ("wrap", "Scarf or hood", "Masks and scarves"), ("bandana", "Bandana", "Masks and scarves"),
        ("neckwear", "Tie", "Neck"), ("neck", "Necklace", "Neck"), ("towel", "Towel", "Neck"),
        ("watch", "Watch", "Jewellery"), ("bracelet", "Bracelet", "Jewellery"), ("rings", "Ring", "Jewellery"), ("anklets", "Anklet", "Jewellery"), ("piercing", "Piercing", "Jewellery"), ("bodypiercing", "Piercing", "Jewellery"), ("teeth accessory", "Grill", "Jewellery"),
        ("belt", "Belt", "Belts and bags"), ("holster", "Holster", "Belts and bags"), ("bag", "Bag", "Belts and bags"), ("sling", "Sling", "Belts and bags"),
        ("costume", "Costume", "Costumes"), ("sc", "Costume", "Costumes"), ("badge", "Badge", "Badges"), ("patch", "Patch", "Badges"), ("pins", "Pin", "Badges"), ("tag", "Name tag", "Badges"),
        ("headphones", "Headphones", "Other"), ("fittedheadlamp", "Headlamp", "Other"), ("lights", "Light", "Other")
    };

    private static readonly string[] Body = { "head", "eyes", "ears", "teeth", "body upper", "body lower", "body hair", "brows", "lashes", "sceyes", "scmouth" };

    /// <summary>What isn't clothes: the body, and its hair below the head.</summary>
    private static bool IsBody(string slot) => Body.Contains(slot) || slot.EndsWith("hairfull") || slot.StartsWith("legacy") || slot.Contains("nails");

    private static (string Start, string Title, string Category) KindOf(string slot) =>
        Kinds.Where(k => slot.StartsWith(k.Start, StringComparison.Ordinal)).DefaultIfEmpty(("", "Accessory", "Other")).MaxBy(k => k.Item1.Length);

    internal static string Title(string slot) => KindOf(slot).Title;
    private static string Category(string slot) => KindOf(slot).Category;

    private static bool IsHair(string slot) => Category(slot) is "Hair" or "Beards";

    // ---------- colours ----------

    private static readonly Color Unknown = Color.FromArgb(255, 128, 128, 128);

    private static Color Parse(string? c) => c is { Length: 7 } && uint.TryParse(c.AsSpan(1), System.Globalization.NumberStyles.HexNumber, null, out uint v)
        ? Color.FromArgb(255, (byte)(v >> 16), (byte)(v >> 8), (byte)v) : Unknown;

    private static string Text(Color c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";

    /// <summary>One colour, or the first three of several side by side.</summary>
    internal static Brush Paint(string? one, List<string?>? several = null)
    {
        var list = several?.Where(c => c != null).Distinct().Take(3).ToList();
        if (list is not { Count: > 1 }) return new SolidColorBrush(Parse(one));
        var brush = new LinearGradientBrush { StartPoint = new(0, 0), EndPoint = new(1, 1) };
        for (int i = 0; i < list.Count; i++)
        {
            brush.GradientStops.Add(new GradientStop { Color = Parse(list[i]), Offset = (double)i / list.Count });
            brush.GradientStops.Add(new GradientStop { Color = Parse(list[i]), Offset = (double)(i + 1) / list.Count });
        }
        return brush;
    }

    // ---------- who, and which outfit ----------

    private void PersonBox_GotFocus(object sender, RoutedEventArgs e)
    {
        PersonBox.ItemsSource = _people.Take(200).ToList();
        PersonBox.IsSuggestionListOpen = true;
    }

    private void PersonBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        PersonBox.ItemsSource = Found(PersonBox.Text).Take(200).ToList();
    }

    private IEnumerable<OutfitPerson> Found(string text)
    {
        var words = text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return _people.Where(p => words.All(w => p.Name.Contains(w, StringComparison.OrdinalIgnoreCase) || p.Title.Contains(w, StringComparison.OrdinalIgnoreCase)));
    }

    private async void PersonBox_SuggestionChosen(AutoSuggestBox sender, AutoSuggestBoxSuggestionChosenEventArgs args)
    {
        if (args.SelectedItem is OutfitPerson p) await OpenAsync(p);
    }

    private async void PersonBox_QuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        if (args.ChosenSuggestion == null && Found(args.QueryText).FirstOrDefault() is { } p) await OpenAsync(p);
    }

    private async Task OpenAsync(OutfitPerson person)
    {
        if (_person == person) return;
        _person = person;
        PersonBox.Text = person.Title;
        Busy($"Opening {person.Title}…");
        try
        {
            var wardrobe = await Outfits.WardrobeAsync(person.Name, Busy);
            var closet = wardrobe.Fit == null ? new() : await Outfits.ClosetAsync(wardrobe.Fit, Busy);
            if (_person != person) return;
            (_wardrobe, _closet, _frame) = (wardrobe, closet, true);
            _rows.Clear();
            foreach (var o in wardrobe.Outfits) _rows.Add(new(o));
            AddButton.IsEnabled = ForzaButton.IsEnabled = FileButton.IsEnabled = _closet.Count > 0;
            Marks();
            var changed = _rows.FirstOrDefault(r => r.Mark > 0);
            OutfitList.SelectedItem = changed ?? _rows.FirstOrDefault();
        }
        catch (Exception ex)
        {
            _person = null;
            Fail($"{person.Title} can't be opened", ex);
        }
        finally
        {
            Busy(null);
        }
    }

    private Outfit? Current => (OutfitList.SelectedItem as OutfitRow)?.Outfit;

    private void CopyId_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not FrameworkElement { Tag: string id }) return;
        var package = new Windows.ApplicationModel.DataTransfer.DataPackage();
        package.SetText(id);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(package);
    }

    private void OutfitList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        Fill(keep: null);
        Show();
    }

    private void Marks()
    {
        if (_person == null) return;
        var changed = _edits.Of(_person.Name).Select(c => c.Outfit).ToHashSet();
        foreach (var r in _rows) r.Mark = changed.Contains(r.Outfit.Id) ? 1 : 0;
    }

    private void Altered()
    {
        Mod.Unsaved = _edits.Unsaved;
        UndoButton.IsEnabled = _edits.CanUndo;
        RedoButton.IsEnabled = _edits.CanRedo;
        Marks();
        Fill(Selected);
        Show();
    }

    private void Undo_Click(object sender, RoutedEventArgs e) => _edits.Undo();
    private void Redo_Click(object sender, RoutedEventArgs e) => _edits.Redo();

    // ---------- what is worn ----------

    private PieceRow? Selected => PieceList.SelectedItem as PieceRow;

    private Wear AsWorn(OutfitPiece p) => new()
    {
        Kit = _person!.Name, Item = p.Item, State = p.State, Slot = p.Slot, Model = p.Model, Label = p.Label, Stock = p.Colours, StockColour = p.Colour, Colours = null
    };

    private static Wear AsWorn(Garment g, GarmentLook l) => new()
    {
        Kit = l.Kit, Item = l.Item, State = l.State, Slot = g.Slot, Model = g.Model, Label = g.Label, Stock = l.Colours, StockColour = l.Colour
    };

    private List<PieceRow> Worn(Outfit outfit)
    {
        var changes = _edits.Of(_person!.Name, outfit.Id).ToList();
        var rows = new List<PieceRow>();
        foreach (var p in outfit.Pieces)
        {
            var change = changes.FirstOrDefault(c => c.Was == p.Item);
            rows.Add(new() { Stock = p, Now = change == null ? AsWorn(p) : change.Now, Changed = change != null });
        }
        rows.AddRange(changes.Where(c => c.Was == null && c.Now != null).Select(c => new PieceRow { Now = c.Now, Changed = true }));
        return rows;
    }

    private static int Order(string slot)
    {
        int at = Array.FindIndex(Kinds, k => k.Start == KindOf(slot).Start);
        return at < 0 ? 999 : at;
    }

    private void Fill(PieceRow? keep)
    {
        _pieces = Current == null || _person == null ? new() : Worn(Current).Where(r => !IsBody(r.Slot)).OrderBy(r => Order(r.Slot)).ToList();
        _filling = true;
        PieceList.ItemsSource = _pieces;
        PieceList.SelectedItem = keep == null
            ? _pieces.FirstOrDefault(r => r.Slot is "top" or "outer" or "full") ?? _pieces.FirstOrDefault()
            : _pieces.FirstOrDefault(r => r.Stock != null && r.Stock == keep.Stock) ?? _pieces.FirstOrDefault(r => r.Stock == null && r.Slot == keep.Slot) ?? _pieces.FirstOrDefault();
        _filling = false;
        FillPiece();
    }

    private void PieceList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling) FillPiece();
    }

    private void FillPiece()
    {
        var row = Selected;
        PieceCard.Visibility = row == null ? Visibility.Collapsed : Visibility.Visible;
        if (row == null) return;
        var own = _edits.Garment(row.Now?.Garment);
        PieceTitle.Text = row.Label;
        PieceModel.Text = own == null ? row.Now?.Model ?? row.Stock!.Model : "";
        PieceModel.Visibility = own == null ? Visibility.Visible : Visibility.Collapsed;
        RemoveButton.IsEnabled = row.Now != null;
        ResetButton.IsEnabled = row.Changed && row.Stock != null;
        EveryButton.Content = row.Now == null ? "Take off in every outfit" : "Wear in every outfit";
        FillLooks(row);
        FillColours(row);
        FillOwn(row, own);
    }

    private void FillLooks(PieceRow row)
    {
        var garment = row.Own || row.Now == null ? null : _closet.FirstOrDefault(g => g.Model == row.Now.Model);
        // the same colours from several people are one to look at
        var looks = garment?.Looks.GroupBy(l => (l.Colour, string.Join(",", l.Colours ?? new()))).Select(g => g.First()).OrderBy(l => Hue(l.Colour)).Take(160).ToList() ?? new();
        LooksPanel.Visibility = looks.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        LookGrid.ItemsSource = looks.Count < 2 ? null : looks.Select(l =>
        {
            bool worn = l.Kit == row.Now!.Kit && l.Item == row.Now.Item && row.Now.Colour == null && row.Now.Colours == null;
            return Swatch(Paint(l.Colour, l.Colours), 28, worn, l.Colour ?? "As it is", b => Put(row, AsWorn(garment!, l)));
        }).ToList();
    }

    private static double Hue(string? colour)
    {
        var c = Parse(colour);
        double max = Math.Max(c.R, Math.Max(c.G, c.B)), min = Math.Min(c.R, Math.Min(c.G, c.B)), d = max - min;
        if (d < 24) return -2 + max / 255;   // greys first, from dark to light
        double h = max == c.R ? (c.G - c.B) / d : max == c.G ? 2 + (c.B - c.R) / d : 4 + (c.R - c.G) / d;
        return (h + 6) % 6;
    }

    private static Button Swatch(Brush paint, double size, bool worn, string tip, Action<Button> click)
    {
        var button = new Button
        {
            Width = size, Height = size, Padding = new(2), CornerRadius = new(5), BorderThickness = new(worn ? 2 : 1),
            Content = new Border { Background = paint, CornerRadius = new(3), HorizontalAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Stretch },
            HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch
        };
        if (worn) button.BorderBrush = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"];
        ToolTipService.SetToolTip(button, tip);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, tip);
        button.Click += (_, _) => click(button);
        return button;
    }

    /// <summary>Puts something else in the place of a row; null: nothing.</summary>
    private void Put(PieceRow row, Wear? now, bool step = true)
    {
        if (Current is not { } outfit || _person == null) return;
        var list = _edits.Of(_person.Name, outfit.Id).Where(c => row.Stock != null ? c.Was != row.Stock.Item : !(c.Was == null && c.Now == row.Now)).ToList();
        if (row.Stock != null || now != null) list.Add(new(outfit.Id, row.Stock?.Item, now));
        // a dress or an overall goes over nothing else, and the other way round
        if (now != null && now.Slot != row.Slot)
            foreach (var other in Over(now.Slot))
                list = TakeOff(outfit, list, other, row);
        _edits.Set(_person.Name, outfit.Id, list, step);
    }

    private static string[] Over(string slot) => slot switch { "full" => new[] { "top", "bottom" }, "top" or "bottom" => new[] { "full" }, _ => Array.Empty<string>() };

    private static List<OutfitChange> TakeOff(Outfit outfit, List<OutfitChange> list, string slot, PieceRow? but)
    {
        list = list.Where(c => c.Was != null || c.Now?.Slot != slot).ToList();
        foreach (var p in outfit.Pieces.Where(p => p.Slot == slot && p != but?.Stock))
        {
            list.RemoveAll(c => c.Was == p.Item);
            list.Add(new(outfit.Id, p.Item, null));
        }
        return list;
    }

    private void Remove_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is { } row) Put(row, null);
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is { Stock: { } stock } && Current is { } outfit)
            _edits.Set(_person!.Name, outfit.Id, _edits.Of(_person.Name, outfit.Id).Where(c => c.Was != stock.Item).ToList());
    }

    /// <summary>The piece as it is now, in all outfits of this character.</summary>
    private void Every_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is not { } row || _wardrobe == null) return;
        var all = new Dictionary<string, IEnumerable<OutfitChange>>();
        foreach (var outfit in _wardrobe.Outfits)
        {
            var list = _edits.Of(_person!.Name, outfit.Id).ToList();
            foreach (var slot in Over(row.Slot).Append(row.Slot)) list = TakeOff(outfit, list, slot, null);
            if (row.Now is { } now)
            {
                // in the place of what was there, or as one more
                int at = list.FindIndex(c => c.Was != null && c.Now == null && outfit.Pieces.Any(p => p.Item == c.Was && p.Slot == row.Slot));
                var was = at < 0 ? null : list[at].Was;
                if (at >= 0) list.RemoveAt(at);
                if (was == null || now with { Stock = null } != AsWorn(outfit.Pieces.First(p => p.Item == was)) with { Stock = null }) list.Add(new(outfit.Id, was, now));
            }
            all[outfit.Id] = list;
        }
        _edits.Set(_person!.Name, all);
        Mod.Show(InfoBarSeverity.Success, $"Changed in {all.Count:N0} outfits", "");
    }

    // ---------- the colours of a piece ----------

    private void FillColours(PieceRow row)
    {
        var now = row.Now;
        ColourPanel.Visibility = now == null || IsHair(row.Slot) ? Visibility.Collapsed : Visibility.Visible;
        if (now == null) return;
        // materials in the same colour are one to the eye
        var stock = now.Stock is { Count: > 0 } s && s.Any(c => c != null) ? s : null;
        ColourTitle.Text = stock == null ? "Colour" : "Colours";
        if (stock == null)
        {
            ColourGrid.ItemsSource = new[] { Swatch(Paint(now.Colour ?? now.StockColour), 34, false, "Change the colour", b => Pick(b, now.Colour ?? now.StockColour, (c, first) => Put(Selected!, Selected!.Now! with { Colour = c }, first))) };
            return;
        }
        ColourGrid.ItemsSource = stock.Select((c, i) => (c, i)).Where(x => x.c != null).GroupBy(x => x.c).Select(group =>
        {
            var which = group.Select(x => x.i).ToList();
            var is_ = now.Colours?.ElementAtOrDefault(which[0]) ?? group.Key;
            return Swatch(Paint(is_), 34, false, "Change this colour", b => Pick(b, is_, (c, first) =>
            {
                var worn = Selected!.Now!;
                var list = worn.Colours?.ToList() ?? Enumerable.Repeat<string?>(null, stock.Count).ToList();
                foreach (int i in which) list[i] = c;
                Put(Selected, worn with { Colours = list, Colour = null }, first);
            }));
        }).ToList();
    }

    /// <param name="set">the colour, and whether it is the first since this was opened</param>
    private void Pick(Button at, string? colour, Action<string, bool> set)
    {
        var picker = new ColorPicker { Color = Parse(colour), IsAlphaEnabled = false, IsMoreButtonVisible = false };
        bool first = true;
        picker.ColorChanged += (_, a) =>
        {
            if (a.NewColor == a.OldColor) return;
            set(Text(a.NewColor), first);
            first = false;
        };
        var flyout = new Flyout { Content = picker };
        flyout.Closed += (_, _) =>
        {
            if (Selected is { } row) FillColours(row);
        };
        // not at the swatch: it is made anew with every change
        flyout.ShowAt(PieceCard, new FlyoutShowOptions { Placement = FlyoutPlacementMode.Left });
    }

    // ---------- choosing a garment ----------

    private void Add_Click(object sender, RoutedEventArgs e) => Choose(null);

    private void Change_Click(object sender, RoutedEventArgs e) => Choose(Selected);

    /// <summary>A list of garments beside the view, which shows each that is clicked.</summary>
    private void Choose(PieceRow? row)
    {
        var all = _closet.Where(g => !IsBody(g.Slot)).ToList();
        var kinds = all.Select(g => Category(g.Slot)).Distinct().OrderBy(c => Array.FindIndex(Kinds, k => k.Category == c) is var i && i < 0 ? 999 : i).ToList();
        var kind = new ComboBox { ItemsSource = kinds, HorizontalAlignment = HorizontalAlignment.Stretch, SelectedIndex = row == null ? 0 : Math.Max(0, kinds.IndexOf(Category(row.Slot))) };
        var search = new AutoSuggestBox { PlaceholderText = "Search", QueryIcon = new SymbolIcon(Symbol.Find) };
        var list = new ListView { Height = 440, SelectionMode = ListViewSelectionMode.Single, ItemTemplate = OutfitTemplate };
        var none = new TextBlock { Text = "Nothing is called that", Opacity = 0.6, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        bool filling = false;
        var slot = row;
        void FillList()
        {
            filling = true;
            var words = search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            var found = all.Where(g => Category(g.Slot) == (string)kind.SelectedItem && words.All(w => g.Label.Contains(w, StringComparison.OrdinalIgnoreCase) || g.Model.Contains(w, StringComparison.OrdinalIgnoreCase)))
                .OrderBy(g => g.Label, StringComparer.OrdinalIgnoreCase).ToList();
            list.ItemsSource = found;
            list.SelectedItem = found.FirstOrDefault(g => g.Model == slot?.Now?.Model);
            if (list.SelectedItem != null) list.ScrollIntoView(list.SelectedItem);
            none.Visibility = found.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            filling = false;
        }
        kind.SelectionChanged += (_, _) => FillList();
        search.TextChanged += (_, _) => FillList();
        list.SelectionChanged += (_, _) =>
        {
            if (filling || list.SelectedItem is not Garment g) return;
            var worn = AsWorn(g, g.Looks[0]);
            var where = slot ?? new PieceRow();
            Put(where, worn);
            // the next one clicked takes its place
            slot = _pieces.FirstOrDefault(r => slot?.Stock != null ? r.Stock == slot.Stock : r.Stock == null && r.Now == worn) ?? slot;
            _filling = true;
            PieceList.SelectedItem = slot;
            _filling = false;
            FillPiece();
        };
        FillList();
        var flyout = new Flyout { Content = new StackPanel { Width = 300, Spacing = 8, Children = { kind, search, new Grid { Children = { list, none } } } } };
        // over the list of outfits: the view beside it shows what is clicked
        flyout.ShowAt(PersonBox, new FlyoutShowOptions { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft });
#if DEBUG
        _testList = list;
#endif
    }

    private static readonly DataTemplate OutfitTemplate = (DataTemplate)Microsoft.UI.Xaml.Markup.XamlReader.Load(
        "<DataTemplate xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"><StackPanel Padding=\"0,5\">" +
        "<TextBlock Text=\"{Binding Label}\" TextTrimming=\"CharacterEllipsis\"/><TextBlock Text=\"{Binding Detail}\" FontSize=\"12\" Opacity=\"0.6\" TextTrimming=\"CharacterEllipsis\"/></StackPanel></DataTemplate>");

    // ---------- clothes from outside the game ----------

    private static readonly string[] OwnSlots = { "top", "outer", "bottom", "feet", "full", "hat", "gloves" };

    private async void Forza_Click(object sender, RoutedEventArgs e)
    {
        var slot = Selected?.Slot is { } s && OwnSlots.Contains(s) ? s : "top";
        if (await new ForzaGarmentDialog(Category(slot), _wardrobe?.Fit?.StartsWith('f') == true).PickAsync() is { } g)
            await AddOwnAsync(g.Path, g.Title, OwnSlots.First(x => Category(x) == g.Category));
    }

    private async void File_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var x in new[] { ".glb", ".gltf", ".obj", ".zip" }) picker.FileTypeFilter.Add(x);
        if (await picker.PickSingleFileAsync() is { } file) await AddOwnAsync(file.Path, Path.GetFileNameWithoutExtension(file.Path), (string)((FrameworkElement)sender).Tag);
    }

    private async Task AddOwnAsync(string file, string title, string slot)
    {
        if (_person == null || Current is not { } outfit || _wardrobe?.Fit is not { } fit) return;
        ViewError.IsOpen = false;
        Busy($"Reading {title}…");
        try
        {
            var places = (await Outfits.PlacesAsync(fit, Busy)).Where(g => g.Slot == slot && !_edits.Garments.Any(o => o.Replaces == g.Model)).ToList();
            if (places.Count == 0) throw new ToolException($"{_person.Title} has no {Title(slot).ToLowerInvariant()} in the game that this could take the place of.");
            var row = Worn(outfit).FirstOrDefault(r => r.Slot == slot);
            var target = Best(places, row?.Now?.Model ?? row?.Stock?.Model);
            var own = new OwnGarment { Id = Guid.NewGuid().ToString("N")[..12], Title = title, Slot = slot, Replaces = target.Model };
            Outfits.SetSource(own.Id, file);
            Busy($"Converting {title}…");
            var made = await Outfits.MakeAsync(own, false, Busy);
            if (Current != outfit) return;
            _edits.Set(own);
            Put(row ?? new PieceRow(), OwnWear(own, target, made), step: false);
            PieceList.SelectedItem = _pieces.FirstOrDefault(r => r.Now?.Garment == own.Id);
            if (!made.Posed) Mod.Show(InfoBarSeverity.Informational, "The file has no skeleton", "It was fitted by its size only. See Fit if it doesn't sit right.");
        }
        catch (Exception ex)
        {
            Fail($"{title} can't be used", ex);
        }
        finally
        {
            Busy(null);
        }
    }

    /// <summary>The garment that is most like what is worn, and that the fewest wear.</summary>
    private static Garment Best(List<Garment> places, string? like)
    {
        static string[] Lengths(string model) => model.Split('_').Where(w => w is "short" or "mid" or "long" or "roll" or "full" or "slim" or "loose" or "regular" or "o" or "c").ToArray();
        // what it is, without whose it is: tshirt, pants
        static string Word(string model) => string.Concat((model.Split('_').TakeWhile(w => !(w.Length == 3 && w[1] == 'r')).LastOrDefault() ?? "").Take(5));
        var want = like == null ? Array.Empty<string>() : Lengths(like);
        return places.OrderBy(g => g.Model.StartsWith("cs_") || g.Model.StartsWith("player_") ? 1 : 0)
            .ThenBy(g => new[] { "short", "mid", "long", "roll" }.Any(w => want.Contains(w) != Lengths(g.Model).Contains(w)) ? 1 : 0)
            .ThenBy(g => g.Model.Contains("_hu_") ? 1 : 0)   // a hood over the head
            .ThenBy(g => like == null || Word(g.Model) == Word(like) ? 0 : 1)
            .ThenBy(g => g.Looks.Count).ThenBy(g => g.Model).First();
    }

    private static Wear OwnWear(OwnGarment own, Garment target, MadeGarment made)
    {
        var look = target.Looks.First(l => l.Colours != null);
        return AsWorn(target, look) with { Label = own.Title, Own = true, Garment = own.Id, Colours = made.Colours.Cast<string?>().ToList(), Stock = made.Colours.Cast<string?>().ToList(), StockColour = made.Colours[0] };
    }

    private List<Garment> _ownPlaces = new();
    private string? _partsOf;

    private async void FillOwn(PieceRow row, OwnGarment? own)
    {
        OwnPanel.Visibility = own == null ? Visibility.Collapsed : Visibility.Visible;
        if (own == null || _wardrobe?.Fit is not { } fit) return;
        bool here = Outfits.Source(own.Id) != null;
        foreach (var c in new Control[] { ReplacesBox, CountSlider, SizeSlider, WidthSlider, DepthSlider, SideSlider, UpSlider, ForwardSlider, TurnSlider }) c.IsEnabled = here;
        if (!_ownMoving)
        {
            _filling = true;
            CountSlider.Value = own.Colours;
            (SizeSlider.Value, WidthSlider.Value, DepthSlider.Value) = (own.Size * 100, own.Width * 100, own.Depth * 100);
            (SideSlider.Value, UpSlider.Value, ForwardSlider.Value, TurnSlider.Value) = (own.Side * 100, own.Up * 100, own.Forward * 100, own.Turn);
            _filling = false;
        }
        try
        {
            var places = (await Outfits.PlacesAsync(fit, null)).Where(g => g.Slot == own.Slot).OrderBy(g => g.Label).ToList();
            if (_edits.Garment(Selected?.Now?.Garment)?.Id != own.Id) return;
            _filling = true;
            if (!_ownPlaces.SequenceEqual(places))
            {
                _ownPlaces = places;
                ReplacesBox.ItemsSource = places.Select(g => $"{g.Label} ({g.Model})").ToList();
            }
            ReplacesBox.SelectedIndex = places.FindIndex(g => g.Model == own.Replaces);
            _filling = false;
            ReplacesNote.Text = here ? "Everyone in the game who wears that one gets yours, in their colours." : "The file this was made from isn't on this PC: it can be worn and coloured, not fitted anew.";
            PartsExpander.Visibility = Visibility.Collapsed;
            if (!here) return;
            if (_partsOf != own.Id)
            {
                var parts = await Outfits.PartsAsync(Outfits.Source(own.Id)!);
                if (_edits.Garment(Selected?.Now?.Garment)?.Id != own.Id) return;
                _partsOf = own.Id;
                PartsPanel.Children.Clear();
                foreach (var p in parts)
                {
                    var box = new CheckBox { Content = $"{(p.Name.Length > 0 ? p.Name : "Mesh")} ({p.Triangles:N0})", Tag = p.Number, MinWidth = 0 };
                    ToolTipService.SetToolTip(box, p.Material);
                    box.Click += (_, _) => _ = OwnChangedAsync();
                    PartsPanel.Children.Add(box);
                }
            }
            foreach (var box in PartsPanel.Children.OfType<CheckBox>()) box.IsChecked = own.Parts == null || own.Parts.Contains((int)box.Tag);
            PartsExpander.Visibility = PartsPanel.Children.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        }
        catch (Exception ex)
        {
            App.Log($"outfits: {ex}");
        }
    }

    private bool _ownMoving;
    private int _ownChange;

    private async void Own_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!_filling && Selected?.Own == true) await OwnChangedAsync();
    }

    private async void ReplacesBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling && Selected?.Own == true && ReplacesBox.SelectedIndex >= 0) await OwnChangedAsync();
    }

    /// <summary>Converts the garment again as the panel says.</summary>
    private async Task OwnChangedAsync()
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own) return;
        int change = ++_ownChange;
        _ownMoving = true;
        try
        {
            await Task.Delay(350);
            if (change != _ownChange) return;
            var boxes = PartsPanel.Children.OfType<CheckBox>().ToList();
            var parts = _partsOf != own.Id || boxes.Count == 0 || boxes.All(b => b.IsChecked == true) ? null : boxes.Where(b => b.IsChecked == true).Select(b => (int)b.Tag).ToList();
            if (parts?.Count == 0) return;
            var target = ReplacesBox.SelectedIndex >= 0 && ReplacesBox.SelectedIndex < _ownPlaces.Count ? _ownPlaces[ReplacesBox.SelectedIndex] : _ownPlaces.First(g => g.Model == own.Replaces);
            var now = own with
            {
                Replaces = target.Model, Parts = parts, Colours = (int)CountSlider.Value, Size = (float)SizeSlider.Value / 100, Width = (float)WidthSlider.Value / 100, Depth = (float)DepthSlider.Value / 100,
                Side = (float)SideSlider.Value / 100, Up = (float)UpSlider.Value / 100, Forward = (float)ForwardSlider.Value / 100, Turn = (float)TurnSlider.Value
            };
            ViewBusy.Visibility = Visibility.Visible;
            var made = await Outfits.MakeAsync(now, false);
            if (change != _ownChange) return;
            _edits.Set(now, w =>
            {
                var fresh = OwnWear(now, target, made);
                // the colours chosen stay while there are as many of them
                return w.Stock?.Count == made.Colours.Count ? fresh with { Colours = w.Colours?.Select((c, i) => c == w.Stock[i] ? made.Colours[i] : c).ToList() ?? fresh.Colours } : fresh;
            });
        }
        catch (Exception ex)
        {
            Fail($"{own.Title} can't be changed", ex);
        }
        finally
        {
            if (change == _ownChange) _ownMoving = false;
        }
    }

    // ---------- the view ----------

    private void Busy(string? text)
    {
        if (!DispatcherQueue.HasThreadAccess) { DispatcherQueue.TryEnqueue(() => { if (BusyPanel.Visibility == Visibility.Visible) Busy(text); }); return; }
        BusyPanel.Visibility = text == null ? Visibility.Collapsed : Visibility.Visible;
        BusyText.Text = text ?? "";
    }

    private void Fail(string title, Exception ex)
    {
        App.Log($"outfits: {title}: {ex}");
        ViewError.Title = title;
        ViewError.Message = ex.Message;
        ViewError.IsOpen = true;
    }

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out _);
        ViewportHost.Children.Insert(0, _viewport);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        // a texture's stream is closed once the last viewport has read it, so the model is read again
        if (_glb != null) Show();
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _model = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

    /// <summary>Shows what is worn now, once nothing has changed for a moment.</summary>
    private async void Show()
    {
        _wanted++;
        if (_showing) return;
        _showing = true;
        try
        {
            while (_shown != _wanted)
            {
                int which = _wanted;
                await Task.Delay(150);
                if (which != _wanted) continue;
                if (_person == null || Current is not { } outfit) { _shown = which; continue; }
                ViewBusy.Visibility = Visibility.Visible;
                try
                {
                    await ShowAsync(_person, outfit, () => which == _wanted);
                    if (which == _wanted) ViewError.IsOpen = false;
                }
                catch (Exception ex)
                {
                    if (which == _wanted) Fail("This can't be shown", ex);
                }
                _shown = which;
            }
        }
        finally
        {
            _showing = false;
            ViewBusy.Visibility = Visibility.Collapsed;
        }
    }

    private async Task ShowAsync(OutfitPerson person, Outfit outfit, Func<bool> still)
    {
        var worn = Worn(outfit).Where(r => r.Now != null).Select(r => r.Now!).ToList();
        var garments = new Dictionary<string, string>();
        foreach (var own in worn.Select(w => _edits.Garment(w.Garment)).Where(g => g != null && Outfits.Source(g.Id) != null))
            garments[own!.Replaces] = (await Outfits.MakeAsync(own, false)).Preview;
        var glb = await Outfits.LookAsync(person.Name, worn, garments, _model == null ? Busy : null);
        if (!still()) return;
        var scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(glb)));
        if (!still()) return;
        _glb = glb;
        ExportButton.IsEnabled = true;
        Busy(null);
        if (_viewport == null) return;
        var group = new GroupModel3D();
        var made = new Dictionary<(int, bool), PhongMaterial>();
        foreach (var mesh in scene.Meshes)
        {
            var key = (mesh.MaterialIndex, mesh.Coloured);
            var source = scene.Materials[mesh.MaterialIndex];
            if (!made.TryGetValue(key, out var material)) made[key] = material = SceneBuilder.CreateMaterial(source, true, coloured: mesh.Coloured);
            group.Children.Add(new MeshGeometryModel3D
            {
                Geometry = mesh.Geometry, Material = material, IsTransparent = mesh.Transparent,
                CullMode = source.DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back
            });
        }
        if (_model != null) _viewport.Items.Remove(_model);
        _viewport.Items.Add(_model = group);
        _bounds = scene.Bounds;
        if (_frame) _orbit.Frame(_bounds);
        _frame = false;
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (_glb is not { } glb || _person == null) return;
        var picker = new FileSavePicker { SuggestedFileName = $"{_person.Title}-outfit-{Current?.Number}" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("glTF binary", new List<string> { ".glb" });
        if (await picker.PickSaveFileAsync() is not { } file) return;
        try
        {
            await Task.Run(() => GltfDocument.Load(glb).SaveGlb(file.Path));
            Mod.Show(InfoBarSeverity.Success, "Exported", file.Path);
        }
        catch (Exception ex)
        {
            Fail("Not exported", ex);
        }
    }

    private async Task SaveAsync()
    {
        if (!_edits.Unsaved) return;
        await _edits.SaveAsync(EditMod.Folder);
        Mod.Unsaved = _edits.Unsaved;
    }

#if DEBUG
    private ListView? _testList;

    private async Task<string> Settled()
    {
        await Task.Delay(300);
        for (int i = 0; i < 1200 && (_showing || _ownMoving || BusyPanel.Visibility == Visibility.Visible); i++) await Task.Delay(100);
        await Task.Delay(400);
        return $"{(ViewError.IsOpen ? $"ERROR {ViewError.Title}: {ViewError.Message} " : "")}{_person?.Title} {Current?.Number}: {string.Join("; ", _pieces.Select(r => $"{(r == Selected ? ">" : "")}{r.Kind}{(r.Changed ? "*" : "")} {r.Label}"))}";
    }

    internal async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "person": await OpenAsync(Found(a[2]).First()); break;
            case "outfit": OutfitList.SelectedIndex = int.Parse(a[2]) - 1; break;
            case "piece": PieceList.SelectedItem = _pieces.First(r => Title(r.Slot) == a[2]); break;
            case "change": Choose(Selected); await Task.Delay(800); break;
            case "addlist": Choose(null); await Task.Delay(800); break;
            case "choose": _testList!.SelectedItem = ((List<Garment>)_testList.ItemsSource).First(g => g.Model.Contains(a[2])); break;
            case "look": { var b = ((List<Button>)LookGrid.ItemsSource)[int.Parse(a[2])]; var g = _closet.First(g => g.Model == Selected!.Now!.Model); Put(Selected!, AsWorn(g, g.Looks[int.Parse(a[2])])); break; }
            case "colour":
            {
                var now = Selected!.Now!;
                if (now.Stock == null) Put(Selected, now with { Colour = a[3] });
                else { var l = now.Colours?.ToList() ?? Enumerable.Repeat<string?>(null, now.Stock.Count).ToList(); var key = now.Stock[int.Parse(a[2])]; for (int i = 0; i < l.Count; i++) if (now.Stock[i] == key) l[i] = a[3]; Put(Selected, now with { Colours = l }); }
                break;
            }
            case "remove": Remove_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "every": Every_Click(this, null!); break;
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "own": await AddOwnAsync(a[2], a[3], a[4]); break;
            case "fit": UpSlider.Value = double.Parse(a[2]); SizeSlider.Value = double.Parse(a[3]); break;
            case "count": CountSlider.Value = double.Parse(a[2]); break;
            case "forza": _ = new ForzaGarmentDialog(a[2], a.Length > 3).PickAsync(); await Task.Delay(1500); return "open";
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "reload": _edits.Load(EditMod.Folder); break;
            case "hide": foreach (var p in VisualTreeHelper.GetOpenPopupsForXamlRoot(XamlRoot)) p.IsOpen = false; break;
        }
        return await Settled();
    }
#endif
}
