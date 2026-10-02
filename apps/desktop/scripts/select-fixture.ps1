param([Parameter(Mandatory=$true)][string]$Fixture)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$taskDeadline=[DateTime]::UtcNow.AddSeconds(30)
$taskDialog=$null
while([DateTime]::UtcNow -lt $taskDeadline -and $null -eq $taskDialog) {
  $taskWindows=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Window))
  foreach($item in $taskWindows){if($item.Current.Name -eq 'Выберите локальный файл'){$taskDialog=$item;break}}
  if($null -eq $taskDialog){Start-Sleep -Milliseconds 200}
}
if($null -eq $taskDialog){throw 'Native file dialog did not appear'}
$taskEdits=$taskDialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Edit))
$taskInput=$null
foreach($item in $taskEdits){if($item.Current.AutomationId -eq '1148' -or $item.Current.Name -match '^(File name|Имя файла)'){$taskInput=$item;break}}
if($null -eq $taskInput){throw 'Native filename input not found'}
$taskPattern=$taskInput.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
$taskPattern.SetValue($Fixture)
$taskButtons=$taskDialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button))
$taskOpen=$null
foreach($item in $taskButtons){if($item.Current.AutomationId -eq '1' -or $item.Current.Name -match '^(Open|Открыть)$'){$taskOpen=$item;break}}
if($null -eq $taskOpen){throw 'Native Open button not found'}
($taskOpen.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)).Invoke()
