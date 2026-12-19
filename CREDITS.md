# Credits

AMER is built on top of the work of upstream developers and community contributors. Full credit goes to the projects and authors below.

## Upstream

- **[sov87/larp-weather-fix](https://github.com/sov87/larp-weather-fix/tree/4a675df68a4da2dc4c6a98cba80c49621bb29b68/rust)** (GPL-3.0-or-later). Native weather module, hook definitions and tests.
- **[larp-more-better v0.6.3](https://github.com/larp-more-better/larp-more-better/blob/v0.6.3/apps/larp/src/weather.rs)**. Scripted weather protection, season synchronization, weather hook rollback and regression tests.
- **[larpcity/larp #6271](https://github.com/larpcity/larp/pull/6271)** (GPL-3.0-or-later). Adapted the pooled render target clear, barrier batching and regression tests for AMER's tiled renderer.

- **[larpcity/larp](https://github.com/larpcity/larp)** (GNU GPL v3.0)
  Core runtime, DirectX 12 backend, and shader translator. Original commit authorship is preserved in Git history.

## Community Projects

- **[skuza-oss/vodka](https://github.com/skuza-oss/vodka)** (GNU GPL v3.0) — Runtime optimizations, shader fixes, and launcher UX inspiration.
- **[flirsys/larp-fox](https://github.com/flirsys/larp-fox)** (GNU GPL v3.0) — Shader optimizations.
- **[CheatoOfficial/pascalvodka](https://github.com/CheatoOfficial/pascalvodka)**, **[cicicitroen/pascal-gtx10](https://github.com/cicicitroen/pascal-gtx10)**, **[DanShag/deVIant](https://github.com/DanShag/deVIant)**, **[paulotoddy234-coder/larp-pascal-gtx1050ti](https://github.com/paulotoddy234-coder/larp-pascal-gtx1050ti)**, and **[cgz12345/larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch)** (GNU GPL v3.0) — No-RT and legacy GTX GPU compatibility work (including contributors `beloooo` and `avatarmanz`).
- **meshemu** — Mesh-shader compatibility layer by **JamieTheAnything** and **JimmyMcThiccus** (GNU GPL v3.0), bundling Microsoft DirectX Shader Compiler (`dxcompiler.dll`, LLVM/MIT/Microsoft licenses included alongside the binary).

## Third-Party Libraries

- **SDL3** (`SDL3.dll`) — zlib License (https://libsdl.org/)
- **DirectX 12 Agility SDK** (`D3D12Core.dll`) — Microsoft Corporation
- **NVIDIA DLSS / AMD FSR / Intel XeSS** — Proprietary vendor libraries owned by NVIDIA, AMD, and Intel; downloaded on demand by the launcher with SHA-256 verification and not redistributed in release archives.
- **[dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker)** (MIT License) — Optional Multi-Frame Generation unlocker; downloaded on demand with SHA-256 verification and not redistributed in release archives.

### Loren performance work

- [VCRR v0.4.0](https://github.com/sh4rron/vcrr/tree/v0.4.0) contributed the bounded texture layout cache and tests, adapted here for Loren's mip handling.
- [Bandaid 0.0.3](https://github.com/dasidk/bandaid/tree/0.0.3) and [LMB v0.7.0 experimental](https://github.com/larp-more-better/larp-more-better/tree/v0.7.0-experimental) informed the per-device Direct3D background control and shader optimization work.

If any attribution was missed, please open an issue on [MorizBrasco/amer](https://github.com/MorizBrasco/amer) and it will be added right away.
