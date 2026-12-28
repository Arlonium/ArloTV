# libmpv

ArloTV charge ces bibliothèques à l'exécution. Pour en utiliser une autre version, remplace le fichier, change `LIB_TAG`
dans `src/mpv.rs`, puis reconstruis.

## Windows

`libmpv-2.dll.zst` est la DLL de [mpv](https://github.com/mpv-player/mpv), compressée avec zstd et non modifiée.

- Construction : [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-26-b7b815eabe), variante **LGPL** `mpv-dev-lgpl-x86_64-20261226-git-b7b815eabe.7z`
- Sources : mpv, commit [`b7b815eabe`](https://github.com/mpv-player/mpv/commit/b7b815eabe) ; FFmpeg, commit [`e14354e60`](https://github.com/FFmpeg/FFmpeg/commit/e14354e60)
- Licence : [LGPL 2.1 ou ultérieure](LICENSE.LGPL)

## macOS

`libmpv-arm64.dylib.zst` et `libmpv-x86_64.dylib.zst` sont assemblées par [`libmpv-macos.sh`](libmpv-macos.sh), à partir
des bibliothèques statiques publiées par [MPVKit 1.1.1](https://github.com/mpvkit/MPVKit/releases/tag/1.1.1), non
modifiées. Le script vérifie leur empreinte ; il faut Xcode et zstd.

- Sources : [mpv 0.42.0](https://github.com/mpv-player/mpv/tree/v0.42.0) et [FFmpeg n9.1](https://github.com/FFmpeg/FFmpeg/tree/n9.1), avec les [correctifs et scripts de MPVKit](https://github.com/mpvkit/MPVKit/tree/1.1.1). Le script donne la version et le dépôt de chaque autre bibliothèque.
- Licence : [LGPL 3](LICENSE.LGPL3), qui complète la [GPL 3](LICENSE.GPL3), à cause de GnuTLS et de ses dépendances. Variante LGPL de MPVKit, sans composant GPL.
