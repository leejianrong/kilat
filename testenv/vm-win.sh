#!/bin/bash
# Windows 11 in a KVM guest (UEFI, software TPM), unattended install, for the Windows backend work. Never touches the host
# desktop. Usage: vm-win.sh install ISO|up [warm]|snapshot|down|ssh [cmd...]|shot FILE.png|key KEY...|type TEXT|gui CMD|click X Y|push FILE [DEST]|pull FILE [DEST]|reset
# State lives in $KILAT_WIN_DIR (default ~/.local/share/kilat-vm-win); the guest's SSH is on 127.0.0.1:2223 only.
# The ISO is only read (symlinked), never copied or modified.
set -euo pipefail
D=${KILAT_WIN_DIR:-$HOME/.local/share/kilat-vm-win}
SNAP=ready
OVMF=/usr/share/OVMF
SSH=(ssh -i "$D/id_ed25519" -p 2223 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3 kilat@127.0.0.1)
running() { [ -f "$D/qemu.pid" ] && kill -0 "$(cat "$D/qemu.pid")" 2>/dev/null; }

qmp() { python3 - "$D/qmp.sock" "$@" <<'PY'
import socket, json, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw"); f.readline()
def q(c, **a):
    f.write(json.dumps({"execute": c, "arguments": a}) + "\n"); f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r: return r
q("qmp_capabilities")
print(q(sys.argv[2], **json.loads(sys.argv[3] if len(sys.argv) > 3 else "{}")))
PY
}

key() { # press keys by QEMU name (ret, spc, esc ...) from outside the guest
  local ks=""; for k in "$@"; do ks="$ks${ks:+,}{\"type\":\"qcode\",\"data\":\"$k\"}"; done
  qmp send-key "{\"keys\":[$ks]}" >/dev/null
}

answer_iso() { # autounattend.xml + first-logon script + ssh key, on a small CD that Windows setup scans by itself
  mkdir -p "$D/seed"
  cp "$D/id_ed25519.pub" "$D/seed/kilat.pub"
  cat >"$D/seed/autounattend.xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
 <settings pass="windowsPE">
  <component name="Microsoft-Windows-International-Core-WinPE" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
   <SetupUILanguage><UILanguage>en-US</UILanguage></SetupUILanguage>
   <InputLocale>en-US</InputLocale><SystemLocale>en-US</SystemLocale><UILanguage>en-US</UILanguage><UserLocale>en-US</UserLocale>
  </component>
  <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
   <RunSynchronous>
    <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
    <RunSynchronousCommand wcm:action="add"><Order>2</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
   </RunSynchronous>
   <DiskConfiguration>
    <WillShowUI>OnError</WillShowUI>
    <Disk wcm:action="add">
     <DiskID>0</DiskID><WillWipeDisk>true</WillWipeDisk>
     <CreatePartitions>
      <CreatePartition wcm:action="add"><Order>1</Order><Type>EFI</Type><Size>100</Size></CreatePartition>
      <CreatePartition wcm:action="add"><Order>2</Order><Type>MSR</Type><Size>16</Size></CreatePartition>
      <CreatePartition wcm:action="add"><Order>3</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>
     </CreatePartitions>
     <ModifyPartitions>
      <ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>FAT32</Format><Label>System</Label></ModifyPartition>
      <ModifyPartition wcm:action="add"><Order>2</Order><PartitionID>2</PartitionID></ModifyPartition>
      <ModifyPartition wcm:action="add"><Order>3</Order><PartitionID>3</PartitionID><Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter></ModifyPartition>
     </ModifyPartitions>
    </Disk>
   </DiskConfiguration>
   <ImageInstall><OSImage>
    <InstallFrom><MetaData wcm:action="add"><Key>/IMAGE/NAME</Key><Value>Windows 11 Pro</Value></MetaData></InstallFrom>
    <InstallTo><DiskID>0</DiskID><PartitionID>3</PartitionID></InstallTo>
   </OSImage></ImageInstall>
   <UserData><AcceptEula>true</AcceptEula><ProductKey><Key></Key><WillShowUI>Never</WillShowUI></ProductKey></UserData>
  </component>
 </settings>
 <settings pass="specialize">
  <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
   <ComputerName>kilat-win</ComputerName>
  </component>
 </settings>
 <settings pass="oobeSystem">
  <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
   <OOBE><HideEULAPage>true</HideEULAPage><HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE><ProtectYourPC>3</ProtectYourPC><SkipMachineOOBE>true</SkipMachineOOBE><SkipUserOOBE>true</SkipUserOOBE></OOBE>
   <UserAccounts><LocalAccounts><LocalAccount wcm:action="add">
    <Name>kilat</Name><Group>Administrators</Group><Password><Value>kilat</Value><PlainText>true</PlainText></Password>
   </LocalAccount></LocalAccounts></UserAccounts>
   <AutoLogon><Enabled>true</Enabled><Username>kilat</Username><Password><Value>kilat</Value><PlainText>true</PlainText></Password><LogonCount>999</LogonCount></AutoLogon>
   <FirstLogonCommands><SynchronousCommand wcm:action="add"><Order>1</Order>
    <CommandLine>cmd /c for %i in (D E F G H) do @if exist %i:\setup.ps1 powershell -NoProfile -ExecutionPolicy Bypass -File %i:\setup.ps1</CommandLine>
   </SynchronousCommand></FirstLogonCommands>
  </component>
 </settings>
</unattend>
XML
  cat >"$D/seed/setup.ps1" <<'PS'
# runs once at first logon: sshd with the host's throwaway key, no sleep, no lock screen, then a marker file
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Start-Transcript C:\kilat-setup.log
Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
Set-Service sshd -StartupType Automatic; Start-Service sshd
New-NetFirewallRule -Name sshd -DisplayName sshd -Protocol TCP -LocalPort 22 -Action Allow -ErrorAction SilentlyContinue
$k = 'C:\ProgramData\ssh\administrators_authorized_keys'
Copy-Item "$here\kilat.pub" $k -Force
icacls $k /inheritance:r /grant 'SYSTEM:F' /grant 'Administrators:F' | Out-Null
powercfg /change standby-timeout-ac 0; powercfg /change monitor-timeout-ac 0
reg add HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization /v NoLockScreen /t REG_DWORD /d 1 /f
Set-Content C:\kilat-provisioned (Get-Date)
Stop-Transcript
PS
  xorriso -as mkisofs -quiet -o "$D/seed.iso" -V KILATSEED -J -r "$D/seed" 2>/dev/null
}

