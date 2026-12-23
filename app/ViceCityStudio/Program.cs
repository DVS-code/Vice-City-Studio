using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace GTA6TechStudio;

/// <summary>The start of the program: the app, or with <see cref="PluginSwitch"/> a plugin that is a .NET program in a .dll.</summary>
public static class Program
{
    public const string PluginSwitch = "--plugin-dll";

    [DllImport("Microsoft.ui.xaml.dll")]
    private static extern void XamlCheckProcessRequirements();

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length > 1 && args[0] == PluginSwitch) return RunPlugin(args[1], args[2..]);
        XamlCheckProcessRequirements();
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(p =>
        {
#if DEBUG
            if (Environment.GetEnvironmentVariable("VCS_OLD_WAIT") == "1") SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread())); else
#endif
            SynchronizationContext.SetSynchronizationContext(new Services.StillContext(DispatcherQueue.GetForCurrentThread()));
            new App();
        });
        return 0;
    }

    /// <summary>
    /// Runs the Main of a plugin's .dll in this process, which the app started for it alone, with the .NET that comes
    /// with the app. The libraries it uses are found beside it.
    /// </summary>
    private static int RunPlugin(string dll, string[] args)
    {
        // the console's code page would spoil anything but plain letters
        Console.SetIn(new StreamReader(Console.OpenStandardInput(), new System.Text.UTF8Encoding(false)));
        Console.SetOut(new StreamWriter(Console.OpenStandardOutput(), new System.Text.UTF8Encoding(false)) { AutoFlush = true });
        Console.SetError(new StreamWriter(Console.OpenStandardError(), new System.Text.UTF8Encoding(false)) { AutoFlush = true });
        try
        {
            var main = new PluginContext(dll).LoadFromAssemblyPath(dll).EntryPoint;
            if (main == null)
            {
                Console.Error.WriteLine($"{Path.GetFileName(dll)} has no Main: it has to be built as a program (OutputType Exe).");
                return 1;
            }
            var said = main.Invoke(null, BindingFlags.DoNotWrapExceptions, null, main.GetParameters().Length == 0 ? null : new object[] { args }, null);
            return said as int? ?? Environment.ExitCode;
        }
        catch (Exception ex)
        {
            // what went wrong comes last: the app shows the last line
            Console.Error.WriteLine(ex.StackTrace);
            Console.Error.WriteLine($"{ex.GetType().Name}: {ex.Message.ReplaceLineEndings(" ")}");
            return 1;
        }
    }

    private sealed class PluginContext(string dll) : AssemblyLoadContext("plugin")
    {
        private readonly AssemblyDependencyResolver _resolver = new(dll);
        private readonly string _folder = Path.GetDirectoryName(dll)!;

        protected override Assembly? Load(AssemblyName name)
        {
            var path = _resolver.ResolveAssemblyToPath(name) ?? Path.Combine(_folder, name.Name + ".dll");
            return File.Exists(path) ? LoadFromAssemblyPath(path) : null;
        }

        protected override IntPtr LoadUnmanagedDll(string name)
        {
            var path = _resolver.ResolveUnmanagedDllToPath(name) ?? Path.Combine(_folder, name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase) ? name : name + ".dll");
            return File.Exists(path) ? LoadUnmanagedDllFromPath(path) : IntPtr.Zero;
        }
    }
}
