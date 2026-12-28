# Pilote la vraie app sous Windows : lecture, plein écran, mini-fenêtre, mise à jour, relance.
param([string]$Dir, [string]$NewExe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
}
'@
$shots = "$Dir\captures"; New-Item -ItemType Directory -Force $shots | Out-Null
function App { Get-Process ArloTV -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1 }
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$shots\$name.png")
  $r = New-Object W+R; $a = App; if ($a) { [void][W]::GetWindowRect($a.MainWindowHandle, [ref]$r) }
  Write-Output "$name : fenetre $($r.L),$($r.T) $($r.Ri - $r.L)x$($r.B - $r.T)"
}
function Click($x, $y, $n = 1) {
  $p = New-Object W+P; $p.X = $x; $p.Y = $y; [void][W]::ClientToScreen((App).MainWindowHandle, [ref]$p)
  [void][W]::SetCursorPos($p.X, $p.Y); Start-Sleep -Milliseconds 250
  for ($i = 0; $i -lt $n; $i++) { [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40; [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }
}
function Keys($k) { [System.Windows.Forms.SendKeys]::SendWait($k) }

try { Set-DisplayResolution -Width 1920 -Height 1080 -Force; Start-Sleep 2 } catch { Write-Output "resolution : $_" }
Write-Output "ecran : $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds)"
$env:RUST_BACKTRACE = '1'
function Launch($path, $label) {
  $p = Start-Process $path -PassThru -RedirectStandardError "$shots\$label-erreurs.txt" -RedirectStandardOutput "$shots\$label-sortie.txt"
  $null = $p.Handle
  for ($i = 0; $i -lt 40 -and -not $p.HasExited; $i++) { $p.Refresh(); if ($p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 500 }
  $found = -not $p.HasExited -and $p.MainWindowHandle -ne 0
  Write-Output "$label : fenetre=$found termine=$($p.HasExited) code=$(if ($p.HasExited) { '0x{0:X}' -f $p.ExitCode })"
  Start-Sleep 2; Shot "0-$label"; Get-Content "$shots\$label-erreurs.txt" -TotalCount 30
}
# Pilote OpenGL logiciel : le premier avec lequel la version 0.2.0 publiee s'ouvre.
$env:ARLOTV_DATA = "$Dir\donnees-temoin"
foreach ($driver in 'llvmpipe', 'softpipe', 'zink', 'd3d12') {
  $env:GALLIUM_DRIVER = $driver
  Launch "$Dir\temoin.exe" "temoin-0.2.0-$driver"
  $works = [bool](Get-Process temoin -ErrorAction SilentlyContinue)
  Get-Process temoin -ErrorAction SilentlyContinue | Stop-Process -Force
  if ($works) { break }
}
$env:ARLOTV_DATA = "$Dir\donnees"
$exe = "$Dir\ArloTV.exe"
Launch $exe 'arlotv'
if (-not (App)) { throw "la fenetre ne s'ouvre pas" }
[void][W]::SetWindowPos((App).MainWindowHandle, [IntPtr]::Zero, 40, 20, 0, 0, 1)
[void][W]::SetForegroundWindow((App).MainWindowHandle); Start-Sleep 2
Shot '1-accueil'
Click 406 304; Start-Sleep 1; Click 250 390; Start-Sleep 1
Keys 'http://127.0.0.1:8765/essai.m3u'; Start-Sleep 1; Click 292 540; Start-Sleep 8
Shot '2-direct'
Click 170 266; Start-Sleep 6; Shot '3-entrelace'
Click 170 208; Start-Sleep 5
Keys 'f'; Start-Sleep 3; Shot '4-plein-ecran'
Keys '{ESC}'; Start-Sleep 2; Shot '5-retour'
Click 1154 557; Start-Sleep 2; Shot '6-mini'
Click 200 100 2; Start-Sleep 2; Shot '7-retour-mini'

$expected = (Get-FileHash $NewExe).Hash
$before = (App).Id
Click 107 748; Start-Sleep 1; Shot '8-mise-a-jour'
for ($i = 0; $i -lt 60; $i++) { if ((Get-FileHash $exe).Hash -eq $expected -and (App) -and (App).Id -ne $before) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep 10; Shot '9-relancee'
$ok = $true
function Check($what, $value) { Write-Output "$(if ($value) { 'OK   ' } else { 'ECHEC' }) $what"; if (-not $value) { $script:ok = $false } }
Check "l'exe est celui de la nouvelle version" ((Get-FileHash $exe).Hash -eq $expected)
Check "l'app s'est relancee" ((App) -and (App).Id -ne $before)
Check "l'ancienne version est effacee" (-not (Test-Path "$Dir\ArloTV.old"))
Check "un seul ArloTV tourne" (@(Get-Process ArloTV).Count -eq 1)
[void](App).CloseMainWindow(); Start-Sleep 3
Check "l'app se ferme" (-not (Get-Process ArloTV -ErrorAction SilentlyContinue))
Get-ChildItem "$Dir\donnees\ArloTV" | ForEach-Object { Write-Output "$($_.Name) $($_.Length)" }
if (-not $ok) { exit 1 }
