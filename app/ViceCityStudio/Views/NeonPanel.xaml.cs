using System.Diagnostics;
using System.Text.RegularExpressions;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.Neon;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.System;

namespace GTA6TechStudio.Views;

/// <summary>The side chat with Neon: the key, the saved chats, what was said and done, and the questions only the user answers.</summary>
public sealed partial class NeonPanel : UserControl
{
    public static NeonPanel? Current { get; private set; }

    /// <summary>The question to the user, above everything, also above a window of the app that is open.</summary>
    private readonly Popup _question = new();

    /// <summary>The frame around what Neon uses.</summary>
    private static readonly Popup Mark = new() { IsHitTestVisible = false };

    internal static bool Owns(Popup popup) => ReferenceEquals(popup, Mark) || ReferenceEquals(popup, Current?._question);

    private NeonChat _chat = null!;
    private RichTextBlock? _writing;
    private string _written = "";
    private bool _filling;

    public NeonPanel()
    {
        InitializeComponent();
        Current = this;
        _filling = true;
        foreach (var m in NeonModel.All) ModelBox.Items.Add(m);
        ModelBox.SelectedItem = NeonModel.Of(App.Settings.NeonModel);
        _filling = false;
        Loaded += (_, _) =>
        {
            _question.XamlRoot = Mark.XamlRoot = XamlRoot;
            if (_chat == null) Show(NeonChat.New(NeonModel.Of(App.Settings.NeonModel), AskAsync));
            if (NeonKey.Read() == null) ShowKey();
        };
    }

    internal void Refocus() => InputBox.Focus(FocusState.Programmatic);

    // ---------- what is shown ----------

    private void Only(UIElement view)
    {
        foreach (var v in new UIElement[] { KeyView, ChatsView, ChatView }) v.Visibility = ReferenceEquals(v, view) ? Visibility.Visible : Visibility.Collapsed;
        Foot.Visibility = ReferenceEquals(view, ChatView) ? Visibility.Visible : Visibility.Collapsed;
    }

    private void Show(NeonChat chat)
    {
        if (_chat != null)
        {
            _chat.Added -= Add;
            _chat.Writing -= Write;
            _chat.Doing -= Doing;
            _chat.KeyWrong -= ShowKey;
        }
        _chat = chat;
        chat.Added += Add;
        chat.Writing += Write;
        chat.Doing += Doing;
        chat.KeyWrong += ShowKey;
        Talk.Children.Clear();
        _writing = null;
        if (chat.Lines.Count == 0) Hello();
        foreach (var line in chat.Lines) Add(line);
        Only(ChatView);
        Update();
    }

    private void Update()
    {
        TitleText.Text = _chat.Title;
        CostText.Text = $"${_chat.Cost:0.00}";
        NewButton.IsEnabled = ChatsButton.IsEnabled = !_chat.Running;
        UndoButton.Visibility = NeonChat.Before.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        UndoButton.IsEnabled = !_chat.Running;
        // a chat keeps the model it began with
        ModelBox.IsEnabled = _chat.Lines.Count == 0;
        _filling = true;
        ModelBox.SelectedItem = _chat.Model;
        _filling = false;
        SendButton.Content = _chat.Running ? "Stop" : "Send";
        WorkRow.Visibility = _chat.Running ? Visibility.Visible : Visibility.Collapsed;
    }

    private void Hello()
    {
        Talk.Children.Add(new TextBlock { Text = "Hi, I'm Neon. I work in the tabs while you watch, and ask before anything risky.", TextWrapping = TextWrapping.Wrap });
        foreach (var idea in new[] { "What can you do?", "Make a new mod and lower a car in it", "Which mods have I installed?", "Open a report about a problem" })
        {
            var b = new Button { Content = idea, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left };
            b.Click += (_, _) => { InputBox.Text = idea; InputBox.SelectionStart = idea.Length; Refocus(); };
            Talk.Children.Add(b);
        }
    }

    private static Brush Brush(string name) => (Brush)Application.Current.Resources[name];

