$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $root 'install.ps1'
$binary = Join-Path $root 'target\release\ani-es-rs.exe'
$assetName = 'ani-es-rs-windows-x86_64.exe'
$testDir = Join-Path $env:RUNNER_TEMP ('ani-es-rs test ' + [Guid]::NewGuid().ToString('N'))
$originalPath = $env:Path
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
$originalUserPath = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
$originalKind = if ($null -ne $originalUserPath) { $key.GetValueKind('Path') }

function Invoke-RestMethod {
    @{
        tag_name = 'v0.1.3'
        assets = @(
            @{ name = $assetName; browser_download_url = "https://github.com/test/$assetName"; size = (Get-Item $binary).Length }
            @{ name = 'SHA256SUMS'; browser_download_url = 'https://github.com/test/SHA256SUMS'; size = 100 }
        )
    }
}

function Invoke-WebRequest {
    param([switch]$UseBasicParsing, [string]$Uri, [string]$OutFile, [int]$TimeoutSec)
    if ($Uri.EndsWith('/SHA256SUMS')) {
        "$( (Get-FileHash $binary -Algorithm SHA256).Hash )  $assetName" | Set-Content -LiteralPath $OutFile -Encoding ASCII
    } else {
        Copy-Item -LiteralPath $binary -Destination $OutFile
    }
}

function Assert-UserPath([string]$Expected) {
    $actual = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
    if ($actual -cne $Expected -or $key.GetValueKind('Path') -ne 'ExpandString') {
        throw "Unexpected registry PATH: $actual"
    }
}

try {
    $baseline = '%LOCALAPPDATA%\Microsoft\WindowsApps'
    $key.SetValue('Path', $baseline, 'ExpandString')
    & $installer -InstallDir $testDir -NoPath
    Assert-UserPath $baseline
    if (($env:Path -split ';') -contains $testDir) { throw '-NoPath changed the session PATH.' }

    & $installer -InstallDir $testDir
    & $installer -InstallDir $testDir
    Assert-UserPath "$baseline;$testDir"
    if (@(($env:Path -split ';') | Where-Object { $_ -eq $testDir }).Count -ne 1) {
        throw 'Session PATH must contain the install directory once.'
    }
    $installed = Get-Command ani-es-rs.exe -CommandType Application
    if ($installed.Source -ne (Join-Path $testDir 'ani-es-rs.exe')) { throw 'Installed command not found on PATH.' }
    & $installed.Source --version
    if ($LASTEXITCODE -ne 0) { throw 'Installed command failed.' }
    & $installer -InstallDir $testDir -Uninstall
    Assert-UserPath $baseline
    if (Test-Path -LiteralPath $installed.Source) { throw 'Uninstall left the executable.' }

    $existing = "$baseline;$testDir\"
    $key.SetValue('Path', $existing, 'ExpandString')
    & $installer -InstallDir $testDir
    Assert-UserPath $existing
    & $installer -InstallDir $testDir -Uninstall
    Assert-UserPath $existing
} finally {
    $env:Path = $originalPath
    if ($null -eq $originalUserPath) {
        $key.DeleteValue('Path', $false)
    } else {
        $key.SetValue('Path', $originalUserPath, $originalKind)
    }
    $key.Dispose()
    if (Test-Path -LiteralPath $testDir) { Remove-Item -LiteralPath $testDir -Recurse -Force }
}
