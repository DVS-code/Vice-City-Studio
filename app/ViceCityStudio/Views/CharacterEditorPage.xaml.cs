using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using SDX = SharpDX;
using CharacterLook = GTA6TechStudio.Services.CharacterLook;

namespace GTA6TechStudio.Views;

/// <summary>Direct, project-scoped character look editing; game-resource writing is deliberately separate.</summary>
public sealed partial class CharacterEditorPage : Page
{
    private static List<CharacterInfo>? _all;
    private readonly CharacterLooks _looks = new();
    private OutfitEdits _outfitEdits = OutfitEdits.ForProject(EditMod.Folder);
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private PersonView? _view;
    private SDX.BoundingBox _bounds;
    private CharacterInfo? _current;
    private CharacterParts? _parts;
    private List<PartGroup> _groups = new();
    private PartGroup? _category;
    private bool _filling, _lookFilling;
    /// <summary>The parts of each character changed here and not saved as a look yet.</summary>
    private readonly Dictionary<string, List<ulong>> _drafts = new();
    /// <summary>The names typed for those of characters that were left.</summary>
    private readonly Dictionary<string, string> _names = new();
    /// <summary>What the character wears without any change: the look chosen or saved last, or how it was opened.</summary>
    private List<ulong> _asSaved = new();
    private int _previewVersion;
    private readonly Stack<List<ulong>> _undo = new(), _redo = new();
    private string? _glb;
    // the Skin side (item 18): the faces of the character and the pictures put on them
    private readonly FaceSkins _skins = new();
    private List<FaceHead> _heads = new();
    private FaceHead? _head;
    private FaceMark? _mark;
    private bool _markFilling;
    private int _faceVersion;
    /// <summary>The face pictures as they now are (work/files/skins/preview-NAME.png), by edit; dropped when an edit changes.</summary>
    private readonly Dictionary<FaceEdit, string> _composed = new();
    private int _swapped;

