using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace GTA6TechStudio.Services;

/// <summary>What a press on a button does. Kinds: game (as the game has it), screen, page, url, lua, run, close, none.</summary>
public sealed record ButtonAct(string Kind, string Value = "", bool Close = false);

/// <summary>The buttons of a menu: elements with a behavior that a press of the select button starts.</summary>
public static class MenuButtons
{
    private static readonly string[] Ops = { "CodeEventOp", "ScriptEventOp", "GenericOp", "FlowOp", "SubscreenLink" };

    /// <summary>The link that leads from the pause menu back into the game.</summary>
    public const string ExitLink = "exit_to_game";

    /// <summary>An event a mod's button sends has a name that starts with this.</summary>
    public const string Prefix = "VCS_";

    private static IEnumerable<XElement> Behaviors(XElement node) =>
        node.Element("BehaviorSet")?.Element("Behaviors")?.Elements("Item").Where(b => b.Attribute("type")?.Value is "uiScreenSelectableBehavior" or "uiScreenHotkeyBehavior") ?? Enumerable.Empty<XElement>();

    private static XElement? Press(XElement node) =>
        Behaviors(node).FirstOrDefault(b => b.Element("Message")?.Value == "rage__fwuiInputMessageAccept" && b.Element("Enabled")?.Attribute("value")?.Value.EndsWith("false") != true);

    /// <summary>The button an element belongs to: itself, or the nearest around it.</summary>
    public static MenuNode? Of(MenuNode? n)
    {
        for (; n != null; n = n.Parent)
            if (Press(n.Xml) != null) return n;
        return null;
    }

    public static ButtonAct Read(MenuNode button, MenuNode? stock, IReadOnlyDictionary<string, ModAction> actions)
    {
        var b = Press(button.Xml)!;
        var link = b.Element("FlowOp")?.Element("Link")?.Value;
        if (b.Element("ScriptEventOp")?.Element("HashParameter")?.Value is { } name && name.StartsWith(Prefix) && actions.TryGetValue(name, out var a)) return new(a.Kind, a.Value, link == ExitLink);
        if (stock != null && Press(stock.Xml) is { } was && Same(b, was)) return new("game");
        if (b.Element("SubscreenLink")?.Value is { Length: > 0 } page) return new("page", page);
        if (link == ExitLink) return new("close");
        if (link is { Length: > 0 }) return new("screen", link);
        return b.Elements().Any(e => Ops.Contains(e.Name.LocalName) && Does(e)) ? new("game") : new("none");
    }

    /// <summary>Whether an operation does anything: many are there with nothing in them.</summary>
    private static bool Does(XElement op) => op.Name.LocalName switch
    {
        "ScriptEventOp" => op.Element("EventChannel")?.Value is { } c && c != "0",
        "CodeEventOp" => op.Elements().Any(e => e.Name.LocalName != "EventData" || e.HasElements),
        _ => true
    };

    private static bool Same(XElement a, XElement b) => Ops.All(o => Text(a.Element(o)) == Text(b.Element(o)));

    private static string Text(XElement? e) => e == null ? "" : Regex.Replace(e.ToString(), @"\s+", "");

    /// <summary>Gives a button something else to do. <paramref name="name"/> is the event's, for what the mod loader does.</summary>
    public static void Write(MenuNode button, ButtonAct act, MenuNode? stock, string name)
    {
        var b = Press(button.Xml)!;
        b.Elements().Where(e => Ops.Contains(e.Name.LocalName)).Remove();
        var before = b.Elements().FirstOrDefault(e => e.Name.LocalName is "HintText" or "HintVisible" or "Message");
        void Put(XElement e)
        {
            if (before != null && e.Name.LocalName != "SubscreenLink") before.AddBeforeSelf(e);
            else b.Add(e);
        }
        XElement Script(string channel, string? hash) => new("ScriptEventOp", new XElement("EventChannel", channel), hash == null ? null : new XElement("HashParameter", hash));
        switch (act.Kind)
        {
            case "game":
                if (stock != null && Press(stock.Xml) is { } was)
                    foreach (var e in was.Elements().Where(e => Ops.Contains(e.Name.LocalName))) Put(new XElement(e));
                break;
            case "screen" or "close":
                Put(Script("0", null));
                Put(new XElement("FlowOp", new XElement("Link", act.Kind == "close" ? ExitLink : act.Value)));
                break;
            case "page":
                Put(Script("0", null));
                Put(new XElement("SubscreenLink", act.Value));
                break;
            case "url" or "lua" or "run":
                Put(Script("PAUSE_MENU", name));
                if (act.Close) Put(new XElement("FlowOp", new XElement("Link", ExitLink)));
                break;
            default:
                Put(Script("0", null));
                break;
        }
    }

    private static Dictionary<string, List<string>>? _links;

    /// <summary>The screens a menu's buttons can lead to: the links of the flow that shows it.</summary>
    public static async Task<List<string>> LinksAsync(MenuFileRow? row, MenuDocument doc)
    {
        _links ??= await Task.Run(() =>
        {
            var all = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
            foreach (var f in Directory.EnumerateFiles(MenuFiles.StockFolder, "*.xml", SearchOption.AllDirectories))
            {
                var text = File.ReadAllText(f);
                if (!text.Contains("<SceneName>") || !text.Contains("<LinkMap>")) continue;
                foreach (var scene in XDocument.Parse(text).Descendants("SceneName"))
                {
                    if (scene.Parent?.Parent?.Element("LinkMap") is not { } map) continue;
                    if (!all.TryGetValue(scene.Value, out var links)) all[scene.Value] = links = new();
                    links.AddRange(map.Elements("Item").Select(i => i.Attribute("key")?.Value ?? "").Where(k => k.Length > 0 && !links.Contains(k)));
                }
            }
            return all;
        });
        var list = new List<string>();
        if (row != null && _links.TryGetValue(Path.ChangeExtension(row.Detail, null), out var own)) list.AddRange(own);
        list.AddRange(doc.Nodes.SelectMany(n => Behaviors(n.Xml)).Select(b => b.Element("FlowOp")?.Element("Link")?.Value).Where(l => l is { Length: > 0 })!);
        return list.Distinct().ToList();
    }

    /// <summary>The pages within the menu that its buttons open.</summary>
    public static List<string> Pages(MenuDocument doc) =>
        doc.Nodes.SelectMany(n => Behaviors(n.Xml)).Select(b => b.Element("SubscreenLink")?.Value).Where(l => l is { Length: > 0 } && !l.StartsWith("fwui")).Select(l => l!).Distinct().ToList();

    /// <summary>A link's name in words: to_photo_mode is "Photo mode".</summary>
    public static string Words(string link) => link switch
    {
        "to_game_save" => "Save game", "to_game_load" => "Load game", "to_game_new" => "New game", "to_game_exit" => "Quit to desktop",
        "to_mission_quit" => "Quit mission", "to_store" => "Store", "exit" or "back" => "Back", _ => Plain(link)
    };

    private static string Plain(string link)
    {
        var s = Regex.Replace(link, "^(to_|SS_|goto_)", "", RegexOptions.IgnoreCase);
        s = Regex.Replace(s.Replace('_', ' '), "(?<=[a-z0-9])(?=[A-Z])", " ").Trim().ToLowerInvariant();
        return s.Length == 0 ? link : char.ToUpperInvariant(s[0]) + s[1..];
    }
}
