#!/usr/bin/env bash
# Notes d'une version publiée, tirées de CHANGELOG.md (utilisé par
# .github/workflows/release.yml) :
#
#   tools/release-notes.sh 0.1.0-alpha.1 [CHANGELOG.md] > notes.md
#
# Reprend la section « ## [VERSION] » jusqu'au commentaire « <!-- fin des notes de
# version --> » ou, à défaut, jusqu'à la section suivante, puis ajoute le lien vers le
# journal complet et la vérification des sommes SHA-256. Échoue si la section manque.
set -euo pipefail

[ $# -ge 1 ] || { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }
VERSION=$1
CHANGELOG=${2:-$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)/CHANGELOG.md}

body=$(awk -v v="$VERSION" '
    BEGIN { head = "## [" v "]" }
    !on && index($0, head) == 1 { on = 1; next }
    on && /^<!-- fin des notes de version -->/ { exit }
    on && /^## \[/ { exit }
    on { print }
' "$CHANGELOG")

if [ -z "$(printf '%s' "$body" | tr -d '[:space:]')" ]; then
    echo "release-notes.sh: section [$VERSION] absente ou vide dans $CHANGELOG" >&2
    exit 1
fi

printf '%s\n' "$body" | sed -e '/./,$!d'
cat <<EOF

---

Journal complet : [\`CHANGELOG.md\`](https://github.com/gustave-cao/poncelet/blob/v$VERSION/CHANGELOG.md).
Vérifier les fichiers téléchargés : \`sha256sum -c SHA256SUMS.txt --ignore-missing\`
(macOS : \`shasum -a 256 -c SHA256SUMS.txt --ignore-missing\`).
EOF
