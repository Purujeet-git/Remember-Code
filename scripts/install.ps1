$ErrorActionPreference = "Stop"

$Repo = "Purujeet-git/Remember-Code"
$Asset = "remember-code-windows-x86_64.zip"
$Url = "https://github.com/$Repo/releases/latest/download/$Asset"
$InstallDir = Join-Path $env:LOCALAPPDATA "remember-code\bin"
$ExePath = Join-Path $InstallDir "remember-code.exe"
$TempZip = Join-Path $env:TEMP $Asset

Write-Host "Installing remember-code..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Invoke-WebRequest -Uri $Url -OutFile $TempZip
Expand-Archive -Path $TempZip -DestinationPath $InstallDir -Force
Remove-Item $TempZip -Force

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$Parts = ($UserPath -split ";") | Where-Object { $_ -ne "" }
if ($Parts -notcontains $InstallDir) {
    $NewPath = ($Parts + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    $env:Path = "$InstallDir;$env:Path"
    Write-Host "Added $InstallDir to User PATH." -ForegroundColor Green
}

Write-Host "`nAuto-connecting detected MCP clients (Antigravity, Copilot, Claude Code, Cursor, Claude, Windsurf)..." -ForegroundColor Cyan
& $ExePath connect

Write-Host "`nDone! Restart your terminal to use `remember-code` globally." -ForegroundColor Green