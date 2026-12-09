# Tải libmpv (bản build Windows x86_64 của shinchiro/mpv-winbuild-cmake trên GitHub)
# và giải nén libmpv-2.dll vào thư mục libmpv\ của project.
# Dùng: powershell -ExecutionPolicy Bypass -File scripts\fetch-libmpv.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dest = Join-Path $root 'libmpv'
New-Item -ItemType Directory -Force $dest | Out-Null

$rel = Invoke-RestMethod 'https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest' -Headers @{ 'User-Agent' = 'jayfin-windows-setup' }
# mpv-dev-x86_64-YYYYMMDD-git-xxxx.7z (bản thường, tương thích mọi CPU x64; bản -v3 cần AVX2)
$asset = $rel.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-\d+-git-[0-9a-f]+\.7z$' } | Select-Object -First 1
if (-not $asset) { throw 'Không tìm thấy gói mpv-dev-x86_64 trong release mới nhất.' }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("jayfin-mpv-" + [guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
$archive = Join-Path $tmp $asset.name
Write-Host "Tải $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) MB)…"
Invoke-WebRequest $asset.browser_download_url -OutFile $archive -UseBasicParsing

# tar.exe của Windows 10+ (libarchive) đọc được .7z; fallback sang 7-Zip nếu có.
$sevenZip = @("$env:ProgramFiles\7-Zip\7z.exe", "${env:ProgramFiles(x86)}\7-Zip\7z.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($sevenZip) { & $sevenZip x $archive "-o$tmp" -y | Out-Null } else { tar -xf $archive -C $tmp }

$dll = Get-ChildItem $tmp -Recurse -Filter 'libmpv-2.dll' | Select-Object -First 1
if (-not $dll) { throw 'Không thấy libmpv-2.dll trong gói đã tải.' }
Copy-Item $dll.FullName (Join-Path $dest 'libmpv-2.dll') -Force
Remove-Item $tmp -Recurse -Force
Write-Host "Đã cài $dest\libmpv-2.dll ($($asset.name))"
