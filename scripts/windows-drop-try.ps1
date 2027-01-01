# Drags files out of another program over the window of Wunoo, with the real mouse, and lets them go on a device. Only
# for a Windows that nobody uses, such as a machine at GitHub. Pictures of it go to the folder "seen".
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force seen | Out-Null
$files = 'one file.txt', 'zwei ä.txt' | ForEach-Object { $f = Join-Path $env:RUNNER_TEMP $_; Set-Content $f 'x'; $f }

# A small window that one can drag them out of. Where to, it gets as x,y,name.
$drags = @'
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name Win -Namespace Tries -MemberDefinition @"
[DllImport("user32.dll")] public static extern void mouse_event(uint how, int x, int y, uint data, System.IntPtr more);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool SetWindowPos(System.IntPtr w, System.IntPtr after, int x, int y, int cx, int cy, uint how);
[StructLayout(LayoutKind.Sequential)] public struct Dot { public int X, Y; }
[DllImport("user32.dll")] public static extern bool ClientToScreen(System.IntPtr w, ref Dot at);
"@
$w = [IntPtr]WINDOW
# In front of everything, without another size.
[void][Tries.Win]::SetWindowPos($w, [IntPtr](-1), 4, 4, 0, 0, 1)
Start-Sleep 1
$zero = New-Object Tries.Win+Dot
[void][Tries.Win]::ClientToScreen($w, [ref]$zero)
"the window begins at $($zero.X), $($zero.Y)"
$f = New-Object System.Windows.Forms.Form -Property @{ Width = 160; Height = 120; StartPosition = 'Manual'; Location = '850,600'; TopMost = $true; Text = 'Drags' }
$f.Add_MouseDown({
    $all = New-Object System.Collections.Specialized.StringCollection
    FILES | ForEach-Object { [void]$all.Add($_) }
    $data = New-Object System.Windows.Forms.DataObject
    $data.SetFileDropList($all)
    Write-Host "it ended with $($f.DoDragDrop($data, 'Copy'))"
})
# Another thread has the mouse, as this one is busy with the dragging.
$hand = [PowerShell]::Create().AddScript({
    param($m, $x0, $y0, $seen)
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    Start-Sleep 2
    foreach ($to in TARGETS) {
        $x, $y, $name = $to.Split(',')
        $x = $x0 + [int]$x; $y = $y0 + [int]$y
        [void]$m::SetCursorPos(930, 670); Start-Sleep -Milliseconds 400
        $m::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 400
        foreach ($i in 1..40) { [void]$m::SetCursorPos(930 + ($x - 930) * $i / 40, 670 + ($y - 670) * $i / 40); Start-Sleep -Milliseconds 20 }
        # A hand never keeps quite still.
        foreach ($i in 1..30) { [void]$m::SetCursorPos($x + $i % 2, $y); Start-Sleep -Milliseconds 30 }
        $r = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $b = New-Object System.Drawing.Bitmap $r.Width, $r.Height
        [System.Drawing.Graphics]::FromImage($b).CopyFromScreen($r.Location, [System.Drawing.Point]::Empty, $r.Size)
        $b.Save("$seen\$name.png")
        $m::mouse_event(4, 0, 0, 0, 0); Start-Sleep 1
    }
}).AddArgument([Tries.Win]).AddArgument($zero.X).AddArgument($zero.Y).AddArgument('SEEN')
$goes = $hand.BeginInvoke()
$t = New-Object System.Windows.Forms.Timer -Property @{ Interval = 200 }
$t.Add_Tick({ if ($goes.IsCompleted) { $f.Close() } }); $t.Start()
[System.Windows.Forms.Application]::Run($f)
$hand.Streams.Error | ForEach-Object { "the hand: $_" }
'@

function Drop($page, [string[]]$to, [string[]]$wants) {
    $env:WUNOO_STAYS = '1'
    $told = "$PWD/seen/drop-$page.out"
    $p = Start-Process $Exe -PassThru -ArgumentList 'gallery', "$env:RUNNER_TEMP/drop", $page -RedirectStandardOutput $told -RedirectStandardError "$told.err"
    try {
        foreach ($i in 1..60) { $p.Refresh(); if ($p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 500 }
        if ($p.MainWindowHandle -eq 0) { throw "$page`: there is no window" }
        Start-Sleep 3
        $quoted = { param($all) ($all | ForEach-Object { "'$_'" }) -join ', ' }
        $what = $drags.Replace('WINDOW', $p.MainWindowHandle).Replace('FILES', (& $quoted $files)).Replace('TARGETS', (& $quoted $to)).Replace('SEEN', "$PWD\seen")
        powershell -NoProfile -STA -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($what))) 2>&1 | Out-Host
        $got = @(Get-Content $told)
        if (($got -join '; ') -ne ($wants -join '; ')) { throw "$page`: it should be $($wants -join '; '), and is $($got -join '; ')" }
        "ok: $page, $($got -join '; ')"
    } finally {
        $env:WUNOO_STAYS = $null
        if (-not $p.HasExited) { $p | Stop-Process -Force }
    }
}

# Above the tablet, then above the menu, where it still has to be asked who gets them.
Drop 'several-800-light' '640,320,drop-tablet', '60,400,drop-nowhere' '2 files for t', '2 files for nobody yet'
Drop 'files-800-light' '400,145,drop-row', '60,400,drop-beside' '2 files for t', '2 files for nobody yet'
