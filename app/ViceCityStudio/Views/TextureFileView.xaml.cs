using CommunityToolkit.Mvvm.ComponentModel;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>A texture of the game and the picture put in its place.</summary>
public sealed class TextureTile : ObservableObject
{
    private string? _edit;
    private BitmapImage? _picture;

    public string Name { get; init; } = "";
    public string Stock { get; init; } = "";
    public uint Width { get; init; }
    public uint Height { get; init; }
    public string Size => $"{Width} × {Height}";

    /// <summary>The PNG that replaces the game's, when there is one.</summary>
    public string? Edit
    {
        get => _edit;
        set { if (SetProperty(ref _edit, value)) { _picture = null; OnPropertyChanged(nameof(Picture)); OnPropertyChanged(nameof(Dot)); } }
    }

    public double Dot => Edit != null ? 1 : 0;

    // made when a tile comes into view
    public BitmapImage Picture => _picture ??= new BitmapImage(new Uri(Edit ?? Stock)) { DecodePixelWidth = (int)Math.Min(Width, 280), CreateOptions = BitmapCreateOptions.IgnoreImageCache };
}

/// <summary>The pictures of a texture dictionary or store.</summary>
public sealed partial class TextureFileView : UserControl, IFileView
{
    public GameFile File { get; }
    public bool Changed { get; private set; }
    public event Action? StateChanged;

    private readonly List<TextureTile> _tiles = new();
    private readonly HashSet<TextureTile> _edited = new();
    private readonly Dictionary<TextureTile, string?> _revisions = new();
    private readonly Stack<(TextureTile Tile, string? Was)> _undo = new(), _redo = new();

    /// <summary>A texture store holds thousands of pictures without their names: each is opened by its name.</summary>
    private bool IsStore => File.Entry.EndsWith(".ttpf", StringComparison.OrdinalIgnoreCase);

    public TextureFileView(GameFile file)
    {
        File = file;
        InitializeComponent();
        if (IsStore) SearchBox.PlaceholderText = "Texture name, then Enter";
        EmptyText.Text = IsStore ? "Type the name of a texture" : "No textures";
    }

    public async Task LoadAsync()
    {
        if (!IsStore)
            foreach (var f in Directory.EnumerateFiles(File.Stock, "*.png").Order(StringComparer.OrdinalIgnoreCase)) await AddAsync(f);
        else if (Directory.Exists(File.In(EditMod.Folder)))
            foreach (var f in Directory.EnumerateFiles(File.In(EditMod.Folder), "*.png")) await OpenTextureAsync(Path.GetFileNameWithoutExtension(f));
        Filter();
    }

    private async Task<TextureTile> AddAsync(string stock)
    {
        var name = Path.GetFileNameWithoutExtension(stock);
        var (w, h) = await Pictures.SizeAsync(stock);
        var mine = Path.Combine(File.In(EditMod.Folder), name + ".png");
        var tile = new TextureTile { Name = name, Stock = stock, Width = w, Height = h, Edit = System.IO.File.Exists(mine) ? mine : null };
        _tiles.Add(tile);
        _revisions[tile] = GameFile.Revision(mine);
        return tile;
    }

    /// <summary>Opens one texture of a store by its name. Null when the store has none of that name.</summary>
    public async Task<TextureTile?> OpenTextureAsync(string name)
    {
        if (_tiles.FirstOrDefault(t => t.Name.Equals(name, StringComparison.OrdinalIgnoreCase)) is { } have) return have;
        return await GameFiles.StoreTextureAsync(File.Entry, name) is { } png ? await AddAsync(png) : null;
    }

    private void Filter()
    {
        var words = IsStore ? "" : SearchBox.Text.Trim();
        var rows = _tiles.Where(t => t.Name.Contains(words, StringComparison.OrdinalIgnoreCase)).ToList();
        Tiles.ItemsSource = rows;
        EmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        InfoText.Text = rows.Count == 0 ? "" : $"{rows.Count:N0} textures";
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (!IsStore) Filter();
    }

