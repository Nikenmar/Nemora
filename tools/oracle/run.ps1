# Regenerates the oracle outputs from the 1.1.9 code.
#   tools/oracle/run.ps1 [-Old E:\Nemora-1.x] [-Name search]
# Needs a 1.1.9 checkout with node_modules installed. Outputs go to fixtures/synthetic/oracle/.
param(
  [string]$Old = 'E:\Nemora-1.x',
  [string]$Name = 'search'
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$out = Join-Path $root 'target\oracle'
New-Item -ItemType Directory -Force $out | Out-Null
$esbuild = Join-Path $Old 'node_modules\esbuild\bin\esbuild'
# An oracle outside $Old finds the packages of that checkout (esbuild reads NODE_PATH).
$env:NODE_PATH = Join-Path $Old 'node_modules'
node $esbuild (Join-Path $PSScriptRoot "$Name.ts") --bundle --platform=node --format=cjs --log-level=warning `
  "--alias:@old=$Old\src" "--outfile=$out\$Name.cjs"
if ($LASTEXITCODE -ne 0) { throw "esbuild failed" }
$fixtures = Join-Path $root 'fixtures\synthetic\oracle'
# PowerShell decodes a program's output with the console's code page (866 or 437 in a plain
# `powershell` started from another shell): Node writes UTF-8.
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$json = node "$out\$Name.cjs" (Join-Path $fixtures "$Name-corpus.json")
if ($LASTEXITCODE -ne 0) { throw "oracle failed" }
[System.IO.File]::WriteAllText((Join-Path $fixtures "$Name-expected.json"), ($json -join "`n"), (New-Object System.Text.UTF8Encoding $false))
Write-Output "wrote fixtures/synthetic/oracle/$Name-expected.json"
