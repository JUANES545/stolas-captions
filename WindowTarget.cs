using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace WindowTranscriber;

internal sealed record WindowTarget(nint Handle, int Pid, DateTime Started, string Title, string App)
{
    public override string ToString() => $"{Title}  ({App}, PID {Pid})";

    public static List<WindowTarget> List()
    {
        List<WindowTarget> result = [];
        if (!EnumWindows((window, _) =>
        {
            if (!IsWindowVisible(window)) return true;
            GetWindowThreadProcessId(window, out int pid);
            if (pid <= 0 || pid == Environment.ProcessId) return true;
            var title = new StringBuilder(512);
            if (GetWindowText(window, title, title.Capacity) == 0) return true;
            try
            {
                using var process = Process.GetProcessById(pid);
                result.Add(new(window, pid, process.StartTime, title.ToString(), process.ProcessName));
            }
            // Protected processes and windows that closed during enumeration are not selectable.
            catch (Exception ex) when (ex is Win32Exception or InvalidOperationException or ArgumentException) { }
            return true;
        }, 0)) throw new Win32Exception(Marshal.GetLastWin32Error());
        return result.OrderBy(x => x.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
    }

    public void Confirm(Process process)
    {
        GetWindowThreadProcessId(Handle, out int owner);
        if (owner != Pid || process.HasExited || process.StartTime != Started)
            throw new InvalidOperationException("The selected window closed or changed process. Refresh the window list.");
    }

    private delegate bool EnumCallback(nint window, nint state);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool EnumWindows(EnumCallback callback, nint state);
    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(nint window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(nint window, StringBuilder title, int capacity);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(nint window, out int pid);
}
