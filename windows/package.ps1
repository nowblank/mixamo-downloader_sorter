# Builds the Windows program and packs it as out\Mixamo-Downloader-Sorter-<version>-windows.zip. Runs on Windows.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
cargo build --release --locked -p mds-windows
if ($LASTEXITCODE -ne 0) { throw 'The build failed' }
$box = "out\Mixamo Downloader Sorter"
New-Item -ItemType Directory -Force $box | Out-Null
Copy-Item target\release\MixamoDownloaderSorter.exe "$box\Mixamo Downloader Sorter.exe"
Copy-Item LICENSE "$box\LICENSE.txt"
Copy-Item THIRD-PARTY-NOTICES.md $box
Compress-Archive -Force -Path $box -DestinationPath "out\Mixamo-Downloader-Sorter-$version-windows.zip"
