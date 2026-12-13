using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;

namespace ViceCityStudio.Setup;

/// <summary>
/// "Vice City Studio Setup.exe" installs; "Uninstall.exe", the same program without the payload, removes.
/// /update [/dir=folder]: waits until the program is closed, installs and opens it again, without asking.
/// Without a window: /quiet [/dir=folder] [/desktop] [/filesonly]; the exit code is 0 when it worked.
/// </summary>
public partial class App : Application
{
    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;   // looks the same on every PC, whatever its graphics driver
        string? Value(string name) => e.Args.FirstOrDefault(a => Same(a.Split('=')[0], name) && a.Contains("="))?.Split(new[] { '=' }, 2)[1].Trim('"');
        bool Has(string name) => e.Args.Any(a => Same(a, name));
        // --quiet is the same as /quiet: some shells turn /quiet into a path
        static bool Same(string a, string name) => a.TrimStart('-', '/').Equals(name.TrimStart('/'), StringComparison.OrdinalIgnoreCase);
        Installer.FilesOnly = Has("/filesonly");
        bool quiet = Has("/quiet");
        var folder = Value("/dir");

        if (!Installer.HasPayload)
        {
            var here = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location)!;
            if (folder == null)
            {
                // a running program can't delete itself: a copy in the temporary folder does the work
                var copy = Path.Combine(Path.GetTempPath(), "Vice City Studio Uninstall " + Guid.NewGuid().ToString("N").Substring(0, 8) + ".exe");
                File.Copy(Assembly.GetExecutingAssembly().Location, copy);
                Process.Start(new ProcessStartInfo(copy, "\"/dir=" + here + "\" " + string.Join(" ", e.Args)) { UseShellExecute = false });
                Shutdown(0);
                return;
            }
        }
        folder ??= Installer.DefaultFolder;

        if (quiet)
        {
            int code = 0;
            try
            {
                if (Installer.HasPayload) Installer.Install(folder, Has("/desktop"), (_, _) => { });
                else Installer.Uninstall(folder, (_, _) => { });
            }
            catch (Exception ex)
            {
                code = 1;
                File.WriteAllText(Path.Combine(Path.GetTempPath(), "Vice City Studio Setup.log"), ex.ToString());
            }
            Shutdown(code);
            return;
        }
        new MainWindow(folder, Installer.HasPayload && Has("/update")).Show();
    }
}
