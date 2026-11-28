using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;

public sealed class YuauyEvidenceProcess : IDisposable
{
    public Process Process { get; private set; }
    readonly FileStream stdoutLog, stderrLog;
    readonly StreamReader stdout, stderr;
    readonly Task stdoutCopy, stderrCopy;

    public YuauyEvidenceProcess(string exe, string arguments, string directory, string stage)
    {
        Process = new Process();
        Process.StartInfo = new ProcessStartInfo(exe, arguments)
        {
            WorkingDirectory = directory,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        bool started = false;
        try
        {
            stdoutLog = new FileStream(Path.Combine(directory, stage + ".stdout.txt"), FileMode.Create, FileAccess.Write, FileShare.Read);
            stderrLog = new FileStream(Path.Combine(directory, stage + ".stderr.txt"), FileMode.Create, FileAccess.Write, FileShare.Read);
            // Start keeps the CreateProcess handle even if the child exits immediately.
            started = Process.Start();
            if (!started) throw new InvalidOperationException("Could not start the probe process.");
            stdout = Process.StandardOutput;
            stderr = Process.StandardError;
            stdoutCopy = stdout.BaseStream.CopyToAsync(stdoutLog);
            stderrCopy = stderr.BaseStream.CopyToAsync(stderrLog);
        }
        catch
        {
            try
            {
                if (started && !Process.HasExited)
                {
                    try { Process.Kill(); }
                    catch (InvalidOperationException) { if (!Process.HasExited) throw; }
                    if (!Process.WaitForExit(2000))
                        throw new InvalidOperationException("Probe process is still running after launch setup failed.");
                }
            }
            finally { Dispose(); }
            throw;
        }
    }

    public void Drain()
    {
        if (!Task.WaitAll(new[] { stdoutCopy, stderrCopy }, 2000))
            throw new InvalidOperationException("Probe output streams did not close after exit.");
        stdoutLog.Dispose();
        stderrLog.Dispose();
    }

    public void Dispose()
    {
        if (stdout != null) stdout.Dispose();
        if (stderr != null) stderr.Dispose();
        if (stdoutLog != null) stdoutLog.Dispose();
        if (stderrLog != null) stderrLog.Dispose();
        Process.Dispose();
    }
}

// Read-only desktop observations and a screen-to-local-bitmap copy.
public static class YuauyDesktopEvidence
{
    const string ProbeTitle = "YUAUY DComp WARP diagnostic";
    const uint NextWindow = 2;
    const int Width = 220;
    const int Height = 190;
    const int MarkerRgb = 0xF208BF;

    [StructLayout(LayoutKind.Sequential)]
    struct Rect
    {
        public int Left, Top, Right, Bottom;

        public bool Contains(Rect inner)
        {
            return Left <= inner.Left && Top <= inner.Top &&
                Right >= inner.Right && Bottom >= inner.Bottom;
        }

        public bool Overlaps(Rect other)
        {
            return Left < other.Right && Right > other.Left &&
                Top < other.Bottom && Bottom > other.Top;
        }

        public override string ToString()
        {
            return String.Format("{0},{1},{2},{3}", Left, Top, Right, Bottom);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int X, Y; }

    [StructLayout(LayoutKind.Sequential)]
    struct MonitorInfo { public int Size; public Rect Monitor, Work; public uint Flags; }

    enum WtsInfoClass { ConnectState = 8, ClientProtocolType = 16, SessionInfoEx = 25 }
    const int WtsActive = 0;
    const int WtsUnlocked = 1;
    const ushort WtsRdp = 2;

