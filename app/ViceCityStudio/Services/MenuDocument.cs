using System.Globalization;
using System.Xml.Linq;

namespace GTA6TechStudio.Services;

/// <summary>An element of a menu: a panel, a picture, words...</summary>
public sealed class MenuNode
{
    public XElement Xml { get; }
    public MenuNode? Parent { get; }
    public List<MenuNode> Children { get; } = new();

    /// <summary>Its place among all elements, the same after an edit that adds and removes none.</summary>
    public int Index { get; set; }

    public MenuNode(XElement xml, MenuNode? parent)
    {
        Xml = xml;
        Parent = parent;
        foreach (var c in xml.Element("Children")?.Elements() ?? Enumerable.Empty<XElement>())
            if (c.Attribute("type") != null || c.Element("LayoutParams") != null) Children.Add(new MenuNode(c, this));
    }

    public string Type => Xml.Attribute("type")?.Value ?? Xml.Name.LocalName;
    public string Name => Xml.Element("Name")?.Value ?? "";

    public bool IsText => Type is "UIText" or "UITypingText";
    public bool IsPicture => Type == "UIImage";
    public bool IsShape => Type is "UIRectangle" or "UICircle" or "UIEllipse" or "uiTrapezoid" or "UIPolygon" or "UIPath";
    public bool IsIcon => Type == "UIIcon";
    public bool IsContainer => Xml.Element("Children") != null && !IsText && !IsPicture && !IsShape;

    public string TypeName => Type switch
    {
        "UIText" or "UITypingText" => "Text",
        "UIImage" => "Picture",
        "UIRectangle" => "Box",
        "UICircle" or "UIEllipse" => "Circle",
        "uiTrapezoid" or "UIPolygon" or "UIPath" => "Shape",
        "UIIcon" => "Button icon",
        "UIMeter" or "UISegmentedMeter" => "Meter",
        "UICircularMask" => "Mask",
        "rage__fwuiGrid" => "Grid",
        "rage__fwuiStackPanel" or "rage__fwuiVirtualizingStackPanel" => "Stack",
        "rage__fwuiWrapPanel" or "rage__fwuiVirtualizingWrapPanel" => "Tiles",
        "rage__fwuiScrollViewer" or "rage__fwuiSeamlessScrollViewer" => "Scroll area",
        "UIScreen" or "rage__fwuiSubScreen" or "UIMovieView" => "Screen",
        _ => "Group"
    };

    /// <summary>The element's name in words: TXT_Cash_Value is "Cash value".</summary>
    public string Title
    {
        get
        {
            var n = Name;
            var us = n.IndexOf('_');
            if (us is > 0 and <= 6 && n[..us].All(char.IsUpper) && us + 1 < n.Length) n = n[(us + 1)..];
            if (n.Length == 0) return TypeName;
            var words = System.Text.RegularExpressions.Regex.Replace(n.Replace('_', ' '), "(?<=[a-z0-9])(?=[A-Z])", " ").Trim().ToLowerInvariant();
            return words.Length == 0 ? TypeName : char.ToUpperInvariant(words[0]) + words[1..];
        }
    }

    public string Glyph => TypeName switch
    {
        "Text" => "", "Picture" => "", "Box" => "", "Circle" => "", "Button icon" => "", "Meter" => "",
        "Grid" => "", "Stack" => "", "Tiles" => "", "Screen" => "", _ => ""
    };

    // ---- values ----

    /// <summary>A value written as value="float:1.0", by its path below the element.</summary>
    public static float? Number(XElement? e, string path)
    {
        foreach (var step in path.Split('/')) e = e?.Element(step);
        var v = e?.Attribute("value")?.Value;
        return v != null && float.TryParse(v[(v.IndexOf(':') + 1)..], NumberStyles.Float, CultureInfo.InvariantCulture, out var f) ? f : null;
    }

    public float? Number(string path) => Number(Xml, path);

