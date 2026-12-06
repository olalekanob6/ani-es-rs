[CmdletBinding()]
param(
    [string]$Version = 'latest'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $root 'install.ps1'
$installDir = Join-Path ([IO.Path]::GetTempPath()) ('ani-es-rs-release-smoke-' + [Guid]::NewGuid().ToString('N'))
$executable = Join-Path $installDir 'ani-es-rs.exe'
$pathMarker = Join-Path $installDir '.ani-es-rs-path'
$originalProcessPath = $env:Path
$environmentKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')

function Test-IsInstallPathEntry([string]$Entry, [string]$Directory) {
    if ([string]::IsNullOrWhiteSpace($Entry)) { return $false }
    $candidate = [Environment]::ExpandEnvironmentVariables($Entry.Trim().Trim('"'))
    if (-not [IO.Path]::IsPathRooted($candidate)) { return $false }
    try {
        $resolved = [IO.Path]::GetFullPath($candidate).TrimEnd('\', '/')
        $expected = [IO.Path]::GetFullPath($Directory).TrimEnd('\', '/')
        return [string]::Equals($resolved, $expected, [StringComparison]::OrdinalIgnoreCase)
    } catch {
        return $false
    }
}

function Remove-RegisteredInstallPath {
    $rawPath = [string]$environmentKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $kind = if ($environmentKey.GetValueNames() -contains 'Path') {
        $environmentKey.GetValueKind('Path')
    } else {
        [Microsoft.Win32.RegistryValueKind]::ExpandString
    }
    $entries = @($rawPath -split ';' | Where-Object { -not (Test-IsInstallPathEntry $_ $installDir) })
    $updatedPath = $entries -join ';'
    if ($updatedPath -cne $rawPath) {
        if ($updatedPath -eq '') {
            $environmentKey.DeleteValue('Path', $false)
        } else {
            $environmentKey.SetValue('Path', $updatedPath, $kind)
        }
    }

    $env:Path = (($env:Path -split ';') | Where-Object { -not (Test-IsInstallPathEntry $_ $installDir) }) -join ';'
}

try {
    if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) {
        throw "Production installer not found: $installer"
    }
    & $installer -Version $Version -InstallDir $installDir

    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
        throw "Installer did not create the expected executable: $executable"
    }

    $installedCommand = Get-Command ani-es-rs.exe -CommandType Application -ErrorAction Stop
    $expectedCommandPath = [IO.Path]::GetFullPath($executable)
    $actualCommandPath = [IO.Path]::GetFullPath($installedCommand.Source)
    if (-not [string]::Equals($actualCommandPath, $expectedCommandPath, [StringComparison]::OrdinalIgnoreCase)) {
        throw "PATH resolved ani-es-rs.exe to '$actualCommandPath', expected '$expectedCommandPath'."
    }

    $userPath = [string]$environmentKey.GetValue('Path')
    if (-not (($userPath -split ';') | Where-Object { Test-IsInstallPathEntry $_ $installDir })) {
        throw 'Installer did not persist the installation directory in the user PATH.'
    }

    ani-es-rs.exe --version
    if ($LASTEXITCODE -ne 0) {
        throw "Installed release command failed with exit code $LASTEXITCODE."
    }

    & $installer -Uninstall -InstallDir $installDir
    $userPath = [string]$environmentKey.GetValue('Path')
    if ((Test-Path -LiteralPath $executable) -or
        (($userPath -split ';') | Where-Object { Test-IsInstallPathEntry $_ $installDir })) {
        throw 'Uninstall left the executable or its user PATH entry.'
    }

    Write-Host "Windows release install smoke check passed (version selector: $Version)." -ForegroundColor Green
} finally {
    # Use the production uninstaller first so its normal marker-based cleanup runs.
    if ((Test-Path -LiteralPath $pathMarker -PathType Leaf) -or (Test-Path -LiteralPath $executable -PathType Leaf)) {
        try {
            & $installer -Uninstall -InstallDir $installDir
        } catch {
            Write-Warning "Production uninstall cleanup failed: $($_.Exception.Message)"
        }
    }

    # The directory is unique to this run, so remove only its own PATH entries.
    try {
        Remove-RegisteredInstallPath
    } catch {
        Write-Warning "Could not remove the smoke test PATH entry: $($_.Exception.Message)"
    }

    $env:Path = $originalProcessPath
    $environmentKey.Dispose()
    if (Test-Path -LiteralPath $installDir) {
        Remove-Item -LiteralPath $installDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
