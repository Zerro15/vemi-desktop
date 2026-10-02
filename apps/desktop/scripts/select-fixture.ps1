param([Parameter(Mandatory=$true)][string]$Fixture,[Parameter(Mandatory=$true)][int]$NativeProcessId)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FixtureDialogNative {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint message, IntPtr wParam, string lParam);
  [DllImport("user32.dll", EntryPoint="SendMessageW")] public static extern IntPtr Click(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
}
'@
$taskDeadline=[DateTime]::UtcNow.AddSeconds(30)
$taskDialog=$null
while([DateTime]::UtcNow -lt $taskDeadline -and $null -eq $taskDialog) {
  $taskWindows=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Window))
  foreach($item in $taskWindows){if($item.Current.Name -eq 'Выберите локальный файл' -and $item.Current.ProcessId -eq $NativeProcessId){$taskDialog=$item;break}}
  if($null -eq $taskDialog){Start-Sleep -Milliseconds 200}
}
if($null -eq $taskDialog){throw 'Native file dialog did not appear'}
$taskInput=$null
$taskDeadline=[DateTime]::UtcNow.AddSeconds(10)
while([DateTime]::UtcNow -lt $taskDeadline -and $null -eq $taskInput) {
  $taskEdits=$taskDialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
  foreach($item in $taskEdits){if($item.Current.AutomationId -eq '1148' -and $item.Current.ClassName -eq 'Edit'){$taskInput=$item;break}}
  if($null -eq $taskInput){Start-Sleep -Milliseconds 200}
}
if($null -eq $taskInput){
  $taskDialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { [pscustomobject]@{ Id=$_.Current.AutomationId; Name=$_.Current.Name; Type=$_.Current.ControlType.ProgrammaticName } } | ConvertTo-Json | Set-Content -LiteralPath ($Fixture + '.dialog.json') -Encoding UTF8
  throw 'Native filename input not found; control inventory saved beside fixture'
}
$taskPattern=$null
if($taskInput.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$taskPattern)) {
  $taskPattern.SetValue($Fixture)
} else {
  # Some Windows common-dialog controls expose Pane instead of Edit/ValuePattern.
  [FixtureDialogNative]::SendMessage([IntPtr]$taskInput.Current.NativeWindowHandle,0x000C,[IntPtr]::Zero,$Fixture) > $null
}
$taskButtons=$taskDialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
$taskOpen=$null
foreach($item in $taskButtons){if($item.Current.AutomationId -eq '1' -and $item.Current.ClassName -eq 'Button'){$taskOpen=$item;break}}
if($null -eq $taskOpen){throw 'Native Open button not found'}
$taskPattern=$null
if($taskOpen.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$taskPattern)) { $taskPattern.Invoke() }
else { [FixtureDialogNative]::Click([IntPtr]$taskOpen.Current.NativeWindowHandle,0x00F5,[IntPtr]::Zero,[IntPtr]::Zero) > $null }
