using System.ComponentModel;
using System.Globalization;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using static GTA6TechStudio.Views.SaveUi;

namespace GTA6TechStudio.Views;

/// <summary>A value of the Items and Stats lists, edited in place.</summary>
public sealed class ValueRow : INotifyPropertyChanged
{
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
    public string Slot { get; init; } = "";
    public string Who { get; init; } = "";
    public string? Tip { get; init; }
    public bool Locked { get; init; }
    public bool Named { get; init; } = true;
    public string Find { get; init; } = "";
    /// <summary>Sends a new value to the engine; returns the value it kept.</summary>
    public Func<string, Task<string>>? Save { get; init; }

    public string Value { get; private set; } = "";
    public bool Changed { get; private set; }
    public Visibility DetailVisibility => Detail.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public Visibility ChangedVisibility => Changed ? Visibility.Visible : Visibility.Collapsed;

    public void Set(string value, bool changed = false)
    {
        Value = value;
        Changed |= changed;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Value)));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(ChangedVisibility)));
    }

    public event PropertyChangedEventHandler? PropertyChanged;
}

/// <summary>A choice of a combo box: what is shown and what it stands for.</summary>
public sealed record Choice(string Label, object? Value)
{
    public override string ToString() => Label;
}

// Step 3: every edit tab but All data.
public sealed partial class SaveEditorPage
{
    private List<ValueRow>? _items, _stats;
    private string _itemFilter = "ammo", _itemFind = "", _statFind = "", _statWho = "Everyone", _weaponWho = "Lucia", _outfitWho = "jason";
    private bool _statNamed = true;