    public CharacterEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _orbit = new OrbitCamera(InputSurface) { Lens = OrbitCamera.Portrait };
        _orbit.FrameRequested += () => { if (_view?.Shown == true) _orbit.Frame(_bounds); };
        Loaded += (_, _) => EnsureViewport();
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
        Mod.Bind(this, SaveAsync, ReloadAsync);
        _looks.Load(EditMod.Folder);
        _skins.Load(EditMod.Folder);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        await ListAsync();
    }

    /// <param name="person">who is chosen then; null: the first</param>
    private async Task ListAsync(string? person = null)
    {
        if (CharacterList.ItemsSource != null) return;
        if (!App.Settings.GameFolderValid) { CharacterEmpty.Text = "Set up the game first"; return; }
        LoadingPanel.Visibility = Visibility.Visible;
        _ = Studio.PrepareAsync();
        try
        {
            _all ??= await Backend.CharactersAsync();
            ApplyFilter();
            if (CharacterList.ItemsSource is List<CharacterInfo> { Count: > 0 } list) CharacterList.SelectedItem = list.Find(c => c.Name == person) ?? list[0];
            if (person != null && CharacterList.SelectedItem != null) CharacterList.ScrollIntoView(CharacterList.SelectedItem);
        }
        catch (Exception ex) { await App.ShowMessageAsync("Could not list the characters", ex.Message); }
        finally { LoadingPanel.Visibility = Visibility.Collapsed; }
    }

    private void ApplyFilter()
    {
        if (_all == null) return;
        var text = SearchBox.Text?.Trim() ?? "";
        var list = _all.Where(c => text.Length == 0 || c.Name.Contains(text, StringComparison.OrdinalIgnoreCase) ||
                                   (c.Display?.Contains(text, StringComparison.OrdinalIgnoreCase) ?? false)).ToList();
        CharacterList.ItemsSource = list;
        CountText.Text = $"{list.Count:N0} characters";
        if (_current != null && list.Contains(_current)) CharacterList.SelectedItem = _current;
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => ApplyFilter();

    private async void Reload_Click(object sender, RoutedEventArgs e)
    {
        var person = _current?.Name;
        KeepName();
        _all = null;
        _parts = null;
        _current = null;
        CharacterList.ItemsSource = null;
        await ListAsync(person);
    }

    private async void CharacterList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CharacterList.SelectedItem is not CharacterInfo character) return;
        if (character == _current) return;   // the search put it back into the list
        KeepName();
        _current = character;
        _parts = null;
        CharacterEmpty.Visibility = Visibility.Collapsed;
        DetailTitle.Text = character.Title;
        DetailSubtitle.Text = character.Subtitle;
        _undo.Clear();   // the steps are of the character before
        _redo.Clear();
        _groups = new();
        _category = null;
        _glb = null;
        _previewVersion++;
        _view?.Clear();
        PreviewText.Text = "";
        LookName.Text = _names.GetValueOrDefault(character.Name, "");
        CategoryList.ItemsSource = ItemList.ItemsSource = null;
        ItemsHint.Text = "Reading parts…";
        ViewButton.IsEnabled = ApplyButton.IsEnabled = false;
        PreviewBusy.IsActive = true;
        UpdateUndo();
        try
        {
            var parts = await Backend.CharacterPartsAsync(character.Name);
            if (_current != character) return;
            _parts = parts;
            BuildGroups(parts);
            _category = _groups.FirstOrDefault(g => g.Title == "Top");
            FillCategories();
            if (_groups.Count == 0) ItemsHint.Text = "No parts to change";
            ViewButton.IsEnabled = ApplyButton.IsEnabled = true;
            FillLooks();
            UpdateUndo();
            ShowPreview();
            _ = LoadHeadsAsync(character);
        }
        catch (Exception ex)
        {
            if (_current != character) return;
            PreviewBusy.IsActive = false;
            ItemsHint.Text = ex.Message;
        }
    }

    private void BuildGroups(CharacterParts parts)
    {
        _groups = parts.Parts.GroupBy(p => p.Group).Select(g =>
        {
            var choices = new List<PartChoice> { new() };
            choices.AddRange(g.Select(p => new PartChoice { Part = p }));
            return new PartGroup { Title = Category(g.Key), Choices = choices };
        }).OrderBy(g => g.Title).ToList();
        WearAtFirst(parts);
        if (_drafts.GetValueOrDefault(_current!.Name) is { } changed) Wear(changed);
    }

    /// <summary>The first outfit, or the parts that are the character's own.</summary>
    private void WearAtFirst(CharacterParts parts)
    {
        Wear(WithOwnFaceHair(parts, parts.Outfits.FirstOrDefault()?.Parts ?? parts.Parts.Where(p => p.Default).Select(p => p.Offset).ToList()));
        _asSaved = CurrentParts();
    }

    /// <summary>The hair of the face the game gives every character, whatever the outfit: no outfit names it.</summary>
    private static readonly string[] FaceHair = { "brows", "lashes", "beard" };

    /// <summary><paramref name="worn"/> with the character's own brows, lashes and beard, where it has none of those.</summary>
    private static List<ulong> WithOwnFaceHair(CharacterParts parts, List<ulong> worn)
    {
        var slots = parts.Parts.Where(p => worn.Contains(p.Offset)).Select(p => p.Group).ToHashSet();
        return worn.Concat(parts.Parts.Where(p => p.Default && FaceHair.Contains(p.Group) && !slots.Contains(p.Group)).Select(p => p.Offset)).ToList();
    }

    /// <summary>A character's own brows, lashes or beard: they stay theirs, not an outfit's.</summary>
    private static bool IsOwnFaceHair(CharacterPart p) => p.Default && FaceHair.Contains(p.Group);

    private void Wear(List<ulong> parts)
    {
        foreach (var g in _groups) g.Wear(parts);
    }

    /// <summary>A slot's name for people: "armortorsoswat" is "Armor torso SWAT".</summary>
    private static string Category(string slot)
    {
        string[] words =
        {
            "armor", "torso", "leg", "loadout", "swat", "military", "police", "football", "belt", "attachment", "body", "piercings", "multi", "gilet", "hivis", "tactical", "goggles", "safety",
            "headphones", "inner", "legacy", "head", "ped", "medical", "dressing", "shades", "aviators", "rectangle", "square", "wrap", "round", "cateye", "specs", "socks", "sports", "tag", "name", "towel",
            "shower", "balaclava", "bandana", "neck", "gaiter", "apron", "waist", "tie", "helmet", "bag", "back", "pack", "holster", "scarf", "anklets", "prison", "base", "tops", "bottoms", "camera", "bodice", "bustier", "corset", "wear", "rings", "assort", "lights", "over", "natural", "nails", "finger", "toe", "ear", "rings", "fanny", "badge", "lanyard", "gloves", "mask",
        };
        var text = slot;
        var made = new List<string>();
        while (text.Length > 0)
        {
            var word = words.Where(w => text.StartsWith(w, StringComparison.Ordinal)).MaxBy(w => w.Length);
            if (word == null) { made.Add(text); break; }   // the rest as it is
            made.Add(word == "swat" ? "SWAT" : word);
            text = text[word.Length..].TrimStart();
        }
        return Capitalize(string.Join(" ", made));
    }

    private static string Capitalize(string s) => s.Length == 0 ? "Other" : char.ToUpperInvariant(s[0]) + s[1..];

    private void CategoryList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CategoryList.SelectedItem is not PartGroup group) return;
        _category = group;
        FillItems();
    }

    /// <summary>The chosen category's parts; with a search, the categories that have a match are the ones listed.</summary>
    private void FillItems()
    {
        var text = ItemSearch.Text?.Trim() ?? "";
        bool Match(PartChoice c) => text.Length == 0 || c.Part != null && (c.Part.Name.Contains(text, StringComparison.OrdinalIgnoreCase) || c.Title.Contains(text, StringComparison.OrdinalIgnoreCase));
        var list = _category?.Choices.Where(Match).ToList() ?? new();
        _filling = true;
        ItemList.ItemsSource = list;
        ItemList.SelectedItem = list.Contains(_category?.Selected!) ? _category!.Selected : null;
        _filling = false;
        if (ItemList.SelectedItem != null) ItemList.ScrollIntoView(ItemList.SelectedItem);
        ItemsHint.Text = list.Count > 0 ? "" : text.Length > 0 ? "No match" : "No parts here";
    }

    private void ItemSearch_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FillCategories();

    private void FillCategories()
    {
        var text = ItemSearch.Text?.Trim() ?? "";
        var groups = text.Length == 0 ? _groups : _groups.Where(g => g.Title.Contains(text, StringComparison.OrdinalIgnoreCase) ||
            g.Choices.Any(c => c.Part != null && (c.Part.Name.Contains(text, StringComparison.OrdinalIgnoreCase) || c.Title.Contains(text, StringComparison.OrdinalIgnoreCase)))).ToList();
        var was = _category;
        CategoryList.ItemsSource = groups;
        _category = groups.Contains(was!) ? was : groups.FirstOrDefault();
        CategoryList.SelectedItem = _category;
        FillItems();
    }

    private void ItemList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || ItemList.SelectedItem is not PartChoice choice || _category is not { } group || group.Selected == choice) return;
        Step();
        group.Selected = choice;
        Changed();
    }

    /// <summary>Keeps what is worn now for Undo.</summary>
    private void Step()
    {
        _undo.Push(CurrentParts());
        _redo.Clear();
    }

    /// <summary>What is worn changed.</summary>
    private void Changed()
    {
        if (_current != null)
        {
            var now = CurrentParts();
            // back to how it was: nothing to save
            if (now.Count == _asSaved.Count && !now.Except(_asSaved).Any()) _drafts.Remove(_current.Name);
            else _drafts[_current.Name] = now;
        }
        UpdateUndo();
        ShowPreview();
    }

    private List<ulong> CurrentParts() => _groups.SelectMany(g => g.Offsets).ToList();

    private void UpdateUndo()
    {
        UndoButton.IsEnabled = _undo.Count > 0;
        RedoButton.IsEnabled = _redo.Count > 0;
        Mod.Unsaved = _looks.Unsaved || _outfitEdits.Unsaved || _skins.Unsaved || _drafts.Count > 0 || NewName;
    }

    private void Restore(List<ulong> parts)
    {
        Wear(parts);
        FillItems();
        Changed();
    }

    private void Undo_Click(object sender, RoutedEventArgs e)
    {
        if (_undo.Count == 0) return;
        _redo.Push(CurrentParts()); Restore(_undo.Pop()); UpdateUndo();
    }

    private void Redo_Click(object sender, RoutedEventArgs e)
    {
        if (_redo.Count == 0) return;
        _undo.Push(CurrentParts()); Restore(_redo.Pop()); UpdateUndo();
    }

    // ---- saved looks ----

    /// <summary>A name was typed that no look of the character has: what it wears is saved under it, changed or not.</summary>
    private bool NewName => _current != null && _groups.Count > 0 && LookName.Text.Trim() is { Length: > 0 } name && !_looks.Has(_current.Name, name);

    private void LookName_TextChanged(object sender, TextChangedEventArgs e) => UpdateUndo();

    /// <summary>Before another character is chosen: the name typed for this one's changes.</summary>
    private void KeepName()
    {
        if (_current == null) return;
        if (NewName) _drafts.TryAdd(_current.Name, CurrentParts());
        if (_drafts.ContainsKey(_current.Name)) _names[_current.Name] = LookName.Text.Trim();
    }

    /// <summary>The looks saved for this character.</summary>
    private void FillLooks(CharacterLook? select = null)
    {
        _lookFilling = true;
        var looks = _looks.Looks.Where(l => l.Character == _current?.Name).ToList();
        LookBox.ItemsSource = looks;
        LookBox.SelectedItem = select;
        LookBox.IsEnabled = looks.Count > 0;
        DeleteLookButton.IsEnabled = LookBox.SelectedItem != null;
        _lookFilling = false;
    }

    private void LookBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        DeleteLookButton.IsEnabled = LookBox.SelectedItem != null;
        if (_lookFilling || LookBox.SelectedItem is not CharacterLook look) return;
        Step();
        Wear(look.Parts);
        FillItems();
        LookName.Text = look.Name;
        _asSaved = CurrentParts();
        _drafts.Remove(look.Character);
        UpdateUndo();
        ShowPreview();
    }

    private void DeleteLook_Click(object sender, RoutedEventArgs e)
    {
        if (LookBox.SelectedItem is not CharacterLook look) return;
        _looks.Remove(look);
        LookName.Text = "";
        FillLooks();
        UpdateUndo();
    }

    private async void ApplyToOutfit_Click(object sender, RoutedEventArgs e)
    {
        if (_current is not { } person || _parts == null) return;
        try
        {
            var wardrobe = await Outfits.WardrobeAsync(person.Name, null);
            if (_current != person) return;
            if (wardrobe.Outfits.Count == 0) throw new ToolException("This character has no outfit that can be changed.");
            var picker = new ComboBox { Width = 360, HorizontalAlignment = HorizontalAlignment.Stretch };
            foreach (var outfit in wardrobe.Outfits)
                picker.Items.Add(new ComboBoxItem { Content = $"Outfit {outfit.Number}: {(string.IsNullOrWhiteSpace(outfit.Label) ? outfit.Id : outfit.Label)}", Tag = outfit });
            picker.SelectedIndex = 0;
            var body = new StackPanel { Spacing = 8 };
            body.Children.Add(new TextBlock { Text = "Its clothes make way for this look's; its face and body stay.", TextWrapping = TextWrapping.Wrap });
            body.Children.Add(picker);
            var dialog = new ContentDialog { Title = "Put this look on an outfit", Content = body,
                PrimaryButtonText = "Apply", CloseButtonText = "Cancel", XamlRoot = XamlRoot };
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || (picker.SelectedItem as ComboBoxItem)?.Tag is not Outfit target) return;
            var (mapped, skipped) = StageLookInOutfit(wardrobe, target);
            Mod.Show(InfoBarSeverity.Success, $"{mapped} clothes put on outfit {target.Number}", skipped > 0 ? $"{skipped} parts can't be in an outfit." : "");
        }
        catch (Exception ex) { await App.ShowMessageAsync("Not put on the outfit", ex.Message); }
    }

    private (int Mapped, int Skipped) StageLookInOutfit(Wardrobe wardrobe, Outfit target)
    {
        if (_current == null || _parts == null) throw new InvalidOperationException("Choose a character first.");
        static string Bare(string model) => Path.GetFileNameWithoutExtension(model).ToLowerInvariant();
        var selected = CurrentParts().ToHashSet();
        var chosen = _parts.Parts.Where(p => selected.Contains(p.Offset) && !IsOwnFaceHair(p) && !OutfitsPage.IsBody(p.Group) && !p.Group.StartsWith("head ")).ToList();
        var catalog = wardrobe.Outfits.SelectMany(o => o.Pieces).GroupBy(p => Bare(p.Model)).ToDictionary(g => g.Key, g => g.First());
        var wanted = chosen.Select(p => catalog.GetValueOrDefault(Bare(p.Name))).OfType<OutfitPiece>().Where(p => !OutfitsPage.IsBody(p.Slot)).ToList();
        if (wanted.Count == 0) throw new ToolException("None of these clothes can be in this character's outfits.");

        var known = _parts.Parts.Select(p => Bare(p.Name)).ToHashSet();
        var changes = new List<OutfitChange>();
        foreach (var slot in target.Pieces.Where(p => !OutfitsPage.IsBody(p.Slot)).Concat(wanted).Select(p => p.Slot).Distinct().ToList())
        {
            var (has, gets) = (target.Pieces.Where(p => p.Slot == slot).ToList(), wanted.Where(p => p.Slot == slot).ToList());
            // what it wears already stays, in its colours
            has.RemoveAll(h => gets.RemoveAll(g => Bare(g.Model) == Bare(h.Model)) > 0);
            for (int i = 0; i < Math.Max(has.Count, gets.Count); i++)
            {
                var (was, now) = (has.ElementAtOrDefault(i), gets.ElementAtOrDefault(i));
                // the look has none of it: it comes off, but hair and what the look can't say anything of stay
                if (now == null && (OutfitsPage.IsHair(slot) || !known.Contains(Bare(was!.Model)))) continue;
                changes.Add(new OutfitChange(target.Id, was?.Item, now == null ? null : new Wear { Kit = _current.Name, Item = now.Item, State = now.State, Slot = now.Slot,
                    Model = now.Model, Label = now.Label, Stock = now.Colours, StockColour = now.Colour }));
            }
        }
        _outfitEdits.Set(_current.Name, target.Id, changes);
        UpdateUndo();
        return (wanted.Count, chosen.Count - wanted.Count);
    }

    private async void View_Click(object sender, RoutedEventArgs e)
    {
        if (_glb != null && _current != null)
        {
            try { ViewportPage.Open(await SkinnedAsync(_glb, _current.Name), _current.Title, ViewportPage.GameSlot); }
            catch (Exception ex) { await App.ShowMessageAsync("Could not open the character", ex.Message); }
        }
        else await PreviewAsync(++_previewVersion);
    }

    /// <summary>The assembled character with its changed faces on it (a copy with its pictures inside), or as it is.</summary>
    private async Task<string> SkinnedAsync(string glb, string name)
    {
        var doc = await Task.Run(() => GltfDocument.Load(glb));
        if (await SkinAsync(doc) == 0) return glb;
        var to = Path.Combine(App.Settings.WorkFolder, "files", FaceSkins.Folder, $"view-{name}.glb");
        await Task.Run(() => doc.SaveGlb(to));
        return to;
    }

    private void ShowPreview() => _ = PreviewAsync(++_previewVersion);

    private async Task PreviewAsync(int version)
    {
        if (_current == null || _groups.Count == 0) { PreviewBusy.IsActive = false; return; }
        PreviewBusy.IsActive = true;
        PreviewText.Text = "";
        _glb = null;   // of the parts before: a face changed meanwhile must not bring them back
        try
        {
            var glb = await Backend.CharacterGlbAsync(_current.Name, CurrentParts(), 0, true);
            if (version != _previewVersion) return;
            _glb = glb;
            await SceneAsync(glb, version);
        }
        catch (Exception ex) { if (version == _previewVersion) PreviewText.Text = ex.Message; }
        finally { if (version == _previewVersion) PreviewBusy.IsActive = false; }
    }

    /// <summary>Shows the assembled character again with its faces as they now are (no new assembly).</summary>
    private async Task ReskinAsync()
    {
        if (_glb == null) return;
        var version = ++_previewVersion;
        PreviewBusy.IsActive = true;
        try { await SceneAsync(_glb, version, frame: false); }
        catch (Exception ex) { PreviewText.Text = ex.Message; }
        finally { if (version == _previewVersion) PreviewBusy.IsActive = false; }
    }

    private async Task SceneAsync(string glb, int version, bool frame = true)
    {
        var doc = await Task.Run(() => GltfDocument.Load(glb));
        if (version != _previewVersion) return;
        var swapped = await SkinAsync(doc);
        if (version != _previewVersion) return;
        var scene = await Task.Run(() => SceneBuilder.Build(doc));
        if (version != _previewVersion || _viewport == null) return;
        _swapped = swapped;
        bool first = _view?.Shown != true;
        _view!.Show(scene);
        _bounds = scene.Bounds;
        if (frame && first) _orbit.Frame(_bounds);   // another garment leaves the view where it was turned to
    }

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out var grid);
        ViewportHost.Children.Insert(0, _viewport);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        _view = new PersonView(_viewport, grid);
        // the view went with the page that was left: the character is put into the new one
        if (_glb != null) _ = ReskinAsync();
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport; _viewport = null; _view = null;
        _orbit.Attach(null); ViewportHost.Children.Remove(viewport); SceneViewport.Release(viewport);
    }

    private async Task SaveAsync()
    {
        if (NewName) _drafts[_current!.Name] = CurrentParts();
        foreach (var (character, parts) in _drafts)
        {
            bool here = character == _current?.Name;
            var name = here ? LookName.Text.Trim() : _names.GetValueOrDefault(character, "");
            // without a name it is a look of its own, not one in place of the last
            if (name.Length == 0) name = _looks.Free(character, _all?.Find(c => c.Name == character)?.Display ?? character);
            _looks.Save(name, character, parts, 0);
            if (!here) continue;
            LookName.Text = name;
            _asSaved = parts;
        }
        _drafts.Clear();
        _names.Clear();
        await _looks.SaveAsync(EditMod.Folder);
        FillLooks(_looks.Looks.FirstOrDefault(l => l.Character == _current?.Name && l.Name.Equals(LookName.Text.Trim(), StringComparison.OrdinalIgnoreCase)));
        if (_outfitEdits.Unsaved) await _outfitEdits.SaveAsync(EditMod.Folder);
        if (_skins.Unsaved) await _skins.SaveAsync(EditMod.Folder);
        UpdateUndo();
    }

    private Task ReloadAsync()
    {
        _drafts.Clear();
        _names.Clear();
        LookName.Text = "";
        _looks.Load(EditMod.Folder);
        _outfitEdits = OutfitEdits.ForProject(EditMod.Folder);
        _outfitEdits.Load(EditMod.Folder);
        _skins.Load(EditMod.Folder);
        _composed.Clear();
        _mark = null;
        FillMarks();
        // the look shown was of the other mod
        if (_parts is { } parts && _groups.Count > 0)
        {
            var before = CurrentParts();
            WearAtFirst(parts);
            FillItems();
            if (!before.SequenceEqual(CurrentParts())) ShowPreview();
        }
        _undo.Clear(); _redo.Clear(); UpdateUndo();
        FillLooks();
        _ = ShowFaceAsync(true);
        return Task.CompletedTask;
    }

    // ---- Skin -------------------------------------------------------------------------------------------------

    private void SideBar_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (PartsPanel == null || SkinPanel == null) return;
        bool skin = sender.SelectedItem == SkinTab;
        PartsPanel.Visibility = skin ? Visibility.Collapsed : Visibility.Visible;
        SkinPanel.Visibility = skin ? Visibility.Visible : Visibility.Collapsed;
    }

    private async Task LoadHeadsAsync(CharacterInfo character)
    {
        _heads = new(); _head = null; _mark = null;
        HeadBox.ItemsSource = null;
        FaceImage.Source = null;
        FillMarks();
        UpdateSkinButtons();
        SkinText.Text = "Reading the faces…";
        try
        {
            var heads = await FaceSkins.HeadsAsync(character.Name);
            if (_current != character) return;
            _heads = heads;
            HeadBox.ItemsSource = heads;
            if (heads.Count > 0) HeadBox.SelectedIndex = 0;
            else SkinText.Text = "No head of this character has a face picture.";
        }
        catch (Exception ex) { if (_current == character) SkinText.Text = ex.Message; }
    }

    private void HeadBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        _head = HeadBox.SelectedItem as FaceHead;
        _mark = null;
        FillMarks();
        _ = ShowFaceAsync(false);
    }

    /// <summary>The change of the chosen head's face, if it has one.</summary>
    private FaceEdit? CurrentEdit => _head?.Albedo is { } albedo ? _skins.Of(albedo) : null;

    private bool CanEdit => _current != null && _head is { Linked: true, Albedo: not null };

    private void UpdateSkinButtons()
    {
        AddMarkButton.IsEnabled = BaseButton.IsEnabled = CanEdit;
        ResetFaceButton.IsEnabled = CanEdit && CurrentEdit != null;
    }

    private void FillMarks()
    {
        _markFilling = true;
        MarkList.ItemsSource = null;
        if (CurrentEdit is { } edit) MarkList.ItemsSource = edit.Marks.ToList();
        MarkList.SelectedItem = _mark;
        _markFilling = false;
        ShowMark();
    }

    private void ShowMark()
    {
        MarkPanel.Visibility = _mark == null ? Visibility.Collapsed : Visibility.Visible;
        if (_mark == null) return;
        _markFilling = true;
        MarkX.Value = _mark.X * 100;
        MarkY.Value = _mark.Y * 100;
        MarkSize.Value = _mark.Size * 100;
        MarkTurn.Value = _mark.Turn;
        MarkOpacity.Value = _mark.Opacity * 100;
        _markFilling = false;
    }

    private string Describe(FaceHead head)
    {
        if (head.Albedo == null) return head.Note ?? "This head has no face picture.";
        var others = head.SharedBy.Count(p => !p.Equals(head.Part, StringComparison.OrdinalIgnoreCase));
        var text = !head.Linked ? "This face can't be changed here." : others > 0 ? $"{others} other head{(others == 1 ? " has" : "s have")} this face too." : "";
        return text;
    }

    /// <summary>Shows the chosen head's face as it now is; `model` also puts it on the character in the preview.</summary>
    private async Task ShowFaceAsync(bool model)
    {
        var version = ++_faceVersion;
        UpdateSkinButtons();
        if (_head == null) { FaceImage.Source = null; return; }
        SkinText.Text = Describe(_head);
        if (_head.Albedo is not { } albedo) { FaceImage.Source = null; return; }
        // slider drags: only the last change is drawn
        await Task.Delay(120);
        if (version != _faceVersion) return;
        FaceBusy.IsActive = true;
        try
        {
            var edit = CurrentEdit;
            var png = edit is { Empty: false } ? await ComposedAsync(edit)
                : await FaceSkins.StockAsync(new FaceEdit { Store = albedo.Store, Name = albedo.Name, Width = albedo.Width, Height = albedo.Height });
            if (version != _faceVersion) return;
            var bitmap = new BitmapImage();
            using (var stream = File.OpenRead(png).AsRandomAccessStream()) await bitmap.SetSourceAsync(stream);
            if (version != _faceVersion) return;
            FaceImage.Source = bitmap;
            if (model && _glb != null) await ReskinAsync();
        }
        catch (Exception ex) { if (version == _faceVersion) SkinText.Text = ex.Message; }
        finally { if (version == _faceVersion) FaceBusy.IsActive = false; }
    }

    /// <summary>The face picture of a change, drawn once until it changes again.</summary>
    private async Task<string> ComposedAsync(FaceEdit edit)
    {
        if (_composed.TryGetValue(edit, out var have) && File.Exists(have)) return have;
        var version = _faceVersion;
        var bytes = await FaceSkins.ComposeAsync(edit);
        var to = Path.Combine(App.Settings.WorkFolder, "files", FaceSkins.Folder, $"preview-{edit.Name}.png");
        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
        await File.WriteAllBytesAsync(to, bytes);
        // changed while it was drawn: drawn again the next time
        if (version == _faceVersion) _composed[edit] = to;
        return to;
    }

    /// <summary>Points the character's face pictures at the changed ones; how many it changed.</summary>
    private async Task<int> SkinAsync(GltfDocument doc)
    {
        int swapped = 0;
        foreach (var image in doc.Array("images").OfType<JsonObject>())
        {
            if (image["uri"]?.GetValue<string>() is not { } uri) continue;
            var name = Path.GetFileNameWithoutExtension(uri);
            var edit = _skins.Edits.FirstOrDefault(e => !e.Empty && e.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
            if (edit == null) continue;
            image["uri"] = await ComposedAsync(edit);
            swapped++;
        }
        return swapped;
    }

    /// <summary>The chosen face changed: it is drawn again, on the picture and on the character.</summary>
    private void FaceChanged()
    {
        if (CurrentEdit is { } edit) _composed.Remove(edit);
        _skins.Unsaved = true;
        UpdateUndo();
        _ = ShowFaceAsync(true);
    }

    private FaceEdit EditOfHead() => _skins.Edit(_current!.Name, _head!);

    private async void AddMark_Click(object sender, RoutedEventArgs e)
    {
        if (!CanEdit || await Pictures.PickAsync() is not { } file) return;
        try { AddMark(file, 0.5, 0.5, 0.12, 0); }
        catch (Exception ex) { await App.ShowMessageAsync("Could not add the picture", ex.Message); }
    }

    private FaceMark AddMark(string file, double x, double y, double size, double turn)
    {
        var edit = EditOfHead();
        var mark = new FaceMark { File = FaceSkins.Keep(file), X = x, Y = y, Size = size, Turn = turn };
        edit.Marks.Add(mark);
        _mark = mark;
        FillMarks();
        FaceChanged();
        return mark;
    }

    private async void Base_Click(object sender, RoutedEventArgs e)
    {
        if (!CanEdit || await Pictures.PickAsync() is not { } file) return;
        try { EditOfHead().Base = FaceSkins.Keep(file); FaceChanged(); }
        catch (Exception ex) { await App.ShowMessageAsync("Could not use the picture", ex.Message); }
    }

    private void ResetFace_Click(object sender, RoutedEventArgs e)
    {
        if (CurrentEdit is not { } edit) return;
        _composed.Remove(edit);
        _skins.Drop(edit);
        _mark = null;
        FillMarks();
        UpdateUndo();
        _ = ShowFaceAsync(true);
    }

    private void MarkList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_markFilling) return;
        _mark = MarkList.SelectedItem as FaceMark;
        ShowMark();
    }

    private void Mark_ValueChanged(object sender, Microsoft.UI.Xaml.Controls.Primitives.RangeBaseValueChangedEventArgs e)
    {
        if (_markFilling || _mark == null) return;
        _mark.X = MarkX.Value / 100;
        _mark.Y = MarkY.Value / 100;
        _mark.Size = MarkSize.Value / 100;
        _mark.Turn = MarkTurn.Value;
        _mark.Opacity = MarkOpacity.Value / 100;
        FaceChanged();
    }

    private void RemoveMark_Click(object sender, RoutedEventArgs e)
    {
        if (_mark == null || CurrentEdit is not { } edit) return;
        edit.Marks.Remove(_mark);
        _mark = null;
        FillMarks();
        FaceChanged();
    }

    /// <summary>A click on the face picture moves the chosen picture there.</summary>
    private void FaceImage_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_mark == null || FaceImage.Source is not BitmapImage { PixelWidth: > 0, PixelHeight: > 0 } bitmap) return;
        // where the picture is drawn in the control (Uniform: whole, centred)
        double aw = FaceImage.ActualWidth, ah = FaceImage.ActualHeight, aspect = (double)bitmap.PixelWidth / bitmap.PixelHeight;
        double dw = Math.Min(aw, ah * aspect), dh = dw / aspect;
        var at = e.GetCurrentPoint(FaceImage).Position;
        double x = (at.X - (aw - dw) / 2) / dw, y = (at.Y - (ah - dh) / 2) / dh;
        if (x < 0 || x > 1 || y < 0 || y > 1) return;
        _mark.X = x; _mark.Y = y;
        ShowMark();
        FaceChanged();
    }

