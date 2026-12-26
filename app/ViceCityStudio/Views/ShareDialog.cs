using System.Net;
using System.Net.Http;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>Shares a mod on vicecitymodz.com: logs in with Discord the first time, asks for a name and a category, packs and uploads.</summary>
public sealed class ShareDialog : ContentDialog
{
    private enum Step { Wait, Login, Form, Private, Done, Failed }

    private readonly string _folder;
    private readonly CancellationTokenSource _stop = new();
    private readonly TextBlock _text = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock _code = new() { FontSize = 28, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, IsTextSelectionEnabled = true, Visibility = Visibility.Collapsed };
    private readonly ProgressBar _bar = new() { IsIndeterminate = true, Maximum = 1 };
    private readonly TextBox _name = new() { Header = "Name", MaxLength = 60 };
    private readonly ComboBox _category = new() { Header = "Category", PlaceholderText = "Pick one", HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly TextBox _description = new() { Header = "Description", MaxLength = 4000, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, Height = 110 };
    private readonly Button _pick = new() { Content = "Picture…" };
    private readonly TextBlock _pictureName = new() { VerticalAlignment = VerticalAlignment.Center, Opacity = 0.7, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 300 };
    private readonly TextBlock _note = new() { FontSize = 12, Opacity = 0.7, TextWrapping = TextWrapping.Wrap };
    private readonly StackPanel _form;
    private readonly bool _onlyLogin;
    private Step _step;
    private SiteAccount? _account;
    private string? _key, _picture, _page;

    private ShareDialog(XamlRoot root, string folder, string name, bool onlyLogin = false)
    {
        XamlRoot = root;
        _onlyLogin = onlyLogin;
        _folder = folder;
        _name.Text = name.Length > 60 ? name[..60] : name;
        foreach (var (id, label) in Community.Categories) _category.Items.Add(new ComboBoxItem { Content = label, Tag = id });
        _form = new StackPanel
        {
            Spacing = 12, Visibility = Visibility.Collapsed,
            Children = { _name, _category, _description, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Children = { _pick, _pictureName } }, _note }
        };
        Title = onlyLogin ? "Log in to vicecitymodz.com" : "Share on vicecitymodz.com";
        Content = new ScrollViewer { Content = new StackPanel { Spacing = 12, MinWidth = 420, Children = { _text, _code, _bar, _form } } };
        _name.TextChanged += (_, _) => Check();
        _category.SelectionChanged += (_, _) => Check();
        _pick.Click += async (_, _) => await PickAsync();
        Opened += async (_, _) => await StartAsync();
        Closed += (_, _) => _stop.Cancel();
        PrimaryButtonClick += async (_, e) =>
        {
            if (_step == Step.Done) { Updates.Open(_page!); return; }
            e.Cancel = true;
            if (_step == Step.Login) await LoginAsync();
            else if (_step == Step.Form) await ShareAsync(false);
            else if (_step == Step.Private) await ShareAsync(true);
            else if (_step == Step.Failed) await StartAsync();
        };
        SecondaryButtonClick += async (_, e) =>
        {
            e.Cancel = true;
            await LogoutAsync();
        };
        Go(Step.Wait, "Connecting…");
    }

    public static async Task ShowAsync(XamlRoot root, string folder, string name)
    {
        try { await new ShareDialog(root, folder, name).ShowAsync(); }
        catch (System.Runtime.InteropServices.COMException) { }   // another dialog is open
    }

    /// <summary>Logs in with Discord, for what else needs it. Whether somebody is logged in now.</summary>
    public static async Task<bool> LoginAsync(XamlRoot root)
    {
        var dialog = new ShareDialog(root, "", "", onlyLogin: true);
        try { await dialog.ShowAsync(); }
        catch (System.Runtime.InteropServices.COMException) { return false; }   // another dialog is open
        return dialog._account != null;
    }

    private void Go(Step step, string text)
    {
        _step = step;
        _text.Text = text;
        _text.Visibility = text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _code.Visibility = Visibility.Collapsed;
        _bar.Visibility = step == Step.Wait ? Visibility.Visible : Visibility.Collapsed;
        _bar.IsIndeterminate = true;
        _form.Visibility = step == Step.Form ? Visibility.Visible : Visibility.Collapsed;
        PrimaryButtonText = step switch { Step.Login => "Log in with Discord", Step.Form => "Share", Step.Private => "Share anyway", Step.Done => "Open its page", Step.Failed => "Try again", _ => "" };
        SecondaryButtonText = step == Step.Form ? "Log out" : "";
        CloseButtonText = step is Step.Done or Step.Failed ? "Close" : "Cancel";
        DefaultButton = step == Step.Wait ? ContentDialogButton.None : step == Step.Private ? ContentDialogButton.Close : ContentDialogButton.Primary;
        IsPrimaryButtonEnabled = true;
        if (step == Step.Form) Check();
    }

