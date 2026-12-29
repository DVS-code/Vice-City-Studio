using System.Diagnostics;
using Microsoft.Win32;

namespace GTA6TechStudio.Services;

/// <summary>
/// The user's own Blender, which reads the model files nothing here does (.blend, .fbx, .dae, .stl, .ply) and gives a .glb. It runs without
/// a window, without the user's add-ons and settings, and without the scripts a .blend can bring.
/// </summary>
public static class Blender
{
    public static readonly string[] Files = { ".blend", ".fbx", ".dae", ".stl", ".ply" };

    private const string Script = """
        import bpy, sys
        src, out = sys.argv[sys.argv.index("--") + 1:]
        kind = src.rsplit(".", 1)[-1].lower()
        if kind != "blend":
            bpy.ops.object.select_all(action="SELECT")
            bpy.ops.object.delete()
            new = {"fbx": "import_scene.fbx", "dae": "wm.collada_import", "stl": "wm.stl_import", "ply": "wm.ply_import"}
            old = {"stl": "import_mesh.stl", "ply": "import_mesh.ply"}
            def named(n):
                a, b = n.split(".")
                op = getattr(getattr(bpy.ops, a), b)
                op.get_rna_type()
                return op
            try:
                read = named(new[kind])
            except (KeyError, AttributeError, RuntimeError):
                read = named(old[kind])
            read(filepath=src)
        bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_animations=False)
        """;

    /// <summary>The newest Blender on this PC, or null.</summary>
    public static string? Find()
    {
        var found = new List<string>();
        foreach (var root in new[] { Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86 }.Select(Environment.GetFolderPath))
        {
            var own = Path.Combine(root, "Blender Foundation");
            if (Directory.Exists(own)) found.AddRange(Directory.EnumerateDirectories(own).Select(d => Path.Combine(d, "blender.exe")));
            found.Add(Path.Combine(root, "Steam", "steamapps", "common", "Blender", "blender.exe"));
        }
        // where .blend files open with it: "C:\...\blender.exe" "%1", or the launcher beside it
        foreach (var kind in new[] { "blendfile", "blendfile.4", "blendfile.5" })
            if (Registry.ClassesRoot.OpenSubKey($@"{kind}\shell\open\command")?.GetValue(null) is string open && open.Split('"').FirstOrDefault(p => p.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) is { } exe)
                found.Add(Path.Combine(Path.GetDirectoryName(exe) ?? "", "blender.exe"));
        return found.Where(File.Exists).MaxBy(f => Version.TryParse(FileVersionInfo.GetVersionInfo(f).ProductVersion?.Split(' ')[0], out var v) ? v : new Version(0, 0));
    }

    private const string EditScript = """
        import bpy, os, sys
        src, blend, out = sys.argv[sys.argv.index("--") + 1:]
        bpy.ops.object.select_all(action="SELECT")
        bpy.ops.object.delete()
        bpy.ops.import_scene.gltf(filepath=src)
        def written(*_):
            part = out + ".part.glb"
            bpy.ops.export_scene.gltf(filepath=part, export_format="GLB", export_apply=True, export_animations=False)
            os.replace(part, out)
        # the handler stays when another file is opened there: only this one's saves count
        def saved(*_):
            if os.path.normcase(bpy.data.filepath) == os.path.normcase(blend):
                written()
        bpy.ops.wm.save_as_mainfile(filepath=blend)
        bpy.app.handlers.save_post.append(bpy.app.handlers.persistent(saved))
        """;

    /// <summary>Opens a .glb in the user's Blender, in a window of its own; at each save there <paramref name="back"/> is written.</summary>
    public static void Open(string glb, string back)
    {
        var exe = Find() ?? throw new ToolException("There is no Blender on this PC.");
        Directory.CreateDirectory(Path.GetDirectoryName(back)!);
        var script = Path.ChangeExtension(back, ".py");
        File.WriteAllText(script, EditScript);
        var start = new ProcessStartInfo(exe) { UseShellExecute = false };
        foreach (var a in new[] { "--python", script, "--", glb, Path.ChangeExtension(back, ".blend"), back }) start.ArgumentList.Add(a);
        using var blender = Process.Start(start) ?? throw new ToolException("Blender didn't start.");
    }

    /// <summary>Has Blender write the model in <paramref name="file"/> as <paramref name="glb"/>.</summary>
    public static async Task ToGlbAsync(string file, string glb)
    {
        var exe = Find() ?? throw new ToolException($"A {Path.GetExtension(file).ToLowerInvariant()} needs Blender on this PC; a .glb or .obj doesn't.");
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var script = Path.ChangeExtension(glb, ".py");
        await File.WriteAllTextAsync(script, Script);
        if (File.Exists(glb)) File.Delete(glb);
        var start = new ProcessStartInfo(exe) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
        foreach (var a in new[] { "--background", "--factory-startup", "--disable-autoexec" }) start.ArgumentList.Add(a);
        if (Path.GetExtension(file).Equals(".blend", StringComparison.OrdinalIgnoreCase)) start.ArgumentList.Add(file);
        foreach (var a in new[] { "--python-exit-code", "1", "--python", script, "--", file, glb }) start.ArgumentList.Add(a);
        using var blender = Process.Start(start) ?? throw new ToolException("Blender didn't start.");
        var said = Task.WhenAll(blender.StandardOutput.ReadToEndAsync(), blender.StandardError.ReadToEndAsync());
        await blender.WaitForExitAsync();
        App.Log($"blender: {Path.GetFileName(file)}: {blender.ExitCode}\n{string.Join("\n", await said)}");
        if (blender.ExitCode != 0 || !File.Exists(glb)) throw new ToolException($"Blender couldn't read {Path.GetFileName(file)}: the log says why.");
    }
}