    private static ComboBox Combo(IEnumerable<Choice> choices, string name, double minWidth = 0)
    {
        var c = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, MinWidth = minWidth, ItemsSource = choices.ToList() };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(c, name);
        if (c.Items.Count > 0) c.SelectedIndex = 0;
        return c;
    }

    private static T? Picked<T>(ComboBox c) where T : class => (c.SelectedItem as Choice)?.Value as T;

    // ---------- Summary ----------

    private async Task<FrameworkElement> SummaryTab()
    {
        var r = await SaveTool.GetAsync("/api/summary");
        var s = r.At("info");
        static void Line(StackPanel body, string key, string value)
        {
            if (value.Length > 0) body.Children.Add(KeyValue(key, value));
        }
        static string Percent(JsonNode? n) => n.Num() is { } v ? v.ToString("0.##", CultureInfo.InvariantCulture) + "%" : "";

        var (progress, p) = Card("Progress");
        p.Children.Add(Row(false, Big(Or(Percent(s.At("completion")), "—")), Muted("complete")));
        Line(p, "Story", Percent(s.At("story")) + (s.At("storyFinished").B() ? " · finished" : ""));
        Line(p, "Challenges", s.At("challengesOf").B() ? $"{s.At("challenges").S()} / {s.At("challengesOf").S()}" : "");
        Line(p, "Cheats", s.At("cheats") != null ? $"{s.At("cheats").S()} unlocked" : "");
        Line(p, "Time played", s.At("playHours") != null ? $"{s.At("playHours").S()} h" : "");

        var cards = new List<UIElement> { progress };
        if (s.At("money") is { } money)
        {
            bool frozen = s.At("buckmeFrozen").B();
            var (card, m) = Card("Money", frozen ? Pill("BuckMe frozen", "Warn") : null);
            m.Children.Add(Row(false, Big(Usd(money.At("checking").Num() ?? 0)), Muted("BuckMe")));
            Line(m, "Family Savings", Usd(money.At("savings").Num() ?? 0));
            Line(m, "Cash on hand", Usd(money.At("cash").Num() ?? 0));
            if (money.At("pending").B()) Line(m, "Waiting to clear", money.At("pending").S());
            cards.Add(card);
        }
        var (about, a) = Card("This save");
        Line(a, "Name", s.At("title").S());
        Line(a, "Kind", s.At("kind").S() switch { "autosave" => "Autosave", "manual" => "Manual save", _ => "" });
        Line(a, "Saved", Or(s.At("savedAt").S(), s.At("headerSaved").S()));
        Line(a, "Playing as", s.At("character").S());
        Line(a, "In-game date", s.At("inGame").S());
        Line(a, "Game version", s.At("build").S());
        cards.Add(about);

        var (statement, st) = Card("Statement");
        var parts = new[] { ("checking", "BuckMe"), ("savings", "Family Savings"), ("pending", "Waiting to clear") }
            .Where(x => r.At("history").At(x.Item1).Count() > 0).ToList();
        if (parts.Count == 0) st.Children.Add(Muted("No statement entries in this save."));
        else
        {
            var bar = new SelectorBar();
            foreach (var (key, label) in parts) bar.Items.Add(new SelectorBarItem { Text = label, Tag = key });
            var rows = new StackPanel { Spacing = 2 };
            void Show(string key, bool all)
            {
                rows.Children.Clear();
                var list = r.At("history").At(key).Each().ToList();
                rows.Children.Add(StatementRow("Who", "Change", "Balance", true));
                foreach (var x in all ? list : list.Take(10))
                {
                    double? change = x.At("change").Num(), balance = x.At("balance").Num();
                    rows.Children.Add(StatementRow(Or(x.At("who").S(), "Unknown"), change is { } c ? (c > 0 ? "+" : "") + Usd(c) : "", balance is >= 0 ? Usd(balance.Value) : "", false));
                }
                if (!all && list.Count > 10)
                    rows.Children.Add(new HyperlinkButton { Content = $"Show all {list.Count}" });
                if (rows.Children[^1] is HyperlinkButton more) more.Click += (_, _) => Show(key, true);
            }
            bar.SelectionChanged += (_, _) => { if (bar.SelectedItem?.Tag is string key) Show(key, false); };
            bar.SelectedItem = bar.Items[0];
            st.Children.Add(bar);
            st.Children.Add(rows);
        }
        return Stack(12, Columns(300, cards.ToArray()), statement);
    }

    private static Grid StatementRow(string who, string change, string balance, bool head)
    {
        var g = new Grid { ColumnSpacing = 12, Padding = new Thickness(0, 3, 0, 3) };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(170) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(170) });
        for (int i = 0; i < 3; i++)
        {
            var t = head ? Muted(new[] { who, change, balance }[i]) : Text(new[] { who, change, balance }[i]);
            if (i > 0) t.TextAlignment = TextAlignment.Right;
            Grid.SetColumn(t, i);
            g.Children.Add(t);
        }
        return g;
    }

    // ---------- Money ----------

    /// <summary>The box for more than the game's limit as it was left, while values are typed.</summary>
    private bool? _allowOver;

    private async Task<FrameworkElement> MoneyTab()
    {
        var m = await SaveTool.GetAsync("/api/money");
        var checking = m.At("checking");
        var boxes = new Dictionary<string, NumberBox>();
        var cards = new List<UIElement>();
        NumberBox? buckme = null;
        TextBlock? buckmeLimit = null;
        double Limit(bool over) => Math.Max(checking.At("max").Num() ?? 0, over ? checking.At("max_stacks").Num() ?? 0 : 0);

        NumberBox Add(string title, string about, double value, string key, double max, JsonNode? parts)
        {
            var (card, body) = Card(title);
            body.Children.Add(Muted(about));
            body.Children.Add(Big(Usd(value)));
            var box = Number(value, Math.Max(max, value));
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, title);
            boxes[key] = box;
            KeepTyped("money", key, box);
            body.Children.Add(box);
            var limit = Muted($"Up to {Usd(max)}");
            if (key == "checking") buckmeLimit = limit;
            body.Children.Add(limit);
            foreach (var b in parts.Each())
            {
                double qty = b.At("qty").Num() ?? 0, cap = b.At("cap").Num() ?? 0;
                body.Children.Add(Row(true, Muted(b.At("label").S().Replace("Checking box ", "Tier ").Replace("Savings box ", "Box ")), Muted(Usd(qty) + (cap > 0 ? " / " + Fmt(cap) : ""))));
                body.Children.Add(new ProgressBar { Maximum = 100, Value = cap > 0 ? Math.Min(100, qty / cap * 100) : 0 });
            }
            cards.Add(card);
            return box;
        }

        if (!_typed.ContainsKey("money")) _allowOver = null;
        bool over = _allowOver ?? checking.At("over").B();
        if (checking != null) buckme = Add("BuckMe", "Checking: what the BuckMe app shows", checking.At("total").Num() ?? 0, "checking", Limit(over), checking.At("boxes"));
        if (m.At("savings") is { } savings) Add("Family Savings", "Savings goals account", savings.At("total").Num() ?? 0, "savings", savings.At("max").Num() ?? 0, savings.At("boxes"));
        foreach (var c in m.At("cash").Each())
            Add($"Cash · {c.At("who").S()}", "In the wallet (game limit $20,000)", c.At("qty").Num() ?? 0, "cash:" + c.At("inv").S(), c.At("max").Num() ?? 0, null);

        var stack = Stack(12, Columns(300, cards.ToArray()));
        var problems = checking.At("problems").Each().Select(x => x.S()).ToList();
        if (problems.Count > 0)
        {
            var (card, body) = Card("BuckMe is frozen", Pill("needs a fix", "Warn"));
            foreach (var t in problems) body.Children.Add(Text(t));
            if (checking.At("can_fix").B())
            {
                body.Children.Add(Muted("Fix BuckMe switches the freeze off. Your money stays as it is."));
                body.Children.Add(Btn("Fix BuckMe", () => EditAsync("/api/money/repair", new { }, "money", "BuckMe fixed."), true));
            }
            stack.Children.Add(card);
        }

        var allow = Check("Allow BuckMe above the game's limit",
            "Up to $999,999,999", checking != null, over);
        var note = Muted("");
        void Note()
        {
            if (buckme == null) return;
            double extra = Math.Ceiling(((double.IsNaN(buckme.Value) ? 0 : buckme.Value) - (checking.At("native").Num() ?? 0)) / Math.Max(1, checking.At("stack_cap").Num() ?? 1));
            note.Text = extra > 0 ? $"Uses {Fmt(extra)} extra money stack{(extra == 1 ? "" : "s")}." : "";
        }
        if (buckme != null)
        {
            void Cap()
            {
                _allowOver = allow.IsChecked == true;
                buckme.Maximum = Limit(_allowOver.Value);
                if (buckmeLimit != null) buckmeLimit.Text = $"Up to {Usd(buckme.Maximum)}";
                Note();
            }
            allow.Checked += (_, _) => Cap();
            allow.Unchecked += (_, _) => Cap();
            buckme.ValueChanged += (_, _) => Note();
            Note();
        }
        stack.Children.Add(Stack(4, allow, note));
        stack.Children.Add(Row(false,
            Btn("Apply", async () =>
            {
                if (boxes.Values.Any(b => double.IsNaN(b.Value)))
                {
                    Say("Enter whole dollar amounts.", true);
                    return;
                }
                var cash = new JsonObject();
                var body = new JsonObject { ["cash"] = cash, ["over_limit"] = allow.IsChecked == true };
                foreach (var (key, box) in boxes)
                    if (key.StartsWith("cash:")) cash[key[5..]] = (long)box.Value;
                    else body[key] = (long)box.Value;
                await EditAsync("/api/money", body, "money", "Money updated.");
            }, true),
            Btn("Fill to maximum", () => { foreach (var b in boxes.Values) b.Value = b.Maximum; }),
            Btn("Reset", () => { _typed.Remove("money"); return ShowTabAsync("money"); })));
        stack.Children.Add(Log("money"));
        return stack;
    }

    // ---------- Player ----------

    private async Task<FrameworkElement> PlayerTab()
    {
        var player = await SaveTool.GetAsync("/api/player");
        var fields = new List<(string Who, string Key, double Was, NumberBox Box)>();
        var cards = new List<UIElement>();
        foreach (var c in player.Each())
        {
            var who = c.At("who").S();
            var (card, body) = Card(who);
            string group = "";
            foreach (var f in c.At("fields").Each())
            {
                var g = f.At("group").S().Replace(" (99 kept by the game)", "");
                if (g != group) body.Children.Add(Muted(group = g));
                double value = f.At("value").Num() ?? 0, max = f.At("max").Num() ?? 0;
                var box = Number(value, Math.Max(max, value));
                box.Width = 110;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, $"{who} {f.At("label").S()}");
                fields.Add((who, f.At("key").S(), value, box));
                KeepTyped("player", who + "/" + f.At("key").S(), box);
                body.Children.Add(Row(true, Text(f.At("label").S()), box, new TextBlock { Text = "/ " + Fmt(max), Width = 44, Opacity = 0.65 }));
            }
            cards.Add(card);
        }
        return Stack(12,
            Row(false, Btn("Max everything", () => EditAsync("/api/maxplayer", new { skills = true }, "player", "Player updated."), true),
                Muted("Lucia and Jason: bars and skills")),
            Columns(340, cards.ToArray()),
            Btn("Apply changes", async () =>
            {
                var changes = new JsonObject();
                foreach (var f in fields.Where(f => !double.IsNaN(f.Box.Value) && f.Box.Value != f.Was))
                {
                    if (changes[f.Who] is not JsonObject one) changes[f.Who] = one = new JsonObject();
                    one[f.Key] = (long)f.Box.Value;
                }
                if (changes.Count == 0) Say("Change a value first.", true);
                else await EditAsync("/api/player", new JsonObject { ["changes"] = changes }, "player", "Player updated.");
            }),
            Log("player"));
    }

    // ---------- Items & ammo ----------

    private string NameOf(string hash) => _names.TryGetValue(hash, out var n) ? n : "";

    private async Task<FrameworkElement> ItemsTab()
    {
        if (_items == null)
        {
            var rows = (await SaveTool.GetAsync("/api/inventory")).At("rows").Each().ToList();
            _items = rows.Select(r =>
            {
                var name = NameOf(r.At("item").S());
                if (name.Length == 0) return null;
                var slot = Or(NameOf(r.At("slot").S()), r.At("slot").S());
                var path = r.At("path");
                bool money = r.At("money").B();
                var row = new ValueRow
                {
                    Title = Regex.Replace(name, @"\s*\(.*\)$", ""), Detail = Regex.Match(name, @"\((.*)\)$").Groups[1].Value, Slot = slot, Who = r.At("who").S(),
                    Locked = money, Tip = money ? "Change money in the Money tab" : null, Find = $"{name} {slot}",
                    Save = async v => (await SaveTool.PostAsync("/api/qty", new JsonObject { ["path"] = path?.DeepClone(), ["value"] = v })).At("raw").S()
                };
                row.Set(r.At("qty").S());
                return row;
            }).OfType<ValueRow>().ToList();
        }

        var list = ValueList();
        var count = Muted("");
        var search = new AutoSuggestBox { PlaceholderText = "Search items: ammo, pistol, grenade…", Width = 300, QueryIcon = new SymbolIcon(Symbol.Find), Text = _itemFind };
        void Show()
        {
            var find = _itemFind.Length > 0 ? _itemFind : _itemFilter;
            // Without a search, only what Lucia and Jason carry: the other inventories are the world's.
            var shown = _items!.Where(r => (find.Length > 0 || r.Who is "Lucia" or "Jason") && r.Find.Contains(find, StringComparison.OrdinalIgnoreCase)).ToList();
            list.ItemsSource = shown;
            count.Text = $"{shown.Count:N0} item{(shown.Count == 1 ? "" : "s")}";
        }
        var filter = Combo(new[] { new Choice("Ammo", "ammo"), new Choice("Weapons", "weaponkit"), new Choice("All", "") }, "Show", 120);
        filter.SelectedIndex = _itemFilter switch { "ammo" => 0, "weaponkit" => 1, _ => 2 };
        filter.SelectionChanged += (_, _) =>
        {
            _itemFilter = Picked<string>(filter) ?? "";
            _itemFind = search.Text = "";
            Show();
        };
        search.TextChanged += (_, e) =>
        {
            if (e.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            _itemFind = search.Text.Trim();
            Show();
        };
        var amount = Number(9999, 9999);
        amount.Width = 90;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(amount, "Ammo amount");
        Show();

        FrameworkElement weapons;
        try { weapons = WeaponsCard(await SaveTool.GetAsync("/api/weapons")); }
        catch (ToolException ex) { weapons = Muted(ex.Message); }
        var fold = Fold("Add a weapon", weapons);
        fold.IsExpanded = _logs.TryGetValue("weapons", out var log) && log.Text.Length > 0;

        var head = Stack(10, fold,
            Row(false, filter, search, count),
            Row(false, Btn("Max all ammo", () => EditAsync("/api/maxammo", new { }, "ammo", "Ammo maxed."), true, "As much as the game allows"),
                Muted("or set all ammo to"), amount,
                Btn("Set", () => EditAsync("/api/setammo", new { value = double.IsNaN(amount.Value) ? 0 : (long)amount.Value }, "ammo", "Ammo set."), false,
                    "The game may cut it back to the full load")));
        return Filled(head, list);
    }

    private FrameworkElement WeaponsCard(JsonNode? data)
    {
        var chars = data.At("characters").Each().ToList();
        var who = Combo(chars.Select(c => new Choice(c.At("who").S(), c)), "Character", 110);
        who.SelectedIndex = Math.Max(0, chars.FindIndex(c => c.At("who").S() == _weaponWho));
        var weapon = new ComboBox { MinWidth = 320 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(weapon, "Weapon");
        var detail = Muted("");
        JsonNode? Char() => Picked<JsonNode>(who);
        string Name() => Char().At("who").S();

        Task AddAsync(IEnumerable<string> ids) => EditAsync("/api/weapons/add", new { who = Name(), ids = ids.ToArray() }, "weapons", "Added.");
        var add = Btn("Add", async () => { if (Picked<JsonNode>(weapon) is { } w) await AddAsync(new[] { w.At("id").S() }); }, true);
        var all = Btn("Add every weapon", async () =>
        {
            var ids = Char().At("addable").Each().Select(w => w.At("id").S()).ToList();
            if (await App.ConfirmAsync($"Add all {ids.Count} weapons to {Name()}?", "Experimental ones may not show in game", "Add all")) await AddAsync(ids);
        });

        void Detail()
        {
            var c = Char();
            if (c.At("problem").S() is { Length: > 0 } problem) { detail.Text = problem; return; }
            int owned = c.At("owned").Count();
            var w = Picked<JsonNode>(weapon);
            detail.Text = $"{Name()} has {owned} weapon{(owned == 1 ? "" : "s")}." + (w == null ? "" :
                (w.At("thrown").B() ? " Comes with its own grenades." : " Comes without ammo; set ammo below if this type is empty.") +
                (w.At("experimental").B() ? " Experimental: the game may leave it out." : ""));
        }
        void Fill()
        {
            _weaponWho = Name();
            var addable = Char().At("problem").B() ? new List<JsonNode?>() : Char().At("addable").Each()
                .OrderBy(w => w.At("experimental").B()).ThenBy(w => w.At("kind").S()).ThenBy(w => w.At("label").S()).ToList();
            weapon.ItemsSource = addable.Select(w => new Choice($"{w.At("kind").S()} · {w.At("label").S()}{(w.At("experimental").B() ? " (experimental)" : "")}", w)).ToList();
            weapon.SelectedIndex = addable.Count > 0 ? 0 : -1;
            weapon.PlaceholderText = Char().At("problem").B() ? "Can't add weapons to this save" : $"{Name()} has every weapon that can be added";
            weapon.IsEnabled = add.IsEnabled = all.IsEnabled = addable.Count > 0;
            Detail();
        }
        who.SelectionChanged += (_, _) => Fill();
        weapon.SelectionChanged += (_, _) => Detail();
        Fill();

        var body = Stack(10,
            Text("Give Lucia or Jason a new weapon"),
            Row(false, who, Muted("gets"), weapon, add, all), detail,
            Muted("Experimental: check your weapon wheel in game"));
        var missing = data.At("unavailable").Each().Where(u => !u.At("why").S().Contains("arcade"))
            .Select(u => Or(u.At("label").S(), Regex.Replace(Regex.Replace(u.At("spec").S(), "^weaponspec_", ""), "_(default|01a)$", "").Replace('_', ' '))).OrderBy(n => n).ToList();
        if (missing.Count > 0) body.Children.Add(Muted($"Not possible yet, for want of their parts lists ({missing.Count}): {string.Join(", ", missing)}."));
        body.Children.Add(Log("weapons"));
        return body;
    }

    private ListView ValueList() => new()
    {
        SelectionMode = ListViewSelectionMode.None,
        ItemTemplate = (DataTemplate)Resources["ValueRowTemplate"],
        ItemContainerStyle = StretchedRow()
    };

    private static Style StretchedRow()
    {
        var style = new Style(typeof(ListViewItem)) { BasedOn = (Style)Application.Current.Resources["DefaultListViewItemStyle"] };
        style.Setters.Add(new Setter(HorizontalContentAlignmentProperty, HorizontalAlignment.Stretch));
        return style;
    }

    /// <summary>A tab whose list takes the height left over and scrolls by itself.</summary>
    private static Grid Filled(FrameworkElement head, FrameworkElement list)
    {
        var g = new Grid { RowSpacing = 10, Tag = "fill" };
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        head.Margin = new Thickness(0, 0, 16, 0);
        Grid.SetRow(list, 1);
        g.Children.Add(head);
        g.Children.Add(list);
        return g;
    }

    private void RowValue_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (sender is not TextBox { Tag: ValueRow row } box) return;
        if (e.Key == VirtualKey.Enter)
        {
            e.Handled = true;
            _ = CommitAsync(box, row);
        }
        else if (e.Key == VirtualKey.Escape) box.Text = row.Value;
    }

    private void RowValue_LostFocus(object sender, RoutedEventArgs e)
    {
        if (sender is TextBox { Tag: ValueRow row } box) _ = CommitAsync(box, row);
    }

    private async Task CommitAsync(TextBox box, ValueRow row)
    {
        var text = box.Text.Trim();
        if (row.Locked || row.Save == null || text == row.Value) return;
        var was = row.Value;
        row.Set(text);   // so that leaving the box after Enter does not send it twice
        try
        {
            row.Set(await row.Save(text), true);
            await UpdateChangesAsync();
        }
        catch (Exception ex)
        {
            row.Set(was);
            Say(Friendly(ex.Message), true);
        }
        if (ReferenceEquals(box.Tag, row)) box.Text = row.Value;   // the box may show another row by now
    }

    // ---------- Stats ----------

    private async Task<FrameworkElement> StatsTab()
    {
        if (_stats == null)
        {
            var reply = await SaveTool.GetAsync("/api/stats");
            _stats = await Task.Run(() => reply.At("rows").Each().Select(r =>
            {
                // [group, type, row, base index, base, qualifier, owner, value, label, locked]
                string group = r.At(0).S(), type = r.At(1).S(), label = r.At(8).S(), what = r.At(4).S(), of = r.At(5).S();
                long index = r.At(2).I();
                var name = Regex.Replace(label, @"\s*\((Lucia|Jason)\)$", "");
                if (name.Length > 1) name = name[..1] + name[1..].ToLowerInvariant();
                bool locked = r.At(9).B();
                var row = new ValueRow
                {
                    Title = name.Length > 0 ? name : string.Join(" · ", new[] { what, of }.Where(x => x.Length > 0)),
                    Detail = name.Length > 0 ? string.Join(" · ", new[] { what, of }.Where(x => x.Length > 0)) : "",
                    Who = r.At(6).S(), Locked = locked, Named = label.Length > 0, Tip = locked ? "Kept in sync by the Money tab" : null, Find = $"{label} {what} {of}",
                    Save = async v => (await SaveTool.PostAsync("/api/stat", new { group, row = index, value = v })).At("raw").S()
                };
                row.Set(type == "float" ? (r.At(7).Num() ?? 0).ToString("0.##", CultureInfo.InvariantCulture) : r.At(7).S());
                return row;
            }).ToList());
        }
        var list = ValueList();
        var count = Muted("");
        void Show()
        {
            var shown = _stats!.Where(r => (!_statNamed || r.Named) && (_statWho == "Everyone" || r.Who == _statWho) && r.Find.Contains(_statFind, StringComparison.OrdinalIgnoreCase)).ToList();
            list.ItemsSource = shown;
            count.Text = $"{shown.Count:N0} stat{(shown.Count == 1 ? "" : "s")}";
        }
        var search = new AutoSuggestBox { PlaceholderText = "Search stats: kills, distance, races…", Width = 300, QueryIcon = new SymbolIcon(Symbol.Find), Text = _statFind };
        search.TextChanged += (_, e) =>
        {
            if (e.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            _statFind = search.Text.Trim();
            Show();
        };
        var who = Combo(new[] { "Everyone", "Total", "Lucia", "Jason" }.Select(x => new Choice(x, x)), "Whose stats", 120);
        who.SelectedIndex = Math.Max(0, Array.IndexOf(new[] { "Everyone", "Total", "Lucia", "Jason" }, _statWho));
        who.SelectionChanged += (_, _) => { _statWho = Picked<string>(who) ?? "Everyone"; Show(); };
        var named = new CheckBox { Content = "Named only", IsChecked = _statNamed };
        named.Click += (_, _) => { _statNamed = named.IsChecked == true; Show(); };
        Show();
        return Filled(Row(false, search, who, named, count), list);
    }

    // ---------- Unlocks and outfits ----------

    private async Task<FrameworkElement> UnlocksTab()
    {
        var u = await SaveTool.GetAsync("/api/unlocks");
        JsonNode? lucia = u.At("characters").At("L"), jason = u.At("characters").At("J");
        double Sum(string key) => (lucia.At(key).Num() ?? 0) + (jason.At(key).Num() ?? 0);
        static bool On(CheckBox c) => c.IsChecked == true && c.IsEnabled;

        var cheatList = u.At("cheats").Each().ToList();
        int unlocked = cheatList.Count(c => c.At("unlocked").B()), present = cheatList.Count(c => c.At("present") == null || c.At("present").B());
        var (cheatCard, cb) = Card("Cheats", Pill($"{unlocked} / {present} unlocked", unlocked >= present ? "Ok" : ""));
        var cheats = Check($"Unlock all {present} cheats", null, unlocked < present);
        var story = Check("Let me use them before the story ends", "Can also show some post-story menus.");
        cb.Children.Add(Muted("Using a cheat turns off trophies and saving for that session"));
        cb.Children.Add(cheats);
        if ((u.At("storyMarker").I() & 2) == 0) cb.Children.Add(story);
        var codes = new StackPanel { Spacing = 4 };
        foreach (var c in cheatList)
            codes.Children.Add(Row(true, Text((c.At("unlocked").B() ? "✓ " : "") + c.At("name").S()),
                Muted(c.At("buttons").S().Replace("UP", "↑").Replace("DOWN", "↓").Replace("LEFT", "←").Replace("RIGHT", "→"))));
        cb.Children.Add(Fold("Button codes", Stack(8, Muted("In game: press up for the phone, hold L1 + R1, then enter the code."), new ScrollViewer { MaxHeight = 260, Content = codes, Padding = new Thickness(0, 0, 14, 0) })));

        var groups = u.At("challenges").Each().ToList();
        long done = groups.Sum(x => x.At("done").I());
        var (challengeCard, ch) = Card("Progression challenges", Pill($"{done} / 80", done >= 80 ? "Ok" : ""));
        foreach (var x in groups) ch.Children.Add(KeyValue(x.At("name").S(), $"{x.At("done").S()} / {x.At("of").S()}"));
        var challenges = Check("Complete all 80", "And update the category counters and the 100% checklist line.", done < 80);
        ch.Children.Add(challenges);
        ch.Children.Add(Muted("Trophies are not touched"));

        var (clothesCard, cl) = Card("Clothing");
        CheckBox clothesL = Check("Lucia", $"{lucia.At("clothingOwned").S()} owned"), clothesJ = Check("Jason", $"{jason.At("clothingOwned").S()} owned");
        var clothesMode = new RadioButtons { SelectedIndex = 0 };
        clothesMode.Items.Add($"Confirmed clothing: {Fmt(Sum("clothingAddable"))} to add. The safest set.");
        clothesMode.Items.Add($"Full catalogue: {Fmt(Sum("wardrobeAddable"))} to add. Experimental: the game may drop a few.");
        var inferred = Check("Also add items with an uncertain slot");
        void Inferred()
        {
            double n = Sum(clothesMode.SelectedIndex == 1 ? "wardrobeInferredAddable" : "clothingAddableInferred");
            inferred.IsEnabled = n > 0;
            if (n == 0) inferred.IsChecked = false;
            inferred.Content = "Also add items with an uncertain slot" + (n > 0 ? $" (+{Fmt(n)}, experimental)" : " (none left)");
        }
        clothesMode.SelectionChanged += (_, _) => Inferred();
        Inferred();
        cl.Children.Add(Muted("Adds clothes to the wardrobe. Nothing you own is removed."));
        cl.Children.Add(Row(false, clothesL, clothesJ));
        cl.Children.Add(clothesMode);
        cl.Children.Add(inferred);

        var (tattooCard, ta) = Card("Tattoos");
        CheckBox tattoosL = Check("Lucia", $"{lucia.At("tattoosOwned").S()} owned"), tattoosJ = Check("Jason", $"{jason.At("tattoosOwned").S()} owned");
        var tattooMode = new RadioButtons { SelectedIndex = 0 };
        tattooMode.Items.Add($"Confirmed tattoos: {Fmt(Sum("tattoosAddable"))} to add. The safest set.");
        tattooMode.Items.Add($"All tattoos: {Fmt(Sum("tattoosAllAddable"))} to add. Experimental.");
        ta.Children.Add(Muted("Apply them at a tattoo parlour or wardrobe"));
        ta.Children.Add(Row(false, tattoosL, tattoosJ));
        ta.Children.Add(tattooMode);

        double lockedNamed = u.At("shop").At("lockedNamedClothing").Num() ?? 0, lockedAll = u.At("shop").At("lockedAll").Num() ?? 0;
        var (shopCard, sh) = Card("Shops");
        var shopClothes = Check("Known clothing", $"{Fmt(lockedNamed)} locked", lockedNamed > 0);
        var shopAll = Check("Every locked shop entry", $"{Fmt(lockedAll)}, experimental: includes entries without a known name, such as hairstyles and parts", lockedAll > 0);
        sh.Children.Add(Muted("Makes locked items buyable in shops."));
        sh.Children.Add(shopClothes);
        sh.Children.Add(shopAll);

        var page = Stack(12, Columns(340, cheatCard, challengeCard, clothesCard, tattooCard, shopCard));
        double free = Math.Min(lucia.At("freeRows").Num() ?? 0, jason.At("freeRows").Num() ?? 0);
        if (free < 600)
            page.Children.Add(Muted($"Inventory space left: Lucia {lucia.At("freeRows").S()}, Jason {jason.At("freeRows").S()} rows (the game allows 4,095 per character; money stacks use them too)."));
        page.Children.Add(Row(false, Btn("Apply selected", async () =>
        {
            static string[] Who(CheckBox l, CheckBox j) => new[] { On(l) ? "L" : "", On(j) ? "J" : "" }.Where(x => x.Length > 0).ToArray();
            string[] none = Array.Empty<string>(), clothes = Who(clothesL, clothesJ), tattoos = Who(tattoosL, tattoosJ);
            bool fullClothes = clothesMode.SelectedIndex == 1, fullTattoos = tattooMode.SelectedIndex == 1;
            if (!(On(cheats) || On(story) || On(challenges) || clothes.Length > 0 || tattoos.Length > 0 || On(shopClothes) || On(shopAll)))
            {
                Say("Tick something to unlock first.", true);
                return;
            }
            if (On(shopAll) && !await App.ConfirmAsync("Unlock every shop entry?",
                $"This experimental unlock changes {Fmt(lockedAll)} entries, and some of them have no known name. Keep your backup.", "Continue")) return;
            await EditAsync("/api/unlocks", new
            {
                cheats = On(cheats), story_flag = On(story), challenges = On(challenges),
                clothes = fullClothes ? none : clothes, wardrobe_all = fullClothes ? clothes : none,
                tattoos = fullTattoos ? none : tattoos, tattoos_all = fullTattoos ? tattoos : none,
                inferred = On(inferred) && clothes.Length > 0, shop_clothes = On(shopClothes), shop_all = On(shopAll)
            }, "unlocks", "Unlocks applied.");
        }, true), Muted("Nothing is written until step 4")));
        page.Children.Add(Log("unlocks"));
        page.Children.Add(await OutfitsCard());
        return page;
    }

    private async Task<UIElement> OutfitsCard()
    {
        var (card, body) = Card("Saved outfits");
        JsonNode? data;
        try { data = await SaveTool.GetAsync("/api/outfits"); }
        catch (ToolException ex)
        {
            body.Children.Add(Muted(ex.Message));
            return card;
        }
        var bar = new SelectorBar();
        foreach (var (key, label) in new[] { ("jason", "Jason"), ("lucia", "Lucia") }) bar.Items.Add(new SelectorBarItem { Text = label, Tag = key });
        var one = new StackPanel { Spacing = 10 };
        void Show()
        {
            one.Children.Clear();
            var c = data.At(_outfitWho);
            var used = c.At("slots").Each().Where(x => !x.At("empty").B()).ToList();
            if (used.Count == 0) one.Children.Add(Muted("No saved outfits yet."));
            foreach (var x in used)
            {
                var slot = x.At("slot").S();
                one.Children.Add(Item(x.At("name").S(), $"{x.At("pieces").S()} pieces",
                    Btn("Remove", () => EditAsync("/api/outfits/clear", new { who = _outfitWho, slot }, "outfits", "Removed."), false, "Empty this saved-outfit slot")));
            }
            var boxes = new List<(string Id, CheckBox Box)>();
            foreach (var o in c.At("outfits").Each())
            {
                bool has = o.At("has").B();
                var variant = o.At("variant").S();
                var sub = new[] { has ? "already saved" : o.At("tested").B() ? "tested on a PS5" : "not tried on a console yet" }.Concat(o.At("notes").Each().Select(n => n.S()));
                boxes.Add((o.At("id").S(), Check(o.At("name").S() + (variant.Length > 0 ? $" ({variant.Replace('_', ' ')})" : ""), string.Join(" · ", sub), !has)));
            }
            one.Children.Add(Columns(260, boxes.Select(b => (UIElement)b.Box).ToArray()));
            long room = Math.Max(0, c.At("limit").I() - c.At("filled").I());
            var add = Btn("Add selected", async () =>
            {
                var ids = boxes.Where(b => b.Box.IsChecked == true).Select(b => b.Id).ToArray();
                if (ids.Length == 0) Say("Pick at least one outfit.", true);
                else await EditAsync("/api/outfits/add", new { who = _outfitWho, ids }, "outfits", "Outfits added.");
            }, true);
            add.IsEnabled = room > 0;
            one.Children.Add(Row(false, add, Muted($"{c.At("filled").S()} of {c.At("limit").S()} saved outfits used; room for {room}.")));
        }
        bar.SelectionChanged += (_, _) =>
        {
            if (bar.SelectedItem?.Tag is not string key) return;
            _outfitWho = key;
            Show();
        };
        bar.SelectedItem = bar.Items.First(i => i.Tag as string == _outfitWho);
        body.Children.Add(Muted("Then pick one from the wardrobe in game"));
        body.Children.Add(bar);
        body.Children.Add(one);
        body.Children.Add(Log("outfits"));
        return card;
    }

    // ---------- Progress ----------

    private async Task<FrameworkElement> ProgressTab()
    {
        var p = await SaveTool.GetAsync("/api/progress");
        static string Num(JsonNode? n) => n.Num() is { } v ? v.ToString("#,0.##", CultureInfo.InvariantCulture) : "";
        static string Problem(JsonNode? n) => n.At("problem").S();

        var list = p.At("checklist");
        double overall = list.At("overall").Num() ?? 0;
        var (checkCard, c) = Card("100% completion", Problem(list).Length > 0 ? null : Pill($"{Num(list.At("overall"))}%", overall >= 100 ? "Ok" : ""));
        if (Problem(list).Length > 0) c.Children.Add(Muted(Problem(list)));
        else
        {
            c.Children.Add(Muted("Tick what to complete. Lines marked “play it” can only be done in the game."));
            var lines = new List<(string Key, CheckBox Box)>();
            var sections = new List<UIElement>();
            foreach (var group in list.At("lines").Each().GroupBy(x => x.At("section").S()))
            {
                var s = new StackPanel { Spacing = 2 };
                s.Children.Add(Bold(group.Key));
                foreach (var x in group)
                {
                    bool done = x.At("done").B(), offered = x.At("offered").B();
                    var sub = new List<string>();
                    if (done) sub.Add("done");
                    else if (!offered) sub.Add("play it");
                    else
                    {
                        if (x.At("partial").B()) sub.Add("the editor does part of it");
                        if (x.At("experimental").B()) sub.Add("experimental");
                    }
                    sub.Add((x.At("of").B() ? $"{Num(x.At("value"))} / {Num(x.At("of"))} · " : "") + $"{Num(x.At("percent"))}%");
                    var box = Check(x.At("label").S(), string.Join(" · ", sub), offered && !done, done);
                    if (offered && !done) lines.Add((x.At("key").S(), box));
                    s.Children.Add(box);
                }
                sections.Add(s);
            }
            c.Children.Add(Columns(320, sections.ToArray()));
            c.Children.Add(Row(false,
                Btn("Tick every line the editor can do", () => lines.ForEach(l => l.Box.IsChecked = true)),
                Btn("Complete ticked lines", async () =>
                {
                    var keys = lines.Where(l => l.Box.IsChecked == true).Select(l => l.Key).ToArray();
                    if (keys.Length == 0) Say("Tick at least one line.", true);
                    else await EditAsync("/api/progress/complete", new { keys }, "checklist", "Lines completed.");
                }, true)));
            c.Children.Add(Muted("Lines marked experimental haven't been tried on a console"));
            c.Children.Add(Log("checklist"));
        }

        var map = p.At("map");
        var (mapCard, m) = Card("Map", Problem(map).Length > 0 ? null :
            Pill($"{map.At("revealed").S()} / {map.At("regions").S()} regions", map.At("revealed").I() >= map.At("regions").I() && map.At("missing").I() == 0 ? "Ok" : ""));
        m.Children.Add(Muted("Uncover the whole map"));
        if (Problem(map).Length > 0) m.Children.Add(Muted(Problem(map)));
        m.Children.Add(Btn("Reveal the whole map", () => EditAsync("/api/progress/map", new { }, "map", "Map revealed."), true));
        m.Children.Add(Log("map"));

        var (fixCard, f) = Card("Story fixes");
        f.Children.Add(Muted("For places where the story gets stuck"));
        foreach (var x in p.At("fixes").Each())
        {
            f.Children.Add(Bold(x.At("name").S()));
            f.Children.Add(Muted((x.At("state").S() switch
            {
                "done" => "This save is past it.",
                "armed" => "Already set to happen.",
                "stuck" => "This save is stuck here.",
                "have" => "This save already has it.",
                "not_reached" => "This save hasn't reached it yet.",
                _ => "Not needed for this save."
            }) + " " + x.At("about").S()));
            var key = x.At("key").S();
            if (x.At("canFix").B()) f.Children.Add(Btn("Apply this fix", () => EditAsync("/api/progress/fix", new { key }, "fixes", "Fix applied."), true));
        }
        if (p.At("fixes").Count() == 0) f.Children.Add(Muted("No story fixes apply to this save."));
        f.Children.Add(Log("fixes"));

        var (consumeCard, co) = Card("Consumables");
        co.Children.Add(Muted("Fill each character's pockets to the most the game lets them carry."));
        foreach (var who in p.At("consumables").Each())
        {
            co.Children.Add(Bold(who.At("name").S()));
            if (Problem(who).Length > 0) co.Children.Add(Muted(Problem(who)));
            else
                foreach (var x in who.At("items").Each())
                    co.Children.Add(KeyValue(x.At("label").S(), $"{x.At("value").S()} / {x.At("max").S()}" + (x.At("state").S() == "over" ? " (over, left alone)" : "")));
        }
        co.Children.Add(Row(false, Btn("Fill both", () => Consume("both"), true), Btn("Lucia's", () => Consume("lucia")), Btn("Jason's", () => Consume("jason"))));
        co.Children.Add(Log("consumables"));
        Task Consume(string who) => EditAsync("/api/progress/consumables", new { who }, "consumables", "Consumables filled.");

        var t = p.At("teleport");
        var (placeCard, pl) = Card("Load-in position", Pill("experimental", "Warn"));
        pl.Children.Add(Muted("Where the player appears when this save loads"));
        if (Problem(t).Length > 0) pl.Children.Add(Muted(Problem(t)));
        else
        {
            pl.Children.Add(Text($"Now: {t.At("character").S()} in {t.At("area").S()}, near {t.At("nearest").S()} ({t.At("distance").S()} m away)."));
            var area = Combo(t.At("areas").Each().Select(x => new Choice(x.S(), x.S())), "Area");
            var spot = Combo(Array.Empty<Choice>(), "Place");
            void Spots()
            {
                spot.ItemsSource = t.At("spots").Each().Where(x => x.At("area").S() == Picked<string>(area))
                    .Select(x => new Choice(x.At("label").S() + (x.At("kind").S() == "save" ? "" : " (street)"), x.At("id").S())).ToList();
                spot.SelectedIndex = 0;
            }
            area.SelectionChanged += (_, _) => Spots();
            Spots();
            pl.Children.Add(area);
            pl.Children.Add(spot);
            pl.Children.Add(Btn("Move here", async () =>
            {
                if (Picked<string>(spot) is { } id) await EditAsync("/api/progress/teleport", new { spot = id }, "place", "Load-in position set.");
                else Say("Pick a place.", true);
            }, true));
        }
        pl.Children.Add(Log("place"));
        return Stack(12, checkCard, Columns(380, mapCard, fixCard, consumeCard, placeCard));
    }

    // ---------- Vehicles ----------

    private static string VehicleName(JsonNode? m)
    {
        string cheat = m.At("cheat").S(), label = m.At("label").S();
        return cheat.Length > 0 && cheat != label ? $"{cheat} ({label})" : label;
    }

    private async Task<FrameworkElement> VehiclesTab()
    {
        var v = await SaveTool.GetAsync("/api/vehicles");
        var cars = v.At("cars").Each().ToList();
        static string Where(JsonNode? c) => $"{c.At("label").S()} · {(c.At("where").S() is { Length: > 0 } w ? w + ", " : "")}spot {c.At("spot").S()}";

        var (swapCard, s) = Card("Change a garage vehicle", Pill("experimental", "Warn"));
        s.Children.Add(Text("Turn a car in your garage into another vehicle. Its upgrades, paint and plate go."));
        var usable = cars.Where(c => c.At("swappable").B()).ToList();
        if (usable.Count == 0) s.Children.Add(Muted("No car that can be changed is parked in a garage."));
        else
        {
            var from = Combo(usable.Select(c => new Choice(Where(c), c)), "Garage vehicle", 300);
            var kinds = Combo(new[] { new Choice("All vehicles", ""), new Choice("Spawn Vehicle cheats", "cheat"), new Choice("Ones the game won't store", "special") }, "Kind of vehicle", 190);
            var to = new ComboBox { MinWidth = 320, IsTextSearchEnabled = true };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(to, "New vehicle");
            var detail = Muted("");
            void Models()
            {
                var kind = Picked<string>(kinds);
                to.ItemsSource = v.At("models").Each()
                    .Where(m => kind == "" || (kind == "cheat" ? m.At("cheat").B() : !m.At("cheat").B() && m.At("nonstorable").B()))
                    .Select(m => new Choice(VehicleName(m), m)).OrderBy(x => x.Label.TrimStart('\'')).ToList();
                to.SelectedIndex = 0;
            }
            to.SelectionChanged += (_, _) =>
            {
                if (Picked<JsonNode>(to) is not { } m) return;
                bool odd = m.At("nonstorable").B();
                detail.Text = string.Join(" · ", new[]
                {
                    m.At("class").S(), odd ? "the game normally won't store it" : "", m.At("cheat").B() ? "Spawn Vehicle cheat" : "",
                    m.At("special").S() == "ps5" ? "tested on a PS5" : odd ? "not tried on a console yet" : "", m.At("note").S()
                }.Where(x => x.Length > 0));
            };
            kinds.SelectionChanged += (_, _) => Models();
            Models();
            s.Children.Add(Row(false, from, Muted("becomes"), kinds, to));
            s.Children.Add(detail);
            s.Children.Add(Btn("Change", async () =>
            {
                if (Picked<JsonNode>(from) is not { } car || Picked<JsonNode>(to) is not { } model) return;
                if (!await App.ConfirmAsync("Change this vehicle?",
                    $"Turns the {car.At("label").S()} (spot {car.At("spot").S()}) into a {VehicleName(model)}. Its upgrades and paint go. Nothing is written until you save in step 4.", "Change")) return;
                await EditAsync("/api/vehicles/swap", new { guid = car.At("guid").S(), model = model.At("model").I() }, "vehicles", "Changed.");
            }, true));
        }
        foreach (var c in cars.Where(c => !c.At("swappable").B())) s.Children.Add(Muted($"{Where(c)}: can't be changed, {c.At("why").S()}"));
        s.Children.Add(Muted("Check in game that the vehicle is in your garage"));
        var missing = v.At("unavailable").Each().ToList();
        var names = missing.Where(m => !m.At("why").S().StartsWith("paid")).Select(VehicleName).Where(n => !Regex.IsMatch(n, "^[a-z0-9]+_[a-z0-9_]+$")).Distinct().OrderBy(n => n).ToList();
        if (names.Count > 0) s.Children.Add(Fold($"Models that can't be built yet ({names.Count})", Muted(string.Join(", ", names))));
        s.Children.Add(Log("vehicles"));

        var (plateCard, p) = Card("Licence plates");
        p.Children.Add(Muted("1 to 3 characters, a space, then 3 more, for example GTA 626"));
        if (cars.Count == 0) p.Children.Add(Muted("No car parked in a garage."));
        foreach (var c in cars)
        {
            var guid = c.At("guid").S();
            var plate = v.At("plates").At(guid);
            var now = Or(plate.At("plate").S(), "no plate");
            if (!plate.At("editable").B())
            {
                p.Children.Add(Item(Where(c), $"{now} · {plate.At("why").S()}"));
                continue;
            }
            var box = new TextBox { MaxLength = 7, PlaceholderText = "GTA 626", Width = 120, CharacterCasing = CharacterCasing.Upper, IsSpellCheckEnabled = false };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, $"New plate for {c.At("label").S()}");
            Task SetPlate() => EditAsync("/api/vehicles/plate", new { guid, plate = box.Text }, "plates", "Plate changed.");
            box.KeyDown += async (_, e) => { if (e.Key == VirtualKey.Enter) { e.Handled = true; await SetPlate(); } };
            p.Children.Add(Item(Where(c), now, box, Btn("Set", SetPlate)));
        }
        p.Children.Add(Log("plates"));
        return Stack(12, swapCard, plateCard);
    }

    // ---------- Replace save ----------

    private async Task<FrameworkElement> TransferTab()
    {
        var (card, body) = Card("Replace save", Pill("experimental", "Warn"));
        body.Children.Add(Text("Put the progress of another save into this one"));
        if (_info.At("graft") is { } g)
            body.Children.Add(Text($"This save now holds the game data of “{g.At("title").S()}” ({g.At("platform").S().ToUpperInvariant()} {g.At("slot").S()}). Save and send it in step 4, or revert everything to undo."));
        if (_info.At("platform").S() != "ps5")
        {
            body.Children.Add(Muted("PS5 saves only. To move this save to a PS5, use Convert."));
            body.Children.Add(Btn("Go to Convert", () => ShowTabAsync("convert")));
            return card;
        }
        var sources = (await SaveTool.GetAsync("/api/transfer/sources")).Each().ToList();
        var source = Combo(sources.Select(x => new Choice($"{PlatformName(x.At("platform").S())}: {x.At("title").S()}{(x.At("slot").S() is { Length: > 0 } s ? " · " + s : "")} · saved {x.At("saved").S()}", x))
            .Append(new Choice("Another file…", null)), "The other save", 420);
        var path = new TextBox { PlaceholderText = "Path to a decrypted save ZIP or folder, or an Xbox download folder" };
        var slot = new TextBox { PlaceholderText = "Xbox slot", Width = 110 };
        var other = Row(true, path, Btn("ZIP…", async () => { if (await PickZipAsync() is { } f) path.Text = f; }), Btn("Folder…", async () => { if (await PickFolderAsync() is { } f) path.Text = f; }), slot);
        var preview = new StackPanel { Spacing = 10 };
        void Other() => other.Visibility = Picked<JsonNode>(source) == null ? Visibility.Visible : Visibility.Collapsed;
        source.SelectionChanged += (_, _) => { Other(); preview.Children.Clear(); };
        Other();
        body.Children.Add(Row(false, source, Btn("Check", () => Try(async () =>
        {
            preview.Children.Clear();
            var picked = Picked<JsonNode>(source);
            string from = picked != null ? picked.At("path").S() : path.Text.Trim(), fromSlot = picked != null ? picked.At("slot").S() : slot.Text.Trim();
            if (from.Length == 0)
            {
                Say("Choose the other save first.", true);
                return;
            }
            var p = await SaveTool.PostAsync("/api/transfer/preview", new { path = from, slot = fromSlot });
            JsonNode? r = p.At("receiver"), d = p.At("donor");
            preview.Children.Add(StatementRow("", "Your save", "Other save", true));
            void Line(string key, Func<JsonNode?, string> get) => preview.Children.Add(StatementRow(key, Or(get(r), "—"), Or(get(d), "—"), false));
            Line("Name", x => x.At("title").S());
            Line("Complete", x => x.At("completion") != null ? x.At("completion").S() + "%" : "");
            Line("Story", x => x.At("story") != null ? x.At("story").S() + "%" : "");
            Line("Time played", x => x.At("playHours") != null ? x.At("playHours").S() + " h" : "");
            Line("BuckMe", x => x.At("money") != null ? Usd(x.At("money").At("checking").Num() ?? 0) : "");
            Line("Saved", x => x.At("savedAt").S());
            foreach (var w in p.At("warnings").Each())
                preview.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.S() });
            preview.Children.Add(Btn("Replace with the other save", () => Try(async () =>
            {
                if (!await App.ConfirmAsync("Replace the game data?", "Nothing is written until step 4", "Replace")) return;
                var reply = await SaveTool.PostAsync("/api/transfer/apply", new { path = from });
                await LoadSaveAsync();
                SetLog("transfer", reply.Log());
                await ShowTabAsync("transfer");
                Say("Replaced. Save and send it in step 4.");
            }), true));
        }))));
        body.Children.Add(other);
        body.Children.Add(preview);
        body.Children.Add(Muted("To undo: Changes › Revert everything"));
        body.Children.Add(Log("transfer"));
        return card;
    }

    // ---------- Convert ----------

    private async Task<FrameworkElement> ConvertTab()
    {
        var page = new StackPanel { Spacing = 12 };
        var open = _info.At("platform").S();
        if (open != "pc")
        {
            var (card, body) = Card("Make a PC port save", Pill("experimental", "Warn"));
            body.Children.Add(Text("Makes an autosave for the PC port from this save"));
            foreach (var w in (await SaveTool.GetAsync("/api/pc/warnings")).Each())
                body.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.S() });
            var saves = _app.At("pc").At("saves").Each().ToList();
            var auto = saves.FirstOrDefault(x => x.At("autosave").B());
            var install = Btn("Put it in the PC port", () => WritePcAsync("install", null, "convert"), true);
            install.IsEnabled = saves.Count > 0;
            body.Children.Add(Row(false, install, Muted(saves.Count == 0 ? "No PC port saves on this PC yet: save it to a folder instead."
                : auto != null ? $"Your PC autosave is at version {auto.At("version").S()}; this becomes the next one." : "")));
            body.Children.Add(Btn("Save it to a folder instead…", async () => { if (await PickFolderAsync() is { } f) await WritePcAsync("export", f, "convert"); }));
            body.Children.Add(Muted("Close the game and darner first. Your current PC save stays."));
            body.Children.Add(Log("convert"));
            page.Children.Add(card);
        }
        if (open != "ps5")
        {
            var (card, body) = Card("Make a PS5 save", Pill("experimental", "Warn"));
            body.Children.Add(Text("Pick the PS5 save that takes this save's progress:"));
            var files = Ps5Files.ToList();
            var decrypted = (await SaveTool.GetAsync("/api/transfer/sources")).Each().Where(x => x.At("platform").S() == "ps5").ToList();
            if (files.Count + decrypted.Count == 0)
                body.Children.Add(Muted("No PS5 save on this PC yet. Switch to PlayStation 5 at the top and download your save in step 2 first."));
            foreach (var f in files)
            {
                var kind = KindName(f.At("kind").S());
                body.Children.Add(Item(kind + (f.At("title").S() is { Length: > 0 } t ? " · " + t : ""), "Downloaded from your PS5 · can be sent back", Btn("Use this one", async () =>
                {
                    if (!await App.ConfirmAsync($"Use your PS5 {kind.ToLowerInvariant()}?",
                        "Nothing is sent to the PS5 until step 4", "Continue")) return;
                    await RunJobAsync("/api/pc/to-ps5", new { target = f.At("path").S(), library = true }, "Making a PS5 save…", async ok =>
                    {
                        if (!ok) return;
                        await OpenedAsync();
                        Say("Your PS5 save now holds this progress. Send it in step 4.");
                    });
                }, true)));
            }
            foreach (var x in decrypted)
                body.Children.Add(Item(x.At("title").S(), $"Decrypted PS5 save · saved {x.At("saved").S()} · gives a decrypted ZIP only", Btn("Use this one", () => Try(async () =>
                {
                    if (!await App.ConfirmAsync("Use this PS5 save?", "The open save's progress goes into it.", "Continue")) return;
                    await SaveTool.PostAsync("/api/pc/to-ps5", new { target = x.At("path").S(), library = false });
                    await OpenedAsync();
                    Say("Done. The result is a decrypted PS5 save.");
                }))));
            body.Children.Add(Muted("A manual save slot is larger than the autosave, so use one if the autosave is too small."));
            page.Children.Add(card);
        }
        return page;
    }
}
