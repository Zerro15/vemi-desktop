param([Parameter(Mandatory=$true)][string]$Folder,[Parameter(Mandatory=$true)][int]$NativeProcessId)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class VemiFolderDialogNative {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint message, IntPtr wParam, string lParam);
  [DllImport("user32.dll", EntryPoint="SendMessageW")] public static extern IntPtr Click(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
}
"@
$dialogTitle='Куда сохранить резервную копию Vemi?'
$deadline=[DateTime]::UtcNow.AddSeconds(45)
$dialog=$null
while([DateTime]::UtcNow -lt $deadline -and $null -eq $dialog) {
  $windows=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Window))
  foreach($window in $windows) { if($window.Current.Name -eq $dialogTitle -and $window.Current.ProcessId -eq $NativeProcessId) { $dialog=$window; break } }
  if($null -eq $dialog) { Start-Sleep -Milliseconds 200 }
}
if($null -eq $dialog) { throw 'Native backup folder picker did not appear' }
$dialog.SetFocus()
$shell=New-Object -ComObject WScript.Shell
$shell.SendKeys('^l')
Start-Sleep -Milliseconds 200
$shell.SendKeys($Folder)
$shell.SendKeys('{ENTER}')
Start-Sleep -Milliseconds 500
$buttons=$dialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
$choose=$null
foreach($button in $buttons) {
  if($button.Current.ClassName -eq 'Button' -and ($button.Current.AutomationId -eq '1' -or $button.Current.Name -match 'Выбрать папку|Select Folder|Открыть|Open')) { $choose=$button; break }
}
if($null -eq $choose) {
  $buttons | ForEach-Object { [pscustomobject]@{Id=$_.Current.AutomationId;Name=$_.Current.Name;Type=$_.Current.ControlType.ProgrammaticName} } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $Folder '.dialog-inventory.json') -Encoding UTF8
  throw 'Native folder picker confirmation button not found'
}
$pattern=$null
if($choose.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)) { $pattern.Invoke() }
else { [VemiFolderDialogNative]::Click([IntPtr]$choose.Current.NativeWindowHandle,0x00F5,[IntPtr]::Zero,[IntPtr]::Zero) > $null }
