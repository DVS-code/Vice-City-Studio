using SharpDX.DXGI;

namespace GTA6TechStudio.Services;

/// <summary>What draws the window, for the log: a picture that comes out wrong on one PC only is a matter of its graphics card and driver.</summary>
public static class GraphicsCards
{
    /// <summary>Writes the graphics cards, in Windows' order, with their drivers and screens into the log.</summary>
    public static void Log()
    {
        try
        {
            using var factory = new Factory1();
            var cards = new List<string>();
            foreach (var adapter in factory.Adapters1)
                using (adapter)
                {
                    var d = adapter.Description1;
                    if ((d.Flags & AdapterFlags.Software) != 0) continue;
                    int screens = adapter.GetOutputCount();
                    var driver = adapter.IsInterfaceSupported(typeof(SharpDX.DXGI.Device), out long v) ? $"{v >> 48 & 0xFFFF}.{v >> 32 & 0xFFFF}.{v >> 16 & 0xFFFF}.{v & 0xFFFF}" : "unknown";
                    cards.Add($"{d.Description.TrimEnd('\0', ' ')}, driver {driver}, {(ulong)(long)d.DedicatedVideoMemory >> 20} MB, {screens} screens");
                }
            App.Log($"graphics: {string.Join("; ", cards)}; Windows {Environment.OSVersion.Version}");
        }
        catch (Exception ex) { App.Log($"graphics: {ex.Message}"); }
    }
}
