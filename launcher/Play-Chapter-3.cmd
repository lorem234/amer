@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
rem Run only the standard runtime next to this shortcut. Keep both installations separate.
set "runtime=bin\larp.exe"
if exist "bin\larp-loren.exe" (
    if exist "bin\larp.exe" goto :mixed
    if exist "AmerLauncher.exe" goto :mixed
    set "runtime=bin\larp-loren.exe"
)
if not exist "%runtime%" goto :missing
if not exist "bin\dlss\nvngx_dlss.dll" goto :missing
if not exist "game-dir.txt" goto :missing
for /f "tokens=1 delims==" %%K in ('set LARP_ 2^>nul') do if /i not "%%K"=="LARP_WEATHER_FIX" if /i not "%%K"=="LARP_WEATHER" set "%%K="
set /p "LARP_GAME_DIR="<"game-dir.txt"
set "LARP_CACHE_DIR=%~dp0cache"
set "LARP_DATA_DIR=%~dp0data"
set "LARP_DLSS_PATH=%~dp0bin\dlss"
set "LARP_STREAMLINE_DIR=%~dp0bin\streamline"
set "LARP_FSR_PATH=%~dp0bin\fsr"
set "LARP_DITTOSR_PATH=%~dp0bin\dittosr"
set "LARP_XESS_PATH=%~dp0bin\xess"
set "LARP_SDL_PATH=%~dp0bin"
if exist "bin\shader-replace\" set "LARP_SHADER_REPLACE=%~dp0bin\shader-replace"

rem DLSS Performance at 1080p output with the 6 GB texture budget.
set LARP_RESOLUTION=1920x1080
set LARP_DISPLAY_MODE=borderless
set LARP_BORDERLESS_EXACT=1
set LARP_UPSCALER=dlss
set LARP_UPSCALER_SCALE=0.50
set LARP_DLSS_PRESET=M
set LARP_SHARPENING=0.3
set LARP_FORCE_AF=16
set LARP_TIER_A_TUNE=1
set LARP_UI_HALF=1
set LARP_FRAME_RATE=30
set LARP_FRAME_GENERATION=off
set LARP_REFLEX=off
set LARP_PRESENT_QUEUE=1

rem Let Windows distribute work across the i5-12450H. Queue ready batches early.
set LARP_CORES=free
set LARP_THIN_THREADS=4
set LARP_DEFER_LISTS=auto
set LARP_SEND_AS_PREPARED=1
if /i "%runtime%"=="bin\larp-loren.exe" (
    set LARP_THIN_EARLY_PRIORITY=1
    set LARP_TEXTURE_AT_CACHE=1
)
set LARP_ASYNC_RESIDENT=1
set LARP_KEEP_WORLD_LOAD=1
set LARP_DRIVER_CACHE_QUIET=1
set LARP_HOST_FLOAT=1
set LARP_XMA_PRIORITY=1
set LARP_DSTORAGE_CACHE_GB=6
set LARP_DSTORAGE_STAGING_MB=32
set LARP_DSTORAGE_WORKERS=4
rem Honor the launcher's saved button choice. Only use known literal values.
set LARP_PROMPTS=xbox
if exist "launcher-config.ini" for %%P in (auto xbox playstation keys) do (
    "%SystemRoot%\System32\findstr.exe" /i /r /x /c:" *prompts *= *%%P *" "launcher-config.ini" >nul && set "LARP_PROMPTS=%%P"
)
if /i "%LARP_PROMPTS%"=="xbox" (
    set LARP_CONTROLS=pad
    set LARP_MAP_MOUSE=0
)
set LARP_DS_HAPTICS=0
set LARP_DS_TRIGGERS=0
set LARP_DUALSENSE=0
set MIMALLOC_PURGE_DELAY=10

setlocal EnableDelayedExpansion
if not defined LARP_GAME_DIR goto :missing
set "LARP_GAME_DIR=!LARP_GAME_DIR:"=!"
if not exist "!LARP_GAME_DIR!\game_scarlett_master.exe" goto :missing
if /i "%~1"=="--check" (
    echo Runtime: !runtime!
    set LARP_
    exit /b 0
)
"%SystemRoot%\System32\tasklist.exe" /nh /fo csv | "%SystemRoot%\System32\findstr.exe" /i /l /c:"larp.exe" /c:"larp-legacy.exe" /c:"larp-loren.exe" /c:"larp-loren-legacy.exe" >nul
if not errorlevel 1 (
    echo Close the running game before starting another session.
    goto :error
)
if not exist logs mkdir logs
set "log=logs\chapter3-!RANDOM!-!RANDOM!.log"
echo Series S ^| 1920x1080 ^| 30 FPS target ^| Frame generation off
echo Keep this window open until you exit the game. Log: !log!
"!runtime!" run "!LARP_GAME_DIR!\game_scarlett_master.exe" --console series-s --execute -- -skipToIIS >"!log!" 2>&1
if not errorlevel 1 exit /b 0
echo Launch failed. See !log!
goto :error
:mixed
echo Keep Loren and stock AMER in separate folders.
goto :error
:missing
echo Check the runtime, DLSS and game folder in the launcher first.
:error
if /i not "%~1"=="--check" pause
exit /b 1
