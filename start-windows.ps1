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

function Get-BindPort {
  $bind = if ($env:NOVELFORGE_BIND_ADDR) { $env:NOVELFORGE_BIND_ADDR } else { "127.0.0.1:3000" }
  $separator = $bind.LastIndexOf(':')
  $rawPort = if ($separator -ge 0) { $bind.Substring($separator + 1) } else { $bind }
  $port = 0
  if (-not [int]::TryParse($rawPort, [ref]$port) -or $port -le 0) { $port = 3000 }
  return $port
}

# OPS-04：启动前端口预检。
# /api/health 返回 200 → 本服务已在运行，提示后退出 0；
# 端口被其他进程占用（health 不合法或连接成功但非本服务）→ 明确报错退出。
function Test-PortPreflight {
  $port = Get-BindPort
  $healthOk = $false
  try {
    $response = Invoke-WebRequest "http://127.0.0.1:$port/api/health" -UseBasicParsing -TimeoutSec 2
    $healthOk = ($response.StatusCode -eq 200)
  } catch {
    $healthOk = $false
  }
  if ($healthOk) {
    Write-Host "NovelForge 已在运行: http://$($env:NOVELFORGE_BIND_ADDR)（如需重启请先执行 start-windows.bat stop）"
    exit 0
  }

  $portOpen = $false
  $client = New-Object System.Net.Sockets.TcpClient
  try {
    $connectTask = $client.ConnectAsync("127.0.0.1", $port)
    if ($connectTask.Wait(500)) { $portOpen = $client.Connected }
  } catch {
    $portOpen = $false
  } finally {
    $client.Close()
  }
  if ($portOpen) {
    throw "端口 $port 已被其他进程占用（/api/health 无法确认是本服务），请更换 NOVELFORGE_BIND_ADDR 或释放该端口后重试。"
  }
}

function Stop-NovelForge {
  if (-not (Test-Path $PidFile)) {
    Write-Host "NovelForge 未在此目录运行。"
    return
  }
  $rawPid = Get-Content $PidFile -ErrorAction SilentlyContinue | Select-Object -First 1
  $processId = 0
  if (-not [int]::TryParse("$rawPid", [ref]$processId) -or $processId -le 0) {
    throw "pid 文件内容无效（$PidFile: $rawPid），请人工确认后处理。"
  }
  if (Get-Process -Id $processId -ErrorAction SilentlyContinue) {
    # OPS-06：先 taskkill（不带 /f）尝试优雅退出，超时再强制结束。
    & taskkill /pid $processId 2>$null | Out-Null
    $exited = $false
    for ($i = 0; $i -lt 50; $i++) {
      if (-not (Get-Process -Id $processId -ErrorAction SilentlyContinue)) { $exited = $true; break }
      Start-Sleep -Milliseconds 100
    }
    if (-not $exited) {
      Stop-Process -Id $processId -Force -ErrorAction SilentlyContinue
    }
  }
  Remove-Item $PidFile -Force -ErrorAction SilentlyContinue
  Write-Host "NovelForge 已停止。"
}

function Start-NovelForge {
  Import-EnvFile
  if (-not (Test-Path $ServerBinary)) { throw "未找到 bin\novelforge-server.exe。请使用 Windows 发布包。" }
  Test-PortPreflight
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
