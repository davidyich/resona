param([long] $Window, [string] $Resources)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class Taskbar {
    [DllImport("user32.dll")]
    public static extern IntPtr SendMessageW(IntPtr window, uint message, int wParam, int lParam);

    [StructLayout(LayoutKind.Sequential, Pack=4)]
    public struct Key { public Guid format; public uint id; }

    [ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out Key key);
        void GetValue(ref Key key, IntPtr value);
    }
    [DllImport("shell32.dll", PreserveSig=false)]
    static extern void SHGetPropertyStoreForWindow(IntPtr window, ref Guid iid, out IPropertyStore store);
    [DllImport("ole32.dll")]
    static extern int PropVariantClear(IntPtr value);

    public static string AppProperty(IntPtr window, uint id) {
        var iid = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        SHGetPropertyStoreForWindow(window, ref iid, out store);
        var key = new Key { format = new Guid("9f4c2855-9f79-4b39-a8d0-e1d42de1d5f3"), id = id };
        var value = Marshal.AllocCoTaskMem(24);
        try {
            store.GetValue(ref key, value);
            return Marshal.ReadInt16(value) == 31 ? Marshal.PtrToStringUni(Marshal.ReadIntPtr(value, 8)) : null;
        } finally {
            PropVariantClear(value);
            Marshal.FreeCoTaskMem(value);
        }
    }
}
"@

# Explorer uses the group's relaunch resource as well as each window's WM_GETICON.
$icon = Join-Path $Resources 'app\dist\icon-test.ico'
$group = [Taskbar]::AppProperty([IntPtr]$Window, 5)
if ($group -ne 'run.devos.resona.test.app') { throw "Unexpected Test taskbar group '$group'" }
$resource = [Taskbar]::AppProperty([IntPtr]$Window, 3)
if (!(Test-Path -LiteralPath $icon) -or $resource -ne "$icon,0") {
    throw "Unexpected Test taskbar icon resource '$resource'"
}
$expected = [Drawing.Bitmap]::FromFile((Join-Path $Resources 'app\dist\icon-test-32.png'))
foreach ($size in 0,1) {
    $handle = [Taskbar]::SendMessageW([IntPtr]$Window, 0x7f, $size, 0)
    $actual = [Drawing.Icon]::FromHandle($handle).ToBitmap()
    if ($actual.Size -ne $expected.Size) { throw "Unexpected taskbar bitmap size $($actual.Size)" }
    foreach ($x in 8,16,24) {
        foreach ($y in 8,16,24) {
            if ($actual.GetPixel($x,$y).ToArgb() -ne $expected.GetPixel($x,$y).ToArgb()) {
                throw 'The packaged window icon does not match the Test tile'
            }
        }
    }
    $actual.Dispose()
}
$expected.Dispose()
Write-Output 'Windows taskbar group and both window icons match Resona Test'
