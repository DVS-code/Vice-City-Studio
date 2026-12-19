using System.Text;
using System.Text.Json;
using System.Xml;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using WinUIEditor;

namespace GTA6TechStudio.Views;

/// <summary>XML and plain text of a game file, in a code editor.</summary>
public sealed partial class CodeFileView : UserControl, IFileView
{
    public GameFile File { get; }
    public bool Changed { get; private set; }
    public event Action? StateChanged;

    private Editor E => Code.Editor;
    private readonly bool _xml;

    public CodeFileView(GameFile file)
    {
        File = file;
        InitializeComponent();
        _xml = file.Form == ".xml" || Path.GetExtension(file.Entry).ToLowerInvariant() is ".xml" or ".meta";
        Code.HighlightingLanguage = _xml ? "xml" : Path.GetExtension(file.Entry).ToLowerInvariant() == ".json" ? "json" : "plaintext";
        Code.ActualThemeChanged += (_, _) => { };
    }

    private string? _revision;
    public async Task LoadAsync()
    {
        var mine = File.In(EditMod.Folder);
        _revision = GameFile.Revision(mine);
        Load(await System.IO.File.ReadAllTextAsync(System.IO.File.Exists(mine) ? mine : File.Stock));
        E.UpdateUI += (_, _) => StateChanged?.Invoke();
        E.SavePointLeft += (_, _) => { Changed = true; StateChanged?.Invoke(); };
        E.SavePointReached += (_, _) => { Changed = false; StateChanged?.Invoke(); };
    }

    private void Load(string text)
    {
        E.SetText(text);
        E.EmptyUndoBuffer();
        E.SetSavePoint();
        Changed = false;
    }

    private string SelectedText { get { E.TargetFromSelection(); return E.GetTargetText(); } }

    public string Text
    {
        get => E.GetText(E.Length);
        set { E.TargetWholeDocument(); E.ReplaceTarget(Encoding.UTF8.GetByteCount(value), value); }
    }

    public async Task SaveAsync()
    {
        var text = Text;
        if (_xml && Check(text) is { } bad) throw new ToolException(bad);
        var at = File.In(EditMod.Folder);
        GameFile.CheckRevision(at, _revision);
        Directory.CreateDirectory(Path.GetDirectoryName(at)!);
        await System.IO.File.WriteAllTextAsync(at, text, new UTF8Encoding(false));
        _revision = GameFile.Revision(at);
        E.SetSavePoint();
        Changed = false;
        StateChanged?.Invoke();
    }

    /// <summary>What is wrong with the XML, after going to the place. Null when it is well formed.</summary>
    private string? Check(string text)
    {
        try
        {
            using var r = XmlReader.Create(new StringReader(text), new XmlReaderSettings { DtdProcessing = DtdProcessing.Ignore, ConformanceLevel = ConformanceLevel.Document });
            while (r.Read()) { }
            return null;
        }
        catch (XmlException ex)
        {
            E.GotoLine(Math.Max(0, ex.LineNumber - 1));
            E.ScrollCaret();
            return ex.Message;
        }
    }

    public void Undo() => E.Undo();
    public void Redo() => E.Redo();
    public bool CanUndo => E.CanUndo();
    public bool CanRedo => E.CanRedo();

    // ---- find and replace ----

    public void Find()
    {
        FindBox.Focus(FocusState.Programmatic);
        FindBox.SelectAll();
    }

    /// <summary>Looks for the words from a position on (or back from it), around the end of the text. False when they aren't there.</summary>
    private bool Seek(bool back, long from)
    {
        var what = FindBox.Text;
        if (what.Length == 0) return false;
        long bytes = Encoding.UTF8.GetByteCount(what), length = E.Length;
        E.SearchFlags = FindOption.None;
        foreach (var (a, b) in back ? new[] { (from, 0L), (length, from) } : new[] { (from, length), (0L, from) })
        {
            E.SetTargetRange(a, b);
            if (E.SearchInTarget(bytes, what) < 0) continue;
            E.SetSel(E.TargetStart, E.TargetEnd);
            E.ScrollCaret();
            FoundText.Text = $"Line {E.LineFromPosition(E.TargetStart) + 1:N0}";
            return true;
        }
        FoundText.Text = "Not found";
        return false;
    }

    private void Previous_Click(object sender, RoutedEventArgs e) => Seek(true, E.SelectionStart);
    private void Next_Click(object sender, RoutedEventArgs e) => Seek(false, E.SelectionEnd);

    private void FindBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (FindBox.Text.Length == 0) FoundText.Text = "";
        else Seek(false, E.SelectionStart);
    }

    private void FindBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key != Windows.System.VirtualKey.Enter) return;
        e.Handled = true;
        Seek(false, E.SelectionEnd);
    }

    private void Replace_Click(object sender, RoutedEventArgs e)
    {
        if (string.Equals(SelectedText, FindBox.Text, StringComparison.OrdinalIgnoreCase) && FindBox.Text.Length > 0) E.ReplaceSel(ReplaceBox.Text);
        Seek(false, E.SelectionEnd);
    }

    private void ReplaceAll_Click(object sender, RoutedEventArgs e) => FoundText.Text = $"{ReplaceAll(FindBox.Text, ReplaceBox.Text):N0} replaced";

    public int ReplaceAll(string what, string by)
    {
        if (what.Length == 0) return 0;
        long bytes = Encoding.UTF8.GetByteCount(what), put = Encoding.UTF8.GetByteCount(by), from = 0;
        int n = 0;
        E.SearchFlags = FindOption.None;
        E.BeginUndoAction();
        while (true)
        {
            E.SetTargetRange(from, E.Length);
            if (E.SearchInTarget(bytes, what) < 0) break;
            E.ReplaceTarget(put, by);
            from = E.TargetEnd;
            n++;
        }
        E.EndUndoAction();
        return n;
    }
}
