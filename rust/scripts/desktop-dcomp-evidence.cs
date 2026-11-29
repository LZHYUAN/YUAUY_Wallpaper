using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using Accessibility;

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
    const int BlockerGuardPixels = 32;
    const int DwmwaCloaked = 14;
    const uint WsExLayered = 0x00080000;
    const int MarkerRgb = 0xF208BF;

    [StructLayout(LayoutKind.Sequential)]
    public struct Rect
    {
        public int Left, Top, Right, Bottom;

        public Rect(int left, int top, int right, int bottom)
        {
            Left = left;
            Top = top;
            Right = right;
            Bottom = bottom;
        }

        public Rect Intersect(Rect other)
        {
            return new Rect(Math.Max(Left, other.Left), Math.Max(Top, other.Top),
                Math.Min(Right, other.Right), Math.Min(Bottom, other.Bottom));
        }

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

        internal Rect WithBlockerGuard()
        {
            return new Rect(
                (int)Math.Max(int.MinValue, (long)Left - BlockerGuardPixels),
                (int)Math.Max(int.MinValue, (long)Top - BlockerGuardPixels),
                (int)Math.Min(int.MaxValue, (long)Right + BlockerGuardPixels),
                (int)Math.Min(int.MaxValue, (long)Bottom + BlockerGuardPixels));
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

    delegate bool MonitorCallback(IntPtr monitor, IntPtr dc, ref Rect bounds, IntPtr data);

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
        internal uint ExplorerPid;
        internal IntPtr DefView;
        public string Topology;
        public RdpSession Session;
        public long ProbeWindow;
        public int X, Y, Width, Height, ClientX, ClientY;
    }

    public sealed class PixelCounts
    {
        public int Total, BaselineMarker, ExactMarker, NewMarker, Changed, OtherChanged;
    }

    public sealed class Blocker
    {
        public string Hwnd, ProcessBasename, Class;
        public uint? Pid, CloakFlags, ExtendedStyle, LayeredFlags;
        public Rect Bounds;
        public bool Visible;
        public int CloakHResult;
        public byte? GlobalAlpha;

        public string LayeredAlphaStatus
        {
            get
            {
                if (!ExtendedStyle.HasValue) return "unknown_style";
                if ((ExtendedStyle.Value & WsExLayered) == 0) return "not_layered";
                if (!LayeredFlags.HasValue) return "query_failed";
                return GlobalAlpha.HasValue ? "known" : "no_global_alpha";
            }
        }

        public void RecordLayeredAttributes(bool succeeded, uint flags, byte alpha)
        {
            const uint LwaAlpha = 2;
            LayeredFlags = succeeded ? (uint?)flags : null;
            GlobalAlpha = succeeded && (flags & LwaAlpha) != 0 ? (byte?)alpha : null;
        }
    }

    public sealed class BlockerInventory
    {
        internal const int ReportLimit = 64;
        public int TopLevelCount, ProgmanChildCount, EligibleMonitors;
        public Rect? Roi;
        public readonly List<Blocker> TopLevel = new List<Blocker>();
        public readonly List<Blocker> ProgmanChildren = new List<Blocker>();
        public int OmittedCount { get { return TopLevelCount + ProgmanChildCount - TopLevel.Count - ProgmanChildren.Count; } }
        public string Result { get { return Roi.HasValue ? "ROI_FIT" : "NO_FIT"; } }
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
    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    static extern int GetClassNameW(IntPtr window, StringBuilder name, int capacity);
    [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
    static extern uint GetWindowLongW(IntPtr window, int index);
    [DllImport("kernel32.dll")] static extern void SetLastError(uint code);
    [DllImport("user32.dll")]
    static extern bool GetLayeredWindowAttributes(IntPtr window, IntPtr colorKey, out byte alpha, out uint flags);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window, ref Point point);
    [DllImport("user32.dll")]
    static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorCallback callback, IntPtr data);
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

    static Rect ScreenClient(IntPtr window, out Rect client)
    {
        Require(GetClientRect(window, out client), "Desktop host client bounds unavailable.");
        Point start = ScreenPoint(window, client.Left, client.Top);
        Point end = ScreenPoint(window, client.Right, client.Bottom);
        return new Rect(start.X, start.Y, end.X, end.Y);
    }

    static Point ClientPosition(IntPtr parent, Rect roi, Rect client)
    {
        var start = new Point { X = roi.Left, Y = roi.Top };
        var end = new Point { X = roi.Right, Y = roi.Bottom };
        Require(ScreenToClient(parent, ref start) && ScreenToClient(parent, ref end),
            "Screen-to-client mapping failed.");
        Require(start.X >= 0 && start.Y >= 0 && (long)end.X - start.X == Width &&
            (long)end.Y - start.Y == Height && client.Contains(new Rect(start.X, start.Y, end.X, end.Y)),
            "The physical ROI does not map to a same-sized rectangle in the Progman client.");
        Point screenStart = ScreenPoint(parent, start.X, start.Y);
        Point screenEnd = ScreenPoint(parent, end.X, end.Y);
        Require(screenStart.X == roi.Left && screenStart.Y == roi.Top &&
            screenEnd.X == roi.Right && screenEnd.Y == roi.Bottom, "Progman client mapping did not round-trip.");
        return start;
    }

    static Rect[] MonitorBounds()
    {
        var monitors = new List<Rect>();
        MonitorCallback collect = delegate(IntPtr monitor, IntPtr dc, ref Rect bounds, IntPtr data)
        {
            if (monitors.Count == 64 || bounds.Left >= bounds.Right || bounds.Top >= bounds.Bottom)
                return false;
            monitors.Add(bounds);
            return true;
        };
        Require(EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, collect, IntPtr.Zero) && monitors.Count != 0,
            "Could not enumerate valid monitor bounds within the 64-monitor limit.");
        return monitors.ToArray();
    }

    public static Rect SelectRoi(Rect client, Rect worker, Rect[] monitors, Rect[] topLevel, Rect[] children)
    {
        int eligible;
        Rect? best = FindRoi(client, worker, monitors, topLevel, children, out eligible);
        if (!best.HasValue)
            throw new InvalidOperationException(String.Format(
                "No unobstructed {0}x{1} ROI across {2} monitor intersections of sufficient size ({3} top-level, {4} Progman child blockers).",
                Width, Height, eligible, topLevel.Length, children.Length));
        return best.Value;
    }

    public static Rect MapNominatedRoi(Rect screenClient, int clientX, int clientY)
    {
        Require(clientX >= 0 && clientY >= 0 && (long)clientX + Width <= int.MaxValue &&
            (long)clientY + Height <= int.MaxValue, "Invalid nominated Progman client position.");
        int x = checked(screenClient.Left + clientX);
        int y = checked(screenClient.Top + clientY);
        return new Rect(x, y, checked(x + Width), checked(y + Height));
    }

    static Rect? FindRoi(Rect client, Rect worker, Rect[] monitors, Rect[] topLevel, Rect[] children, out int eligible)
    {
        var blockers = new List<Rect>(topLevel.Length + children.Length);
        foreach (Rect blocker in topLevel) blockers.Add(blocker.WithBlockerGuard());
        foreach (Rect blocker in children) blockers.Add(blocker.WithBlockerGuard());
        blockers.Sort((a, b) => a.Left.CompareTo(b.Left));
        Rect host = client.Intersect(worker);
        Rect? best = null;
        eligible = 0;
        int remainingChecks = 4000000;
        foreach (Rect monitor in monitors)
        {
            Rect area = host.Intersect(monitor);
            if ((long)area.Right - area.Left < Width || (long)area.Bottom - area.Top < Height)
                continue;
            eligible++;
            var rows = new SortedSet<int> { area.Top };
            var local = new List<Rect>();
            foreach (Rect blocker in blockers)
            {
                if (!blocker.Overlaps(area)) continue;
                local.Add(blocker);
                // Moving down can first open a gap at the bottom of a blocker.
                if (blocker.Bottom > area.Top && (long)blocker.Bottom + Height <= area.Bottom)
                    rows.Add(blocker.Bottom);
            }
            foreach (int y in rows)
            {
                long x = area.Left;
                foreach (Rect blocker in local)
                {
                    if (--remainingChecks < 0)
                        throw new InvalidOperationException(String.Format(
                            "Safe ROI search exceeded its check budget ({0} top-level, {1} Progman child blockers).",
                            topLevel.Length, children.Length));
                    if (x + Width <= blocker.Left) break;
                    if (blocker.Top < y + Height && blocker.Bottom > y && blocker.Right > x)
                        x = blocker.Right;
                }
                if (x + Width > area.Right) continue;
                if (!best.HasValue || y < best.Value.Top || (y == best.Value.Top && x < best.Value.Left))
                    best = new Rect((int)x, y, (int)(x + Width), y + Height);
                break;
            }
        }
        return best;
    }

    public static bool ProbeVisible()
    {
        IntPtr progman = FindWindow("Progman", null);
        if (progman == IntPtr.Zero) return false;
        return IsWindowVisible(UniqueChild(progman, "STATIC", ProbeTitle));
    }

    public static IntPtr GetConsoleIconList(Observation observed)
    {
        uint caller = ProcessSession(GetCurrentProcessId());
        ValidateConsoleSession(caller, WTSGetActiveConsoleSessionId());
        Require(caller != 0 && ProcessSession(observed.ExplorerPid) == caller,
            "The verified Explorer must share the active console session.");
        IntPtr defview = observed.DefView;
        Require(IsWindowVisible(defview) && Owner(defview) == observed.ExplorerPid,
            "The verified Explorer DefView is no longer available.");
        IntPtr list = UniqueChild(defview, "SysListView32", null);
        Require(list != IntPtr.Zero && IsWindowVisible(list) && Owner(list) == observed.ExplorerPid,
            "A unique visible Explorer SysListView32 child under verified DefView is required.");
        return list;
    }

    const uint ObjIdClient = unchecked((uint)-4);
    const int ChildIdSelf = 0;
    const int RoleSystemList = 0x21;
    const int RoleSystemListItem = 0x22;
    const int StateSystemSelected = 0x2;
    const int StateSystemSelectable = 0x200000;
    const int UnusableIconStates = 0x1 | 0x8000 | 0x10000; // UNAVAILABLE, INVISIBLE, OFFSCREEN

    [DllImport("oleacc.dll", ExactSpelling = true)]
    static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint objectId, ref Guid iid,
        [MarshalAs(UnmanagedType.Interface)] out IAccessible accessible);

    [DllImport("oleacc.dll", ExactSpelling = true)]
    static extern int WindowFromAccessibleObject([MarshalAs(UnmanagedType.Interface)] IAccessible accessible,
        out IntPtr hwnd);

    public sealed class IconTarget
    {
        public int ChildId { get; private set; }
        public Rect Bounds { get; private set; }
        readonly int childCount;
        readonly string name;

        public IconTarget(int childId, int childCount, object role, string name, Rect bounds, int x, int y)
        {
            Require(Object.Equals(role, RoleSystemListItem), "MSAA did not expose a list item role.");
            Require(!String.IsNullOrWhiteSpace(name), "MSAA did not expose a nonempty name for the icon.");
            Require(ContainsPoint(bounds, x, y), "The MSAA icon physical rectangle does not contain the target.");
            ChildId = childId;
            Bounds = bounds;
            this.childCount = childCount;
            this.name = name;
        }

        public void AssertSame(IconTarget current)
        {
            Require(ChildId == current.ChildId && childCount == current.childCount &&
                String.Equals(name, current.name, StringComparison.Ordinal) && Bounds.Equals(current.Bounds),
                "The nominated MSAA icon identity or physical rectangle changed.");
        }
    }

    public sealed class IconSelectionRead
    {
        public IconTarget Target;
        public bool Selected;
        public long StartTicks, EndTicks;
        public string StartUtc, EndUtc;
    }

    static bool ContainsPoint(Rect bounds, int x, int y)
    {
        return bounds.Left <= x && x < bounds.Right && bounds.Top <= y && y < bounds.Bottom;
    }

    public static int ReadIconChildId(object hit, int childCount)
    {
        // A ListView item must resolve to one positive integer child ID.
        // Reject CHILDID_SELF, empty or object-valued results and invalid indices.
        Require(hit is int && (int)hit > 0 && (int)hit <= childCount,
            "MSAA hit testing did not identify one ListView child at the physical point.");
        return (int)hit;
    }

    public static bool DecodeIconSelection(object value)
    {
        Require(value is int && (int)value >= 0 && ((int)value & StateSystemSelectable) != 0 &&
            ((int)value & UnusableIconStates) == 0, "MSAA did not report a visible selectable icon.");
        return ((int)value & StateSystemSelected) != 0;
    }

    static IconTarget ReadIconTarget(IAccessible list, int x, int y)
    {
        int childCount = list.accChildCount;
        int id = ReadIconChildId(list.accHitTest(x, y), childCount);
        object role = list.get_accRole(id);
        string name = list.get_accName(id);
        int left, top, width, height;
        list.accLocation(out left, out top, out width, out height, id);
        var bounds = new Rect(left, top, checked(left + width), checked(top + height));
        return new IconTarget(id, childCount, role, name, bounds, x, y);
    }

    public static IconSelectionRead ReadIconSelection(Observation observed, IntPtr expectedList,
        IconTarget expectedTarget, int x, int y, Stopwatch clock)
    {
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); // PER_MONITOR_AWARE_V2
        Require(previous != IntPtr.Zero, "Physical DPI context unavailable for MSAA.");
        IAccessible list = null;
        try
        {
            Require(GetConsoleIconList(observed) == expectedList, "The Explorer icon list HWND changed.");
            Rect client;
            Require(ContainsPoint(ScreenClient(expectedList, out client), x, y),
                "The physical point is outside the Explorer icon list client area.");
            Guid iid = typeof(IAccessible).GUID;
            int hr = AccessibleObjectFromWindow(expectedList, ObjIdClient, ref iid, out list);
            Require(hr == 0 && list != null,
                String.Format("MSAA Explorer list client query failed (HRESULT 0x{0:X8}).", hr));
            IntPtr ownerWindow;
            Require(WindowFromAccessibleObject(list, out ownerWindow) == 0 && ownerWindow == expectedList &&
                Object.Equals(list.get_accRole(ChildIdSelf), RoleSystemList),
                "MSAA client identity or Explorer list role mismatch.");
            IconTarget target = ReadIconTarget(list, x, y);
            if (expectedTarget != null) expectedTarget.AssertSame(target);

            string startUtc = DateTime.UtcNow.ToString("o");
            long startTicks = clock.ElapsedTicks;
            object state = list.get_accState(target.ChildId);
            long endTicks = clock.ElapsedTicks;
            string endUtc = DateTime.UtcNow.ToString("o");

            target.AssertSame(ReadIconTarget(list, x, y));
            Require(GetConsoleIconList(observed) == expectedList, "The Explorer icon list HWND changed.");
            return new IconSelectionRead
            {
                Target = target, Selected = DecodeIconSelection(state),
                StartTicks = startTicks, EndTicks = endTicks, StartUtc = startUtc, EndUtc = endUtc
            };
        }
        finally
        {
            try { if (list != null) Marshal.ReleaseComObject(list); }
            finally
            {
                Require(SetThreadDpiAwarenessContext(previous) != IntPtr.Zero, "DPI context restore failed.");
            }
        }
    }

    public static Observation SelectDesktop(bool rdp)
    {
        return Observe(0, rdp, null);
    }

    public static Observation SelectDesktop(bool rdp, List<Blocker> excludedCuaOverlays)
    {
        return Observe(0, rdp, null, excludedCuaOverlays);
    }

    public static Observation SelectNominatedConsoleDesktop(int clientX, int clientY, List<Blocker> excludedCuaOverlays)
    {
        return Observe(0, false, null, null, excludedCuaOverlays, new Point { X = clientX, Y = clientY });
    }

    public static Observation Observe(int probePid, bool rdp, Observation pinned)
    {
        return Observe(probePid, rdp, pinned, null, null);
    }

    public static Observation Observe(int probePid, bool rdp, Observation pinned, List<Blocker> excludedCuaOverlays)
    {
        return Observe(probePid, rdp, pinned, null, excludedCuaOverlays);
    }

    public static BlockerInventory InventoryBlockers()
    {
        return InventoryBlockers(null);
    }

    public static BlockerInventory InventoryBlockers(List<Blocker> excludedCuaOverlays)
    {
        var inventory = new BlockerInventory();
        Observe(0, false, null, inventory, excludedCuaOverlays);
        return inventory;
    }

    static Observation Observe(int probePid, bool rdp, Observation pinned, BlockerInventory inventory,
        List<Blocker> excludedCuaOverlays, Point? nominated = null)
    {
        // Passing an audit list opts this console observation into geometry-only exclusion.
        Require(!rdp || excludedCuaOverlays == null, "Experimental CUA exclusion requires the console.");
        // Physical coordinates for this thread only, restored on every path.
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); // PER_MONITOR_AWARE_V2
        Require(previous != IntPtr.Zero, "Physical DPI context unavailable.");
        try { return ObservePhysical(probePid, rdp, pinned, inventory, excludedCuaOverlays, nominated); }
        finally
        {
            Require(SetThreadDpiAwarenessContext(previous) != IntPtr.Zero, "DPI context restore failed.");
        }
    }

    static Observation ObservePhysical(int probePid, bool rdp, Observation pinned, BlockerInventory inventory,
        List<Blocker> excludedCuaOverlays, Point? nominated)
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

        Rect client, workerClient;
        Rect screenClient = ScreenClient(progman, out client);
        Rect workerBounds = Bounds(workerw);
        Rect screenWorkerClient = ScreenClient(workerw, out workerClient);
        Rect screenWorker = screenWorkerClient.Intersect(workerBounds);
        Rect roi;
        if (pinned != null)
            roi = new Rect(pinned.X, pinned.Y, checked(pinned.X + Width), checked(pinned.Y + Height));
        else if (nominated.HasValue)
            roi = MapNominatedRoi(screenClient, nominated.Value.X, nominated.Value.Y);
        else
            roi = screenClient.Intersect(screenWorker);
        if (pinned != null || nominated.HasValue)
        {
            string kind = pinned != null ? "Pinned" : "Nominated";
            Require(screenClient.Contains(roi), kind + " ROI exceeds the Progman client.");
            Require(screenWorker.Contains(roi), kind + " ROI exceeds the WorkerW bounds.");
        }
        List<Rect> topLevel, children;
        ReadBlockers(progman, defview, workerw, probe, roi, inventory, excludedCuaOverlays, out topLevel, out children);
        Rect[] topLevelBounds = topLevel.ToArray();
        Rect[] childBounds = children.ToArray();
        if (inventory != null)
        {
            inventory.TopLevelCount = topLevelBounds.Length;
            inventory.ProgmanChildCount = childBounds.Length;
            inventory.Roi = FindRoi(screenClient, screenWorker, MonitorBounds(),
                topLevelBounds, childBounds, out inventory.EligibleMonitors);
            if (!inventory.Roi.HasValue) return null;
            roi = inventory.Roi.Value;
        }
        else if (pinned == null && !nominated.HasValue)
            roi = SelectRoi(screenClient, screenWorker, MonitorBounds(), topLevelBounds, childBounds);
        CheckOcclusion(roi, topLevelBounds, childBounds);
        Point position = ClientPosition(progman, roi, client);
        if (nominated.HasValue)
            Require(position.X == nominated.Value.X && position.Y == nominated.Value.Y,
                "Nominated Progman client position changed during physical mapping.");

        IntPtr monitor = MonitorFromRect(ref roi, 0); // MONITOR_DEFAULTTONULL
        var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
        Require(monitor != IntPtr.Zero && GetMonitorInfo(monitor, ref info) && info.Monitor.Contains(roi),
            "ROI must be fully on a single monitor.");
        if (probe != IntPtr.Zero)
        {
            Rect actual = Bounds(probe);
            Require(actual.Contains(roi) && roi.Contains(actual), "Live probe bounds differ from the physical ROI.");
        }

        string topology = String.Format("pid={0} shell=0x{1:X} progman=0x{2:X} ({3}) defview=0x{4:X} ({5}) WorkerW=0x{6:X} ({7}) monitor={8} progman_client={9} worker_client={10} monitor_handle=0x{11:X}",
            pid, shell.ToInt64(), progman.ToInt64(), Bounds(progman), defview.ToInt64(),
            Bounds(defview), workerw.ToInt64(), workerBounds, info.Monitor, screenClient, screenWorkerClient, monitor.ToInt64());
        if (rdp)
            topology += String.Format(" work={0} flags={1}", info.Work, info.Flags);
        return new Observation {
            Topology = topology,
            ExplorerPid = pid, DefView = defview,
            Session = session, ProbeWindow = probe.ToInt64(), X = roi.Left, Y = roi.Top, Width = Width, Height = Height,
            ClientX = position.X, ClientY = position.Y
        };
    }

    static void ReadBlockers(IntPtr progman, IntPtr defview, IntPtr workerw, IntPtr probe, Rect region,
        BlockerInventory inventory, List<Blocker> excludedCuaOverlays, out List<Rect> topLevel, out List<Rect> children)
    {
        // Include nearby blockers whose guard bands reach the search area or pinned ROI.
        // Store the original bounds so selection and occlusion checks apply the same margin once.
        topLevel = new List<Rect>();
        children = new List<Rect>();
        IntPtr window = GetTopWindow(IntPtr.Zero);
        for (int i = 0; i < 4096 && window != IntPtr.Zero && window != progman; i++)
        {
            if (IsWindowVisible(window))
            {
                Rect bounds = Bounds(window);
                if (bounds.WithBlockerGuard().Overlaps(region))
                {
                    uint cloaked;
                    int status = DwmGetWindowAttribute(window, DwmwaCloaked, out cloaked, sizeof(uint));
                    if (status != 0 || cloaked == 0)
                    {
                        bool report = inventory != null && inventory.TopLevel.Count < BlockerInventory.ReportLimit;
                        Blocker blocker = report || excludedCuaOverlays != null ?
                            ReadBlocker(window, bounds, status, cloaked) : null;
                        if (!TryExcludeTopLevelCuaOverlay(blocker, excludedCuaOverlays))
                        {
                            topLevel.Add(bounds);
                            if (report) inventory.TopLevel.Add(blocker);
                        }
                    }
                }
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
            else if (IsWindowVisible(window))
            {
                Rect bounds = Bounds(window);
                if (bounds.WithBlockerGuard().Overlaps(region))
                {
                    children.Add(bounds);
                    if (inventory != null && inventory.TopLevel.Count + inventory.ProgmanChildren.Count < BlockerInventory.ReportLimit)
                    {
                        uint cloaked;
                        int status = DwmGetWindowAttribute(window, DwmwaCloaked, out cloaked, sizeof(uint));
                        inventory.ProgmanChildren.Add(ReadBlocker(window, bounds, status, cloaked));
                    }
                }
            }
            window = GetWindow(window, NextWindow);
        }
        Require(window == workerw && sawDefView && (probe == IntPtr.Zero || sawProbe),
            "Could not verify DefView / probe / WorkerW sibling order.");
    }

    public static bool TryExcludeTopLevelCuaOverlay(Blocker blocker, List<Blocker> excludedCuaOverlays)
    {
        if (excludedCuaOverlays == null || blocker == null || blocker.Pid.GetValueOrDefault() == 0 ||
            !String.Equals(blocker.ProcessBasename, "cua-driver", StringComparison.Ordinal) ||
            !String.Equals(blocker.Class, "Cua.AgentCursorOverlay", StringComparison.Ordinal))
            return false;
        excludedCuaOverlays.Add(blocker);
        return true;
    }

    static Blocker ReadBlocker(IntPtr window, Rect bounds, int cloakStatus, uint cloakFlags)
    {
        var blocker = new Blocker {
            Hwnd = String.Format("0x{0:X}", window.ToInt64()), Bounds = bounds, Visible = true,
            CloakHResult = cloakStatus, CloakFlags = cloakStatus == 0 ? (uint?)cloakFlags : null
        };
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) != 0 && pid != 0)
        {
            blocker.Pid = pid;
            blocker.ProcessBasename = ReadProcessBasename(pid);
        }

        var cls = new StringBuilder(256);
        if (GetClassNameW(window, cls, cls.Capacity) != 0) blocker.Class = cls.ToString();
        const int GwlExStyle = -20;
        // .NET Framework does not clear the native last error before this call.
        SetLastError(0);
        uint style = GetWindowLongW(window, GwlExStyle);
        if (style == 0 && Marshal.GetLastWin32Error() != 0) return blocker;
        blocker.ExtendedStyle = style;
        if ((style & WsExLayered) != 0)
        {
            byte alpha;
            uint flags;
            bool succeeded = GetLayeredWindowAttributes(window, IntPtr.Zero, out alpha, out flags);
            blocker.RecordLayeredAttributes(succeeded, flags, alpha);
        }
        return blocker;
    }

    static string ReadProcessBasename(uint pid)
    {
        if (pid > int.MaxValue) return null;
        try
        {
            using (Process process = Process.GetProcessById((int)pid))
            {
                string name = process.ProcessName;
                return name.Length <= 256 ? name : name.Substring(0, 256);
            }
        }
        catch (ArgumentException) { return null; }
        catch (InvalidOperationException) { return null; }
        catch (System.ComponentModel.Win32Exception) { return null; }
    }

    public static void CheckOcclusion(Rect roi, Rect[] topLevel, Rect[] children)
    {
        foreach (Rect blocker in topLevel)
            Require(!blocker.WithBlockerGuard().Overlaps(roi),
                "ROI occluded or ambiguous: overlapping top-level window above Progman or its guard band.");
        foreach (Rect blocker in children)
            Require(!blocker.WithBlockerGuard().Overlaps(roi),
                "ROI occluded or ambiguous: overlapping Progman child or its guard band.");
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
