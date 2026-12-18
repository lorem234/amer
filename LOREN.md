# AMER Loren

This branch builds a separate Windows x64 edition of AMER 5.2.8.1. Keep this build in its own folder.

1. Close both launchers and the game. Create a new folder outside the checkout and the original installation. Copy the original `bin`, `cache`, `data`, `mods`, `game-dir.txt` and `launcher-config.ini` into it as independent files. Exclude the original `bin\larp.exe` and launcher. Keep the original game directory as the source of game files.
2. Download **AMER-Loren-Win64** from a successful [Windows workflow run](https://github.com/lorem234/amer/actions/workflows/loren.yml). Extract it in the new folder. Run **AmerLoren.exe** with **Standard** mode and ray tracing on. On NVIDIA, a first-start prompt may offer to set the shader heap for the new executable.
3. With an existing warm cache on the same GPU and driver, choose **Play**. The first launch rebuilds the pipeline index for the new executable and location. AMER still checks each cached shader and pipeline for compatibility. Let it finish before comparing later startup times.

The launcher keeps saves, settings, mods, logs, temporary files and caches in its own folder. It refuses to launch beside the original binaries. It uses the `larp-loren.exe` NVIDIA profile and never imports global saves automatically. To update, replace the two Loren executables from a newer successful build. Copying old saves again would overwrite your newer progress.

The standard runtime includes [sov87's weather fix](https://github.com/sov87/larp-weather-fix) with [v0.6.3 safeguards](https://github.com/larp-more-better/larp-more-better/blob/v0.6.3/apps/larp/src/weather.rs) for missions, scripted storms and special weather cycles. It checks all 11 hook sites before installation and rolls back changes if a hook fails. If rollback fails, startup stops. Check `logs\play.log` for `weather: dynamic weather & season fixes installed (11/11 hooks)`. Either `LARP_WEATHER_FIX=0` or `LARP_WEATHER=off` disables the fix, including in the Series S shortcut. Avoid loading a second weather fix via ReShade.

The renderer clears discarded water render targets. The **Water Halo Alias Fix** option enables stricter memory sharing at extra VRAM cost and can stay off for this clear.

For optional No-RT or Legacy mode, name the separate copy of the stock legacy executable `bin\legacy\larp-loren-legacy.exe`. This prebuilt fallback keeps its own `cache\legacy` and lacks the changes in the standard runtime.

## Series S at 30 FPS

With an NVIDIA RTX GPU, the Standard runtime, ray tracing and DLSS installed, choose **Series S 30 FPS** on the Play tab once setup is ready. The normal **Play** button still launches your saved configuration. Both buttons use the same Loren saves and caches.

For a direct launch, double-click **Play-Series-S-30.cmd** next to **AmerLoren.exe**. This uses fullscreen and Xbox prompts and skips the intro. Leave its console window open while playing. It writes a separate `logs\series-s-*.log`. Run `Play-Series-S-30.cmd --check` to print the settings without starting the game. A correct launch shows `LARP_SERIES_S_30=1`, `LARP_RESOLUTION=1920x1080` and `LARP_FRAME_GENERATION=off`. Selecting Series S as the console under normal Play alone does not activate these overrides.

* The preset requests a 30 FPS cap with frame generation and Reflex off. DLSS Performance (0.50 scale, preset M) reconstructs a 1920×1080 output. The internal resolution is lower than the console's usual render scale.
* The title supplies its Series S lighting, shadows, mip bias and draw distances. The preset skips custom engine quality overrides, including the flicker and road adjustments below, for this launch. Regular Play retains them.
* The HUD uses 1080p targets on eligible low-memory GPUs. Texture streaming uses the automatic budget with full texture detail. Recording threads reuse texture lookups and can send ready work to the GPU during large submissions. Frame waits adjust their final busy wait to the scheduler's wake-up delay.
* The renderer prioritizes command lists needed for the current frame. It compares translating commands on the game threads with using separate workers, favoring the mode with better frame times and fewer spikes. On 12-thread Intel CPUs the preset uses four command list workers and lets Windows schedule across all available cores. Shader compiler settings stay unchanged.

Compare the same drive for two minutes after loading. For the direct launch check the latest `logs\series-s-cpu-*.log`, or use `logs\play.log` for the launcher. Look for `deferred lists (auto)` with at least three comparable pairs, then check `process CPU`, `fps`, `times between presents` and `card memory` at similar draw counts. The CPU reading averages work across all runtime threads in units of logical cores. Repeated stream refusals or increasing shared memory can indicate memory pressure. A 30 FPS cap cannot guarantee that every scene finishes in 33.3 ms.

## Flickering shadows and grainy roads

These two adjustments work with the existing launcher. Each can be changed independently. Compare the same view in daylight after restarting the game, keeping the render scale and frame generation unchanged.

| Symptom | Launcher setting | Trade-off |
| --- | --- | --- |
| Tree or building shadows flash on and off | Settings → Graphics → Global Illumination → **high** | [Some players report less flicker](https://github.com/larpcity/larp/issues/4216). Higher lighting quality can reduce FPS. |
| Fine road patterns sparkle in motion at low render scales | Settings → Engine INI → Texture Mip Bias → **-1** if the game reports **-1.5** | This replaces the original bias. A half-level change can reduce shimmer. Return to **default** for sharper foliage. |

To undo either adjustment, set that control back to its previous value (`default` on a fresh installation). If entire road sections go blurry or disappear, check `logs\play.log` for repeated `streamed memory` refusals. This can indicate pressure on the texture streaming budget. Leave the shader cache intact.

## Building

The [workflow](https://github.com/lorem234/amer/blob/codex/loren-weather-water/.github/workflows/loren.yml) builds the launcher and runtime on Windows runners while the regression tests run on a separate runner. The first successful run fills separate test and release dependency caches. Changing the lockfile, manifests, toolchain or build configuration refreshes those caches. No user data or game files belong in Actions.
