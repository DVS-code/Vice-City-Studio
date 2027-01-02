using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text;
using System.Text.RegularExpressions;
using GTA6TechStudio.Views;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace GTA6TechStudio.Services.Neon;

/// <summary>A problem Neon is told of and can work around.</summary>
public sealed class NeonToolException(string message) : Exception(message);

/// <summary>
/// The open tab as Neon sees and uses it: its controls as a list with numbers, by which they are pressed and filled in, and pictures of it.
/// Only the tab and the windows it opens are here. Neon's own panel, and so its approvals, can't be reached.
/// </summary>
public sealed class NeonScreen
{
    private readonly Dictionary<int, WeakReference<FrameworkElement>> _known = new();
    private readonly System.Runtime.CompilerServices.ConditionalWeakTable<FrameworkElement, object> _numbers = new();
    private int _next = 1;

    private static ShellPage Shell => ShellPage.Current;

    // ---------- reading ----------

    private static IEnumerable<FrameworkElement> Roots()
    {
        // what lies on top first
        foreach (var popup in VisualTreeHelper.GetOpenPopupsForXamlRoot(Shell.XamlRoot))
            if (popup.Child is FrameworkElement child && child is not ToolTip && !NeonPanel.Owns(popup)) yield return child;
        if (Shell.TabContent is FrameworkElement page) yield return page;
    }

    private static bool Seen(FrameworkElement e) => e.Visibility == Visibility.Visible && e.ActualWidth > 0 && e.ActualHeight > 0 && e.Opacity > 0.05;

    private static IEnumerable<DependencyObject> Children(DependencyObject e)
    {
        for (int i = 0, n = VisualTreeHelper.GetChildrenCount(e); i < n; i++) yield return VisualTreeHelper.GetChild(e, i);
    }

    private int NumberOf(FrameworkElement e)
    {
        if (_numbers.TryGetValue(e, out var had)) return (int)had;
        _numbers.Add(e, _next);
        _known[_next] = new(e);
        return _next++;
    }

    /// <summary>The texts inside an element, without those of controls in it.</summary>
    private static string TextIn(DependencyObject e, int limit = 160)
    {
        var all = new StringBuilder();
        void Walk(DependencyObject d)
        {
            if (all.Length > limit || d is UIElement { Visibility: Visibility.Collapsed }) return;
            var t = d switch { TextBlock b => b.Text, RichTextBlock r => string.Join(" ", r.Blocks.OfType<Microsoft.UI.Xaml.Documents.Paragraph>().SelectMany(p => p.Inlines.OfType<Microsoft.UI.Xaml.Documents.Run>()).Select(r => r.Text)), _ => null };
            if (!string.IsNullOrWhiteSpace(t) && !IsGlyph(t)) all.Append(all.Length > 0 ? " · " : "").Append(t.Trim());
            foreach (var c in Children(d)) Walk(c);
        }
        Walk(e);
        var s = all.ToString().ReplaceLineEndings(" ");
        return s.Length > limit ? s[..limit] + "…" : s;
    }

    private static bool IsGlyph(string t) => t.All(c => c is >= '\uE000' and <= '\uF8FF' || char.IsWhiteSpace(c));

    private static string? Glyph(DependencyObject e)
    {
        if (e is FontIcon f) return f.Glyph;
        if (e is TextBlock t && t.Text.Length > 0 && IsGlyph(t.Text)) return t.Text;
        return Children(e).Select(Glyph).FirstOrDefault(g => g != null);
    }

