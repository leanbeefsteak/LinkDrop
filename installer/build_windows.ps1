# Builds dist\Link-Drop-Setup-VERSION.exe: the plugin, the standalone app and everything they need.
# Needs Visual Studio with C++, CMake, Python, Git and Inno Setup 6. Run it from PowerShell:
#   powershell -ExecutionPolicy Bypass -File installer\build_windows.ps1 -Version 1.0.0
param([string]$Version = "1.0.0")
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"      # Windows PowerShell downloads very slowly with a progress bar
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
$Tools = "build\tools"
$Licences = "$Tools\licences"
foreach ($old in $Licences, "$Tools\bin") { if (Test-Path $old) { Remove-Item $old -Recurse } }
New-Item -ItemType Directory -Force "build\downloads", "$Tools\bin", $Licences | Out-Null

# 1. Downloads. Each is one exact version, and the build stops if the file isn't the one that was checked.
function Get-Checked($Url, $Hash) {
    $file = "build\downloads\" + ($Url -split "/")[-1]
    if (-not (Test-Path $file)) { Invoke-WebRequest $Url -OutFile $file -UseBasicParsing }
    if ((Get-FileHash $file).Hash -ne $Hash) { Remove-Item $file; throw "$Url isn't the file that was expected." }
    $folder = $file -replace "\.zip$", ""
    if (-not (Test-Path $folder)) { Expand-Archive $file $folder }
    return $folder
}
$python = Get-Checked "https://www.python.org/ftp/python/3.13.17/python-3.13.17-embed-amd64.zip" "9e35319bffedab8b36ad44d8f377cb4f1733bcec257a0b6d04d94f01486ddb38"
# An LGPL build, "shared" so ffmpeg and ffprobe use one copy of the same code instead of carrying their own (95 MB less).
# A month-end one, because the daily ones are deleted after two weeks.
$ffmpeg = Get-Checked "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n8.1.3-1018-g945159fc5b-win64-lgpl-shared-8.1.zip" "ee25bbe9f737686b2184ff119cada3f3db3371e73d9a5839c63feaee84537d4e"
$deno = Get-Checked "https://github.com/denoland/deno/releases/download/v2.9.9/deno-x86_64-pc-windows-msvc.zip" "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade"

# 2. Python with yt-dlp
if (Test-Path "$Tools\python") { Remove-Item "$Tools\python" -Recurse }
Copy-Item $python "$Tools\python" -Recurse
$packages = "$Tools\python\Lib\site-packages"
"python313.zip", ".", "Lib\site-packages" | Out-File "$Tools\python\python313._pth" -Encoding ascii
python -m pip install --quiet --no-compile --disable-pip-version-check --target $packages --python-version 3.13 --platform win_amd64 --only-binary=:all: -r installer\requirements.txt
if ($LASTEXITCODE) { throw "Couldn't install the Python packages." }
Remove-Item "$packages\bin" -Recurse -ErrorAction SilentlyContinue
# Compiled here, by the Python that will run it, because Program Files is read-only for the people using it and Python
# would redo this every time.
& "$Tools\python\python.exe" -m compileall -q --invalidation-mode unchecked-hash $packages | Out-Null

# 3. ffmpeg and Deno
Copy-Item (Get-ChildItem $ffmpeg -Recurse -Include ffmpeg.exe, ffprobe.exe, *.dll).FullName "$Tools\bin"
Copy-Item "$deno\deno.exe" "$Tools\bin"
if ((& "$Tools\bin\ffmpeg.exe" -version) -match "--enable-(gpl|nonfree)") { throw "This isn't an LGPL build of ffmpeg." }

# 4. The plugin and app
$cmake = (Get-Command cmake -ErrorAction SilentlyContinue).Source
if (-not $cmake) {
    $vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
    $cmake = "$vs\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
}
& $cmake -S . -B build\plugin -A x64 "-DLINKDROP_VERSION=$Version" -DLINKDROP_TESTS=ON
if ($LASTEXITCODE) { throw "CMake couldn't set up the build." }
& $cmake --build build\plugin --config Release --parallel
if ($LASTEXITCODE) { throw "The plugin didn't build." }
$built = "build\plugin\LinkDrop_artefacts\Release"
foreach ($file in "$built\VST3\Link Drop.vst3\Contents\x86_64-win\Link Drop.vst3", "$built\Standalone\Link Drop.exe") {
    if (Select-String -Path $file -Pattern "VCRUNTIME140|MSVCP140" -Quiet) { throw "$file needs Microsoft's runtime, which some PCs don't have." }
}

# 5. Licences
Copy-Item LICENSE "$Licences\Link Drop.txt"
Copy-Item THIRD_PARTY_NOTICES.md $Licences
Copy-Item "$python\LICENSE.txt" "$Licences\Python.txt"
Copy-Item installer\Deno-LICENSE.txt "$Licences\Deno.txt"
Copy-Item (Get-ChildItem $ffmpeg -Recurse -Filter "LICENSE*")[0].FullName "$Licences\FFmpeg.txt"
$juce = (Select-String "build\plugin\CMakeCache.txt" -Pattern "^(?:FETCHCONTENT_SOURCE_DIR_JUCE|JUCE_SOURCE_DIR):\w+=(.+)$").Matches | ForEach-Object { $_.Groups[1].Value } | Select-Object -First 1
$juce = (Resolve-Path $juce).Path
Copy-Item "$juce\LICENSE.md" "$Licences\JUCE.md"
# The JPEG library keeps its licence in its README.
Get-ChildItem "$juce\modules" -Recurse -File | Where-Object { $_.Name -match "licen[cs]e|copying" -or $_.FullName -match "jpglib\\README" } | ForEach-Object {
    $name = $_.FullName.Substring("$juce\modules\".Length) -replace "[\\/]", " - "
    Copy-Item $_.FullName "$Licences\JUCE - $name"
}

# 6. Installer
$stage = "build\stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item "$built\VST3\Link Drop.vst3" $stage -Recurse
Copy-Item "$built\Standalone\Link Drop.exe" $stage
$resources = "$stage\Link Drop.vst3\Contents\Resources"
New-Item -ItemType Directory -Force $resources | Out-Null
Copy-Item "$Tools\python", "$Tools\bin", $Licences $resources -Recurse
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Q "/DAppVersion=$Version" installer\installer.iss
if ($LASTEXITCODE) { throw "Inno Setup failed." }
Get-Item "dist\Link-Drop-Setup-$Version.exe" | ForEach-Object { "Built {0} ({1:N0} MB)" -f $_.FullName, ($_.Length / 1MB) }
