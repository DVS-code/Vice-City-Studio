using System.Globalization;
using System.Collections.ObjectModel;
using System.ComponentModel;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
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
    private OutfitEdits _edits = OutfitEdits.ForProject(EditMod.Folder);
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private PersonView? _view;
    private ViewScene? _model;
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
        NavigationCacheMode = NavigationCacheMode.Required;
        OutfitList.ItemsSource = _rows;
        _orbit = new OrbitCamera(InputSurface) { Lens = OrbitCamera.Portrait };
        _orbit.FrameRequested += () => { if (_model != null) _orbit.Frame(_bounds); };
        Loaded += (_, _) => EnsureViewport();
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
        _edits.Altered += Altered;
        Mod.Bind(this, SaveAsync, ReloadEditsAsync);
    }

    private Task ReloadEditsAsync()
    {
        _edits.Altered -= Altered;
        _edits = OutfitEdits.ForProject(EditMod.Folder);
        _edits.Load(EditMod.Folder);
        _edits.Altered += Altered;
        return Task.CompletedTask;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (!App.Settings.GameFolderValid) return;
        if (_opened)
        {
            // still reading: it is put on after that
            if (_people.Count > 0 && PersonBox.IsEnabled) await WearConvertedAsync();
            return;
        }
        _opened = true;
        Busy("Reading who has outfits…");
        try
        {
            _people = await Outfits.PeopleAsync(Busy);
            PersonBox.IsEnabled = true;
            var first = _edits.People.Select(n => _people.FirstOrDefault(p => p.Name == n)).FirstOrDefault(p => p != null) ?? _people.FirstOrDefault();
            if (first != null && _converted == null) await OpenAsync(first);
            await WearConvertedAsync();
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

    private static (string File, string Title, string Person)? _converted;

    /// <summary>Set by the Character Converter: a whole character, to be worn by <paramref name="person"/> when this page opens.</summary>
    public static void WearNext(string file, string title, string person) => _converted = (file, title, person);

    private async Task WearConvertedAsync()
    {
        if (_converted is not { } c) return;
        _converted = null;
        Mod.Quiet();
        if (_people.FirstOrDefault(p => p.Name.Equals(c.Person, StringComparison.OrdinalIgnoreCase)) is not { } person) return;
        if (_person != person) await OpenAsync(person);
        await AddOwnAsync(c.File, c.Title, "full");
        if (!ViewError.IsOpen && Selected?.Now?.Own == true) Mod.Show(InfoBarSeverity.Success, $"{c.Title} is on outfit {Current?.Number}", "Wear in every outfit puts it on all of them.");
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
    internal static bool IsBody(string slot) => Body.Contains(slot) || slot.EndsWith("hairfull") || slot.StartsWith("legacy") || slot.Contains("nails");

    private static (string Start, string Title, string Category) KindOf(string slot) =>
        Kinds.Where(k => slot.StartsWith(k.Start, StringComparison.Ordinal)).DefaultIfEmpty(("", "Accessory", "Other")).MaxBy(k => k.Item1.Length);

    internal static string Title(string slot) => slot switch { "head" => "Own head", "body upper" => "Own hands", "body lower" => "Own feet", _ => KindOf(slot).Title };
    private static string Category(string slot) => KindOf(slot).Category;

    private static readonly string[] Face = { "head", "eyes", "ears", "teeth", "brows", "lashes", "sceyes", "scmouth", "legacyhead" };
    private static readonly string[] OnHead = { "hair", "beard", "mustache", "stubble", "chops", "hat", "shades", "specs", "goggles", "mask", "wrap", "bandana", "headphones", "fittedheadlamp", "piercing" };
    private static readonly string[] OnHands = { "body upper", "gloves", "watch", "bracelet", "rings" };
    private static readonly string[] OnFeet = { "body lower", "feet", "sock", "anklet", "leghair", "toenails" };

    /// <summary>Does something that hides these parts of the body (head, hands, feet) hide a piece of this kind? All three: it hides everything.</summary>
    private static bool Hides(List<string>? covers, string slot)
    {
        if (covers is not { Count: > 0 }) return false;
        bool On(string[] starts) => starts.Any(s => slot.StartsWith(s, StringComparison.Ordinal));
        if (covers.Contains("head") && covers.Contains("hands") && covers.Contains("feet")) return true;
        return covers.Contains("head") && (On(Face) || On(OnHead)) || covers.Contains("feet") && On(OnFeet)
            || covers.Contains("hands") && (On(OnHands) || slot.Contains("nails") && !On(OnFeet))
            || covers.Contains("hands") && covers.Contains("feet") && slot.EndsWith("hairfull");   // chest and all, for one without a head
    }

    internal static bool IsHair(string slot) => Category(slot) is "Hair" or "Beards";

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
        // a click on the last one's outfits would change this one's
        _rows.Clear();
        AddButton.IsEnabled = ForzaButton.IsEnabled = FileButton.IsEnabled = ChangeButton.IsEnabled = false;
        try
        {
            var wardrobe = await Outfits.WardrobeAsync(person.Name, Busy);
            if (_person != person) return;
            (_wardrobe, _closet, _frame) = (wardrobe, new(), true);
            foreach (var o in wardrobe.Outfits) _rows.Add(new(o));
            Marks();
            var changed = _rows.FirstOrDefault(r => r.Mark > 0);
            OutfitList.SelectedItem = changed ?? _rows.FirstOrDefault();
            Busy(null);
            // the outfit is shown while the clothes to choose from are read
            var closet = wardrobe.Fit == null ? new() : await Outfits.ClosetAsync(wardrobe.Fit, null);
            if (_person != person) return;
            _closet = closet;
            AddButton.IsEnabled = ForzaButton.IsEnabled = FileButton.IsEnabled = ChangeButton.IsEnabled = _closet.Count > 0;
            Fill(Selected);   // the colours of the chosen piece come from them
        }
        catch (Exception ex)
        {
            App.Log($"outfits of {person.Name}: {ex.Message}");
            if (_person != person) return;
            _person = null;
            _rows.Clear();
            Fail($"{person.Title} can't be opened", ex);
        }
        finally
        {
            if (_person == person || _person == null) Busy(null);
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

    private void Undo_Click(object sender, RoutedEventArgs e) { Mod.Quiet(); _edits.Undo(); }
    private void Redo_Click(object sender, RoutedEventArgs e) { Mod.Quiet(); _edits.Redo(); }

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
        _pieces = Current == null || _person == null ? new() : Worn(Current).Where(r => !IsBody(r.Slot) || r.Now == null && r.Slot is "head" or "body upper" or "body lower").OrderBy(r => Order(r.Slot)).ToList();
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
        FillPrint(row);
    }

    private void FillLooks(PieceRow row)
    {
        var garment = row.Now?.Garment != null || row.Now == null ? null : _closet.FirstOrDefault(g => g.Model == row.Now.Model);
        // the same colours from several people are one to look at
        // by the colours: the list has them once, from whoever is read first
        bool Worn(GarmentLook l) => l.Colour == row.Now!.StockColour && (l.Colours ?? new()).SequenceEqual(row.Now.Stock ?? new());
        var looks = garment?.Looks.GroupBy(l => (l.Colour, string.Join(",", l.Colours ?? new()))).Select(g => g.First()).OrderBy(l => Hue(l.Colour)).Take(160).ToList() ?? new();
        LooksPanel.Visibility = looks.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        LookGrid.ItemsSource = looks.Count < 2 ? null : looks.Select(l =>
        {
            bool worn = Worn(l) && row.Now!.Colour == null && row.Now.Colours == null;
            var button = Swatch(Paint(l.Colour, l.Colours), 44, worn, l.Colour ?? "As it is", b => Put(row, AsWorn(garment!, l)));
            button.Loaded += async (_, _) => { if (await GarmentPictures.GetAsync(garment!.Model, l) is { } file) button.Content = Picture(file); };
            return button;
        }).ToList();
    }

    private static Image Picture(string file) => new() { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri(file)) { DecodePixelWidth = 96 }, Stretch = Stretch.Uniform };

    /// <summary>The picture of the garment in a row of the list, once the row is in view.</summary>
    private static async void Garment_ContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if ((args.ItemContainer.ContentTemplateRoot as Grid)?.Children[0] is not Image image) return;
        image.Source = null;
        if (args.InRecycleQueue || args.Item is not Garment { Looks.Count: > 0 } g) return;
        image.Tag = g;
        if (await GarmentPictures.GetAsync(g.Model, g.Looks[0]) is { } file && image.Tag == g) image.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri(file)) { DecodePixelWidth = 96 };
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
        if (Current is { } outfit && _person != null) Put(_person.Name, outfit, row, now, step);
    }

    /// <param name="from">the outfit's changes this is one more of; null: those it has now</param>
    private void Put(string person, Outfit outfit, PieceRow row, Wear? now, bool step, IEnumerable<OutfitChange>? from = null)
    {
        var list = (from ?? _edits.Of(person, outfit.Id)).Where(c => row.Stock != null ? c.Was != row.Stock.Item : !(c.Was == null && c.Now == row.Now)).ToList();
        if (row.Stock != null || now != null) list.Add(new(outfit.Id, row.Stock?.Item, now));
        // a dress or an overall goes over nothing else, and the other way round; nobody wears two pairs of shoes
        if (now != null && now.Slot != row.Slot)
            foreach (var other in Instead(now.Slot))
                list = TakeOff(outfit, list, other, row, now);
        // what was added goes again: what it had taken the place of comes back
        else if (now == null && row.Stock == null && row.Now != null) list = PutBack(outfit, list, row.Now.Slot);
        // a whole character hides the head, the hands or the feet of who wears it
        if (row.Now?.Garment != now?.Garment) list = Hide(outfit, list, _edits.Garment(row.Now?.Garment)?.Covers, _edits.Garment(now?.Garment)?.Covers, now);
        _edits.Set(person, outfit.Id, list, step);
    }

    /// <summary>Puts what was made for an outfit on it, also when another one is looked at by now.</summary>
    /// <returns>Whether it is the one looked at.</returns>
    private bool PutMade(string person, Outfit outfit, string folder, OwnGarment own, PieceRow row, Wear wear)
    {
        if (EditMod.Folder != folder)
        {
            Mod.Show(InfoBarSeverity.Warning, $"{own.Title} was not put on", "Another mod was opened meanwhile.");
            return false;
        }
        _edits.Set(own);
        Put(person, outfit, row, wear, step: false);
        if (Current == outfit) return true;
        Mod.Show(InfoBarSeverity.Success, $"{own.Title} is ready", $"It is on outfit {outfit.Number}.");
        return false;
    }

    private static string[] Over(string slot) => slot switch { "full" => new[] { "top", "bottom" }, "top" or "bottom" => new[] { "full" }, _ => Array.Empty<string>() };

    /// <summary>What goes when something of this kind is put on in the place of another, or as one more.</summary>
    private static IEnumerable<string> Instead(string slot) => slot is "feet" or "hat" or "gloves" or "bottom" or "full" ? Over(slot).Append(slot) : Over(slot);

    /// <summary>The changes without the "taken off" that something of this kind had brought.</summary>
    private static List<OutfitChange> PutBack(Outfit outfit, List<OutfitChange> list, string slot) =>
        list.Where(c => c.Now != null || !Instead(slot).Contains(outfit.Pieces.Find(p => p.Item == c.Was)?.Slot)).ToList();

    /// <summary>The changes when something that hid these parts of the body is worn no more, and something that hides those is.</summary>
    private static List<OutfitChange> Hide(Outfit outfit, List<OutfitChange> list, List<string>? was, List<string>? now, Wear? put)
    {
        if (was != null) list = list.Where(c => c.Now != null || outfit.Pieces.Find(p => p.Item == c.Was)?.Slot is not { } s || !Hides(was, s)).ToList();
        if (now == null) return list;
        // the piece itself stays, and what it is worn in the place of
        var stays = list.FirstOrDefault(c => c.Now == put)?.Was;
        list = list.Where(c => c.Now == put || !Hides(now, c.Now?.Slot ?? "")).ToList();
        foreach (var p in outfit.Pieces.Where(p => p.Item != stays && Hides(now, p.Slot)))
        {
            list.RemoveAll(c => c.Was == p.Item);
            list.Add(new(outfit.Id, p.Item, null));
        }
        return list;
    }

    /// <param name="put">what all this makes room for</param>
    private static List<OutfitChange> TakeOff(Outfit outfit, List<OutfitChange> list, string slot, PieceRow? but, Wear? put = null)
    {
        list = list.Where(c => c.Was != null || c.Now == put || c.Now?.Slot != slot).ToList();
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
        if (Selected is not { Stock: { } stock } row || Current is not { } outfit) return;
        // the head comes with its eyes, teeth and brows
        bool Same(string? item) => item == stock.Item || stock.Slot == "head" && Face.Contains(outfit.Pieces.Find(p => p.Item == item)?.Slot);
        var list = _edits.Of(_person!.Name, outfit.Id).Where(c => !Same(c.Was)).ToList();
        if (row.Now is { } now && now.Slot != stock.Slot) list = PutBack(outfit, list, now.Slot);
        list = Hide(outfit, list, _edits.Garment(row.Now?.Garment)?.Covers, null, null);
        _edits.Set(_person.Name, outfit.Id, list);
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
                if (_edits.Garment(now.Garment)?.Covers is { } covers) list = Hide(outfit, list, null, covers, now);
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
        list.ContainerContentChanging += Garment_ContainerContentChanging;
        bool filling = false;
        var slot = row;
        // each one clicked is put on what was worn when this was opened, not on what the one before took off
        var before = Current is { } shown && _person != null ? _edits.Of(_person.Name, shown.Id).ToList() : new();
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
            if (Current is not { } outfit || _person == null) return;
            Put(_person.Name, outfit, row ?? new PieceRow(), worn, step: true, before);
            // the next one clicked takes its place
            slot = _pieces.FirstOrDefault(r => row?.Stock != null ? r.Stock == row.Stock : r.Stock == null && r.Now == worn) ?? slot;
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
        (_testList, _testKind) = (list, kind);
#endif
    }

    private static readonly DataTemplate OutfitTemplate = (DataTemplate)Microsoft.UI.Xaml.Markup.XamlReader.Load(
        "<DataTemplate xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"><Grid ColumnSpacing=\"10\" Padding=\"0,3\">" +
        "<Grid.ColumnDefinitions><ColumnDefinition Width=\"48\"/><ColumnDefinition/></Grid.ColumnDefinitions><Image Width=\"48\" Height=\"48\"/>" +
        "<StackPanel Grid.Column=\"1\" VerticalAlignment=\"Center\"><TextBlock Text=\"{Binding Label}\" TextTrimming=\"CharacterEllipsis\"/><TextBlock Text=\"{Binding Detail}\" FontSize=\"12\" Opacity=\"0.6\" TextTrimming=\"CharacterEllipsis\"/></StackPanel></Grid></DataTemplate>");

    // ---------- clothes from outside the game ----------

    private static readonly string[] OwnSlots = { "top", "outer", "bottom", "feet", "full", "hat", "gloves", "shades", "mask", "neck", "bracelet" };

    /// <summary>Whether a piece of the game's is of a kind own ones are of: glasses and masks have several names there.</summary>
    private static bool Is(string slot, string own) => slot == own || own switch { "shades" => slot.StartsWith("shades") || slot.StartsWith("specs") || slot.StartsWith("goggles"), "mask" or "neck" or "bracelet" => slot.StartsWith(own) && !slot.StartsWith("neckwear"), _ => false };

    private async void Forza_Click(object sender, RoutedEventArgs e)
    {
        var slot = OwnSlots.FirstOrDefault(s => Selected is { } p && Is(p.Slot, s)) ?? "top";
        if (await new ForzaGarmentDialog(Category(slot), _wardrobe?.Fit?.StartsWith('f') == true).PickAsync() is { } g)
            await AddOwnAsync(g.Path, g.Title, OwnSlots.First(x => Category(x) == g.Category));
    }

    private async void GtaV_Click(object sender, RoutedEventArgs e)
    {
        var slot = OwnSlots.FirstOrDefault(s => Selected is { } p && Is(p.Slot, s)) ?? "top";
        if (await new ForzaGarmentDialog(Category(slot), _wardrobe?.Fit?.StartsWith('f') == true, Category).PickAsync() is { } g)
            await AddOwnAsync(g.Path, g.Title, OwnSlots.First(x => Category(x) == g.Category));
    }

    private async void File_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var x in new[] { ".glb", ".gltf", ".obj", ".ydd", ".zip" }) picker.FileTypeFilter.Add(x);
        if (await picker.PickSingleFileAsync() is { } file) await AddOwnAsync(file.Path, Path.GetFileNameWithoutExtension(file.Path), (string)((FrameworkElement)sender).Tag);
    }

    private void KeepPicture_Click(object sender, RoutedEventArgs e) => _ = OwnChangedAsync();

    private async Task AddOwnAsync(string file, string title, string slot)
    {
        if (_person is not { } person || Current is not { } outfit || _wardrobe?.Fit is not { } fit) return;
        var folder = EditMod.Folder;
        ViewError.IsOpen = false;
        Busy($"Reading {title}…");
        try
        {
            var places = (await Outfits.PlacesAsync(fit, Busy)).Where(g => Is(g.Slot, slot) && _edits.Replacing(g.Model) == null && _edits.Printed(g.Model) == null).ToList();
            if (places.Count == 0) throw new ToolException($"{person.Title} has no {Title(slot).ToLowerInvariant()} in the game that this could take the place of.");
            var row = Worn(outfit).FirstOrDefault(r => Is(r.Slot, slot));
            var target = Best(places, row?.Now?.Model ?? row?.Stock?.Model, fit);
            var own = new OwnGarment { Id = Guid.NewGuid().ToString("N")[..12], Title = title, Slot = target.Slot, Replaces = target.Model, KeepPicture = true };
            Outfits.SetSource(own.Id, file);
            Busy($"Converting {title}…");
            var made = await Outfits.MakeAsync(own, false, Busy);
            own = own with { Covers = made.Covers };
            if (!PutMade(person.Name, outfit, folder, own, row ?? new PieceRow(), OwnWear(own, target, made))) return;
            PieceList.SelectedItem = _pieces.FirstOrDefault(r => r.Now?.Garment == own.Id);
            if (!made.Posed) Mod.Show(InfoBarSeverity.Informational, "The file has no skeleton", "Fitted by its size only.");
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

    /// <summary>
    /// The garment that is most like what is worn (its length, kind and cut), with room for the most detail, and that
    /// the fewest wear. Room is
    /// counted in steps of a quarter of the largest, so that a little more of it doesn't outweigh what fewer wear.
    /// </summary>
    private static Garment Best(List<Garment> places, string? like, string fit)
    {
        static string[] Lengths(string model) => model.Split('_').Where(w => w is "short" or "mid" or "long" or "roll" or "full" or "slim" or "loose" or "regular" or "o" or "c").ToArray();
        // what it is, without whose it is: tshirt, pants
        static string Word(string model) => string.Concat((model.Split('_').TakeWhile(w => !(w.Length == 3 && w[1] == 'r')).LastOrDefault() ?? "").Take(5));
        // its cut, the word after its number: regular, loose, slim, disheveled; a garment from outside takes the shape
        // of the one it replaces, so a long loose one makes it long and loose
        static string Cut(string model) => model.Split('_').SkipWhile(w => !(w.Length == 3 && w.All(char.IsAsciiDigit))).Skip(1).FirstOrDefault() ?? "";
        var want = like == null ? Array.Empty<string>() : Lengths(like);
        var most = places.Max(g => Outfits.Room(fit, g.Model));
        return places.OrderBy(g => g.Model.StartsWith("goggles") && like?.StartsWith("goggles") != true ? 1 : 0)
            .ThenBy(g => g.Model.StartsWith("cs_") || g.Model.StartsWith("player_") ? 1 : 0)
            .ThenBy(g => most > 400 && Outfits.Room(fit, g.Model) < 400 ? 1 : 0)   // some glasses are a hundred triangles
            .ThenBy(g => new[] { "short", "mid", "long", "roll" }.Any(w => want.Contains(w) != Lengths(g.Model).Contains(w)) ? 1 : 0)
            .ThenBy(g => g.Model.Contains("_hu_") ? 1 : 0)   // a hood over the head
            .ThenBy(g => like == null || Word(g.Model) == Word(like) ? 0 : 1)
            .ThenBy(g => like == null || Cut(g.Model) == Cut(like) ? 0 : 1)
            .ThenByDescending(g => most == 0 ? 0 : 4 * Outfits.Room(fit, g.Model) / most)
            .ThenBy(g => g.Looks.Count).ThenBy(g => g.Model).First();
    }

    private static Wear OwnWear(OwnGarment own, Garment target, MadeGarment made) => AsWorn(target, target.Looks.First(l => l.Colours != null)) with
    {
        Label = own.Title, Own = true, Garment = own.Id, Colours = made.Colours.Cast<string?>().ToList(), Stock = made.Colours.Cast<string?>().ToList(), StockColour = made.Colours[0]
    };

    private List<Garment> _ownPlaces = new();
    private string? _partsOf;
    /// <summary>The garments the panel shows: of its sliders, and of the list of what it is worn as.</summary>
    private string? _ownOf, _placesOf;

    private async void FillOwn(PieceRow row, OwnGarment? own)
    {
        OwnPanel.Visibility = own == null ? Visibility.Collapsed : Visibility.Visible;
        if (own == null || _wardrobe?.Fit is not { } fit) return;
        FillPictures(own);
        PicturesExpander.Visibility = Visibility.Visible;
        _ = ShowLayoutAsync(own);
        bool here = Outfits.Source(own.Id) != null;
        // one of the game's keeps its shape, place and colours
        foreach (var c in new FrameworkElement[] { ReplacesBox, ReplacesNote, KeepPictureBox, CountSlider, FitExpander }) c.Visibility = own.InPlace ? Visibility.Collapsed : Visibility.Visible;
        PartsExpander.Visibility = Visibility.Collapsed;
        if (own.InPlace) return;
        foreach (var c in new Control[] { KeepPictureBox, CountSlider, ReplacesBox, SizeSlider, WidthSlider, DepthSlider, SideSlider, UpSlider, ForwardSlider, TurnSlider }) c.IsEnabled = here;
        // while something is dragged its own panel stays as it is; another garment's is always filled
        if (!_ownMoving || _ownOf != own.Id)
        {
            _ownOf = own.Id;
            _filling = true;
            CountSlider.Value = own.Colours;
            KeepPictureBox.IsChecked = own.KeepPicture;
            (SizeSlider.Value, WidthSlider.Value, DepthSlider.Value) = (own.Size * 100, own.Width * 100, own.Depth * 100);
            (SideSlider.Value, UpSlider.Value, ForwardSlider.Value, TurnSlider.Value) = (own.Side * 100, own.Up * 100, own.Forward * 100, own.Turn);
            _filling = false;
        }
        try
        {
            var places = (await Outfits.PlacesAsync(fit, null)).Where(g => g.Slot == own.Slot || OwnSlots.Any(s => Is(g.Slot, s) && Is(own.Slot, s))).OrderBy(g => g.Label).ToList();
            if (_edits.Garment(Selected?.Now?.Garment)?.Id != own.Id) return;
            _filling = true;
            if (!_ownPlaces.SequenceEqual(places))
            {
                _ownPlaces = places;
                ReplacesBox.ItemsSource = places.Select(g => $"{g.Label} ({g.Model})").ToList();
            }
            ReplacesBox.SelectedIndex = places.FindIndex(g => g.Model == own.Replaces);
            _placesOf = own.Id;
            _filling = false;
            ReplacesNote.Text = here ? "Everyone who wears that one gets yours." : "Its file isn't on this PC, so it can't be fitted.";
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

    // ---------- pictures printed on a garment of the game ----------

    /// <summary>Print pictures on it: for a garment of the game whose model is still its own.</summary>
    private void FillPrint(PieceRow row) =>
        PrintButton.Visibility = row.Now is { Garment: null } now && OwnSlots.Contains(now.Slot) && _edits.Replacing(now.Model) == null ? Visibility.Visible : Visibility.Collapsed;

    private async void Print_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is { } row) await PrintOnAsync(row);
    }

    /// <summary>The garment worn as one that pictures can be printed on, the way the game prints its own (decor.rs).</summary>
    private async Task PrintOnAsync(PieceRow row)
    {
        if (_person is not { } person || Current is not { } outfit || row.Now is not { } now) return;
        var folder = EditMod.Folder;
        ViewError.IsOpen = false;
        Busy($"Reading {row.Label}…");
        try
        {
            if (_edits.Replacing(now.Model) is { } taken) throw new ToolException($"{taken.Title} takes the place of this garment.");
            var own = new OwnGarment { Id = Guid.NewGuid().ToString("N")[..12], Title = $"{row.Label} with pictures", Slot = now.Slot, Replaces = now.Model, InPlace = true };
            // whether it is laid out for pictures
            await Outfits.MakeAsync(own, false, Busy, now);
            if (!PutMade(person.Name, outfit, folder, own, row, now with { Label = own.Title, Garment = own.Id })) return;
            PieceList.SelectedItem = _pieces.FirstOrDefault(r => r.Now?.Garment == own.Id);
            PicturesExpander.IsExpanded = true;
        }
        catch (Exception ex)
        {
            Fail($"{row.Label} can't take pictures", ex);
        }
        finally
        {
            Busy(null);
        }
    }

    // ---------- pictures printed on a garment of one's own ----------

    private async void ImportPrints_Click(object sender, RoutedEventArgs e)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { InPlace: true } own) return;
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".json");
        if (await picker.PickSingleFileAsync() is not { } file) return;
        try
        {
            var layers = await Outfits.ReadPrintsAsync(own, file.Path);
            var made = await Outfits.MakeAsync(own with { Pictures = layers }, false, Busy, Selected?.Now);
            if (made.Prints.Count == 0) throw new ToolException("No enabled pictures in this plan.");
            var dialog = new ContentDialog
            {
                XamlRoot = XamlRoot, Title = "Import print layers?", PrimaryButtonText = "Replace layers", CloseButtonText = "Cancel",
                Content = $"{own.Replaces}\n{string.Join(", ", made.Prints.Select(p => p.Side))}\nReplaces this garment’s pictures only. Colours stay as selected."
            };
            if (await dialog.ShowAsync() == ContentDialogResult.Primary && _edits.Garment(Selected?.Now?.Garment) == own)
                await SetPicturesAsync(own, layers);
        }
        catch (Exception ex) { Fail("Can't import these pictures", ex); }
        finally { Busy(null); }
    }

    private async void AddPicture_Click(object sender, RoutedEventArgs e)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own || await Pictures.PickAsync() is not { } file) return;
        if (await PictureDialogAsync(new GarmentPicture { File = file }, "Add a picture", "Add") is not { } layer) return;
        try
        {
            layer = layer with { File = await Outfits.KeepPictureAsync(own.Id, file) };
        }
        catch (Exception ex)
        {
            Fail($"{Path.GetFileName(file)} can't be read", ex);
            return;
        }
        await SetPicturesAsync(own, own.Pictures.Append(layer).ToList());
    }

    /// <summary>Where a picture lies, asked of the user; null when they cancel.</summary>
    private async Task<GarmentPicture?> PictureDialogAsync(GarmentPicture p, string title, string button)
    {
        if (p.UvMatrix is { } matrix)
        {
            var numbers = new TextBox { Header = "UV29 matrix (a, b, c, d, e, f)", Text = string.Join(", ", matrix.Select(v => v.ToString("R", CultureInfo.InvariantCulture))) };
            var info = new TextBlock { Text = "A calibrated sheet uses the model's decoration UVs. Edit its transform or reimport a new plan.", TextWrapping = TextWrapping.Wrap };
            var edit = new ContentDialog { XamlRoot = XamlRoot, Title = p.Side, PrimaryButtonText = button, CloseButtonText = "Cancel",
                Content = new StackPanel { Spacing = 8, Children = { info, numbers } } };
            if (await edit.ShowAsync() != ContentDialogResult.Primary) return null;
            if (TryMatrix(numbers.Text, out var values)) return p with { UvMatrix = values };
            ViewError.Message = "Enter six finite numbers separated by commas, with a nonzero determinant.";
            ViewError.IsOpen = true;
            return null;
        }
        var side = new ComboBox { Header = "Side", ItemsSource = new[] { "Front", "Back" }, SelectedItem = p.Side == "Back" ? "Back" : "Front", HorizontalAlignment = HorizontalAlignment.Stretch };
        var mode = new ComboBox { Header = "Kind", ItemsSource = new[] { "Logo", "Cover" }, SelectedItem = p.Mode == "Cover" ? "Cover" : "Logo", HorizontalAlignment = HorizontalAlignment.Stretch };
        ToolTipService.SetToolTip(mode, "Cover: over the whole side");
        var size = new Slider { Header = "Size (cm wide)", Minimum = 1, Maximum = 60, Value = p.SizeCm, StepFrequency = 1 };
        var left = new Slider { Header = "Left / right (cm, as you look at it)", Minimum = -30, Maximum = 30, StepFrequency = 0.5, Value = p.LeftCm };
        var up = new Slider { Header = "Down / up (cm)", Minimum = -50, Maximum = 50, StepFrequency = 0.5, Value = p.UpCm };
        var turn = new Slider { Header = "Turn (°)", Minimum = -180, Maximum = 180, StepFrequency = 5, Value = p.Turn };
        var strength = new Slider { Header = "Strength", Minimum = 0, Maximum = 1, StepFrequency = 0.05, Value = p.Strength };
        var mirror = new CheckBox { Content = "Mirror", IsChecked = p.Mirror };
        mode.SelectionChanged += (_, _) => size.IsEnabled = (string)mode.SelectedItem != "Cover";
        size.IsEnabled = p.Mode != "Cover";
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot, Title = title, PrimaryButtonText = button, CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary,
            Content = new ScrollViewer { MaxHeight = 520, Content = new StackPanel { Spacing = 8, Children = { new TextBlock { Text = Path.GetFileName(p.File), Opacity = 0.7 }, side, mode, size, left, up, turn, strength, mirror } } }
        };
