using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace GTA6TechStudio.Views;

/// <summary>A part of a vehicle to take: one of its pieces, or an add-on model (<see cref="Entry"/>).</summary>
public sealed class PickedPart
{
    public VehicleInfo Vehicle { get; init; } = null!;
    public string Name { get; init; } = "";
    /// <summary>The add-on's model; null: a piece of the vehicle's own model.</summary>
    public string? Entry { get; init; }
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
    public string Group { get; init; } = "";
}

/// <summary>Picks a vehicle, or a vehicle and one of its parts.</summary>
public sealed partial class PartPickerDialog : ContentDialog
{
    private static string _lastSearch = "";

    private readonly bool _withPart;
    private readonly string? _wanted;
    private readonly VehicleInfo? _first;
    private List<VehicleInfo> _vehicles = new();
    private List<PickedPart> _parts = new();
    private bool _filling;

    public VehicleInfo? Vehicle => VehicleList.SelectedItem as VehicleInfo;
    public PickedPart? Part => PartList.SelectedItem as PickedPart;

    /// <param name="withPart">False: only a vehicle is picked.</param>
    /// <param name="wanted">The piece to start at in each vehicle.</param>
    /// <param name="first">The vehicle to start at.</param>
    public PartPickerDialog(bool withPart, string? wanted = null, VehicleInfo? first = null)
    {
        InitializeComponent();
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        _withPart = withPart;
        _wanted = wanted;
        _first = first;
        Title = withPart ? "Part from a vehicle" : "Open a vehicle";
        PrimaryButtonText = withPart ? "Use this part" : "Open";
        if (!withPart)
        {
            PartPane.Visibility = Visibility.Collapsed;
            PartColumn.Width = new GridLength(0);
            VehicleList.MinWidth = 340;
        }
        foreach (var g in PartNames.Groups.Where(g => g != PartNames.Changed)) PartGroup.Items.Add(g);
        PartGroup.Items.Add(PartNames.AddOns);
        PartGroup.SelectedIndex = 0;
        Loaded += async (_, _) => await LoadAsync();
    }

    private async Task LoadAsync()
    {
        VehicleBusy.IsActive = true;
        try
        {
            _vehicles = await Vehicles.AllAsync();
        }
        catch (Exception ex)
        {
            PartHint.Text = ex.Message;
        }
        VehicleBusy.IsActive = false;
        VehicleSearch.Text = _first == null ? _lastSearch : "";
        Filter();
        if (_first != null)
        {
            VehicleList.SelectedItem = _vehicles.FirstOrDefault(v => v.Name == _first.Name);
            if (VehicleList.SelectedItem != null) VehicleList.ScrollIntoView(VehicleList.SelectedItem, ScrollIntoViewAlignment.Leading);
        }
    }

    private void Filter()
    {
        var text = VehicleSearch.Text.Trim();
        var chosen = Vehicle;
        _filling = true;
        VehicleList.ItemsSource = _vehicles.Where(v => v.Models.Count > 0 && (text.Length == 0 || v.Name.Contains(text, StringComparison.OrdinalIgnoreCase) ||
            v.Title.Contains(text, StringComparison.OrdinalIgnoreCase) || v.ClassLabel.Contains(text, StringComparison.OrdinalIgnoreCase))).ToList();
        VehicleList.SelectedItem = chosen;
        _filling = false;
        if (Vehicle != chosen) VehicleList_SelectionChanged(this, null);
    }

    private void VehicleSearch_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        _lastSearch = VehicleSearch.Text;
        Filter();
    }

    private async void VehicleList_SelectionChanged(object sender, SelectionChangedEventArgs? e)
    {
        if (_filling) return;
        if (!_withPart)
        {
            IsPrimaryButtonEnabled = Vehicle != null;
            return;
        }
        _parts = new();
        FilterParts();
        var vehicle = Vehicle;
        PartHint.Text = vehicle == null ? "Pick a vehicle" : "Reading its parts…";
        PartBusy.IsActive = vehicle != null;
        if (vehicle == null) return;
        try
        {
            var scene = await Vehicles.SceneAsync(vehicle);
            if (Vehicle != vehicle) return;
            _parts = scene.Pieces.Where(p => !p.Wheel).Select(p => new PickedPart
            {
                Vehicle = vehicle, Name = p.Name, Title = PartNames.Friendly(p.Name), Group = PartNames.Group(p.Name),
                Detail = $"{p.Name} · {p.Triangles:N0} triangles"
            }).OrderBy(p => p.Title, StringComparer.CurrentCultureIgnoreCase).Concat(vehicle.Parts.Select(entry => new PickedPart
            {
                Vehicle = vehicle, Entry = entry, Name = VehiclePart.Stem(entry), Title = PartNames.Friendly(VehiclePart.LabelOf(vehicle, entry).Replace(' ', '_')),
                Group = PartNames.AddOns, Detail = "Add-on part"
            })).ToList();
            PartBusy.IsActive = false;
            PartHint.Text = "";
            FilterParts();
        }
        catch (Exception ex)
        {
            if (Vehicle != vehicle) return;
            PartBusy.IsActive = false;
            PartHint.Text = ex.Message;
        }
    }

    private void FilterParts()
    {
        var text = PartSearch.Text.Trim();
        var group = PartGroup.SelectedItem as string ?? PartNames.Main;
        PartList.ItemsSource = _parts.Where(p => text.Length > 0
            ? p.Title.Contains(text, StringComparison.OrdinalIgnoreCase) || p.Name.Contains(text, StringComparison.OrdinalIgnoreCase)
            : group == p.Group || group == PartNames.Everything || (group == PartNames.Main && p.Group != PartNames.Mechanical)).ToList();
        if (_wanted != null && text.Length == 0 && ((List<PickedPart>)PartList.ItemsSource).FirstOrDefault(p => p.Name == _wanted) is { } same)
        {
            PartList.SelectedItem = same;
            PartList.ScrollIntoView(same, ScrollIntoViewAlignment.Leading);
        }
        IsPrimaryButtonEnabled = Part != null;
    }

    private void PartSearch_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FilterParts();

    private void PartGroup_SelectionChanged(object sender, SelectionChangedEventArgs e) => FilterParts();

    private void PartList_SelectionChanged(object sender, SelectionChangedEventArgs e) => IsPrimaryButtonEnabled = Part != null;

    private bool _accepted;

    private void List_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (!IsPrimaryButtonEnabled || (sender == (object)VehicleList && _withPart)) return;
        _accepted = true;
        Hide();
    }

    /// <summary>Shows the dialog; true when something was picked.</summary>
    public async Task<bool> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted;
}
