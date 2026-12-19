using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>Which car of a FiveM pack to take, and which of its liveries.</summary>
public sealed class FivemCarDialog : ContentDialog
{
    private readonly ListView _cars = new() { MaxHeight = 320, SelectionMode = ListViewSelectionMode.Single };
    private readonly ComboBox _livery = new() { Header = "Livery", HorizontalAlignment = HorizontalAlignment.Stretch };
    private bool _accepted;

    public FivemCar? Car => (_cars.SelectedItem as ListViewItem)?.Tag as FivemCar;

    /// <summary>From 1; 0 for the car's plain paint.</summary>
    public int Livery => Math.Max(0, _livery.SelectedIndex);

    public FivemCarDialog(FivemPack pack)
    {
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"];
        Title = Path.GetFileName(pack.Path);
        PrimaryButtonText = "Use this car";
        CloseButtonText = "Cancel";
        DefaultButton = ContentDialogButton.Primary;
        AutomationProperties.SetName(_cars, "Cars in the pack");
        foreach (var car in pack.Cars)
            _cars.Items.Add(new ListViewItem { Content = car.Problem == null ? car.Name : $"{car.Name}: {car.Problem}", Tag = car, IsEnabled = car.Problem == null });
        _cars.SelectionChanged += (_, _) => ShowLiveries();
        _cars.DoubleTapped += (_, _) => Accept();
        _cars.SelectedItem = _cars.Items.OfType<ListViewItem>().FirstOrDefault(i => i.IsEnabled);
        Content = new StackPanel { Spacing = 12, MinWidth = 360, Children = { _cars, _livery } };
    }

    public async Task<FivemCar?> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted ? Car : null;

    private void Accept()
    {
        if (Car == null) return;
        _accepted = true;
        Hide();
    }

    private void ShowLiveries()
    {
        IsPrimaryButtonEnabled = Car != null;
        int count = Car?.Liveries ?? 0;
        _livery.ItemsSource = new[] { "None, plain paint" }.Concat(Enumerable.Range(1, count).Select(i => $"Livery {i}")).ToList();
        _livery.SelectedIndex = 0;
        _livery.Visibility = count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

#if DEBUG
    internal void TestAnswer(int? livery)
    {
        if (livery is { } l)
        {
            _livery.SelectedIndex = l;
            Accept();
        }
        else Hide();
    }
#endif
}