launch() { # launch [install|warm]: UEFI + TPM 2.0 guest; the install media is only attached for the first boots
  running && { echo "already running"; return 0; }
  view=(-display none); [ -n "${VNC:-}" ] && view=(-display none -vnc 127.0.0.1:2) # VNC=1: watch on localhost:5902
  if [ -f "$D/swtpm.pid" ]; then kill "$(cat "$D/swtpm.pid")" 2>/dev/null || true; fi # a leftover TPM from a failed start
  rm -f "$D/qmp.sock" "$D/tpm.sock"
  mkdir -p "$D/tpm"
  swtpm socket --tpmstate dir="$D/tpm" --ctrl type=unixio,path="$D/tpm.sock" --tpm2 --daemon --pid file="$D/swtpm.pid"
  local media=() load=()
  if [ "${1:-}" = install ]; then
    media=(-drive file="$D/win11.iso",media=cdrom,readonly=on,if=none,id=cd0 -device ide-cd,drive=cd0,bus=ide.0,bootindex=1
           -drive file="$D/seed.iso",media=cdrom,readonly=on,if=none,id=cd1 -device ide-cd,drive=cd1,bus=ide.1)
  elif [ "${1:-}" = warm ]; then load=(-loadvm "$SNAP"); fi
  qemu-system-x86_64 -enable-kvm -machine q35,smm=on -cpu host -smp 4 -m 6G \
    -global driver=cfi.pflash01,property=secure,value=on \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=$OVMF/OVMF_CODE_4M.ms.fd \
    -drive if=pflash,format=qcow2,unit=1,file="$D/vars.qcow2" \
    -drive file="$D/disk.qcow2",if=none,id=hd0 -device ide-hd,drive=hd0,bus=ide.2,bootindex=2 \
    -chardev socket,id=tpm,path="$D/tpm.sock" -tpmdev emulator,id=tpm0,chardev=tpm -device tpm-tis,tpmdev=tpm0 \
    -nic user,model=e1000e,hostfwd=tcp:127.0.0.1:2223-:22 -device VGA -device qemu-xhci -device usb-tablet -device usb-kbd \
    "${view[@]}" -qmp unix:"$D/qmp.sock",server,nowait -pidfile "$D/qemu.pid" -daemonize "${media[@]}" "${load[@]}"
}

ready() { "${SSH[@]}" 'if exist C:\kilat-provisioned echo ok' 2>/dev/null | grep -q ok; }

case "${1:-}" in
install) # first time: ~20-40 minutes, unattended. Needs a Windows 11 ISO whose edition list has "Windows 11 Pro".
  iso=${2:?usage: vm-win.sh install /path/to/Windows11.iso}
  running && { echo "run 'down' first" >&2; exit 1; }
  mkdir -p "$D"; ln -sf "$(realpath "$iso")" "$D/win11.iso"
  [ -f "$D/id_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C kilat-win -f "$D/id_ed25519"
  answer_iso
  qemu-img create -q -f qcow2 "$D/disk.qcow2" 64G
  qemu-img convert -f raw -O qcow2 $OVMF/OVMF_VARS_4M.ms.fd "$D/vars.qcow2"
  launch install
  for _ in $(seq 1 30); do key spc; sleep 1; done # "Press any key to boot from CD"
  echo "installing; watch with: $0 shot FILE.png"
  for _ in $(seq 1 240); do ready && break; sleep 10; done # up to 40 minutes
  ready && echo "windows ready" || { echo "install did not finish; see $0 shot" >&2; exit 1; } ;;
up) # normal boot (no install media); `up warm` restores the snapshot
  launch "${2:-}"
  for _ in $(seq 1 60); do "${SSH[@]}" 'echo ok' 2>/dev/null | grep -q ok && { echo "windows ready: $0 ssh | $0 shot FILE"; exit 0; }; sleep 5; done
  echo "windows did not answer on ssh" >&2; exit 1 ;;
