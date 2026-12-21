using CommunityToolkit.Mvvm.ComponentModel;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>One text of the game: its label and the words shown for it.</summary>
public sealed class TextRow : ObservableObject
{
    private string _words = "";
    public string Label { get; init; } = "";
    /// <summary>the game's own words</summary>
    public string Stock { get; init; } = "";

    public string Words
    {
        get => _words;
        set { if (SetProperty(ref _words, value)) { OnPropertyChanged(nameof(Line)); OnPropertyChanged(nameof(Dot)); } }
    }

    public string Line => Words.ReplaceLineEndings(" ");
    public bool Changed => Words != Stock;
    public double Dot => Changed ? 1 : 0;
}

/// <summary>A text table of the game: search it, change the words.</summary>
public sealed partial class TableFileView : UserControl, IFileView
{
    public GameFile File { get; }
    public bool Changed { get; private set; }
    public event Action? StateChanged;

    private List<TextRow> _rows = new();
    private TextRow? _row;
    private bool _filling;
    private string? _revision;
    private readonly Stack<(TextRow Row, string Was)> _undo = new(), _redo = new();

    public TableFileView(GameFile file)
    {
        File = file;
        InitializeComponent();
    }

    public async Task LoadAsync()
    {
        var stock = await GameFiles.ReadTableAsync(File.Stock);
        var mine = File.In(EditMod.Folder);
        _revision = GameFile.Revision(mine);
        var edits = System.IO.File.Exists(mine) ? await GameFiles.ReadTableAsync(mine) : new();
        _rows = stock.Select(t => new TextRow { Label = t.Key, Stock = t.Value, Words = edits.GetValueOrDefault(t.Key, t.Value) }).ToList();
        Filter();
    }

    private void Filter()
    {
        var words = SearchBox.Text.Trim();
        var rows = _rows.Where(r => (ChangedOnly.IsChecked != true || r.Changed) &&
            (words.Length == 0 || r.Words.Contains(words, StringComparison.CurrentCultureIgnoreCase) || r.Label.Contains(words, StringComparison.OrdinalIgnoreCase))).ToList();
        Rows.ItemsSource = rows;
        CountText.Text = $"{rows.Count:N0} of {_rows.Count:N0}";
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Filter();
    private void ChangedOnly_Click(object sender, RoutedEventArgs e) => Filter();

    private void Rows_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        _row = Rows.SelectedItem as TextRow;
        EditPane.Visibility = _row == null ? Visibility.Collapsed : Visibility.Visible;
        Show();
    }

    private void Show()
    {
        if (_row == null) return;
        _filling = true;
        WordBox.Text = _row.Words.ReplaceLineEndings("\r");
        ResetButton.IsEnabled = _row.Changed;
        _filling = false;
    }

    private void WordBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_row == null || _filling) return;
        // a text box gives \r for a new line; the game's own texts have \n
        Set(_row, WordBox.Text.ReplaceLineEndings("\n"));
        ResetButton.IsEnabled = _row.Changed;
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (_row == null) return;
        Set(_row, _row.Stock);
        Show();
    }

    private void Set(TextRow row, string words)
    {
        if (row.Words == words) return;
        // typing on in one text is one step back
        if (_undo.Count == 0 || _undo.Peek().Row != row || _redo.Count > 0) _undo.Push((row, row.Words));
        _redo.Clear();
        row.Words = words;
        Changed = true;
        StateChanged?.Invoke();
    }

    /// <summary>Changes one text, found by its label.</summary>
    public bool Set(string label, string words)
    {
        if (_rows.FirstOrDefault(r => r.Label.Equals(label, StringComparison.OrdinalIgnoreCase)) is not { } row) return false;
        Set(row, words);
        return true;
    }

    public async Task SaveAsync()
    {
        var changed = _rows.Where(r => r.Changed).ToList();
        var path = File.In(EditMod.Folder);
        GameFile.CheckRevision(path, _revision);
        if (changed.Count == 0) EditMod.Revert(File);
        else await GameFiles.WriteTableAsync(File.In(EditMod.Folder), changed.Select(r => KeyValuePair.Create(r.Label, r.Words)));
        _revision = GameFile.Revision(path);
        Changed = false;
        StateChanged?.Invoke();
    }

    private void Step(Stack<(TextRow Row, string Was)> from, Stack<(TextRow Row, string Was)> to)
    {
        if (!from.TryPop(out var s)) return;
        to.Push((s.Row, s.Row.Words));
        s.Row.Words = s.Was;
        Changed = true;
        if (Rows.ItemsSource is List<TextRow> rows && rows.Contains(s.Row)) { Rows.SelectedItem = s.Row; Rows.ScrollIntoView(s.Row); }
        Show();
        StateChanged?.Invoke();
    }

    public void Undo() => Step(_undo, _redo);
    public void Redo() => Step(_redo, _undo);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public void Find() => SearchBox.Focus(FocusState.Programmatic);
}