#if DEBUG
        _testDialog = dialog;
#endif
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return null;
        return p with
        {
            Side = (string)side.SelectedItem, Mode = (string)mode.SelectedItem, SizeCm = (float)size.Value, LeftCm = (float)left.Value, UpCm = (float)up.Value,
            Turn = (float)turn.Value, Strength = (float)strength.Value, Mirror = mirror.IsChecked == true
        };
    }

    private static bool TryMatrix(string text, out float[] values)
    {
        values = new float[6];
        var parts = text.Split(',');
        if (parts.Length != 6) return false;
        for (int i = 0; i < 6; i++)
            if (!float.TryParse(parts[i], NumberStyles.Float, CultureInfo.InvariantCulture, out values[i]) || !float.IsFinite(values[i])) return false;
        float det = values[0] * values[3] - values[1] * values[2];
        return float.IsFinite(det) && Math.Abs(det) > 1e-8f;
    }

    /// <summary>A row for each picture: shown or not, its place in the stack, change and delete.</summary>
    private void FillPictures(OwnGarment own)
    {
        ImportPrints.Visibility = own.InPlace ? Visibility.Visible : Visibility.Collapsed;
        PictureRows.Children.Clear();
        for (int i = 0; i < own.Pictures.Count; i++)
        {
            var (p, at) = (own.Pictures[i], i);
            var row = new Grid { ColumnSpacing = 2 };
            foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto, GridLength.Auto })
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
            var shown = new CheckBox { IsChecked = p.Enabled, MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
            AutomationProperties.SetName(shown, $"Show {Path.GetFileName(p.File)}");
            ToolTipService.SetToolTip(shown, "Shown");
            shown.Click += async (_, _) => await ChangePictureAsync(at, x => x with { Enabled = shown.IsChecked == true });
            var text = new TextBlock
            {
                Text = p.UvMatrix != null ? $"{p.Side} · UV29{(p.UvNormal == null ? "" : " + relief")}" : $"{p.Side} · {p.Mode}{(p.Mode == "Cover" ? "" : $" {p.SizeCm:0.#} cm")}{(p.Mirror ? " · mirrored" : "")}", VerticalAlignment = VerticalAlignment.Center,
                TextTrimming = TextTrimming.CharacterEllipsis, Opacity = p.Enabled ? 1 : 0.5
            };
            ToolTipService.SetToolTip(text, Path.GetFileName(p.File));
            row.Children.Add(shown);
            Grid.SetColumn(text, 1);
            row.Children.Add(text);
            var buttons = new (string Glyph, string Name, bool On, Func<Task> Act)[]
            {
                ("\uE70E", "Move up (over the one before)", at > 0, () => MovePictureAsync(at, -1)),
                ("\uE70D", "Move down", at < own.Pictures.Count - 1, () => MovePictureAsync(at, 1)),
                ("\uE70F", "Change", true, async () => { if (await PictureDialogAsync(p, "Change the picture", "Change") is { } changed) await ChangePictureAsync(at, _ => changed); }),
                ("\uE74D", "Delete", true, () => DeletePictureAsync(at)),
            };
            for (int b = 0; b < buttons.Length; b++)
            {
                var (glyph, name, on, act) = buttons[b];
                var button = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 }, Padding = new Thickness(6), IsEnabled = on };
                AutomationProperties.SetName(button, name);
                ToolTipService.SetToolTip(button, name);
                button.Click += async (_, _) => await act();
                Grid.SetColumn(button, 2 + b);
                row.Children.Add(button);
            }
            PictureRows.Children.Add(row);
        }
    }

    private Task ChangePictureAsync(int at, Func<GarmentPicture, GarmentPicture> change)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own || at >= own.Pictures.Count) return Task.CompletedTask;
        var list = own.Pictures.ToList();
        list[at] = change(list[at]);
        return SetPicturesAsync(own, list);
    }

    private Task MovePictureAsync(int at, int by)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own || at + by < 0 || at + by >= own.Pictures.Count) return Task.CompletedTask;
        var list = own.Pictures.ToList();
        (list[at], list[at + by]) = (list[at + by], list[at]);
        return SetPicturesAsync(own, list);
    }

    private Task DeletePictureAsync(int at)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own || at >= own.Pictures.Count) return Task.CompletedTask;
        var list = own.Pictures.ToList();
        list.RemoveAt(at);
        return SetPicturesAsync(own, list);
    }

    /// <summary>The garment with these pictures, made again.</summary>
    private async Task SetPicturesAsync(OwnGarment own, List<GarmentPicture> pictures)
    {
        var changed = own with { Pictures = pictures };
        _edits.Set(changed);
        FillPictures(changed);
        // the pictures are the step to undo; making it again isn't another
        await OwnChangedAsync(step: false);
    }

    /// <summary>The flat picture of the garment from the front and the back, when it has pictures on it.</summary>
    private async Task ShowLayoutAsync(OwnGarment own, MadeGarment? made = null)
    {
        try
        {
            if (!own.Pictures.Any(p => p.Enabled) || !own.InPlace && Outfits.Source(own.Id) == null) { LayoutPanel.Visibility = Visibility.Collapsed; return; }
            made ??= await Outfits.MakeAsync(own, false, null, Selected?.Now);
            if (_edits.Garment(Selected?.Now?.Garment)?.Id != own.Id) return;
            if (made.Layout == null || !File.Exists(made.Layout)) { LayoutPanel.Visibility = Visibility.Collapsed; return; }
            var bitmap = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage();
            using (var s = File.OpenRead(made.Layout).AsRandomAccessStream()) await bitmap.SetSourceAsync(s);
            LayoutImage.Source = bitmap;
            LayoutPanel.Visibility = Visibility.Visible;
        }
        catch (Exception ex)
        {
            App.Log($"outfits: layout: {ex.Message}");
            LayoutPanel.Visibility = Visibility.Collapsed;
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
    private async Task OwnChangedAsync(bool step = true)
    {
        if (_edits.Garment(Selected?.Now?.Garment) is not { } own || _wardrobe?.Fit is not { } fit) return;
        int change = ++_ownChange;
        _ownMoving = true;
        // as the panel says now: another garment can be in it by the time this is made
        var now = own;
        if (!own.InPlace && _ownOf == own.Id)
        {
            var boxes = PartsPanel.Children.OfType<CheckBox>().ToList();
            var ticked = boxes.Where(b => b.IsChecked == true).Select(b => (int)b.Tag).ToList();
            now = own with
            {
                // none ticked: as it was
                Parts = _partsOf != own.Id || boxes.Count > 0 && ticked.Count == 0 ? own.Parts : ticked.Count == boxes.Count ? null : ticked,
                Replaces = _placesOf == own.Id ? _ownPlaces.ElementAtOrDefault(ReplacesBox.SelectedIndex)?.Model ?? own.Replaces : own.Replaces,
                Colours = (int)CountSlider.Value, KeepPicture = KeepPictureBox.IsChecked == true, Size = (float)SizeSlider.Value / 100, Width = (float)WidthSlider.Value / 100, Depth = (float)DepthSlider.Value / 100,
                Side = (float)SideSlider.Value / 100, Up = (float)UpSlider.Value / 100, Forward = (float)ForwardSlider.Value / 100, Turn = (float)TurnSlider.Value
            };
            if (boxes.Count > 0 && ticked.Count == 0 && _partsOf == own.Id)
                foreach (var box in boxes) box.IsChecked = own.Parts == null || own.Parts.Contains((int)box.Tag);
        }
        try
        {
            await Task.Delay(350);
            if (change != _ownChange) return;
            if (own.InPlace)
            {
                ViewBusy.Visibility = Visibility.Visible;
                _ = ShowLayoutAsync(own, await Outfits.MakeAsync(own, false, null, Selected?.Now));
                return;
            }
            var target = (await Outfits.PlacesAsync(fit, null)).First(g => g.Model == now.Replaces);
            ViewBusy.Visibility = Visibility.Visible;
            var made = await Outfits.MakeAsync(now, false);
            if (change != _ownChange) return;
            _ = ShowLayoutAsync(now, made);
            now = now with { Covers = made.Covers };
            _edits.Set(now, w =>
            {
                var fresh = OwnWear(now, target, made);
                // the colours chosen stay while there are as many of them
                return w.Stock?.Count == made.Colours.Count ? fresh with { Colours = w.Colours?.Select((c, i) => c == w.Stock[i] ? made.Colours[i] : c).ToList() ?? fresh.Colours } : fresh;
            }, step);
            // without its head, say, the character's own is wanted again
            if (!(own.Covers ?? new()).SequenceEqual(made.Covers ?? new()) && _person != null && _wardrobe != null)
                _edits.Set(_person.Name, _wardrobe.Outfits.Select(o => (Outfit: o, List: _edits.Of(_person.Name, o.Id).ToList()))
                    .Where(x => x.List.Any(c => c.Now?.Garment == now.Id))
                    .ToDictionary(x => x.Outfit.Id, x => (IEnumerable<OutfitChange>)Hide(x.Outfit, x.List, own.Covers, made.Covers, x.List.First(c => c.Now?.Garment == now.Id).Now)), step: false);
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
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out var grid);
        _view = new PersonView(_viewport, grid);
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
        _view = null;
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
        var prints = new Dictionary<string, List<GarmentSheet>>();
        foreach (var (own, w) in worn.Select(w => (_edits.Garment(w.Garment), w)))
        {
            if (own == null || !own.InPlace && Outfits.Source(own.Id) == null) continue;
            var made = await Outfits.MakeAsync(own, false, null, w);
            if (!own.InPlace) garments[own.Replaces] = made.Preview;
            prints[own.Id] = made.Prints;
        }
        var glb = await Outfits.LookAsync(person.Name, outfit.Id, worn, garments, prints, _model == null ? Busy : null);
        if (!still()) return;
        var scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(glb)));
        if (!still()) return;
        _glb = glb;
        ExportButton.IsEnabled = true;
        Busy(null);
        if (_viewport == null) return;
        _view!.Show(scene);
        _model = scene;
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
    private ComboBox? _testKind;
    private ContentDialog? _testDialog;

    private async Task<string> Settled(int seconds = 120)
    {
        await Task.Delay(300);
        for (int i = 0; i < seconds * 10 && (_showing || _ownMoving || BusyPanel.Visibility == Visibility.Visible); i++) await Task.Delay(100);
        await Task.Delay(400);
        return $"{(ViewError.IsOpen ? $"ERROR {ViewError.Title}: {ViewError.Message} " : "")}{_person?.Title} {Current?.Number}: {string.Join("; ", _pieces.Select(r => $"{(r == Selected ? ">" : "")}{r.Kind}{(r.Changed ? "*" : "")} {r.Label}"))}";
    }

    internal async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "printplan":
            {
                var g = new OwnGarment { Id = Guid.NewGuid().ToString("N")[..12], Title = "Print test", Slot = "top", Replaces = a[2], InPlace = true };
                g = g with { Pictures = await Outfits.ReadPrintsAsync(g, a[3]) };
                if (a.Length > 4)
                {
                    var wearer = System.Text.Json.JsonSerializer.Deserialize<PersonChanges>(await File.ReadAllTextAsync(a[4]), Outfits.Json)!;
                    var change = wearer.Changes.Single();
                    if (change.Now?.Model != g.Replaces) throw new InvalidDataException("Wrong wearer model");
                    var scratch = Path.Combine(App.Settings.WorkFolder, "print-tests", Guid.NewGuid().ToString("N"));
                    Directory.CreateDirectory(scratch);
                    var edits = new OutfitEdits();
                    edits.Set(g);
                    edits.Set(wearer.Name, change.Outfit, new[] { change with { Now = change.Now with { Garment = g.Id } } });
                    await edits.SaveAsync(scratch);
                    edits.Load(scratch);
                    g = edits.Garments.Single();
                    if (g.Pictures.Any(p => !File.Exists(p.File) || p.UvNormal != null && !File.Exists(p.UvNormal)))
                        throw new InvalidDataException("Print files lost on reload");
                }
                FillPictures(g);
                var made = await Outfits.MakeAsync(g, false);
                return $"{PictureRows.Children.Count} rows, {string.Join(",", made.Prints.Select(p => p.Side))}, {made.Prints.Count(p => p.Relief != null)} relief, {made.Layout}";
            }
            case "person": await OpenAsync(Found(a[2]).First()); break;
            case "settle": return await Settled(int.Parse(a[2]));
            case "outfit": OutfitList.SelectedIndex = int.Parse(a[2]) - 1; break;
            case "ids": return $"{_person?.Name}: {string.Join(", ", ((IEnumerable<OutfitRow>)OutfitList.ItemsSource).Select(r => $"{r.Outfit.Number} {r.Id} {r.Detail}"))}";
            case "people": return string.Join(", ", Found(a[2]).Take(40).Select(p => $"{p.Name} ({p.Title}, {p.Outfits})"));
            case "piece": PieceList.SelectedItem = _pieces.First(r => Title(r.Slot) == a[2]); break;
            case "change": Choose(Selected); await Task.Delay(800); break;
            case "view":   // the top of the person (or all of it), from the side given in degrees; 0 is the front
            {
                var size = _bounds.Maximum - _bounds.Minimum;
                float share = a.Length > 3 ? float.Parse(a[3], System.Globalization.CultureInfo.InvariantCulture) : 1;
                _orbit.TestLook(new SharpDX.BoundingBox(new SharpDX.Vector3(_bounds.Minimum.X * share, _bounds.Maximum.Y - size.Y * share, _bounds.Minimum.Z), new SharpDX.Vector3(_bounds.Maximum.X * share, _bounds.Maximum.Y, _bounds.Maximum.Z)),
                    (float)(double.Parse(a[2], System.Globalization.CultureInfo.InvariantCulture) * Math.PI / 180), 0.95f);
                await Task.Delay(500);
                break;
            }
            case "addlist": Choose(null); await Task.Delay(800); break;
            case "kind": _testKind!.SelectedItem = a[2]; break;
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
            // print: Print pictures on it, for the piece chosen (a garment of the game); says whether the button was there
            case "print":
            {
                await Task.Delay(500);
                var shown = PrintButton.Visibility == Visibility.Visible;
                if (Selected is { } row) await PrintOnAsync(row);
                return $"button {(shown ? "shown" : "hidden")}; {await Settled()}; replaces {_edits.Garment(Selected?.Now?.Garment)?.Replaces ?? "-"}";
            }
            case "fit": UpSlider.Value = double.Parse(a[2]); SizeSlider.Value = double.Parse(a[3]); break;
            // race|SIZE|PIECE: the slider is let go and another piece chosen before the garment is made
            case "race":
                SizeSlider.Value = double.Parse(a[2]);
                await Task.Delay(50);
                PieceList.SelectedItem = _pieces.First(r => Title(r.Slot) == a[3]);
                await Settled();
                return $"sizes {string.Join(", ", _edits.Garments.Select(g => $"{g.Title} {g.Size:0.##} as {g.Replaces}"))}; panel {SizeSlider.Value} {ReplacesBox.SelectedItem}; undo {_edits.CanUndo}";
            case "looks": return $"{((List<Button>?)LookGrid.ItemsSource)?.Count ?? 0} colours, worn {((List<Button>?)LookGrid.ItemsSource)?.FindIndex(b => b.BorderThickness.Left > 1) ?? -1}";
            case "count": CountSlider.Value = double.Parse(a[2]); break;
            case "keep": KeepPictureBox.IsChecked = a[2] == "on"; await OwnChangedAsync(); break;
            case "gtav":
            {
                var d = new ForzaGarmentDialog(Category("top"), a.Length > 3, Category);
                _ = d.PickAsync();
                await d.ReadPackAsync(a[2]);
                return d.TestState;
            }
            case "forza": _ = new ForzaGarmentDialog(a[2], a.Length > 3).PickAsync(); await Task.Delay(1500); return "open";
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "reload": _edits.Load(EditMod.Folder); break;
            case "hide": foreach (var p in VisualTreeHelper.GetOpenPopupsForXamlRoot(XamlRoot)) p.IsOpen = false; break;
            // picture <file> <side> <mode> <size cm> <left cm> <up cm> [turn] [mirror]: as Add picture would
            case "picture":
            {
                var own = _edits.Garment(Selected?.Now?.Garment) ?? throw new InvalidOperationException("no garment of one's own is chosen");
                var layer = new GarmentPicture
                {
                    File = await Outfits.KeepPictureAsync(own.Id, a[2]), Side = a[3], Mode = a[4], SizeCm = float.Parse(a[5], CultureInfo.InvariantCulture),
                    LeftCm = float.Parse(a[6], CultureInfo.InvariantCulture), UpCm = float.Parse(a[7], CultureInfo.InvariantCulture),
                    Turn = a.Length > 8 ? float.Parse(a[8], CultureInfo.InvariantCulture) : 0, Mirror = a.Length > 9 && a[9] == "mirror"
                };
                await SetPicturesAsync(own, own.Pictures.Append(layer).ToList());
                break;
            }
            // picture-row <n> show|hide|up|down|delete|edit
            case "picture-row":
            {
                int n = int.Parse(a[2]);
                switch (a[3])
                {
                    case "show" or "hide": await ChangePictureAsync(n, p => p with { Enabled = a[3] == "show" }); break;
                    case "up": await MovePictureAsync(n, -1); break;
                    case "down": await MovePictureAsync(n, 1); break;
                    case "delete": await DeletePictureAsync(n); break;
                    case "edit":
                        var own = _edits.Garment(Selected?.Now?.Garment)!;
                        _ = PictureDialogAsync(own.Pictures[n], "Change the picture", "Change");
                        await Task.Delay(1200);
                        return $"dialog {(_testDialog?.Title as string) ?? "none"}";
                }
                break;
            }
            case "pictures":
            {
                await Settled();
                var own = _edits.Garment(Selected?.Now?.Garment);
                return $"pictures: {string.Join("; ", own?.Pictures.Select(p => $"{(p.Enabled ? "" : "(hidden) ")}{p.Side} {p.Mode} {p.SizeCm} {Path.GetFileName(p.File)}") ?? Array.Empty<string>())}; rows {PictureRows.Children.Count}; layout {LayoutPanel.Visibility}; colours {string.Join(",", Selected?.Now?.Colours ?? new())}";
            }
        }
        return await Settled();
    }
#endif
}