    /// <summary>What a control is called on the screen.</summary>
    public static string NameOf(FrameworkElement e)
    {
        if (AutomationProperties.GetName(e) is { Length: > 0 } said) return said;
        var header = e switch { TextBox t => t.Header, ComboBox c => c.Header, NumberBox n => n.Header, Slider s => s.Header, ToggleSwitch w => w.Header, AutoSuggestBox a => a.Header, PasswordBox p => p.Header, _ => null };
        if (header is string { Length: > 0 } h) return h;
        if (header is DependencyObject made && TextIn(made) is { Length: > 0 } inside) return inside;
        if (e is ButtonBase or SelectorItem or TreeViewItem or Expander or MenuFlyoutItemBase or SelectorBarItem or RadioButton)
        {
            if (e is MenuFlyoutItem item) return item.Text;
            if (e is MenuFlyoutSubItem sub) return sub.Text;
            if (e is SelectorBarItem { Text.Length: > 0 } bar) return bar.Text;
            if (TextIn(e is Expander x && x.Header is DependencyObject top ? top : e) is { Length: > 0 } text) return text;
            if (e is ContentControl { Content: string { Length: > 0 } content } && !IsGlyph(content)) return content;
        }
        // an entry that is still being drawn
        if (e is SelectorItem row && ItemsControl.ItemsControlFromItemContainer(row)?.ItemFromContainer(row) is { } data and not FrameworkElement && TextOf(data) is { Length: > 0 } words) return words;
        if (ToolTipService.GetToolTip(e) is { } tip && (tip as string ?? (tip as ToolTip)?.Content as string) is { Length: > 0 } hint) return hint;
        var place = e switch { TextBox t => t.PlaceholderText, ComboBox c => c.PlaceholderText, AutoSuggestBox a => a.PlaceholderText, NumberBox n => n.PlaceholderText, _ => null };
        if (!string.IsNullOrEmpty(place)) return place;
        if (Regex.Replace(e.Name ?? "", "(Box|Button|Check|Switch|Slider|List|Grid|Text)$", "") is { Length: > 0 } coded) return Regex.Replace(coded, "(?<=[a-z])(?=[A-Z])", " ");
        return Glyph(e) is { } g ? $"(icon {(int)g[0]:X4})" : "(no name)";
    }

    /// <summary>What an entry of a list says: its text on the screen, or its own words when it isn't drawn.</summary>
    private static string TextOf(object? item)
    {
        switch (item)
        {
            case null: return "";
            case string s: return s;
            case ContentControl { Content: string c }: return c;
            case FrameworkElement e: return TextIn(e) is { Length: > 0 } t ? t : NameOf(e);
        }
        var said = item.ToString() ?? "";
        if (!item.GetType().IsGenericType && !said.Contains(" { ") && said != item.GetType().ToString()) return said;
        var words = item.GetType().GetProperties().Where(p => p.PropertyType == typeof(string) && p.GetIndexParameters().Length == 0)
            .Select(p => { try { return p.GetValue(item) as string; } catch (Exception) { return null; } }).Where(w => !string.IsNullOrEmpty(w) && !IsGlyph(w!) && w!.Length < 80 && !w.Contains('/') && !w.Contains('\\')).Distinct().Take(5);
        return string.Join(" · ", words);
    }

    private static string N(double v) => v.ToString("0.###", CultureInfo.InvariantCulture);