    /// <summary>The mod already shared under this name: it gets the new file, and keeps its downloads and ratings.</summary>
    private SharedMod? Same => _account?.Mods.FirstOrDefault(m => m.Name.Equals(_name.Text.Trim(), StringComparison.OrdinalIgnoreCase));

    private void Check()
    {
        if (_step != Step.Form) return;
        IsPrimaryButtonEnabled = _name.Text.Trim().Length > 0 && _category.SelectedItem != null;
        _note.Text = (Same != null ? "Updates the mod you shared under this name. " : "") + $"As {_account?.Name}. Everyone can download it. Only share what you may share.";
    }

    private async Task StartAsync()
    {
        Go(Step.Wait, "Connecting…");
        try
        {
            _key ??= CommunityKey.Read();
            if (_key == null) { Go(Step.Login, "Log in once to share and rate mods. Your browser opens."); return; }
            _account = await Community.AccountAsync(_key, _stop.Token);
            if (_onlyLogin) { Hide(); return; }
            if (Same is { } old)
            {
                if (_description.Text.Length == 0) _description.Text = old.Description;
                _category.SelectedItem ??= _category.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == old.Category);
            }
            Go(Step.Form, "");
        }
        catch (SiteException ex) when (ex.Status == HttpStatusCode.Unauthorized)
        {
            Forget();
            Go(Step.Login, "Log in again. Your browser opens.");
        }
        catch (Exception ex) { Failed(ex); }
    }

    private async Task LoginAsync()
    {
        Go(Step.Wait, "Connecting…");
        try
        {
            _key = await Community.ConnectAsync((code, page) =>
            {
                _text.Text = "Confirm this code in your browser:";
                _code.Text = code;
                _code.Visibility = Visibility.Visible;
                Updates.Open(page);
            }, _stop.Token);
            CommunityKey.Write(_key);
        }
        catch (Exception ex) { Failed(ex); return; }
        await StartAsync();
    }

    private async Task LogoutAsync()
    {
        var key = _key;
        Go(Step.Wait, "Logging out…");
        try { if (key != null) await Community.DisconnectAsync(key, _stop.Token); }
        catch (Exception ex) { App.Log($"share: log out: {ex.Message}"); }   // it is forgotten here all the same
        Forget();
        Go(Step.Login, "Logged out.");
    }

    private void Forget()
    {
        _key = null;
        _account = null;
        try { CommunityKey.Forget(); }
        catch (Exception ex) { App.Log($"share: forget: {ex.Message}"); }
    }

    private async Task PickAsync()
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var type in new[] { ".png", ".jpg", ".jpeg", ".webp" }) picker.FileTypeFilter.Add(type);
        if (await picker.PickSingleFileAsync() is not { } file) return;
        if (new FileInfo(file.Path).Length > 12 << 20) { _pictureName.Text = "Up to 12 MB."; _picture = null; return; }
        _picture = file.Path;
        _pictureName.Text = file.Name;
    }

    /// <param name="anyway">also with what tells of this PC in it</param>
    private async Task ShareAsync(bool anyway)
    {
        string name = _name.Text.Trim(), category = (string)((ComboBoxItem)_category.SelectedItem).Tag, description = _description.Text.Trim();
        var same = Same;
        var zip = Path.Combine(AppSettings.DataFolder, "share", $"{Guid.NewGuid():N}.zip");
        Go(Step.Wait, "Checking the mod…");
        try
        {
            if (await ModInstaller.ReadyAsync(_folder) is { } wrong) throw new InvalidDataException(wrong);
            if (!anyway && await Task.Run(() => Community.Private(_folder, _stop.Token)) is { Count: > 0 } tells)
            {
                foreach (var t in tells) App.Log($"share: {t}");
                Go(Step.Private, $"Others could read this about your PC:\n{string.Join("\n", tells.Take(8))}{(tells.Count > 8 ? $"\nand {tells.Count - 8} more" : "")}");
                return;
            }
            Directory.CreateDirectory(Path.GetDirectoryName(zip)!);
            _bar.IsIndeterminate = false;
            IProgress<double> Say(string what) => new Progress<double>(p => { if (_step == Step.Wait) { _bar.Value = p; _text.Text = $"{what} {p:P0}"; } });
            var packing = Say("Packing…");
            await Task.Run(() => Community.Pack(_folder, zip, packing, _stop.Token));
            var size = new FileInfo(zip).Length;
            if (size > _account!.MaxSize) throw new InvalidDataException($"The mod is {size / 1048576} MB. The site takes up to {_account.MaxSize / 1048576} MB.");
            _page = await Community.UploadAsync(_key!, zip, name, category, description, _picture, same?.Id, Say("Uploading…"), _stop.Token);
            Go(Step.Done, "Shared.");
        }
        catch (Exception ex) { Failed(ex); }
        finally
        {
            try { File.Delete(zip); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    private void Failed(Exception ex)
    {
        if (_stop.IsCancellationRequested) return;
        App.Log($"share: {ex}");
        Go(Step.Failed, ex is HttpRequestException or OperationCanceledException ? "The site can't be reached. Check your connection and try again." : ex.Message);
    }
}