    private async void SearchBox_QuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        if (!IsStore || args.QueryText.Trim().Length == 0) return;
        InfoText.Text = "Opening…";
        var tile = await OpenTextureAsync(args.QueryText.Trim());
        Filter();
        if (tile == null) InfoText.Text = $"No texture called {args.QueryText.Trim()}";
        else { Tiles.SelectedItem = tile; Tiles.ScrollIntoView(tile); }
    }

    private TextureTile? Selected => Tiles.SelectedItem as TextureTile;

    private void Tiles_SelectionChanged(object sender, SelectionChangedEventArgs e) => UpdateButtons();

    private void UpdateButtons()
    {
        ReplaceButton.IsEnabled = ExportButton.IsEnabled = Selected != null;
        ResetButton.IsEnabled = Selected?.Edit != null;
    }

    private async void Replace_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is { } tile && await Pictures.PickAsync() is { } file) await PutAsync(tile, file);
    }

    /// <summary>Puts a picture in place of a texture.</summary>
    public async Task PutAsync(TextureTile tile, string file)
    {
        try
        {
            var to = Path.Combine(App.Settings.WorkFolder, "files", "pictures", $"{tile.Name}-{Guid.NewGuid():N}.png");
            await Pictures.FitAsync(file, to, tile.Width, tile.Height);
            Set(tile, to);
            InfoText.Text = "";
        }
        catch (Exception ex)
        {
            App.Log($"picture {file}: {ex}");
            InfoText.Text = $"{Path.GetFileName(file)} can't be read as a picture";
        }
    }

    private void Set(TextureTile tile, string? edit)
    {
        _undo.Push((tile, tile.Edit));
        _redo.Clear();
        tile.Edit = edit;
        _edited.Add(tile);
        Changed = true;
        UpdateButtons();
        StateChanged?.Invoke();
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is { Edit: not null } tile) Set(tile, null);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is not { } tile) return;
        var picker = new FileSavePicker { SuggestedFileName = tile.Name };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("PNG picture", new[] { ".png" });
        if (await picker.AskFileAsync() is { } to) System.IO.File.Copy(tile.Edit ?? tile.Stock, to.Path, true);
    }

    private void Tiles_DragOver(object sender, DragEventArgs e)
    {
        if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
        e.AcceptedOperation = DataPackageOperation.Copy;
        e.DragUIOverride.Caption = "Replace the texture";
    }

    private async void Tiles_Drop(object sender, DragEventArgs e)
    {
        if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
        var tile = (e.OriginalSource as FrameworkElement)?.DataContext as TextureTile ?? Selected;
        var items = await e.DataView.GetStorageItemsAsync();
        foreach (var f in items.OfType<StorageFile>())
            // pictures named as textures go to those, one alone goes where it was dropped
            if ((_tiles.FirstOrDefault(t => t.Name.Equals(Path.GetFileNameWithoutExtension(f.Name), StringComparison.OrdinalIgnoreCase)) ?? (items.Count == 1 ? tile : null)) is { } to)
                await PutAsync(to, f.Path);
    }

    public async Task SaveAsync()
    {
        var folder = File.In(EditMod.Folder);
        var edits = _edited.Select(tile => (Tile: tile, tile.Edit, Path: Path.Combine(folder, tile.Name + ".png"))).ToList();
        foreach (var edit in edits) GameFile.CheckRevision(edit.Path, _revisions[edit.Tile]);
        // undo may still want the picture this writes over
        foreach (var (_, source, at) in edits)
            if (!at.Equals(source, StringComparison.OrdinalIgnoreCase) && System.IO.File.Exists(at) && _undo.Concat(_redo).Any(s => at.Equals(s.Was, StringComparison.OrdinalIgnoreCase)))
            {
                var copy = Path.Combine(Directory.CreateDirectory(Path.Combine(App.Settings.WorkFolder, "files", "pictures")).FullName, $"{Path.GetFileNameWithoutExtension(at)}-{Guid.NewGuid():N}.png");
                System.IO.File.Copy(at, copy);
                foreach (var steps in new[] { _undo, _redo })
                {
                    var all = steps.Reverse().Select(s => at.Equals(s.Was, StringComparison.OrdinalIgnoreCase) ? (s.Tile, copy) : s).ToList();
                    steps.Clear();
                    all.ForEach(steps.Push);
                }
            }
        await Task.Run(() =>
        {
            foreach (var (_, source, at) in edits)
            {
                if (source == null) { if (System.IO.File.Exists(at)) System.IO.File.Delete(at); }
                else if (!source.Equals(at, StringComparison.OrdinalIgnoreCase)) { Directory.CreateDirectory(folder); System.IO.File.Copy(source, at, true); }
            }
        });
        if (Directory.Exists(folder) && !Directory.EnumerateFileSystemEntries(folder).Any()) Directory.Delete(folder);
        foreach (var edit in edits)
        {
            _revisions[edit.Tile] = GameFile.Revision(edit.Path);
            if (edit.Tile.Edit == edit.Edit) _edited.Remove(edit.Tile);
        }
        Changed = _edited.Count != 0;
        StateChanged?.Invoke();
    }

    private void Step(Stack<(TextureTile Tile, string? Was)> from, Stack<(TextureTile Tile, string? Was)> to)
    {
        if (!from.TryPop(out var s)) return;
        to.Push((s.Tile, s.Tile.Edit));
        s.Tile.Edit = s.Was;
        _edited.Add(s.Tile);
        Changed = true;
        UpdateButtons();
        StateChanged?.Invoke();
    }

    public void Undo() => Step(_undo, _redo);
    public void Redo() => Step(_redo, _undo);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public void Find() => SearchBox.Focus(FocusState.Programmatic);
}
