using System.ComponentModel;
using System.Numerics;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>A row of the Upgrades tab: what a slot can have on.</summary>
public sealed class UpgradeRow : INotifyPropertyChanged
{
    public uint Slot { get; init; }
    /// <summary>The option's model, a converted car's upgrade that is in none, or null: the car as it stands.</summary>
    public string? Key { get; init; }
    public string Name { get; init; } = "";
    public string Detail { get; private set; } = "";
    public bool Changed { get; private set; }
    public Visibility Dot => Changed ? Visibility.Visible : Visibility.Collapsed;
    public Visibility Details => Detail.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

    public event PropertyChangedEventHandler? PropertyChanged;

    public void Show(string detail, bool changed)
    {
        if (Detail == detail && Changed == changed) return;
        (Detail, Changed) = (detail, changed);
        foreach (var n in new[] { nameof(Detail), nameof(Dot), nameof(Details) }) PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(n));
    }
}

/// <summary>The rows of a slot.</summary>
public sealed class UpgradeGroup : List<UpgradeRow>
{
    public string Name { get; init; } = "";
}

/// <summary>
/// The Upgrades tab: what the game can fit to the vehicle open here in its tuning shops (<see cref="CarOptions"/>). Picking one fits it to the car
/// in the view; it can be moved, emptied or given another model, and a converted car's own upgrades go into them.
/// </summary>
public sealed partial class PartsPage
{
    private List<CarOption> _options = new();
    /// <summary>What each slot has on in the view: an option's model, or an upgrade that is in none.</summary>
    private readonly Dictionary<uint, string> _worn = new();
    private string? _upgrade;   // the one picked
    private uint? _slot;        // and its slot
    private readonly HashSet<string> _fitted = new(), _covered = new();   // the models that are on, and the car's bones that aren't drawn for them
    private readonly HashSet<string> _replaced = new();   // the kinds of the car's own parts that aren't drawn for an upgrade beside the car
    private readonly HashSet<string> _unread = new();   // shapes that could not be read
    private bool _reading;
    /// <summary>What became of the upgrades when a converted car was put on.</summary>
    private string? _upgradeNote;

    private bool OnUpgrades => ViewBar.SelectedItem == UpgradesItem;

    private const string AllUpgrades = "All upgrades";
    /// <summary>A converted car's upgrades that are in none of the game's options.</summary>
    private const uint SpareSlot = 1;

    private CarOption? OptionOf(string? model) => model == null ? null : _options.FirstOrDefault(o => o.Has(model));

    /// <summary>The option or upgrade a part is in.</summary>
    private string? KeyOf(PartState p) => OptionOf(p.Option)?.Key ?? p.Option;

    private List<PartState> In(string? key)
    {
        if (_project == null || key == null) return new();
        var option = OptionOf(key);
        return _project.Parts.Where(p => p.Option != null && (p.Option == key || option?.Has(p.Option) == true)).ToList();
    }

    private async Task<List<CarOption>> OptionsOfAsync(VehicleInfo vehicle, VehicleScene scene)
    {
        try { return await CarOptions.OfAsync(vehicle, scene); }
        catch (Exception ex)
        {
            App.Log($"upgrades: {vehicle.Name}: {ex}");
            return new();
        }
    }

    private void ForgetUpgrades()
    {
        _worn.Clear();
        _unread.Clear();
        (_upgrade, _slot, _upgradeNote) = (null, null, null);
    }

    // ---- on the car in the view ----

    /// <summary>Works out what is on and which of the car's parts that hides.</summary>
    private void Dress()
    {
        _fitted.Clear();
        _covered.Clear();
        _replaced.Clear();
        if (_project == null) return;
        // an upgrade that went into an option, or back
        foreach (var gone in _worn.Where(w => OptionOf(w.Value) == null && In(w.Value).Count == 0).Select(w => w.Key).ToList()) _worn.Remove(gone);
        if (_upgrade != null && OptionOf(_upgrade) == null && In(_upgrade).Count == 0) _upgrade = null;
        foreach (var key in _worn.Values)
        {
            if (OptionOf(key) is { } option) foreach (var m in option.Models) _fitted.Add(m.Name);
            else
            {
                // beside the car: no option of the game that could only hide whole bones
                _fitted.Add(key);
                _replaced.UnionWith(_project.TakesOf(key) ?? Array.Empty<string>());
            }
            _covered.UnionWith(HiddenFor(key));
        }
    }

