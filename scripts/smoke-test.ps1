# Starts both programs and checks that they keep running.
# Usage: scripts/smoke-test.ps1 <folder with the programs>
param([Parameter(Mandatory)][string]$Folder)

$failed = $false
foreach ($name in "respectacle-editor", "respectacle") {
    $started = Get-Date
    $process = Start-Process (Join-Path (Resolve-Path $Folder) "$name.exe") -PassThru
    # Without this, the exit code is not available later
    $null = $process.Handle
    if ($process.WaitForExit(10000)) {
        $failed = $true
        Write-Output ("{0}: stopped with exit code 0x{1:X8}" -f $name, $process.ExitCode)
        Start-Sleep 5
        Get-WinEvent -FilterHashtable @{ LogName = "Application"; StartTime = $started } -ErrorAction SilentlyContinue |
            Where-Object Message -Match "respectacle" | ForEach-Object { Write-Output $_.Message }
    } else {
        $process.Refresh()
        Write-Output "${name}: running, window title '$($process.MainWindowTitle)'"
        Stop-Process $process
    }
}
if ($failed) { exit 1 }
