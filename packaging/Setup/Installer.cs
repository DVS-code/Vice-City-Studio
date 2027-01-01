using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;

namespace ViceCityStudio.Setup;

/// <summary>
/// Puts the program in a folder of the user's choice, for this Windows user only, so no administrator is needed.
/// files.txt lists what was put there: only those files are replaced by an update or taken away by the uninstaller.
/// </summary>
public static class Installer
{
    public const string AppName = "Vice City Studio";
    private const string AppExe = AppName + ".exe";
    private const string ListName = "files.txt";
    private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\ViceCityStudio";

    /// <summary>For tests: shortcuts and the entry in Windows' list of programs are left out.</summary>
    public static bool FilesOnly;

    public static string DefaultFolder
    {
        get
        {
            using var key = Registry.CurrentUser.OpenSubKey(UninstallKey);
            return key?.GetValue("InstallLocation") as string is { Length: > 0 } was
                ? was
                : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", AppName);
        }
    }

    public static bool HasPayload => Assembly.GetExecutingAssembly().GetManifestResourceNames().Contains("payload.zip");

    private static string Desktop => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), AppName + ".lnk");
    private static string StartMenu => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), AppName + ".lnk");

    /// <summary>Why the program can't go into a folder; null when it can.</summary>
    public static string? Problem(string folder)
    {
        if (!Path.IsPathRooted(folder) || folder.IndexOfAny(Path.GetInvalidPathChars()) >= 0) return "Choose a folder.";
        if (Path.GetPathRoot(folder)!.TrimEnd('\\').Equals(folder.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)) return "Choose a folder, not a whole drive.";
        if (File.Exists(Path.Combine(folder, "game_scarlett_master.exe"))) return "That is the game's folder. Choose another one.";
        if (Directory.Exists(folder) && Directory.EnumerateFileSystemEntries(folder).Any() && !Ours(folder))
            return "That folder already holds other files. Choose an empty or a new one.";
        if (Running(folder)) return AppName + " is running. Close it, then try again.";
        return null;
    }

    /// <summary>Whether a folder is one this program was put into: others have a files.txt too, and everything it lists is deleted.</summary>
    private static bool Ours(string folder) => File.Exists(Path.Combine(folder, ListName))
        && ListOf(folder) is var list && (list.Contains(AppExe) || list.Contains("Uninstall.exe"));

    /// <summary>Waits until the program in a folder is closed, for half a minute at most.</summary>
    public static void WaitForExit(string folder)
    {
        for (int i = 0; i < 60 && Running(folder); i++) System.Threading.Thread.Sleep(500);
    }

    /// <summary>Whether the program or one of its tools runs from a folder; not its uninstaller, which starts a copy of itself and may not have ended yet.</summary>
    private static bool Running(string folder)
    {
        var tools = Directory.Exists(folder) ? Directory.EnumerateFiles(folder, "*.exe", SearchOption.AllDirectories).Select(Path.GetFileNameWithoutExtension).Where(n => n != "Uninstall").Distinct().ToList() : new List<string?>();
        int self = Process.GetCurrentProcess().Id;
        return tools.SelectMany(t => Process.GetProcessesByName(t)).Any(p =>
        {
            try { return p.Id != self && p.MainModule!.FileName.StartsWith(Path.GetFullPath(folder).TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase); }
            catch (Exception) { return false; }
        });
    }

    private static HashSet<string> ListOf(string folder)
    {
        var list = Path.Combine(folder, ListName);
        return new HashSet<string>(File.Exists(list) ? File.ReadAllLines(list).Where(l => l.Length > 0 && l.IndexOfAny(Path.GetInvalidPathChars()) < 0 && l.IndexOf(':') < 0) : Array.Empty<string>(), StringComparer.OrdinalIgnoreCase);
    }

    /// <summary>The full path of a listed file; null when it would lie outside the folder.</summary>
    private static string? Inside(string folder, string name)
    {
        var root = Path.GetFullPath(folder).TrimEnd('\\') + "\\";
        var full = Path.GetFullPath(Path.Combine(root, name));
        return full.StartsWith(root, StringComparison.OrdinalIgnoreCase) && full.Length > root.Length ? full : null;
    }

    public static void Install(string folder, bool desktop, Action<double, string> say)
    {
        if (Problem(folder) is { } problem) throw new InvalidOperationException(problem);
        folder = Path.GetFullPath(folder).TrimEnd('\\');
        Directory.CreateDirectory(folder);
        var before = ListOf(folder);
        var now = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip") ?? throw new InvalidOperationException("This setup program is incomplete. Download it again."))
        using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
        {
            long size = zip.Entries.Sum(e => e.Length), done = 0;
            if (new DriveInfo(Path.GetPathRoot(folder)!).AvailableFreeSpace < size + (50L << 20))
                throw new IOException($"There isn't enough room on the drive. {size >> 20} MB are needed.");
            // the list is written first, so that an install that breaks off can be repeated or removed
            var names = zip.Entries.Where(e => e.Name.Length > 0).Select(e => e.FullName.Replace('/', '\\')).ToList();
            File.WriteAllLines(Path.Combine(folder, ListName), before.Union(names, StringComparer.OrdinalIgnoreCase));
            foreach (var e in zip.Entries)
            {
                if (e.Name.Length == 0) continue;
                var name = e.FullName.Replace('/', '\\');
                var to = Inside(folder, name) ?? throw new InvalidDataException(name);
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                using (var from = e.Open())
                using (var file = File.Create(to + ".new"))
                {
                    from.CopyTo(file);
                }
                File.SetLastWriteTime(to + ".new", e.LastWriteTime.DateTime);
                // whole before the old one goes: a stop leaves no half file
                if (File.Exists(to)) File.Delete(to);
                File.Move(to + ".new", to);
                now.Add(name);
                done += e.Length;
                say(0.95 * done / size, e.Name);
            }
        }

        // files of the version before that this one doesn't have
        foreach (var old in before.Except(now, StringComparer.OrdinalIgnoreCase))
            if (Inside(folder, old) is { } gone && File.Exists(gone)) File.Delete(gone);
        File.WriteAllLines(Path.Combine(folder, ListName), now.OrderBy(n => n, StringComparer.OrdinalIgnoreCase));

        say(0.97, "Shortcuts");
        if (!FilesOnly)
        {
            Shortcut(StartMenu, folder);
            if (desktop) Shortcut(Desktop, folder);
            using var key = Registry.CurrentUser.CreateSubKey(UninstallKey);
            key.SetValue("DisplayName", AppName);
            key.SetValue("DisplayVersion", FileVersionInfo.GetVersionInfo(Path.Combine(folder, AppExe)).ProductVersion?.Split('+')[0] ?? "");
            key.SetValue("DisplayIcon", Path.Combine(folder, AppExe));
            key.SetValue("Publisher", AppName);
            key.SetValue("InstallLocation", folder);
            key.SetValue("UninstallString", "\"" + Path.Combine(folder, "Uninstall.exe") + "\"");
            key.SetValue("EstimatedSize", (int)(now.Sum(n => new FileInfo(Path.Combine(folder, n)).Length) >> 10), RegistryValueKind.DWord);
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
        }
        say(1, "Done");
    }

    /// <summary>Takes away what Install put into the folder. Mods, settings and saves lie elsewhere and stay.</summary>
    public static void Uninstall(string folder, Action<double, string> say)
    {
        if (!Ours(folder)) throw new InvalidOperationException(AppName + " isn't installed in " + folder + ".");
        if (Running(folder)) throw new InvalidOperationException(AppName + " is running. Close it, then try again.");
        var files = ListOf(folder).ToList();
        var folders = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < files.Count; i++)
        {
            if (Inside(folder, files[i]) is not { } file) continue;
            for (var d = Path.GetDirectoryName(file)!; d.Length > folder.TrimEnd('\\').Length; d = Path.GetDirectoryName(d)!) folders.Add(d);
            if (File.Exists(file)) File.Delete(file);
            say((double)i / files.Count, Path.GetFileName(file));
        }
        File.Delete(Path.Combine(folder, ListName));
        // folders go when nothing else is in them
        foreach (var d in folders.OrderByDescending(d => d.Length).Append(folder.TrimEnd('\\')))
            if (Directory.Exists(d) && !Directory.EnumerateFileSystemEntries(d).Any())
                try { Directory.Delete(d); } catch (IOException) { }
        if (!FilesOnly)
        {
            foreach (var link in new[] { Desktop, StartMenu })
                if (File.Exists(link) && Target(link).StartsWith(folder.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase)) File.Delete(link);
            Registry.CurrentUser.DeleteSubKey(UninstallKey, false);
        }
        say(1, "Done");
    }

    public static void Start(string folder) => Process.Start(new ProcessStartInfo(Path.Combine(folder, AppExe)) { WorkingDirectory = folder, UseShellExecute = true });

    // ---- shortcuts ----

    private static void Shortcut(string at, string folder)
    {
        var link = (IShellLinkW)new ShellLink();
        link.SetPath(Path.Combine(folder, AppExe));
        link.SetWorkingDirectory(folder);
        ((IPersistFile)link).Save(at, true);
    }

    private static string Target(string at)
    {
        var link = (IShellLinkW)new ShellLink();
        ((IPersistFile)link).Load(at, 0);
        var s = new StringBuilder(1024);
        link.GetPath(s, s.Capacity, IntPtr.Zero, 0);
        return s.ToString();
    }

    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    private class ShellLink { }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int max, IntPtr data, uint flags);
        void GetIDList(out IntPtr list);
        void SetIDList(IntPtr list);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder name, int max);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder dir, int max);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string dir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder args, int max);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string args);
        void GetHotkey(out short key);
        void SetHotkey(short key);
        void GetShowCmd(out int cmd);
        void SetShowCmd(int cmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int max, out int index);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
        void Resolve(IntPtr window, uint flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("0000010b-0000-0000-C000-000000000046")]
    private interface IPersistFile
    {
        void GetClassID(out Guid id);
        [PreserveSig] int IsDirty();
        void Load([MarshalAs(UnmanagedType.LPWStr)] string file, uint mode);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string file, [MarshalAs(UnmanagedType.Bool)] bool remember);
        void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string file);
        void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string file);
    }
}