    /// <summary>The car's bones that aren't drawn while this is fitted. Those the game can't name are 0x….</summary>
    private IReadOnlyList<string> HiddenFor(string key)
    {
        if (OptionOf(key) is not { } option) return _project!.TakesOf(key) is { } kinds ? _project.BonesOf(kinds) : Array.Empty<string>();
        return _project!.HidesOf(option) ?? option.Models.SelectMany(m => m.Hides).Distinct().Select(BoneName).ToList();
    }

    private Dictionary<uint, string>? _boneNames;

    private string BoneName(uint bone)
    {
        _boneNames ??= _scene!.Bones.Concat(_project!.Parts.Where(p => p.OnCar).Select(p => p.Bone)).Distinct().GroupBy(Vehicles.Joaat).ToDictionary(g => g.Key, g => g.First());
        return _boneNames.GetValueOrDefault(bone) ?? $"0x{bone:X8}";
    }

    /// <summary>Puts on what the car had on when it was last shown, here or in another vehicle tool.</summary>
    private void WearAgain()
    {
        _worn.Clear();
        if (CarUpgrades.On(_vehicle!.Name, _project!.IsConverted ? _folder : null) is { } on) foreach (var (slot, key) in on.Worn) _worn[slot] = key;
    }

    /// <summary>Tells the other vehicle tools what the car has on.</summary>
    private void TellFitted()
    {
        if (_project is not { } project || _vehicle is not { } vehicle) return;
        // a converted car is in no other tool before it is saved
        if (project.IsConverted && _folder == null) return;
        CarUpgrades.Put(vehicle.Name, project.IsConverted ? _folder : null, Fitted(), SavedAs != null);
    }

    private FittedUpgrades? Fitted()
    {
        var plates = PlatesChanged().ToList();
        if (_worn.Count == 0 && plates.Count == 0) return null;
        static float[] Values(SDX.Color4 c) => new[] { c.Red, c.Green, c.Blue, c.Alpha };
        var add = _project!.Parts.Where(p => p.Option != null && InView(p)).Select(p => ShapeOf(p) is not { } shape ? null
            : new FittedModel(p.IsSpare ? $"upgrade {p.Option![PartState.Spare.Length..]}" : p.Option!, shape.Scene.SourcePath, p.Source?.Pieces ?? Array.Empty<string>(),
                PartProject.Values(Place(p)), Plain(p) is { } c ? Values(Linear(c)) : null)).OfType<FittedModel>().Concat(plates).ToList();
        return new(new(_worn), _covered.Select(CarOptions.BoneOf).Order().ToArray(), add, Painted() is { } paint ? Values(paint.Factor)[..3] : null);
    }

    /// <summary>A plain colour as glTF has it: where it is one of the car's own, exactly that.</summary>
    private SDX.Color4 Linear(SDX.Color4 c)
    {
        if (_view!.Materials.FirstOrDefault(m => m.BaseColorImage == null && m.BaseColor with { Alpha = 1 } == c) is { } own) return own.Factor with { Alpha = 1 };
        static float L(float v) => v <= 0.04045f ? v / 12.92f : MathF.Pow((v + 0.055f) / 1.055f, 2.4f);
        return new(L(c.Red), L(c.Green), L(c.Blue), c.Alpha);
    }

    /// <summary>What an upgrade that is on is called.</summary>
    private string NameOfWorn(string key) => OptionOf(key)?.Label ?? SetName(key[PartState.Spare.Length..]);

    private void ReadFitted()
    {
        var reading = ReadFittedAsync();
        if (!reading.IsCompleted) CarUpgrades.Reading = reading;
    }

    /// <summary>Reads the models that are on and haven't been drawn yet; then shows them.</summary>
    private async Task ReadFittedAsync()
    {
        if (_reading || Held || _project is not { } project) return;
        var todo = project.Parts.Where(p => p.Option != null && _fitted.Contains(p.Option) && !p.Hidden && ShapeOf(p) == null && !_unread.Contains(ShapeKey(p))).ToList();
        if (todo.Count == 0) return;
        _reading = true;
        var wrong = new List<string>();
        SetBusy("Fitting it…");
        try
        {
            foreach (var (p, ex) in await ShapesAsync(todo))
            {
                App.Log($"upgrades: {p.Label}: {ex}");
                _unread.Add(ShapeKey(p));
                wrong.Add($"{p.Label}: {ex.Message}");
            }
            if (_project != project) return;
        }
        finally
        {
            _reading = false;
            SetBusy(null);
        }
        Sync();
        TellFitted();
        if (wrong.Count > 0) Result(InfoBarSeverity.Error, "Could not be shown", string.Join("\n", wrong.Take(3)));
        if (OnWheels && WheelPage is { } wheels) await wheels.FollowAsync(CarForWheels());
    }

