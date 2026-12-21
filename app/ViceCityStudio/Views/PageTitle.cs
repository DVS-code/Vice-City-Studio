using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>A page's title with a button that opens its documentation.</summary>
public sealed class PageTitle : StackPanel
{
    private readonly TextBlock _text = new() { Style = (Style)Application.Current.Resources["PageTitleStyle"] };
    private readonly Button _help = new()
    {
        Content = new FontIcon { Glyph = "", FontSize = 15 }, Width = 32, Height = 32, Padding = new Thickness(0), CornerRadius = new CornerRadius(16),
        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), Opacity = 0.6,
        VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 5, 0, 0)
    };

    public string Text { get => _text.Text; set => _text.Text = value; }

    /// <summary>The name of the page's document in docs.</summary>
    public string Topic { get; set; } = "";

    /// <summary>Lets a page preserve transient state while its documentation is shown.</summary>
    public event RoutedEventHandler? HelpRequested;

    public PageTitle()
    {
        Orientation = Orientation.Horizontal;
        Spacing = 6;
        Children.Add(_text);
        Children.Add(_help);
        ToolTipService.SetToolTip(_help, "How it works");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_help, "Documentation");
        _help.Click += (_, e) => OpenHelp(e);
    }

    internal void OpenHelp(RoutedEventArgs e)
    {
        if (HelpRequested is { } requested) requested(this, e);
        else ShellPage.Current.Navigate(typeof(DocsPage), Topic);
    }
}
