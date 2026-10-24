#!/usr/bin/env bash
# Lance un scénario d'interface de Poncelet sous un serveur X virtuel privé (Xvfb).
#
#   tools/ux-run.sh SCENARIO.toml [ARGS…]
#
# ARGS est passé tel quel à `poncelet` (par exemple `--demo`, `--demo-assembly`, un
# chemin de document, `--size 1600x1000`, `--theme dark`, `--lang en`). Sans `--size`,
# la fenêtre fait 1600x1000. Le binaire de publication est construit au besoin.
#
# Variables : CARGO_TARGET_DIR (défaut : ~/.cache/gustave-target/ux-driver),
# PONCELET_BIN (binaire déjà construit : pas de construction), UX_SCREEN (taille de
# l'écran virtuel, défaut 2560x1600x24).
set -euo pipefail

if [[ $# -lt 1 || "$1" == "-h" || "$1" == "--help" ]]; then
  sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
  exit 2
fi
scenario=$1
shift
if [[ ! -f "$scenario" ]]; then
  echo "ux-run: scénario introuvable : $scenario" >&2
  exit 2
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
workspace=$(dirname "$here")
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/.cache/gustave-target/ux-driver}

bin=${PONCELET_BIN:-}
if [[ -z "$bin" ]]; then
  (cd "$workspace" && cargo build --release --quiet -p poncelet-app >&2)
  bin=$CARGO_TARGET_DIR/release/poncelet
fi

command -v Xvfb >/dev/null || {
  echo "ux-run: Xvfb n'est pas installé" >&2
  exit 2
}

# Xvfb choisit lui-même un numéro d'affichage libre et l'écrit sur le descripteur 3
# (-displayfd) : deux scénarios lancés en parallèle ne se disputent pas un affichage.
tmp=$(mktemp -d)
mkfifo "$tmp/display"
Xvfb -displayfd 3 -screen 0 "${UX_SCREEN:-2560x1600x24}" -nolisten tcp \
  3>"$tmp/display" >/dev/null 2>&1 &
xvfb=$!
cleanup() {
  kill "$xvfb" 2>/dev/null || true
  wait "$xvfb" 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT INT TERM
# Le tube reste ouvert tant que le serveur tourne.
exec 4<"$tmp/display"
if ! read -r -t 30 -u 4 number || [[ ! "$number" =~ ^[0-9]+$ ]]; then
  echo "ux-run: Xvfb n'a pas démarré" >&2
  exit 1
fi

size=()
[[ " $* " == *" --size "* ]] || size=(--size 1600x1000)

# Sans WAYLAND_DISPLAY, winit passe par X11 (le serveur virtuel), même depuis une session
# Wayland.
set +e
env -u WAYLAND_DISPLAY DISPLAY=":$number" "$bin" --script "$scenario" "${size[@]}" "$@"
status=$?
set -e
exit "$status"
