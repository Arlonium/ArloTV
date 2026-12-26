# libmpv

`libmpv-2.dll.zst` est la DLL de [mpv](https://github.com/mpv-player/mpv), compressée avec zstd et non modifiée.

- Construction : [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-26-b7b815eabe), variante **LGPL** `mpv-dev-lgpl-x86_64-20261226-git-b7b815eabe.7z`
- Sources : mpv, commit [`b7b815eabe`](https://github.com/mpv-player/mpv/commit/b7b815eabe) ; FFmpeg, commit [`e14354e60`](https://github.com/FFmpeg/FFmpeg/commit/e14354e60)
- Licence : [LGPL 2.1 ou ultérieure](LICENSE.LGPL)

ArloTV charge la DLL à l'exécution. Pour utiliser une autre version, remplace ce fichier, change `DLL_TAG` dans
`src/mpv.rs`, puis reconstruis.
