# Guest side of the Windows app eval suite (testenv/suite-windows.json): setup, check and solve for each task.
# Usage: win_suite.ps1 setup|check|solve calc|files|settings|edge   (exit 0 = ok; check exits 0 when the task is achieved)
param([string]$Action, [string]$Name)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$AE = [Windows.Automation.AutomationElement]
$personalize = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$docs = Join-Path $HOME 'Documents'

function Find($prop, $value) {
    $c = New-Object Windows.Automation.PropertyCondition($prop, $value)
    $AE::RootElement.FindFirst('Descendants', $c)
}
function Press($button) { (Find $AE::NameProperty $button).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
function Stop-All($names) { Get-Process $names -ErrorAction SilentlyContinue | Stop-Process -Force }
function Theme($light) { foreach ($k in 'AppsUseLightTheme', 'SystemUsesLightTheme') { Set-ItemProperty $personalize $k $light } }

switch ("$Action $Name") {
    'setup calc' { Stop-All 'CalculatorApp', 'Calculator'; Start-Process calc; Start-Sleep 4 }
    'setup files' {
        (New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }
        New-Item -ItemType Directory -Force $docs | Out-Null
        Remove-Item -Recurse -Force (Join-Path $docs 'reports') -ErrorAction SilentlyContinue
        Start-Process explorer $docs; Start-Sleep 3
    }
    'setup settings' { Stop-All 'SystemSettings'; Theme 1; Start-Process 'ms-settings:colors'; Start-Sleep 5 }
    'setup edge' {
        Stop-All 'msedge'
        Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.CommandLine -match 'win_httpd' } |
            ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
        Set-Content C:\cua\http.log ''
        Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile', '-File', 'C:\cua\win_httpd.ps1'
        Start-Sleep 2
        Start-Process msedge '--no-first-run', '--no-default-browser-check'; Start-Sleep 8
    }
    'solve calc' { 'One', 'Seven', 'Multiply by', 'Two', 'Three', 'Equals' | ForEach-Object { Press $_ }; Start-Sleep 1 }
    'solve files' { New-Item -ItemType Directory (Join-Path $docs 'reports') | Out-Null }
    'solve settings' { Theme 0 }
    'solve edge' { Invoke-WebRequest http://127.0.0.1:8123/kilat-ok -UseBasicParsing | Out-Null; Start-Sleep 1 }
    'check calc' { exit [int]((Find $AE::AutomationIdProperty 'CalculatorResults').Current.Name -ne 'Display is 391') }
    'check files' { exit [int](-not (Test-Path (Join-Path $docs 'reports') -PathType Container)) }
    'check settings' { exit [int]((Get-ItemProperty $personalize).AppsUseLightTheme -ne 0) }
    'check edge' { exit [int](-not (Select-String -Path C:\cua\http.log -Pattern 'GET /kilat-ok' -Quiet)) }
    default { Write-Error "usage: win_suite.ps1 setup|check|solve calc|files|settings|edge"; exit 2 }
}
