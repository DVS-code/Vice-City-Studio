using GTA6TechStudio.Services;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using Rectangle = Microsoft.UI.Xaml.Shapes.Rectangle;
using Windows.Foundation;
using Windows.System;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>Edits the game's menus and HUD on a picture of the screen: words, pictures, colours, places and sizes.</summary>
public sealed partial class MenuEditorPage : Page
{
    private List<MenuFileRow> _menus = new();
    private MenuDocument? _doc;
    private MenuTheme? _theme;
    private MenuRenderer? _drawn;
    private MenuNode? _node;
    private int _round;
    private bool _filling;
    private readonly DispatcherTimer _later = new() { Interval = TimeSpan.FromMilliseconds(200) };

    // a drag on the screen
    private enum Grip { None, Move, Pan, Size }
    private Grip _grip;
    private (int X, int Y) _edge;
    private Point _from;
    private Rect _was;
    private double _wasSize;
    private bool _moved;
    private readonly Rectangle[] _handles = new Rectangle[8];
    private static readonly (int X, int Y)[] Edges = { (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0) };

    // what the elements' tree shows of one
    private static MenuDocument? _open;
    public static string NodeTitle(object o)
    {
        var n = (MenuNode)o;
        var words = !n.IsText || n.IsLive ? null : n.String("Text") is { Length: > 0 } label ? _open?.WordsOf(label) : n.String("RawText");
        words = words?.ReplaceLineEndings(" ").Trim();
        return string.IsNullOrEmpty(words) ? n.Title : words.Length > 40 ? words[..40] + "…" : words;
    }
    public static string NodeGlyph(object o) => ((MenuNode)o).Glyph;
    public static double NodeOpacity(object o) => ((MenuNode)o).Visible ? 1 : 0.5;