    /// <summary>A line for a control, or null for what isn't one.</summary>
    private string? Line(FrameworkElement e, out bool inside)
    {
        inside = false;
        string Named(string kind, string rest = "") => $"[{NumberOf(e)}] {kind} \"{NameOf(e)}\"{rest}{(e is Control { IsEnabled: false } ? " (off)" : "")}";
        switch (e)
        {
            case ToggleSwitch s: return Named("switch", s.IsOn ? " = on" : " = off");
            case RadioButton r: return Named("choice", r.IsChecked == true ? " (chosen)" : "");
            case CheckBox c: return Named("checkbox", c.IsChecked switch { true => " = on", false => " = off", _ => " = partly" });
            case ToggleButton t: return Named("toggle", t.IsChecked == true ? " = on" : " = off");
            case ButtonBase b: return Named(b is HyperlinkButton ? "link" : b is Button { Flyout: not null } or DropDownButton ? "menu button" : "button");
            case SplitButton: return Named("menu button");
            case ComboBox c:
                var options = c.Items.Select(TextOf).ToList();
                return Named("dropdown", $" = \"{TextOf(c.SelectedItem)}\"; options: {string.Join(" | ", options.Take(30))}{(options.Count > 30 ? $" | … {options.Count} in all" : "")}");
            case NumberBox n: return Named("number", $" = {(double.IsNaN(n.Value) ? "(empty)" : N(n.Value))}{(n.Minimum > double.MinValue ? $", from {N(n.Minimum)}" : "")}{(n.Maximum < double.MaxValue ? $" to {N(n.Maximum)}" : "")}");
            case AutoSuggestBox a: return Named("search box", $" = \"{a.Text}\"");
            case PasswordBox: return Named("secret box");
            case TextBox t: return Named("text box", $" = \"{(t.Text.Length > 300 ? t.Text[..300] + "…" : t.Text)}\"{(t.IsReadOnly ? " (read only)" : "")}");
            case Slider s: return Named("slider", $" = {N(s.Value)}, from {N(s.Minimum)} to {N(s.Maximum)}");
            case ProgressBar p: return p.IsIndeterminate ? "(busy)" : $"(progress {N((p.Value - p.Minimum) / Math.Max(p.Maximum - p.Minimum, 1e-9) * 100)}%)";
            case ProgressRing { IsActive: true }: return "(busy)";
            case InfoBar { IsOpen: false }: return "";
            case InfoBar i:
                inside = i.ActionButton != null || i.Content != null;
                return $"message ({i.Severity}): {i.Title} {i.Message}".TrimEnd();
            case ContentDialog d: inside = true; return $"--- window: {TextOf(d.Title)} ---";
            case MenuFlyoutItemBase m when m is not MenuFlyoutSeparator: return Named("menu item", m is ToggleMenuFlyoutItem { IsChecked: true } ? " = on" : "");
            case SelectorBarItem s: return Named("tab", s.IsSelected ? " (open)" : "");
            case TreeViewItem t: inside = false; return Named("tree item", (t.IsSelected ? " (selected)" : "") + (t.IsExpanded ? " (open)" : ""));
            case ComboBoxItem c: return Named("option", c.IsSelected ? " (selected)" : "");
            case SelectorItem s:
                // what has buttons of its own shows them too
                inside = Deep(s).Any(x => x is ButtonBase or ToggleSwitch or TextBox or ComboBox or Slider);
                return Named("item", s.IsSelected ? " (selected)" : "");
            case TreeView t: inside = true; return $"tree [{NumberOf(t)}]:";
            case ListViewBase l: inside = true; return l.Items.Count == 0 ? null : $"list [{NumberOf(l)}] of {l.Items.Count}{(l.Items.Count > 12 ? ", part of it is drawn: pick finds the others" : "")}:";
            case ListBox l: inside = true; return $"list [{NumberOf(l)}] of {l.Items.Count}:";
            case Expander x: inside = true; return Named("section", x.IsExpanded ? " (open)" : " (closed)");
            case RichTextBlock r: return TextIn(r, 4000);
            case TextBlock t: return string.IsNullOrWhiteSpace(t.Text) || IsGlyph(t.Text) ? "" : t.Text.Trim().ReplaceLineEndings(" ");
            case WinUIEditor.CodeEditorControl c: return $"(a code editor with {c.Editor.LineCount} lines: read_code reads it, edit_code writes in it)";
            case SwapChainPanel: return null;
        }
        inside = true;
        return OrbitCamera.Of(e) != null ? "(a 3D view: picture shows it, turn_view turns it, click_picture clicks in it)" : null;
    }

    private static IEnumerable<FrameworkElement> Deep(DependencyObject e)
    {
        foreach (var c in Children(e))
        {
            if (c is FrameworkElement f)
            {
                if (!Seen(f)) continue;
                yield return f;
            }
            foreach (var d in Deep(c)) yield return d;
        }
    }

    /// <summary>The open tab as text.</summary>
    /// <param name="find">only lines with this, without regard to case</param>
    public string Read(string? find = null)
    {
        var lines = _last = Lines();
        if (find is { Length: > 0 }) lines = lines.Where(l => l.Contains(find, StringComparison.OrdinalIgnoreCase) || l.StartsWith("===")).ToList();
        return Cut(lines, 350);
    }

    private List<string> _last = new();

    private static string Cut(List<string> lines, int most) => string.Join("\n", lines.Take(most)) + (lines.Count > most ? $"\n… {lines.Count - most} more lines: use read_tab with find" : "");

    /// <summary>The lines that are new since the tab was last read.</summary>
    public string Changes()
    {
        var had = _last.Select(l => l.Trim()).ToHashSet();
        _last = Lines();
        var changed = _last.Where(l => !had.Contains(l.Trim())).ToList();
        return changed.Count == 0 ? "Nothing on the screen changed." : "New on the screen:\n" + Cut(changed, 80);
    }

