# Phát hành bản mới lên GitHub Releases (repo bar9ain/jayfin-windows).
#   1. Tăng `version` trong Cargo.toml, commit + push.
#   2. powershell -ExecutionPolicy Bypass -File scripts\release.ps1 [-Notes "Ghi chú…"]
# App tự cập nhật bằng asset `jayfin-windows.exe`; file zip (exe + libmpv-2.dll) dành cho cài mới.
# Token lấy từ git credential của github.com (user oauth2), giống remote origin.
param(
    [string]$Notes = "",
    [switch]$Draft
)
$ErrorActionPreference = "Stop"
$Repo = "bar9ain/jayfin-windows"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$Tag = "v$Version"
Write-Host "Phát hành $Tag"

if (git status --porcelain) { throw "Còn thay đổi chưa commit." }
git push origin HEAD
if ($LASTEXITCODE -ne 0) { throw "git push lỗi." }

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Build lỗi." }

$Dist = Join-Path $Root "dist"
New-Item -ItemType Directory -Force $Dist | Out-Null
Copy-Item target\release\jayfin-windows.exe $Dist -Force
if (-not (Test-Path libmpv\libmpv-2.dll)) { throw "Thiếu libmpv\libmpv-2.dll (chạy scripts\fetch-libmpv.ps1)." }
Copy-Item libmpv\libmpv-2.dll $Dist -Force
$Zip = Join-Path $Root "target\jayfin-windows-$Tag-x64.zip"
Remove-Item $Zip -ErrorAction SilentlyContinue
Compress-Archive -Path "$Dist\jayfin-windows.exe", "$Dist\libmpv-2.dll" -DestinationPath $Zip

$cred = "protocol=https`nhost=github.com`nusername=oauth2`n`n" | git credential fill
$Token = ($cred | Where-Object { $_ -like "password=*" }) -replace '^password=', ''
if (-not $Token) { throw "Không lấy được token GitHub từ git credential." }
$Headers = @{ Authorization = "Bearer $Token"; Accept = "application/vnd.github+json"; "User-Agent" = "jayfin-release" }

if (-not $Notes) { $Notes = "Jayfin cho Windows $Tag" }
$body = @{
    tag_name         = $Tag
    target_commitish = (git rev-parse HEAD).Trim()
    name             = "Jayfin $Tag"
    body             = $Notes
    draft            = [bool]$Draft
} | ConvertTo-Json
$rel = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" -Headers $Headers `
    -Body ([Text.Encoding]::UTF8.GetBytes($body)) -ContentType "application/json; charset=utf-8"

$upload = $rel.upload_url -replace '\{.*\}$', ''
foreach ($f in @("$Dist\jayfin-windows.exe", $Zip)) {
    $name = Split-Path $f -Leaf
    Write-Host "Tải lên $name…"
    Invoke-RestMethod -Method Post -Uri "$upload`?name=$name" -Headers $Headers `
        -InFile $f -ContentType "application/octet-stream" | Out-Null
}
Write-Host "Xong: $($rel.html_url)"
