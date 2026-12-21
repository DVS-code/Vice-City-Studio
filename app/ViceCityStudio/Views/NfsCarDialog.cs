using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>Which car of a Need for Speed pack to take.</summary>
public sealed class NfsCarDialog : ContentDialog
{
    private static string _lastSearch = "";

    private readonly List<NfsCar> _all;
    private readonly AutoSuggestBox _search = new() { PlaceholderText = "Search cars", QueryIcon = new SymbolIcon(Symbol.Find) };
    private readonly ListView _cars = new() { Height = 380, SelectionMode = ListViewSelectionMode.Single, DisplayMemberPath = nameof(NfsCar.Title) };
    private readonly TextBlock _count = new() { Style = (Style)Application.Current.Resources["MutedTextStyle"] };
    private bool _accepted;

    public NfsCar? Car => _cars.SelectedItem as NfsCar;

    public NfsCarDialog(string pack, List<NfsCar> cars)
    {
        _all = cars;
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"];
        Title = Path.GetFileName(pack);
        PrimaryButtonText = "Use this car";
        CloseButtonText = "Cancel";
        DefaultButton = ContentDialogButton.Primary;
        AutomationProperties.SetName(_cars, "Cars in the pack");
        AutomationProperties.SetName(_search, "Search cars");
        _search.Text = _lastSearch;
        _search.TextChanged += (_, _) => { _lastSearch = _search.Text; Filter(); };
        _cars.SelectionChanged += (_, _) => IsPrimaryButtonEnabled = Car != null;
        _cars.DoubleTapped += (_, _) => Accept();
        Filter();
        Content = new StackPanel { Spacing = 8, MinWidth = 400, Children = { _search, _cars, _count } };
    }

    public async Task<NfsCar?> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted ? Car : null;

    private void Filter()
    {
        var words = _search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var chosen = Car;
        var found = _all.Where(c => words.All(w => c.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || c.Name.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
        _cars.ItemsSource = found;
        _cars.SelectedItem = chosen != null && found.Contains(chosen) ? chosen : found.Count == 1 ? found[0] : null;
        IsPrimaryButtonEnabled = Car != null;
        _count.Text = found.Count == 0 ? "No car is called that" : found.Count == 1 ? "1 car" : $"{found.Count} cars";
    }

    private void Accept()
    {
        if (Car == null) return;
        _accepted = true;
        Hide();
    }

#if DEBUG
    internal async Task<string> TestSearch(string text)
    {
        _search.Text = text;
        await Task.Delay(300);
        return $"{_count.Text}, chosen {Car?.Title ?? "none"}";
    }

    internal void TestAnswer(bool take)
    {
        if (take) Accept();
        else Hide();
    }
#endif
}
