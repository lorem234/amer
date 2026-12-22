# AMER Loren

This branch builds a separate Windows x64 edition of AMER 5.2.8.1. Keep this build in its own folder.

1. Close both launchers and the game. Create a new folder outside the checkout and the original installation. Copy the original `bin`, `cache`, `data`, `mods`, `game-dir.txt` and `launcher-config.ini` into it as independent files. Exclude the original `bin\larp.exe` and launcher. Keep the original game directory as the source of game files.
2. Download **AMER-Loren-Win64** from a successful [Windows workflow run](https://github.com/lorem234/amer/actions/workflows/loren.yml). Extract it in the new folder. Run **AmerLoren.exe** with **Standard** mode and ray tracing on. On NVIDIA, a first-start prompt may offer to set the shader heap for the new executable.
3. With an existing warm cache on the same GPU and driver, choose **Play**. The first launch rebuilds the pipeline index for the new executable and location. AMER still checks each cached shader and pipeline for compatibility. Let it finish before comparing later startup times.

The launcher keeps saves, settings, mods, logs, temporary files and caches in its own folder. It refuses to launch beside the original binaries. It uses the `larp-loren.exe` NVIDIA profile and never imports global saves automatically. To update, replace the two Loren executables from a newer successful build. Copying old saves again would overwrite your newer progress.

The standard runtime includes [sov87's weather fix](https://github.com/sov87/larp-weather-fix) with [v0.6.3 safeguards](https://github.com/larp-more-better/larp-more-better/blob/v0.6.3/apps/larp/src/weather.rs) for missions, scripted storms and special weather cycles. It checks all 11 hook sites before installation and rolls back changes if a hook fails. If rollback fails, startup stops. Check `logs\play.log` for `weather: dynamic weather & season fixes installed (11/11 hooks)`. Either `LARP_WEATHER_FIX=0` or `LARP_WEATHER=off` disables the fix, including in the Series S shortcut. Avoid loading a second weather fix via ReShade.

The renderer clears discarded water render targets. The **Water Halo Alias Fix** option enables stricter memory sharing at extra VRAM cost and can stay off for this clear.

For optional No-RT or Legacy mode, name the separate copy of the stock legacy executable `bin\legacy\larp-loren-legacy.exe`. This prebuilt fallback keeps its own `cache\legacy` and lacks the changes in the standard runtime.

## Series S at 30 rendered FPS

For a 60 FPS display target on a supported RTX 40 or newer GPU, choose the Standard runtime, install DLSS and DLSS frame generation, set frame generation to **2x** with **DLSS**, then click **Series S 30 → 60** on the Play tab. This uses stock Series S scene settings even if normal Play uses the 6 GB tune. Each rendered frame gets one intermediate frame. A sustained 60 FPS needs 30 rendered FPS. At 18 rendered FPS, expect roughly 36 displayed FPS.

With frame generation off or without that DLSS 2x configuration, the button reads **Series S 30 FPS** and launches without generation. Normal **Play** uses your saved configuration. All three paths use the same Loren saves and caches.

For a direct launch, double-click **Play-Series-S-30.cmd** next to **AmerLoren.exe**. This uses fullscreen and skips the intro. Leave its console window open while playing. It writes a separate `logs\series-s-*.log`. Run `Play-Series-S-30.cmd --check` to print the settings without starting the game. A correct launch shows `LARP_SERIES_S_30=1`, `LARP_RESOLUTION=1920x1080` and `LARP_FRAME_GENERATION=off`. Selecting Series S as the console under normal Play alone does not activate these overrides.

## Normal Play and F10

Use **AmerLoren.exe → Play** to keep your own upscaler, render scale and frame generation. For stock Series S graphics choose Standard with ray tracing, Series S, both VRAM tuning switches off, anisotropic filtering at 0 (game default) and default engine quality settings. The 6 GB switch changes scene detail even when Series S is selected.

On 12-thread Intel systems, normal **Play** with the above configuration at 1920×1080, 30 FPS, DLSS and DLSS 2x uses six workers to translate graphics command lists. **Series S 30 → 60** uses the same scheduling. Windows can schedule the game and workers across all 12 logical processors. Actual utilization varies with the workload. The HUD stays at 1080p on eligible low-memory GPUs. Other normal Play configurations retain adaptive command list scheduling.

The translation workers run at the priority of the game's own job threads. At the normal priority they queued behind those threads for about half their working time. In one session that alternated both priorities every 30 seconds, raising them cut the wait for command lists from 15.4 to 3.0 ms per frame and the 95th percentile between presents from about 72 to 58 ms. Median native FPS did not rise. `LARP_LIST_PRIORITY=normal` restores the old priority when the runtime is started without the launcher.

This configuration sets `LARP_FG_FENCE_CAP=adaptive`. Initially each game update waits for the latest GPU frame. After two consecutive one-second intervals with repeated waits, FPS below target and enough GPU and memory headroom, the game can start one update earlier. This may increase input latency by up to one frame. The tighter limit returns under pressure, after a history reset or long pause, or when the render rate holds near 30 FPS. Resource fences remain active at both limits.

Press **F10** even in Xbox mode, or hold **View + Menu** on the controller. Use **Upscaling** for the upscaler and render scale, and **Frames** for frame generation and Reflex. Some options apply on the next frame reset or restart. With the launcher minimized or left open, the in-game restart command goes through the launcher. If the launcher closes on launch, exit and reopen it to apply startup changes. Shared F10 edits are merged into the launcher when play ends or the launcher next opens. Both launcher buttons allow edits. Use Play to retain custom values on the next launch. The Series S button reapplies its preset each time. Direct scripts use fixed profiles.

**F12** in the game starts a speed test that finds which graphics settings cost frame rate on your computer. Save first, stand still in a busy street and leave the controls alone for about six and a half minutes. Every five seconds the test puts a different half of 31 settings (shadows, ray tracing, trees, grass, water, small objects and others) at a cheaper value and times the rendered frames, so the picture changes as it runs. It then compares your own settings with the ones that gained clearly more than the noise. If those are faster they stay on until you close the game, and **F12** switches between them and your own. **F12** during the test, or opening F10, stops it and puts your settings back. Nothing is saved to `settings.ini`. The `speed test` lines in the log hold the result of every step.

**Settings → Display & Upscaling → Recording Threads** chooses how many of the game's threads record graphics commands from the next normal Play launch in Standard mode. **8** is the default and matches earlier builds. **5** is the game's own count, sets `LARP_SUBRENDER_WORKERS=5` and leaves the game's async compute on, which the eight-thread patch turns off. The effect on FPS is unmeasured. Compare the same route with each value and return to 8 if 5 is slower or shows glitches. With 8, `logs\play.log` contains `recording threads: 8` and `async compute off`. With 5 that line is absent. Use the launcher and runtime from the same build so that changing the value keeps the pipeline index.

**Settings → Display & Upscaling → Detailed GPU Timing** is for measuring only and is off by default. When on, normal Play in Standard mode sets `LARP_CARD_TIMES=1`. The log then lists the heaviest GPU passes per frame about every five seconds instead of the sparse samples. The timing itself lowers FPS, so do not compare FPS from such a run, and turn it off afterwards. Changing it keeps the pipeline index.

## Controller input

Select **Button Prompts → Xbox** in **AmerLoren.exe** for controller-only play. Loren ignores keyboard and mouse gameplay input from startup, including when the pad is idle or disconnected. The Windows pointer stays hidden over the active game area, including the map. Windows shortcuts still work. Select **Auto** and relaunch for mixed input. Both direct shortcuts read the saved launcher choice and default to Xbox if it is missing.

* The preset requests a 30 FPS render cap. The 2x option uses the launcher's Reflex setting. DLSS Performance (0.50 scale, preset M) reconstructs a 1920×1080 output. The internal resolution is lower than the console's usual render scale.
* The title supplies its Series S lighting, shadows, mip bias and draw distances. The preset skips custom engine quality overrides, including the flicker and road adjustments below, for this launch. Regular Play retains them.
* The HUD uses 1080p targets on eligible low-memory GPUs. Texture streaming uses the automatic budget with full texture detail. Recording threads reuse texture lookups. Frame waits adjust their final busy wait to the scheduler's wake-up delay.
* The six-worker configuration disables the extra submission worker and split submissions. Other configurations can compare translating commands on game threads with using separate workers. Shader compiler settings stay unchanged.

Compare the same drive for two minutes after loading. In the launcher's `logs\play.log`, check for `LARP_CORES=free`, `LARP_DEFER_LISTS=1` and `threads=6 requested=6`. The direct script writes to `logs\series-s-cpu-*.log` and uses a different profile.

Compare `fps`, `times between presents` and `card memory` at similar draw counts. `process CPU` measures work across the process in logical cores. The five-second `thread CPU` samples show simulation, render, submit and individual list workers after two readings. Each percentage measures the entire thread. Roles with the same thread ID share the same measurement. `FG fence cap` reports GPU waits even with Reflex off. A 30 FPS cap cannot guarantee that every scene finishes in 33.3 ms.

In the one-second `adaptive FG` lines, `depth=1` waits for the newest checkpoint and `depth=2` allows the next CPU update while the GPU finishes that frame. `advanced` counts updates in the preceding interval that could skip this wait because the older checkpoint had completed. `room=false` means memory headroom was insufficient or unavailable.

On a 12-thread Intel host, standard Series S at 1920×1080 with DLSS, a 30 FPS cap and DLSS 2× uses six rendering workers and adaptive GPU waits. Normal Play also requests six DirectStorage workers and 64 MiB of staging. Check `dstorage: streaming profile started` for the actual worker count and staging size.

With `LARP_THIN_IDEAL=1`, Windows receives a preferred logical processor for each rendering worker on a hybrid CPU. Preferences use separate physical cores, starting with the fastest class. All allowed processors remain available. If the topology is unavailable or uniform, Windows chooses placement without hints.

The six-worker DLSS 2× profile enables `LARP_LOREN_PROFILE=1`. Normal Play writes these measurements to the local log at roughly five-second intervals.

* **Translation placement** counts recording starts sampled on the fastest and other core classes for each worker. These samples do not measure CPU time.
* **Submission waits** wake on list completion. `submit_timeouts` counts 8 ms recovery checks. Compare drain milliseconds per rendered frame at similar draw counts, since fewer wakeups alone do not establish a speedup.

* **Top thread CPU** ranks the twelve busiest threads in the game process. Match IDs to the role line. Each percentage uses one logical processor as 100%. The background sampler needs two readings and excludes new or recycled thread IDs until the next interval.
* **Translation profile** shows commands scanned, chunks, elapsed milliseconds per rendered frame and the longest chunk for each worker. `inline` combines work done outside the translation pool. **Translation waits** shows the number, milliseconds per frame and longest duration of submission drains and sleeps. A drain includes inline work and submission sleeps.
* **Streaming profile** separates allocation refusals and staging blocks from timed events. Each group lists count, total milliseconds, maximum milliseconds and count lasting at least 2 ms. `pager_lock` measures allocator lock acquisition, `backoff` measures waits after repeated refusals, and `discard_wait` measures waits for page release. `queue_full` measures enqueue blocking. `queued`, `read` and `status` measure storage queue latency, source reads and time from submission to status completion. These asynchronous latencies can overlap gameplay and each other. `overdue_reads` counts reads started above the normal priority: once a read has waited 100 ms, four storage workers go one step above normal until waits fall below 34 ms. They stay below the game's job threads and the translation workers.

Compare intervals with similar draw counts. Timing includes preemption, parallel tasks can overlap, and events are counted on completion. Adding the times together would overstate frame cost.

## Chapter 3 performance profile

Run **Play-Chapter-3.cmd** beside the launcher on an i5-12450H and RTX 4050 Laptop GPU. The shortcut uses the existing standard runtime, saves and cache in that folder. It also works in a separate stock AMER 5.2.8.1 installation. The stock runtime does not gain Loren's weather hooks. Use the usual launcher to return to your saved settings.

The profile targets 30 FPS at 1920×1080 borderless output using Series S, DLSS Performance preset M (roughly 960×540 internal), 0.3 sharpening and the 6 GB texture settings. It disables frame generation and Reflex, lets Windows schedule across all cores, and uses four translation workers with adaptive command list scheduling. The GPU can start ready work while the CPU prepares the rest. CPU-heavy scenes can still drop below 30 FPS.

To compare, drive the same route from the same save for two minutes with each launch method. Compare the gameplay samples in `logs\play.log` and the new `logs\chapter3-*.log` at similar draw counts. Look for higher rendered FPS and a lower 95th percentile time between presents. Ignore loading screens and the first cache rebuild. Run `Play-Chapter-3.cmd --check` to inspect the settings without launching.

## Flickering shadows and grainy roads

These two adjustments work with the existing launcher. Each can be changed independently. Compare the same view in daylight after restarting the game, keeping the render scale and frame generation unchanged.

| Symptom | Launcher setting | Trade-off |
| --- | --- | --- |
| Tree or building shadows flash on and off | Settings → Graphics → Global Illumination → **high** | [Some players report less flicker](https://github.com/larpcity/larp/issues/4216). Higher lighting quality can reduce FPS. |
| Fine road patterns sparkle in motion at low render scales | Settings → Engine INI → Texture Mip Bias → **-1** if the game reports **-1.5** | This replaces the original bias. A half-level change can reduce shimmer. Return to **default** for sharper foliage. |

To undo either adjustment, set that control back to its previous value (`default` on a fresh installation). If entire road sections go blurry or disappear, check `logs\play.log` for repeated `streamed memory` refusals. This can indicate pressure on the texture streaming budget. Leave the shader cache intact.

## Building

The [workflow](https://github.com/lorem234/amer/blob/codex/loren-weather-water/.github/workflows/loren.yml) builds the launcher and runtime on Windows runners while the regression tests run on a separate runner. The first successful run fills separate test and release dependency caches. Changing the lockfile, manifests, toolchain or build configuration refreshes those caches. No user data or game files belong in Actions.
