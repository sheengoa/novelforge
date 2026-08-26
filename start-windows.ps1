$ErrorActionPreference = "Stop"

$PackageRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $PackageRoot
$EnvFile = Join-Path $PackageRoot ".env"
$PidFile = Join-Path $PackageRoot ".novelforge\novelforge-server.pid"
$ServerBinary = Join-Path $PackageRoot "bin\novelforge-server.exe"
$CliBinary = Join-Path $PackageRoot "bin\novelforge-cli.exe"

function Get-RandomToken {
  $bytes = New-Object byte[] 32
  $generator = [Security.Cryptography.RandomNumberGenerator]::Create()
  $generator.GetBytes($bytes)
  $generator.Dispose()
  return ([BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant())
}

function Set-EnvValue([string]$Key, [string]$Value) {
  $lines = if (Test-Path $EnvFile) { @(Get-Content $EnvFile) } else { @() }
  $found = $false
  $updated = foreach ($line in $lines) {
    if ($line -match "^$([regex]::Escape($Key))=") {
      $found = $true
      "$Key=$Value"
    } else {
      $line
    }
  }
  if (-not $found) { $updated += "$Key=$Value" }
  [IO.File]::WriteAllLines($EnvFile, [string[]]$updated, (New-Object System.Text.UTF8Encoding($false)))
}

function Import-EnvFile {
  if (-not (Test-Path $EnvFile)) {
    if (Test-Path (Join-Path $PackageRoot ".env.example")) {
      Copy-Item (Join-Path $PackageRoot ".env.example") $EnvFile
    } else {
      New-Item -ItemType File -Path $EnvFile | Out-Null
    }
  }
  $tokenLine = Get-Content $EnvFile | Where-Object { $_ -match '^NOVELFORGE_SESSION_TOKEN=' } | Select-Object -First 1
  $token = if ($tokenLine) { $tokenLine.Substring($tokenLine.IndexOf('=') + 1) } else { "" }
  if ([string]::IsNullOrWhiteSpace($token) -or $token -eq "local-dev-token") {
    Set-EnvValue "NOVELFORGE_SESSION_TOKEN" (Get-RandomToken)
  }
  foreach ($line in Get-Content $EnvFile) {
    if ($line -match '^(NOVELFORGE_[A-Z0-9_]+|OPENAI_COMPATIBLE_[A-Z0-9_]+)=(.*)$') {
      [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2])
    }
  }
  $env:NOVELFORGE_ENV = "production"
  if (-not $env:NOVELFORGE_DATABASE_URL) { $env:NOVELFORGE_DATABASE_URL = "sqlite:.novelforge/novelforge.sqlite" }
  if (-not $env:NOVELFORGE_BIND_ADDR) { $env:NOVELFORGE_BIND_ADDR = "127.0.0.1:3000" }
  if (-not $env:NOVELFORGE_STATIC_DIR) { $env:NOVELFORGE_STATIC_DIR = "frontend/dist" }
  New-Item -ItemType Directory -Force -Path (Join-Path $PackageRoot ".novelforge") | Out-Null
}

function Stop-NovelForge {
  if (Test-Path $PidFile) {
    $processId = [int](Get-Content $PidFile)
    $process = Get-Process -Id $processId -ErrorAction SilentlyContinue
    if ($process) { Stop-Process -Id $processId -Force }
    Remove-Item $PidFile -Force -ErrorAction SilentlyContinue
  }
}

function Start-NovelForge {
  Import-EnvFile
  if (-not (Test-Path $ServerBinary)) { throw "未找到 bin\novelforge-server.exe。请使用 Windows 发布包。" }
  $process = Start-Process -FilePath $ServerBinary -WorkingDirectory $PackageRoot -PassThru
  Set-Content -Path $PidFile -Value $process.Id -Encoding ascii
  try {
    $healthy = $false
    for ($i = 0; $i -lt 60; $i++) {
      try {
        $response = Invoke-WebRequest "http://$($env:NOVELFORGE_BIND_ADDR)/api/health" -UseBasicParsing -TimeoutSec 2
        if ($response.StatusCode -eq 200) { $healthy = $true; break }
      } catch { Start-Sleep -Milliseconds 500 }
    }
    if (-not $healthy) { throw "NovelForge 启动超时。" }
    Start-Process "http://$($env:NOVELFORGE_BIND_ADDR)"
    Wait-Process -Id $process.Id
  } finally {
    if (-not $process.HasExited) {
      if ($process.CloseMainWindow()) { $process.WaitForExit(5000) }
      if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
    Remove-Item $PidFile -Force -ErrorAction SilentlyContinue
  }
}

$Command = if ($args.Count -gt 0) { $args[0] } else { "start" }
switch -Regex ($Command) {
  '^start$' { Start-NovelForge; break }
  '^stop$' { Stop-NovelForge; break }
  '^(doctor|backup:|restore:)' {
    Import-EnvFile
    if (-not (Test-Path $CliBinary)) { throw "未找到 bin\novelforge-cli.exe。请使用 Windows 发布包。" }
    & $CliBinary $Command
    break
  }
  default { Write-Host "用法: start-windows.bat [start|stop|doctor|backup:<目录>|restore:<目录>]"; exit 2 }
}
