#!/bin/sh
# Installation utilisateur de Poncelet sous Linux (sans sudo) : binaire, entrée de menu
# freedesktop, icônes hicolor et métadonnées AppStream, sous ~/.local par défaut.
#
#   cargo build --release -p poncelet-app      # depuis la racine du dépôt poncelet
#                                              # (ajouter -p poncelet-cli pour la CLI)
#   packaging/linux/install.sh                 # installe dans ~/.local
#   packaging/linux/install.sh --uninstall     # désinstalle
#
# Options :
#   --prefix DIR    préfixe d'installation (défaut : ~/.local)
#   --binary FILE   binaire à installer (défaut : ./poncelet dans une archive publiée,
#                   sinon $CARGO_TARGET_DIR/release/poncelet,
#                   sinon target/release/poncelet à la racine du dépôt)
#   --uninstall     retire tout ce que ce script installe
#   --dry-run       affiche les actions sans rien faire
set -eu

APP_ID=org.gustave.poncelet
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO=$(CDPATH= cd -- "$HERE/../.." && pwd)
PREFIX="${HOME}/.local"
BINARY=""
ACTION=install
DRY=0

usage() {
    sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) [ $# -ge 2 ] || { usage; exit 2; }; PREFIX=$2; shift 2 ;;
        --prefix=*) PREFIX=${1#--prefix=}; shift ;;
        --binary) [ $# -ge 2 ] || { usage; exit 2; }; BINARY=$2; shift 2 ;;
        --binary=*) BINARY=${1#--binary=}; shift ;;
        --uninstall) ACTION=uninstall; shift ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "install.sh: option inconnue : $1" >&2; usage >&2; exit 2 ;;
    esac
done

BIN_DIR="$PREFIX/bin"
APPS_DIR="$PREFIX/share/applications"
ICONS_DIR="$PREFIX/share/icons/hicolor"
META_DIR="$PREFIX/share/metainfo"
SIZES="32x32 64x64 128x128 256x256 512x512"

run() {
    if [ "$DRY" = 1 ]; then
        echo "$*"
    else
        "$@"
    fi
}

refresh_caches() {
    # Facultatif : les environnements de bureau relisent aussi ces dossiers seuls.
    if command -v update-desktop-database >/dev/null 2>&1; then
        run update-desktop-database -q "$APPS_DIR" || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$ICONS_DIR/index.theme" ]; then
        run gtk-update-icon-cache -q -t "$ICONS_DIR" || true
    fi
}

if [ "$ACTION" = uninstall ]; then
    run rm -f "$BIN_DIR/poncelet" "$BIN_DIR/poncelet-cli" \
        "$APPS_DIR/$APP_ID.desktop" \
        "$META_DIR/$APP_ID.metainfo.xml" \
        "$ICONS_DIR/scalable/apps/$APP_ID.svg"
    for s in $SIZES; do
        run rm -f "$ICONS_DIR/$s/apps/$APP_ID.png"
    done
    refresh_caches
    echo "Poncelet désinstallé de $PREFIX."
    exit 0
fi

if [ -z "$BINARY" ]; then
    if [ -x "$REPO/poncelet" ] && [ ! -d "$REPO/crates" ]; then
        # Archive publiée (packaging/dist.sh) : le binaire est à la racine de l'archive.
        BINARY="$REPO/poncelet"
    elif [ -n "${CARGO_TARGET_DIR:-}" ] && [ -x "$CARGO_TARGET_DIR/release/poncelet" ]; then
        BINARY="$CARGO_TARGET_DIR/release/poncelet"
    else
        BINARY="$REPO/target/release/poncelet"
    fi
fi
if [ ! -x "$BINARY" ]; then
    echo "install.sh: binaire introuvable : $BINARY" >&2
    echo "Construire d'abord : cargo build --release -p poncelet-app (ou --binary FICHIER)." >&2
    exit 1
fi

run install -d "$BIN_DIR" "$APPS_DIR" "$META_DIR" "$ICONS_DIR/scalable/apps"
run install -m 755 "$BINARY" "$BIN_DIR/poncelet"
# La ligne de commande, si elle a été construite à côté (-p poncelet-cli).
CLI="$(dirname -- "$BINARY")/poncelet-cli"
if [ -x "$CLI" ]; then
    run install -m 755 "$CLI" "$BIN_DIR/poncelet-cli"
fi
# Chemin absolu du binaire dans l'entrée de menu : ~/.local/bin n'est pas toujours dans
# le PATH de la session graphique.
if [ "$DRY" = 1 ]; then
    echo "sed (Exec=$BIN_DIR/poncelet) $HERE/$APP_ID.desktop > $APPS_DIR/$APP_ID.desktop"
else
    sed -e "s|^Exec=poncelet|Exec=$BIN_DIR/poncelet|" -e "s|^TryExec=poncelet|TryExec=$BIN_DIR/poncelet|" \
        "$HERE/$APP_ID.desktop" > "$APPS_DIR/$APP_ID.desktop"
    chmod 644 "$APPS_DIR/$APP_ID.desktop"
fi
run install -m 644 "$HERE/$APP_ID.metainfo.xml" "$META_DIR/$APP_ID.metainfo.xml"
run install -m 644 "$HERE/icons/hicolor/scalable/apps/$APP_ID.svg" "$ICONS_DIR/scalable/apps/$APP_ID.svg"
for s in $SIZES; do
    run install -d "$ICONS_DIR/$s/apps"
    run install -m 644 "$HERE/icons/hicolor/$s/apps/$APP_ID.png" "$ICONS_DIR/$s/apps/$APP_ID.png"
done
refresh_caches

echo "Poncelet installé dans $PREFIX (binaire : $BIN_DIR/poncelet)."
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Note : $BIN_DIR n'est pas dans PATH ; l'ajouter pour lancer « poncelet » depuis un terminal." ;;
esac
