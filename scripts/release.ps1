# Phát hành bản mới lên GitHub Releases (repo bar9ain/jayfin-windows).
#   1. Tăng `version` trong Cargo.toml, commit + push.
#   2. powershell -ExecutionPolicy Bypass -File scripts\release.ps1 [-Notes "Ghi chú…"]
# Asset: jayfin-windows-vX-setup.exe (trình cài, Inno Setup), jayfin-windows.exe (app tự cập nhật bằng file này),
# jayfin-windows-vX-x64.zip (exe + libmpv-2.dll, bản không cần cài).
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

$Exe = Join-Path $Root "target\release\jayfin-windows.exe"
$Dll = Join-Path $Root "libmpv\libmpv-2.dll"
if (-not (Test-Path $Dll)) { throw "Thiếu libmpv\libmpv-2.dll (chạy scripts\fetch-libmpv.ps1)." }

# Bản zip (giải nén là chạy).
$Zip = Join-Path $Root "target\jayfin-windows-$Tag-x64.zip"
Remove-Item $Zip -ErrorAction SilentlyContinue
Compress-Archive -Path $Exe, $Dll -DestinationPath $Zip

# Trình cài (Inno Setup).
$Iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Iscc) { throw "Chưa cài Inno Setup (winget install JRSoftware.InnoSetup)." }
& $Iscc /Q "/DAppVersion=$Version" installer\jayfin.iss
if ($LASTEXITCODE -ne 0) { throw "Build trình cài lỗi." }
$Setup = Join-Path $Root "target\jayfin-windows-$Tag-setup.exe"

# Pipe chuỗi từ PowerShell 5.1 sang git làm hỏng dữ liệu ("missing protocol field") → đi qua file tạm + cmd.
$credIn = [IO.Path]::GetTempFileName()
[IO.File]::WriteAllText($credIn, "protocol=https`nhost=github.com`nusername=oauth2`n`n")
$cred = cmd /c "git credential fill < `"$credIn`""
Remove-Item $credIn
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
foreach ($f in @($Setup, $Exe, $Zip)) {
    $name = Split-Path $f -Leaf
    Write-Host "Tải lên $name…"
    Invoke-RestMethod -Method Post -Uri "$upload`?name=$name" -Headers $Headers `
        -InFile $f -ContentType "application/octet-stream" | Out-Null
}
Write-Host "Xong: $($rel.html_url)"
