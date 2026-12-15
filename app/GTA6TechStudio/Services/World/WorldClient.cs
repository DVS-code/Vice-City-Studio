using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services.World;

/// <summary>The backend's open process for the world (backend/src/map.rs): asks it, and hands out its answers.</summary>
public sealed class WorldClient : IDisposable
{
    private readonly Process _process;
    private readonly ConcurrentDictionary<uint, TaskCompletionSource<byte[]>> _waiting = new();
    private uint _last;

    /// <summary>What a long request is doing now. Raised on another thread.</summary>
    public event Action<string>? Progress;

    public WorldClient()
    {
        var s = App.Settings;
        var start = new ProcessStartInfo(ToolRunner.ToolPath("gta6ts-core.exe"))
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = s.GameFolder
        };
        foreach (var a in new[] { "map-serve", "--game", s.GameFolder, "--work", s.WorkFolder }) start.ArgumentList.Add(a);
        _process = Process.Start(start) ?? throw new ToolException("The map reader didn't start.");
        _process.ErrorDataReceived += (_, e) => { if (e.Data is { Length: > 0 } line) App.Log($"map: {line}"); };
        _process.BeginErrorReadLine();
        new Thread(Read) { IsBackground = true, Name = "map answers" }.Start();
    }

    public Task<byte[]> AskAsync(string op, object? with = null)
    {
        var request = with == null ? new JsonObject() : JsonSerializer.SerializeToNode(with)!.AsObject();
        uint id = Interlocked.Increment(ref _last);
        request["id"] = id;
        request["op"] = op;
        var done = new TaskCompletionSource<byte[]>(TaskCreationOptions.RunContinuationsAsynchronously);
        _waiting[id] = done;
        try
        {
            lock (_process)
            {
                _process.StandardInput.Write(request.ToJsonString() + "\n");
                _process.StandardInput.Flush();
            }
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or ObjectDisposedException)
        {
            _waiting.TryRemove(id, out _);
            done.TrySetException(new ToolException("The map reader has stopped."));
        }
        return done.Task;
    }

    private void Read()
    {
        try
        {
            using var r = new BinaryReader(_process.StandardOutput.BaseStream);
            while (true)
            {
                uint id = r.ReadUInt32(), status = r.ReadUInt32();
                int size = r.ReadInt32();
                var bytes = r.ReadBytes(size);
                if (bytes.Length < size) break;
                if (status == 2) Progress?.Invoke(System.Text.Encoding.UTF8.GetString(bytes));
                else if (_waiting.TryRemove(id, out var done))
                {
                    if (status == 0) done.TrySetResult(bytes);
                    else done.TrySetException(new ToolException(System.Text.Encoding.UTF8.GetString(bytes)));
                }
            }
        }
        catch (Exception ex) when (ex is IOException or EndOfStreamException or ObjectDisposedException) { }
        foreach (var id in _waiting.Keys)
            if (_waiting.TryRemove(id, out var left)) left.TrySetException(new ToolException("The map reader has stopped."));
    }

    public void Dispose()
    {
        try { if (!_process.HasExited) _process.Kill(); }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        _process.Dispose();
    }
}
