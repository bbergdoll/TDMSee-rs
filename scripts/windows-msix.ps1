# Package the built app and command line tool as an MSIX for the Microsoft Store.
#
#     scripts/windows-msix.ps1 -BinDir target/release -Output dist/TDMSee.msix
#
# Without an identity it makes a test package. For the Store, pass the three values
# from Partner Center (Product identity). The package is not signed: the Store does that.
# Needs makeappx.exe and makepri.exe from the Windows SDK.
param(
    [Parameter(Mandatory)] [string] $BinDir,
    [Parameter(Mandatory)] [string] $Output,
    [string] $IdentityName,
    [string] $Publisher,
    [string] $PublisherDisplayName
)
$ErrorActionPreference = 'Stop'

$identity = @($IdentityName, $Publisher, $PublisherDisplayName)
$given = @($identity | Where-Object { $_ }).Count
if ($given -ne 0 -and $given -ne 3) {
    throw 'Pass all of -IdentityName, -Publisher and -PublisherDisplayName, or none.'
}

function Find-SdkTool([string] $name) {
    $tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\$name" -ErrorAction SilentlyContinue |
        Sort-Object { [version] $_.Directory.Parent.Name } | Select-Object -Last 1
    if (-not $tool) { throw "$name not found; install the Windows SDK with the Visual Studio Installer" }
    $tool.FullName
}
$makeappx = Find-SdkTool 'makeappx.exe'
$makepri = Find-SdkTool 'makepri.exe'

$root = Split-Path $PSScriptRoot
$source = Join-Path $root 'packaging\windows'

# The Store wants four numbers and keeps the last one for itself, so it must be 0.
$match = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.*)"' | Select-Object -First 1
$version = $match.Matches[0].Groups[1].Value
if ($version -notmatch '^[1-9]\d*\.\d+\.\d+$') {
    throw "The Store needs a version like 1.2.3, not $version"
}

$layout = Join-Path ([IO.Path]::GetTempPath()) "tdmsee-msix-$([guid]::NewGuid())"
New-Item -ItemType Directory $layout | Out-Null
try {
    $xml = New-Object System.Xml.XmlDocument
    $xml.PreserveWhitespace = $true
    $xml.Load((Join-Path $source 'AppxManifest.xml'))
    $node = $xml.DocumentElement['Identity']
    $node.SetAttribute('Version', "$version.0")
    if ($given -eq 3) {
        $node.SetAttribute('Name', $IdentityName)
        $node.SetAttribute('Publisher', $Publisher)
        $xml.DocumentElement['Properties']['PublisherDisplayName'].InnerText = $PublisherDisplayName
    }
    $manifest = Join-Path $layout 'AppxManifest.xml'
    $xml.Save($manifest)

    # Index the icons before the programs are copied in, so only the icons are indexed.
    Copy-Item (Join-Path $source 'Assets') $layout -Recurse
    & $makepri new /pr $layout /cf (Join-Path $source 'priconfig.xml') /mn $manifest /of (Join-Path $layout 'resources.pri') /o
    if ($LASTEXITCODE) { throw "makepri failed with exit code $LASTEXITCODE" }

    foreach ($exe in 'tdmsee-gui.exe', 'tdmsee.exe') { Copy-Item (Join-Path $BinDir $exe) $layout }
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $layout 'LICENSE.txt')

    $folder = Split-Path $Output
    if ($folder) { New-Item -ItemType Directory -Force $folder | Out-Null }
    & $makeappx pack /o /h SHA256 /d $layout /p $Output
    if ($LASTEXITCODE) { throw "makeappx failed with exit code $LASTEXITCODE" }
} finally {
    Remove-Item $layout -Recurse -Force
}
Write-Host "Packaged $Output, version $version.0"
