$ErrorActionPreference = 'Stop'

$repository = 'bnt001/DrivePlayer'
$installerName = 'Drive_Player_Setup_x64.exe'
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repository/releases/latest"
$tag = $release.tag_name
if ($release.draft -or $release.prerelease -or $tag -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') {
    throw 'A stable Drive Player release was not found.'
}
$asset = $release.assets | Where-Object { $_.name -ceq $installerName -and $_.state -eq 'uploaded' } | Select-Object -First 1
if (!$asset -or $asset.digest -notmatch '^sha256:[0-9a-fA-F]{64}$') {
    throw 'The installer or its SHA-256 digest is missing.'
}
$download = "https://github.com/$repository/releases/download/$tag/$installerName"
if ($asset.browser_download_url -ine $download) {
    throw 'The installer URL does not match the release.'
}

$directory = Join-Path ([IO.Path]::GetTempPath()) ('DrivePlayer-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $directory | Out-Null
try {
    $file = Join-Path $directory $installerName
    Invoke-WebRequest -UseBasicParsing -Uri $download -OutFile $file
    if ((Get-FileHash -Algorithm SHA256 $file).Hash -ine $asset.digest.Substring(7)) {
        throw 'The downloaded installer did not match its expected SHA-256 digest.'
    }
    $setup = Start-Process -FilePath $file -PassThru -Wait
    if ($setup.ExitCode -ne 0) {
        throw "Setup returned exit code $($setup.ExitCode)."
    }
} finally {
    Remove-Item -LiteralPath $directory -Recurse -Force
}