    // WTSINFOEXW and the sole member of its level union in the Windows SDK.
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode, Pack = 8)]
    struct WtsInfoExLevel1
    {
        public uint SessionId;
        public int State, Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 33)] public string SessionName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 21)] public string UserName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 18)] public string DomainName;
        public long LogonTime, ConnectTime, DisconnectTime, LastInputTime, CurrentTime;
        public uint IncomingBytes, OutgoingBytes, IncomingFrames, OutgoingFrames;
        public uint IncomingCompressedBytes, OutgoingCompressedBytes;
    }

    [StructLayout(LayoutKind.Sequential, Pack = 8)]
    struct WtsInfoEx { public uint Level; public WtsInfoExLevel1 Data; }

    public sealed class RdpSession
    {
        public uint CallerSessionId, ExplorerSessionId;
        public uint? ProbeSessionId;
        public int ConnectState, LockState;
        public ushort Protocol;
        public long LogonTime, ConnectTime, DisconnectTime;
        internal string SessionName, UserName, DomainName;
    }

    public sealed class Observation
    {
        public string Topology;
        public RdpSession Session;
        public long ProbeWindow;
        public int X, Y, Width, Height;
    }

    public sealed class PixelCounts
    {
        public int Total, BaselineMarker, ExactMarker, NewMarker, Changed, OtherChanged;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr parent);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromRect(ref Rect rect, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
    [DllImport("dwmapi.dll")]
    static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out uint value, int size);
    [DllImport("user32.dll")]
    static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")] static extern uint GetCurrentProcessId();
    [DllImport("kernel32.dll")] static extern bool ProcessIdToSessionId(uint process, out uint session);
    [DllImport("kernel32.dll")] static extern uint WTSGetActiveConsoleSessionId();
    [DllImport("wtsapi32.dll", ExactSpelling = true, SetLastError = true)]
    static extern bool WTSQuerySessionInformationW(IntPtr server, uint session, WtsInfoClass infoClass,
        out IntPtr buffer, out uint bytes);
    [DllImport("wtsapi32.dll")] static extern void WTSFreeMemory(IntPtr buffer);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool GetUserObjectInformation(IntPtr handle, int index, StringBuilder data, int size, out int needed);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("gdi32.dll")]
    static extern bool BitBlt(IntPtr dest, int dx, int dy, int width, int height, IntPtr source, int x, int y, uint op);

    static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }

    static uint Owner(IntPtr window)
    {
        uint pid = 0;
        Require(window != IntPtr.Zero && GetWindowThreadProcessId(window, out pid) != 0,
            "Window owner unavailable.");
        // GetWindowThreadProcessId only writes a PID for a valid HWND.
        return pid;
    }

    static Rect Bounds(IntPtr window)
    {
        Rect rect;
        Require(GetWindowRect(window, out rect), "Window bounds unavailable.");
        return rect;
    }

    static IntPtr UniqueChild(IntPtr parent, string cls, string title)
    {
        IntPtr child = FindWindowEx(parent, IntPtr.Zero, cls, title);
        Require(child == IntPtr.Zero || FindWindowEx(parent, child, cls, title) == IntPtr.Zero,
            "Ambiguous direct child: " + (title ?? cls));
        return child;
    }

    static string UserObjectName(IntPtr handle)
    {
        var name = new StringBuilder(128);
        int needed;
        const int UoiName = 2;
        Require(handle != IntPtr.Zero &&
            GetUserObjectInformation(handle, UoiName, name, name.Capacity * 2, out needed),
            "Window station or desktop identity unavailable.");
        return name.ToString();
    }

    static uint ProcessSession(uint pid)
    {
        uint session;
        Require(ProcessIdToSessionId(pid, out session), "Process session ID unavailable.");
        return session;
    }

    public static void ValidateConsoleSession(uint caller, uint console)
    {
        Require(console != UInt32.MaxValue && caller == console,
            "The caller must be in the active console session.");
    }

    static T QuerySession<T>(uint session, WtsInfoClass infoClass, int size, Func<IntPtr, T> read)
    {
        IntPtr buffer;
        uint bytes;
        // A null server handle targets only the host on which this controller runs.
        bool success = WTSQuerySessionInformationW(IntPtr.Zero, session, infoClass, out buffer, out bytes);
        int error = Marshal.GetLastWin32Error();
        try
        {
            Require(success, String.Format("WTS {0} query failed (Win32 {1}).", infoClass, error));
            Require(buffer != IntPtr.Zero && bytes == (uint)size, "Unexpected WTS buffer for " + infoClass + ".");
            return read(buffer);
        }
        finally { if (buffer != IntPtr.Zero) WTSFreeMemory(buffer); }
    }

    static RdpSession ReadRdpSession(uint caller)
    {
        Require(caller != 0 && caller != UInt32.MaxValue, "Invalid RDP caller session ID.");
        int state = QuerySession(caller, WtsInfoClass.ConnectState, sizeof(int), p => Marshal.ReadInt32(p));
        ushort protocol = QuerySession(caller, WtsInfoClass.ClientProtocolType, sizeof(ushort),
            p => unchecked((ushort)Marshal.ReadInt16(p)));
        var info = QuerySession(caller, WtsInfoClass.SessionInfoEx, Marshal.SizeOf(typeof(WtsInfoEx)),
            p => (WtsInfoEx)Marshal.PtrToStructure(p, typeof(WtsInfoEx)));
        Require(info.Level == 1 && info.Data.SessionId == caller && info.Data.State == state &&
            !String.IsNullOrWhiteSpace(info.Data.UserName) && !String.IsNullOrWhiteSpace(info.Data.SessionName),
            "WTS session identity is unavailable or inconsistent.");
        return new RdpSession {
            CallerSessionId = caller, ConnectState = state, Protocol = protocol, LockState = info.Data.Flags,
            LogonTime = info.Data.LogonTime, ConnectTime = info.Data.ConnectTime, DisconnectTime = info.Data.DisconnectTime,
            SessionName = info.Data.SessionName, UserName = info.Data.UserName, DomainName = info.Data.DomainName
        };
    }

    public static void ValidateRdpSession(RdpSession session, bool expectProbe)
    {
        Require(session != null && session.CallerSessionId != 0 && session.CallerSessionId != UInt32.MaxValue &&
            session.CallerSessionId == session.ExplorerSessionId &&
            session.ProbeSessionId == (expectProbe ? (uint?)session.CallerSessionId : null),
            "Caller, Explorer, and any live probe must share the same valid session ID.");
        Require(session.ConnectState == WtsActive, "RDP session must be WTSActive.");
        Require(session.Protocol == WtsRdp, "RDP requires WTS client protocol 2.");
        Require(session.LockState == WtsUnlocked, "RDP session must be explicitly unlocked.");
        Require(session.LogonTime > 0 && session.ConnectTime > 0 && session.DisconnectTime >= 0,
            "RDP logon or connection identity unavailable.");
    }

    public static void AssertSameRdpSession(RdpSession expected, RdpSession actual)
    {
        if (expected == null && actual == null) return; // Existing console path.
        Require(expected != null && actual != null && expected.CallerSessionId == actual.CallerSessionId &&
            expected.SessionName == actual.SessionName && expected.UserName == actual.UserName &&
            expected.DomainName == actual.DomainName && expected.LogonTime == actual.LogonTime &&
            expected.ConnectTime == actual.ConnectTime && expected.DisconnectTime == actual.DisconnectTime,
            "RDP logon or connection identity changed.");
    }

    static void CheckInputDesktop(bool rdp)
    {
        if (rdp)
            Require(UserObjectName(GetProcessWindowStation()) == "WinSta0", "RDP requires WinSta0.");
        const uint DesktopReadObjects = 1;
        IntPtr input = OpenInputDesktop(0, false, DesktopReadObjects);
        Require(input != IntPtr.Zero, "Interactive input desktop unavailable.");
        try
        {
            Require(UserObjectName(input) == "Default" &&
                UserObjectName(GetThreadDesktop(GetCurrentThreadId())) == "Default",
                "The caller must be on the interactive Default desktop.");
        }
        finally { CloseDesktop(input); }
    }

    static Point ScreenPoint(IntPtr window, int x, int y)
    {
        var point = new Point { X = x, Y = y };
        Require(ClientToScreen(window, ref point), "Client-to-screen mapping failed.");
        return point;
    }

    public static bool ProbeVisible()
    {
        IntPtr progman = FindWindow("Progman", null);
        if (progman == IntPtr.Zero) return false;
        return IsWindowVisible(UniqueChild(progman, "STATIC", ProbeTitle));
    }

    public static Observation Observe(int probePid, bool rdp)
    {
        // Physical coordinates for this thread only, restored on every path.
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); // PER_MONITOR_AWARE_V2
        Require(previous != IntPtr.Zero, "Physical DPI context unavailable.");
        try { return ObservePhysical(probePid, rdp); }
        finally
        {
            Require(SetThreadDpiAwarenessContext(previous) != IntPtr.Zero, "DPI context restore failed.");
        }
    }

    static Observation ObservePhysical(int probePid, bool rdp)
    {
        uint caller = ProcessSession(GetCurrentProcessId());
        RdpSession session = null;
        if (rdp) session = ReadRdpSession(caller);
        else ValidateConsoleSession(caller, WTSGetActiveConsoleSessionId());
        CheckInputDesktop(rdp);
        IntPtr progman = FindWindow("Progman", null);
        IntPtr shell = GetShellWindow();
        Require(progman != IntPtr.Zero && shell != IntPtr.Zero && IsWindowVisible(progman),
            "Progman or Explorer shell unavailable.");
        uint pid = Owner(progman);
        IntPtr defview = UniqueChild(progman, "SHELLDLL_DefView", null);
        IntPtr workerw = UniqueChild(progman, "WorkerW", null);
        Require(pid != 0 && Owner(shell) == pid && defview != IntPtr.Zero &&
            IsWindowVisible(defview) && Owner(defview) == pid, "DefView or Explorer identity unavailable.");
        Require(workerw != IntPtr.Zero && IsWindowVisible(workerw) && Owner(workerw) == pid,
            "Visible Explorer-owned WorkerW unavailable.");

        IntPtr probe = UniqueChild(progman, "STATIC", ProbeTitle);
        if (probePid == 0)
            Require(probe == IntPtr.Zero, "A matching probe window already exists or survived cleanup.");
        else
            Require(probe != IntPtr.Zero && Owner(probe) == (uint)probePid && IsWindowVisible(probe),
                "Launched process does not own the visible probe child.");

        if (rdp)
        {
            session.ExplorerSessionId = ProcessSession(pid);
            if (probePid != 0) session.ProbeSessionId = ProcessSession((uint)probePid);
            ValidateRdpSession(session, probePid != 0);
        }

        Point origin = ScreenPoint(progman, 12, 12);
        var roi = new Rect { Left = origin.X, Top = origin.Y, Right = origin.X + Width, Bottom = origin.Y + Height };
        Rect client;
        Require(GetClientRect(progman, out client), "Progman client bounds unavailable.");
        Point clientEnd = ScreenPoint(progman, client.Right, client.Bottom);
        Require(clientEnd.X >= roi.Right && clientEnd.Y >= roi.Bottom, "ROI exceeds the Progman client.");
        Rect workerBounds = Bounds(workerw);
        Require(workerBounds.Contains(roi), "ROI exceeds the WorkerW bounds.");

        IntPtr monitor = MonitorFromRect(ref roi, 0); // MONITOR_DEFAULTTONULL
        var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
        Require(monitor != IntPtr.Zero && GetMonitorInfo(monitor, ref info) && info.Monitor.Contains(roi),
            "ROI must be fully on a single monitor.");
        if (probe != IntPtr.Zero)
            Require(Bounds(probe).ToString() == roi.ToString(), "Live probe bounds differ from the physical ROI.");

        CheckOcclusion(progman, defview, workerw, probe, roi);
        string topology = String.Format("pid={0} shell=0x{1:X} progman=0x{2:X} ({3}) defview=0x{4:X} ({5}) WorkerW=0x{6:X} ({7}) monitor={8}",
            pid, shell.ToInt64(), progman.ToInt64(), Bounds(progman), defview.ToInt64(),
            Bounds(defview), workerw.ToInt64(), workerBounds, info.Monitor);
        if (rdp)
            topology += String.Format(" monitor_handle=0x{0:X} work={1} flags={2}", monitor.ToInt64(), info.Work, info.Flags);
        return new Observation {
            Topology = topology,
            Session = session, ProbeWindow = probe.ToInt64(), X = roi.Left, Y = roi.Top, Width = Width, Height = Height
        };
    }

    static void CheckOcclusion(IntPtr progman, IntPtr defview, IntPtr workerw, IntPtr probe, Rect roi)
    {
        // Conservative rectangle checks. A visible intersecting non-cloaked
        // window above Progman makes the sample unusable, regardless of transparency.
        IntPtr window = GetTopWindow(IntPtr.Zero);
        for (int i = 0; i < 4096 && window != IntPtr.Zero && window != progman; i++)
        {
            if (IsWindowVisible(window) && Bounds(window).Overlaps(roi))
            {
                uint cloaked;
                const int DwmwaCloaked = 14;
                Require(DwmGetWindowAttribute(window, DwmwaCloaked, out cloaked, sizeof(uint)) == 0 &&
                    cloaked != 0, "ROI occluded or ambiguous: overlapping top-level window above Progman.");
            }
            window = GetWindow(window, NextWindow);
        }
        Require(window == progman, "Top-level desktop order unavailable.");

        bool sawDefView = false;
        bool sawProbe = false;
        window = GetTopWindow(progman);
        for (int i = 0; i < 4096 && window != IntPtr.Zero && window != workerw; i++)
        {
            if (window == defview) sawDefView = true;
            else if (window == probe)
            {
                Require(sawDefView, "Probe above DefView.");
                sawProbe = true;
            }
            else
                Require(!IsWindowVisible(window) || !Bounds(window).Overlaps(roi),
                    "ROI occluded or ambiguous: overlapping Progman child.");
            window = GetWindow(window, NextWindow);
        }
        Require(window == workerw && sawDefView && (probe == IntPtr.Zero || sawProbe),
            "Could not verify DefView / probe / WorkerW sibling order.");
    }

    public static Bitmap Capture(Observation roi)
    {
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4));
        Require(previous != IntPtr.Zero, "Physical DPI context unavailable for capture.");
        Bitmap bitmap = null;
        bool copied = false;
        try
        {
            bitmap = new Bitmap(roi.Width, roi.Height, PixelFormat.Format24bppRgb);
            using (Graphics graphics = Graphics.FromImage(bitmap))
            {
                IntPtr source = GetDC(IntPtr.Zero);
                Require(source != IntPtr.Zero, "Screen DC unavailable.");
                try
                {
                    IntPtr dest = graphics.GetHdc();
                    try
                    {
                        const uint SrcCopyWithCaptureBlt = 0x40CC0020;
                        Require(BitBlt(dest, 0, 0, roi.Width, roi.Height, source, roi.X, roi.Y,
                            SrcCopyWithCaptureBlt), "Screen BitBlt failed.");
                    }
                    finally { graphics.ReleaseHdc(dest); }
                }
                finally { ReleaseDC(IntPtr.Zero, source); }
            }
            copied = true;
            return bitmap;
        }
        finally
        {
            bool restored = SetThreadDpiAwarenessContext(previous) != IntPtr.Zero;
            if (bitmap != null && (!copied || !restored)) bitmap.Dispose();
            Require(restored, "Capture DPI context restore failed.");
        }
    }

    public static PixelCounts Measure(Bitmap baseline, Bitmap frame)
    {
        Require(baseline.Width == frame.Width && baseline.Height == frame.Height, "ROI image size changed.");
        var counts = new PixelCounts { Total = frame.Width * frame.Height };
        for (int y = 0; y < frame.Height; y++)
        for (int x = 0; x < frame.Width; x++)
        {
            int before = baseline.GetPixel(x, y).ToArgb() & 0xFFFFFF;
            int current = frame.GetPixel(x, y).ToArgb() & 0xFFFFFF;
            if (before == MarkerRgb) counts.BaselineMarker++;
            if (current == MarkerRgb) counts.ExactMarker++;
            if (before == current) continue;
            counts.Changed++;
            if (current == MarkerRgb) counts.NewMarker++;
            else counts.OtherChanged++;
        }
        return counts;
    }
}
