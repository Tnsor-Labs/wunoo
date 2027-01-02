# Tries the installer on a Windows that nobody uses, such as a machine at GitHub.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Wunoo.lnk"
$app = "$env:LOCALAPPDATA\Programs\Wunoo"
$host_ = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\app.wunoo.host'

function Must($what, $is) { if ($is) { "ok: $what" } else { throw "not so: $what" } }
function Run($exe, [string[]]$with) {
    $p = Start-Process $exe -ArgumentList $with -PassThru
    if (-not $p.WaitForExit(90000)) { throw "$exe does not end" }
    Must "$(Split-Path -Leaf $exe) ends well" ($p.ExitCode -eq 0)
}

Run (Resolve-Path $Setup).Path '/VERYSILENT', '/SUPPRESSMSGBOXES'
Must 'it is there' (Test-Path "$app\wunoo.exe")
Must 'it is in the start menu' (Test-Path $link)
Must 'it starts with Windows' ((Get-ItemProperty $key).Wunoo -like "*wunoo.exe*--hidden")
Must 'browsers find it' (Test-Path (Get-ItemProperty $host_).'(default)')
$version = & "$app\wunoo.exe" --version | Out-String
Must "it says its version: $($version.Trim())" ($version -match '^wunoo \d')
Start-Process "$app\wunoo.exe" -ArgumentList '--hidden'
Start-Sleep 5
Must 'it runs' (Get-Process wunoo -ErrorAction SilentlyContinue)
if (Test-Path target/wunoo.apk) {
    $says = & "$app\wunoo.exe" status | Out-String | ConvertFrom-Json
    Must 'it has the app for phones' ($says.pairing.can_give -eq $true)
}
# It is there all day, so it may take next to nothing while nothing happens.
Start-Sleep 15
$p = Get-Process wunoo | Select-Object -First 1
$before = $p.TotalProcessorTime.TotalMilliseconds
Start-Sleep 20
$p.Refresh()
$ms = $p.TotalProcessorTime.TotalMilliseconds - $before
Must ('it takes {0:n2} % of a processor and {1:n0} MB of memory, {2:n0} MB of them its own, while nothing happens' -f ($ms / 200), ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB)) ($ms -lt 600)
# Over the one that runs, as an update does.
Run (Resolve-Path $Setup).Path '/VERYSILENT', '/SUPPRESSMSGBOXES'
Run "$app\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES'
# That one only starts a copy of itself, which does the work and may take a while.
function Left {
    if (Test-Path "$app\wunoo.exe") { 'the program' }
    if (Test-Path $link) { 'its place in the start menu' }
    if ((Get-ItemProperty $key).Wunoo) { 'the start with Windows' }
    if (Test-Path $host_) { 'what browsers find' }
}
$until = (Get-Date).AddSeconds(40)
while ((Left) -and (Get-Date) -lt $until) { Start-Sleep 1 }
Must "nothing of it is left$(if (Left) { ', but ' + ((Left) -join ', ') })" (-not (Left))
