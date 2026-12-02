# Copies the icon and version resources from one exe into another (Windows resource API).
# Used after a GNU-toolchain build, which can't compile them without the Windows SDK's rc.exe:
#   .\tools\copy-exe-resources.ps1 -From E:\Games\JustPlay\JustPlay.exe -To target\...\game-launcher.exe
# -Version 0.4.0 rewrites the copied version details (Explorer, Task Manager) to that version.
param(
  [Parameter(Mandatory)] [string]$From,
  [Parameter(Mandatory)] [string]$To,
  [string]$Version
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class ResCopy {
    const uint LOAD_LIBRARY_AS_DATAFILE = 0x2;
    delegate bool EnumNameProc(IntPtr h, IntPtr type, IntPtr name, IntPtr param);
    delegate bool EnumLangProc(IntPtr h, IntPtr type, IntPtr name, ushort lang, IntPtr param);

    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryEx(string path, IntPtr file, uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr h);
    [DllImport("kernel32")] static extern bool EnumResourceNames(IntPtr h, IntPtr type, EnumNameProc f, IntPtr p);
    [DllImport("kernel32")] static extern bool EnumResourceLanguages(IntPtr h, IntPtr type, IntPtr name, EnumLangProc f, IntPtr p);
    [DllImport("kernel32")] static extern IntPtr FindResourceEx(IntPtr h, IntPtr type, IntPtr name, ushort lang);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr h, IntPtr res);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr data);
    [DllImport("kernel32")] static extern uint SizeofResource(IntPtr h, IntPtr res);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr BeginUpdateResource(string path, bool deleteExisting);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, uint size);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr h, bool discard);

    class Item { public int Type; public int Name; public ushort Lang; public byte[] Data; }

    // Rewrites a VS_VERSIONINFO's numbers (fixed part) and its version strings (same length only).
    static void SetVersion(byte[] data, int[] v) {
        for (int i = 0; i + 24 <= data.Length; i += 4) {
            if (BitConverter.ToUInt32(data, i) != 0xFEEF04BD) continue;
            int ms = (v[0] << 16) | v[1], ls = v[2] << 16;
            string old = (BitConverter.ToUInt16(data, i + 10)) + "." + BitConverter.ToUInt16(data, i + 8) + "." + BitConverter.ToUInt16(data, i + 14);
            foreach (int at in new[] { 8, 16 }) {
                BitConverter.GetBytes(ms).CopyTo(data, i + at);
                BitConverter.GetBytes(ls).CopyTo(data, i + at + 4);
            }
            var from = System.Text.Encoding.Unicode.GetBytes(old + "\0");
            var to = System.Text.Encoding.Unicode.GetBytes(v[0] + "." + v[1] + "." + v[2] + "\0");
            if (from.Length != to.Length) throw new Exception("version text " + old + " can't change length");
            for (int j = 0; j + from.Length <= data.Length; j += 2) {
                bool same = true;
                for (int k = 0; k < from.Length && same; k++) same = data[j + k] == from[k];
                if (same) to.CopyTo(data, j);
            }
            return;
        }
        throw new Exception("no fixed version info found");
    }

    public static int Copy(string from, string to, int[] version) {
        var src = LoadLibraryEx(from, IntPtr.Zero, LOAD_LIBRARY_AS_DATAFILE);
        if (src == IntPtr.Zero) throw new Exception("cannot open " + from + ": " + Marshal.GetLastWin32Error());
        var items = new List<Item>();
        try {
            foreach (int type in new[] { 3, 14, 16 }) { // RT_ICON, RT_GROUP_ICON, RT_VERSION
                EnumResourceNames(src, (IntPtr)type, (h, t, name, p) => {
                    if (((long)name >> 16) != 0) return true; // only numeric ids
                    EnumResourceLanguages(src, t, name, (h2, t2, n2, lang, p2) => {
                        var res = FindResourceEx(src, t2, n2, lang);
                        var size = SizeofResource(src, res);
                        var ptr = LockResource(LoadResource(src, res));
                        var data = new byte[size];
                        Marshal.Copy(ptr, data, 0, (int)size);
                        items.Add(new Item { Type = (int)t2, Name = (int)(long)n2, Lang = lang, Data = data });
                        return true;
                    }, IntPtr.Zero);
                    return true;
                }, IntPtr.Zero);
            }
        } finally { FreeLibrary(src); }
        if (items.Count == 0) return 0;
        if (version != null) foreach (var it in items) if (it.Type == 16) SetVersion(it.Data, version);
        var dst = BeginUpdateResource(to, false);
        if (dst == IntPtr.Zero) throw new Exception("cannot update " + to + ": " + Marshal.GetLastWin32Error());
        foreach (var it in items) {
            if (!UpdateResource(dst, (IntPtr)it.Type, (IntPtr)it.Name, it.Lang, it.Data, (uint)it.Data.Length)) {
                EndUpdateResource(dst, true);
                throw new Exception("UpdateResource failed: " + Marshal.GetLastWin32Error());
            }
        }
        if (!EndUpdateResource(dst, false)) throw new Exception("EndUpdateResource failed: " + Marshal.GetLastWin32Error());
        return items.Count;
    }
}
'@

$numbers = $null
if ($Version) { $numbers = [int[]]($Version.Split('.') | ForEach-Object { [int]$_ }) }
$count = [ResCopy]::Copy((Resolve-Path $From).Path, (Resolve-Path $To).Path, $numbers)
Write-Host "Copied $count icon/version resources from $From$(if ($Version) { " (version set to $Version)" })"
