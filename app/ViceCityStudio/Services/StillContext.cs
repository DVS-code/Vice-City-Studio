using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;

namespace GTA6TechStudio.Services;

/// <summary>
/// The window's thread, waiting without letting Windows hand it messages meanwhile. When .NET has to wait there (a lock another thread holds,
/// a picture being drawn), it goes on taking messages; a mouse message that comes in while Windows' UI code is in the middle of something ends the app at
/// once and without a word (its <c>CheckReentrancy</c>, from a mouse event; found in the crash dumps of 2026-12-22 and 23, all while a frame was drawn:
/// Helix's <c>Parallel.For</c> has this thread wait hundreds of times a minute).
/// </summary>
public sealed class StillContext : SynchronizationContext
{
    private readonly DispatcherQueue _queue;

    public StillContext(DispatcherQueue queue)
    {
        _queue = queue;
        SetWaitNotificationRequired();
    }

    public override void Post(SendOrPostCallback d, object? state) => _queue.TryEnqueue(() => d(state));
    public override void Send(SendOrPostCallback d, object? state) => throw new NotSupportedException();
    public override SynchronizationContext CreateCopy() => new StillContext(_queue);

    /// <summary>The longest wait without messages, in milliseconds. After it the messages come in as they used to, in case what is waited for needs
    /// this very thread: a small chance of the crash is better than a window that stays frozen.</summary>
    private const uint Still = 2000;
    private const uint TimedOut = 0x102, Failed = 0xFFFFFFFF, DispatchCalls = 8, DispatchWindowMessages = 16;
    private const int CallPending = unchecked((int)0x80010115);

    public override int Wait(IntPtr[] handles, bool all, int milliseconds)
    {
        // each wait only once: some signals are gone when they were seen
        uint most = milliseconds < 0 ? Still : Math.Min((uint)milliseconds, Still);
#if DEBUG
        Waits++;
        uint got = WaitForMultipleObjectsEx((uint)handles.Length, handles, all, 0, false);
        if (got == TimedOut && most > 0)
        {
            if (Waited.Count < 40) Waited.Add(Environment.StackTrace);
            got = WaitForMultipleObjectsEx((uint)handles.Length, handles, all, most, false);
        }
#else
        uint got = WaitForMultipleObjectsEx((uint)handles.Length, handles, all, most, false);
#endif
        if (got == Failed) return WaitHelper(handles, all, milliseconds);   // says what is wrong
        if (got != TimedOut || milliseconds == most) return (int)got;
        // as .NET waits on a thread like this one without us
        int said = CoWaitForMultipleHandles((all ? 1u : 0) | DispatchCalls | DispatchWindowMessages, milliseconds < 0 ? uint.MaxValue : (uint)milliseconds - most, (uint)handles.Length, handles, out uint which);
        if (said == CallPending) return (int)TimedOut;
        Marshal.ThrowExceptionForHR(said);
        return (int)which;
    }

#if DEBUG
    internal static int Waits;
    internal static readonly List<string> Waited = new();
#endif

    [DllImport("ole32.dll")]
    private static extern int CoWaitForMultipleHandles(uint flags, uint milliseconds, uint count, IntPtr[] handles, out uint which);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForMultipleObjectsEx(uint count, IntPtr[] handles, [MarshalAs(UnmanagedType.Bool)] bool all, uint milliseconds, [MarshalAs(UnmanagedType.Bool)] bool alertable);
}
