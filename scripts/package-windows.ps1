# Apache-2.0
# Puts kilat.exe and the Visual C++ runtime DLLs it needs in one folder. A clean Windows has no vcruntime140.dll or
# msvcp140.dll, and ONNX Runtime (OCR) needs the dynamic runtime, so the DLLs ship next to the exe (app-local, which
# the Visual Studio redistribution terms allow). Usage: scripts/package-windows.ps1 target\release\kilat.exe dist\kilat-windows
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory |
    Where-Object { $_.FullName -notmatch "\\onecore\\|\\debug_nonredist\\" } |
    Sort-Object FullName | Select-Object -Last 1
if (-not $crt) { throw "no Visual C++ redistributable folder under $vs" }
New-Item -ItemType Directory -Force $Out | Out-Null
Copy-Item $Exe $Out
Copy-Item "$($crt.FullName)\*.dll" $Out
Get-ChildItem $Out | Select-Object Name, Length