    private static string ShapeKey(PartState p) => p.IsStock ? StockKey(p.Bone) : KeyOf(p.Source!);

    /// <summary>The shape of a part that isn't on the car, read the first time.</summary>
    private async Task ReadShapeAsync(PartState p)
    {
        if (ShapeOf(p) != null) return;
        if (!p.IsStock)
        {
            await ShapeAsync(p.Source!);
            return;
        }
        var model = _options.SelectMany(o => o.Models).First(m => m.Name == p.Option);
        var glb = await InCarsPaintAsync(model.Entry);
        var scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(glb)));
        _shapes[StockKey(p.Bone)] = MakeShape(scene, scene.Meshes) ?? throw new ToolException("It has no geometry.");
    }

    /// <summary>A vehicle's part of its own file as a glTF, in the colour of the car it is seen on.</summary>
    private Task<string> InCarsPaintAsync(string entry)
    {
        static int B(float v) => (int)MathF.Round(Math.Clamp(v, 0, 1) * 255);
        return Painted()?.Factor is { } c ? Vehicles.PaintedAsync(entry, _paint ?? $"{B(c.Red):X2}{B(c.Green):X2}{B(c.Blue):X2}") : Vehicles.ConvertAsync(entry);
    }

    /// <summary>The material the vehicle's body has its paint in, or null.</summary>
    private ViewMaterial? Painted() => new[] { "bonnet_mesh", "bonnet", "bodyshell", "boot" }.Select(n => _shapes.GetValueOrDefault(StockKey(n))).OfType<Shape>()
        .Select(s => s.Scene.Materials[s.Meshes.MaxBy(m => m.Triangles)!.MaterialIndex]).FirstOrDefault(m => m.BaseColorImage == null);

    // ---- the list ----

    private string _listed = "";
    private List<UpgradeRow> _upgradeRows = new();

    private void FillUpgrades()
    {
        var groups = new List<UpgradeGroup>();
        if (OnUpgrades && _project != null)
        {
            var text = SearchBox.Text.Trim();
            var only = GroupBox.SelectedItem as string ?? AllUpgrades;
            void Add(string name, uint slot, IEnumerable<(string? Key, string Name)> rows)
            {
                if (only != AllUpgrades && only != name) return;
                var group = new UpgradeGroup { Name = name };
                foreach (var (key, label) in rows)
                {
                    var row = new UpgradeRow { Slot = slot, Key = key, Name = label };
                    ShowRow(row);
                    if (text.Length == 0 || $"{name} {label} {row.Detail} {key}".Contains(text, StringComparison.OrdinalIgnoreCase)) group.Add(row);
                }
                if (group.Any(r => r.Key != null)) groups.Add(group);
            }
            foreach (var slot in _options.GroupBy(o => o.Slot))
                Add(CarOptions.SlotOf(slot.Key).Name, slot.Key, slot.Select(o => ((string?)o.Key, o.Label)).Prepend((null, "On the car")));
            var spares = _project.Parts.Where(p => p.IsSpare).Select(p => p.Option!).Distinct().ToList();
            if (spares.Count > 0) Add(Spares, SpareSlot, spares.Select(s => ((string?)s, SetName(s[PartState.Spare.Length..]))).Prepend((null, "None")));
        }
        var listed = string.Join("\n", groups.Select(g => g.Name + "\t" + string.Join("\t", g.Select(r => r.Key + r.Name))));
        if (listed != _listed)
        {
            _listed = listed;
            _upgradeRows = groups.SelectMany(g => g).ToList();
            _syncing = true;
            UpgradeList.ItemsSource = new CollectionViewSource { IsSourceGrouped = true, Source = groups }.View;
            UpgradeList.SelectedItem = null;
            _syncing = false;
        }
        else foreach (var r in _upgradeRows) ShowRow(r);
        var now = _upgradeRows.FirstOrDefault(r => r.Slot == _slot && r.Key == _upgrade);
        if (!ReferenceEquals(UpgradeList.SelectedItem, now))
        {
            _syncing = true;
            UpgradeList.SelectedItem = now;
            _syncing = false;
            if (now != null) UpgradeList.ScrollIntoView(now);
        }
    }

    private const string Spares = "More of this car's upgrades";

    private void ShowRow(UpgradeRow r)
    {
        bool worn = r.Key != null ? _worn.GetValueOrDefault(r.Slot) == r.Key : !_worn.ContainsKey(r.Slot);
        var detail = r.Key == null ? "" : r.Slot == SpareSlot ? "Not in the game yet" : Holds(r.Key);
        r.Show(worn && r.Key != null ? detail.Length > 0 ? $"Fitted  ·  {detail}" : "Fitted" : detail, r.Key != null && r.Slot != SpareSlot && In(r.Key).Any(p => p.IsChanged));
    }

    /// <summary>What an option has in it, in words: "" for the game's own.</summary>
    private string Holds(string key)
    {
        var all = In(key).Where(p => !p.Hidden).ToList();
        if (all.Count == 0) return "Empty";
        var added = all.Where(p => !p.IsStock).Select(p => p.Set != null ? SetName(p.Set) : p.Label).Distinct().ToList();
        if (added.Count == 0) return all.Any(p => p.IsChanged) ? "Changed" : "";
        return string.Join(", ", added.Take(2)) + (added.Count > 2 ? $" and {added.Count - 2} more" : "");
    }

    /// <summary>The name of a converted car's upgrade, or of the part a set was on it.</summary>
    private string SetName(string set)
    {
        if (set.StartsWith(OwnSet)) return $"{(_project!.Upgrades.Any(u => u.Original && u.Takes.Contains(set[OwnSet.Length..])) ? "The mod's" : "The car's own")} {CarOptions.KindName(set[OwnSet.Length..]).ToLowerInvariant()}";
        return _project!.Upgrades.FirstOrDefault(u => u.N.ToString() == set) is { } upgrade ? CarOptions.NameOf(upgrade) : set;
    }

    private const string OwnSet = "car.";

    private void UpgradeList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing && UpgradeList.SelectedItem is UpgradeRow row) Wear(row.Slot, row.Key);
    }

    private void UpgradeList_ItemClick(object sender, ItemClickEventArgs e)
    {
        // clicked again: all of it, after one of its parts was picked
        if (e.ClickedItem is UpgradeRow row && row.Key == _upgrade && row.Slot == _slot && row.Key != null) Wear(row.Slot, row.Key);
    }

    /// <summary>Fits an option, or an upgrade, to the car in the view, and picks it; with null the slot is as the car has it.</summary>
    private void Wear(uint slot, string? key)
    {
        if (_project == null || Held) return;
        (_slot, _upgrade) = (slot, key);
        _unread.Clear();
        if (key == null) _worn.Remove(slot);
        else
        {
            // another that stands in for the same part comes off
            var kinds = KindsOf(slot, key);
            foreach (var other in _worn.Where(w => w.Key != slot && KindsOf(w.Key, w.Value).Intersect(kinds).Any()).Select(w => w.Key).ToList()) _worn.Remove(other);
            _worn[slot] = key;
        }
        _selection.Clear();
        _selection.AddRange(In(key).Where(p => !p.Hidden).Select(p => p.Id));
        _project.Seal();
        Sync();
        TellFitted();
    }

    private IReadOnlyCollection<string> KindsOf(uint slot, string key) =>
        _project!.TakesOf(key) ?? (CarOptions.SlotOf(slot).Kind is { } kind ? new[] { kind } : Array.Empty<string>());

    private void ClickUpgrade(Vector2 at, bool more)
    {
        var ray = _orbit.Ray(at);
        var hit = _project!.Parts.Where(p => !p.Light && InView(p) && ShapeOf(p) != null)
            .Select(p => (Part: p, Far: ShapeOf(p)!.Meshes.Min(m => Picking.Hit(ray, m.Geometry, Place(p)))))
            .Where(h => h.Far != null).OrderBy(h => h.Far).Select(h => h.Part).FirstOrDefault();
        if (hit?.Option == null)
        {
            if (!more) Select(0);
            return;
        }
        var key = KeyOf(hit);
        if (key == _upgrade) Select(hit.Id, more);
        else Wear(_worn.First(w => w.Value == key).Key, key);
    }

    // ---- the panel ----

    /// <summary>The panel of the option or upgrade picked.</summary>
    private void ShowUpgrade(string key)
    {
        var option = OptionOf(key);
        var all = In(key).Where(p => !p.Hidden).ToList();
        PartTitle.Text = NameOfWorn(key);
        int triangles = all.Sum(p => ShapeOf(p)?.Triangles ?? 0);
        var holds = option == null ? "Not in the game yet" : Holds(key) is { Length: > 0 } said ? said : "The game's own";
        PartDetail.Text = triangles > 0 ? $"{holds}  ·  {triangles:N0} triangles" : holds;

        ReplaceButton.Visibility = option != null ? Visibility.Visible : Visibility.Collapsed;
        var spares = option == null ? new() : _project!.Parts.Where(p => p.IsSpare).Select(p => p.Option!).Distinct().ToList();
        ReplaceUpgrade.Visibility = spares.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        ReplaceUpgrade.Items.Clear();
        foreach (var s in spares)
        {
            var item = new MenuFlyoutItem { Text = SetName(s[PartState.Spare.Length..]) };
            item.Click += (_, _) => PutInto(s, option!);
            ReplaceUpgrade.Items.Add(item);
        }
        ShowPutInto(option == null ? o => PutInto(key, o) : null);

        SwapButton.Visibility = all.Count > 0 && _project!.TakesOf(key) != null ? Visibility.Visible : Visibility.Collapsed;
        RemoveButton.Content = "Remove";
        RemoveButton.IsEnabled = _selection.Count > 0;
        ResetButton.Content = option != null ? "Use the game's" : "Reset";
        ResetButton.IsEnabled = In(key).Any(p => option != null ? p.IsChanged : !p.Pose.IsNone);

        HidesButton.Visibility = option != null ? Visibility.Visible : Visibility.Collapsed;
        if (option == null) return;
        var hidden = HiddenFor(key).Select(b => b.StartsWith("0x") ? b : PartNames.Friendly(b)).ToList();
        HidesText.Text = hidden.Count == 0 ? "Hides nothing" : $"Hides: {string.Join(", ", hidden)}";
        ToolTipService.SetToolTip(HidesButton, "The car's parts that are not drawn while this is fitted");
    }

    private void HidesFlyout_Opening(object? sender, object e)
    {
        if (_project == null || OptionOf(_upgrade) is not { } option) return;
        var now = HiddenFor(option.Key).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var names = _project.Parts.Where(p => p.OnCar && !p.Hidden).Select(p => p.Bone).Concat(now).Distinct(StringComparer.OrdinalIgnoreCase)
            .Select(b => new Choice(b.StartsWith("0x") ? b : PartNames.Friendly(b), b)).OrderBy(c => !now.Contains(c.Value!)).ThenBy(c => c.Text, StringComparer.CurrentCultureIgnoreCase).ToList();
        _syncing = true;
        HidesList.ItemsSource = names;
        HidesList.SelectedItems.Clear();
        foreach (var c in names.Where(c => now.Contains(c.Value!))) HidesList.SelectedItems.Add(c);
        HidesAuto.IsEnabled = OwnHides(option) != null;
        _syncing = false;
    }

    private IReadOnlyList<string>? OwnHides(CarOption option) => _project!.Parts.First(p => p.IsStock && p.Option == option.Key).Hides;

    private void HidesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing) SetHides(HidesList.SelectedItems.Cast<Choice>().Select(c => c.Value!).ToList());
    }

    private void HidesAuto_Click(object sender, RoutedEventArgs e)
    {
        HidesFlyout.Hide();
        SetHides(null);
    }

    private void SetHides(IReadOnlyList<string>? bones)
    {
        if (OptionOf(_upgrade) is not { } option) return;
        var own = _project!.Parts.First(p => p.IsStock && p.Option == option.Key);
        Change(new[] { own.Id }, p => p with { Hides = bones }, $"hides {option.Key}");
        HidesAuto.IsEnabled = bones != null;
    }

    // ---- changing what is in one ----

    /// <summary>Where a new part of an option goes: what is in it now, the game's own, or what it stands for on the car.</summary>
    private async Task<(Vector3 Min, Vector3 Max)?> PlaceInAsync(CarOption option)
    {
        var now = In(option.Key).Where(p => !p.Hidden && ShapeOf(p) != null).ToList();
        if (now.Count > 0) return BoxOf(now);
        if (_project!.IsConverted && CarOptions.SlotOf(option.Slot).Kind is { } kind
            && _project.Parts.Where(p => p.OnCar && p.Unit == kind && !p.Hidden && ShapeOf(p) != null).ToList() is { Count: > 0 } there) return BoxOf(there);
        var own = In(option.Key).Where(p => p.IsStock).ToList();
        try { foreach (var p in own) await ReadShapeAsync(p); }
        catch (Exception ex) { App.Log($"upgrades: place of {option.Key}: {ex.Message}"); }
        return own.Any(p => ShapeOf(p) != null) ? BoxOf(own) : null;
    }

    /// <summary>Whether a file's model lies where the part it goes for does, at about its size: it was made for this car, and stays where it is.</summary>
    private static bool Fits(Shape shape, (Vector3 Min, Vector3 Max) box)
    {
        var (size, to) = ((shape.Max - shape.Min).Length(), (box.Max - box.Min).Length());
        return size > to * 0.5f && size < to * 2 && Vector3.Distance((shape.Min + shape.Max) / 2, (box.Min + box.Max) / 2) < to * 0.25f;
    }

    /// <summary>What the picker of vehicles' parts looks for first.</summary>
    private string? SlotWord() => OptionOf(_upgrade) is not { } option ? null : CarOptions.SlotOf(option.Slot) is var slot && slot == CarOptions.Other ? option.Key : slot.Name.ToLowerInvariant();

    /// <summary>The menu of the vehicle's options that what is picked can go into; none without <paramref name="into"/>.</summary>
    private void ShowPutInto(Action<CarOption>? into)
    {
        PutIntoButton.Visibility = into != null && _options.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        PutIntoMenu.Items.Clear();
        if (into == null) return;
        foreach (var slot in _options.GroupBy(o => o.Slot))
        {
            var sub = new MenuFlyoutSubItem { Text = CarOptions.SlotOf(slot.Key).Name };
            foreach (var o in slot)
            {
                var item = new MenuFlyoutItem { Text = Holds(o.Key) is { Length: > 0 } has ? $"{o.Label}: {has}" : o.Label };
                item.Click += (_, _) => into(o);
                sub.Items.Add(item);
            }
            PutIntoMenu.Items.Add(sub);
        }
    }

    /// <summary>One of a GTA V car's extras goes off the car and into an option.</summary>
    private void PutExtraInto(string unit, CarOption option)
    {
        if (_project == null || Held) return;
        _project.FitExtra(unit, option);
        FillBones();
        _selection.Clear();
        ViewBar.SelectedItem = UpgradesItem;
        Edited();
        Picked(option.Slot, option.Key);
    }

    private void PutInto(string spare, CarOption option)
    {
        if (_project == null || Held) return;
        _project.Fit(spare, option);
        Picked(option.Slot, option.Key);
    }

    private void Swap_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null || Held || _upgrade is not { } key) return;
        _project.Swap(key, BodyBone());
        FillBones();
        // the car has it on now: seen without what went into the option
        _worn.Remove(_slot!.Value);
        _upgrade = null;
        _selection.Clear();
        Edited();
        Result(InfoBarSeverity.Informational, "On the car now", "Every one of this car in the game has it. What it replaced is in its place among the upgrades.");
    }

    /// <summary>Fits what was just changed and picks it.</summary>
    private void Picked(uint slot, string key)
    {
        SavedAs = null;
        ResultBar.IsOpen = false;
        Wear(slot, key);
    }

    private void ResetUpgrade()
    {
        if (_project == null || Held || _upgrade is not { } key) return;
        if (OptionOf(key) is { } option) _project.Restock(option);
        else _project.Change(In(key).Select(p => p.Id).ToList(), p => p with { Pose = PartPose.None });
        Picked(_slot!.Value, key);
    }

    // ---- a converted car's ----

    /// <summary>The bones the parts of a kind can be on so that they go on their own: what a tuning option hides is a bone.</summary>
    private static readonly Dictionary<string, string[]> Seats = new()
    {
        ["bumper_f"] = new[] { "bumper_f" }, ["bumper_r"] = new[] { "bumper_r" }, ["bonnet"] = new[] { "bonnet_mesh", "bonnet" },
        ["spoiler"] = new[] { "spoiler", "spolier", "boot_spoiler", "mod_spoiler_attach" }, ["skirts"] = new[] { "sill_l", "archliner_lf", "fuel_tank", "wing_lf" },
        ["rollcage"] = new[] { "interior", "interior_rollcage" }
    };

    /// <summary>Bones that neither move nor come off, for what goes with a part and isn't of it: fenders don't fall off with the bumper.</summary>
    private static readonly string[] FixedSeats = { "archliner_rf", "archliner_lr", "archliner_rr", "sill_r", "fuel_tank", "overheat", "overheat_2" };

    /// <summary>
    /// Says where each part of a converted car goes: on the car, into one of the vehicle's tuning options, or beside the car. Where a mod changed a
    /// part that can be swapped, Forza's own is on the car and the mod's is an upgrade, as both games have it, unless <paramref name="mods"/>.
    /// </summary>
    private List<(SplitPart From, PartState Part)> Assign(SplitCar converted, bool mods, Func<SplitPart, string, PartState> make)
    {
        var car = converted.Parts.Where(p => p.Upgrade == null).ToList();
        // the report has more than one part of the bodywork's own files as it was: that is no part to swap
        var upgrades = converted.Upgrades.Where(u => u.Kind != "body" && converted.Parts.Any(p => p.Upgrade == u.N)).ToList();
        bool Lamp(SplitPart p) => p.Finish.StartsWith(LampFinish) && p.On != null;
        var bones = _project!.Parts.Where(p => p.IsStock && p.OnCar).Select(p => p.Bone).Concat(_scene!.Bones).ToHashSet();
        var body = BodyBone();
        var seats = car.Concat(converted.Parts).Select(p => p.Unit).OfType<string>().Distinct().ToDictionary(k => k, k => Seats.GetValueOrDefault(k)?
            .FirstOrDefault(b => b != body && bones.Contains(b) && car.All(p => p.On != b || p.Unit == k)));
        var loose = new Dictionary<string, string?>();
        foreach (var kind in car.Where(p => p.Loose).Select(p => p.Unit!).Distinct())
            loose[kind] = FixedSeats.FirstOrDefault(b => bones.Contains(b) && !seats.ContainsValue(b) && !loose.ContainsValue(b) && car.All(p => p.On != b));
        string Seat(SplitPart p) => p.On is { } on && (Lamp(p) || p.Unit == null || car.All(x => x.On != on || x.Unit == p.Unit)) ? on
            : (p.Unit == null ? null : p.Loose ? loose[p.Unit] : seats[p.Unit]) ?? p.On ?? body;

        // where the game car has its engine behind, its hoods are lids over the engine, and the front's are its trunk's
        var frontIsBoot = converted.Parts.Any(p => p.Unit == "bonnet" && p.On?.StartsWith("boot") == true);
        var taken = new HashSet<string>();
        var homes = new Dictionary<int, (string? Key, IReadOnlyList<string>? Takes)>();
        var off = new Dictionary<string, (string Key, IReadOnlyList<string> Takes)>();   // the car's own kinds that go into an option
        var own = new HashSet<string>();   // the kinds the car had none of, that Forza's own are on the car for
        var (inGame, swapped, beside, put) = (0, new List<string>(), 0, new List<string>());
        foreach (var u in upgrades.OrderBy(u => u.Original ? 0 : u.Modified ? 1 : 2))
        {
            // what is only put on top takes nothing off: a wing that hid its kind took the whole lid of the trunk with it
            var takes = u.Kind == "kit" || !u.Original ? u.Takes : u.Takes.Append(u.Kind).Distinct().ToList();
            // Forza's own hood or bumper of a car that has none goes on the car: in an option the car would drive without it, and a hood there
            // would not open (the owner's GT-R, 2026-12-20: the mod changed its hood, which then was nowhere on the car)
            if (u.Original && u.Kind != "kit" && takes.All(k => !own.Contains(k) && !off.ContainsKey(k)) && !car.Any(p => p.Unit != null && takes.Contains(p.Unit)))
            {
                homes[u.N] = (null, null);
                own.UnionWith(takes);
                put.Add(CarOptions.KindName(u.Kind).ToLowerInvariant());
                continue;
            }
            var slot = u.Slot == "bonnet" && frontIsBoot ? "boot" : u.Slot;
            var free = slot == null ? null : _options.FirstOrDefault(o => o.Slot == CarOptions.SlotNamed(slot) && !taken.Contains(o.Key));
            if (free != null) taken.Add(free.Key);
            if (u.Original && !mods && free != null && takes.All(k => !off.ContainsKey(k)) && car.Any(p => p.Unit != null && takes.Contains(p.Unit)))
            {
                homes[u.N] = (null, null);
                foreach (var k in takes) off[k] = (free.Key, takes);
                swapped.Add(CarOptions.KindName(u.Kind).ToLowerInvariant());
            }
            else homes[u.N] = (free?.Key ?? PartState.Spare + u.N, takes);
            if (free != null) inGame++; else beside++;
        }
        var list = new List<(SplitPart, PartState)>();
        foreach (var p in converted.Parts)
        {
            (string? Key, IReadOnlyList<string>? Takes) to = (null, null);
            if (p.Upgrade is { } n) { if (!homes.TryGetValue(n, out to)) continue; }
            else if (p.Unit != null && off.TryGetValue(p.Unit, out var moved)) to = moved;
            var seat = Seat(p);
            list.Add((p, make(p, seat) with
            {
                Bone = to.Key ?? seat, Seat = seat, Option = to.Key, Takes = to.Takes, Unit = p.Unit, Set = p.Upgrade?.ToString() ?? (p.Unit == null ? null : OwnSet + p.Unit)
            }));
        }
        var said = new List<string>();
        if (inGame > 0) said.Add($"{inGame} of the car's upgrades {(inGame == 1 ? "is" : "are")} in {_vehicle!.Title}'s tuning options.");
        if (put.Count > 0) said.Add($"The car had no {PartNames.List(put)} of its own: Forza's {(put.Count == 1 ? "is" : "are")} on it.");
        if (swapped.Count > 0) said.Add(swapped.Count == 1 ? $"Forza's own {swapped[0]} is on the car and the mod's is an upgrade." : $"Forza's own {PartNames.List(swapped)} are on the car and the mod's are upgrades.");
        if (beside > 0) said.Add($"{beside} more had no free option: they are at the end of the list, to put into one.");
        _upgradeNote = said.Count > 0 ? string.Join(" ", said) : null;
        if (_upgradeNote != null) App.Log($"parts: upgrades: {_upgradeNote}");
        return list;
    }

