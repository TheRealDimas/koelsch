param(
    [Parameter(Mandatory = $true)][string]$ShortcutPath
)

# Pin the installed Start Menu shortcut to the Windows taskbar.
# Uses the undocumented Taskband Pin COM object that Firefox and Edge use.
# Windows 11 24H2 and later accept the call without adding the pin.
$ErrorActionPreference = 'Stop'
try {
    if (-not (Test-Path -LiteralPath $ShortcutPath -PathType Leaf)) { exit 1 }
    if (-not ('KoelschTaskbarPin' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class KoelschTaskbarPin
{
    [ComImport]
    [Guid("90AA3A4E-1CBA-4233-B8BB-535773D48449")]
    [ClassInterface(ClassInterfaceType.None)]
    private class TaskbandPin
    {
    }

    [ComImport]
    [Guid("0DD79AE2-D156-45D4-9EEB-3B549769E940")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPinnedList3
    {
        [PreserveSig] void Dummy1();
        [PreserveSig] void Dummy2();
        [PreserveSig] void Dummy3();
        [PreserveSig] void Dummy4();
        [PreserveSig] void Dummy5();
        [PreserveSig] void Dummy6();
        [PreserveSig] void Dummy7();
        [PreserveSig] void Dummy8();
        [PreserveSig] void Dummy9();
        [PreserveSig] void Dummy10();
        [PreserveSig] void Dummy11();
        [PreserveSig] void Dummy12();
        [PreserveSig] void Dummy13();
        [PreserveSig] uint Modify(IntPtr unpin, IntPtr pin, uint caller);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern IntPtr ILCreateFromPathW(string path);

    [DllImport("shell32.dll", ExactSpelling = true)]
    private static extern void ILFree(IntPtr pidl);

    public static bool Pin(string path)
    {
        IntPtr pidl = ILCreateFromPathW(path);
        if (pidl == IntPtr.Zero) { return false; }
        try
        {
            IPinnedList3 list = (IPinnedList3)new TaskbandPin();
            return list.Modify(IntPtr.Zero, pidl, 4) == 0;
        }
        finally
        {
            ILFree(pidl);
        }
    }
}
'@
    }
    $path = (Resolve-Path -LiteralPath $ShortcutPath).ProviderPath
    if ([KoelschTaskbarPin]::Pin($path)) { exit 0 }
    exit 1
} catch {
    exit 1
}
