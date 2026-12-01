# Read-only footprint of the running apps (v1.1 vs v2), the way report A.4 measured v1.1:
# process tree by parent id, private / working set, handles, threads, GDI / USER objects
# (GetGuiResources), CPU time over idle windows. Nothing is started, focused or sent input.
#
#   powershell -NoProfile -File live.ps1 -Out FILE [-IdleSeconds 120] [-Runs 3]
param([string]$Out, [int]$IdleSeconds = 120, [int]$Runs = 3)

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Gui {
  [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr h, uint flags);
  public static uint[] Get(int pid) {
    IntPtr h = OpenProcess(0x1000, false, pid);
    if (h == IntPtr.Zero) return new uint[] {0, 0};
    try { return new uint[] { GetGuiResources(h, 0), GetGuiResources(h, 1) }; } finally { CloseHandle(h); }
  }
}
"@

function Tree([int]$root) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine, CreationDate
  $ids = New-Object System.Collections.Generic.List[int]
  $ids.Add($root)
  $grew = $true
  while ($grew) {
    $grew = $false
    foreach ($p in $all) {
      if ($ids.Contains([int]$p.ParentProcessId) -and -not $ids.Contains([int]$p.ProcessId)) {
        # a parent id can be reused by an unrelated, older process: children must be younger
        $parent = $all | Where-Object { $_.ProcessId -eq $p.ParentProcessId } | Select-Object -First 1
        if ($parent -and $p.CreationDate -lt $parent.CreationDate) { continue }
        $ids.Add([int]$p.ProcessId); $grew = $true
      }
    }
  }
  $all | Where-Object { $ids.Contains([int]$_.ProcessId) }
}

function Kind($p) {
  if ($p.Name -ne 'msedgewebview2.exe') { return 'host' }
  if ($p.CommandLine -match '--type=([a-z-]+)') {
    $t = $Matches[1]
    if ($t -eq 'utility' -and $p.CommandLine -match '--utility-sub-type=([\w.]+)') { return "utility:$($Matches[1])" }
    return $t
  }
  return 'browser'
}

function Sample($name, [int]$root) {
  $procs = Tree $root
  $rows = foreach ($p in $procs) {
    $g = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
    if (-not $g) { continue }
    $gui = [Gui]::Get($p.ProcessId)
    [pscustomobject]@{
      app = $name; pid = $p.ProcessId; kind = (Kind $p)
      private_mb = [math]::Round($g.PrivateMemorySize64 / 1MB, 2)
      ws_mb = [math]::Round($g.WorkingSet64 / 1MB, 2)
      handles = $g.HandleCount; threads = $g.Threads.Count
      gdi = $gui[0]; user = $gui[1]
      cpu_s = $g.TotalProcessorTime.TotalSeconds
    }
  }
  $rows
}

$v1 = Get-Process gaeunmemo -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "*\AppData\Local\GaeunMemo\gaeunmemo.exe" } | Select-Object -First 1
$v2 = Get-Process gaeunmemo2 -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "*\AppData\Local\GaeunMemo2\gaeunmemo2.exe" } | Select-Object -First 1
if (-not $v1 -or -not $v2) { Write-Error "v1.1 or v2 is not running"; exit 2 }

$result = @()
for ($r = 1; $r -le $Runs; $r++) {
  $a1 = Sample 'v1.1' $v1.Id; $a2 = Sample 'v2' $v2.Id
  $t0 = Get-Date
  Start-Sleep -Seconds $IdleSeconds
  $b1 = Sample 'v1.1' $v1.Id; $b2 = Sample 'v2' $v2.Id
  $sec = ((Get-Date) - $t0).TotalSeconds
  foreach ($pair in @(@($a1, $b1, 'v1.1'), @($a2, $b2, 'v2'))) {
    $a = $pair[0]; $b = $pair[1]
    $cpu = 0.0
    foreach ($p in $b) { $o = $a | Where-Object { $_.pid -eq $p.pid }; if ($o) { $cpu += $p.cpu_s - $o.cpu_s } }
    $result += [pscustomobject]@{
      run = $r; app = $pair[2]; seconds = [math]::Round($sec, 1)
      processes = @($b).Count
      kinds = (($b | Group-Object kind | ForEach-Object { "$($_.Name)x$($_.Count)" }) -join ',')
      private_mb = [math]::Round(($b | Measure-Object private_mb -Sum).Sum, 2)
      ws_mb = [math]::Round(($b | Measure-Object ws_mb -Sum).Sum, 2)
      handles = ($b | Measure-Object handles -Sum).Sum
      threads = ($b | Measure-Object threads -Sum).Sum
      gdi = ($b | Measure-Object gdi -Sum).Sum
      user = ($b | Measure-Object user -Sum).Sum
      idle_cpu_pct = [math]::Round($cpu / $sec * 100, 4)
      per_process = ($b | Select-Object kind, private_mb, ws_mb, handles, threads, gdi, user)
    }
  }
}
$result | ConvertTo-Json -Depth 4 | Out-File -Encoding utf8 $Out
$result | Select-Object run, app, processes, private_mb, ws_mb, handles, threads, gdi, user, idle_cpu_pct | Format-Table -AutoSize | Out-String -Width 200
