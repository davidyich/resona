# Run the unpacked release on a separate, never-activated Windows desktop.
# Only -ProtectedImport needs Node and the local 0.2.5 TypeScript modules.
param(
    [Parameter(Mandatory)][string]$Kit,
    [ValidateSet('Test','Stable')][string]$Channel = 'Test',
    [switch]$LibraryImport,
    [switch]$ProtectedImport
)
$ErrorActionPreference = 'Stop'
if ($ProtectedImport) { $LibraryImport = [switch]::Present }
if ($LibraryImport -and $Channel -ne 'Test') { throw 'Import checks require the Test channel' }
$base = (Resolve-Path "$PSScriptRoot/../../.artifacts").Path
$dir = Get-Item -LiteralPath $Kit
if ($dir.LinkType -or $dir.Parent.FullName -ne $base -or $dir.Name -notmatch "^kit-$Channel-[0-9a-f]{32}$") {
    throw 'Expected a local package.ps1 -Verify directory'
}
$bin = Get-Item -LiteralPath "$dir\portable"
$product = if ($Channel -eq 'Test') {'Resona Test'} else {'Resona'}
$hostExe = Get-Item -LiteralPath "$bin\resona.exe"
$clientExe = Get-Item -LiteralPath "$bin\resona-cli.exe"
$receipt = Get-Content -Raw -LiteralPath "$bin\build.json" | ConvertFrom-Json
if ($bin.LinkType -or $hostExe.LinkType -or $clientExe.LinkType -or $receipt.channel -cne $Channel -or
    $receipt.configuration -cne 'release' -or $hostExe.VersionInfo.ProductName -cne $product -or
    $hostExe.VersionInfo.ProductVersion -cne $receipt.version -or
    $receipt.executable -cne (Get-FileHash -LiteralPath $hostExe.FullName).Hash -or
    $receipt.notes -cne (Get-FileHash -LiteralPath "$bin\release-notes.md").Hash) {
    throw 'Unexpected release payload'
}

if (!('ResonaSmokeDesktop' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

public sealed class ResonaSmokeDesktop : IDisposable {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Startup {
        public int size;
        public string reserved, desktop, title;
        public int x, y, width, height, cols, rows, fill, flags;
        public short show, reservedBytes;
        public IntPtr reservedPtr, stdin, stdout, stderr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Info { public IntPtr process, thread; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left, top, right, bottom; }
    delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, uint flags, uint access, IntPtr security);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr pa, IntPtr ta,
        bool inherit, uint flags, string environment, string cwd, ref Startup startup, out Info info);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, Visit fn, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder title, int size);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Rect bounds);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr window, int msg, IntPtr wp, IntPtr lp, int flags, int ms, out IntPtr result);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, int msg, IntPtr wp, IntPtr lp);

    readonly string name = "ResonaSmoke" + Guid.NewGuid().ToString("N");
    readonly IntPtr desktop;
    public ResonaSmokeDesktop() {
        desktop = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0x1ff, IntPtr.Zero);
        if (desktop == IntPtr.Zero) throw new Win32Exception();
    }
    public void Dispose() { CloseDesktop(desktop); }

    public Process Launch(string exe, string cwd, string environment, bool wide) {
        var startup = new Startup { size=Marshal.SizeOf<Startup>(), desktop=name, flags=1, show=0 };
        var cmd = new StringBuilder("\"" + exe + "\" --lang=en --size=" + (wide ? "1030x748" : "560x410"));
        // CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT
        if (!CreateProcess(exe, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000400,
                           environment, cwd, ref startup, out var info)) throw new Win32Exception();
        try { return Process.GetProcessById(info.pid); }
        finally { CloseHandle(info.thread); CloseHandle(info.process); }
    }

    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
    public IntPtr Find(int owner, string product) {
        IntPtr found = IntPtr.Zero;
        EnumDesktopWindows(desktop, (window, _) => {
            GetWindowThreadProcessId(window, out int pid);
            if (owner != 0 && pid != owner) return true;
            var title = new StringBuilder(128);
            if (product == "#32770") GetClassName(window, title, title.Capacity);
            else GetWindowText(window, title, title.Capacity);
            if (title.ToString() != product || !GetClientRect(window, out var r) ||
                r.right < 500 || r.bottom < 300) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }
    public Process Owner(IntPtr window) {
        GetWindowThreadProcessId(window, out int pid);
        return Process.GetProcessById(pid);
    }
    public void CloseWindow(IntPtr window) {
        if (SendMessageTimeoutW(window, 0, IntPtr.Zero, IntPtr.Zero, 2, 5000, out _) == IntPtr.Zero ||
            !PostMessageW(window, 16, IntPtr.Zero, IntPtr.Zero)) throw new Exception("Unresponsive GPUI window");
    }
}
'@
}

