# Throwaway spike (KIL-37): drives Windows Calculator through a running `cua-driver serve` to compute 17 x 23 and time each call.
# Must run inside the interactive desktop session (see docs/vm-testing.md, "Windows challenges"); results go to C:\cua\out5.txt.
$c = 'C:\cua\cua-driver.exe'
Start-Transcript C:\cua\out5.txt | Out-Null
function Call($tool, $o) { $o.session = 'kilat'; ($o | ConvertTo-Json -Compress) | & $c call $tool | Out-String | ConvertFrom-Json }
$w = (Call list_windows @{}).windows | ? { $_.title -eq 'Calculator' } | select -First 1
function State { Call get_window_state @{ pid = $w.pid; window_id = $w.window_id; screenshot_out_file = 'C:\cua\win.png' } }
$s = State
$tree = $s.tree_markdown
function Tok($name) { if ($tree -match ('\[(\d+)\] Button "' + [regex]::Escape($name) + '"')) { $s.snapshot_id + ':' + $Matches[1] } }
foreach ($n in 'Clear','One','Seven','Multiply by','Two','Three','Equals') {
  $tok = Tok $n
  if (-not $tok) { "no token for $n"; continue }
  $t = Measure-Command { $r = Call click @{ pid = $w.pid; window_id = $w.window_id; element_token = $tok } }
  '{0,-12} {1} {2:N0} ms' -f $n, $tok, $t.TotalMilliseconds
}
Start-Sleep 1
$s2 = State
($s2.tree_markdown -split "`n") | ? { $_ -match 'Display|Result|391' } | select -First 5
'screenshot ok: ' + (Test-Path C:\cua\win.png)
Stop-Transcript | Out-Null