    public bool? Flag(string name) => Xml.Element(name)?.Attribute("value")?.Value is { } v ? v.EndsWith("true") : null;

    public string? String(string name) => Xml.Element(name)?.Value;

    public bool Visible => Flag("Visible") ?? true;

    /// <summary>0 to 1; null where the layout leaves it to the style.</summary>
    public float? Alpha => Number("Alpha") is { } a and >= 0 ? a / 100 : null;

    /// <summary>The words a text shows come from the game while it runs.</summary>
    public bool IsLive => IsText && String("Text") == null && String("RawText") == null;

    public IEnumerable<MenuNode> All() => Children.SelectMany(c => c.All()).Prepend(this);
}

/// <summary>A menu layout being edited, with what it changes besides: words, pictures, colours.</summary>
public sealed class MenuDocument
{
    private sealed record State(string Xml, Dictionary<string, string> Words, Dictionary<string, string> Pictures, Dictionary<string, Windows.UI.Color> Colors, Dictionary<string, ModAction> Actions);

    private const string English = "data.rpf/data/lang/american_final.rpf";
    private static Dictionary<uint, (string Table, string Label, string Words)>? _words;

    private readonly Stack<State> _undo = new(), _redo = new();
    private XDocument _doc = null!;
    private string? _revision;
    private string? _last;

    public GameFile File { get; private set; } = null!;
    public MenuNode Root { get; private set; } = null!;
    public List<MenuNode> Nodes { get; private set; } = new();
    public bool Changed { get; private set; }

