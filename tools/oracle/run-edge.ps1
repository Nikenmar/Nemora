# Runs an oracle in headless Edge, the engine WebView2 is built on, where the answer depends on the
# browser itself (Intl, and i18next with Intl under it):
#   tools/oracle/run-edge.ps1 -Name intl
# tools/oracle/<Name>.ts is bundled for the browser with the view's own node_modules (3.0.5's i18next,
# react, react-i18next) and run once on a blank page. It leaves each file it makes as the text of a
# <pre data-path="<repo path>">, or an <pre id="error"> when it fails; the files are written as they are.
param(
  [string]$Name = 'intl',
  [string]$Edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$modules = Join-Path $root 'apps\desktop\node_modules'
$out = Join-Path $root 'target\oracle'
New-Item -ItemType Directory -Force $out | Out-Null
$env:NODE_PATH = $modules
node (Join-Path $modules 'esbuild\bin\esbuild') (Join-Path $PSScriptRoot "$Name.ts") --bundle --platform=browser `
  --format=iife --charset=utf8 --log-level=warning '--define:process.env.NODE_ENV=\"production\"' "--outfile=$out\$Name.js"
if ($LASTEXITCODE -ne 0) { throw "esbuild failed" }
$page = Join-Path $out "$Name.html"
$utf8 = New-Object System.Text.UTF8Encoding $false
[System.IO.File]::WriteAllText($page, "<!doctype html><meta charset=`"utf-8`"><body><script src=`"$Name.js`"></script>", $utf8)
$dumpFile = Join-Path $out "$Name.dom.html"
$profile = Join-Path $out 'edge-profile'
$process = Start-Process -FilePath $Edge -Wait -NoNewWindow -PassThru -RedirectStandardOutput $dumpFile -ArgumentList @(
  '--headless=new', '--disable-gpu', '--no-first-run', "--user-data-dir=`"$profile`"", '--dump-dom', ([System.Uri]$page).AbsoluteUri)
if ($process.ExitCode -ne 0) { throw "edge failed" }
$text = [System.IO.File]::ReadAllText($dumpFile, $utf8)
$failure = [regex]::Match($text, '<pre id="error">(.*?)</pre>', 'Singleline')
if ($failure.Success) { throw [System.Net.WebUtility]::HtmlDecode($failure.Groups[1].Value) }
$files = [regex]::Matches($text, '<pre data-path="([^"]+)">(.*?)</pre>', 'Singleline')
if ($files.Count -eq 0) { throw "the page left no output" }
foreach ($file in $files) {
  $path = $file.Groups[1].Value
  $target = Join-Path $root $path
  New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
  [System.IO.File]::WriteAllText($target, [System.Net.WebUtility]::HtmlDecode($file.Groups[2].Value), $utf8)
  Write-Output "wrote $path"
}
