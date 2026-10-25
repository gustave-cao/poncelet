#!/usr/bin/env bash
# Documents des scénarios du lot E de la revue doc 19 (perçage et filetage).
#
#   tools/scenarios/lot-e/make-docs.sh PONCELET_CLI DOSSIER
#
# PONCELET_CLI : binaire `poncelet-cli` (cargo build --release -p poncelet-cli).
# Puis, depuis le dossier où les captures doivent être écrites (`out/…`) :
#   tools/ux-run.sh tools/scenarios/lot-e/s1-percage.toml DOSSIER/plaque.gustave
#   tools/ux-run.sh tools/scenarios/lot-e/s2-faces.toml DOSSIER/arbres.gustave
#   tools/ux-run.sh tools/scenarios/lot-e/s3-points.toml DOSSIER/points.gustave
#   tools/ux-run.sh tools/scenarios/lot-e/s4-appariement.toml DOSSIER/appariement.gustave
set -euo pipefail
cli=$1
out=$2
mkdir -p "$out"
cd "$out"
rm -f plaque.gustave points.gustave arbres.gustave appariement.gustave

# R-1201 : plaque percée (perçage à cotes libres).
"$cli" new plaque.gustave >/dev/null
"$cli" run -d plaque.gustave design.plate -p '{"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}' >/dev/null

# R-1202 : plaque et deux points d'esquisse (filetage depuis des points).
"$cli" new points.gustave >/dev/null
"$cli" run -d points.gustave design.plate -p '{"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}' >/dev/null
"$cli" run -d points.gustave design.sketch.create -p '{"name": "Trous", "face": "Plate/end", "body": "Plate"}' >/dev/null
"$cli" run -d points.gustave sketch.draw -p '{"sketch": "Trous", "shape": {"point": {"at": [20, 20]}}}' >/dev/null
"$cli" run -d points.gustave sketch.draw -p '{"sketch": "Trous", "shape": {"point": {"at": [40, 20]}}}' >/dev/null

# R-1203 à R-1205 : deux arbres Ø12 et Ø8 (plusieurs faces, personnalisé, bibliothèque).
"$cli" new arbres.gustave >/dev/null
"$cli" run -d arbres.gustave sketch.create -p '{"name": "A"}' >/dev/null
"$cli" run -d arbres.gustave sketch.add_circle -p '{"sketch": "A", "center": [0, 0], "radius": 6}' >/dev/null
"$cli" run -d arbres.gustave design.extrude -p '{"name": "Gros", "profile": "A", "distance": "25 mm"}' >/dev/null
"$cli" run -d arbres.gustave sketch.create -p '{"name": "B"}' >/dev/null
"$cli" run -d arbres.gustave sketch.add_circle -p '{"sketch": "B", "center": [30, 0], "radius": 4}' >/dev/null
"$cli" run -d arbres.gustave design.extrude -p '{"name": "Petit", "profile": "B", "distance": "25 mm", "operation": "new"}' >/dev/null

# R-1206 : plaque à alésages Ø12 et vis Ø12 (appariement).
"$cli" new appariement.gustave >/dev/null
"$cli" run -d appariement.gustave design.plate -p '{"width": 80, "height": 50, "thickness": "10 mm", "hole_diameter": "12 mm", "hole_margin": "12 mm"}' >/dev/null
"$cli" run -d appariement.gustave sketch.create -p '{"name": "Axe"}' >/dev/null
"$cli" run -d appariement.gustave sketch.add_circle -p '{"sketch": "Axe", "center": [120, 25], "radius": 6}' >/dev/null
"$cli" run -d appariement.gustave design.extrude -p '{"name": "Vis", "profile": "Axe", "distance": "30 mm", "operation": "new"}' >/dev/null
ls -l
