# AMER Loren

This branch builds a separate Windows x64 edition of AMER 5.2.5. Keep this build in its own folder.

1. Close both launchers and the game. Create a new folder outside the checkout and the original installation. Copy the original `bin`, `cache`, `data`, `mods`, `game-dir.txt` and `launcher-config.ini` into it as independent files. Exclude the original `bin\larp.exe` and launcher. Keep the original game directory as the source of game files.
2. Download **AMER-Loren-Win64** from a successful [Windows workflow run](https://github.com/lorem234/amer/actions/workflows/loren.yml). Extract it in the new folder. Run **AmerLoren.exe** with **Standard** mode and ray tracing on. On NVIDIA, a first-start prompt may offer to set the shader heap for the new executable.
3. With an existing warm cache on the same GPU and driver, choose **Play**. The first launch rebuilds the pipeline index for the new executable and location. AMER still checks each cached shader and pipeline for compatibility. Let it finish before comparing later startup times.

The launcher keeps saves, settings, mods, logs, temporary files and caches in its own folder. It refuses to launch beside the original binaries. It uses the `larp-loren.exe` NVIDIA profile and never imports global saves automatically. To update, replace the two Loren executables from a newer successful build. Copying old saves again would overwrite your newer progress.

The standard runtime includes [sov87's weather fix](https://github.com/sov87/larp-weather-fix) and a targeted clear for discarded water render targets. Check `logs\play.log` for `weather: dynamic weather & season fixes installed (11/11 hooks)`. Set `LARP_WEATHER_FIX=0` before launching to disable it. Avoid loading a second weather fix via ReShade. The **Water Halo Alias Fix** option enables stricter memory sharing at extra VRAM cost and can stay off for the new clear.

For optional No-RT or Legacy mode, name the separate copy of the stock legacy executable `bin\legacy\larp-loren-legacy.exe`. This prebuilt fallback keeps its own `cache\legacy` and lacks the changes in the standard runtime.

The [workflow](https://github.com/lorem234/amer/blob/codex/loren-weather-water/.github/workflows/loren.yml) builds the launcher and runtime on Windows runners while the regression tests run on a separate runner. The first successful run fills separate test and release dependency caches. Changing the lockfile, manifests, toolchain or build configuration refreshes those caches. No user data or game files belong in Actions.
