#!/usr/bin/env bash
# Assemble les paquets publiés de Poncelet à partir de binaires déjà construits
# (`cargo build --release -p poncelet-app -p poncelet-cli [--target …]`). Utilisé par
# .github/workflows/release.yml ; se lance aussi à la main depuis la racine du dépôt.
#
#   packaging/dist.sh linux   --bin-dir DIR --out DIR [--arch x86_64] [--appimage]
#   packaging/dist.sh windows --bin-dir DIR --out DIR [--arch x86_64]
#   packaging/dist.sh macos   --bin-dir DIR --out DIR --arch aarch64|x86_64
#
# Options :
#   --bin-dir DIR   dossier des binaires (p. ex. target/x86_64-pc-windows-msvc/release)
#   --out DIR       dossier de sortie (créé ; les paquets y sont écrits)
#   --arch ARCH     architecture affichée dans le nom des paquets (défaut : x86_64)
#   --version V     version (défaut : `version` de [workspace.package] de Cargo.toml)
#   --appimage      linux : construit aussi une AppImage ; appimagetool est pris dans
#                   $APPIMAGETOOL ou le PATH
#
# Paquets produits (V = version) :
#   linux   poncelet-V-linux-ARCH.tar.gz (binaires, LICENSE, NOTICE, README, CHANGELOG et
#           packaging/linux avec install.sh), Poncelet-V-ARCH.AppImage
#   windows poncelet-V-windows-ARCH.zip (poncelet.exe, poncelet-cli.exe, documents)
#   macos   poncelet-V-macos-ARCH.zip (Poncelet.app non signée, documents)
#
# Le script n'écrit que sous --out ; compatible avec le bash 3.2 de macOS et Git Bash.
set -euo pipefail

usage() {
    sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
}

[ $# -ge 1 ] || { usage >&2; exit 2; }
KIND=$1
shift
case "$KIND" in
    linux|windows|macos) ;;
    -h|--help) usage; exit 0 ;;
    *) echo "dist.sh: plateforme inconnue : $KIND" >&2; usage >&2; exit 2 ;;
esac

BIN_DIR=""
OUT=""
ARCH=x86_64
VERSION=""
APPIMAGE=0
while [ $# -gt 0 ]; do
    case "$1" in
        --bin-dir) BIN_DIR=$2; shift 2 ;;
        --out) OUT=$2; shift 2 ;;
        --arch) ARCH=$2; shift 2 ;;
        --version) VERSION=$2; shift 2 ;;
        --appimage) APPIMAGE=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "dist.sh: option inconnue : $1" >&2; usage >&2; exit 2 ;;
    esac
done
[ -n "$BIN_DIR" ] && [ -n "$OUT" ] || { usage >&2; exit 2; }

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ -z "$VERSION" ]; then
    VERSION=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$ROOT/Cargo.toml" | head -n 1)
fi
[ -n "$VERSION" ] || { echo "dist.sh: version introuvable dans Cargo.toml" >&2; exit 1; }
# Partie numérique (0.1.0 pour 0.1.0-alpha.1) : seule acceptée par Info.plist.
SHORT_VERSION=${VERSION%%-*}

mkdir -p "$OUT"
OUT=$(CDPATH= cd -- "$OUT" && pwd)

EXE=""
[ "$KIND" = windows ] && EXE=.exe
for b in poncelet poncelet-cli; do
    [ -f "$BIN_DIR/$b$EXE" ] || { echo "dist.sh: binaire absent : $BIN_DIR/$b$EXE" >&2; exit 1; }
done

# Archive zip de $OUT/$1 (dossier) en $OUT/$1.zip, avec l'outil disponible.
make_zip() {
    rm -f "$OUT/$1.zip"
    if [ "$(uname -s)" = Darwin ] && command -v ditto >/dev/null 2>&1; then
        (cd "$OUT" && ditto -c -k --keepParent "$1" "$1.zip")
    elif command -v zip >/dev/null 2>&1; then
        (cd "$OUT" && zip -qry "$1.zip" "$1")
    elif command -v 7z >/dev/null 2>&1; then
        (cd "$OUT" && 7z a -tzip -bd "$1.zip" "$1" >/dev/null)
    else
        py=python3
        command -v "$py" >/dev/null 2>&1 || py=python
        (cd "$OUT" && "$py" -m zipfile -c "$1.zip" "$1")
    fi
    echo "$OUT/$1.zip"
}

copy_docs() {
    cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROOT/README.md" "$ROOT/CHANGELOG.md" "$1/"
}

# Dossier de travail neuf pour un paquet.
fresh() {
    rm -rf "$OUT/$1"
    mkdir -p "$OUT/$1"
}

