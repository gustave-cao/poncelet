<img src="assets/logo.svg" width="88" align="right" alt="Logo Poncelet">

# poncelet

Poncelet, l'application de modélisation 3D paramétrique de la suite Gustave : pièces et
assemblages simples (aujourd'hui), mises en plan (plus tard). Ce dépôt contient le **cœur sans
interface**, la **ligne de commande** et l'**application de bureau** `poncelet` (crate
`poncelet-app`, construite sur le shell commun et le viewport 3D de `gustave-ui`, voir
« Lancer Poncelet »).

- Licence : Apache-2.0
- Copyright 2026 Gustave contributors — Apache-2.0 (`LICENSE`, `NOTICE`)
- Spécification : `docs/04-APPLICATIONS.md` (Poncelet), `docs/01-ARCHITECTURE.md` §2–§4,
  `docs/12-IA.md`, `docs/13-FONCTIONNALITES-DIFFERENCIANTES.md` §1.2 du dépôt méta.
- Version : **0.1.1**, deuxième publication publique, toujours en **alpha** : pour
  essayer et faire des retours, pas pour la production (format de fichier encore
  susceptible de changer, tables relues par le mainteneur mais pas validées
  physiquement). Nouveautés de la 0.1.1 : pilotage par une IA (MCP), bijouterie, ruban à
  onglets. Détail et limites connues dans [`CHANGELOG.md`](CHANGELOG.md) ; binaires
  Linux, Windows et macOS (non signés) dans les
  [versions publiées](https://github.com/gustave-cao/poncelet/releases).
- Statut : pièces paramétriques (esquisses contraintes avec diagnostic des degrés de
  liberté et suggestions de contraintes, extrusion, révolution, booléens, congés et
  chanfreins, coque, perçages ISO, filetages normalisés, répétitions, géométrie de
  construction, état « à réparer » et reconnexion, paramètres, matériaux, propriétés de
  masse, exports maillés et STEP, import STEP et maillages, profileur de reconstruction)
  et assemblages simples (occurrences de pièces `.gustave`, liaisons, degrés de liberté,
  interférences).

## Installer / construire

**Binaires** (version alpha, non signés) : page
[Releases](https://github.com/gustave-cao/poncelet/releases) — archive Linux x86_64
(`.tar.gz`, avec `packaging/linux/install.sh`) et AppImage, archive Windows x86_64
(`.zip`, lancer `poncelet.exe`), application macOS Apple Silicon ou Intel (`.zip`
contenant `Poncelet.app` ; premier lancement par clic droit, « Ouvrir », l'application
n'étant pas signée). Vérifier les fichiers avec `SHA256SUMS.txt`
(`sha256sum -c SHA256SUMS.txt --ignore-missing`).

**Depuis les sources**, avec Rust ≥ 1.95 (`rust-toolchain.toml`). Dans le dépôt publié,
les crates partagées sont des dépendances Git étiquetées vers les dépôts
`gustave-cao/gustave-core`, `gustave-kernel`, `cuvier` et `gustave-ui`, que Cargo récupère
seul. Dans l'incubateur (dépôt méta), ce sont des chemins vers les dossiers voisins
(`../gustave-core`, `../gustave-kernel`, `../cuvier`, `../gustave-ui`).

**Linux** — dépendances système : `libxkbcommon-x11-0`, `libxcb-xkb1`, `libGL` et, pour le
rendu wgpu, `libegl1` / Vulkan ou Mesa.

```sh
cargo build --release -p poncelet-app -p poncelet-cli   # LTO complète : plusieurs minutes
packaging/linux/install.sh                              # binaires, menu, icônes dans ~/.local
poncelet                                                # ou depuis le menu des applications
packaging/linux/install.sh --uninstall                  # désinstallation
```

`install.sh` n'a pas besoin de droits administrateur : il copie `poncelet` (et
`poncelet-cli` s'il a été construit) dans `~/.local/bin`, l'entrée de menu
`org.gustave.poncelet.desktop` dans `~/.local/share/applications` (chemin absolu du
binaire), les icônes dans `~/.local/share/icons/hicolor` et les métadonnées AppStream
dans `~/.local/share/metainfo`. Options : `--prefix DIR`, `--binary FICHIER` (défaut :
`$CARGO_TARGET_DIR/release/poncelet`, sinon `target/release/poncelet`), `--dry-run`. Les
fichiers installés sont dans [`packaging/linux/`](packaging/linux/).

Windows et macOS : `cargo build --release -p poncelet-app` (binaire `poncelet.exe` ou
`poncelet`) ; la CI les compile à chaque modification, les paquets sont produits par
`.github/workflows/release.yml` (archive `.zip`, application `.app` construite à partir de
[`packaging/macos/`](packaging/macos/)). Pas encore d'installateur ni d'association des
fichiers `.gustave`.

## Piloter Poncelet avec une IA (MCP)

Poncelet se pilote depuis un agent qui parle le Model Context Protocol (Claude Code…) :
l'agent voit les outils générés depuis le registre d'opérations (ADR-0009), plus les
outils de session `documents_list`, `documents_active`, `documents_open`,
`documents_create`, `documents_save`, `documents_close` et `permissions_get`. Chaque
outil d'opération accepte un paramètre `document` (identifiant, nom de fichier ou chemin ;
par défaut le document actif) et `dry_run` (ADR-0043).

![Essai réel : un agent connecté à Poncelet ouvert demande une suppression ; Poncelet attend l'accord de l'utilisateur](docs/captures/poncelet-ia-essai-reel.png)

**Une seule configuration :**

```sh
claude mcp add poncelet -- poncelet-cli mcp connect
# options utiles du mode sans interface (sans Poncelet ouvert) :
claude mcp add poncelet -- poncelet-cli mcp connect --root ~/Pièces --profile write
```

- **Poncelet ouvert** : `mcp connect` se connecte à la fenêtre (socket local, jeton dans
  `$XDG_RUNTIME_DIR/gustave/mcp/`, lisible par vous seul). L'agent travaille sur les
  documents ouverts, en mémoire : chaque opération est un pas d'annulation marqué
  « IA · » dans l'historique, la vue se rafraîchit aussitôt, un document ouvert ou créé
  par l'agent arrive dans un onglet. L'indicateur **« IA connectée »** de la barre de
  titre ouvre le journal des opérations de l'IA. Les autorisations sont celles réglées
  dans Poncelet ; `--profile` est ignoré.
- **Poncelet fermé** : `mcp connect` sert les fichiers sans interface, plusieurs à la
  fois, chaque écriture enregistrée aussitôt (`--no-autosave` pour attendre
  `documents_save`). `--profile read-only|write|trusted` fixe les autorisations (ce qui
  dépasse est refusé : personne ne peut confirmer), `--root DIR` (répétable) les dossiers
  de travail (par défaut le dossier courant), `--doc` un document à ouvrir au départ.
  `--no-fallback` échoue plutôt. `poncelet-cli mcp serve` est le même mode sans
  interface, sans chercher de fenêtre (`--http 127.0.0.1:7420` pour le transport HTTP).
- Un fichier ouvert dans Poncelet et modifié ailleurs (mode sans interface, ligne de
  commande, `git pull`) est **rechargé** s'il n'a pas de changements non enregistrés ;
  sinon Poncelet demande « Recharger (perdre mes changements) / Garder ma version ».

**Autorisations** : Ctrl+K « Autorisations de l'IA… » (ou menu ☰ › Autorisations de
l'IA…). Lecture (toujours permise), écriture, destructions, réseau, processus externes ;
profils Lecture seule, Interactif (défaut : écritures permises, le reste demandé), Tout
permis ; listes d'opérations toujours autorisées et interdites (`design.*` accepté,
l'interdiction l'emporte) ; dossiers de travail (plus, par défaut, les dossiers des
documents ouverts) ; accords « pour cette session », retirables. Ce qui dépasse la
politique ouvre une confirmation : **Autoriser une fois**, **Toujours pour cette
session** ou **Refuser** (Échap refuse). Réglages enregistrés dans les préférences
(`[ai]` de `~/.config/gustave/preferences.toml`). **Le modèle ne peut jamais changer ses
autorisations** : aucun outil ne le permet (il les lit avec `permissions_get`), le dossier
des préférences est hors de sa portée, et seuls l'identifiant de l'opération et son
risque déclaré entrent dans la décision. Les chemins de documents restent dans les
dossiers de travail (`..`, liens qui en sortent, `.git` refusés).

![Indicateur « IA connectée »](docs/captures/poncelet-ia-indicateur.png)
![Autorisations de l'IA](docs/captures/poncelet-ia-autorisations.png)
![Confirmation d'une suppression demandée par l'IA](docs/captures/poncelet-ia-confirmation.png)

## Ce que fait Poncelet

- **Pièces paramétriques** : esquisses contraintes, extrusion, révolution, balayage,
  lissage, booléens, congés et chanfreins, coque, perçages et filetages normalisés,
  répétitions, géométrie de construction, paramètres et expressions, matériaux et
  propriétés de masse, état « à réparer » et reconnexion.
- **Assemblages simples** : occurrences de pièces `.gustave`, liaisons, vissage,
  degrés de liberté, interférences, nomenclature.
- **Bijouterie** (nouveau en 0.1.1, voir « Bijouterie » plus bas) : pierres taillées
  paramétriques (17 tailles), estimation avant achat (dimensions, carats, tailles
  calibrées), ajustement à une vraie pierre (mesures, photo), sertis (griffes, clos,
  demi-clos, rail, tension, grains, pavé et rangs), bagues (tour de doigt, épaulements,
  cathédrale), changement de taille, contrôle avant la fonte, export STL pour la fonte,
  récapitulatif (poids de métal, cire, résine).
- **Ruban à onglets** : Solide, Bijouterie, Inspecter et Outils dans une pièce,
  Assemblage dans un assemblage, Esquisse pendant une esquisse ; boutons à menu ▾ qui
  regroupent les variantes d'un même geste (Congé ▾ Chanfrein, Extrusion ▾ Enlèvement…)
  et retiennent le dernier choix ; second bandeau de pages sous la Bijouterie (Pierres,
  Sertis, Bagues et apprêts, Fabrication). Raccourcis inchangés, palette Ctrl+K.
- **Pilotage par une IA** (MCP, section ci-dessus) et **ligne de commande** :
  `poncelet-cli` exécute toutes les opérations du registre, comme l'interface.
- Imports et exports : STEP, STL, 3MF, OBJ ; éléments enregistrés réutilisables et
  partageables ; plugins (protocole v0) ; documents en onglets.

![Onglet Bijouterie du ruban : pages Pierres, Sertis, Bagues et apprêts, Fabrication ; bouton à menu « Comparer 1:1 ▾ » ouvert](docs/captures/poncelet-bijouterie-ruban.png)

## Crates

| Crate | Rôle |
|---|---|
| `poncelet-core` | Fonctions `design.extrude` / `design.revolve` sur le document Gustave, congés / chanfreins `design.fillet` / `design.chamfer` (sélections d'arêtes persistantes, état « à réparer »), géométrie de construction (`design.plane` / `design.axis` / `design.point`), coque `design.shell`, perçages normalisés `design.hole`, filetages `design.thread` (tables ISO / UN / G / R / NPT citées, cosmétiques ou modélisés), répétitions `design.pattern` / `design.mirror`, corps importés `design.import`, assemblages simples (`design.component` / `design.occurrence` / `design.mate`, solveur de liaisons, interférences), conversion esquisse → profils, cache de formes, matériaux, opérations `design.*`. |
| `poncelet-cli` | Binaire `poncelet-cli` : la CLI Gustave (`gustave_cli::main_with`, nom affiché `poncelet`) avec les opérations `design.*`. |
| `poncelet-app` | Binaire `poncelet` : application de bureau — vue 3D des corps et des occurrences, arbre de construction avec barre de reprise, fonctions `design.*`, liaisons et glisser d'assemblage, éditeur d'esquisses 2D. |

Dépendances : `gustave-core` (document, API, esquisses, CLI, plugins), `gustave-kernel`
(`kernel-api`, `kernel-mesh`, `kernel-step`) et `cuvier` (`cuvier-gen` sans paquets pour la
visserie, `cuvpkg` pour le partage d'éléments) par chemin + version ; `serde`, `serde_json`, `schemars` —
licences MIT/Apache-2.0, voir `deny.toml`. L'application dépend en plus des crates
d'interface de `gustave-ui` (`gustave-shell`, `gustave-widgets`, `gustave-canvas2d`,
`gustave-sketch-tools`, `gustave-viewport`, `gustave-design-tokens`) dans le sens autorisé
application → `gustave-ui` (doc 09 §4, ADR-0013 « Séparation »), et d'egui/eframe 0.37 :
Rust ≥ 1.95.

## Modèle de document

Une pièce vit dans un document Gustave ordinaire, à côté de ses paramètres
(`core.parameter`) et de ses esquisses (`sketch.sketch`, cotes pilotées par expressions).

| Type d'objet | Propriétés |
|---|---|
| `design.extrude` | `profile` (référence à une esquisse), `distance` (expression de longueur), `symmetric`, `direction` (`normal`/`reverse`), `extent` (`blind` par défaut, `through_all`, `up_to`, `up_to_next`), `up_to` (référence à un plan de construction) ou `up_to_face` (sélection de face persistante), `draft` (angle de dépouille, positif = vers l'intérieur) |
| `design.revolve` | `profile`, `axis` (`X`, `Y`, identifiant d'une ligne de l'esquisse, ex. `E5`, ou référence à un axe de construction), `angle` (expression d'angle, 360 deg par défaut) |
| communes | `plane` (`XY` par défaut, `XZ`, `YZ`, ou référence à un plan de construction), `face` + `support` (esquisse posée sur une face plane : sélection persistante + version du corps qui la porte), `plane_offset`, `operation` (`new`, `join`, `cut`, `intersect`), `target` (référence au corps visé), `material` ou `density`, `contours` (`closed` : garder les contours fermés du profil et ignorer ses courbes ouvertes, posé par `design.remove`) ; sans placement propre, une fonction prend celui de son esquisse |
| `sketch.sketch` (support) | Une esquisse peut porter son propre support : `plane` (+ `plane_offset`) ou `face` + `support` (face plane d'un corps, sélection persistante : l'esquisse suit la face ; face perdue → « à réparer » avec candidats). Sortie `frame` (repère canonique déterministe). Points de l'esquisse nommés `<esquisse>/P<id>` |
| toutes (désactivée) | `disabled_reason` : pourquoi `design.remove` a désactivé la fonction (lu tant qu'elle est supprimée). Une fonction désactivée est **transparente** dans la chaîne de son corps : la suivante s'appuie sur la version précédente |
| `design.fillet` | `target` (référence à la version précédente du corps), `edges` (sélections persistantes, JSON : `{"select": "edge", "id": "Extrude1/end & Extrude1/side[9:12]", "at", "dir", "size"}` ou `{"select": "face", "id": "Extrude1/end", …}` = toutes les arêtes de la face), `radius` (expression de longueur), `tolerance` (écart cordal, 0,01 mm par défaut) |
| `design.chamfer` | `target`, `edges` (comme ci-dessus), `distance` (expression de longueur), `angle` (expression d'angle, facultatif : distance sur `reference_face` + angle depuis cette face), `reference_face` (nom de face) |
| `design.plane` | Plan de construction : `method` = `offset` (`base` `XY`/`XZ`/`YZ` ou `face` + `support`, `distance`, `flip`), `three_points` (`points`), `angle` (`base`, `axis` = arête/axe du plan de base, `angle`). Sorties `frame`, `origin`, `normal` |
| `design.axis` | Axe de construction : `method` = `two_points` (`points`), `edge` (arête rectiligne + `support`), `planes` (intersection de deux plans), `cylinder` (axe d'une face cylindrique facettée). Sorties `origin`, `direction` |
| `design.point` | Point de construction : `x`, `y`, `z` (expressions), `vertex` (sommet persistant + `support`) ou `sketch_point` (`sketch` + `point` : point d'esquisse dans le repère de son support, il suit l'esquisse). Sortie `position` |
| `design.shell` | `target`, `faces` (sélections persistantes des faces ouvertes, éventuellement aucune = coque fermée), `thickness` |
| `design.hole` | `target`, `face` + `support` (face plane de départ), `positions` (JSON, coordonnées dans le repère canonique de la face) ou `sketch` + `sketch_points` (règle `isolated` par défaut, `centers`, `isolated_and_centers`, `all` — points confondus une fois —, ou liste d'identifiants de points ; une esquisse à support propre est projetée sur la face, les perçages suivent l'esquisse), `hole_type` (`simple`, `counterbore`, `countersink`, `tapped`), `size` (`M2`…`M24` ; taraudé : toute désignation de `design.thread` ; `R …`, extérieur, donne un taraudage **Rp** par défaut — `R2`, `BSPT`, `PT` : Rc), `drill_practice` (taraudé : `straight` ou `taper_ream` pour Rc / NPT), `fit` (`close`/`normal`/`loose`, ISO 273), `diameter`, `extent` (`blind`/`through_all`), `depth`, `drill_point` (118° par défaut), `thread_depth`, `tolerance_class`, `hand`, `cbore_diameter`, `cbore_depth`, `csink_diameter`, `csink_angle`. Sorties `frame` (repère de la face d'appui centré sur le premier trou, normale sortante) et `hole_axes` (un axe par trou, dirigé vers la matière) |
| `design.thread` | `target`, `face` (face cylindrique ou conique, sélection persistante), `designation` (`M10x1.25-6g`, `1/4-20 UNC-2A`, `G 1/2 A`, `Rc 1/2`, `1/2-14 NPT`, `PT 1/2`…) ou `standard` + `size` + `pitch` / `tpi`, `tolerance_class`, `hand`, `starts`, `kind` (`auto`/`internal`/`external`), `extent` (`full`, `length` + `length`, `up_to` + `up_to_face`, `taper_useful`), `start_offset`, `runout`, `chamfer`, `representation` (`cosmetic` par défaut / `modeled`), `profile` (`basic`/`mean`/`print`) + `clearance`, `create_taper`, `reverse`. Sorties `threads`, `thread_check`, `face_measure`, `thread_axis`, `gauge_plane` (coniques) |
| `hidden` | Propriété commune aux fonctions, à la géométrie de construction, aux esquisses et aux occurrences d'assemblage : `true` = masqué dans la vue 3D (absente = visible). Un corps est masqué par la première fonction de sa chaîne. Posée par `design.visibility.set`, enregistrée dans le document ; elle n'entre pas dans les clés de cache (masquer ne recalcule rien) |
| `design.pattern` | `target`, `pattern` (`linear` par défaut ou `circular`), `seeds` (fonctions répétées ; vide = tout le corps), `direction` / `count` / `spacing`, `direction2` / `count2` / `spacing2`, `axis` / `angle` (circulaire : tour complet réparti si `angle` est omis) |
| `design.mirror` | `target`, `plane` (`XY`/`XZ`/`YZ` ou plan de construction) ou `face` (face plane), `seeds` (vide = tout le corps) |
| `design.component` | Pièce insérée dans un assemblage, **par référence + copie figée** : `path` (fichier `.gustave` ou dossier `.gustaveproj`, tel que donné), `snapshot` (maillages nommés des corps, matériaux, géométrie de construction, `frame` / `hole_axes` des perçages, `thread_axis` et filetages enregistrés). Relue seulement par `design.component.reload`. Sorties `snapshot_key`, `title`, `bodies`, `datums`, `threads`, `bbox` |
| `design.occurrence` | Une instance placée d'un composant : `component` (référence), `placement` (`{"origin": [x, y, z], "x": [..], "y": [..]}`, repère orthonormé direct), `fixed`, `hidden`. Sorties `transform`, `bbox` (monde), `volume`, `mass`, `fixed` |
| `design.mate` | Liaison entre deux occurrences : `mate` (`fixed`, `revolute`, `slider`, `ball`, `planar`, `coaxial`), `occurrence1` / `occurrence2` (références), `entity1` / `entity2` (sélections persistantes : `{"select": "face", "id": "Plaque/end", …}` ou `{"select": "datum", "id": "Hole1.hole_axes[0]"}`), `offset` (expression), `flip`, `relative` (`fixed`, `slider`). Sorties `geometry1` / `geometry2`, `residual`, `satisfied`, `removes`, `thread_pairing` |
| `design.import` | Corps **non paramétrique** importé d'un STEP : `mesh` (maillage fermé en JSON compact, stocké dans le document : le fichier source n'est plus nécessaire), `source`, `source_format`, `product`, `occurrence` (chemin d'assemblage), `material` ou `density` ; toujours `operation = new` |

**Corps** : une fonction `new` crée un corps (qui porte son nom) ; chaque `join`, `cut`,
`intersect`, congé ou chanfrein produit la version suivante de son corps cible. La version courante d'un
corps est sa *pointe* : la fonction qu'aucune autre ne vise.

**Sorties** de chaque fonction (lisibles dans les expressions, ex. `Extrude1.volume`) :
`volume`, `area`, `mass`, `density`, `material`, `centroid`, `bbox`, `faces`,
`triangles`, `topo_ids`, `valid`, `body`, `operation`, `cached`, `eval_ms` et
`shape_key`. Le solide lui-même reste dans un cache en mémoire (`ShapeCache`, LRU) indexé
par (objet, empreinte des entrées) ; l'empreinte couvre la géométrie résolue de
l'esquisse, les paramètres évalués, le placement, l'opération et l'empreinte de la cible.
Le cache n'est qu'une optimisation : une forme absente est reconstruite à l'identique.

**Placement** : une esquisse n'a pas de plan propre ; c'est la fonction qui la place
(`plane`, `face`, `plane_offset`). Sur un plan quelconque, le repère d'esquisse est
canonique : origine = projection de l'origine du monde sur le plan, axe x = projection de
X (de Y si le plan est presque perpendiculaire à X), y = n × x — identique aux repères de
`XY`, `XZ`, `YZ`, si bien que les solides existants ne changent pas d'un bit. Chaque
fonction publie son repère dans la sortie `frame` ; `poncelet_core::sketch_frame` le
retrouve pour une esquisse. Une face d'appui suit les cotes du corps (sélection
persistante, état « à réparer » si elle disparaît).

**Étendues d'extrusion** : `through_all` traverse la boîte englobante de la cible
(+ 1 mm) ; `up_to_next` lance des rayons depuis les sommets du profil et s'arrête à la
première face rencontrée (la plus lointaine de ces premières faces) ; `up_to` va jusqu'à
un plan de construction parallèle au plan d'esquisse ou jusqu'à une face plane
parallèle ; `draft` décale chaque section vers l'intérieur (onglets aux sommets), et
refuse un angle qui ferait disparaître un côté.

**Perçages** : tables séparées et citées (`hole_std.rs` : passages ISO 273, lamages
DIN 974-1 pour vis ISO 4762, fraisures 90° ISO 15065 / ISO 10642 — valeurs à faire
relire). Un trou taraudé accepte toutes les familles de filetage ci-dessous. Il est percé
à l'avant-trou usuel de la ligne, ou alésé au cône 1:16 avec `drill_practice` =
`taper_ream` pour Rc / NPT. Son filetage est **cosmétique** : c'est un attribut structuré
publié dans la sortie `threads`, qui contient :

- norme, famille, désignation (`M6x1-6H`) ;
- diamètre nominal, pas ou filets au pouce, classe, sens, nombre de filets, longueur ;
- pratique de perçage, limites de la classe ;
- conicité et plan de jauge des filetages coniques ;
- ligne de table (révision, statut) et faces portantes.

**Filetages** (`threads/`, doc 16 phase P1). Familles couvertes :

| Famille | Normes | Classes |
|---|---|---|
| Métrique ISO, pas gros et fins | ISO 261 / 262 / 965-1 | 6g / 6H |
| UNC / UNF / UNEF | ASME B1.1 ; tailles numérotées calculées, `d = 0,060 + 0,013·N` | 2A / 2B / 3A / 3B |
| G | ISO 228-1 | A / B |
| R / Rc / Rp | ISO 7-1 : diamètre et longueur de jauge, tolérances en tours, longueurs utiles | — |
| NPT | ASME B1.20.1 : `E0`, `E1`, `L1`, `L2`, `L3` | — |

Les noms JIS et GB sont des alias de ces lignes. Une ligne par taille, avec ses sources,
sa révision, son statut (brouillon / recoupé / revu / validé physiquement) et
`ai_assisted`. Tout ce qui découle du profil de base est **calculé**. Provenance, sources
datées, écarts relevés et valeurs non recoupées : `src/threads/PROVENANCE.md`.

`design.thread` filète une face cylindrique ou conique désignée par nom persistant : un
arbre (filetage extérieur) ou un trou (taraudage). L'axe, le rayon et la conicité sont
mesurés sur le maillage, et le filet part de l'extrémité libre de la face. Contrôles :

- un diamètre qui ne convient pas à la taille est **refusé** avec des tailles
  candidates ; s'il cesse de convenir après une modification, la fonction passe « à
  réparer » ;
- un filetage conique exige un cône 1:16 dans le bon sens (`create_taper` le taille sur
  un cylindre) et publie son **plan de jauge** (position, diamètre, écart en tours).

Représentations :

- **cosmétique** (par défaut) : un attribut, le solide est inchangé ;
- **modélisée** : balayage hélicoïdal exact du creux (noyau `kernel_mesh::helical_sweep`)
  soustrait au corps. Il gère filets multiples, pas à gauche, sortie de filet, chanfrein
  d'entrée et profil `basic` / `mean` (milieu de la zone de tolérance) / `print` (jeu
  pour l'impression 3D). Faces `Thread1/flank[+]`, `flank[-]`, `crest`, `root`,
  `runout`.

Contrôles et rapport :

- `design.thread.check` recontrôle les filetages enregistrés : diamètre, conicité,
  longueur en prise, classe, statut de table. Il juge aussi un appariement mâle /
  femelle : R dans Rc ou Rp, G dans G ou Rp, NPT × R refusé… ;
- `design.check` inclut ces contrôles ;
- `design.thread.report` donne la conformité par famille ; `design.thread.sizes`
  liste les tailles, avec une phrase d'aide pour les familles gaz (`help`) et le
  taraudage par défaut de R (`internal_default` : `rp`).

Filetages gaz (doc 17, E-60) : R (extérieur) est toujours conique ; un taraudage ISO 7
est **Rp** (cylindrique, EN 10226-1) par défaut ou Rc (conique) sur demande ; NPT est
conique des deux côtés, G cylindrique des deux côtés. Un perçage taraudé ou un
taraudage `design.thread` désigné `R 1/2` devient donc `Rp 1/2` (note dans le résultat ;
`R2 1/2`, `BSPT 1/2`, `PT 1/2` donnent `Rc 1/2`), et l'appariement juge `R 1/2` côté
femelle comme `Rp 1/2`.

**Matériaux intégrés** (g/cm³) : acier 7,85 (par défaut), aluminium 6061 2,70, ABS 1,04,
PLA 1,24, chêne 0,75, laiton 8,50. Un corps hérite du matériau de sa première fonction.

## Assemblages simples

Choix et justification : ADR-0018 du dépôt méta (`docs/adr/0018-assemblages-simples.md`).
Un assemblage est un **document Gustave ordinaire** (enregistrement `.gustave` /
`.gustaveproj`, diff, fusion, annulation, audit inchangés) qui contient des composants,
des occurrences et des liaisons, éventuellement à côté de corps propres.

- **Insertion** (`design.occurrence.insert`) : la pièce est chargée et recalculée, sa copie
  figée est rangée dans un `design.component` (réutilisé si le même fichier est inséré à
  nouveau : plusieurs occurrences partagent un composant). La première occurrence est
  fixée. Le recalcul ne lit jamais de fichier (pur, déterministe, assemblage ouvrable sans
  ses pièces) ; `design.component.reload` relit les fichiers en une étape d'annulation.
- **Liaisons** : fixe (encastrement), pivot (`revolute`, axe + butée axiale), glissière
  (`slider`, axe + orientation), rotule (`ball`, point), plan sur plan (`planar`, avec
  `offset`), coaxiale (pivot glissant). Une entité est une **face** de la pièce par nom
  topologique persistant (face plane → plan, cylindrique ou conique → axe) ou une
  **référence** de la pièce : plan / axe / point de construction, `Hole1.frame`,
  `Hole1.hole_axes[k]`, `Thread1.thread_axis`. Une référence qui disparaît après un
  rechargement passe « à réparer » : `design.repair.list` la liste, `design.repair`
  (clé `entity1` / `entity2`, `face` ou `datum`) la reconnecte et résout.
- **Solveur** (`assembly::solver`, sans dépendance) : six inconnues par occurrence libre,
  jacobien exact (nombres duaux), Levenberg–Marquardt à pas de norme minimale (ce que les
  liaisons laissent libre ne bouge pas), pré-alignement à la création d'une liaison. Il
  tourne **dans les opérations** (`design.mate`, `design.mate.set`,
  `design.occurrence.move` / `drag`, `design.component.reload`, `design.repair`,
  `design.assembly.solve`) qui écrivent les placements dans le même groupe : une
  opération = une étape d'annulation. Déterministe au bit près (calcul séquentiel).
- **Degrés de liberté** : `design.assembly.status` donne les ddl restants de chaque
  occurrence (rotations / translations et leurs directions), l'état global (`fully
  constrained`, `under-constrained`, `over-constrained`), les liaisons redondantes (qui
  ne retirent aucun ddl) et en conflit. Une liaison incompatible avec les autres est
  **refusée sans rien créer**, en nommant les liaisons en cause ; `design.check` reprend
  ces problèmes.
- **Interférences** (`design.interference`) : boîtes englobantes, puis intersection
  booléenne exacte du noyau ; volume et épaisseur moyenne de chaque paire, contact
  sous la tolérance (0,01 mm par défaut). Le recouvrement des filets d'une liaison qui
  apparie deux filetages compatibles est marqué `threaded`.
- **Filetages** : une liaison coaxiale, pivot ou glissière entre deux entités filetées
  appelle le contrôle d'appariement (`thread_pairing` : M10 dans M10 accepté, R dans G
  refusé…) ; un appariement refusé est un problème de l'assemblage.
- **Export** : `design.export` écrit aussi les corps des occurrences visibles, placés et
  nommés `<occurrence>/<corps>` (STEP : solides sous un produit d'assemblage).

## Bijouterie (doc 22, ADR-0040)

Outils métier dans l'onglet **Bijouterie** du ruban (pages Pierres, Sertis, Bagues et
apprêts, Fabrication), tous des opérations du registre : la ligne de commande et une IA
connectée par MCP (`design_gem`, `design_setting`…) les utilisent comme l'interface.

| Opération | Rôle |
|---|---|
| `design.gem` | Pierre taillée paramétrique (17 tailles : rond, ovale, poire, navette, cœur, coussin, émeraude, princesse, cabochon, rose…), proportions par défaut d'une source citée, mesures réelles et poids pesé |
| `design.gem.estimate` | Avant l'achat : dimensions probables, carats (commerce et modèle), tailles calibrées, calcul inverse depuis les carats |
| `design.gem.fit_outline`, `design.gem.fit_profile`, `design.gem.photo_edge` | Ajuster le modèle à sa pierre sur photo (dessus, profil) |
| `design.gem.print`, `design.gem.print3d`, `design.gem.target` | Comparer la vraie pierre : feuille 1:1 (PDF, SVG), gabarits 3D en STL, mire photo |
| `design.gem.render` | Voir la pierre briller (rendu et retour de lumière) |
| `design.setting`, `design.setting.state` | Serti autour d'une pierre : griffes, clos, demi-clos, rail, tension, illusion, grain, affleurant, logement ; état « serti » ou « ouvert » (tel qu'il sort de la fonte) |
| `design.gem.row`, `design.gem.place` | Rang et pavé de pierres (grains partagés) ; poser une pierre sur la bague ou dans le métal |
| `design.ring`, `design.ring.size`, `design.ring.resize` | Corps de bague (tour de doigt FR, US, UK…, profil, épaulements, siège, cathédrale), conversions de tailles, changement de taille |
| `design.finding` | Apprêts : bélière, tige |
| `design.casting.check`, `design.casting.sprue`, `design.export` | Vérifier avant la fonte (épaisseurs, griffes, pierres sans serti… : erreurs et avertissements), tige de coulée, export STL du métal seul, état ouvert |
| `design.jewel.summary`, `design.print.advice` | Récapitulatif (poids du métal, cire, résine, titre légal, fiche du sertisseur), conseils d'impression 3D |

```sh
poncelet-cli new bague.gustaveproj
poncelet-cli run design.gem.estimate -d bague.gustaveproj -p '{"cut": "ovale", "length": 7, "width": 5, "material": "saphir"}'
poncelet-cli run design.ring -d bague.gustaveproj -p '{"size": "54"}'
poncelet-cli run design.gem -d bague.gustaveproj -p '{"cut": "round", "diameter": 5}'
poncelet-cli run design.setting -d bague.gustaveproj -p '{"gem": "Gem1", "style": "prong", "target": "Ring1"}'
poncelet-cli run design.gem.place -d bague.gustaveproj -p '{"gem": "Gem1", "how": "head"}'
poncelet-cli --json run design.casting.check -d bague.gustaveproj
```

![Chaton à six griffes autour d'un rond brillant de 6,5 mm, construit à la souris par le scénario `bijouterie.toml` (bague masquée)](docs/captures/poncelet-bijouterie-serti.png)

Tables (tailles, densités, indices, tours de doigt, titres légaux) : sources citées dans
`crates/poncelet-core/src/jewelry/PROVENANCE.md`, compilées avec l'aide d'une IA, à
vérifier avant un travail réel. Scénarios d'interface rejouables :
`tools/scenarios/bijouterie.toml` et `tools/scenarios/pierre-reelle.toml`.

## Nommage topologique persistant

Les courbes non « construction » de l'esquisse résolue deviennent des profils dont les
étiquettes de segment sont les **identifiants d'entités de l'esquisse** (et celle d'une
boucle, le plus petit identifiant de ses segments). Les faces s'appellent donc
`Extrude1/side[9:12]` (face latérale balayée par la ligne E5 de la boucle E2),
`Extrude1/start`, `Extrude1/end`, `Revolve1/rev[…]`, et après un booléen
`Cut1/in0(Extrude1/side[9:12])`. Les nouvelles fonctions défont leurs propres
enveloppes de booléen pour que les faces existantes gardent leur nom : une répétition
nomme ses copies `Pattern1/i<k>(<face d'origine>)` (`k` = 1… ligne par ligne, l'instance
0 étant l'original), un miroir `Mirror1/i1(…)`, une coque ses parois intérieures
`Shell1/offset(<face extérieure>)` (le bord d'une face ouverte garde le nom de la face),
un perçage ses faces `Hole1/rev[<trou>:<segment>]` (trou = 1… dans l'ordre des
positions ; segment 1 entrée, 2 paroi de lamage ou cône de fraisure, 3 fond de lamage,
4 paroi du trou, 5 fond ou pointe). Changer une cote ne change aucun nom ; les tests le
vérifient (la face du bord inférieur garde son nom et sa normale −Y quand la largeur
change, et se retrouve par descendance après un enlèvement de matière).
`design.face.resolve` applique la résolution du noyau : nom exact → descendance →
correspondance géométrique → échec explicite.

Les **arêtes** sont nommées par leurs deux faces (`design.edge.list`) :
`Extrude1/end & Extrude1/side[9:12]`, avec `#k` quand les deux faces se touchent en
plusieurs morceaux ; après un congé, les nouvelles faces s'appellent
`Fillet1/fillet[<arête>]` (`Fillet1/corner[<sommet>]` pour un coin sphérique) et les faces
existantes gardent leur nom. Un congé ou un chanfrein mémorise ses arêtes avec leur
signature géométrique (milieu, direction, longueur) ou, plus robuste, « toutes les arêtes
de la face X » ; à chaque recalcul, chaque sélection est résolue en quatre étapes (nom
exact → même lignée, y compris arête scindée en plusieurs morceaux ou booléens
réordonnés → correspondance géométrique → **à réparer**).

### État « à réparer »
Si une référence est perdue (la face qui portait l'arête a disparu, un segment d'esquisse
a été retiré…), la fonction est en erreur avec un message qui commence par
`needs repair:` et cite les meilleurs candidats ; `design.check` la signale,
`design.repair.list` détaille pour chaque fonction à références (congé, chanfrein, coque,
esquisse posée sur une face, axe/plan/point de construction, extrusion `up_to_face`,
perçage) comment chaque référence se résout — avec la propriété concernée (`key` :
`edges`, `faces`, `face`, `edge`, `vertex`, `up_to_face`) — et, pour les références
perdues, les candidats classés (même lignée d'abord, puis distance) ; `design.repair`
(paramètre `key` si la fonction a plusieurs propriétés de références) reconnecte une
référence à une arête ou une face du corps courant (ou la retire). Annuler la réparation rend l'état à réparer.
Une fonction désactivée par `design.remove` parce qu'une référence est perdue figure aussi
dans la liste (état `needs repair`, ou `disabled` avec `disabled_reason`) ; `design.repair`
la répare **et la réactive** dans la même étape, avec les fonctions désactivées seulement
parce qu'elles l'utilisaient.
La même liste est publique pour les applications : `poncelet_core::repair_list(session, fonction)`
(types `RepairList` / `FeatureRepair`). Pour un filetage ou un perçage taraudé dont le diamètre
ne convient plus, elle donne aussi les désignations candidates (`designations`), que
`core.property.set` sur `designation` (ou `size`) applique.

Les coordonnées de l'esquisse sont recalées sur une grille de 1 nm avant la construction :
le bruit d'arrondi du solveur ne change ni les solides ni leur `shape_key`
(recalcul déterministe, y compris après enregistrement et rechargement).

### Barre de reprise et insertion au milieu de l'arbre (cœur)
L'arbre de construction est l'ordre des objets du document ; la barre de reprise est
celle du cœur (`core.rollback.set`, ADR-0015) : les fonctions sous la barre sont mises de
côté (non recalculées), le corps affiché est celui de la barre (`design.body.list`,
`design.mass_properties`, `design.face.list` ignorent les fonctions mises de côté).
Barre remontée, une fonction créée (`design.extrude`, `design.fillet`, esquisses,
`design.plate`…) est **insérée** juste au-dessus de la barre et vise la pointe du corps à
la barre ; la fonction mise de côté qui visait la même version du corps est
**raccordée** à elle (crochet d'insertion `poncelet.chain`, même pas d'annulation). En
redescendant la barre, les fonctions suivantes se reconstruisent sur la fonction
insérée : un congé retrouve ses arêtes par le nommage persistant (nom exact → lignée →
géométrie) ou passe « à réparer ». Exemple : plaque → congé ; barre avant le congé ;
poche ; barre en fin : le congé arrondit aussi le bord de la poche s'il portait sur
« toutes les arêtes de la face supérieure ».

```sh
poncelet-cli run core.rollback.set -d piece.gustave -p '{"position": "Fillet1"}'
poncelet-cli run design.extrude -d piece.gustave -p '{"profile": "Poche", "distance": "4 mm", "plane_offset": "10 mm", "direction": "reverse", "operation": "cut"}'
poncelet-cli run core.rollback.set -d piece.gustave -p '{"position": "end"}'
```

`core.object.move` réordonne une fonction si ses dépendances le permettent ; deux
fonctions d'un même corps ne s'échangent pas (la seconde vise la première : erreur
nommant la dépendance).

## Opérations (`design.*`)

| Opération | Risque | Rôle |
|---|---|---|
| `design.extrude` | write | Extrusion d'une esquisse (nouveau corps ou booléen sur un corps) |
| `design.revolve` | write | Révolution autour de X, Y ou d'une ligne de l'esquisse |
| `design.plane`, `design.axis`, `design.point` | write | Géométrie de construction (plans décalés, par 3 points, inclinés ; axes par 2 points, arête, intersection de plans, axe de cylindre ; points) |
| `design.shell` | write | Coque d'épaisseur uniforme avec faces ouvertes (faces planes et courbes facettées, y compris faces trouées d'un corps percé : un tube de paroi entoure chaque trou) ; refusée avec le lieu si les parois se croisent ou si un sommet est trop pointu |
| `design.hole` | write | Perçage : simple, lamé, fraisé (ISO), taraudé (toutes les familles de `design.thread`, perçage droit ou alésage conique), borgne ou débouchant, à des positions ou aux points d'une esquisse ; filetage cosmétique |
| `design.thread` | write | Filetage normalisé d'une face cylindrique ou conique (ISO métrique, UNC/UNF/UNEF, G, R/Rc/Rp, NPT, alias JIS/GB) : cosmétique ou modélisé (hélice exacte, multi-filets, pas à gauche, sortie, chanfrein), cône 1:16 créé à la demande, plan de jauge ; diamètre incompatible refusé avec candidats |
| `design.thread.check` | read | Recontrôle des filetages enregistrés et appariement mâle / femelle (étanchéité sur filet ou non, combinaisons refusées) |
| `design.thread.report` | read | Conformité des tables par famille : révision, statut, sources datées, lignes par statut, remarques, invariants |
| `design.thread.sizes` | read | Tailles d'une famille : désignation, diamètre, pas, avant-trou et sa pratique, limites par classe, statut |
| `design.pattern` | write | Répétition linéaire (1 ou 2 directions) ou circulaire de fonctions ou du corps entier |
| `design.mirror` | write | Symétrie de fonctions ou du corps par rapport à un plan ou une face plane |
| `design.delete` | destructive | Supprimer une fonction : la suivante de la chaîne du corps est raccordée à la précédente (`reconnect`, par défaut) ; refusé en nommant les dépendants sinon |
| `design.remove` | destructive | Suppression **toujours possible** (doc 17, E-50 ; ADR 0019), une étape d'annulation : `feature` / `features`, ou `sketch` + `entities` (`3`, `E3`, `P3` ; courbes utilisant un point supprimé et points orphelins avec). `mode` `rebuild` (défaut) : suivante de chaîne raccordée (la première extrusion `join` commence le corps si sa première fonction part), contours fermés gardés, arêtes encore résolues gardées, référence perdue reconnectée s'il n'y a qu'un candidat, perçages limités aux positions restantes, expressions figées à leur valeur, sinon fonction désactivée (`disabled_reason`) ; `cascade` : ce qui serait désactivé ou amputé est supprimé aussi. Résultat : `removed`, `entities`, `impacts` (`name`, `kind`, `outcome`, `detail`), `to_repair`, `disabled`, `summary` |
| `design.remove.impact` | read | Même calcul à blanc, dans les deux modes (`rebuild`, `cascade`) : par objet touché `rebuilt`, `value_inlined`, `reconnected`, `references_dropped`, `to_repair`, `disabled` ou `deleted`, et une phrase de résumé pour la boîte de confirmation |
| `design.sketch.create` | write | Esquisse vide sur un support : plan de base, plan de construction ou face plane d'un corps (`face` [+ `body`]), `plane_offset` ; repère déterministe |
| `design.sketch.place` | write | Changer le support d'une esquisse (une étape) ; la face est prise sur la dernière version du corps qui n'utilise pas l'esquisse ; `overridden_by` liste les fonctions à placement propre |
| `design.sketch.support` | read | Support valide ? et repère (`origin`, `x`, `y`, `normal`), `view_direction` / `view_up` pour orienter la vue ; pour une esquisse existante ou un candidat (`plane` / `face`) |
| `design.sketch.points` | read | Points d'une esquisse : nom stable `<esquisse>/P<id>`, rôles (`isolated`, `center`, `endpoint`), position 3D dans le repère du support |
| `design.set_operation` | write | Changer `operation` / `target` d'une fonction |
| `design.material.set` | write | Matériau ou densité d'un corps |
| `design.plate` | write | Paramètres + esquisse rectangulaire entièrement contrainte + 4 trous + extrusion, en un appel |
| `design.export` | write | STL binaire/ASCII, OBJ, GLB, 3MF, STEP (`.step`/`.stp` AP214, `step-ap242`, option `faceted`) — un corps ou tous ; rien n'est écrit en aperçu à blanc |
| `design.import` | write | STEP → un corps `design.import` par solide placé (unités converties, occurrences d'assemblage, surfaces courbes maillées à `tolerance`), entités non prises en charge et solides non fermés signalés ; STL / OBJ / 3MF / glTF (`.glb`, `.gltf`) → un corps par fichier STL, objet OBJ, élément 3MF ou instance glTF (unités 3MF / glTF converties, `unit` pour STL / OBJ, triangles coplanaires regroupés en faces planes, maillage non fermé refusé avec la raison) ; refusé dans un assemblage (`import.in_assembly` : insérer le fichier comme composant) ; fichier illisible : `import.unknown_format`, `import.unreadable`, `import.no_solid` |
| `design.fillet` | write | Congé de rayon constant sur des arêtes nommées ou toutes les arêtes de faces (chaînes tangentes, coins sphériques) ; refusé sans rien créer si le congé échoue |
| `design.chamfer` | write | Chanfrein exact (distances égales, ou distance + angle depuis une face) ; refusé sans rien créer s'il échoue |
| `design.edge.list` | read | Arêtes avec nom persistant, longueur, milieu, direction, convexité (filtre par face) |
| `design.repair.list` | read | Fonctions à références : résolution de chaque référence, références perdues et candidats |
| `design.repair` | write | Reconnecter (ou retirer) une référence perdue (arête, face, sommet) |
| `design.face.list` | read | Faces avec nom persistant, aire, normale, centre |
| `design.face.resolve` | read | Retrouver une face mémorisée |
| `design.mass_properties` | read | Volume, aire, masse, centre de gravité, inerties, boîte englobante (surcharge de matériau/densité possible) |
| `design.check` | read | Fermé / 2-variété / orienté par corps + objets en erreur + contrôles des filetages (fonctions actives) + problèmes de l'assemblage |
| `design.visibility.set` | write | Masquer ou réafficher des corps, de la géométrie de construction, des esquisses ou des occurrences (`objects`, `hidden`) : propriété `hidden` enregistrée, une étape d'annulation, rien si l'état est déjà celui demandé |
| `design.occurrence.insert` | write | Insérer une pièce `.gustave` / `.gustaveproj`, ou un fichier STEP / STL / OBJ / 3MF / glTF importé en mémoire comme pièce (revue doc 19, R-1506), ou une nouvelle occurrence d'un composant : `path` ou `component`, `name`, `fixed`, `placement`, `translate`, `rotate` |
| `design.mate` | write | Créer une liaison (`mate`, `first` / `second` = `{occurrence, face}` ou `{occurrence, datum}`, `offset`, `flip`) et résoudre ; refusée sans rien créer si elle contredit les autres |
| `design.mate.set` | write | Changer `offset` / `flip` d'une liaison et résoudre |
| `design.occurrence.move` | write | Nouveau placement, translation ou rotation d'une occurrence, puis résolution des liaisons |
| `design.occurrence.drag` | write | Tirer un point saisi vers une cible : l'occurrence suit ses ddl restants (glisser de l'interface, aperçu « le dernier gagne ») |
| `design.occurrence.fix` | write | Fixer / libérer des occurrences |
| `design.assembly.solve` | write | Résoudre toutes les liaisons (sans effet ni historique si tout est déjà satisfait) |
| `design.assembly.status` | read | Ddl par occurrence, état global, liaisons redondantes / en conflit / à réparer, appariements |
| `design.component.reload` | write | Relire les pièces insérées (toutes ou une) ; références perdues « à réparer » |
| `design.interference` | read | Paires d'occurrences en interférence (volume, épaisseur, boîte), contacts, tolérance |
| `design.occurrence.entities` | read | Faces (nom persistant, plan / axe) et références d'une occurrence, en coordonnées monde |
| `design.profile.check` | read | Pourquoi une esquisse ne fait pas un profil (boucle ouverte localisée, embranchement, sur-contrainte…) |
| `design.body.list`, `design.material.list` | read | Corps et matériaux |
| `design.profile_rebuild` | read | Profileur de reconstruction : temps par objet, part, conseils |

Les opérations qui créent (`design.extrude`, `design.revolve`, `design.plate`) renvoient
la liste uniforme `created` (`{kind, id, name}` pour chaque objet : paramètres, esquisse,
fonction). Une esquisse se trace aussi en une seule opération (`sketch.draw`, une entité et
ses contraintes inférées en un pas d'annulation), et plusieurs opérations se regroupent en
une transaction annulable d'un coup avec `core.batch`.

**Paramètres** (opérations de `gustave-api`, doc 17 E-21 à E-23) : `core.parameter.list`
(table : nom, expression, valeur, unité, commentaire, « utilisé par » avec la propriété de
chaque utilisateur, erreur en clair), `core.parameter.rename` (réécrit les expressions,
une étape), `core.parameter.delete` (refusé en listant les utilisateurs, sauf
`replace_with_value`), `core.parameter.create_from` (crée un paramètre depuis la valeur
d'une propriété — cote d'esquisse, profondeur… — et relie le champ).

**STEP.** `design.export` écrit chaque corps comme un solide B-rep (`MANIFOLD_SOLID_BREP`
à faces planes `ADVANCED_FACE` : les facettes coplanaires d'une même face nommée sont
fusionnées, une face latérale d'extrusion reste une seule face ; plusieurs corps forment un
assemblage), via `kernel-step`. `design.import` relit un STEP (AP203/AP214/AP242) : les faces
planes sont reprises exactement, les surfaces courbes maillées à la tolérance demandée ; les
faces du corps importé s'appellent `<corps>/imported[i]` et le corps peut ensuite être
percé, assemblé ou intersecté par des fonctions ordinaires (`target`). Les maillages STL,
OBJ, 3MF et glTF s'importent de la même façon (lecteurs de `kernel-api`, bornés en taille
et en nombre de triangles) : sommets identiques fusionnés, orientation rendue sortante,
triangles adjacents coplanaires regroupés en faces planes `<corps>/imported[i]`, si bien
qu'une face plane d'un STL se perce, se lie ou sert de plan d'esquisse.

Les erreurs sont attachées aux objets et formulées pour l'utilisateur, par exemple :
`profile `Sketch2` is not a valid region: open loop near (12.0, 4.5) mm: the end of line
E5 is not connected to anything`, `profile `S` is over-constrained (…)`,
`` `distance` must be a length (e.g. `10 mm`), got `10 deg`, which is an angle``.

## Utilisation

```sh
cargo test                                   # tests unitaires et de bout en bout
cargo clippy --all-targets -- -D warnings
cargo run --release -p poncelet-core --example bracket -- /tmp/equerre   # équerre en L

# Ligne de commande
poncelet-cli new plaque.gustaveproj
poncelet-cli run design.plate -d plaque.gustaveproj \
  -p '{"width": 120, "height": 60, "thickness": "8 mm", "hole_diameter": "6.5 mm"}'
poncelet-cli run core.parameter.set -d plaque.gustaveproj \
  -p '{"name": "Plate_width", "value": "150 mm", "unit": "mm"}'
poncelet-cli --json run design.mass_properties -d plaque.gustaveproj
poncelet-cli run design.export -d plaque.gustaveproj -p '{"path": "plaque.3mf"}'
poncelet-cli run design.export -d plaque.gustaveproj -p '{"path": "plaque.step"}'
poncelet-cli run design.import -d autre.gustaveproj -p '{"path": "plaque.step", "name": "Copie"}' --dry-run
poncelet-cli run design.import -d autre.gustaveproj -p '{"path": "support.3mf", "material": "pla"}'
poncelet-cli run design.import -d autre.gustaveproj -p '{"path": "bouton.stl", "unit": "in"}'
poncelet-cli run design.profile_rebuild -d plaque.gustaveproj

# Congés et chanfreins (arêtes nommées, ou toutes les arêtes d'une face)
poncelet-cli run design.edge.list -d plaque.gustaveproj -p '{"face": "Plate/end"}'
poncelet-cli run design.fillet -d plaque.gustaveproj -p '{"faces": ["Plate/end"], "radius": "1.5 mm"}' --dry-run
poncelet-cli run design.fillet -d plaque.gustaveproj -p '{"faces": ["Plate/end"], "radius": "1.5 mm"}'
poncelet-cli run design.chamfer -d plaque.gustaveproj \
  -p '{"edges": ["Plate/start & Plate/side[9:9]"], "distance": 2, "angle": 30, "reference_face": "Plate/start"}'
poncelet-cli run design.repair.list -d plaque.gustaveproj
poncelet-cli run design.repair -d plaque.gustaveproj -p '{"feature": "Fillet1", "reference": 0, "face": "Plate/end"}'

# Assemblage simple : deux plaques, plan sur plan
poncelet-cli new assemblage.gustaveproj
poncelet-cli run design.occurrence.insert -d assemblage.gustaveproj -p '{"path": "/chemin/plaque.gustaveproj"}'
poncelet-cli run design.occurrence.insert -d assemblage.gustaveproj -p '{"component": "plaque"}'
poncelet-cli run design.occurrence.entities -d assemblage.gustaveproj -p '{"occurrence": "plaque2"}'
poncelet-cli run design.mate -d assemblage.gustaveproj -p '{"mate": "plan",
  "first": {"occurrence": "plaque2", "face": "Plate/start"},
  "second": {"occurrence": "plaque1", "face": "Plate/end"}}'
poncelet-cli --json run design.assembly.status -d assemblage.gustaveproj
poncelet-cli --json run design.interference -d assemblage.gustaveproj
```

## Bloc-notes et instantanés d'état (ADR-0030)

Dans Poncelet, **F9** ouvre le bloc-notes (idées et problèmes notés à la volée, export
`.txt`) et **Maj+F9** capture l'état : un instantané JSON autoportant (document, historique
d'annulation, opération échouée et ses paramètres, trace récente, version, commit) écrit
dans `~/.config/gustave/poncelet/instantanes/` (Linux). À chaque échec d'opération, un
instantané automatique est gardé dans `instantanes/auto/` (les 10 derniers ; préférence
« Diagnostic »). Ni dossier personnel, ni nom d'utilisateur, ni adresse ; rien n'est
envoyé.

```sh
poncelet-cli analyse ~/.config/gustave/poncelet/instantanes/instantane-20261027-140312.json
poncelet-cli analyse instantane.json --json                       # constats à codes analyse.*
poncelet-cli analyse instantane.json --document rejeu.gustaveproj # document à rouvrir
```

L'analyse rejoue l'instantané (historique, deux reconstructions, empreinte de la capture,
solides, esquisses, erreurs, opération échouée) ; code de sortie 0 sans anomalie, 1 avec,
2 si le fichier est illisible.

## Lancer Poncelet

![Poncelet, thème clair](docs/captures/poncelet-demo-light.png)

![Tracé à la souris : segment validé (bleu, sous-contraint) et fantôme du suivant](docs/captures/poncelet-trace-fantome.png)

![Géométrie de construction : plans décalé et incliné, axe, point, esquisse sur un plan](docs/captures/poncelet-3d-plans.png)

![Assistant de perçage : lamage M6 sur quatre positions, aperçu fantôme](docs/captures/poncelet-percage.png)

![Dialogue de filetage : face Ø12 mesurée, désignations filtrées, aperçu d'un taraudage M14×2 modélisé](docs/captures/poncelet-filetage.png)

![Onglet Paramètres : expression, unité, valeur évaluée et nombre d'utilisateurs](docs/captures/poncelet-parametres.png)

![Esquisse sous-contrainte : diagnostic coloré et contraintes suggérées dans le panneau de propriétés](docs/captures/poncelet-esquisse-suggestions.png)

![Matériau et propriétés physiques du corps de la fonction sélectionnée](docs/captures/poncelet-masse.png)

![Ruban à onglets de la pièce 3D : onglets Solide, Bijouterie, Inspecter, Outils ; onglet Solide, groupes Créer, Modifier, Répétitions, Construire, boutons à menu ▾, sans second bandeau](docs/captures/poncelet-barre-3d.png)

![Bouton à menu du ruban : Congé ▾ ouvre Congé (principal, ✓) et Chanfrein, chacun avec son raccourci (ADR-0042)](docs/captures/poncelet-ruban-menu.png)

![Dialogue structuré : sélections en tête (boîte active surlignée), paramètres, sections repliables, Annuler / Valider](docs/captures/poncelet-dialogue-structure.png)

![Table des paramètres : nom, expression, valeur, unité, commentaire, « utilisé par »](docs/captures/poncelet-table-parametres.png)

![Nouvelle esquisse : la vue attend le support (plans de base proposés, faces planes cliquables)](docs/captures/poncelet-support-esquisse.png)

![Suppression : impact sur les fonctions dépendantes, « Supprimer et reconstruire » par défaut](docs/captures/poncelet-suppression-impact.png)

![Perçage taraudé sur trois points d'esquisse cliqués dans la vue 3D, aperçu fantôme](docs/captures/poncelet-percage-points.png)

```sh
cargo run -p poncelet-app -- --demo                      # document de démonstration en mémoire
cargo run -p poncelet-app -- piece.gustave               # ouvrir un fichier
cargo run -p poncelet-app -- projet.gustaveproj          # ouvrir un projet texte (Git)
cargo run -p poncelet-app -- --help
```

Options : `--theme light|dark|high-contrast`, `--lang fr|en`, `--size 1280x800`,
`--renderer wgpu|glow`,
`--show palette|palette:<requête>|preferences|<op>[{json}][!preview]|draw:<outil>:x,y;x,y;…[:v1|v2]`
(`draw:` rejoue des clics aux positions données en mm, sauf la dernière où le curseur
reste : utile pour capturer un aperçu fantôme ; les valeurs facultatives sont tapées dans
les champs de saisie dynamique),
`3d:view=<vue>;ortho;pick=<nom persistant>;rollback=<fonction>;sketch=<objet>;edit=<esquisse>[:<entité>];op=<op>{json};exec=<op>{json};params;table;hide=<objet>;support;remove=<objet>`
(session 3D scriptée : vue standard, sélection d'une face ou d'une arête par son
`TopoId`, barre de reprise sous une fonction, sélection d'un objet, esquisse ouverte en
mode 2D (entité sélectionnée), dialogue d'opération ouvert avec aperçu, opération
exécutée directement, onglet « Paramètres », table des paramètres en grand, objet
masqué, attente du support d'une nouvelle esquisse, boîte de suppression avec son
impact — `hide` exécute `design.visibility.set`, donc modifie le document).

### Vue 3D, arbre et barre de reprise

- **Deux modes** (boutons en haut du viewport) : *Vue 3D* (corps de `poncelet-core`, maillages
  du cache de formes) et *Esquisse 2D* (l'éditeur d'esquisses ci-dessous). En vue 3D, les
  esquisses sont dessinées dans leur repère (`poncelet_core::sketch_frame` : plan de base,
  plan de construction ou face plane) ; double-cliquer une esquisse dans l'arbre passe en
  mode 2D sur celle-ci.
- **Navigation** (doc 17 E-32, préréglage par défaut « bouton du milieu ») : bouton du
  milieu = orbite, Maj+milieu (ou bouton droit) = panoramique, molette = zoom au curseur ;
  `1` `3` `7` `0` = vues avant / droite / dessus / iso, `5` = perspective ↔
  orthographique, `Ctrl+0` = tout voir ; cube de vue cliquable ; affichage des arêtes
  activable. Préférences → « Navigation 3D » : préréglage « bouton droit » (orbite au
  bouton droit, Maj+droit panoramique) ou « bouton gauche » (orbite au gauche,
  Maj+gauche panoramique, Alt+gauche rectangle de sélection) pour qui vient d'un autre
  modeleur.
- **Sélection** (E-30 / E-31) : clic sur une face ou une arête ; Maj ou Ctrl+clic ajoute
  ou retire ; clic dans le vide désélectionne ; Échap vide la sélection. **Glisser** au
  bouton gauche dans la vue trace un rectangle : de gauche à droite, *fenêtre* (trait
  plein, prend ce qui est entièrement dedans) ; de droite à gauche, *capture* (trait
  pointillé, prend ce qu'il touche) ; Maj/Ctrl ajoute. Le **filtre** en haut de la vue
  (Tout, Faces, Arêtes, Corps) règle ce que prennent clics et rectangles. La
  multi-sélection alimente les dialogues : *Congé* et *Chanfrein* reprennent toutes les
  arêtes sélectionnées (une face cliquée dans la liste d'arêtes donne toutes ses arêtes),
  le *Perçage* reçoit une position par clic sur la face. Les boîtes de sélection et
  l'étiquette de la sélection montrent des **noms lisibles** (« Face d'extrémité de
  Plaque », « Arête extrémité / latérale 2 (Plaque) », « 4 arêtes de Plaque ») ; le nom
  persistant reste dans l'infobulle.
- **Nouvelle esquisse** (E-10) : « Esquisse » (`S`) crée l'esquisse sur la face plane ou
  le plan sélectionné (`design.sketch.create`, une étape) et passe en mode esquisse ;
  sans sélection, la vue attend le support — plans de base XY / XZ / YZ affichés et
  proposés en boutons, faces planes cliquables, support contrôlé par
  `design.sketch.support` (une face courbe est refusée en clair), Échap annule. La vue
  3D est orientée normale au plan. « Changer le support » (menu de l'arbre, propriétés
  de l'esquisse) choisit de la même façon une autre face ou un autre plan
  (`design.sketch.place`) ; les fonctions qui l'utilisent suivent.
- **Points d'esquisse en 3D** (E-15) : quand un dialogue demande des points (perçage,
  plan par trois points, axe par deux points, point 3D), les points des esquisses
  (`design.sketch.points`) sont dessinés dans la vue et se cliquent (priorité sur les
  faces à 9 px près) ; le point survolé est cerclé avec son nom (« Point 3 de Trous »).
  Le perçage les prend comme références persistantes : les trous suivent l'esquisse.
- **Suppression** (E-50) : `Suppr` dans la vue 3D (faces, arêtes ou objets de
  construction sélectionnés, plusieurs à la fois), dans l'arbre ou sur des entités
  d'esquisse utilisées ouvre une boîte qui montre l'**impact** (`design.remove.impact` :
  fonctions reconstruites, raccordées, amputées, à réparer ou désactivées) avec
  « Supprimer et reconstruire » (défaut, `Entrée`), « Supprimer aussi les
  dépendantes » et « Annuler » (`Échap`) ; une étape d'annulation. Une fonction
  désactivée reste visible dans l'arbre, grisée, avec sa raison.
- **Géométrie de construction** : les plans (`design.plane`) sont des quadrilatères
  translucides bordés, les axes des segments, les points des marqueurs, dimensionnés sur
  l'emprise des corps. Ils se sélectionnent au clic (points, axes et bords de plan à 7 px
  près ; l'intérieur d'un plan seulement s'il n'y a pas de corps sous le curseur) et
  apparaissent dans l'arbre avec leur icône et un œil pour les masquer. Corps, esquisses et
  géométrie de construction se masquent par l'œil, le menu contextuel ou la case
  « Masqué » du panneau de propriétés : `design.visibility.set`, enregistré dans le
  document, une étape d'annulation.
- **Ruban à onglets** (E-01 / E-02, ADR-0041, ADR-0042) : une rangée d'onglets, puis les
  groupes nommés de l'onglet actif, chaque outil avec son libellé sous l'icône et une
  infobulle qui donne son rôle et son raccourci. Les variantes d'un même geste partagent
  un **bouton à menu** — notation `[A ▾ B]` : A est l'outil principal, la petite flèche
  ouvre le menu de tous (avec leurs raccourcis) et l'outil choisi devient le principal,
  mémorisé dans les préférences. La disposition est décrite par des données
  (`crates/poncelet-app/src/ribbon.toml`). *Pièce* — **Solide** : Créer › Nouvelle
  esquisse (`S`), [Extrusion (`E`) ▾ Enlèvement], [Révolution ▾ Balayage, Lissage],
  [Perçage (`H`) ▾ Filetage], Élément | Modifier › [Congé (`Maj+F`) ▾ Chanfrein], Coque,
  Supprimer (`Suppr`) | Répétitions › [Répétition ▾ Symétrie] | Construire › [Plan ▾ Axe,
  Point 3D]. *Assemblage* — **Assemblage** : Composants › Insérer | Liaisons › [Liaison ▾
  Visser] | Modifier › Supprimer. *Pièce et assemblage* — **Inspecter** : Mesurer (`M`) |
  Contrôler › Vérifier (assemblage : [Vérifier ▾ Interférences]) | Rapports ›
  Nomenclature ; **Outils** : Paramètres | Fichier › Importer, Exporter ; les boutons des
  plugins vont dans la page **Plugins** de l'onglet Outils (second bandeau). *Esquisse* —
  onglet contextuel **Esquisse** : Créer › Ligne (`L`), [Rectangle (`R`) ▾ Polygone,
  Rainure], [Cercle (`C`) ▾ Arc (`A`)], Point (`P`) | Modifier › Sélection (`S`),
  [Ajuster (`T`) ▾ Prolonger], Construction (`X`), Accrocher à la grille | Contraindre ›
  Cote (`D`), Contrainte | **Terminer l'esquisse** (`Ctrl+Entrée`, bouton mis en avant,
  retour à la pièce et à l'onglet qu'on avait). Un onglet riche peut se diviser en pages
  sur un second bandeau (`--ribbon onglet/page`). L'onglet, la page et le principal de
  chaque menu sont gardés dans les préférences ; ← et → passent d'un onglet à l'autre
  quand l'un d'eux a le focus, Tab atteint la flèche d'un menu et Entrée l'ouvre. Le mode
  courant est affiché dans la barre de titre ; les raccourcis à une touche ne valent que
  dans leur contexte (quel que soit l'onglet affiché, même pour un outil rangé dans un
  menu) et jamais pendant une saisie ; tout reste dans la palette (`Ctrl+K`), onglets
  compris. Dans une fenêtre plus étroite que 1280 px, les derniers groupes se replient
  en boutons à menu titrés.
- **Dialogues de fonction** (E-41 / E-42) : une seule disposition pour toutes les
  fonctions — titre métier, **sélections** en tête (boîtes remplies par les clics dans
  la vue ; la boîte active est surlignée, un clic sur une autre boîte l'active), puis les
  **paramètres** principaux, puis des sections **repliables** fermées par défaut
  (« Dépouille », « Plan d'esquisse », « Options » avec le nom de la fonction) ;
  **Annuler / Valider** toujours en bas à droite, `Entrée` valide, `Échap` annule (une
  première `Échap` dans un champ en cours de saisie annule seulement la saisie). Pas
  d'identifiant interne ni de JSON par défaut : la section « Avancé » montre
  l'identifiant de l'opération, sa description, les exemples, le JSON brut et la liste
  des modifications prévues. Dialogues dédiés : extrusion et enlèvement, révolution,
  congé, chanfrein (distances égales ou distance + angle sur une face de référence),
  coque, perçage, filetage, répétitions, miroir, plan, axe, point, suppression, liaison,
  insertion de pièce, contrôle.
- **Aperçu en direct** (E-40) : chaque modification d'un champ (chaque frappe valide),
  chaque clic dans la vue et chaque changement du document sous le dialogue (nouveau
  paramètre, annulation) relance l'aperçu à blanc du fil de calcul (« le dernier
  gagne ») — plus de bouton « Aperçu » : le **fantôme** du corps résultant s'affiche
  (translucide, le corps remplacé passe en arêtes seules), les erreurs sont dites en
  clair sous le formulaire.
- **Champs de valeur** (E-20 / E-21) : chaque longueur, angle ou nombre accepte une
  valeur avec unité (`25`, `25 mm`, `1 in`), une expression (`largeur / 2 + 3`) ou le nom
  d'un paramètre, avec complétion des paramètres du document (↑ ↓, Tab) ; un champ lié
  porte la marque `fx` et montre la valeur calculée. Le menu du champ propose « Créer un
  paramètre depuis cette valeur » (`core.parameter.set`, une étape d'annulation ; le
  champ est aussitôt lié au nouveau paramètre) et la liste des paramètres.
- **Modifier une fonction** (E-43) : double-cliquer une fonction dans l'arbre rouvre son
  dialogue, pré-rempli, avec aperçu ; « Valider » applique les changements en **une**
  étape d'annulation (`core.batch` de `core.property.set`, `design.set_operation`,
  `design.repair` et `core.object.rename`). Ajouter des arêtes à un congé existant n'est
  pas encore possible ainsi (le message le dit ; remplacer ou retirer en est capable).
- **Assistant de perçage** : type (simple, lamé, fraisé, taraudé), taille M2 à M24 avec
  ajustement (serré, normal, large) ; taraudé : famille puis désignation parmi toutes les
  familles de `design.thread.sizes`, et pratique de perçage (droit ou alésage conique)
  pour Rc / NPT ; étendue, profondeur, pointe de forêt ; positions cliquées sur la face
  (le premier clic choisit la face, les suivants ajoutent des positions), **points
  d'esquisse cliqués** dans la vue (`points`) ou **tous les points d'une esquisse**
  retenus par une règle (points isolés, centres, les deux, tous ; `sketch` +
  `sketch_points`), le nombre de trous affiché ; la face vient alors du support de
  l'esquisse. Taraudé gaz : note d'aide du cœur (R toujours conique, taraudage **Rp**
  par défaut, Rc au choix, proposé après Rp).
- **Dialogue de filetage** : un clic sur une face cylindrique ou conique la choisit et la
  mesure (diamètre, intérieur / extérieur, conicité) ; la liste des désignations est
  filtrée par famille et par ce diamètre (zones de diamètre acceptées par le cœur ; une
  famille conique sur un cylindre propose les tailles proches, à tailler avec
  « Créer le cône »). Champs classe, sens, nombre de filets, étendue (longueur, jusqu'à
  une face, longueur utile conique), décalage, dégagement, chanfrein, cosmétique /
  modélisé, profil et jeu, cases « Créer le cône » et « Inverser ». Le plan de jauge des
  filetages coniques est tracé dans la vue (cercle au diamètre de jauge) ; le panneau de
  propriétés d'un filetage liste ses désignations, son plan de jauge et les problèmes de
  `thread_check` ; un filetage « à réparer » propose ses désignations candidates en
  boutons (`core.property.set`, une étape d'annulation). Les faces filetées sont
  nommées par leur rôle (flanc, sommet, fond, sortie, désignation) dans l'infobulle et
  la sélection.
- **Table des paramètres** (E-22) : bouton « Paramètres » de la barre (ou de l'onglet) :
  fenêtre avec une ligne par paramètre — nom, expression (champ de valeur avec
  complétion), valeur calculée, unité, commentaire, « utilisé par » (fonctions, cotes et
  paramètres qui le citent). Ajouter, renommer (les expressions qui le citent sont
  réécrites), supprimer ; chaque changement est une opération. Les erreurs sont dites en
  clair avant d'envoyer quoi que ce soit : nom invalide ou déjà pris, expression
  incorrecte, suppression d'un paramètre encore utilisé (avec ses utilisateurs).
- **Contrôle** (`design.check`) : un dialogue dédié liste les filetages enregistrés et
  leurs problèmes, et apparie un filetage mâle et un femelle (`design.thread.check` avec
  `pair` : verdict, jeu, étanchéité).
- **Suppression** : la touche Suppr, le menu contextuel de l'arbre ou l'outil ouvrent un
  dialogue qui liste les objets dépendants et propose de reconnecter les suivants ; le
  dialogue demande une confirmation, un refus du cœur s'affiche en notification.
- **Arbre** : paramètres, géométrie de construction puis fonctions, icône d'état par
  fonction (à jour, erreur, à réparer, désactivée). Glisser une ligne la déplace
  (`core.object.move`, ligne d'insertion, refus affiché) ; menu contextuel : renommer
  (aussi F2, en place), supprimer, désactiver / réactiver, masquer, éditer l'esquisse,
  placer la barre de reprise ici. Quand la dernière fonction d'un corps est en erreur, la
  vue montre la dernière version valide du corps.
- **Esquisse sélectionnée** : le panneau de propriétés affiche son état en couleur
  (sous-contrainte avec le nombre de ddl, complète, sur-contrainte) et, si elle est
  sous-contrainte, les **contraintes suggérées** (`Sketch::suggest_constraints` de
  `gustave-sketch` : points presque confondus, lignes presque horizontales ou verticales,
  ancrage d'un point si rien n'est fixé, longueurs, diamètres, rayons, positions depuis
  l'ancrage ; cotes à la valeur mesurée). « Ajouter » exécute `sketch.add_constraint`,
  « Tout ajouter » un `core.batch` (une étape d'annulation) ; les suggestions retenues
  sont compatibles entre elles et retirent chacune au moins un ddl.
- **Matériau et propriétés physiques** : pour toute fonction d'un corps, le panneau de
  propriétés propose le matériau (`design.material.set`, une étape d'annulation) et
  affiche masse, densité, volume, aire, centre de gravité, inerties principales du
  repère et encombrement (masse unitaire du solide calculée par le fil de calcul,
  multipliée par la densité : rien n'est recalculé sur le fil d'interface).
- **Onglet « Paramètres »** : liste des paramètres (nom, expression, unité, valeur ou
  erreur, nombre d'utilisateurs) ; renommer, changer l'expression ou l'unité, ajouter ou
  supprimer un paramètre est **une** étape d'annulation.
- **Assistant de reconnexion** : une fonction « à réparer » liste ses références perdues
  (`design.repair.list`, calculé dans le fil de calcul) ; « Choisir en 3D » surligne les
  candidats dans la vue et un clic sur l'un d'eux reconnecte la référence
  (`design.repair`) ; le panneau de propriétés propose aussi les candidats en boutons, où
  les paramètres de la fonction s'éditent (expressions acceptées). Échap annule.
- **Barre de reprise** : se glisse entre deux lignes de l'arbre et exécute
  `core.rollback.set` (une étape d'annulation). Les fonctions sous la barre sont « mises de
  côté » (ni recalculées ni affichées ; état distinct de la désactivation) ; « Tout
  recalculer » ramène la barre en fin d'arbre. **Toute fonction créée pendant que la barre
  est remontée s'insère juste au-dessus d'elle** ; le dialogue en montre l'aperçu, y compris
  le rebranchement de la fonction suivante du même corps (`poncelet.chain`). En
  redescendant la barre, les fonctions suivantes se recalculent par-dessus (ou passent « à
  réparer » si leurs références ont disparu).

### Assemblages

![Assemblage de démonstration : deux supports (plan sur plan + coaxiale, une rotation libre) et un axe trop gros, interférence en surbrillance](docs/captures/poncelet-assemblage.png)

- **Arbre** : composants, occurrences et liaisons (icônes dédiées) ; l'infobulle d'une
  occurrence donne « fixée » ou ses degrés de liberté restants, celle d'une liaison son
  type, son écart et le verdict d'appariement des filetages ; une liaison en conflit est
  en erreur, une liaison redondante en avertissement. L'œil masque une occurrence.
- **Vue 3D** : les corps des occurrences visibles sont placés (`<occurrence>/<corps>`,
  maillés par le fil de calcul depuis la copie figée) ; un clic sur une face donne
  l'occurrence et le nom persistant de la face. Un bandeau résume l'état de l'assemblage
  (contraint, ddl, problèmes, interférences).
- **Insérer une pièce** (barre d'outils) : chemin de la pièce (Gustave ou fichier
  d'échange STEP, STL, OBJ, 3MF, glTF) et liste des pièces insérables du dossier du document
  (ni assemblage ni fichier illisible) ; aperçu fantôme avant validation. « Importer » dans
  un assemblage ouvre ce dialogue (R-1506).
- **Liaison** : type, puis deux clics sur des faces d'occurrences dans la vue (le premier
  clic remplit la première entité, le second la seconde ; une référence de la pièce —
  axe de perçage, axe de filetage… — se choisit dans une liste), décalage et inversion ;
  l'aperçu fantôme montre l'occurrence déplacée par le solveur. Deux faces sélectionnées
  avant d'ouvrir le dialogue le pré-remplissent.
- **Déplacer** (bouton du viewport) : glisser une occurrence libre ; le point saisi suit
  le pointeur dans le plan face à l'écran et l'occurrence suit ses ddl restants (un pivot
  tourne, une glissière glisse). Chaque mouvement est un aperçu à blanc sur le fil de
  calcul (« le dernier gagne », ADR-0017), le relâchement exécute
  `design.occurrence.drag` (une étape d'annulation). Une occurrence fixée ne se glisse
  pas (case « Fixée dans l'espace » du panneau de propriétés, qui propose aussi
  « Recharger les pièces »).
- **Interférences** : le volume commun des paires en interférence est dessiné en couleur
  d'erreur, les corps concernés en arêtes (bouton « Interférences » pour l'éteindre).
- Démonstration : `poncelet --demo-assembly` (pièces écrites dans un dossier temporaire).

### Esquisse à la souris

Le comportement ci-dessous vient de `gustave-sketch-tools` (accrochage, inférence, outils)
et de `gustave-canvas2d` (dessin), crates partagées de `gustave-ui`.

Les outils de la barre d'outils (et de la palette, identifiants `ui.tool.*`) tracent dans
l'esquisse **sélectionnée** (à défaut la première ; s'il n'y en a aucune, le premier clic en
crée une par `sketch.create`).

| Outil | Touche | Gestes |
|---|---|---|
| Sélection | S | glisser un point : l'esquisse est résolue en direct, une seule transaction au relâchement ; Échap annule le glisser |
| Point | P | un clic |
| Ligne | L | clic de départ puis un clic par sommet (polyligne : chaque segment est une entité, coïncidente avec le précédent) ; clic droit ou Échap termine la polyligne, un second Échap quitte l'outil |
| Rectangle | R | deux coins opposés (4 lignes, coins coïncidents, côtés horizontaux/verticaux, sans cote) |
| Cercle | C | centre puis un point du cercle |
| Arc | A | centre, départ (fixe le rayon), arrivée — sens trigonométrique |
| Cote | D | cliquer une ligne (longueur), un cercle / arc (diamètre / rayon), deux points, point + ligne, deux lignes (distance si parallèles, sinon angle) ; la cote suit le curseur en fantôme (au-dessus / au-dessous : horizontale, à côté : verticale, ailleurs : alignée) ; un clic dans le vide la pose et ouvre son champ de valeur |

Appuyer-glisser-relâcher fonctionne aussi (l'appui et le relâchement comptent comme deux
clics). Les touches simples sont ignorées pendant la saisie dans un champ.

Ergonomie de l'esquisse (doc 17) :

- **Création immédiate, « Terminer l'esquisse »** (E-13) : chaque forme est créée dès
  qu'elle est complète (une étape d'annulation). Le bouton « Terminer l'esquisse » de la
  barre d'outils (mis en avant, `Ctrl+Entrée`) ramène seul à la vue 3D : une **Entrée**
  ou un **Échap** de trop ne quitte jamais l'esquisse (revue doc 19, lot H1, R-1502) ;
  sans rien en cours, ils rappellent une fois « Terminer l'esquisse (Ctrl+Entrée) ».
  Échap agit en cascade : valeur en cours → forme en cours → outil → sélection.
- **Saisie dynamique** (E-11) : pendant un tracé, des champs suivent le curseur — longueur
  et angle (ligne), largeur et hauteur (rectangle), diamètre (cercle), rayon puis ouverture
  (arc). Taper un chiffre remplit le premier champ, Tab passe au suivant, Entrée valide. Une
  valeur tapée verrouille la forme (le fantôme la montre) et devient une **cote pilotante**
  dans la même transaction : `25` (mm, ou degrés pour un angle), `25 mm`, `1 in`, une
  expression ou un nom de paramètre (cote liée). Un angle de 0° / 90° donne une contrainte
  horizontale / verticale plutôt qu'une cote d'angle.
- **Cotation** (E-12) : outil Cote ci-dessus ; le champ de valeur accepte nombre, quantité,
  expression ou paramètre ; Entrée crée la cote pilotante (`sketch.dimension`, une étape) et
  la géométrie suit. Une cote déjà déterminée par les autres contraintes n'échoue pas :
  l'éditeur propose une **cote de référence** (pilotée, affichée entre parenthèses, en
  tirets ; Entrée ou bouton). **Double-clic** sur une cote : modification en place
  (`sketch.set_dimension`, ou `sketch.set_driven` pour rendre pilotante une cote de
  référence) ; **glisser son texte** la déplace (`sketch.dimension.place`) ; une cote
  liée s'affiche `fx Longueur = 30 mm`.
- **Sélection multiple** (E-31/E-32 en 2D) : Maj/Ctrl+clic ajoute ou retire ; glisser dans
  le vide trace une boîte — de gauche à droite **fenêtre** (entités entièrement dedans,
  contour plein), de droite à gauche **capture** (entités touchées, contour en tirets). Une
  barre d'actions sous la vue propose les contraintes applicables à la sélection
  (`sketch.constrain` : horizontal sur plusieurs lignes, égal, parallèle, perpendiculaire,
  coïncident, tangent, milieu, symétrique, fixe), « Coter » et « Supprimer » ; **Suppr**
  efface la sélection (`sketch.delete`, entités et cotes, une étape ; l'arbre ne supprime
  pas l'esquisse en mode esquisse).
- **Diagnostic** (E-14) : couleurs par degrés de liberté inchangées ; les suggestions de
  contraintes sont repliées dans le panneau de propriétés.

- **Accrochage**, par priorité : point existant de l'esquisse (extrémité ▢, centre ⊕, point
  isolé ◇) à moins de ~10 px → contrainte `Coincident` ; sinon nœud de la grille mineure
  (si la grille est affichée, croix) ; puis, pour une ligne, **inférence** horizontale ou
  verticale par rapport au début du segment (guide pointillé, pastille « H » / « V ») →
  contrainte `Horizontal` / `Vertical`. Pas d'inférence quand l'extrémité est accrochée à
  un point existant (évite les contraintes redondantes).
- **Aperçu fantôme** : à chaque changement de la requête, la vue appelle
  `Registry::preview_interactive("sketch.draw", …)` (aperçu à blanc : rien n'est appliqué
  ni écrit, `Session::dry_run` vrai ; les aperçus consécutifs de l'interface ne font qu'une
  entrée d'audit, avec un compteur `repeat`) et dessine en tirets violets les entités et les contraintes que
  l'opération créerait, telles que le solveur les placerait. Le clic exécute **la même
  requête** : ce qui est montré est exactement ce qui est appliqué, en **une transaction
  par entité** (une étape d'annulation). Une requête refusée (géométrie dégénérée,
  contraintes conflictuelles) affiche son erreur près du curseur.
- **Glisser** : `sketch.drag_point` (cible souple au sens des moindres carrés,
  `Sketch::solve_with_drag`) est prévisualisé à chaque mouvement (une seule entrée d'audit
  pour tout le glisser) et appliqué une fois au relâchement (sa propre entrée). Les points totalement contraints ne bougent pas.
- **Couleurs** : chaque entité est colorée selon ses propres degrés de liberté (sortie
  `freedom` du solveur) : contrainte (noir / blanc), sous-contrainte (bleu) ; toute
  l'esquisse passe en orange si elle est sur-contrainte. Les contraintes manquantes sont
  suggérées dans le panneau de propriétés (voir « Esquisse sélectionnée » ci-dessus) et
  par `sketch.status` (champ `suggestions`).
- **Sans souris** : tout passe par les opérations du registre (`sketch.draw` — avec
  `dimensions` pour les valeurs tapées —, `sketch.drag_point`, `sketch.dimension`,
  `sketch.dimension.place`, `sketch.set_driven`, `sketch.constrain`, `sketch.delete`, et
  les opérations élémentaires `sketch.add_*`), utilisables depuis
  la palette, un script ou tout client du registre ; par exemple, paramètres de
  `sketch.draw` pour le premier segment de la capture ci-dessus (le point 6 est le coin
  supérieur droit du rectangle de démonstration) :

```json
{"sketch": "Profil",
 "shape": {"line": {"start": [80, 40], "end": [80, 62]}},
 "coincident": [{"handle": "start", "point": 6}], "vertical": true}
```

Raccourcis et préférences : communs à toute la suite, voir le README de `gustave-ui`.

### Captures

Captures de référence (la collection complète est dans `docs/captures/` du dépôt méta ;
les images affichées dans ce README sont copiées dans [`docs/captures/`](docs/captures/)) : `poncelet-demo-light.png`,
`poncelet-demo-dark.png`, `poncelet-apercu-operation.png`, `poncelet-palette-dark.png`,
`poncelet-trace-fantome.png` (`--show 'draw:line:80,40;80.3,62;55,62.2'`),
`poncelet-trace-fantome-dark.png` (`--show 'draw:rectangle:-30,50;-5.2,64.6'`),
`poncelet-3d-light.png` / `poncelet-3d-dark.png` (`--demo --size 1280x800`),
`poncelet-3d-selection.png` (`--show '3d:pick=Plaque/side[9:9];pick=Plaque/end & Plaque/side[9:12]'`),
`poncelet-3d-fantome.png` (`--theme dark --show '3d:pick=Plaque/end & Plaque/side[9:9];pick=Plaque/end & Plaque/side[9:12];op=design.chamfer{"distance": "3 mm"}'`),
`poncelet-3d-reprise.png` (`--show '3d:rollback=Plaque'`),
`poncelet-3d-insertion.png` (`--show '3d:rollback=Plaque;op=design.chamfer{"faces": ["Plaque/end"], "distance": "2 mm"}'`),
`poncelet-3d-plans.png` (`--show '3d:exec=design.plane{"name":"Plan1","base":"XY","distance":"25 mm"};exec=design.plane{"name":"Plan2","method":"angle","base":"YZ","axis":"Z","angle":"30 deg"};exec=design.axis{"name":"Axe1","method":"two_points","points":[[40,20,0],[40,20,10]]};exec=design.point{"name":"Point1","x":80,"y":40,"z":10};sketch=Plan1'`),
`poncelet-filetage.png` (`--show '3d:pick=Plaque/side[20:20];op=design.thread{"face":"Plaque/side[20:20]","target":"Conge1","designation":"M14x2","representation":"modeled"}'`),
`poncelet-percage.png` (`--show '3d:op=design.hole{"face":"Plaque/end","target":"Conge1","hole_type":"counterbore","size":"M6","positions":[[12,8],[68,8],[12,32],[68,32]],"extent":"through_all"}'`),
`poncelet-parametres.png` (`--show '3d:params;sketch=hauteur'`),
`poncelet-assemblage.png` (`--demo-assembly --show '3d:sketch=Axe1'`),
`poncelet-esquisse-suggestions.png` (`--show '3d:exec=sketch.create{"name":"Esquisse2"};exec=sketch.add_line{"sketch":"Esquisse2","start":[0,60],"end":[40,60.4]};exec=sketch.add_line{"sketch":"Esquisse2","start":[40,60.4],"end":[40.2,80]};sketch=Esquisse2'`),
`poncelet-masse.png` (`--show '3d:sketch=Conge1'`),
`poncelet-saisie-dynamique.png` (`--show 'draw:rectangle:-34,-12;-8,-26:28|14'`),
`poncelet-esquisse-cotee.png` (sans `--demo` : `--show '3d:exec=core.parameter.set{"name":"entraxe","value":"50 mm"};exec=sketch.create{"name":"Plaque"};exec=sketch.draw{"sketch":"Plaque","shape":{"rectangle":{"corner":[0,0],"opposite":[80,50]}},"dimensions":[{"kind":"width","value":"80"},{"kind":"height","value":"50"}]};exec=sketch.constrain{"sketch":"Plaque","kind":"fix","entities":[0]};exec=sketch.draw{"sketch":"Plaque","shape":{"circle":{"center":[15,25],"radius":4}},"dimensions":[{"kind":"diameter","value":"8"}]};exec=sketch.draw{"sketch":"Plaque","shape":{"circle":{"center":[65,25],"radius":4}},"dimensions":[{"kind":"diameter","value":"8"}]};exec=sketch.dimension{"sketch":"Plaque","entities":[0,12],"kind":"horizontal","value":"15","at":[7,12]};exec=sketch.dimension{"sketch":"Plaque","entities":[0,12],"kind":"vertical","value":"25","at":[8,8]};exec=sketch.dimension{"sketch":"Plaque","entities":[12,14],"kind":"horizontal","value":"entraxe","at":[40,40]};exec=sketch.dimension{"sketch":"Plaque","entities":[0,14],"kind":"vertical","value":"25","at":[58,10]};exec=sketch.dimension{"sketch":"Plaque","entities":[14,5],"driven":true,"at":[73,12]};edit=Plaque'`),
`poncelet-barre-3d.png` (`--show '3d:view=iso'`),
`poncelet-ruban-menu.png` (`--script` : clic sur « Choisir l'outil : Congé, Chanfrein »),
`poncelet-bijouterie-serti.png` (`tools/ux-run.sh tools/scenarios/bijouterie.toml --size 1280x800`, capture 7), `poncelet-ia-essai-reel.png` (essai réel avec un agent),
`poncelet-ia-indicateur.png` (`--show ai:indicator`), `poncelet-ia-journal.png` (`--show ai:journal`), `poncelet-ia-autorisations.png` (`--show ai`), `poncelet-ia-confirmation.png` (`--show ai:confirm`),
`poncelet-dialogue-structure.png` (`--show '3d:pick=Plaque/end & Plaque/side[9:9];pick=Plaque/end & Plaque/side[9:12];op=design.chamfer{"distance": "3 mm"}'`),
`poncelet-table-parametres.png` (`--show '3d:table'`),
`poncelet-support-esquisse.png` (`--show '3d:support'`),
`poncelet-suppression-impact.png` (`--show '3d:remove=Plaque'`),
`poncelet-percage-points.png` (`--show '3d:exec=design.sketch.create{"name":"Trous","face":"Plaque/end","body":"Conge1"};exec=sketch.draw{"sketch":"Trous","shape":{"point":{"at":[15,12]}}};exec=sketch.draw{"sketch":"Trous","shape":{"point":{"at":[65,12]}}};exec=sketch.draw{"sketch":"Trous","shape":{"point":{"at":[15,28]}}};exec=sketch.draw{"sketch":"Trous","shape":{"point":{"at":[65,28]}}};op=design.hole{"face":"Plaque/end","target":"Conge1","hole_type":"tapped","size":"M6","depth":"10 mm","points":["Trous/P0","Trous/P1","Trous/P2"]}'`).
Toutes avec `--demo --size 1280x800` sauf mention contraire, `--screenshot <fichier>`
sous `xvfb-run -s "-screen 0 1280x800x24"`, **`WAYLAND_DISPLAY` retiré de
l'environnement** (sinon la fenêtre s'ouvre sur la session Wayland et prend sa taille) ;
`poncelet-apercu-operation.png` : `--show 'sketch.add_circle{"sketch":"Profil","center":[62,20],"radius":"4 mm"}!preview'`,
`poncelet-palette-dark.png` : `--theme dark --show palette`.

Dépendances système sous Linux/X11 : `libxkbcommon-x11-0` et `libxcb-xkb1` (winit),
`libGL` (glow) et, pour wgpu sans GPU, `libegl1` + `libegl-mesa0` ; `xvfb` pour les tests
de captures (voir « Rendu » dans le README de `gustave-ui`).

### Tests de l'application

```sh
# depuis la racine du dépôt (dépendances par chemin vers ../gustave-ui tant que le
# dépôt méta incube les dépôts)
cargo test --workspace                       # cœur, CLI et application de bureau
GUSTAVE_SKIP_GUI_TESTS=1 cargo test          # sans les tests sous Xvfb
```

- `poncelet` (tests du binaire) : l'atelier dans un contexte egui sans fenêtre, piloté par
  des événements souris/clavier synthétiques (clics, clic droit, Échap, glisser d'un point)
  sur un vrai hôte de document ; esquisse : rectangle 40 × 20 tapé au clavier → deux cotes
  pilotantes en une étape, double-clic sur une cote → géométrie déplacée en une étape,
  cote liée au paramètre `Longueur` qui suit sa modification, cote sur-contraignante
  proposée en cote de référence, sélection par fenêtre / capture, Maj+clic, Suppr
  multiple en une étape, Entrée / Échap de trop restent dans l'esquisse, sessions identiques
  octet pour octet.
- `poncelet-app/tests/screenshot.rs` : lance `poncelet --screenshot` sous `xvfb-run`
  (ignoré si absent), en wgpu puis en glow, et vérifie que le PNG existe, n'est pas uniforme
  et que le thème sombre est plus sombre que le clair ; un second test rend un tracé scripté
  (`--show draw:…`) et vérifie la présence des pixels de la couleur « fantôme ».

## Performances mesurées (release)

| Cas | Temps |
|---|---|
| Plaque 100 × 50 × 10 avec 4 trous (esquisse + extrusion) | < 1 ms |
| Équerre en L (2 extrusions jointes, 2 enlèvements de 2 trous), reconstruction à froid | ≈ 12 ms |
| Suite de tests `poncelet-core` (debug, noyau optimisé) | ≈ 0,3 s |
| Pièce de 50 fonctions (plaque + 22 perçages paramétrés), recalcul à froid¹ | ≈ 256 ms |
| Même pièce, changement d'un paramètre (22 perçages à refaire)¹ | ≈ 220 ms |

¹ `cargo bench -p poncelet-cli --bench part` (divan, LTO « fat »), VM de 2 vCPU. Les calculs
tournent dans le fil coordinateur de `gustave-shell` (ADR-0017) : l'interface reste fluide
pendant ce temps, les aperçus de glissement sont « le dernier gagne » et les maillages sont
construits hors du fil d'interface.

## Limites connues

Liste complète pour la V1 : section « Limites connues » de [`CHANGELOG.md`](CHANGELOG.md).

- Noyau polyédrique : géométrie facettée (écart ≤ 0,01 mm) ; la coque déplace chaque
  sommet (solution de norme minimale des décalages de ses faces) et refuse un sommet où
  plus de trois plans ne se rejoignent pas (pointe de pyramide irrégulière…) ; `up_to`
  n'accepte qu'un plan ou une face parallèle au plan d'esquisse ; un perçage part de
  0,5 mm au-dessus de sa face ;
  congés facettés (rayon constant, coin sphérique seulement au coin convexe de trois arêtes
  de même rayon, ailleurs coins en onglet), chanfreins exacts. Les références d'un congé
  vivent dans sa propriété `edges` ; l'assistant graphique de reconnexion ne sait pas
  encore choisir un sommet dans la vue 3D (boutons du panneau seulement). Le STEP exporté est donc à faces planes (un cylindre devient un
  prisme de facettes) ; un corps importé est maillé (surfaces courbes approchées à la
  tolérance) et n'a pas d'arbre de construction : seuls matériau/densité se modifient,
  et réimporter le fichier crée un nouveau corps.
- Filetages modélisés :
  - les sommets arrondis des profils Whitworth (G, R, Rc, Rp) sont tronqués de 0,03·P
    côté mâle, dans la tolérance de `d`. Côté taraudage, la face est portée au-dessus de
    l'arrondi de sommet de l'écrou (environ 0,09·P sur le rayon, dans la tolérance de
    `D1`). Une petite marche subsiste à la fin du filet ;
  - le booléen BSP est sensible aux contacts presque dégénérés. L'hélice est reprise
    avec d'autres décalages angulaires en cas d'échec, mais un échec reste possible
    (message explicite ; la représentation cosmétique reste disponible) ;
  - environ 6 600 triangles pour un M10 × 12 mm ; le booléen prend 80 ms en debug.

  Un filetage est mesuré sur la face entière : un cône ou un cylindre partiel (moins
  d'un tour) est refusé. Les classes 3A / 3B, les petits pas fins (sans 6H / 6g) et les
  UNEF ne sont pas recoupés : voir `PROVENANCE.md`. Les avant-trous sont des pratiques
  d'atelier, documentées par ligne.
- Une répétition ou un miroir de fonctions recopie l'outil de ces fonctions (outil
  d'extrusion, de révolution ou de perçage), pas leurs congés ; les instances qui sortent
  du corps sont ignorées par le booléen comme pour l'original.
- Les noms de faces contiennent le nom de la fonction : renommer une fonction renomme ses
  faces (les références stockées passent alors par la correspondance géométrique).
- Une fonction supprimée (`suppressed`) qui est la cible d'une autre bloque celle-ci
  (pas encore de « passage » de la forme précédente). Réordonner ne raccorde pas les
  chaînes de corps (seule l'insertion à la barre le fait).
- Application de bureau : picking par lancer de rayons CPU et non par tampon d'identifiants GPU
  (identique sous les deux moteurs, 0,01 ms à 1 M triangles) ; un perçage n'affiche pas
  encore son repère en 3D (le cœur publie `frame` et `hole_axes`, l'application ne les
  trace pas) ; la mesure de face du dialogue de filetage lit le solide du cache de formes
  (sans forme en cache, la liste n'est pas filtrée) ; les candidats d'un filetage « à
  réparer » sont relus depuis le message d'erreur du cœur ; les verdicts d'appairage
  restent en anglais ; la révolution garde le
  formulaire générique ; pas de matériaux ; les libellés d'historique
  (« Add circle… », « Rollback after… ») et les descriptions d'opérations restent en
  anglais.
- Assemblages : pas de sous-assemblages (une pièce insérée ne peut pas contenir
  d'occurrences), pas de liaisons d'engrenage / came ni de butées ; le STEP exporté ne
  partage pas la géométrie entre occurrences (un solide placé par occurrence) ; les
  chemins des pièces sont enregistrés tels que donnés ; une pièce modifiée n'est vue
  qu'après `design.component.reload` ; un `core.property.set` direct sur une liaison ne
  résout pas (`satisfied = false` jusqu'à `design.assembly.solve`). Dans l'interface,
  les références de construction d'une pièce insérée ne sont pas dessinées (liste du
  dialogue de liaison), le glisser ne propose pas de rotation libre explicite (il tire un
  point) et le calcul des interférences est refait par le fil de calcul à chaque
  changement de placement (aperçus compris).
- Les opérations lisent le cache global : une session doit utiliser
  `poncelet_core::features()` (c'est le cas de `poncelet-cli`).
