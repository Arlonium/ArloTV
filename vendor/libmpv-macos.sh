#!/bin/bash
# Refabrique libmpv-arm64.dylib.zst et libmpv-x86_64.dylib.zst.
#
# mpv ne publie pas de libmpv pour macOS. MPVKit en publie les morceaux, en bibliothèques statiques :
# ce script les télécharge, vérifie leur empreinte (celles de son Package.swift) et les assemble en
# une seule dylib par processeur, qui ne dépend que de macOS. Il faut Xcode et zstd.
set -euo pipefail

MPVKIT=1.1.1
MIN_MACOS=12.0
LIBRARIES="
gnutls-build 3.8.11 gmp ad33c7a08f4cdcb9924c8f0e6d9a054dad33d7794b97667bf8b6fb2b236ae585
gnutls-build 3.8.11 gnutls 3dbec5809339189bf9679e218c6cff387ebf8fb72745927835afc2678f5c9f4d
gnutls-build 3.8.11 hogweed 25727c9fa67287fa0a4f4722f88bb8be669b23cd7e837e2d00870eb8a25d3f27
gnutls-build 3.8.11 nettle 0fdf3ebf8bd7b8bc8eee837cf27261cb4c52ae520b6576a2f468656aa1691e02
lcms2-build 2.17.0 lcms2 dc0dce0606f6ab6841a8ec5a6bd4448e2f3ef00661a050460f806c9393dc6982
libass-build 0.17.5 Libass 3f4c576d2818ceb4544aa2a20e1f55846511c5e706fd19adc3ea9fd842270498
libass-build 0.17.5 Libfreetype 496ca62488530e14b1e4624d20ee2b237c0bd675cd70c19da578a5768302d02d
libass-build 0.17.5 Libfribidi bc15e097b892f2f90424e4a27ba287070cc2f98a74a4da10e6d2481d15cf5ff9
libass-build 0.17.5 Libharfbuzz aa8e0b9ca0387dac74e3e93c86e34d11982bb013b28022d0e6966a8427a35b2e
libass-build 0.17.5 Libunibreak 940d9833cf4477d0a260d9f2b4066125bc0ff7bbc111ac3c90e774765b77a559
libbluray-build 1.4.0 Libbluray bc037d34e2b0b5ab7f202fb371f5fb298136cc66fdf406c2172185d06f53f18d
libdav1d-build 1.5.3 Libdav1d d1a32ae6a1f0193e9f05c44c9176844af7f6d2a58cb33843f6f1b8dfd9224083
libdovi-build 3.3.2 Libdovi e693e239808350868e79c5448ef9f02e2716bc822dd8632a41a368a1eae5ca7d
libluajit-build 2.1.0-fix Libluajit 3a171ef1627fb88260893dc452f989bd93dd8510814771ba3aff7753470d3f3e
libplacebo-build 7.387.0 Libplacebo 91ac15e77a4c26e69234c0f5e6c727a900c157fdcb62504eb8ec2f800dde627f
libshaderc-build 2025.5.0 Libshaderc_combined 758047b615708575b580eb960a2d083f760a29dc462d6eaa360416c946ce433b
libuavs3d-build 1.2.1-fix Libuavs3d bd5256081486d16c51c868d755bf70266c424b54c895269580de44ec6707f789
libuchardet-build 0.0.8 Libuchardet ea4f548a230a755e059144657cc9e2ff563c1cdeae03974c38f8b6e1a40303fb
moltenvk-build 1.4.2 MoltenVK aee189c54ad7c62bf734a3dc51eb4cfad5685d1d63b0ec519ecd1b437c332418
MPVKit $MPVKIT Libavcodec e597b100ea857e45dacad62672009a6370b0964ce1c39d0af79863708934b985
MPVKit $MPVKIT Libavdevice dacf84b1f6f7254ed73913b7d5db6f4ee6bfae3a8f6b0c49480cd76db47749eb
MPVKit $MPVKIT Libavfilter aebc37aa113344c4f153614e6f54ca605343b936f56dde4caaa4179be21a5091
MPVKit $MPVKIT Libavformat 1cfb7753d4b22a6e16ad25e575a3ad1d6c8198bd853d5b91e41e356bd35551f9
MPVKit $MPVKIT Libavutil 116a9a04bd6b5ff806bf81bfbf9522d9574a22fe734f79b9091afc1ae3c41e36
MPVKit $MPVKIT Libmpv 260b538f948e077afc1516b44ae3a4849651ceb4ee501392c54108b748398305
MPVKit $MPVKIT Libswresample 5bce241b231e006c31abb3023082b7b7474f8201bb126dfa93fc929ddf3aaef4
MPVKit $MPVKIT Libswscale d81d4604a1020d4748e348d5316b4ab94efa04dced90a20fdd82a31ec99cd197
"

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

names=()
downloads=()
while read -r repo version name sha256; do
    [ -n "$repo" ] || continue
    names+=("$name")
    downloads+=(-o "$name.zip" "https://github.com/mpvkit/$repo/releases/download/$version/$name.xcframework.zip")
    echo "$sha256  $name.zip" >> sha256.txt
done <<< "$LIBRARIES"
curl -sSfL --parallel "${downloads[@]}"
shasum -a 256 -c sha256.txt

archives=()
for name in "${names[@]}"; do
    unzip -q "$name.zip" "*/macos-*" -d "$name"
    archives+=("$(find "$work/$name" -type f \( -name "$name" -o -name '*.a' \) | head -1)")
    [ "$name" != Libmpv ] || mpv=${archives[${#archives[@]}-1]}
done

# Seule l'API publique de mpv sort de la dylib ; le code qu'elle n'atteint pas est retiré.
nm -arch arm64 -gU "$mpv" 2>/dev/null | awk '$2 == "T" && $3 ~ /^_mpv_/ { print $3 }' | sort -u > exports.txt

flags=(-Wl,-dead_strip -Wl,-x -Wl,-S -Wl,-exported_symbols_list,exports.txt -install_name @rpath/libmpv.2.dylib)
while read -r symbol; do flags+=("-Wl,-u,$symbol"); done < exports.txt
for framework in AVFoundation AudioToolbox Cocoa CoreAudio CoreMedia CoreVideo IOKit IOSurface MediaPlayer Metal \
    OpenGL QuartzCore Security UniformTypeIdentifiers VideoToolbox; do
    flags+=(-framework "$framework")
done
for library in bz2 c++ expat iconv resolv xml2 z; do flags+=("-l$library"); done
flags+=("-L$(dirname "$(dirname "$(xcrun -f swiftc)")")/lib/swift/macosx" "-L$(xcrun --show-sdk-path)/usr/lib/swift")

build() {
    clang -dynamiclib -arch "$1" "-mmacosx-version-min=$MIN_MACOS" -o "libmpv-$1.dylib" "${archives[@]}" "${flags[@]}" -w
    chmod 644 "libmpv-$1.dylib"
    zstd -19 -T0 -q -f "libmpv-$1.dylib" -o "$here/libmpv-$1.dylib.zst"
}
build arm64 & arm64=$!
build x86_64 & x86_64=$!
wait "$arm64"
wait "$x86_64"
ls -l "$here"/*.dylib.zst