    private void Add(NeonLine line)
    {
        if (_chat.Lines.Count == 1) Talk.Children.Clear();
        switch (line.Who)
        {
            case "you":
                Talk.Children.Add(new Border
                {
                    Background = Brush("AccentFillColorDefaultBrush"), CornerRadius = new(10), Padding = new(12, 7, 12, 8), Margin = new(40, 4, 0, 4), HorizontalAlignment = HorizontalAlignment.Right,
                    Child = Said(line)
                });
                break;
            case "neon":
                var said = new RichTextBlock { TextWrapping = TextWrapping.Wrap };
                Fill(said, line.Text);
                Talk.Children.Add(said);
                break;
            case "problem":
                Talk.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = line.Text });
                break;
            case "report": Talk.Children.Add(Report(line.Text)); break;
            default:
                Talk.Children.Add(new TextBlock { Text = (line.Who == "did" ? "✓ " : line.Who == "asked" ? "? " : "") + line.Text, Style = (Style)Application.Current.Resources["MutedTextStyle"], IsTextSelectionEnabled = true });
                break;
        }
        ToEnd();
    }

    private StackPanel Said(NeonLine line)
    {
        var all = new StackPanel { Spacing = 6 };
        foreach (var file in line.Pictures ?? Array.Empty<string>())
        {
            var name = Path.GetFileName(file);
            if (!File.Exists(file)) { all.Children.Add(new TextBlock { Text = $"{name} (no longer there)", TextWrapping = TextWrapping.Wrap, Foreground = Brush("TextOnAccentFillColorPrimaryBrush") }); continue; }
            if (AudioFiles.IsOne(file)) { all.Children.Add(Sound(name, Brush("TextOnAccentFillColorPrimaryBrush"))); continue; }
            var picture = new Image { Source = new BitmapImage { DecodePixelWidth = 480, UriSource = new Uri(file) }, MaxWidth = 240, MaxHeight = line.Pictures!.Count > 1 ? 90 : 180, Stretch = Stretch.Uniform };
            // it takes its room only now
            picture.ImageOpened += (_, _) => ToEnd();
            ToolTipService.SetToolTip(picture, name);
            AutomationProperties.SetName(picture, name);
            all.Children.Add(picture);
        }
        if (line.Text.Length > 0) all.Children.Add(new TextBlock { Text = line.Text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true, Foreground = Brush("TextOnAccentFillColorPrimaryBrush") });
        return all;
    }

    private Border Report(string file)
    {
        var show = new Button { Content = "Show the .zip" };
        show.Click += (_, _) => { if (File.Exists(file)) Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{file}\"") { UseShellExecute = true }); };
        var discord = new Button { Content = "Open the support channel", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        discord.Click += async (_, _) => await Launcher.LaunchUriAsync(new Uri(NeonReport.Support));
        return new Border
        {
            Style = (Style)Application.Current.Resources["CardBorderStyle"],
            Child = new StackPanel
            {
                Spacing = 8,
                Children =
                {
                    new TextBlock { Text = "Report ready", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold },
                    new TextBlock { Text = "Look inside, then drop the .zip into the Discord support channel.", TextWrapping = TextWrapping.Wrap },
                    new TextBlock { Text = file, Style = (Style)Application.Current.Resources["MutedTextStyle"], IsTextSelectionEnabled = true },
                    new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { show, discord } }
                }
            }
        };
    }

    /// <summary>Markdown as Neon writes it: paragraphs, headings, lists, bold, code and links.</summary>
    private static void Fill(RichTextBlock to, string text)
    {
        to.Blocks.Clear();
        bool code = false;
        foreach (var raw in text.Split('\n'))
        {
            var line = raw.TrimEnd();
            if (line.StartsWith("```")) { code = !code; continue; }
            if (line.Length == 0 && !code) continue;
            var p = new Paragraph { Margin = new(0, 0, 0, 6) };
            to.Blocks.Add(p);
            if (code) { p.Margin = new(0); p.Inlines.Add(new Run { Text = line, FontFamily = new("Consolas"), FontSize = 12 }); continue; }
            if (Regex.Match(line, "^#{1,4} (.+)$") is { Success: true } head) { p.Inlines.Add(new Run { Text = head.Groups[1].Value.Replace("**", ""), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, FontSize = 15 }); continue; }
            if (Regex.Match(line, @"^(\s*)([-*]|\d+\.) (.+)$") is { Success: true } item)
            {
                p.Margin = new(14 + item.Groups[1].Length * 6, 0, 0, 4);
                p.TextIndent = -12;
                p.Inlines.Add(new Run { Text = (item.Groups[2].Value is "-" or "*" ? "•" : item.Groups[2].Value) + " " });
                line = item.Groups[3].Value;
            }
            int at = 0;
            foreach (Match m in Regex.Matches(line, @"\*\*(.+?)\*\*|`([^`]+)`|\[([^\]]+)\]\((https://[^\s)]+)\)"))
            {
                if (m.Index > at) p.Inlines.Add(new Run { Text = line[at..m.Index] });
                if (m.Groups[1].Success) p.Inlines.Add(new Run { Text = m.Groups[1].Value, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
                else if (m.Groups[2].Success) p.Inlines.Add(new Run { Text = m.Groups[2].Value, FontFamily = new("Consolas"), FontSize = 13 });
                else if (Uri.TryCreate(m.Groups[4].Value, UriKind.Absolute, out var uri))
                {
                    var link = new Hyperlink { NavigateUri = uri };
                    link.Inlines.Add(new Run { Text = m.Groups[3].Value });
                    ToolTipService.SetToolTip(link, uri.ToString());
                    p.Inlines.Add(link);
                }
                at = m.Index + m.Length;
            }
            if (at < line.Length) p.Inlines.Add(new Run { Text = line[at..] });
        }
    }

    private void Write(bool note, string? more)
    {
        if (more == null)
        {
            if (_writing != null) Talk.Children.Remove(_writing);
            (_writing, _written) = (null, "");
            return;
        }
        if (note) { WorkText.Text = more.Length > 5 ? more.ReplaceLineEndings(" ") : WorkText.Text; return; }
        if (_writing == null) Talk.Children.Add(_writing = new RichTextBlock { TextWrapping = TextWrapping.Wrap });
        _written += more;
        Fill(_writing, _written);
        ToEnd();
    }

    private void Doing(string? what)
    {
        if (what != null) WorkText.Text = what.ReplaceLineEndings(" ");
        Update();
    }

    private void ToEnd() => DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
    {
        ChatView.UpdateLayout();
        ChatView.ChangeView(null, ChatView.ScrollableHeight, null, true);
    });

    // ---------- asking the user ----------

#if DEBUG
    /// <summary>What tests answer, and what was asked.</summary>
    internal static bool? TestAnswer;
    internal static readonly List<string> TestAsked = new();
#endif

    private TaskCompletionSource<bool>? _answer;

    /// <summary>Ends what Neon is at, also when it waits for an answer.</summary>
    private void StopNow()
    {
        _chat.Stop();
        _answer?.TrySetResult(false);
    }

    private async Task<bool> AskAsync(string title, string detail)
    {
        var answer = _answer = new TaskCompletionSource<bool>();
        var yes = new Button { Content = "Allow" };
        var no = new Button { Content = "Don't allow", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var stop = new Button { Content = "Stop Neon" };
        yes.Click += (_, _) => answer.TrySetResult(true);
        no.Click += (_, _) => answer.TrySetResult(false);
        stop.Click += (_, _) => StopNow();
        var card = new Border
        {
            Width = 372, Padding = new(16), CornerRadius = new(8), BorderThickness = new(2), BorderBrush = Brush("AccentFillColorDefaultBrush"), Background = Brush("SolidBackgroundFillColorBaseBrush"),
            RequestedTheme = ActualTheme,
            Child = new StackPanel
            {
                Spacing = 10,
                Children =
                {
                    new TextBlock { Text = title, FontSize = 15, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap },
                    new ScrollViewer { MaxHeight = 220, Visibility = detail.Length > 0 ? Visibility.Visible : Visibility.Collapsed, Content = new TextBlock { Text = detail, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true } },
                    new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { yes, no, stop } }
                }
            }
        };
        AutomationProperties.SetName(card, title);
        void Place()
        {
            _question.HorizontalOffset = XamlRoot.Size.Width - card.Width - 14;
            _question.VerticalOffset = Math.Max(10, XamlRoot.Size.Height - card.ActualHeight - 150);
        }
        card.SizeChanged += (_, _) => Place();
        void Resized(XamlRoot r, XamlRootChangedEventArgs e) => Place();
        XamlRoot.Changed += Resized;
        _question.Child = card;
        _question.IsOpen = true;
        Place();
        Doing("Waiting for your answer…");
#if DEBUG
        TestAsked.Add($"{title} / {detail.ReplaceLineEndings(" / ")}");
        if (TestAnswer is { } given) { await Task.Delay(700); answer.TrySetResult(given); }
#endif
        try { return await answer.Task; }
        finally
        {
            XamlRoot.Changed -= Resized;
            _question.IsOpen = false;
            _question.Child = null;
        }
    }

    private static int _marks;

    /// <summary>Puts a frame around a control for a moment, so the user sees what Neon uses.</summary>
    internal static async void Point(FrameworkElement e)
    {
        try
        {
            int mine = ++_marks;
            var at = e.TransformToVisual(null).TransformBounds(new(0, 0, e.ActualWidth, e.ActualHeight));
            Mark.IsOpen = false;
            Mark.Child = new Border { Width = at.Width + 8, Height = at.Height + 8, BorderThickness = new(3), CornerRadius = new(6), BorderBrush = Brush("AccentFillColorDefaultBrush"), IsHitTestVisible = false };
            (Mark.HorizontalOffset, Mark.VerticalOffset) = (at.X - 4, at.Y - 4);
            Mark.IsOpen = true;
            await Task.Delay(1100);
            if (mine == _marks) Mark.IsOpen = false;
        }
        catch (Exception ex) { App.Log($"neon: mark: {ex.Message}"); }
    }

    // ---------- the user's buttons ----------

    private async void Send_Click(object sender, RoutedEventArgs e)
    {
        if (_chat.Running) { StopNow(); return; }
        await SendAsync(InputBox.Text.Trim());
    }

    private async Task SendAsync(string text)
    {
        // a text box ends its lines with \r alone
        text = text.ReplaceLineEndings("\n");
        if (text.Length == 0 && _pictures.Count == 0 || _chat.Running || _adding) return;
        if (NeonKey.Read() is not { } key) { ShowKey(); return; }
        InputBox.Text = "";
        var pictures = _pictures.ToList();
        _pictures.Clear();
        ShowPictures();
        await _chat.SendAsync(text, key, pictures);
    }

    // ---------- pictures for the next message ----------

    private readonly List<NeonPicture> _pictures = new();
    private bool _adding;

    private void ShowPictures(string? wrong = null)
    {
        PicturesRow.Children.Clear();
        foreach (var p in _pictures)
        {
            FrameworkElement shown;
            if (p.Sound != null) shown = Sound(p.Name);
            else
            {
                var small = new BitmapImage { DecodePixelHeight = 128 };
                _ = small.SetSourceAsync(new MemoryStream(p.Jpeg).AsRandomAccessStream());
                shown = new Image { Source = small, Stretch = Stretch.Uniform };
            }
            var away = new Button
            {
                Content = new FontIcon { Glyph = "\uE711", FontSize = 9 }, Padding = new(4), MinWidth = 0, MinHeight = 0, CornerRadius = new(10), HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top,
                Background = Brush("SolidBackgroundFillColorBaseBrush")
            };
            ToolTipService.SetToolTip(away, "Remove");
            AutomationProperties.SetName(away, $"Remove {p.Name}");
            away.Click += (_, _) => { _pictures.Remove(p); ShowPictures(); };
            var card = new Grid { Height = 64, MinWidth = 40, MaxWidth = 130, CornerRadius = new(6), Background = Brush("ControlFillColorSecondaryBrush"), Children = { shown, away } };
            ToolTipService.SetToolTip(card, p.Name);
            PicturesRow.Children.Add(card);
        }
        PicturesView.Visibility = _pictures.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        PictureText.Text = wrong ?? "";
        PictureText.Visibility = wrong != null ? Visibility.Visible : Visibility.Collapsed;
    }

    private static StackPanel Sound(string name, Brush? color = null)
    {
        var icon = new FontIcon { Glyph = "\uE767", FontSize = 14 };
        var text = new TextBlock { Text = name, FontSize = 12, TextTrimming = TextTrimming.CharacterEllipsis };
        if (color != null) (icon.Foreground, text.Foreground) = (color, color);
        return new() { Spacing = 4, Margin = new(10, 4, 10, 4), VerticalAlignment = VerticalAlignment.Center, Children = { icon, text } };
    }

    /// <summary>Makes pictures ready one after another; the first that fails is told, the rest still come along.</summary>
    private async Task AddPicturesAsync(IEnumerable<Func<Task<NeonPicture>>> all)
    {
        if (_adding) return;
        _adding = true;
        string? wrong = null;
        try
        {
            foreach (var one in all)
            {
                if (_pictures.Count >= NeonPictures.Most) { wrong ??= $"At most {NeonPictures.Most} files in a message."; break; }
                try { _pictures.Add(await one()); }
                catch (Exception ex)
                {
                    if (ex is not NeonToolException) App.Log($"neon: picture: {ex}");
                    wrong ??= ex.Message;
                }
            }
        }
        finally { _adding = false; }
        ShowPictures(wrong);
        Refocus();
    }

    private Task AddFilesAsync(IEnumerable<string> files)
    {
        var all = files.ToList();
        var some = all.Where(f => NeonPictures.IsOne(f) || AudioFiles.IsOne(f)).ToList();
        if (some.Count == 0) { ShowPictures("Only pictures and sounds can be added."); return Task.CompletedTask; }
        return AddPicturesAsync(some.Select(f => (Func<Task<NeonPicture>>)(() => AudioFiles.IsOne(f) ? Task.FromResult(NeonPictures.FromSound(f)) : NeonPictures.FromFileAsync(f))));
    }

    /// <summary>Whether something copied or dragged is a picture. Text goes before: Word and Excel add a picture of it.</summary>
    private static bool HoldsPicture(DataPackageView v) => v.Contains(StandardDataFormats.StorageItems) || v.Contains(StandardDataFormats.Bitmap) && !v.Contains(StandardDataFormats.Text);

    private async Task AddFromAsync(DataPackageView v)
    {
        try
        {
            if (v.Contains(StandardDataFormats.StorageItems)) await AddFilesAsync((await v.GetStorageItemsAsync()).OfType<StorageFile>().Select(f => f.Path));
            else
            {
                var bitmap = await v.GetBitmapAsync();
                await AddPicturesAsync(new Func<Task<NeonPicture>>[] { async () => { using var s = await bitmap.OpenReadAsync(); return await NeonPictures.FromStreamAsync(s); } });
            }
        }
        catch (Exception ex)
        {
            App.Log($"neon: picture: {ex}");
            ShowPictures("That file can't be added.");
        }
    }

    private async void Picture_Click(object sender, RoutedEventArgs e)
    {
        // the user's own window: not through FileWindows, which answers for Neon
        var picker = new FileOpenPicker { ViewMode = PickerViewMode.Thumbnail, SuggestedStartLocation = PickerLocationId.PicturesLibrary };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var kind in NeonPictures.Kinds.Concat(AudioFiles.Kinds).Concat(AudioFiles.Banks)) picker.FileTypeFilter.Add(kind);
        var files = await picker.PickMultipleFilesAsync();
        if (files.Count > 0) await AddFilesAsync(files.Select(f => f.Path));
    }

    private void Panel_DragOver(object sender, DragEventArgs e)
    {
        if (ChatView.Visibility != Visibility.Visible || !HoldsPicture(e.DataView)) return;
        e.AcceptedOperation = DataPackageOperation.Copy;
        e.DragUIOverride.Caption = "Add to the message";
        e.Handled = true;
    }

    private async void Panel_Drop(object sender, DragEventArgs e)
    {
        if (ChatView.Visibility != Visibility.Visible || !HoldsPicture(e.DataView)) return;
        e.Handled = true;
        var wait = e.GetDeferral();
        try { await AddFromAsync(e.DataView); }
        finally { wait.Complete(); }
    }

    private async void InputBox_PreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        static bool Down(VirtualKey k) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        if (e.Key == VirtualKey.V && Down(VirtualKey.Control))
        {
            DataPackageView copied;
            try
            {
                copied = Clipboard.GetContent();
                if (!HoldsPicture(copied)) return;
            }
            catch (Exception ex) { App.Log($"neon: clipboard: {ex.Message}"); return; }
            e.Handled = true;
            await AddFromAsync(copied);
            return;
        }
        bool shift = Down(VirtualKey.Shift);
        if (e.Key != VirtualKey.Enter || shift) return;
        e.Handled = true;
        await SendAsync(InputBox.Text.Trim());
    }

    private void New_Click(object sender, RoutedEventArgs e)
    {
        Show(NeonChat.New(NeonModel.Of(App.Settings.NeonModel), AskAsync));
        Refocus();
    }

    private void Chats_Click(object sender, RoutedEventArgs e)
    {
        if (ChatsView.Visibility == Visibility.Visible) Only(ChatView);
        else ShowChats();
    }

    private void ShowChats()
    {
        ChatsList.Children.Clear();
        var all = NeonChat.Saved();
        if (all.Count == 0) ChatsList.Children.Add(new TextBlock { Text = "No saved chats yet.", Opacity = 0.7 });
        foreach (var c in all)
        {
            var row = new Grid { ColumnSpacing = 4 };
            row.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
            var open = new Button
            {
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left,
                Content = new StackPanel { Children = { new TextBlock { Text = c.Title, TextTrimming = TextTrimming.CharacterEllipsis }, new TextBlock { Text = $"{c.Changed:g} · ${c.Cost:0.00}", Style = (Style)Application.Current.Resources["MutedTextStyle"] } } }
            };
            open.Click += (_, _) => OpenChat(c.Id);
            var delete = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 }, VerticalAlignment = VerticalAlignment.Stretch };
            ToolTipService.SetToolTip(delete, "Delete this chat");
            delete.Click += async (_, _) =>
            {
                if (!await App.ConfirmAsync("Delete this chat?", c.Title, "Delete", careful: true)) return;
                try { NeonChat.Delete(c.Id); } catch (IOException ex) { App.Log($"neon: {ex.Message}"); }
                if (c.Id == _chat.Id) Show(NeonChat.New(NeonModel.Of(App.Settings.NeonModel), AskAsync));
                ShowChats();
            };
            Grid.SetColumn(delete, 1);
            row.Children.Add(open);
            row.Children.Add(delete);
            ChatsList.Children.Add(row);
        }
        Only(ChatsView);
    }

    private void OpenChat(string id)
    {
        if (id == _chat.Id) { Only(ChatView); return; }
        try { Show(NeonChat.Open(id, AskAsync)); }
        catch (Exception ex)
        {
            App.Log($"neon: chat {id}: {ex}");
            Add(new("problem", "That chat can't be opened."));
            Only(ChatView);
        }
    }

    private void ModelBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || ModelBox.SelectedItem is not NeonModel m) return;
        App.Settings.NeonModel = m.Id;
        App.Settings.Save();
        if (_chat is { Lines.Count: 0 }) Show(NeonChat.New(m, AskAsync));
    }

    private async void Undo_Click(object sender, RoutedEventArgs e)
    {
        if (_chat.Running || NeonChat.Before.Count == 0) return;
        var names = string.Join(", ", NeonChat.Before.Select(b => $"\"{b.Mod}\""));
        if (!await App.ConfirmAsync("Undo what Neon did last?", $"Back to how it was saved before: {names}.", "Undo", careful: true)) return;
        try
        {
            await NeonChat.UndoAsync();
            Add(new("did", $"Back to how it was before: {names}"));
        }
        catch (Exception ex)
        {
            App.Log($"neon: undo: {ex}");
            Add(new("problem", $"Not undone: {ex.Message}"));
        }
        Update();
    }

    private void Close_Click(object sender, RoutedEventArgs e) => ShellPage.Current.ShowNeon(false);

    // ---------- the key ----------

    private void ShowKey()
    {
        KeyBox.Password = "";
        KeyText.Visibility = Visibility.Collapsed;
        ForgetButton.Visibility = KeyBackButton.Visibility = NeonKey.Read() != null ? Visibility.Visible : Visibility.Collapsed;
        Only(KeyView);
    }

    private void Key_Click(object sender, RoutedEventArgs e) => ShowKey();
    private void KeyBack_Click(object sender, RoutedEventArgs e) => Only(ChatView);
    private void KeyBox_KeyDown(object sender, KeyRoutedEventArgs e) { if (e.Key == VirtualKey.Enter) SaveKey(); }
    private void SaveKey_Click(object sender, RoutedEventArgs e) => SaveKey();

    private void SaveKey()
    {
        var key = KeyBox.Password.Trim();
        string? wrong = NeonKey.LooksRight(key) ? null : "That is no Claude API key: it begins with sk-ant-.";
        if (wrong == null)
            try { NeonKey.Write(key); }
            catch (Exception ex) { App.Log($"neon: key not kept: {ex.GetType().Name}"); wrong = "Windows didn't store the key."; }
        KeyText.Text = wrong ?? "";
        KeyText.Visibility = wrong != null ? Visibility.Visible : Visibility.Collapsed;
        if (wrong != null) return;
        KeyBox.Password = "";
        Only(ChatView);
        Refocus();
    }

    private void Forget_Click(object sender, RoutedEventArgs e)
    {
        StopNow();
        NeonKey.Forget();
        ShowKey();
    }

    private void About_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(DocsPage), "neon");