    private List<string> Lines()
    {
        foreach (var gone in _known.Where(k => !k.Value.TryGetTarget(out _)).Select(k => k.Key).ToList()) _known.Remove(gone);
        var lines = new List<string>();
        void Walk(DependencyObject d, int depth, bool entry = false)
        {
            // an entry's line has its texts already
            if (entry && d is (TextBlock or RichTextBlock)) return;
            entry |= d is SelectorItem;
            if (d is FrameworkElement e)
            {
                if (d is not (InfoBar or Popup) && !Seen(e)) return;
                var line = Line(e, out bool inside);
                if (line is { Length: > 0 }) { lines.Add(new string(' ', Math.Min(depth, 6)) + line); depth++; }
                if (line != null && !inside) return;
            }
            foreach (var c in Children(d)) Walk(c, depth, entry);
        }
        foreach (var root in Roots())
        {
            lines.Add(ReferenceEquals(root, Shell.TabContent) ? $"=== tab: {Shell.TabName} ===" : "=== on top of the tab ===");
            Walk(root, 0);
        }
        return lines;
    }

    /// <summary>What the tab tells right now: messages, windows on top, and whether it is busy.</summary>
    public string News()
    {
        var said = new List<string>();
        foreach (var e in Roots().SelectMany(r => Deep(r).Prepend(r)))
            if (e is InfoBar { IsOpen: true } i) said.Add($"message ({i.Severity}): {i.Title} {i.Message}".TrimEnd());
            else if (e is ContentDialog d) said.Add($"a window is open: {TextOf(d.Title)}");
        if (Busy) said.Add("the app is still busy: use wait");
        return string.Join("\n", said.Distinct());
    }

    public bool Busy => EditMod.Busy || Roots().SelectMany(Deep).Any(e => e is ProgressRing { IsActive: true } or ProgressBar { IsIndeterminate: true });

    public async Task<bool> SettleAsync(double seconds, CancellationToken stop)
    {
        await Task.Delay(350, stop);
        for (var begun = DateTime.UtcNow; Busy; await Task.Delay(200, stop))
            if ((DateTime.UtcNow - begun).TotalSeconds > seconds) return false;
        await Task.Delay(150, stop);
        return true;
    }

    /// <summary>The box that names the mod a tab saves into: most have the bar of the open mod, some a name of their own.</summary>
    public static bool NamesMod(FrameworkElement e) => e is TextBox { IsReadOnly: false } && NameOf(e) is "Mod name" or "Name";

    /// <summary>The mod that the open tab saves into.</summary>
    public static string ModHere() => Shell.TabContent is FrameworkElement page
        && Deep(page).FirstOrDefault(NamesMod) is TextBox { Text: { Length: > 0 } text } && ModInstaller.NameOf(text) is var name && ModInstaller.IsValidName(name) ? name : EditMod.Name;

    // ---------- acting ----------

    public FrameworkElement Of(int number) =>
        _known.TryGetValue(number, out var w) && w.TryGetTarget(out var e) && e.XamlRoot != null && Shown(e) ? e
            : throw new NeonToolException($"[{number}] is no longer on the screen. Use read_tab for what is there now.");

    /// <summary>Whether it lies in the tab or a window of it, as opposed to having been taken off, or being Neon's own.</summary>
    private static bool Shown(DependencyObject e)
    {
        var roots = Roots().ToHashSet<DependencyObject>();
        for (DependencyObject? at = e; at != null; at = VisualTreeHelper.GetParent(at))
        {
            if (at is UIElement { Visibility: Visibility.Collapsed }) return false;
            if (roots.Contains(at)) return true;
        }
        return false;
    }

    /// <summary>The title of the window a control is in, if it is in one.</summary>
    private static string? WindowOf(DependencyObject e)
    {
        for (DependencyObject? at = e; at != null; at = VisualTreeHelper.GetParent(at)) if (at is ContentDialog d) return TextOf(d.Title);
        return null;
    }

