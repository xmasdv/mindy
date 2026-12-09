[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string] $ArtifactPath
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# These environment markers are a safety guard against accidental host installs,
# not proof against an operator deliberately spoofing the environment.
if ($env:OS -ne 'Windows_NT' -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_EVENT_NAME -ne 'workflow_dispatch' -or
    [string]::IsNullOrWhiteSpace($env:RUNNER_TEMP) -or
    [string]::IsNullOrWhiteSpace($env:GITHUB_SHA)) {
    throw 'Refusing to install: a disposable GitHub-hosted Windows workflow_dispatch runner is required.'
}
if (-not (Test-Path -LiteralPath $ArtifactPath -PathType Leaf) -or
    [IO.Path]::GetExtension($ArtifactPath) -ine '.exe') {
    throw 'ArtifactPath must identify an existing installer .exe file.'
}
$artifact = (Resolve-Path -LiteralPath $ArtifactPath).Path
$hash = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash
$installDir = Join-Path $env:RUNNER_TEMP ('mindy-smoke-' + [guid]::NewGuid().ToString('N'))
$executable = Join-Path $installDir 'mindy.exe'
Write-Output "Commit: $env:GITHUB_SHA"
Write-Output "Installer SHA256: $hash"

# Tauri's NSIS template supports /NS; NSIS /D= must be last and unquoted.
$installer = Start-Process -FilePath $artifact -ArgumentList @('/S', '/NS', "/D=$installDir") -PassThru
if (-not $installer.WaitForExit(180000)) {
    Stop-Process -Id $installer.Id -ErrorAction SilentlyContinue
    throw 'Installer timed out after 180 seconds.'
}
if ($installer.ExitCode -ne 0) { throw "Installer failed with exit code $($installer.ExitCode)." }
if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) { throw 'Installed mindy.exe was not found.' }

$app = $null
try {
    $app = Start-Process -FilePath $executable -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw "Installed app exited before presenting a window (exit code $($app.ExitCode))." }
        if ($app.MainWindowHandle -ne [IntPtr]::Zero) {
            Write-Output "Installed executable launched and presented a window (PID $($app.Id))."
            return
        }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Installed app did not present a window within 60 seconds.'
}
finally {
    if ($null -ne $app) {
        $app.Refresh()
        if (-not $app.HasExited) {
            Stop-Process -InputObject $app
            $app.WaitForExit()
        }
    }
}