#if DEBUG
    /// <summary>
    /// The Skin side: `tab|skin` or `tab|parts` shows that side; `look|DEGREES` looks at the head from that side; `heads` lists them; `head|N` picks one; `mark|FILE|X|Y|SIZE|TURN` puts a picture on the face
    /// (fractions, degrees); `base|FILE`; `reset`; `move|X|Y` moves the chosen picture; `show` waits for the face and
    /// the character and says what they show; `view` writes the copy View in 3D opens and finds the changed face in it; `save` saves the project.
    /// </summary>
    internal async Task<string> TestSkinAsync(string[] a)
    {
        static double D(string s) => double.Parse(s, System.Globalization.CultureInfo.InvariantCulture);
        for (int i = 0; i < 600 && _current != null && _heads.Count == 0 && SkinText.Text.StartsWith("Reading"); i++) await Task.Delay(100);
        switch (a[0])
        {
            case "tab":
                SideBar.SelectedItem = a[1] == "skin" ? SkinTab : PartsTab;
                return a[1];
            case "look":
                // the top of the character, from the side given (degrees; 0 is the side towards +z)
                var size = _bounds.Maximum - _bounds.Minimum;
                var head = new SDX.BoundingBox(new SDX.Vector3(_bounds.Minimum.X + size.X * 0.3f, _bounds.Maximum.Y - size.Y * 0.14f, _bounds.Minimum.Z + size.Z * 0.2f), _bounds.Maximum - new SDX.Vector3(size.X * 0.3f, 0, size.Z * 0.2f));
                _orbit.TestLook(head, (float)(D(a[1]) * Math.PI / 180), 0.9f);
                await Task.Delay(500);
                return $"head {head.Minimum} to {head.Maximum}";
            case "heads":
                return string.Join("; ", _heads.Select(h => $"{h.Part}{(h.Default ? " (worn)" : "")} {(h.Linked ? "linked" : "auto")} {h.Albedo?.Name ?? "-"} {h.Albedo?.Store ?? ""} shared {h.SharedBy.Count}"));
            case "head":
                HeadBox.SelectedIndex = int.Parse(a[1], System.Globalization.CultureInfo.InvariantCulture);
                return _head?.Part ?? "none";
            case "mark":
                if (!CanEdit) throw new ToolException($"{_head?.Part ?? "No head"} can't be changed: {SkinText.Text}");
                var mark = AddMark(a[1], D(a[2]), D(a[3]), D(a[4]), D(a[5]));
                return $"{CurrentEdit!.Marks.Count} pictures on {CurrentEdit.Name}; {mark.Title}";
            case "base":
                if (!CanEdit) throw new ToolException($"{_head?.Part ?? "No head"} can't be changed");
                EditOfHead().Base = FaceSkins.Keep(a[1]); FaceChanged();
                return $"whole face from {Path.GetFileName(a[1])}";
            case "move":
                if (_mark == null) throw new ToolException("No picture chosen.");
                _mark.X = D(a[1]); _mark.Y = D(a[2]); ShowMark(); FaceChanged();
                return $"{_mark.Title} at {_mark.X:0.###},{_mark.Y:0.###}";
            case "reset":
                ResetFace_Click(this, new RoutedEventArgs());
                return $"{_skins.Edits.Count} faces changed";
            case "show":
                await Task.Delay(300);
                for (int i = 0; i < 1200 && (FaceBusy.IsActive || PreviewBusy.IsActive); i++) await Task.Delay(100);
                var edit = CurrentEdit;
                var png = edit is { Empty: false } && _composed.TryGetValue(edit, out var p) ? p : "game's";
                return $"face {(FaceImage.Source as BitmapImage)?.PixelWidth ?? 0}px, {png}; character: {_swapped} pictures swapped; unsaved {_skins.Unsaved}; {SkinText.Text}";
            case "view":
                var viewed = await SkinnedAsync(_glb ?? throw new ToolException("Not assembled yet."), _current!.Name);
                var check = GltfDocument.Load(viewed);
                var face = check.Array("images").Select((_, i) => i).FirstOrDefault(i => check.ImageBytes(i) is { } b && _composed.Values.Any(c => File.ReadAllBytes(c).AsSpan().SequenceEqual(b)), -1);
                return $"{Path.GetFileName(viewed)} {new FileInfo(viewed).Length} bytes; changed face is image {face}";
            case "save":
                await SaveAsync();
                return string.Join("; ", _skins.Edits.Select(x => $"{x.Target(EditMod.Folder)} {(File.Exists(x.Target(EditMod.Folder)) ? new FileInfo(x.Target(EditMod.Folder)).Length : -1)} bytes")) + $"; unsaved {_skins.Unsaved}";
            default: throw new ToolException($"No skin step {a[0]}");
        }
    }

    internal async Task<string> TestAsync(string name)
    {
        for (int i = 0; i < 900 && _all == null; i++) await Task.Delay(100);
        CharacterList.SelectedItem = _all!.First(c => c.Name == name);
        for (int i = 0; i < 1200 && (PreviewBusy.IsActive || !ViewButton.IsEnabled || _view?.Shown != true && PreviewText.Text.Length == 0); i++) await Task.Delay(100);
        return $"{_current?.Name}: {CurrentParts().Count} wearing; {_groups.Count} categories; {PreviewText.Text}";
    }

    /// <summary>
    /// The page's own buttons: `buttons|category|TITLE`, `buttons|item|N`, `buttons|search|TEXT`, `undo`, `redo`, `name|TEXT`, `save`, `look|N`, `delete`, `view`,
    /// `state`. Says what the page shows then.
    /// </summary>
    internal async Task<string> TestButtonsAsync(string[] a)
    {
        switch (a[0])
        {
            case "category": CategoryList.SelectedItem = _groups.First(g => g.Title == a[1]); break;
            case "item": ItemList.SelectedIndex = int.Parse(a[1], System.Globalization.CultureInfo.InvariantCulture); break;
            case "search": ItemSearch.Text = a.Length > 1 ? a[1] : ""; ItemSearch_TextChanged(ItemSearch, null!); break;
            case "undo": if (UndoButton.IsEnabled) Undo_Click(this, null!); break;
            case "redo": if (RedoButton.IsEnabled) Redo_Click(this, null!); break;
            case "name": LookName.Text = a[1]; break;
            case "save": await Mod.SaveAsync(); break;
            case "look": LookBox.SelectedIndex = int.Parse(a[1], System.Globalization.CultureInfo.InvariantCulture); break;
            case "delete": DeleteLook_Click(this, null!); break;
            case "find": SearchBox.Text = a.Length > 1 ? a[1] : ""; ApplyFilter(); await Task.Delay(300); return $"{CountText.Text}; selected {(CharacterList.SelectedItem as CharacterInfo)?.Name ?? "-"}, shown {_current?.Name}";
            case "refresh": Reload_Click(this, null!); await Task.Delay(1500); for (int i = 0; i < 300 && _parts == null; i++) await Task.Delay(100); break;
            case "two": return string.Join("; ", _groups.Where(g => g.Offsets.Count() > 1).Select(g => $"{g.Title}: {g.Worn}")) + $" ({CurrentParts().Count} worn)";
            case "view": View_Click(this, null!); await Task.Delay(1500); return "opened";
            case "lens":
            {
                // lens|yaw|metres|degrees|down from the top: the face as a long lens sees it, like the game's pictures (rigs/faces.lua)
                static float D(string t) => float.Parse(t, System.Globalization.CultureInfo.InvariantCulture);
                var (low, high) = (_bounds.Minimum, _bounds.Maximum);
                _orbit.Lens = D(a[3]);
                _orbit.Look(D(a[1]), 2, D(a[2]), new SharpDX.Vector3((low.X + high.X) / 2, high.Y - D(a[4]), (low.Z + high.Z) / 2));
                await Task.Delay(600);
                return "through a long lens";
            }
            case "frame": _orbit.TestLook(_bounds, float.Parse(a[1], System.Globalization.CultureInfo.InvariantCulture), float.Parse(a[2], System.Globalization.CultureInfo.InvariantCulture)); await Task.Delay(400); return "looked";
            case "head":
            {
                // the top of the model, about the middle: the face
                var (lo, hi) = (_bounds.Minimum, _bounds.Maximum);
                var mid = (lo + hi) / 2;
                var head = new SharpDX.BoundingBox(new SharpDX.Vector3(mid.X - 0.12f, hi.Y - 0.3f, mid.Z - 0.12f), new SharpDX.Vector3(mid.X + 0.12f, hi.Y, mid.Z + 0.12f));
                _orbit.TestLook(head, float.Parse(a[1], System.Globalization.CultureInfo.InvariantCulture), float.Parse(a[2], System.Globalization.CultureInfo.InvariantCulture));
                await Task.Delay(600);
                return "looked at the head";
            }
        }
        await Task.Delay(300);
        for (int i = 0; i < 1200 && PreviewBusy.IsActive; i++) await Task.Delay(100);
        await Task.Delay(300);
        return $"{_current?.Name}; category {_category?.Title} ({((System.Collections.ICollection?)ItemList.ItemsSource)?.Count ?? 0} items, worn {_category?.Worn}, selected {(ItemList.SelectedItem as PartChoice)?.Title ?? "-"}) of " +
            $"{((System.Collections.ICollection?)CategoryList.ItemsSource)?.Count ?? 0}; undo {UndoButton.IsEnabled} redo {RedoButton.IsEnabled} unsaved {Mod.Unsaved}; name '{LookName.Text}' looks {string.Join(", ", _looks.Looks.Where(l => l.Character == _current?.Name).Select(l => l.Name))}; shown {_view?.Shown}; {PreviewText.Text}{ItemsHint.Text}";
    }

    /// <summary>Picks, in the category whose title is `category`, the first item whose model name holds `text` and that
    /// is a kit item of one of the character's outfits ("?": lists them instead).</summary>
    internal async Task<string> TestPickAsync(string category, string text)
    {
        if (_current == null || _parts == null) throw new InvalidOperationException("Select a character first.");
        var wardrobe = await Outfits.WardrobeAsync(_current.Name, null);
        var models = wardrobe.Outfits.SelectMany(o => o.Pieces).Select(p => Path.GetFileNameWithoutExtension(p.Model)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var group = _groups.FirstOrDefault(g => g.Title.Equals(category, StringComparison.OrdinalIgnoreCase))
            ?? throw new ToolException($"No category {category}: {string.Join(", ", _groups.Select(g => g.Title))}");
        var kit = group.Choices.Where(c => c.Part != null && models.Contains(Path.GetFileNameWithoutExtension(c.Part.Name))).ToList();
        if (text == "?") return $"{group.Title} (now {group.Selected?.Part?.Name ?? "none"}): {string.Join(", ", kit.Select(c => c.Part!.Name))}";
        var pick = kit.FirstOrDefault(c => c.Part!.Name.Contains(text, StringComparison.OrdinalIgnoreCase))
            ?? throw new ToolException($"No kit item in {group.Title} holds {text}");
        Step();
        group.Selected = pick;
        Changed();
        return $"{group.Title}: {pick.Part!.Name}";
    }

    internal async Task<string> TestApplyAsync(int outfitNumber)
    {
        if (_current == null || _parts == null) throw new InvalidOperationException("Select a character first.");
        var wardrobe = await Outfits.WardrobeAsync(_current.Name, null);
        var target = wardrobe.Outfits.FirstOrDefault(o => o.Number == outfitNumber) ?? throw new ToolException($"No outfit {outfitNumber} exists.");
        var (mapped, skipped) = StageLookInOutfit(wardrobe, target);
        await SaveAsync();
        return $"outfit {target.Number}: {mapped} mapped, {skipped} skipped; {string.Join(", ", _outfitEdits.Of(_current.Name, target.Id).Select(c => $"{target.Pieces.Find(p => p.Item == c.Was)?.Model ?? "+"} > {c.Now?.Model ?? "off"}"))}";
    }
#endif
}

internal static class CharacterPartText
{
    public static string LabelOrName(this CharacterPart part) => string.IsNullOrWhiteSpace(part.Label) ? part.Name : part.Label;
}