    /// <summary>Words that do something which can't be taken back, leaves the mod's folder or goes to others.</summary>
    private static readonly Regex Grave = new(@"\b(un)?install|\bdelete|\breplace|overwrite|\bshare\b|publish|upload|download|\bpost\b|\bsend\b|connect|\bset up\b|\brestore|\breset|\berase|\bwipe|\bclear all|\bdiscard|close anyway|without saving|\bupdate\b|\blaunch|start (the )?game|\brun\b|\bagree|\baccept|\bbuy\b",
        RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    /// <summary>What to ask the user before a control is used, or null when that isn't needed.</summary>
    public static string? MustAsk(FrameworkElement e, string? value = null)
    {
        var name = NameOf(e);
        var window = WindowOf(e);
        var where = window is { Length: > 0 } ? $"\"{window}\"" : Shell.TabName;
        // "Uninstall" alone doesn't say what
        for (DependencyObject? at = VisualTreeHelper.GetParent(e); at != null; at = VisualTreeHelper.GetParent(at))
            if (at is SelectorItem entry) { where = $"{where}, on \"{(NameOf(entry) is { Length: > 80 } all ? all[..80] + "…" : NameOf(entry))}\""; break; }
        var what = value == null ? $"Press \"{name}\" in {where}?" : $"Set \"{name}\" to \"{(value.Length > 200 ? value[..200] + "…" : value)}\" in {where}?";
        // settings, other people's code, what is installed, and the game's saves
        if (Shell.TabContent is SetupPage or PluginsPage or PluginPage || Shell.TabContent is ModManagerPage && e is (ButtonBase or ToggleSwitch or MenuFlyoutItemBase)) return what;
        if (Shell.TabContent is SaveEditorPage && value == null && Regex.IsMatch(name, "save|write|apply|copy", RegexOptions.IgnoreCase)) return what;
        if (value != null) return null;
        if (e is not (ButtonBase or SplitButton or MenuFlyoutItemBase)) return null;
        if (e is ToggleButton and not RadioButton && !Grave.IsMatch(name)) return null;
        // a plain question of the app: what it is about may be in its text only
        for (DependencyObject? at = e; at != null && window != null; at = VisualTreeHelper.GetParent(at))
            if (at is ContentDialog { Content: TextBlock or string } plain) window += " " + (plain.Content as string ?? ((TextBlock)plain.Content).Text);
        bool nameless = name.StartsWith('(');
        bool cancels = Regex.IsMatch(name, "^(cancel|close|no|keep|back)$", RegexOptions.IgnoreCase);
        return !cancels && (nameless || Grave.IsMatch(name) || window != null && Grave.IsMatch(window)) ? what : null;
    }

    private static T? Pattern<T>(FrameworkElement e, PatternInterface kind) where T : class =>
        (FrameworkElementAutomationPeer.FromElement(e) ?? FrameworkElementAutomationPeer.CreatePeerForElement(e))?.GetPattern(kind) as T;

    private static async Task ShowAsync(FrameworkElement e, CancellationToken stop)
    {
        e.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false });
        await Task.Delay(120, stop);
        Shell.Point(e);
        await Task.Delay(330, stop);
    }

    /// <summary>Presses a control, as the mouse would.</summary>
    public async Task ClickAsync(FrameworkElement e, CancellationToken stop)
    {
        if (e is Control { IsEnabled: false }) throw new NeonToolException($"\"{NameOf(e)}\" is off: something else has to be done first.");
        await ShowAsync(e, stop);
        FileWindows.NeonUntil = DateTime.UtcNow.AddSeconds(3);
        FileWindows.Missed = null;
        if (e is SelectorItem item && ItemsControl.ItemsControlFromItemContainer(item) is { } list)
        {
            ChooseItem(list, list.ItemFromContainer(item));
            return;
        }
        if (e is SelectorBarItem tab)
        {
            for (DependencyObject? at = tab; at != null; at = VisualTreeHelper.GetParent(at)) if (at is SelectorBar bar) { bar.SelectedItem = tab; return; }
        }
        if (e is Expander x) { x.IsExpanded = !x.IsExpanded; return; }
        if (e is ToggleSwitch s) { s.IsOn = !s.IsOn; return; }
        if (Pattern<IToggleProvider>(e, PatternInterface.Toggle) is { } toggle) toggle.Toggle();
        else if (Pattern<IInvokeProvider>(e, PatternInterface.Invoke) is { } press) press.Invoke();
        else if (Pattern<IExpandCollapseProvider>(e, PatternInterface.ExpandCollapse) is { } fold) { if (fold.ExpandCollapseState == ExpandCollapseState.Expanded) fold.Collapse(); else fold.Expand(); }
        else if (Pattern<ISelectionItemProvider>(e, PatternInterface.SelectionItem) is { } choose) choose.Select();
        else throw new NeonToolException($"\"{NameOf(e)}\" can't be pressed.");
    }

    private static void ChooseItem(ItemsControl list, object item)
    {
        if (list is not Selector all) throw new NeonToolException("That list can't be chosen from.");
        if (all is ListViewBase { SelectionMode: ListViewSelectionMode.Multiple or ListViewSelectionMode.Extended } many)
        {
            if (!many.SelectedItems.Remove(item)) many.SelectedItems.Add(item);
        }
        else if (all is not ListViewBase { SelectionMode: ListViewSelectionMode.None }) all.SelectedItem = item;
        if (all is ListViewBase { IsItemClickEnabled: true } clicked
            && FrameworkElementAutomationPeer.CreatePeerForElement(clicked) is ItemsControlAutomationPeer peer
            && peer.CreateItemAutomationPeer(item)?.GetPattern(PatternInterface.Invoke) is IInvokeProvider press) press.Invoke();
    }

    /// <summary>Chooses an entry of a list or dropdown by its text, also one that isn't drawn.</summary>
    public async Task<string> PickAsync(FrameworkElement e, string text, CancellationToken stop)
    {
        if (e is TreeView) throw new NeonToolException("Click the tree's items instead.");
        if (e is not ItemsControl list || e is AutoSuggestBox) throw new NeonToolException($"[{NumberOf(e)}] is no list.");
        if (e is Control { IsEnabled: false }) throw new NeonToolException("That list is off.");
        var all = list.Items.Select(i => (Item: i, Text: TextOf(list.ContainerFromItem(i) is ContentControl { ContentTemplateRoot: { } drawn } && TextIn(drawn) is { Length: > 0 } seen ? $"{seen} · {TextOf(i)}" : i))).ToList();
        var found = all.Where(i => i.Text.Split(" · ").Any(t => t.Equals(text, StringComparison.OrdinalIgnoreCase))).ToList();
        if (found.Count == 0) found = all.Where(i => i.Text.Contains(text, StringComparison.OrdinalIgnoreCase)).ToList();
        if (found.Count == 0) throw new NeonToolException($"Nothing in the list has \"{text}\". It has {all.Count}: {string.Join(" | ", all.Take(40).Select(i => i.Text))}{(all.Count > 40 ? " | …" : "")}");
        if (found.Count > 1 && found.Select(f => f.Text).Distinct().Count() > 1)
            throw new NeonToolException($"{found.Count} entries have \"{text}\": {string.Join(" | ", found.Take(25).Select(i => i.Text))}. Say which, in full.");
        await ShowAsync(e, stop);
        if (list is ListViewBase view) { view.ScrollIntoView(found[0].Item); view.UpdateLayout(); await Task.Delay(200, stop); }
        if (list.ContainerFromItem(found[0].Item) is FrameworkElement at) Shell.Point(at);
        ChooseItem(list, found[0].Item);
        return found[0].Text;
    }

    /// <summary>Fills in a control.</summary>
    public async Task SetAsync(FrameworkElement e, string value, CancellationToken stop)
    {
        if (e is Control { IsEnabled: false }) throw new NeonToolException($"\"{NameOf(e)}\" is off: something else has to be done first.");
        if (e is PasswordBox) throw new NeonToolException("Secrets are for the user to fill in.");
        if (e is ItemsControl and not AutoSuggestBox) { await PickAsync(e, value, stop); return; }
        await ShowAsync(e, stop);
        bool On() => value.Trim().ToLowerInvariant() switch { "on" or "true" or "yes" or "1" => true, "off" or "false" or "no" or "0" => false, _ => throw new NeonToolException("It takes on or off.") };
        double Number(double low, double high)
        {
            if (!double.TryParse(value.Trim().Replace(',', '.'), NumberStyles.Float, CultureInfo.InvariantCulture, out double v) || !double.IsFinite(v)) throw new NeonToolException("It takes a number.");
            return v >= low && v <= high ? v : throw new NeonToolException($"It takes {N(low)} to {N(high)}.");
        }
        switch (e)
        {
            case ToggleSwitch s: s.IsOn = On(); break;
            case ToggleButton t: if (t.IsChecked != On()) await ClickAsync(t, stop); break;
            case NumberBox n: n.Value = Number(n.Minimum, n.Maximum); break;
            case Slider s: s.Value = Number(s.Minimum, s.Maximum); break;
            case AutoSuggestBox a:
                // typed, as the pages tell typing from their own changes
                if (Deep(a).OfType<TextBox>().FirstOrDefault() is { } inner) { inner.Focus(FocusState.Programmatic); inner.Text = value; }
                else a.Text = value;
                await Task.Delay(500, stop);
                if (Pattern<IInvokeProvider>(a, PatternInterface.Invoke) is { } ask) ask.Invoke();
                break;
            case TextBox { IsReadOnly: false } t:
                t.Focus(FocusState.Programmatic);
                t.Text = value;
                await Task.Delay(60, stop);
                // many boxes take their text when they are left
                NeonPanel.Current?.Refocus();
                // a window on top keeps the focus to itself
                if (t.FocusState != FocusState.Unfocused && Roots().FirstOrDefault(r => Deep(r).Contains(t)) is { } around)
                    Microsoft.UI.Xaml.Input.FocusManager.TryMoveFocus(Microsoft.UI.Xaml.Input.FocusNavigationDirection.Next, new Microsoft.UI.Xaml.Input.FindNextElementOptions { SearchRoot = around });
                break;
            default: throw new NeonToolException($"\"{NameOf(e)}\" can't be filled in.");
        }
    }

    // ---------- code ----------

    private static WinUIEditor.Editor Code() => Roots().SelectMany(Deep).OfType<WinUIEditor.CodeEditorControl>().FirstOrDefault()?.Editor
        ?? throw new NeonToolException("There is no code editor on the open tab. Scripts has one once a script is open, File Editor once a data file is.");

    /// <summary>Lines of the open code with their numbers.</summary>
    public static string ReadCode(int from, string? find)
    {
        var e = Code();
        var lines = e.GetText(e.Length).ReplaceLineEndings("\n").Split('\n');
        var shown = Enumerable.Range(0, lines.Length).Where(i => i + 1 >= from && (find is not { Length: > 0 } || lines[i].Contains(find, StringComparison.OrdinalIgnoreCase)));
        var said = new StringBuilder();
        int n = 0;
        foreach (int i in shown)
        {
            if (++n > 400 || said.Length > 24_000) { said.Append($"… more from line {i + 1} on"); break; }
            said.Append(i + 1).Append("| ").Append(lines[i].Length > 1000 ? lines[i][..1000] + "…" : lines[i]).Append('\n');
        }
        return said.Length == 0 ? $"Nothing there; the code has {lines.Length} lines." : said.ToString();
    }

    /// <summary>Puts text in the place of other text in the open code, or of all of it; the code after that.</summary>
    public static string EditCode(string old, string now)
    {
        var e = Code();
        if (e.ReadOnly) throw new NeonToolException("This code can only be read.");
        var text = e.GetText(e.Length);
        var ending = text.Contains("\r\n") ? "\r\n" : "\n";
        (old, now) = (old.ReplaceLineEndings(ending), now.ReplaceLineEndings(ending));
        int at = 0, length = text.Length;
        if (old.Length > 0)
        {
            at = text.IndexOf(old, StringComparison.Ordinal);
            if (at < 0) throw new NeonToolException("The old text isn't in the code. Copy it exactly from read_code, without the line numbers.");
            if (text.IndexOf(old, at + 1, StringComparison.Ordinal) >= 0) throw new NeonToolException("The old text is there more than once. Take more of the lines around it.");
            length = old.Length;
        }
        long start = Encoding.UTF8.GetByteCount(text.AsSpan(0, at));
        e.SetTargetRange(start, start + Encoding.UTF8.GetByteCount(text.AsSpan(at, length)));
        e.ReplaceTarget(Encoding.UTF8.GetByteCount(now), now);
        e.GotoPos(start);
        e.ScrollCaret();
        return text[..at] + now + text[(at + length)..];
    }

    // ---------- pictures ----------

    [DllImport("user32.dll")] private static extern bool PrintWindow(IntPtr window, IntPtr to, uint flags);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out Edges r);
    [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr window, ref Spot p);
    [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleBitmap(IntPtr dc, int w, int h);
    [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr what);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr what);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern int GetDIBits(IntPtr dc, IntPtr bitmap, uint start, uint lines, byte[] bits, ref Header h, uint usage);
    private struct Edges { public int Left, Top, Right, Bottom; }
    private struct Spot { public int X, Y; }
    private struct Header { public uint Size; public int Width, Height; public ushort Planes, Bits; public uint Compression, ImageSize; public int X, Y; public uint Used, Important; }

    /// <summary>The tab's place in the window and how much smaller the last picture was: to turn a place in the picture into one on the screen.</summary>
    private (Rect Tab, double Scale)? _picture;

    /// <summary>A JPEG of the open tab with what lies on top of it, 3D views included. Neon's own panel is cut off.</summary>
    public async Task<byte[]> PictureAsync()
    {
        var window = App.MainWindowHandle;
        GetWindowRect(window, out var r);
        int w = r.Right - r.Left, h = r.Bottom - r.Top;
        if (w < 50 || h < 50) throw new NeonToolException("The window is minimized, so there is no picture.");
        var corner = new Spot();
        ClientToScreen(window, ref corner);
        var pixels = new byte[w * h * 4];
        IntPtr screen = GetDC(IntPtr.Zero), dc = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, w, h), old = SelectObject(dc, bitmap);
        try
        {
            // 2: what the graphics card draws, too
            if (!PrintWindow(window, dc, 2)) throw new NeonToolException("No picture could be taken.");
            SelectObject(dc, old);
            var header = new Header { Size = 40, Width = w, Height = -h, Planes = 1, Bits = 32 };
            GetDIBits(dc, bitmap, 0, (uint)h, pixels, ref header, 0);
        }
        finally
        {
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(IntPtr.Zero, screen);
        }
        var frame = Shell.TabFrame;
        var tab = frame.TransformToVisual(null).TransformBounds(new Rect(0, 0, frame.ActualWidth, frame.ActualHeight));
        double dots = Shell.XamlRoot.RasterizationScale;
        uint left = (uint)Math.Clamp(corner.X - r.Left + tab.X * dots, 0, w - 2), top = (uint)Math.Clamp(corner.Y - r.Top + tab.Y * dots, 0, h - 2);
        uint wide = (uint)Math.Clamp(tab.Width * dots, 1, w - left), high = (uint)Math.Clamp(tab.Height * dots, 1, h - top);
        var cut = new byte[wide * high * 4];
        for (int y = 0; y < high; y++) System.Buffer.BlockCopy(pixels, (int)(((top + y) * w + left) * 4), cut, (int)(y * wide * 4), (int)wide * 4);
        double smaller = Math.Min(1, 1280.0 / Math.Max(wide, high));
        using var memory = new InMemoryRandomAccessStream();
        var jpeg = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, memory);
        jpeg.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, wide, high, 96, 96, cut);
        jpeg.BitmapTransform.ScaledWidth = (uint)Math.Max(1, wide * smaller);
        jpeg.BitmapTransform.ScaledHeight = (uint)Math.Max(1, high * smaller);
        jpeg.BitmapTransform.InterpolationMode = BitmapInterpolationMode.Fant;
        await jpeg.FlushAsync();
        _picture = (tab, dots * smaller);
        var bytes = new byte[memory.Size];
        memory.Seek(0);
        await memory.AsStreamForRead().ReadExactlyAsync(bytes);
        return bytes;
    }

    /// <summary>What lies at a place of the last picture: a 3D view with the place in it, or a control.</summary>
    public (OrbitCamera? View, Vector2 At, FrameworkElement? Control) At(double x, double y)
    {
        if (_picture is not { } p) throw new NeonToolException("Take a picture first.");
        var place = new Point(p.Tab.X + x / p.Scale, p.Tab.Y + y / p.Scale);
        if (!p.Tab.Contains(place)) throw new NeonToolException("That is outside the picture.");
        foreach (var root in Roots())
            foreach (var hit in VisualTreeHelper.FindElementsInHostCoordinates(place, root))
                for (DependencyObject? at = hit; at != null; at = ReferenceEquals(at, root) ? null : VisualTreeHelper.GetParent(at))
                {
                    if (at is not FrameworkElement e) continue;
                    if (OrbitCamera.Of(e) is { } view)
                    {
                        var inside = e.TransformToVisual(null).Inverse.TransformPoint(place);
                        return (view, new((float)inside.X, (float)inside.Y), null);
                    }
                    if (e is ButtonBase or SelectorItem or ToggleSwitch or MenuFlyoutItemBase or TreeViewItem or SelectorBarItem or TextBox or ComboBox or Slider) return (null, default, e);
                }
        throw new NeonToolException("There is nothing to click there.");
    }

    /// <summary>The 3D view of the tab.</summary>
    public static OrbitCamera View() => Roots().SelectMany(Deep).Select(OrbitCamera.Of).FirstOrDefault(v => v != null) ?? throw new NeonToolException("This tab shows no 3D view now.");
}
