using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>Picks one of the mods saved in the Part Editor: the newest first, each with what it is and when it was saved.</summary>
internal static class SavedPartsModDialog
{
    public static async Task<SavedPartsMod?> PickAsync(XamlRoot root, string title, IReadOnlyList<SavedPartsMod> mods, string open = "Open")
    {
        var list = new ListView { SelectionMode = ListViewSelectionMode.Single, MaxHeight = 420, MinWidth = 420 };
        foreach (var m in mods) list.Items.Add(Row(m));
        list.SelectedIndex = 0;
        var dialog = new ContentDialog
        {
            XamlRoot = root, Title = title, Content = list, PrimaryButtonText = open, CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary
        };
        list.DoubleTapped += (_, _) => { list.Tag = "open"; dialog.Hide(); };
        var result = await dialog.ShowAsync();
        return (result == ContentDialogResult.Primary || list.Tag as string == "open") && list.SelectedIndex >= 0 ? mods[list.SelectedIndex] : null;
    }

    /// <summary>A row of a list of saved mods.</summary>
    public static ListViewItem Row(SavedPartsMod m)
    {
        var text = new StackPanel { Padding = new Thickness(0, 4, 0, 4) };
        text.Children.Add(new TextBlock { Text = m.Name, TextTrimming = TextTrimming.CharacterEllipsis });
        text.Children.Add(new TextBlock { Text = m.Detail, FontSize = 12, Opacity = 0.6, TextTrimming = TextTrimming.CharacterEllipsis });
        var item = new ListViewItem { Content = text, Tag = m };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(item, m.Name);
        ToolTipService.SetToolTip(item, m.Folder);
        return item;
    }
}
