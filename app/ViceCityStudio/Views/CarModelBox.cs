using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>
/// Picks the model a vehicle tool shows of a vehicle: one of the converted cars saved on it, or the game's own
/// (<see cref="ConvertedCars"/>). It isn't there for a vehicle nothing was converted onto.
/// </summary>
public sealed class CarModelBox : UserControl
{
    private sealed record Choice(SavedPartsMod? Car)
    {
        public override string ToString() => Car == null ? "The game's own" : Car.AddOn == null ? Car.Name : $"{Car.Name} (new car: {Car.AddOn})";
    }

    private readonly ComboBox _box = new() { Header = "Model", HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly TextBlock _note = new() { TextWrapping = TextWrapping.Wrap, FontSize = 12, Opacity = 0.7 };
    private VehicleInfo? _vehicle;
    private bool _filling;

    /// <summary>The user picked another model.</summary>
    public event Action? Picked;

    public CarModelBox()
    {
        var panel = new StackPanel { Spacing = 4 };
        panel.Children.Add(_box);
        panel.Children.Add(_note);
        Content = panel;
        Visibility = Visibility.Collapsed;
        _box.SelectionChanged += (_, _) =>
        {
            if (_filling || _vehicle == null || _box.SelectedItem is not Choice c) return;
            ConvertedCars.Pick(_vehicle.Name, c.Car);
            // once the list has closed: what follows fills it again
            DispatcherQueue.TryEnqueue(() => Picked?.Invoke());
        };
    }

    /// <summary>The converted car picked, or null for the game's own model.</summary>
    public SavedPartsMod? Car => Visibility == Visibility.Visible ? (_box.SelectedItem as Choice)?.Car : null;

    /// <summary>Lists the models there are of <paramref name="vehicle"/> and returns the one to show (null: the game's own).</summary>
    public async Task<SavedPartsMod?> ShowAsync(VehicleInfo vehicle)
    {
        var cars = await ConvertedCars.OfAsync(vehicle);
        var car = ConvertedCars.Shown(vehicle.Name, cars);
        _filling = true;
        _vehicle = vehicle;
        var rows = cars.Select(c => new Choice(c)).Append(new Choice((SavedPartsMod?)null)).ToList();
        if (_box.ItemsSource is not List<Choice> had || !had.SequenceEqual(rows)) _box.ItemsSource = rows;
        _box.SelectedIndex = car == null ? rows.Count - 1 : cars.IndexOf(car);
        _box.Visibility = cars.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        _note.Text = ConvertedCars.Unsaved == vehicle.Name ? "The car you converted shows up here once it is saved in the Part Editor." : "";
        _note.Visibility = _note.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        Visibility = cars.Count > 0 || _note.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _filling = false;
        return car;
    }

#if DEBUG
    internal ComboBox TestBox => _box;

    internal string TestPick(string name)
    {
        var rows = (List<Choice>)_box.ItemsSource;
        _box.SelectedIndex = rows.FindIndex(r => (r.Car?.Name ?? "-") == name);
        return TestState();
    }

    internal string TestState() => Visibility == Visibility.Collapsed ? "no model box" : $"model box [{string.Join(", ", (List<Choice>)_box.ItemsSource)}] at {_box.SelectedItem}; {_note.Text}";
#endif
}