#if DEBUG
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetKeyboardState(byte[] keys);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern nint GetFocus();
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool PostMessageW(nint window, uint message, nint w, nint l);

    /// <summary>Tests: neon | what | with what.</summary>
    internal async Task<string> TestAsync(string[] a)
    {
        var rest = a.Length > 2 ? string.Join("|", a.Skip(2)) : "";
        switch (a[1])
        {
            case "answer": TestAnswer = rest switch { "yes" => true, "no" => false, _ => null }; return "";
            case "asked": { var all = string.Join("\n    ", TestAsked); TestAsked.Clear(); return all.Length > 0 ? all : "nothing was asked"; }
            case "model": _filling = false; ModelBox.SelectedItem = NeonModel.Of(rest); return _chat.Model.Id;
            case "new": New_Click(this, null!); return _chat.Id;
            case "say":
            {
                int from = _chat.Lines.Count;
                await SendAsync(rest);
                return string.Concat(_chat.Lines.Skip(from).Select(l => $"\n    {l.Who}: {l.Text.ReplaceLineEndings("\n        ")}")) + $"\n    ${_chat.Cost:0.0000}";
            }
            case "say-stop":
            {
                int from = _chat.Lines.Count;
                var t = SendAsync(rest);
                await Task.Delay(6000);
                StopNow();
                await t;
                return string.Concat(_chat.Lines.Skip(from).Select(l => $"\n    {l.Who}: {l.Text}"));
            }
            case "add": await AddFilesAsync(rest.Split(';')); return $"{_pictures.Count} pictures, {string.Join(" ", _pictures.Select(p => $"{p.Name}:{p.Jpeg.Length}"))} {PictureText.Text}";
            case "paste":   // as from the clipboard, without touching the user's: a file as a file, or its picture
            {
                var copied = new DataPackage();
                var file = await StorageFile.GetFileFromPathAsync(a[3]);
                if (a[2] == "file") copied.SetStorageItems(new[] { file });
                else copied.SetBitmap(Windows.Storage.Streams.RandomAccessStreamReference.CreateFromFile(file));
                if (a[2] == "text") copied.SetText("words");
                var v = copied.GetView();
                if (!HoldsPicture(v)) return "not taken";
                await AddFromAsync(v);
                return $"{_pictures.Count} pictures, the last {_pictures.LastOrDefault()?.Name} {PictureText.Text}";
            }
            case "jpeg": for (int i = 0; i < _pictures.Count; i++) await File.WriteAllBytesAsync($"{rest}{i}.jpg", _pictures[i].Jpeg); return "";
            case "none": _pictures.Clear(); ShowPictures(); return "";
            case "enter":   // neon | enter | shift: the key as the box gets it, in this app's own thread only
            {
                InputBox.Text = "one";
                InputBox.SelectionStart = 3;
                Refocus();
                await Task.Delay(300);
                int lines = _chat.Lines.Count;
                double high = InputBox.ActualHeight;
                var keys = new byte[256];
                if (rest == "shift") keys[0x10] = keys[0xA0] = 0x80;
                SetKeyboardState(keys);
                var at = GetFocus();
                PostMessageW(at, 0x100, 0x0D, 0x1C0001);
                PostMessageW(at, 0x101, 0x0D, unchecked((nint)0xC01C0001));
                await Task.Delay(400);
                SetKeyboardState(new byte[256]);
                var has = InputBox.Text.Replace("\r", "\\r").Replace("\n", "\\n");
                StopNow();
                return $"focus {at != 0}; box \"{has}\", {high:0} to {InputBox.ActualHeight:0} high, {_chat.Lines.Count - lines} lines said";
            }
            case "effort": _chat.Effort = rest; return "";
            case "begin": _ = SendAsync(rest); return "";
            case "tool":
            {
                var got = await _chat.TestToolAsync(a[2], a.Length > 3 ? string.Join("|", a.Skip(3)) : "{}");
                return "\n      " + got.Replace("\n", "\n      ");
            }
            case "pending":   // a question nobody has answered yet
            {
                TestAnswer = null;
                _ = _chat.TestToolAsync("write_file", "{\"path\":\"D:/neon-pending.txt\",\"text\":\"x\"}");
                await Task.Delay(900);
                var open = VisualTreeHelper.GetOpenPopupsForXamlRoot(XamlRoot);
                return $"{open.Count} popups, the question on top: {ReferenceEquals(open[0], _question)}";
            }
            case "chats": ShowChats(); return string.Join("\n    ", NeonChat.Saved().Select(c => $"{c.Id} {c.Title} ${c.Cost:0.0000}"));
            case "reopen": { var id = NeonChat.Saved()[0].Id; New_Click(this, null!); OpenChat(id); return $"{_chat.Title}: {_chat.Lines.Count} lines"; }
            case "keep":   // the key's way into Windows' store and out again
            {
                KeyBox.Password = "nonsense"; SaveKey();
                var refused = KeyText.Text;
                KeyBox.Password = "sk-ant-" + new string('x', 60); SaveKey();
                var had = NeonKey.Read()?.Length;
                Forget_Click(this, null!);
                return $"refused: {refused} | kept: {had} characters | after forgetting: {NeonKey.Read() ?? "none"}";
            }
            case "key": ShowKey(); return $"{ForgetButton.Visibility}";
            case "chat": Only(ChatView); return "";
            case "undo": { var b = string.Join(", ", NeonChat.Before.Select(x => x.Mod)); await NeonChat.UndoAsync(); return b; }
            default: throw new ArgumentException(a[1]);
        }
    }
#endif
}