build_appimage() {
    local tool=${APPIMAGETOOL:-appimagetool}
    command -v "$tool" >/dev/null 2>&1 || [ -x "$tool" ] || {
        echo "dist.sh: appimagetool introuvable (\$APPIMAGETOOL ou PATH)" >&2
        return 1
    }
    local id=org.gustave.poncelet
    local dir=Poncelet.AppDir
    local appdir="$OUT/$dir"
    rm -rf "$appdir"
    mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/metainfo"
    cp "$BIN_DIR/poncelet" "$BIN_DIR/poncelet-cli" "$appdir/usr/bin/"
    cp "$ROOT/packaging/linux/$id.desktop" "$appdir/usr/share/applications/"
    cp "$ROOT/packaging/linux/$id.desktop" "$appdir/"
    cp "$ROOT/packaging/linux/$id.metainfo.xml" "$appdir/usr/share/metainfo/"
    cp -R "$ROOT/packaging/linux/icons" "$appdir/usr/share/"
    cp "$ROOT/packaging/linux/icons/hicolor/256x256/apps/$id.png" "$appdir/$id.png"
    cp "$appdir/$id.png" "$appdir/.DirIcon"
    # Licence et avis (Apache-2.0, section 4) dans l'image aussi.
    mkdir -p "$appdir/usr/share/doc/poncelet"
    cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$appdir/usr/share/doc/poncelet/"
    cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
# Point d'entrée de l'AppImage de Poncelet.
HERE=$(dirname -- "$(readlink -f -- "$0")")
exec "$HERE/usr/bin/poncelet" "$@"
APPRUN
    chmod 755 "$appdir/AppRun"
    local image="$OUT/Poncelet-$VERSION-$ARCH.AppImage"
    rm -f "$image"
    # Sans FUSE (conteneurs, CI) : appimagetool s'extrait et s'exécute.
    ARCH=$ARCH APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$appdir" "$image" >&2
    rm -rf "$appdir"
    echo "$image"
}

case "$KIND" in
    linux)
        name="poncelet-$VERSION-linux-$ARCH"
        fresh "$name"
        cp "$BIN_DIR/poncelet" "$BIN_DIR/poncelet-cli" "$OUT/$name/"
        chmod 755 "$OUT/$name/poncelet" "$OUT/$name/poncelet-cli"
        copy_docs "$OUT/$name"
        mkdir -p "$OUT/$name/packaging"
        cp -R "$ROOT/packaging/linux" "$OUT/$name/packaging/"
        (cd "$OUT" && tar -czf "$name.tar.gz" "$name")
        rm -rf "${OUT:?}/$name"
        echo "$OUT/$name.tar.gz"
        if [ "$APPIMAGE" = 1 ]; then
            build_appimage
        fi
        ;;
    windows)
        name="poncelet-$VERSION-windows-$ARCH"
        fresh "$name"
        cp "$BIN_DIR/poncelet.exe" "$BIN_DIR/poncelet-cli.exe" "$OUT/$name/"
        copy_docs "$OUT/$name"
        make_zip "$name"
        rm -rf "${OUT:?}/$name"
        ;;
    macos)
        name="poncelet-$VERSION-macos-$ARCH"
        fresh "$name"
        app="$OUT/$name/Poncelet.app/Contents"
        mkdir -p "$app/MacOS" "$app/Resources"
        cp "$BIN_DIR/poncelet" "$BIN_DIR/poncelet-cli" "$app/MacOS/"
        chmod 755 "$app/MacOS/poncelet" "$app/MacOS/poncelet-cli"
        sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" \
            "$ROOT/packaging/macos/Info.plist" > "$app/Info.plist"
        printf 'APPL????' > "$app/PkgInfo"
        icons="$ROOT/packaging/linux/icons/hicolor"
        if command -v iconutil >/dev/null 2>&1 && command -v sips >/dev/null 2>&1; then
            set_dir="$OUT/poncelet.iconset"
            rm -rf "$set_dir"
            mkdir -p "$set_dir"
            for s in 16 32 64 128 256 512; do
                sips -z "$s" "$s" "$icons/512x512/apps/org.gustave.poncelet.png" \
                    --out "$set_dir/icon_${s}x${s}.png" >/dev/null
            done
            cp "$set_dir/icon_32x32.png" "$set_dir/icon_16x16@2x.png"
            cp "$set_dir/icon_64x64.png" "$set_dir/icon_32x32@2x.png"
            cp "$set_dir/icon_256x256.png" "$set_dir/icon_128x128@2x.png"
            cp "$set_dir/icon_512x512.png" "$set_dir/icon_256x256@2x.png"
            rm -f "$set_dir/icon_64x64.png"
            iconutil -c icns "$set_dir" -o "$app/Resources/poncelet.icns"
            rm -rf "$set_dir"
        else
            echo "dist.sh: iconutil / sips absents (hors macOS) : Poncelet.app sans icône" >&2
        fi
        # Signature ad hoc (pas une signature de développeur) : sans elle, un binaire
        # arm64 modifié ne se lance pas ; Gatekeeper avertit quand même au premier
        # lancement (application non signée, voir les notes de version).
        if command -v codesign >/dev/null 2>&1; then
            codesign --force --sign - "$app/MacOS/poncelet-cli"
            codesign --force --sign - "$OUT/$name/Poncelet.app"
        fi
        copy_docs "$OUT/$name"
        make_zip "$name"
        rm -rf "${OUT:?}/$name"
        ;;
esac
