@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
if exist "bin\larp.exe" goto :stock
if exist "AmerLauncher.exe" goto :stock
if not exist "AmerLoren.exe" goto :missing
if not exist "bin\larp-loren.exe" goto :missing
if not exist "bin\dlss\nvngx_dlss.dll" goto :missing
if not exist "game-dir.txt" goto :missing

rem Only the child receives the profile. Ignore inherited paths and graphics settings.
for /f "tokens=1 delims==" %%K in ('set LARP_ 2^>nul') do if /i not "%%K"=="LARP_WEATHER_FIX" if /i not "%%K"=="LARP_WEATHER" set "%%K="
set /p "LARP_GAME_DIR="<"game-dir.txt"
set "LARP_CACHE_DIR=%~dp0cache"
set "LARP_PIPELINE_CACHE_DIR=%~dp0cache\pipelines"
set "LARP_DATA_DIR=%~dp0data"
set "LARP_DLSS_PATH=%~dp0bin\dlss"
set "LARP_FSR_PATH=%~dp0bin\fsr"
set "LARP_STREAMLINE_DIR=%~dp0bin\streamline"
set "LARP_SDL_PATH=%~dp0bin"
if exist "bin\shader-replace\" set "LARP_SHADER_REPLACE=%~dp0bin\shader-replace"

rem Match LauncherForm.ApplySeriesS30. No Tier A tree culling or frame generation.
set LARP_SERIES_S_30=1
set LARP_RESOLUTION=1920x1080
set LARP_FRAME_RATE=30
set LARP_FRAME_GENERATION=off
set LARP_REFLEX=off
set LARP_UPSCALER=dlss
set LARP_UPSCALER_SCALE=0.50
set LARP_DLSS_PRESET=M
set LARP_SHARPENING=0
set LARP_UI_HALF=1
set LARP_TEXTURE_AT_CACHE=1
set LARP_SEND_AS_PREPARED=1
rem Measure frame pacing with and without command list workers. On 12-thread
rem Intel hosts, let Windows schedule the game across all available cores.
set LARP_DEFER_LISTS=auto
set LARP_THIN_EARLY_PRIORITY=1
if "%NUMBER_OF_PROCESSORS%"=="12" if /i "%PROCESSOR_IDENTIFIER:~-12%"=="GenuineIntel" (
    set LARP_CORES=free
    set LARP_THIN_THREADS=4
)
set LARP_PRESENT_QUEUE=1
set LARP_DISPLAY_MODE=fullscreen
set LARP_HOST_FLOAT=1
set LARP_ASYNC_RESIDENT=1
set LARP_DRIVER_CACHE_QUIET=1
set LARP_KEEP_WORLD_LOAD=1
set LARP_XMA_PRIORITY=1
set LARP_DSTORAGE_STAGING_MB=32
rem Match the launcher's disk limits. Fall back to reads only if free space is unknown.
set LARP_DSTORAGE_CACHE_GB=0
for /f %%G in ('%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -NonInteractive -Command "[Math]::Floor([IO.DriveInfo]::new((Get-Location).Drive.Root).AvailableFreeSpace/1GB)"') do (
    if %%G GEQ 6 set LARP_DSTORAGE_CACHE_GB=2
    if %%G GEQ 10 set LARP_DSTORAGE_CACHE_GB=4
    if %%G GEQ 14 set LARP_DSTORAGE_CACHE_GB=6
    if %%G GEQ 22 set LARP_DSTORAGE_CACHE_GB=12
)
rem Honor the launcher's saved button choice. Only use known literal values.
set LARP_PROMPTS=xbox
if exist "launcher-config.ini" for %%P in (auto xbox playstation keys) do (
    "%SystemRoot%\System32\findstr.exe" /i /r /x /c:" *prompts *= *%%P *" "launcher-config.ini" >nul && set "LARP_PROMPTS=%%P"
)
if /i "%LARP_PROMPTS%"=="xbox" (
    set LARP_CONTROLS=pad
    set LARP_MAP_MOUSE=0
)
set LARP_DUALSENSE=0
set LARP_DS_TRIGGERS=0
set LARP_DS_HAPTICS=0
set MIMALLOC_PURGE_DELAY=10

setlocal EnableDelayedExpansion
if not defined LARP_GAME_DIR goto :missing
if not exist "!LARP_GAME_DIR!\game_scarlett_master.exe" goto :missing
if /i "%~1"=="--check" (
    set LARP_
    exit /b 0
)
"%SystemRoot%\System32\tasklist.exe" /nh /fo csv | "%SystemRoot%\System32\findstr.exe" /i /l /c:"larp-loren.exe" /c:"larp-loren-legacy.exe" >nul
if not errorlevel 1 (
    echo Close the running Loren game before starting another session.
    goto :error
)
if not exist logs mkdir logs
set "log=logs\series-s-cpu-%RANDOM%-%RANDOM%.log"
echo Series S ^| 1080p DLSS ^| 30 FPS target ^| Frame generation off
echo Adaptive CPU scheduling enabled
echo Log: !log!
"bin\larp-loren.exe" run "!LARP_GAME_DIR!\game_scarlett_master.exe" --console series-s --execute -- -skipToIIS >"!log!" 2>&1
if not errorlevel 1 exit /b 0
echo Launch failed. See !log!
goto :error

:stock
echo Keep AMER Loren in its own folder.
goto :error
:missing
echo Check your game folder and DLSS setup in AmerLoren.exe.
:error
if /i not "%~1"=="--check" pause
exit /b 1
