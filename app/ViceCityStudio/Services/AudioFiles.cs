using System.Text.Json.Nodes;
using Windows.Media.MediaProperties;
using Windows.Media.Transcoding;
using Windows.Storage;

namespace GTA6TechStudio.Services;

/// <summary>A sound that was unpacked: where its .wav is.</summary>
public sealed record UnpackedSound(string Name, string File, double Seconds, int Channels);

/// <summary>Sound files of the user's, of every kind that can be read: what the backend knows, and for the rest what Windows plays.</summary>
public static class AudioFiles
{
    /// <summary>Files with one sound. Those from .wma on are read by Windows.</summary>
    public static readonly string[] Kinds = { ".wav", ".wave", ".mp3", ".ogg", ".oga", ".opus", ".flac", ".m4a", ".m4b", ".aac", ".aiff", ".aif", ".aifc", ".mp2", ".wma", ".webm", ".weba", ".mka", ".ac3", ".amr", ".3gp", ".mp4" };
    /// <summary>Files with many: FMOD's, and those of GTA V and VI.</summary>
    public static readonly string[] Banks = { ".bank", ".fsb", ".awc" };

    private static bool Has(string[] kinds, string path) => kinds.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase);
    public static bool IsBank(string path) => Has(Banks, path);
    public static bool IsOne(string path) => Has(Kinds, path) || IsBank(path);

    /// <summary>Writes every sound in a file or bank into a folder, as .wav. <c>Missing</c>: those that can't be read, and why.</summary>
    public static async Task<(string Kind, List<UnpackedSound> Sounds, List<string> Missing)> UnpackAsync(string path, string folder)
    {
        string? made = null;
        try
        {
            if (!IsBank(path)) path = await ReadableAsync(path) is var r && r != path ? made = r : path;
            var args = new List<string> { "sound-unpack", "--file", path, "--out", folder };
            // FMOD's compressed sounds need a part of its program that Forza's holds too
            if (IsBank(path) && Backfire.ForzaRoot() is { } forza && Path.Combine(forza, "forzahorizon6.exe") is var exe && File.Exists(exe)) args.AddRange(new[] { "--exe", exe });
            var n = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Reading the sounds");
            return ((string)n["kind"]!, n["sounds"]!.AsArray().Select(s => new UnpackedSound((string)s!["name"]!, (string)s["file"]!, (double)s["seconds"]!, (int)s["channels"]!)).ToList(),
                n["missing"]!.AsArray().Select(s => $"{s!["name"]}: {s["why"]}").ToList());
        }
        finally { if (made != null) Remove(made); }
    }

    /// <summary>The file itself when the backend can read it; else a .wav that Windows made of it, for the caller to <see cref="Remove"/>.</summary>
    public static async Task<string> ReadableAsync(string path)
    {
        try
        {
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "sound-look", "--file", path }), "Reading the sound");
            return path;
        }
        catch (ToolException ex)
        {
            try { return await WavAsync(path); }
            catch (Exception e) { App.Log($"sound by Windows: {e.Message}"); throw ex; }
        }
    }

    public static void Remove(string made)
    {
        try { Directory.Delete(Path.GetDirectoryName(made)!, true); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"sound: {ex.Message}"); }
    }

    private static async Task<string> WavAsync(string path)
    {
        var folder = Directory.CreateDirectory(Path.Combine(App.Settings.WorkFolder, "sounds", $"read-{Guid.NewGuid():N}")).FullName;
        try
        {
            var (from, into) = (await StorageFile.GetFileFromPathAsync(Path.GetFullPath(path)), await StorageFolder.GetFolderFromPathAsync(folder));
            var to = await into.CreateFileAsync("sound.wav", CreationCollisionOption.ReplaceExisting);
            var profile = MediaEncodingProfile.CreateWav(AudioEncodingQuality.High);
            profile.Audio = AudioEncodingProperties.CreatePcm(48000, 2, 16);
            var ready = await new MediaTranscoder().PrepareFileTranscodeAsync(from, to, profile);
            if (!ready.CanTranscode) throw new ToolException($"{ready.FailureReason}");
            await ready.TranscodeAsync();
            return to.Path;
        }
        catch { Directory.Delete(folder, true); throw; }
    }
}
