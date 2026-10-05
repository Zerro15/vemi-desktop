$ErrorActionPreference = 'Stop'
$msi = Get-ChildItem -LiteralPath 'src-tauri/target/release/bundle/msi' -Filter '*.msi' | Select-Object -First 1
if ($null -eq $msi) { throw 'Tauri did not produce a Windows MSI' }
$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $installer.OpenDatabase($msi.FullName, 0)
function Read-MsiProperty([string]$name) {
  $view = $database.OpenView("SELECT `Value` FROM `Property` WHERE `Property`='$name'")
  $view.Execute()
  $record = $view.Fetch()
  if ($null -eq $record) { throw "MSI property $name is missing" }
  return $record.StringData(1)
}
$product = Read-MsiProperty 'ProductName'
$version = Read-MsiProperty 'ProductVersion'
$productCode = Read-MsiProperty 'ProductCode'
if ($product -ne 'Vemi Desktop') { throw "Unexpected MSI product: $product" }
if ($version -notmatch '^0\.1\.0(\.\d+)?$') { throw "Unexpected MSI numeric version: $version" }
Write-Output "Verified $($msi.Name): $product $version (Alpha 0.1.0-1)"

$install = Start-Process -FilePath "$env:WINDIR\System32\msiexec.exe" -ArgumentList "/i `"$($msi.FullName)`" /qn /norestart" -Wait -PassThru
if ($install.ExitCode -notin @(0, 3010)) { throw "MSI install failed with exit code $($install.ExitCode)" }
try {
  $location = $null
  try { $location = $installer.ProductInfo($productCode, 'InstallLocation') } catch { }
  if (-not $location -or -not (Test-Path -LiteralPath $location)) {
    $roots = @(
      'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
      'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
      'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
    )
    foreach ($root in $roots) {
      if (-not (Test-Path $root)) { continue }
      $entry = Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue |
        ForEach-Object { Get-ItemProperty -LiteralPath $_.PSPath -ErrorAction SilentlyContinue } |
        Where-Object { $_.DisplayName -eq 'Vemi Desktop' -and $_.InstallLocation } |
        Select-Object -First 1
      if ($entry) { $location = $entry.InstallLocation; break }
    }
  }
  if (-not $location -or -not (Test-Path -LiteralPath $location)) { throw 'Installed MSI location was not registered' }
  $exe = Get-ChildItem -LiteralPath $location -Filter 'vemi-desktop.exe' -Recurse | Select-Object -First 1
  if ($null -eq $exe) { throw 'Installed Vemi executable was not found' }
  $startInfo = New-Object System.Diagnostics.ProcessStartInfo
  $startInfo.FileName = $exe.FullName
  $startInfo.UseShellExecute = $false
  $startInfo.EnvironmentVariables['PATH'] = "$env:WINDIR\System32;$env:WINDIR"
  $process = [System.Diagnostics.Process]::Start($startInfo)
  Start-Sleep -Seconds 5
  $process.Refresh()
  if ($process.HasExited) { throw "Installed Vemi exited with code $($process.ExitCode)" }
  $process.CloseMainWindow() | Out-Null
  if (-not $process.WaitForExit(5000)) { $process.Kill() }
  Write-Output 'Installed MSI launched with a restricted PATH (no Rust/Node/Python/MSVC tools)'
} finally {
  Start-Process -FilePath "$env:WINDIR\System32\msiexec.exe" -ArgumentList "/x `"$productCode`" /qn /norestart" -Wait | Out-Null
}