snapshot) running || { echo "run 'up' first" >&2; exit 1; }
  qmp human-monitor-command "{\"command-line\":\"delvm $SNAP\"}" >/dev/null
  qmp human-monitor-command "{\"command-line\":\"savevm $SNAP\"}" ;;
down) running || { echo "not running"; exit 0; }
  "${SSH[@]}" 'shutdown /s /t 0' 2>/dev/null || true
  for _ in $(seq 1 60); do running || break; sleep 2; done
  if running; then qmp quit >/dev/null; fi
  if [ -f "$D/swtpm.pid" ]; then kill "$(cat "$D/swtpm.pid")" 2>/dev/null || true; fi ;;
ssh) shift; exec "${SSH[@]}" "$@" ;;
shot) qmp screendump "{\"filename\":\"$(realpath -m "${2:?usage: vm-win.sh shot FILE.png}")\",\"format\":\"png\"}" >/dev/null ;;
key) shift; key "$@" ;;
type) shift # type TEXT as hardware key events (US layout), for driving the desktop before ssh or from outside the session
  python3 - "$D/qmp.sock" "$*" <<'PY'
import socket, json, sys, time
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw"); f.readline()
def q(c, **a):
    f.write(json.dumps({"execute": c, "arguments": a}) + "\n"); f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r: return r
q("qmp_capabilities")
base = {" ": "spc", "\\": "backslash", "/": "slash", ".": "dot", ",": "comma", "-": "minus", "=": "equal", ";": "semicolon", "'": "apostrophe", "[": "bracket_left", "]": "bracket_right", "`": "grave"}
shifted = {":": "semicolon", "_": "minus", "+": "equal", "<": "comma", ">": "dot", "?": "slash", "\"": "apostrophe", "|": "backslash", "{": "bracket_left", "}": "bracket_right", "~": "grave", "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0"}
for ch in sys.argv[2]:
    keys = ["shift"] if ch.isupper() or ch in shifted else []
    keys.append(shifted.get(ch) or base.get(ch) or ch.lower())
    q("send-key", keys=[{"type": "qcode", "data": k} for k in keys]); time.sleep(0.03)
PY
  ;;
gui) shift # gui CMD: run a PowerShell command hidden in the logged-in desktop session and print its output. ssh runs in
  # session 0, which cannot see the screen, and a visible console would take the keyboard focus from the app under test.
  # Each run has its own output files, so a slow earlier run can never be mistaken for this one.
  id=$RANDOM$RANDOM; tmp=$(mktemp)
  printf '& { %s } *> C:\\cua\\gui-%s.txt\r\n"x" > C:\\cua\\gui-%s.done\r\n' "$*" "$id" "$id" >"$tmp"
  "$0" push "$tmp" C:/cua/gui.ps1; rm -f "$tmp"
  key meta_l r; sleep 1
  "$0" type 'powershell -WindowStyle Hidden -NoProfile -ExecutionPolicy Bypass -File C:\cua\gui.ps1'
  sleep 1; key ret
  for _ in $(seq 1 300); do "${SSH[@]}" "if exist C:\\cua\\gui-$id.done echo ok" 2>/dev/null | grep -q ok && break; sleep 1; done
  "${SSH[@]}" "type C:\\cua\\gui-$id.txt & del C:\\cua\\gui-$id.txt C:\\cua\\gui-$id.done" ;;
click) # left click at guest pixel X Y (screen is 1280x800), as hardware input from outside the guest
  qmp input-send-event "{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":$((${2:?X} * 32767 / 1279))}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":$((${3:?Y} * 32767 / 799))}}]}" >/dev/null
  sleep 0.3
  for down in true false; do
    qmp input-send-event "{\"events\":[{\"type\":\"btn\",\"data\":{\"button\":\"left\",\"down\":$down}}]}" >/dev/null; sleep 0.15
  done ;;
push) shift; scp -q -i "$D/id_ed25519" -P 2223 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$1" "kilat@127.0.0.1:${2:-C:/Users/kilat/}" ;;
pull) shift; scp -q -i "$D/id_ed25519" -P 2223 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "kilat@127.0.0.1:$1" "${2:-.}" ;;
reset) running && { echo "run 'down' first" >&2; exit 1; }
  cd "${D:?}" && rm -rf disk.qcow2 vars.qcow2 tpm seed seed.iso ;;
*) echo "usage: $0 install ISO|up [warm]|snapshot|down|ssh [cmd...]|shot FILE.png|key KEY...|type TEXT|gui CMD|click X Y|push FILE [DEST]|pull FILE [DEST]|reset" >&2; exit 2 ;;
esac