    /// <summary>New words by the label of the text.</summary>
    public Dictionary<string, string> Words { get; private set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>New pictures (PNG files) by the name of the texture.</summary>
    public Dictionary<string, string> Pictures { get; private set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>New colours by name, for the whole game.</summary>
    public Dictionary<string, Windows.UI.Color> Colors { get; private set; } = new();

    /// <summary>What the mod loader does for the mod's buttons, by the name of the event a button sends.</summary>
    public Dictionary<string, ModAction> Actions { get; private set; } = new();

    private List<MenuNode>? _stockNodes;

    /// <summary>The same element as the game has it; of a copy, what it was copied from.</summary>
    public MenuNode? StockOf(MenuNode n)
    {
        if (_stockNodes == null)
        {
            var root = XDocument.Load(File.Stock).Root!;
            _stockNodes = new MenuNode(root.Name.LocalName == "rbf" ? root.Elements().First() : root, null).All().ToList();
        }
        return _stockNodes.FirstOrDefault(s => s.Name == n.Name) ?? _stockNodes.FirstOrDefault(s => s.Name == System.Text.RegularExpressions.Regex.Replace(n.Name, "_[0-9]+$", ""));
    }

    public ButtonAct ActOf(MenuNode button) => MenuButtons.Read(button, StockOf(button), Actions);

    public void SetAct(MenuNode button, ButtonAct act)
    {
        // one name for each button of each menu, the same after a change; a copy of a button gets its own
        var own = MenuButtons.Prefix + MenuTheme.Hash(File.Entry).ToString("X8") + "_" + string.Concat(button.Name.ToUpperInvariant().Where(c => char.IsLetterOrDigit(c) && c < 128 || c == '_'));
        var others = Nodes.Where(n => n != button).SelectMany(n => n.Xml.Element("BehaviorSet")?.Descendants("HashParameter") ?? Enumerable.Empty<XElement>()).Select(h => h.Value).ToHashSet();
        var name = own;
        for (int i = 2; others.Contains(name); i++) name = $"{own}_{i}";
        if (act.Kind is "url" or "lua" or "run") Actions[name] = new(name, act.Kind, act.Value);
        MenuButtons.Write(button, act, StockOf(button), name);
    }

    /// <summary>The new colour of a name, or of the hash (#0x…) a style knows it by; null when it isn't changed.</summary>
    public Windows.UI.Color? NewColor(string name)
    {
        if (Colors.TryGetValue(name, out var c)) return c;
        if (!name.StartsWith("#0x")) return null;
        foreach (var (k, v) in Colors)
            if (MenuTheme.Hash(k) == Convert.ToUInt32(name[1..], 16)) return v;
        return null;
    }

    public static async Task<MenuDocument> OpenAsync(string entry)
    {
        var d = new MenuDocument { File = await GameFiles.OpenAsync(entry) };
        if (d.File.Form != ".xml") throw new ToolException("This isn't a menu layout.");
        var mine = d.File.In(EditMod.Folder);
        d._revision = GameFile.Revision(mine);
        var text = await System.IO.File.ReadAllTextAsync(System.IO.File.Exists(mine) ? mine : d.File.Stock);
        d.Read(text);
        d.Actions = ModActions.Read(EditMod.Folder).ToDictionary(a => a.Name);
        await LoadWordsAsync();
        return d;
    }

    /// <summary>The screens of this menu that take turns in the same place.</summary>
    public List<MenuNode> Layers => Nodes.FirstOrDefault(n => n.Children.Count > 1 && n.Children.Any(c => c.Type == "rage__fwuiSubScreen"))?.Children ?? new();

    private void Read(string xml)
    {
        _doc = XDocument.Parse(xml, LoadOptions.PreserveWhitespace);
        Build();
    }

    private void Build()
    {
        var top = _doc.Root!.Name.LocalName == "rbf" ? _doc.Root.Elements().First() : _doc.Root;
        Root = new MenuNode(top, null);
        Nodes = Root.All().ToList();
        for (int i = 0; i < Nodes.Count; i++) Nodes[i].Index = i;
    }

    // ---- editing ----

    private State Now() => new(_doc.ToString(SaveOptions.DisableFormatting), new(Words, Words.Comparer), new(Pictures, Pictures.Comparer), new(Colors), new(Actions));

    /// <summary>Call before a change. Changes with the same <paramref name="what"/> one after the other are undone together.</summary>
    public void Begin(string? what = null)
    {
        if (what == null || what != _last) _undo.Push(Now());
        _last = what;
        _redo.Clear();
        Changed = true;
    }

    /// <summary>Ends a run of changes that are undone together.</summary>
    public void Seal() => _last = null;

    private void Go(Stack<State> from, Stack<State> to)
    {
        if (!from.TryPop(out var s)) return;
        to.Push(Now());
        (Words, Pictures, Colors, Actions) = (s.Words, s.Pictures, s.Colors, s.Actions);
        _last = null;
        Changed = true;
        Read(s.Xml);
    }

    public void Undo() => Go(_undo, _redo);
    public void Redo() => Go(_redo, _undo);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;

    // the game's own order of an element's layout values
    private static readonly string[] LayoutOrder =
    {
        "leftMargin", "topMargin", "rightMargin", "bottomMargin", "maxWidth", "maxHeight", "width", "height", "minWidth", "minHeight",
        "widthContentMode", "heightContentMode", "horizontalAlignment", "verticalAlignment"
    };

    private static XElement Child(XElement parent, string name, string[]? order = null)
    {
        if (parent.Element(name) is { } have) return have;
        var e = new XElement(name);
        int at = order == null ? -1 : Array.IndexOf(order, name);
        var before = at < 0 ? null : parent.Elements().FirstOrDefault(x => Array.IndexOf(order!, x.Name.LocalName) > at);
        if (before != null) before.AddBeforeSelf(e);
        else if (order == null && parent.Element("Children") is { } children) children.AddBeforeSelf(e);
        else parent.Add(e);
        return e;
    }

    private static string Text(float v) => v.ToString("0.0###", CultureInfo.InvariantCulture);

    public static void SetLayout(MenuNode n, string name, float? value)
    {
        var lp = n.Xml.Element("LayoutParams") ?? AddLayout(n.Xml);
        if (value is { } v) Child(lp, name, LayoutOrder).SetAttributeValue("value", "float:" + Text(v));
        else lp.Element(name)?.Remove();
        if (name is "width" or "height") Child(lp, name + "ContentMode", LayoutOrder).Value = value == null ? "CONTENT_MODE_AUTO" : "CONTENT_MODE_RAW";
    }

    private static XElement AddLayout(XElement xml)
    {
        var lp = new XElement("LayoutParams");
        xml.AddFirst(lp);
        return lp;
    }

    public static void SetNumber(MenuNode n, string name, int value) => Child(n.Xml, name).SetAttributeValue("value", "int:" + value);

    public static void SetFlag(MenuNode n, string name, bool value) => Child(n.Xml, name).SetAttributeValue("value", value ? "bool:true" : "bool:false");

    public static void SetString(MenuNode n, string name, string? value)
    {
        if (value == null) n.Xml.Element(name)?.Remove();
        else Child(n.Xml, name).Value = value;
    }

    /// <summary>Lets an element be larger than the space it has, over its right and lower edge.</summary>
    public static void MakeRoom(MenuNode n, MenuLayout? style, float across, float down)
    {
        if (across > 0) SetLayout(n, "rightMargin", Less(n.Number("LayoutParams/rightMargin") ?? style?.Right ?? 0, across));
        if (down > 0) SetLayout(n, "bottomMargin", Less(n.Number("LayoutParams/bottomMargin") ?? style?.Bottom ?? 0, down));
        static float Less(float margin, float by) => MathF.Floor((margin - by) * 10) / 10;
    }

    /// <summary>How a picture fills its box: FILL, UNIFORM, UNIFORM_TO_FILL or NONE.</summary>
    public static void SetStretch(MenuNode n, string stretch)
    {
        var p = Child(n.Xml, "SpecializedLayoutParams");
        p.SetAttributeValue("type", "rage__fwuiStretchParams");
        if (p.Element("Stretch") is { } s) s.Value = stretch;
        else p.AddFirst(new XElement("Stretch", stretch));
    }

    /// <summary>Moves an element. Both margins change, so neither its size nor what lies beside it does.</summary>
    public static void Move(MenuNode n, MenuLayout? style, float dx, float dy)
    {
        float At(string name, float? own) => n.Number("LayoutParams/" + name) ?? own ?? 0;
        if (dx != 0)
        {
            var (l, r) = (At("leftMargin", style?.Left), At("rightMargin", style?.Right));
            SetLayout(n, "leftMargin", l + dx);
            SetLayout(n, "rightMargin", r - dx);
        }
        if (dy != 0)
        {
            var (t, b) = (At("topMargin", style?.Top), At("bottomMargin", style?.Bottom));
            SetLayout(n, "topMargin", t + dy);
            SetLayout(n, "bottomMargin", b - dy);
        }
    }

    public void Remove(MenuNode n)
    {
        n.Xml.Remove();
        Build();
    }

    /// <summary>A copy beside an element, drawn over it.</summary>
    public MenuNode Duplicate(MenuNode n)
    {
        var copy = new XElement(n.Xml);
        foreach (var e in copy.DescendantsAndSelf("Name").Where(e => e.Parent == copy).ToList()) e.Value = Free(e.Value);
        n.Xml.AddAfterSelf(copy);
        Build();
        return Nodes.First(x => x.Xml == copy);
    }

    /// <summary>Puts an element one step to the front (or the back) among its neighbours.</summary>
    public bool Reorder(MenuNode n, bool front)
    {
        var other = front ? n.Xml.ElementsAfterSelf().FirstOrDefault() : n.Xml.ElementsBeforeSelf().LastOrDefault();
        if (other == null) return false;
        n.Xml.Remove();
        if (front) other.AddAfterSelf(n.Xml);
        else other.AddBeforeSelf(n.Xml);
        Build();
        return true;
    }

    private string Free(string name)
    {
        var used = Nodes.Select(x => x.Name).ToHashSet(StringComparer.OrdinalIgnoreCase);
        if (!used.Contains(name)) return name;
        for (int i = 2; ; i++)
            if (!used.Contains($"{name}_{i}")) return $"{name}_{i}";
    }

    /// <summary>Adds a new element to a group.</summary>
    /// <param name="kind">UIText, UIImage or UIRectangle</param>
    /// <param name="what">the words, the name of a texture or the name of a colour</param>
    public MenuNode Add(MenuNode into, string kind, string what)
    {
        XElement Value(string n, string v) => new(n, new XAttribute("value", v));
        bool words = kind == "UIText";
        var lp = new XElement("LayoutParams");
        if (!words) lp.Add(Value("width", "float:400.0"), Value("height", "float:400.0"));
        lp.Add(new XElement("widthContentMode", words ? "CONTENT_MODE_AUTO" : "CONTENT_MODE_RAW"), new XElement("heightContentMode", words ? "CONTENT_MODE_AUTO" : "CONTENT_MODE_RAW"),
            new XElement("horizontalAlignment", "HALIGN_CENTER"), new XElement("verticalAlignment", "VALIGN_CENTER"));
        var e = new XElement("Item", new XAttribute("type", kind), lp);
        if (into.Type == "rage__fwuiGrid") e.Add(new XElement("DependencyLayoutParams", new XAttribute("type", "rage__GridChildParams")));
        if (kind == "UIImage") e.Add(new XElement("SpecializedLayoutParams", new XAttribute("type", "rage__fwuiStretchParams")));
        if (words) e.Add(new XElement("Style", "MENU_TEXT_NEUTRAL_ENABLED"));
        e.Add(new XElement("Name", Free(kind switch { "UIText" => "TXT_New", "UIImage" => "IMG_New", _ => "RECT_New" })));
        e.Add(kind switch
        {
            "UIText" => new object[] { new XElement("RawText", what), new XElement("ResolveType", "PREFER_RAW_TEXT"), new XElement("ParagraphStyle", "SINGLELINE") },
            "UIImage" => new object[] { new XElement("TiledTextureId", what) },
            _ => new object[] { new XElement("Color", what) }
        });
        Child(into.Xml, "Children").Add(e);
        Build();
        return Nodes.First(x => x.Xml == e);
    }

    // ---- the words ----

    private static async Task LoadWordsAsync()
    {
        if (_words != null) return;
        // all tables of the language in one go; the labels are read from them by their hash
        var root = Path.Combine(App.Settings.WorkFolder, "files", "stock");
        var folder = Path.Combine(root, English.Replace('/', Path.DirectorySeparatorChar));
        if (!System.IO.File.Exists(Path.Combine(folder, "global.zldbmt.json")) || Directory.GetFiles(folder).Length < 1000)
            await Vicerpf.ConvertAsync(Path.Combine(App.Settings.GameFolder, English.Replace('/', Path.DirectorySeparatorChar)), root);
        var all = new Dictionary<uint, (string, string, string)>();
        await Task.Run(() =>
        {
            foreach (var f in Directory.EnumerateFiles(folder, "*.json").OrderBy(f => Path.GetFileName(f) == "global.zldbmt.json" ? 0 : 1))
                foreach (var (k, v) in System.Text.Json.JsonSerializer.Deserialize<Dictionary<string, string>>(System.IO.File.ReadAllText(f))!)
                    all.TryAdd(k.StartsWith("0x") ? Convert.ToUInt32(k, 16) : MenuTheme.Hash(k), ($"{English}/{Path.GetFileNameWithoutExtension(f)}", k, v));
        });
        _words = all;
    }

    private readonly Dictionary<string, Dictionary<string, string>> _saved = new();

    /// <summary>The words of a label, as the mod has them. Null when the game has no such text.</summary>
    public string? WordsOf(string label)
    {
        return Words.TryGetValue(label, out var w) ? w : WordsSaved(label);
    }

    private string? WordsSaved(string label)
    {
        if (_words?.TryGetValue(MenuTheme.Hash(label), out var t) != true) return null;
        var key = Path.Combine(EditMod.Folder, t.Table.Replace('/', Path.DirectorySeparatorChar) + ".json");
        if (!_saved.TryGetValue(key, out var saved))
            _saved[key] = saved = System.IO.File.Exists(key) ? System.Text.Json.JsonSerializer.Deserialize<Dictionary<string, string>>(System.IO.File.ReadAllText(key))! : new();
        return saved.GetValueOrDefault(t.Label, t.Words);
    }

    // ---- the pictures ----

    public const string Store = "data/ttdb/ui/ttdb_ui.ttpf";

    /// <summary>The name of the texture a picture shows; null when the game picks it while it runs.</summary>
    public static string? TextureOf(MenuNode n) => n.String("TiledTextureId") is { Length: > 0 } t ? t : n.String("Texture") is { Length: > 0 } x ? x : null;

    private static async Task<GameFile?> DictionaryAsync(string? name)
    {
        if (string.IsNullOrEmpty(name)) return null;
        var row = (await GameFiles.AllAsync()).FirstOrDefault(f => f.Path.StartsWith("textures.rpf/") && f.Name.Equals(name + ".ztd", StringComparison.OrdinalIgnoreCase));
        return row == null ? null : await GameFiles.OpenAsync(row.Path);
    }

    private readonly Dictionary<string, string?> _found = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The PNG of a texture that was looked up before.</summary>
    public string? PictureAtOnce(string texture) => Pictures.TryGetValue(texture, out var own) ? own : _found.GetValueOrDefault(texture);

    /// <summary>The PNG of a texture as the mod has it. Null when it can't be found.</summary>
    public async Task<string?> PictureAsync(string texture, string? dictionary)
    {
        if (Pictures.TryGetValue(texture, out var own)) return own;
        if (!_found.TryGetValue(texture, out var png)) _found[texture] = png = await FindAsync(texture, dictionary);
        return png;
    }

    private static async Task<string?> FindAsync(string texture, string? dictionary)
    {
        var mine = Path.Combine(EditMod.Folder, Store.Replace('/', Path.DirectorySeparatorChar), texture + ".png");
        if (System.IO.File.Exists(mine)) return mine;
        // the game takes a texture from the store first, and from the dictionary when the store has none
        if (await GameFiles.StoreTextureAsync(Store, texture) is { } png) return png;
        if (await DictionaryAsync(dictionary) is not { } d) return null;
        foreach (var folder in new[] { d.In(EditMod.Folder), d.Stock })
            if (Directory.Exists(folder) && Directory.EnumerateFiles(folder, "*.png").FirstOrDefault(f => Path.GetFileNameWithoutExtension(f).Equals(texture, StringComparison.OrdinalIgnoreCase)) is { } f) return f;
        return null;
    }

    // ---- saving ----

    public async Task SaveAsync()
    {
        // what is changed while it is written stays unsaved
        Changed = false;
        try { await WriteAsync(); }
        catch
        {
            Changed = true;
            throw;
        }
    }

    /// <summary>Has the steps to go back to know what the files hold now: a step says only what it changed, so after a save it would leave the
    /// rest as it was saved.</summary>
    private async Task KeepAsync()
    {
        var steps = _undo.Concat(_redo).ToList();
        if (steps.Count == 0) return;
        foreach (var label in Words.Keys)
            if (WordsSaved(label) is { } was) steps.ForEach(s => s.Words.TryAdd(label, was));
        if (Colors.Count > 0)
        {
            var theme = await MenuTheme.LoadAsync();
            foreach (var name in Colors.Keys)
                if (theme.ColorOf(name) is { } was) steps.ForEach(s => s.Colors.TryAdd(name, was));
        }
        foreach (var texture in Pictures.Keys.Where(t => steps.Any(s => !s.Pictures.ContainsKey(t))).ToList())
        {
            var dictionary = Nodes.FirstOrDefault(n => texture.Equals(n.String("Texture"), StringComparison.OrdinalIgnoreCase))?.String("TextureDictionary");
            if (await FindAsync(texture, dictionary) is not { } was) continue;
            if (was.StartsWith(EditMod.Folder, StringComparison.OrdinalIgnoreCase))
            {
                // the mod's own file is about to be written over
                var copy = Path.Combine(Directory.CreateDirectory(Path.Combine(App.Settings.WorkFolder, "menu-undo")).FullName, $"{Guid.NewGuid():N}.png");
                System.IO.File.Copy(was, copy);
                was = copy;
            }
            steps.ForEach(s => s.Pictures.TryAdd(texture, was));
        }
    }

    private async Task WriteAsync()
    {
        var at = File.In(EditMod.Folder);
        GameFile.CheckRevision(at, _revision);
        await KeepAsync();
        var xml = _doc.ToString(SaveOptions.DisableFormatting);
        if (XNode.DeepEquals(XDocument.Parse(xml), XDocument.Load(File.Stock)))
        {
            if (System.IO.File.Exists(at)) System.IO.File.Delete(at);
        }
        else
        {
            Directory.CreateDirectory(Path.GetDirectoryName(at)!);
            await System.IO.File.WriteAllTextAsync(at, (_doc.Declaration == null ? "" : _doc.Declaration + "\n") + xml);
        }

        // the actions of this menu that a button still has, and those of other menus
        _revision = GameFile.Revision(at);
        var mine = MenuButtons.Prefix + MenuTheme.Hash(File.Entry).ToString("X8") + "_";
        var used = _doc.Descendants("HashParameter").Select(h => h.Value).ToHashSet();
        ModActions.Write(EditMod.Folder, ModActions.Read(EditMod.Folder).Where(a => !a.Name.StartsWith(mine)).Concat(Actions.Values.Where(a => a.Name.StartsWith(mine) && used.Contains(a.Name))));

        foreach (var table in Words.Select(w => (Text: _words!.GetValueOrDefault(MenuTheme.Hash(w.Key)), w.Value)).Where(w => w.Text.Table != null).GroupBy(w => w.Text.Table))
        {
            var json = Path.Combine(EditMod.Folder, table.Key.Replace('/', Path.DirectorySeparatorChar) + ".json");
            var all = System.IO.File.Exists(json) ? await GameFiles.ReadTableAsync(json) : new();
            foreach (var (text, words) in table) all[text.Label] = words;
            await GameFiles.WriteTableAsync(json, all);
        }

        foreach (var (texture, png) in Pictures)
        {
            var dictionary = Nodes.FirstOrDefault(n => texture.Equals(n.String("Texture"), StringComparison.OrdinalIgnoreCase))?.String("TextureDictionary");
            if (await GameFiles.StoreTextureAsync(Store, texture) is { } stock) await PutAsync(stock, Path.Combine(EditMod.Folder, Store.Replace('/', Path.DirectorySeparatorChar)));
            if (await DictionaryAsync(dictionary) is { } d && Directory.EnumerateFiles(d.Stock, "*.png").FirstOrDefault(f => Path.GetFileNameWithoutExtension(f).Equals(texture, StringComparison.OrdinalIgnoreCase)) is { } small)
                await PutAsync(small, d.In(EditMod.Folder));

            async Task PutAsync(string original, string folder)
            {
                var (w, h) = await Services.Pictures.SizeAsync(original);
                await Services.Pictures.FitAsync(png, Path.Combine(folder, Path.GetFileName(original)), w, h);
            }
        }

        if (Colors.Count > 0) await (await MenuTheme.LoadAsync()).SetColorsAsync(Colors);
        _saved.Clear();
        _found.Clear();
        _last = null;
    }
}