#if DEBUG
    internal async Task<string> TestUpgradesAsync(string[] a)
    {
        CarOption Option(string n) => _options.FirstOrDefault(o => o.Key == n || o.Label == n) ?? throw new ArgumentException($"No option {n}");
        async Task Ready() { for (int i = 0; i < 600 && (_busy || _reading); i++) await Task.Delay(50); }
        switch (a[1])
        {
            case "on": ViewBar.SelectedItem = UpgradesItem; break;
            case "off": ViewBar.SelectedItem = PartsItem; break;
            case "list":
                return string.Join("\n", _upgradeRows.Select(r => $"  {CarOptions.SlotOf(r.Slot).Name} | {r.Name} | {r.Key} | {r.Detail}{(r.Changed ? " *" : "")}{(r.Key != null ? $" | {string.Join(",", HiddenFor(r.Key))}" : "")}"));
            case "wear":   // upgrades | wear | <model, label or name>
                var row = _upgradeRows.First(r => r.Key == a[2] || r.Name == a[2]);
                UpgradeList.SelectedItem = row;
                break;
            case "bare": Wear(Option(a[2]).Slot, null); break;
            case "put": PutInto(_upgrade!, Option(a[2])); break;
            case "swap": Swap_Click(this, null!); break;
            case "extra": PutExtraInto(a[2], Option(a[3])); break;   // upgrades | extra | extra_1 | <option>
            case "reset": ResetUpgrade(); break;
            case "remove": RemoveSelected(); break;
            case "hides": SetHides(a[2] == "auto" ? null : a[2].Split(',', StringSplitOptions.RemoveEmptyEntries)); break;
            case "flyout": HidesFlyout.ShowAt(HidesButton); break;
            case "click":
            {
                var p = In(_upgrade).First(x => !x.Hidden);
                Viewport_Clicked(_orbit.Project(Pivot(p) + p.Pose.Move)!.Value, false);
                break;
            }
        }
        await Task.Delay(200);
        await Ready();
        await Task.Delay(200);
        return $"{_upgrade ?? "-"}: {PartTitle.Text} | {PartDetail.Text} | {HidesText.Text} | worn {string.Join(",", _worn.Values)} | hidden {string.Join(",", _covered)} | " +
            $"{_selection.Count} selected, box {(_selection.Count > 0 && Selected.All(p => ShapeOf(p) != null) ? $"{BoxOf(Selected).Min:0.00} .. {BoxOf(Selected).Max:0.00}" : "-")}, undo {_project?.CanUndo}";
    }
#endif
}