function Invoke-LocalClient([string[]]$Command) {
    $info = [Diagnostics.ProcessStartInfo]::new($clientExe.FullName)
    $info.WorkingDirectory = $work.FullName
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.Environment.Clear()
    foreach ($key in $environment.Keys) { $info.Environment[$key] = $environment[$key] }
    foreach ($word in $Command) { $info.ArgumentList.Add($word) }
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $client = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $client.StandardOutput.ReadToEndAsync()
        $stderr = $client.StandardError.ReadToEndAsync()
        if (!$client.WaitForExit(15000)) { $client.Kill(); $client.WaitForExit(); throw 'CLI timed out' }
        if ($client.ExitCode -or $stderr.Result.Length) { throw "CLI failed with status $($client.ExitCode)" }
        $stdout.Result | ConvertFrom-Json
    } finally { $client.Dispose() }
}

$work = New-Item -ItemType Directory -Path "$dir\smoke-$([guid]::NewGuid().ToString('N'))"
$desktop = $null
$app = $null
try {
    # Exercise the local channel's default path. No profile override may mask an installed build.
    $profileDir = if ($Channel -eq 'Stable') { "$work\Resona GPUI\$product" } else { "$work\Resona GPUI Sandbox\$product" }
    $endpoint = "$profileDir\agent.json"
    $vault = New-Item -ItemType Directory -Path "$profileDir\vault" -Force
    $id = '00000000-0000-4000-8000-000000000001'
    $title = "$product synthetic note"
    $content = 'One synthetic paragraph'
    @{version=1;appVersion=$receipt.version;language='en';pendingAccess=$false} |
        ConvertTo-Json | Set-Content -LiteralPath "$profileDir\installation.json" -Encoding utf8NoBOM
    @{
        onboarded=$true; modelsReviewed=$true; uiLanguage='en'; cliEnabled=$true
        theme='dark'; glass=$false
        autoSync=$false; assistantEnabled=$false; autoTranscribe=$false; autoIndex=$false
        listen=$false; meetingKeys=@{start='';pause='';stop=''}; quitToTray=$false
        keys=@{}; recipes=@(); schedules=@{}; events=@()
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$vault\settings.json" -Encoding utf8NoBOM
    @{
        id=$id; title=$title; notes=$content; kind='note'; source='synthetic'; status='ready'
        createdAt=1740139200000; updatedAt=1740139200000; duration=0
        tracks=@(); segments=@(); objects=@()
    } | ConvertTo-Json | Set-Content -LiteralPath "$vault\$id.json" -Encoding utf8NoBOM

    # No inherited PATH, API keys, installed profile or process-global environment changes.
    $environment = @{
        APPDATA=$work.FullName; LOCALAPPDATA=$work.FullName; USERPROFILE=$work.FullName; HOME=$work.FullName
        TEMP=$work.FullName; TMP=$work.FullName
        PATH="$env:SystemRoot\System32;$env:SystemRoot"; SystemRoot=$env:SystemRoot; windir=$env:SystemRoot
    }
    $pairs = $environment.Keys | Sort-Object | ForEach-Object { "$_=$($environment[$_])" }
    $block = ($pairs -join [char]0) + [char]0 + [char]0
    $desktop = [ResonaSmokeDesktop]::new()
    $app = $desktop.Launch($hostExe.FullName, $work.FullName, $block, $LibraryImport.IsPresent)
    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    do {
        if ($app.HasExited) { throw "GPUI exited during startup with status $($app.ExitCode)" }
        if ([DateTime]::UtcNow -gt $deadline) { throw "No GPUI window or CLI endpoint (window=$handle, endpoint=$(Test-Path -LiteralPath $endpoint))" }
        Start-Sleep -Milliseconds 100
        $handle = $desktop.Find($app.Id, $product)
    } until ($handle -ne [IntPtr]::Zero -and (Test-Path -LiteralPath $endpoint))
    $modules = $app.Modules.ModuleName
    if ($modules -notcontains 'd3d11.dll' -or $modules -notcontains 'dxgi.dll' -or
        $modules -match '^(electron|node|webview2loader|msedgewebview2|libcef)\.') { throw 'Unexpected desktop runtime' }
    $note = Invoke-LocalClient @('get',$id)
    $hits = (Invoke-LocalClient @('search','synthetic')).hits
    if ($note.id -cne $id -or $note.kind -cne 'note' -or $note.title -cne $title -or $note.text -cne $content -or
        $null -ne $note.next -or $hits.Count -ne 1 -or $hits[0].id -cne $id) { throw 'Unexpected synthetic CLI response' }
    if ($LibraryImport) {
        . "$PSScriptRoot/../parity/windows-import.ps1"
    }
    $desktop.CloseWindow($handle)
    if (!$app.WaitForExit(10000) -or $app.ExitCode -or (Test-Path -LiteralPath $endpoint)) { throw 'Unclean GPUI shutdown' }
    "Verified $product $($receipt.version) on an isolated desktop, D3D11, CLI get/search and clean shutdown"
} finally {
    if ($app) {
        if (!$app.HasExited) { $app.Kill($true); $app.WaitForExit() }
        $app.Dispose()
    }
    if ($desktop) { $desktop.Dispose() }
    $cleanup = Get-Item -LiteralPath $work.FullName
    if ($cleanup.LinkType -or $cleanup.Parent.FullName -ne $dir.FullName -or $cleanup.Name -notmatch '^smoke-[a-f0-9]{32}$') {
        throw 'Unexpected smoke directory'
    }
    Remove-Item -LiteralPath $cleanup.FullName -Recurse -Force
}