    public MenuEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
        _later.Tick += (_, _) => { _later.Stop(); Redraw(); };
        for (int i = 0; i < 8; i++)
        {
            _handles[i] = new Rectangle { Fill = new SolidColorBrush(Microsoft.UI.Colors.White), Stroke = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"], Visibility = Visibility.Collapsed };
            Overlay.Children.Add(_handles[i]);
        }
        Overlay.AddHandler(KeyDownEvent, new KeyEventHandler(Overlay_KeyDown), true);
        Overlay.IsTabStop = true;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_node != null && ActKind == "lua") FillPane(); // back from the scripts
        if (_menus.Count > 0) return;
        if (!App.Settings.GameFolderValid) { MenusBusy.IsActive = false; EmptyText.Text = "Set up the game first"; return; }
        try
        {
            _menus = await MenuFiles.AllAsync();
            ListMenus();
        }
        catch (Exception ex)
        {
            App.Log($"menus: {ex}");
            EmptyText.Text = ex.Message;
        }
        MenusBusy.IsActive = false;
    }

    // ---- the menus ----

    private void ListMenus()
    {
        var words = MenuSearch.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var rows = _menus.Where(m => words.All(w => (m.Group + " " + m.Title + " " + m.Detail).Contains(w, StringComparison.OrdinalIgnoreCase)));
        MenuList.ItemsSource = new CollectionViewSource { IsSourceGrouped = true, Source = rows.GroupBy(m => m.Group).ToList() }.View;
    }

    private void MenuSearch_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => ListMenus();

    private async void MenuList_ItemClick(object sender, ItemClickEventArgs e) => await OpenAsync(((MenuFileRow)e.ClickedItem).Entry);

    private void Menus_Click(object sender, RoutedEventArgs e) => ShowTree(false);

    private void ShowTree(bool tree)
    {
        MenusPane.Visibility = tree ? Visibility.Collapsed : Visibility.Visible;
        TreePane.Visibility = tree ? Visibility.Visible : Visibility.Collapsed;
    }

    public async Task OpenAsync(string entry)
    {
        if (_doc?.File.Entry == entry) { ShowTree(true); return; }
        if (_doc?.Changed == true && !await App.ConfirmAsync("Leave this menu?", "Its unsaved changes are lost.", "Leave")) return;
        MenuBusy.IsActive = true;
        EmptyText.Visibility = Visibility.Collapsed;
        try
        {
            _theme = await MenuTheme.LoadAsync();
            _doc = await MenuDocument.OpenAsync(entry);
            _links = await MenuButtons.LinksAsync(_menus.FirstOrDefault(m => m.Entry == entry), _doc);
            _node = null;
            MenuName.Text = _menus.FirstOrDefault(m => m.Entry == entry) is { } m ? $"{m.Group} · {m.Title}" : _doc.File.Name;
            Scroller.Visibility = Visibility.Visible;
            AddButton.IsEnabled = HiddenButton.IsEnabled = FitButton.IsEnabled = XmlButton.IsEnabled = true;
            HiddenButton.IsChecked = false;
            LayerBox.ItemsSource = null;
            FillTree();
            ShowTree(true);
            Redraw();
            // some menus hide everything until the game fills them
            if (!_drawn!.Drawn.Keys.Any(n => !n.IsContainer)) { HiddenButton.IsChecked = true; Redraw(); }
            Select(null);
            Fit();
        }
        catch (Exception ex)
        {
            App.Log($"menu {entry}: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Can't open this menu", ex.Message);
        }
        MenuBusy.IsActive = false;
    }

    /// <summary>Reads the open menu again, from another mod.</summary>
    private async Task ReloadAsync()
    {
        if (_doc == null) return;
        var entry = _doc.File.Entry;
        bool tree = TreePane.Visibility == Visibility.Visible;
        _doc = null;
        await OpenAsync(entry);
        ShowTree(tree && _doc != null);
    }

    private void FillTree()
    {
        _open = _doc;
        Tree.RootNodes.Clear();
        TreeViewNode Make(MenuNode n, int depth)
        {
            var t = new TreeViewNode { Content = n, IsExpanded = depth < 4 };
            foreach (var c in n.Children) t.Children.Add(Make(c, depth + 1));
            return t;
        }
        Tree.RootNodes.Add(Make(_doc!.Root, 0));

        // the first of the screens that take turns is shown, until another is picked
        var layers = _doc.Layers;
        int at = LayerBox.Items.Count == layers.Count + 1 ? LayerBox.SelectedIndex : 1;
        _filling = true;
        LayerBox.ItemsSource = layers.Count == 0 ? null : layers.Select(l => l.Title).Prepend("All at once").ToList();
        LayerBox.SelectedIndex = layers.Count == 0 ? -1 : at;
        LayerBox.Visibility = If(layers.Count > 0);
        _filling = false;
    }

    private void LayerBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || _doc == null) return;
        _node = null;
        Redraw();
        Select(null);
    }

    private TreeViewNode? InTree(MenuNode n)
    {
        TreeViewNode? Look(IList<TreeViewNode> list)
        {
            foreach (var t in list)
            {
                if (t.Content == n) return t;
                if (Look(t.Children) is { } found) return found;
            }
            return null;
        }
        return Look(Tree.RootNodes);
    }

    private void Tree_SelectionChanged(TreeView sender, TreeViewSelectionChangedEventArgs args)
    {
        if (!_filling && Tree.SelectedNode?.Content is MenuNode n && n != _node) Select(n);
    }

    // ---- drawing ----

    private void Redraw()
    {
        if (_doc == null || _theme == null) return;
        _later.Stop();
        var layers = LayerBox.SelectedIndex > 0 ? _doc.Layers : null;
        _drawn = new MenuRenderer(_doc, _theme, HiddenButton.IsChecked == true, _node, layers, layers?.ElementAtOrDefault(LayerBox.SelectedIndex - 1));
        Host.Children.Clear();
        try
        {
            Host.Children.Add(_drawn.Draw());
            Screen.UpdateLayout();
        }
        catch (Exception ex)
        {
            App.Log($"draw {_doc.File.Entry}: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Can't draw this menu", ex.Message);
        }
        int round = ++_round;
        _ = PicturesAsync(_drawn, round);
        ShowSelection();
        UpdateButtons();
    }

    private async Task PicturesAsync(MenuRenderer drawn, int round)
    {
        await drawn.LoadPicturesAsync(() => round == _round);
        if (round != _round) return;
        Screen.UpdateLayout();
        ShowSelection();
    }

    private void UpdateButtons()
    {
        UndoButton.IsEnabled = _doc?.CanUndo == true;
        RedoButton.IsEnabled = _doc?.CanRedo == true;
        Mod.Unsaved = _doc?.Changed == true;
    }

    private Rect? BoxOf(MenuNode? n)
    {
        if (n == null || _drawn?.Drawn.TryGetValue(n, out var e) != true || e!.ActualWidth <= 0) return null;
        try { return e.TransformToVisual(Screen).TransformBounds(new Rect(0, 0, e.ActualWidth, e.ActualHeight)); }
        catch (Exception) { return null; }
    }

    private static void Put(Rectangle r, Rect b)
    {
        Canvas.SetLeft(r, b.X);
        Canvas.SetTop(r, b.Y);
        r.Width = Math.Max(1, b.Width);
        r.Height = Math.Max(1, b.Height);
        r.Visibility = Visibility.Visible;
    }

    private void ShowSelection()
    {
        double px = 1 / Math.Max(0.05, Scroller.ZoomFactor);
        SelectBox.StrokeThickness = 2 * px;
        HoverBox.StrokeThickness = px;
        if (BoxOf(_node) is not { } b)
        {
            SelectBox.Visibility = Visibility.Collapsed;
            foreach (var h in _handles) h.Visibility = Visibility.Collapsed;
            return;
        }
        Put(SelectBox, b);
        double s = (b.Width * b.Height < 900 * px * px ? 5 : 8) * px;
        for (int i = 0; i < 8; i++)
        {
            var (x, y) = Edges[i];
            // a small element has handles at its corners only
            if (_node!.IsText && (x == 0 || y == 0) || (x == 0 && b.Width < 5 * s) || (y == 0 && b.Height < 5 * s)) { _handles[i].Visibility = Visibility.Collapsed; continue; }
            _handles[i].StrokeThickness = px;
            Put(_handles[i], new Rect(b.X + b.Width * (x + 1) / 2 - s / 2, b.Y + b.Height * (y + 1) / 2 - s / 2, s, s));
        }
        if (_grip == Grip.None || _moved) FillPlace(b);
    }

    private void Fit()
    {
        Screen.UpdateLayout();
        double w = Scroller.ActualWidth - 24, h = Scroller.ActualHeight - 24;
        if (w <= 0 || h <= 0) return;
        Scroller.ChangeView(0, 0, (float)Math.Min(w / MenuRenderer.ScreenWidth, h / MenuRenderer.ScreenHeight), true);
    }

    private void Fit_Click(object sender, RoutedEventArgs e) => Fit();
    private void Scroller_SizeChanged(object sender, SizeChangedEventArgs e) => Fit();
    private void Scroller_ViewChanged(object sender, ScrollViewerViewChangedEventArgs e) => ShowSelection();
    private void Hidden_Click(object sender, RoutedEventArgs e) => Redraw();

    private void Xml_Click(object sender, RoutedEventArgs e)
    {
        if (_doc != null) FileEditorPage.Open(_doc.File.Entry);
    }

    // ---- selecting ----

    /// <summary>The element drawn at a point: the topmost one that isn't a background, else the background.</summary>
    private MenuNode? At(Point p)
    {
        if (_doc == null) return null;
        MenuNode? back = null;
        foreach (var n in _doc.Nodes.AsEnumerable().Reverse())
        {
            if (n.IsContainer || BoxOf(n) is not { } b || !b.Contains(p)) continue;
            if (b.Width * b.Height < MenuRenderer.ScreenWidth * MenuRenderer.ScreenHeight * 0.25) return n;
            back ??= n;
        }
        return back;
    }

    private void Select(MenuNode? n)
    {
        if (LayerBox.SelectedIndex > 0)
        {
            var layers = _doc!.Layers;
            for (var x = n; x != null; x = x.Parent)
                if (layers.IndexOf(x) is >= 0 and var at && at != LayerBox.SelectedIndex - 1) { _filling = true; LayerBox.SelectedIndex = at + 1; _filling = false; }
        }
        bool hiddenNow = n != null && _drawn?.Drawn.ContainsKey(n) != true;
        bool hiddenBefore = _node != null && HiddenButton.IsChecked != true && Hides(_node);
        _node = n;
        _doc?.Seal();
        _filling = true;
        try
        {
            if (n != null && InTree(n) is { } t)
            {
                for (var p = t.Parent; p != null; p = p.Parent) p.IsExpanded = true;
                Tree.SelectedNode = t;
                DispatcherQueue.TryEnqueue(() => (Tree.ContainerFromNode(t) as TreeViewItem)?.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false }));
            }
            else Tree.SelectedNode = null;
        }
        finally { _filling = false; }
        // a hidden element is drawn as long as it is selected
        if (hiddenNow || hiddenBefore) Redraw();
        else ShowSelection();
        FillPane();
    }

    private static bool Hides(MenuNode n)
    {
        for (MenuNode? x = n; x != null; x = x.Parent)
            if (!x.Visible || x.Alpha == 0) return true;
        return false;
    }

    // ---- the pointer ----

    private void Overlay_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var at = e.GetCurrentPoint(Overlay);
        Overlay.Focus(FocusState.Pointer);
        if (at.Properties.IsMiddleButtonPressed || at.Properties.IsRightButtonPressed)
        {
            _grip = Grip.Pan;
            _from = e.GetCurrentPoint(Scroller).Position;
            _was = new Rect(Scroller.HorizontalOffset, Scroller.VerticalOffset, 0, 0);
            Overlay.CapturePointer(e.Pointer);
            return;
        }
        if (!at.Properties.IsLeftButtonPressed) return;
        e.Handled = true;
        if (Press(at.Position, e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control))) Overlay.CapturePointer(e.Pointer);
    }

    /// <summary>Takes hold of a handle or an element at a point. False when there is nothing.</summary>
    private bool Press(Point p, bool through)
    {
        _from = p;
        _moved = false;
        double near = 10 / Math.Max(0.05, Scroller.ZoomFactor);
        if (BoxOf(_node) is { } b)
        {
            near = Math.Min(near, Math.Min(b.Width, b.Height) / 4);
            for (int i = 0; i < 8; i++)
            {
                var (x, y) = Edges[i];
                if (_handles[i].Visibility == Visibility.Collapsed) continue;
                if (Math.Abs(b.X + b.Width * (x + 1) / 2 - p.X) > near || Math.Abs(b.Y + b.Height * (y + 1) / 2 - p.Y) > near) continue;
                _grip = Grip.Size;
                _edge = (x, y);
                _was = b;
                return true;
            }
            // Ctrl moves the selected one, whatever lies over it
            if (through && b.Contains(p)) { _grip = Grip.Move; _was = b; return true; }
        }
        // a group stays selected when it is dragged by something in it
        var hit = At(p);
        bool within = false;
        for (var x = hit; x != null; x = x.Parent) within |= x == _node;
        if (!within || _node?.IsContainer != true) Select(hit);
        else if (hit != null && _node.Parent == null) Select(hit);
        if (_node == null || BoxOf(_node) is not { } box) return false;
        _grip = Grip.Move;
        _was = box;
        return true;
    }

    private void Overlay_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_grip == Grip.Pan)
        {
            var q = e.GetCurrentPoint(Scroller).Position;
            Scroller.ChangeView(_was.X - (q.X - _from.X), _was.Y - (q.Y - _from.Y), null, true);
            return;
        }
        var p = e.GetCurrentPoint(Overlay).Position;
        if (_grip == Grip.None)
        {
            if (At(p) is { } n && n != _node && BoxOf(n) is { } b) Put(HoverBox, b);
            else HoverBox.Visibility = Visibility.Collapsed;
            return;
        }
        DragTo(p, e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift));
    }

    /// <param name="straight">keeps to one direction, or the proportions</param>
    private void DragTo(Point p, bool straight)
    {
        double dx = p.X - _from.X, dy = p.Y - _from.Y;
        if (!_moved && Math.Abs(dx) + Math.Abs(dy) < 4 / Math.Max(0.05, Scroller.ZoomFactor)) return;
        if (_node == null || _doc == null) return;
        if (!_moved) { _wasSize = TextSize(_node); _doc.Seal(); _doc.Begin("drag"); HoverBox.Visibility = Visibility.Collapsed; }
        _moved = true;
        if (_grip == Grip.Move)
        {
            if (straight) { if (Math.Abs(dx) > Math.Abs(dy)) dy = 0; else dx = 0; }
            BringTo(new Rect(_was.X + dx, _was.Y + dy, _was.Width, _was.Height), false);
        }
        else
        {
            double w = Math.Max(4, _was.Width + dx * _edge.X), h = Math.Max(4, _was.Height + dy * _edge.Y);
            // a picture keeps its proportions, unless Shift is held
            if (straight != _node.IsPicture && _edge is not (0, _) and not (_, 0)) h = w * _was.Height / Math.Max(1, _was.Width);
            if (_node.IsText)
            {
                // words are sized by their letters
                var size = Math.Clamp(Math.Round(_wasSize * Math.Max(h / _was.Height, w / _was.Width)), 8, 600);
                MenuDocument.SetNumber(_node, "PointSize", (int)size);
                if (_drawn?.Drawn.GetValueOrDefault(_node) is TextBlock t) t.FontSize = size;
                Screen.UpdateLayout();
                if (BoxOf(_node) is { } b) BringTo(new Rect(_edge.X < 0 ? _was.Right - b.Width : _was.X, _edge.Y < 0 ? _was.Bottom - b.Height : _was.Y, b.Width, b.Height), false);
            }
            else BringTo(new Rect(_edge.X < 0 ? _was.Right - w : _was.X, _edge.Y < 0 ? _was.Bottom - h : _was.Y, w, h), true);
        }
        ShowSelection();
    }

    /// <summary>Changes the selected element's layout so that it lies in a box of the screen.</summary>
    private void BringTo(Rect want, bool size)
    {
        if (_node is not { } n || _drawn?.Drawn.TryGetValue(n, out var e) != true || BoxOf(n) is not { } now) return;
        var style = n.String("Style") is { } s ? _theme!.StyleOf(s) : null;
        var slot = _drawn.Slots[n];
        // an element in a view box is drawn at another scale than its layout has
        double sx = now.Width / e!.ActualWidth, sy = now.Height / e.ActualHeight;
        if (size)
        {
            if (Math.Abs(want.Width - now.Width) > 0.01) MenuDocument.SetLayout(n, "width", (float)Math.Round(want.Width / sx, 1));
            if (Math.Abs(want.Height - now.Height) > 0.01) MenuDocument.SetLayout(n, "height", (float)Math.Round(want.Height / sy, 1));
            // the game fits a picture into its box; one of other proportions fills it only when it says so
            if (n.IsPicture && Math.Abs(want.Width / want.Height - now.Width / now.Height) > 0.005 * want.Width / want.Height) MenuDocument.SetStretch(n, "FILL");
            MenuRenderer.Place(n, style, slot);
            Screen.UpdateLayout();
            // the game makes an element as small as the space between its margins: the margins make room for it
            if (slot.Missing is { Width: > 0 } or { Height: > 0 })
            {
                MenuDocument.MakeRoom(n, style?.Layout, (float)slot.Missing.Width, (float)slot.Missing.Height);
                MenuRenderer.Place(n, style, slot);
                Screen.UpdateLayout();
            }
            now = BoxOf(n) ?? now;
        }
        MenuDocument.Move(n, style?.Layout, (float)Math.Round((want.X - now.X) / sx, 1), (float)Math.Round((want.Y - now.Y) / sy, 1));
        MenuRenderer.Place(n, style, slot);
        Screen.UpdateLayout();
    }

    private void Overlay_PointerReleased(object sender, PointerRoutedEventArgs e) => Release(e.Pointer);
    private void Overlay_PointerCaptureLost(object sender, PointerRoutedEventArgs e) => Release(null);

    private void Release(Pointer? pointer)
    {
        if (_grip == Grip.None) return;
        bool moved = _moved && _grip != Grip.Pan;
        _grip = Grip.None;
        _moved = false;
        if (pointer != null) Overlay.ReleasePointerCapture(pointer);
        if (!moved) return;
        _doc!.Seal();
        Redraw();
        FillPane();
    }

    private void Overlay_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_node == null || _doc == null) return;
        int step = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down) ? 20 : 2;
        var (dx, dy) = e.Key switch { VirtualKey.Left => (-step, 0), VirtualKey.Right => (step, 0), VirtualKey.Up => (0, -step), VirtualKey.Down => (0, step), _ => (0, 0) };
        if (e.Key == VirtualKey.Delete) Remove_Click(this, e);
        else if (e.Key == VirtualKey.Escape) Select(_node.Parent);
        else if ((dx, dy) != (0, 0) && BoxOf(_node) is { } b)
        {
            _doc.Begin("nudge");
            BringTo(new Rect(b.X + dx, b.Y + dy, b.Width, b.Height), false);
            ShowSelection();
            UpdateButtons();
        }
        else return;
        e.Handled = true;
    }

    // ---- the selected element's values ----

    private void FillPlace(Rect b)
    {
        _filling = true;
        XBox.Value = Math.Round(b.X);
        YBox.Value = Math.Round(b.Y);
        WBox.Value = Math.Round(b.Width);
        HBox.Value = Math.Round(b.Height);
        _filling = false;
    }

    private static Visibility If(bool yes) => yes ? Visibility.Visible : Visibility.Collapsed;

    private void FillPane()
    {
        var n = _node;
        EditPane.Visibility = If(n != null);
        NoneText.Visibility = If(n == null && _doc != null);
        if (n == null || _doc == null) return;
        _filling = true;
        NodeName.Text = n.Title;
        NodeKind.Text = n.TypeName + (n.IsLive ? " · filled in by the game" : "");
        WordsBox.Visibility = If(n.IsText && !n.IsLive);
        if (n.IsText) WordsBox.Text = (n.String("Text") is { Length: > 0 } label ? _doc.WordsOf(label) ?? label : n.String("RawText") ?? "").ReplaceLineEndings("\r");
        PicturePane.Visibility = If(n.IsPicture);
        if (n.IsPicture)
        {
            TextureBox.Text = MenuDocument.TextureOf(n) ?? "";
            ReplaceButton.IsEnabled = TextureBox.Text.Length > 0;
            _ = ThumbAsync(n);
        }
        FillAct(n);
        SizeBox.Visibility = If(n.IsText);
        if (n.IsText) SizeBox.Value = TextSize(n);
        WBox.Visibility = HBox.Visibility = If(!n.IsText);
        ColorPane.Visibility = If(n.IsText || n.IsPicture || n.IsShape);
        var color = CurrentColor(n);
        ColorName.Text = color == null ? "Default" : ColorTitle(color);
        ColorSwatch.Background = new SolidColorBrush(color == null ? Microsoft.UI.Colors.Transparent : Solid(color));
        AlphaSlider.Value = (n.Alpha ?? 1) * 100;
        VisibleBox.IsChecked = n.Visible;
        RemoveButton.IsEnabled = ParentButton.IsEnabled = n.Parent != null;
        _filling = false;
        if (BoxOf(n) is { } b) FillPlace(b);
    }

    // ---- what a button does ----

    private List<string> _links = new();

    private void FillAct(MenuNode n)
    {
        var button = MenuButtons.Of(n);
        ActPane.Visibility = If(button != null);
        if (button == null) return;
        var act = _doc!.ActOf(button);
        ShowAct(act, act.Kind);
    }

    private void ShowAct(ButtonAct act, string kind, ComboBox? active = null)
    {
        bool was = _filling;
        _filling = true;
        var pages = MenuButtons.Pages(_doc!);
        var kinds = new List<(string Kind, string Words)> { ("game", "What it does in the game") };
        if (_links.Any(l => l != MenuButtons.ExitLink)) kinds.Add(("screen", "Open a screen of the game"));
        if (pages.Count > 0) kinds.Add(("page", "Open a page of this menu"));
        kinds.AddRange(new[] { ("url", "Open a website"), ("lua", "Run a Lua script"), ("run", "Start a program") });
        if (_links.Contains(MenuButtons.ExitLink)) kinds.Add(("close", "Close the menu"));
        kinds.Add(("none", "Nothing"));
        if (!ReferenceEquals(active, ActBox))
        {
            ActBox.ItemsSource = kinds.Select(k => new ComboBoxItem { Content = k.Words, Tag = k.Kind }).ToList();
            ActBox.SelectedIndex = kinds.FindIndex(k => k.Kind == kind);
        }

        var value = act.Kind == kind ? act.Value : "";
        var choices = kind == "page" ? pages : _links.Where(l => l != MenuButtons.ExitLink).ToList();
        ScreenBox.Visibility = If(kind is "screen" or "page");
        ScreenBox.PlaceholderText = kind == "page" ? "Pick a page" : "Pick a screen";
        if (!ReferenceEquals(active, ScreenBox))
        {
            ScreenBox.ItemsSource = choices.Select(l => new ComboBoxItem { Content = MenuButtons.Words(l), Tag = l }).ToList();
            ScreenBox.SelectedIndex = choices.IndexOf(value);
        }
        AddressBox.Visibility = If(kind == "url");
        AddressBox.Text = kind == "url" ? value : "";
        ScriptRow.Visibility = If(kind == "lua");
        var scripts = ModActions.Scripts(EditMod.Folder);
        if (kind == "lua" && value.Length > 0 && !scripts.Contains(value)) scripts.Add(value);
        if (!ReferenceEquals(active, ScriptBox))
        {
            ScriptBox.ItemsSource = scripts;
            ScriptBox.SelectedIndex = scripts.IndexOf(value);
        }
        ProgramButton.Visibility = If(kind == "run");
        ProgramButton.Content = kind == "run" && value.Length > 0 ? Path.GetFileName(value) : "Choose a program…";
        ToolTipService.SetToolTip(ProgramButton, value.Length > 0 ? value : null);
        CloseBox.Visibility = If(kind is "url" or "lua" or "run" && _links.Contains(MenuButtons.ExitLink));
        CloseBox.IsChecked = act.Close;
        _filling = was;
    }

    private string ActKind => (ActBox.SelectedItem as ComboBoxItem)?.Tag as string ?? "game";

    private void SetAct(ButtonAct act, ComboBox? active = null)
    {
        if (_doc == null || MenuButtons.Of(_node) is not { } button || _doc.ActOf(button) == act) return;
        Change(null, _ => _doc.SetAct(button, act));
        ShowAct(_doc.ActOf(button), act.Kind, active);
    }

    private void ActBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || _doc == null || ActBox.SelectedItem == null || MenuButtons.Of(_node) is not { } button) return;
        // the rest of them need to know what first
        if (ActKind is "game" or "close" or "none") SetAct(new(ActKind), ActBox);
        else ShowAct(_doc.ActOf(button), ActKind, ActBox);
    }

    private void ActValue_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (_filling) return;
        if (Equals(sender, ScriptBox) && ScriptBox.SelectedItem is string script) SetAct(new("lua", script, CloseBox.IsChecked == true), ScriptBox);
        else if (Equals(sender, ScreenBox) && ScreenBox.SelectedItem is ComboBoxItem { Tag: string link }) SetAct(new(ActKind, link), ScreenBox);
    }

    private void Address_Done(object sender, RoutedEventArgs e) => TakeAddress();

    private void AddressBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter) TakeAddress();
    }

    private void TakeAddress()
    {
        var text = AddressBox.Text.Trim();
        if (_filling || ActKind != "url" || text.Length == 0) return;
        if (!text.Contains("://")) text = "https://" + text;
        if (Uri.TryCreate(text, UriKind.Absolute, out var uri) && uri.Scheme is "http" or "https") SetAct(new("url", uri.AbsoluteUri, CloseBox.IsChecked == true));
        else Mod.Show(InfoBarSeverity.Warning, "Not a web address", text);
    }

    private async void Program_Click(object sender, RoutedEventArgs e)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        picker.FileTypeFilter.Add(".exe");
        picker.FileTypeFilter.Add(".lnk");
        picker.FileTypeFilter.Add(".bat");
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.MainWindow));
        if (await picker.PickSingleFileAsync() is { } file) SetAct(new("run", file.Path, CloseBox.IsChecked == true));
    }

    private void CloseBox_Click(object sender, RoutedEventArgs e)
    {
        if (_doc == null || MenuButtons.Of(_node) is not { } button || _doc.ActOf(button) is not { Kind: "url" or "lua" or "run" } act || act.Kind != ActKind) return;
        SetAct(act with { Close = CloseBox.IsChecked == true });
    }

    private void Scripts_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(ScriptsPage), ScriptBox.SelectedItem as string);

    private double TextSize(MenuNode n) => n.Number("PointSize") is { } ps and > 0 ? ps : (n.String("Style") is { } s ? _theme!.StyleOf(s)?.Text?.Size : null) ?? 52;

    private async Task ThumbAsync(MenuNode n)
    {
        Thumb.Source = null;
        if (MenuDocument.TextureOf(n) is not { } t || await _doc!.PictureAsync(t, n.String("TextureDictionary")) is not { } png || n != _node) return;
        Thumb.Source = new BitmapImage(new Uri(png)) { CreateOptions = BitmapCreateOptions.IgnoreImageCache };
    }

    /// <summary>Makes a change to the selected element and shows it.</summary>
    private void Change(string? what, Action<MenuNode> change, bool later = false)
    {
        if (_filling || _node == null || _doc == null) return;
        _doc.Begin(what);
        change(_node);
        UpdateButtons();
        if (later) { _later.Stop(); _later.Start(); }
        else Redraw();
    }

    private void WordsBox_TextChanged(object sender, TextChangedEventArgs e) => SetWords(WordsBox.Text.ReplaceLineEndings("\n"));

    private void SetWords(string words)
    {
        if (_node?.String("Text") is { Length: > 0 } label && _doc!.WordsOf(label) is { } was)
        {
            if (was != words) Change("words", _ => _doc.Words[label] = words, true);
        }
        else if (_node != null && _node.String("RawText") != words) Change("words", n =>
        {
            // words of the menu itself: no label of the game's has them
            MenuDocument.SetString(n, "Text", null);
            MenuDocument.SetString(n, "RawText", words);
            MenuDocument.SetString(n, "ResolveType", "PREFER_RAW_TEXT");
        }, true);
    }

    private void Place_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling || double.IsNaN(args.NewValue) || BoxOf(_node) is not { } b) return;
        _doc!.Begin("place");
        BringTo(new Rect(XBox.Value, YBox.Value, b.Width, b.Height), false);
        Redraw();
    }

    private void Size_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling || double.IsNaN(args.NewValue) || BoxOf(_node) is not { } b) return;
        _doc!.Begin("size");
        BringTo(new Rect(b.X, b.Y, sender == WBox ? WBox.Value : b.Width, sender == HBox ? HBox.Value : b.Height), true);
        Redraw();
    }

    private void SizeBox_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (!double.IsNaN(args.NewValue)) Change("text size", n => MenuDocument.SetNumber(n, "PointSize", (int)args.NewValue));
    }

    private void AlphaSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => Change("opacity", n => MenuDocument.SetNumber(n, "Alpha", (int)e.NewValue), true);

    private void VisibleBox_Click(object sender, RoutedEventArgs e)
    {
        Change(null, n => MenuDocument.SetFlag(n, "Visible", VisibleBox.IsChecked == true));
        FillTree();
        Select(_node);
    }

    // ---- pictures ----

    private async void Replace_Click(object sender, RoutedEventArgs e)
    {
        if (await Pictures.PickAsync() is { } file) await ReplaceAsync(file);
    }

    /// <summary>Puts a picture in place of the selected one's texture.</summary>
    private async Task ReplaceAsync(string file)
    {
        if (_node == null || MenuDocument.TextureOf(_node) is not { } texture) return;
        try { await Pictures.SizeAsync(file); }
        catch (Exception) { Mod.Show(InfoBarSeverity.Error, "That isn't a picture", Path.GetFileName(file)); return; }
        Change(null, _ => _doc!.Pictures[texture] = file);
        FillPane();
    }

    private void TextureBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason == AutoSuggestionBoxTextChangeReason.UserInput)
            sender.ItemsSource = MenuFiles.Textures.Where(t => t.Contains(sender.Text, StringComparison.OrdinalIgnoreCase)).Take(60).ToList();
    }

    private async void TextureBox_QuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var name = args.ChosenSuggestion as string ?? args.QueryText.Trim();
        if (_node == null || name.Length == 0 || name == MenuDocument.TextureOf(_node)) return;
        if (await _doc!.PictureAsync(name, _node.String("TextureDictionary")) == null) { Mod.Show(InfoBarSeverity.Warning, "No such texture", name); return; }
        Change(null, n => MenuDocument.SetString(n, n.String("Texture") != null && n.String("TiledTextureId") == null ? "Texture" : "TiledTextureId", name));
        FillPane();
    }

    // ---- colours ----

    private string? CurrentColor(MenuNode n)
    {
        var style = n.String("Style") is { } s ? _theme!.StyleOf(s) : null;
        var fill = _drawn!.FillOf(n, style);
        var name = fill?.Stops?.FirstOrDefault()?.Color ?? fill?.Color;
        if (name?.StartsWith("#0x") == true) name = MenuFiles.Colors.FirstOrDefault(c => MenuTheme.Hash(c) == Convert.ToUInt32(name[1..], 16)) ?? name;
        return name is { Length: > 0 } ? name : null;
    }

    private Color Solid(string name) => (_doc!.NewColor(name) ?? _theme!.Resolve(name)) is var c ? Color.FromArgb(255, c.R, c.G, c.B) : default;

    private static string ColorTitle(string name)
    {
        var w = (name.StartsWith("COLOR_") ? name[6..] : name).Replace('_', ' ').ToLowerInvariant();
        return w.Length == 0 ? name : char.ToUpperInvariant(w[0]) + w[1..];
    }

    private void SetColor(string name) => Change(null, n =>
    {
        var p = n.Xml.Element("FillProperties")?.Element("FillParameters");
        if (p?.Element("Records") is { } records) foreach (var c in records.Elements("Item").Select(i => i.Element("Color")).OfType<System.Xml.Linq.XElement>()) c.Value = name;
        else if (p?.Element("Color") is { } c) c.Value = name;
        else MenuDocument.SetString(n, "Color", name);
    });

    private void Color_Click(object sender, RoutedEventArgs e)
    {
        if (_node == null) return;
        var grid = new GridView { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true, Height = 260, Width = 300 };
        var search = new AutoSuggestBox { PlaceholderText = "Search colours", QueryIcon = new SymbolIcon(Symbol.Find) };
        var flyout = new Flyout();
        void List()
        {
            grid.Items.Clear();
            foreach (var name in MenuFiles.Colors.Where(c => ColorTitle(c).Contains(search.Text, StringComparison.OrdinalIgnoreCase)))
            {
                var tile = new Border { Width = 30, Height = 30, CornerRadius = new CornerRadius(4), Background = new SolidColorBrush(Solid(name)), BorderThickness = new Thickness(1), BorderBrush = new SolidColorBrush(Color.FromArgb(90, 255, 255, 255)), Tag = name };
                ToolTipService.SetToolTip(tile, ColorTitle(name));
                grid.Items.Add(tile);
            }
        }
        search.TextChanged += (_, _) => List();
        List();
        grid.ItemClick += (_, a) =>
        {
            flyout.Hide();
            SetColor((string)((Border)a.ClickedItem).Tag);
            FillPane();
        };
        var panel = new StackPanel { Spacing = 10, Width = 300, Children = { search, grid } };
        if (CurrentColor(_node) is { } current && !current.StartsWith('#'))
        {
            var edit = new Button { Content = $"Change “{ColorTitle(current)}” in the whole game…", HorizontalAlignment = HorizontalAlignment.Stretch };
            edit.Click += (_, _) => { flyout.Hide(); EditColor(current); };
            panel.Children.Add(edit);
        }
        flyout.Content = panel;
        flyout.ShowAt(ColorButton, new FlyoutShowOptions { Placement = FlyoutPlacementMode.Left });
    }

    private void EditColor(string name)
    {
        var picker = new ColorPicker { Color = Solid(name), IsAlphaEnabled = false, IsMoreButtonVisible = false };
        var flyout = new Flyout { Content = picker };
        picker.ColorChanged += (_, a) => SetGameColor(name, a.NewColor);
        flyout.Closed += (_, _) => { _doc?.Seal(); FillPane(); };
        flyout.ShowAt(ColorButton, new FlyoutShowOptions { Placement = FlyoutPlacementMode.Left });
    }

    private void SetGameColor(string name, Color c) => Change("colour " + name, _ => _doc!.Colors[name] = c, true);

    // ---- adding, removing, ordering ----

    private MenuNode Group()
    {
        // the innermost group that fills the screen and draws others over each other
        return _doc!.Nodes.LastOrDefault(n => n.Type is "rage__fwuiPanel" && n.IsContainer && !Hides(n) && BoxOf(n) is { } b && b.Width > 3000 && b.Height > 1600) ?? _doc.Root;
    }

    private void AddNew(string kind, string what)
    {
        if (_doc == null) return;
        _doc.Begin();
        var n = _doc.Add(Group(), kind, what);
        FillTree();
        Redraw();
        Select(n);
    }

    private void AddText_Click(object sender, RoutedEventArgs e) => AddNew("UIText", "New words");
    private void AddBox_Click(object sender, RoutedEventArgs e) => AddNew("UIRectangle", "COLOR_BACKGROUND_DARK");
    private void AddPicture_Click(object sender, RoutedEventArgs e) => AddNew("UIImage", "lock");

    private void Structure(Func<MenuDocument, MenuNode, MenuNode?> change)
    {
        if (_doc == null || _node == null) return;
        _doc.Begin();
        var next = change(_doc, _node);
        FillTree();
        _node = null;
        Redraw();
        Select(next);
    }

    private void Front_Click(object sender, RoutedEventArgs e) => Structure((d, n) => { var x = n.Xml; d.Reorder(n, true); return d.Nodes.First(m => m.Xml == x); });
    private void Back_Click(object sender, RoutedEventArgs e) => Structure((d, n) => { var x = n.Xml; d.Reorder(n, false); return d.Nodes.First(m => m.Xml == x); });
    private void Duplicate_Click(object sender, RoutedEventArgs e) { if (_node?.Parent != null) Structure((d, n) => d.Duplicate(n)); }
    private void Parent_Click(object sender, RoutedEventArgs e) => Select(_node?.Parent);

    private void Remove_Click(object sender, RoutedEventArgs e)
    {
        if (_node?.Parent != null) Structure((d, n) => { d.Remove(n); return null; });
    }

    private void Undo_Click(object sender, RoutedEventArgs e) => Step(d => d.Undo());
    private void Redo_Click(object sender, RoutedEventArgs e) => Step(d => d.Redo());

    private void Step(Action<MenuDocument> step)
    {
        if (_doc == null) return;
        int? at = _node?.Index;
        var name = _node?.Name;
        step(_doc);
        FillTree();
        _node = null;
        Redraw();
        Select(at is { } i && i < _doc.Nodes.Count && _doc.Nodes[i].Name == name ? _doc.Nodes[i] : null);
    }

    private async Task SaveAsync()
    {
        if (_doc?.Changed != true) return;
        await _doc.SaveAsync();
        UpdateButtons();
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

#if DEBUG
    public async Task<string> TestAsync(string[] a)
    {
        MenuNode Find(string name) => _doc!.Nodes.First(n => n.Name == name);
        switch (a[1])
        {
            case "wait": for (int i = 0; i < 600 && _menus.Count == 0; i++) await Task.Delay(100); await Task.Delay(1000); return $"{_menus.Count} menus";
            case "list": return $"{_menus.Count} menus, {MenuFiles.Colors.Count} colours, {MenuFiles.Textures.Count} textures: {string.Join(", ", _menus.GroupBy(m => m.Group).Select(g => $"{g.Key} {g.Count()}"))}";
            case "open": await OpenAsync(a[2]); await Task.Delay(3000); return $"{_doc!.Nodes.Count} elements, {_drawn!.Drawn.Count} drawn";
            case "all":
            {
                int bad = 0;
                foreach (var m in _menus)
                    try { await OpenAsync(m.Entry); if (_drawn!.Drawn.Count == 0) bad++; }
                    catch (Exception ex) { bad++; App.Log($"{m.Entry}: {ex}"); }
                return $"{_menus.Count} opened, {bad} bad";
            }
            case "pick": Select(Find(a[2])); break;
            case "click": { var b = BoxOf(Find(a[2]))!.Value; Press(new Point(b.X + b.Width / 2, b.Y + b.Height / 2), false); Release(null); return $"{_node?.Name} {_node?.TypeName}"; }
            case "drag":
            {
                var b = BoxOf(_node)!.Value;
                var p = new Point(b.X + b.Width / 2, b.Y + b.Height / 2);
                if (a.Length > 4) { var (x, y) = Edges[int.Parse(a[4])]; p = new Point(b.X + b.Width * (x + 1) / 2, b.Y + b.Height * (y + 1) / 2); }
                if (!Press(p, true)) return "no hold";
                for (int i = 1; i <= 5; i++) DragTo(new Point(p.X + double.Parse(a[2]) * i / 5, p.Y + double.Parse(a[3]) * i / 5), false);
                Release(null);
                return $"{b} to {BoxOf(_node)}";
            }
            case "words": SetWords(a[2]); await Task.Delay(500); return $"{_node!.Title}";
            case "picture": await ReplaceAsync(a[2]); break;
            case "color": SetColor(a[2]); break;
            case "gamecolor": SetGameColor(a[2], Color.FromArgb(255, byte.Parse(a[3]), byte.Parse(a[4]), byte.Parse(a[5]))); await Task.Delay(500); break;
            case "size": SizeBox.Value = double.Parse(a[2]); break;
            case "add": AddNew(a[2], a[3]); return _node!.Name + " in " + _node.Parent!.Name;
            case "duplicate": Duplicate_Click(this, null!); return _node!.Name;
            case "remove": Remove_Click(this, null!); return $"{_doc!.Nodes.Count} elements";
            case "undo-saved":   // undo-saved | <png>: whether going back after a save takes words, a colour and a picture out of the mod again
            {
                const string Color1 = "COLOR_BACKGROUND_DARK";
                foreach (var m in _menus)
                {
                    await OpenAsync(m.Entry);
                    MenuNode? text = _doc!.Nodes.FirstOrDefault(n => n.String("Text") is { Length: > 0 } l && _doc.WordsOf(l) != null), picture = null;
                    foreach (var n in _doc.Nodes)
                        if (picture == null && n.String("Texture") is { Length: > 0 } t && MenuDocument.TextureOf(n) == t && await _doc.PictureAsync(t, n.String("TextureDictionary")) != null) picture = n;
                    if (text == null || picture == null) continue;
                    var (label, texture) = (text.String("Text")!, MenuDocument.TextureOf(picture)!);
                    async Task<string> Now() => $"{_doc.WordsOf(label)} / {(await MenuTheme.LoadAsync()).ColorOf(Color1)} / {(await _doc.PictureAsync(texture, picture.String("TextureDictionary")) is { } p ? Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(File.ReadAllBytes(p)))[..8] : "none")}";
                    var told = new List<string> { m.Entry, await Now() };
                    Select(text); SetWords("VCS test");
                    SetGameColor(Color1, Color.FromArgb(255, 200, 10, 10));
                    Select(picture); await ReplaceAsync(a[2]);
                    told.Add($"{await Mod.SaveAsync()}: {await Now()}");
                    while (_doc.CanUndo) Undo_Click(this, null!);
                    told.Add($"{await Mod.SaveAsync()}: {await Now()}");
                    return string.Join("\n", told);
                }
                return "no menu has all three";
            }
            case "undo": Undo_Click(this, null!); return $"{_doc!.Nodes.Count} elements, undo {_doc.CanUndo}";
            case "redo": Redo_Click(this, null!); return $"{_doc!.Nodes.Count} elements";
            case "act":
            {
                var button = MenuButtons.Of(_node);
                if (button == null) return "no button";
                if (a.Length > 2) SetAct(new(a[2], a.Length > 3 ? a[3] : "", a.Length > 4));
                FillPane();
                return $"{button.Name}: {_doc!.ActOf(button)}; links {string.Join(" ", _links)}; pages {string.Join(" ", MenuButtons.Pages(_doc))}";
            }
            case "buttons": return string.Join("\n", _doc!.Nodes.Where(n => MenuButtons.Of(n) == n).Select(n => $"{n.Name}: {_doc.ActOf(n)}"));
            case "hidden": HiddenButton.IsChecked = a[2] == "1"; Redraw(); await Task.Delay(1500); break;
            case "mod": return await Mod.TestName(a[2]);
            case "state": return $"{_doc!.Nodes.Count} elements, changed {_doc.Changed}, {Solid("COLOR_BACKGROUND_DARK")}, {string.Join(", ", _doc.Nodes.Where(n => n.Name.StartsWith("RECT_New")).Select(n => n.Name))}";
            case "savehere": return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
        }
        return $"{_node?.Name} {BoxOf(_node)}";
    }
#endif
}
