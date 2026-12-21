using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using static GTA6TechStudio.Views.SaveUi;

namespace GTA6TechStudio.Views;

/// <summary>A node of the All data tree. Json is the engine's [type, key, value or children, id].</summary>
public sealed class DataNode : INotifyPropertyChanged
{
    public string Key { get; init; } = "";
    public string Note { get; init; } = "";
    public JsonNode? Json { get; init; }
    /// <summary>On a "show more" line: the node whose children go on.</summary>
    public TreeViewNode? MoreOf { get; init; }

    public string Kind => Json.At(0).S();
    public bool IsContainer => Kind is "o" or "a";
    public string Value { get; private set; } = "";

    public void Set(string value)
    {
        Value = value;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Value)));
    }

    public event PropertyChangedEventHandler? PropertyChanged;
}

// Step 3, All data: every section of the save as a tree, unchecked.
public sealed partial class SaveEditorPage
{
    private const int Chunk = 200;   // children put in the tree at a time

    private JsonNode? _atlas;        // what each section is for, where to edit it safely and what it is linked to
    private long? _section;
    private HashSet<long> _changedSections = new();
    private TreeView? _tree;
    private StackPanel? _sectionHead;
    private ContentControl? _sectionHost;
    private ListView? _sectionList;

    private string SectionTitle(JsonNode? s)
    {
        var name = s.At("name").S();
        if (_atlas.At("sections").At(name).At("title").S() is { Length: > 0 } title) return title;
        return name.StartsWith("0x") ? Or(NameOf(name[2..]), name) : name;
    }

    private async Task<FrameworkElement> DataTab()
    {
        _atlas ??= await SaveTool.GetAsync("/api/atlas");
        var order = _atlas.At("sections").Pairs().Select(p => p.Value.At("group").S()).Distinct().ToList();
        int Rank(string group) => order.IndexOf(group) is >= 0 and var i ? i : int.MaxValue;

        _sectionList = new ListView { SelectionMode = ListViewSelectionMode.Single };
        foreach (var group in _info.At("sections").Each().GroupBy(s => Or(_atlas.At("sections").At(s.At("name").S()).At("group").S(), "Not mapped yet")).OrderBy(g => Rank(g.Key)))
        {
            _sectionList.Items.Add(new ListViewItem { Content = Muted(group.Key), IsEnabled = false, MinHeight = 30 });
            foreach (var s in group)
            {
                long i = s.At("i").I();
                var item = new ListViewItem { Content = SectionTitle(s) + (_changedSections.Contains(i) ? "  ●" : ""), Tag = i };
                if (_atlas.At("sections").At(s.At("name").S()).At("what").S() is { Length: > 0 } what) ToolTipService.SetToolTip(item, what);
                _sectionList.Items.Add(item);
            }
        }
        _sectionHead = new StackPanel { Spacing = 8 };
        _sectionHost = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch, IsTabStop = false,
            Content = Muted("Edits here aren't checked")
        };
        _sectionList.SelectionChanged += async (_, _) =>
        {
            if ((_sectionList.SelectedItem as ListViewItem)?.Tag is long i && i != _section) await Try(() => OpenSectionAsync(i));
        };

        var search = new AutoSuggestBox { PlaceholderText = "Search every value or name in the save", QueryIcon = new SymbolIcon(Symbol.Find), Width = 340 };
        search.QuerySubmitted += async (_, e) => await Try(() => SearchAsync(e.QueryText.Trim()));
        var head = Row(false, search,
            Btn("Raw JSON", () => Try(ShowRawAsync)),
            Btn("Revert section", () => Try(async () =>
            {
                if (_section is not { } i) return;
                await SaveTool.PostAsync("/api/revert", new { i });
                _items = _stats = null;
                await UpdateChangesAsync();
                await OpenSectionAsync(i);
                Say("Section reverted.");
            })));

