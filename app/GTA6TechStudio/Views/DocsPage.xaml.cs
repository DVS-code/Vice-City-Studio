using System.Text.RegularExpressions;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

/// <param name="Name">the file's name without its number</param>
public sealed record DocTopic(string Name, string Title, string Text);

/// <summary>The documents in docs, which lie beside the program: Markdown with headings, lists, bold, code, blocks of code and links.</summary>
public sealed partial class DocsPage : Page
{
    private static List<DocTopic>? _all;

    private static List<DocTopic> All => _all ??= Read();

    private static List<DocTopic> Read()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "docs");
        if (!Directory.Exists(folder)) return new();
        return Directory.GetFiles(folder, "*.md").OrderBy(f => f, StringComparer.OrdinalIgnoreCase).Select(f =>
        {
            var text = File.ReadAllText(f);
            var title = Regex.Match(text, @"^# (.+)$", RegexOptions.Multiline).Groups[1].Value.Trim();
            return new DocTopic(Regex.Replace(Path.GetFileNameWithoutExtension(f), "^[0-9]+-", ""), title, text);
        }).ToList();
    }

    public DocsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        Topics.ItemsSource = All;
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e.Parameter is string { Length: > 0 } name && All.FirstOrDefault(t => t.Name == name) is { } topic)
        {
            Search.Text = "";
            Topics.ItemsSource = All;
            Topics.SelectedItem = topic;
        }
        else if (Topics.SelectedItem == null) Topics.SelectedItem = All.FirstOrDefault();
    }

    private void Search_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        var words = sender.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var found = All.Where(t => words.All(w => t.Text.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
        var now = Topics.SelectedItem;
        Topics.ItemsSource = found;
        Topics.SelectedItem = found.Contains(now) ? now : found.FirstOrDefault();
    }

    private void Topics_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (Topics.SelectedItem is not DocTopic t) return;
        Body.Blocks.Clear();
        foreach (var p in Blocks(t.Text)) Body.Blocks.Add(p);
        Scroller.ChangeView(0, 0, null, true);
    }

    private IEnumerable<Paragraph> Blocks(string text)
    {
        Paragraph? code = null;
        foreach (var raw in text.ReplaceLineEndings("\n").Split('\n'))
        {
            var line = raw.TrimEnd();
            if (line.StartsWith("```"))
            {
                if (code != null) yield return code;
                code = code != null ? null : new Paragraph { Margin = new Thickness(22, 2, 0, 14), FontFamily = new FontFamily("Consolas"), FontSize = 13, LineHeight = 19 };
                continue;
            }
            if (code != null)
            {
                if (code.Inlines.Count > 0) code.Inlines.Add(new LineBreak());
                code.Inlines.Add(new Run { Text = line });
                continue;
            }
            if (line.Length == 0) continue;
            var p = new Paragraph { Margin = new Thickness(0, 0, 0, 10) };
            if (Regex.Match(line, "^(#{1,3}) (.+)$") is { Success: true } h)
            {
                int level = h.Groups[1].Length;
                p.FontSize = level == 1 ? 26 : level == 2 ? 19 : 16;
                p.LineHeight = level == 1 ? 34 : 27;
                p.FontWeight = FontWeights.SemiBold;
                p.Margin = new Thickness(0, level == 1 ? 0 : 14, 0, 8);
                line = h.Groups[2].Value;
            }
            else if (Regex.Match(line, @"^(\s*)([-*]|\d+\.) (.+)$") is { Success: true } i)
            {
                int indent = 22 + i.Groups[1].Length * 10;
                p.Margin = new Thickness(indent, 0, 0, 5);
                p.TextIndent = -20;
                p.Inlines.Add(new Run { Text = (i.Groups[2].Value is "-" or "*" ? "•" : i.Groups[2].Value) + " " });
                line = i.Groups[3].Value;
            }
            Inlines(p.Inlines, line);
            yield return p;
        }
    }

    private void Inlines(InlineCollection to, string text)
    {
        foreach (var part in Regex.Split(text, @"(\*\*.+?\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))"))
        {
            if (part.Length == 0) continue;
            if (part.StartsWith("**")) to.Add(new Run { Text = part[2..^2], FontWeight = FontWeights.SemiBold });
            else if (part[0] == '`') to.Add(new Run { Text = part[1..^1], FontFamily = new FontFamily("Consolas"), Foreground = (Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"] });
            else if (Regex.Match(part, @"^\[([^\]]+)\]\(([^)]+)\)$") is { Success: true } link)
            {
                var a = new Hyperlink();
                a.Inlines.Add(new Run { Text = link.Groups[1].Value });
                var target = link.Groups[2].Value;
                if (target.StartsWith("http")) a.NavigateUri = new Uri(target);
                else a.Click += (_, _) => Topics.SelectedItem = All.FirstOrDefault(t => t.Name == Regex.Replace(Path.GetFileNameWithoutExtension(target), "^[0-9]+-", "")) ?? Topics.SelectedItem;
                to.Add(a);
            }
            else to.Add(new Run { Text = part });
        }
    }
}