        var panes = new Grid { ColumnSpacing = 16 };
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(270) });
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var right = new Grid { RowSpacing = 10, Margin = new Thickness(0, 0, 16, 0) };
        right.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        right.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(_sectionHost, 1);
        right.Children.Add(_sectionHead);
        right.Children.Add(_sectionHost);
        Grid.SetColumn(right, 1);
        panes.Children.Add(_sectionList);
        panes.Children.Add(right);

        if (_section is { } open)
        {
            _section = null;
            _ = Try(() => OpenSectionAsync(open));
        }
        return Filled(head, panes);
    }

    private async Task OpenSectionAsync(long i, JsonNode? path = null)
    {
        if (_sectionHead == null || _sectionHost == null || _sectionList == null) return;
        var reply = await SaveTool.GetAsync($"/api/section?i={i}");
        _section = i;
        _sectionList.SelectedItem = _sectionList.Items.OfType<ListViewItem>().FirstOrDefault(x => x.Tag is long t && t == i);
        _sectionHead.Children.Clear();
        _sectionHead.Children.Add(AboutSection(_info.At("sections").Each().FirstOrDefault(s => s.At("i").I() == i)));

        var tree = _tree = new TreeView { ItemTemplate = (DataTemplate)Resources["DataNodeTemplate"], SelectionMode = TreeViewSelectionMode.Single, CanDragItems = false, CanReorderItems = false };
        var root = NewNode(reply.At("tree"));
        if (((DataNode)root.Content).IsContainer)
        {
            AddChildren(root);
            foreach (var child in root.Children.ToList())
            {
                root.Children.Remove(child);
                tree.RootNodes.Add(child);
            }
        }
        else tree.RootNodes.Add(root);
        tree.Expanding += (_, e) =>
        {
            if (e.Node.HasUnrealizedChildren) AddChildren(e.Node);
        };

        // The value of the node picked, edited below the tree.
        var where = Muted("Pick a value to edit it.");
        var value = new TextBox { IsEnabled = false };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(value, "Value");
        DataNode? picked = null;
        async Task ApplyAsync()
        {
            if (picked is not { IsContainer: false, MoreOf: null } node) return;
            var r = await SaveTool.PostAsync("/api/edit", new JsonObject { ["i"] = i, ["id"] = node.Json.At(3)?.DeepClone(), ["value"] = value.Text });
            node.Set(r.At("raw").S());
            _items = _stats = null;
            await UpdateChangesAsync();
            Say("Value changed. Save it in step 4.");
        }
        var apply = Btn("Apply", () => Try(ApplyAsync), true);
        apply.Visibility = Visibility.Collapsed;
        value.KeyDown += async (_, e) => { if (e.Key == VirtualKey.Enter) { e.Handled = true; await Try(ApplyAsync); } };
        tree.SelectionChanged += (_, _) =>
        {
            picked = tree.SelectedNode?.Content as DataNode;
            if (picked?.MoreOf is { } parent)
            {
                var line = tree.SelectedNode!;
                // Not from within the tree's own event: it is still working on the node that goes away.
                DispatcherQueue.TryEnqueue(() => { tree.SelectedNode = null; AddChildren(parent, line, tree); });
                return;
            }
            bool leaf = picked is { IsContainer: false };
            value.IsEnabled = leaf;
            apply.Visibility = leaf ? Visibility.Visible : Visibility.Collapsed;
            value.Text = !leaf ? "" : picked!.Kind == "s" ? Unquote(picked.Value) : picked.Value;
            where.Text = leaf ? picked!.Key + (picked.Note.Length > 0 ? " · " + picked.Note : "") : "Pick a value to edit it.";
        };

        var host = new Grid { RowSpacing = 8 };
        host.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        host.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var editor = Stack(4, where, Row(true, value, apply));
        Grid.SetRow(editor, 1);
        host.Children.Add(tree);
        host.Children.Add(editor);
        _sectionHost.Content = host;

        // Down to the first branch, or to the value a search found.
        IList<TreeViewNode> level = tree.RootNodes;
        if (path != null)
        {
            TreeViewNode? at = null;
            foreach (var key in path.Each().Select(k => k?.ToJsonString()))
            {
                // A long list is filled up to the key that is wanted.
                TreeViewNode? next;
                while ((next = level.FirstOrDefault(n => ((DataNode)n.Content).Json.At(1)?.ToJsonString() == key)) == null &&
                       level.LastOrDefault() is { } last && ((DataNode)last.Content).MoreOf is { } parent)
                    AddChildren(parent, last, tree);
                if (next == null) break;
                at = next;
                if (next.HasUnrealizedChildren) AddChildren(next);
                next.IsExpanded = true;
                level = next.Children;
            }
            if (at != null)
            {
                tree.Loaded += async (_, _) =>
                {
                    tree.SelectedNode = at;
                    await Task.Delay(100);   // the rows above it are made first
                    if (FindChild<ListView>(tree) is { } rows) rows.ScrollIntoView(at, ScrollIntoViewAlignment.Leading);
                };
            }
        }
        else
            while (level.Count == 1 && ((DataNode)level[0].Content).IsContainer)
            {
                if (level[0].HasUnrealizedChildren) AddChildren(level[0]);
                level[0].IsExpanded = true;
                level = level[0].Children;
            }
    }

    private static string Unquote(string raw)
    {
        try { return JsonSerializer.Deserialize<string>(raw) ?? ""; } catch (JsonException) { return raw; }
    }

    private static T? FindChild<T>(DependencyObject parent) where T : DependencyObject
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is T found || (found = FindChild<T>(child)!) != null) return found;
        }
        return null;
    }

    private TreeViewNode NewNode(JsonNode? json)
    {
        var kind = json.At(0).S();
        bool container = kind is "o" or "a";
        int count = container ? json.At(2).Count() : 0;
        var node = new DataNode { Json = json, Key = KeyName(json.At(1)), Note = container ? (kind == "o" ? $"{{{count}}}" : $"[{count}]") : ValueNote(kind, json.At(2).S()) };
        if (!container) node.Set(json.At(2).S());
        return new TreeViewNode { Content = node, HasUnrealizedChildren = count > 0 };
    }

    /// <summary>Puts the next children of a node in the tree, and a "show more" line after them when there are more.</summary>
    private void AddChildren(TreeViewNode node, TreeViewNode? more = null, TreeView? tree = null)
    {
        // The top level has no node of its own in the tree: its children are the tree's roots.
        bool top = more != null && tree != null && tree.RootNodes.Contains(more);
        var into = top ? tree!.RootNodes : node.Children;
        if (more != null) into.Remove(more);
        var all = ((DataNode)node.Content).Json.At(2);
        int from = into.Count, to = Math.Min(all.Count(), from + Chunk);
        for (int i = from; i < to; i++) into.Add(NewNode(all.At(i)));
        if (to < all.Count()) into.Add(new TreeViewNode { Content = new DataNode { Key = $"Show more ({all.Count() - to:N0})", MoreOf = node } });
        node.HasUnrealizedChildren = false;
    }

    private static readonly Regex HashKey = new(@"^\$0x([0-9a-f]{8})$", RegexOptions.IgnoreCase);

    private string KeyName(JsonNode? key)
    {
        if (key == null) return "";
        if (key.Num() != null) return $"[{key.S()}]";
        var m = HashKey.Match(key.S());
        return m.Success && NameOf(m.Groups[1].Value) is { Length: > 0 } name ? $"{name}  {key.S()}" : key.S();
    }

    /// <summary>What an ID in a value refers to, when that is known.</summary>
    private string ValueNote(string kind, string raw)
    {
        string hash = "";
        if (kind == "n" && long.TryParse(raw, out var v) && Math.Abs(v) is >= 65536 and < 4294967296) hash = unchecked((uint)v).ToString("x8");
        else if (kind == "s" && Regex.Match(raw, "^\"0x([0-9a-f]{8})\"$") is { Success: true } m) hash = m.Groups[1].Value;
        return hash.Length == 0 ? "" : Or(NameOf(hash), _atlas.At("fields").At(hash).S());
    }

    private UIElement AboutSection(JsonNode? section)
    {
        var about = _atlas.At("sections").At(section.At("name").S());
        if (about == null) return Bold(SectionTitle(section));
        var body = Stack(6, Text(about.At("what").S()));
        if (about.At("edit").S() is { Length: > 0 } edit)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            row.Children.Add(new TextBlock { Text = "Edit it with checks in:", VerticalAlignment = VerticalAlignment.Center });
            foreach (var name in edit.Split(',', StringSplitOptions.TrimEntries))
            {
                var tab = name switch { "Money" => "money", "Player" => "player", "Items & ammo" => "items", "Unlocks" => "unlocks", "Stats" => "stats", _ => null };
                row.Children.Add(tab != null ? Btn(name, () => ShowTabAsync(tab)) : Muted(name));
            }
            body.Children.Add(row);
        }
        foreach (var w in about.At("careful").Each())
            body.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.S() });
        foreach (var l in about.At("links").Each())
        {
            var names = l.At("with").Each().Select(w => _info.At("sections").Each().FirstOrDefault(s => s.At("name").S() == w.S()) is { } s ? SectionTitle(s) : Or(_atlas.At("sections").At(w.S()).At("title").S(), w.S()));
            body.Children.Add(Muted($"Linked to {string.Join(", ", names)}" + (l.At("value").S() is { Length: > 0 } v ? $": {v}" : "")));
        }
        return new Expander
        {
            Header = Bold($"{SectionTitle(section)}  ·  {about.At("group").S()}"), Content = new ScrollViewer { MaxHeight = 220, Content = body }, IsExpanded = true,
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
        };
    }

    private async Task SearchAsync(string text)
    {
        if (text.Length == 0 || _sectionHost == null || _sectionHead == null) return;
        var hits = (await SaveTool.GetAsync("/api/search?q=" + Uri.EscapeDataString(text))).Each().ToList();
        _sectionHead.Children.Clear();
        _sectionHead.Children.Add(Bold(hits.Count == 0 ? $"No matches for “{text}”" : $"{hits.Count} match{(hits.Count == 1 ? "" : "es")} for “{text}”"));
        var list = new ListView { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true };
        foreach (var h in hits)
        {
            var section = h.At("section").S();
            list.Items.Add(new ListViewItem
            {
                Tag = h,
                Content = Stack(1,
                    Text($"{(section.StartsWith("0x") ? Or(NameOf(section[2..]), section) : section)}  =  {h.At("value").S()}"),
                    Muted(string.Join(" › ", h.At("path").Each().Select(KeyName)))),
                Padding = new Thickness(8, 6, 8, 6)
            });
        }
        list.ItemClick += async (_, e) =>
        {
            // With ListViewItems as items, the clicked item is the container's content.
            var item = list.Items.OfType<ListViewItem>().FirstOrDefault(x => ReferenceEquals(x, e.ClickedItem) || ReferenceEquals(x.Content, e.ClickedItem));
            if (item?.Tag is JsonNode hit) await Try(() => OpenSectionAsync(hit.At("i").I(), hit.At("path")));
        };
        _section = null;
        _sectionHost.Content = list;
    }

    private async Task ShowRawAsync()
    {
        if (_section is not { } i || _sectionHost == null)
        {
            Say("Pick a section first.", true);
            return;
        }
        var text = (await SaveTool.GetAsync($"/api/raw?i={i}")).At("text").S();
        if (text.Length > 1_500_000)
        {
            Say($"This section is {text.Length / 1048576.0:F1} MB of JSON, too much for a text box. Use the tree.", true);
            return;
        }
        var box = new TextBox { AcceptsReturn = true, Text = text, FontFamily = new FontFamily("Consolas"), FontSize = 12, IsSpellCheckEnabled = false, TextWrapping = TextWrapping.NoWrap };
        ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        ScrollViewer.SetHorizontalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        _sectionHost.Content = Filled(Row(false,
            Btn("Apply raw JSON", () => Try(async () =>
            {
                await SaveTool.PostAsync("/api/setraw", new { i, text = box.Text });
                _items = _stats = null;
                await UpdateChangesAsync();
                await OpenSectionAsync(i);
                Say("Section changed. Save it in step 4.");
            }), true),
            Btn("Back to the tree", () => Try(() => OpenSectionAsync(i)))), box);
    }
}
