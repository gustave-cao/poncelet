# poncelet

Poncelet, l'application de modélisation 3D paramétrique de la suite Gustave : pièces
(aujourd'hui), assemblages et mises en plan (plus tard). Ce dépôt contient le **cœur sans
interface** et la **ligne de commande** ; l'application graphique `poncelet` est construite
dans `gustave-ui`.

- Licence : Apache-2.0
- Spécification : `docs/04-APPLICATIONS.md` (Poncelet), `docs/01-ARCHITECTURE.md` §2–§4,
  `docs/12-IA.md`, `docs/13-FONCTIONNALITES-DIFFERENCIANTES.md` §1.2 du dépôt méta.
- Statut : premières fonctions de pièce (extrusion, révolution, booléens, congés et
  chanfreins sur arêtes nommées, état « à réparer » et reconnexion, matériaux, propriétés
  de masse, exports maillés et STEP, import STEP, profileur de reconstruction).

## Crates

| Crate | Rôle |
|---|---|
| `poncelet-core` | Fonctions `design.extrude` / `design.revolve` sur le document Gustave, congés / chanfreins `design.fillet` / `design.chamfer` (sélections d'arêtes persistantes, état « à réparer »), corps importés `design.import`, conversion esquisse → profils, cache de formes, matériaux, opérations `design.*`. |
| `poncelet-cli` | Binaire `poncelet-cli` : la CLI Gustave (`gustave_cli::main_with`, nom affiché `poncelet`) avec les opérations `design.*`. |

Dépendances : `gustave-core` (document, API, esquisses, CLI) et `gustave-kernel`
(`kernel-api`, `kernel-mesh`, `kernel-step`) par chemin + version ; `serde`, `serde_json`, `schemars` —
licences MIT/Apache-2.0, voir `deny.toml`.

## Modèle de document

Une pièce vit dans un document Gustave ordinaire, à côté de ses paramètres
(`core.parameter`) et de ses esquisses (`sketch.sketch`, cotes pilotées par expressions).

| Type d'objet | Propriétés |
|---|---|
| `design.extrude` | `profile` (référence à une esquisse), `distance` (expression de longueur), `symmetric`, `direction` (`normal`/`reverse`) |
| `design.revolve` | `profile`, `axis` (`X`, `Y` ou identifiant d'une ligne de l'esquisse, ex. `E5`), `angle` (expression d'angle, 360 deg par défaut) |
| communes | `plane` (`XY` par défaut, `XZ`, `YZ`), `plane_offset`, `operation` (`new`, `join`, `cut`, `intersect`), `target` (référence au corps visé), `material` ou `density` |
| `design.fillet` | `target` (référence à la version précédente du corps), `edges` (sélections persistantes, JSON : `{"select": "edge", "id": "Extrude1/end & Extrude1/side[2:5]", "at", "dir", "size"}` ou `{"select": "face", "id": "Extrude1/end", …}` = toutes les arêtes de la face), `radius` (expression de longueur), `tolerance` (écart cordal, 0,01 mm par défaut) |
| `design.chamfer` | `target`, `edges` (comme ci-dessus), `distance` (expression de longueur), `angle` (expression d'angle, facultatif : distance sur `reference_face` + angle depuis cette face), `reference_face` (nom de face) |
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

**Matériaux intégrés** (g/cm³) : acier 7,85 (par défaut), aluminium 6061 2,70, ABS 1,04,
PLA 1,24, chêne 0,75, laiton 8,50. Un corps hérite du matériau de sa première fonction.

## Nommage topologique persistant

Les courbes non « construction » de l'esquisse résolue deviennent des profils dont les
étiquettes de segment sont les **identifiants d'entités de l'esquisse** (et celle d'une
boucle, le plus petit identifiant de ses segments). Les faces s'appellent donc
`Extrude1/side[2:5]` (face latérale balayée par la ligne E5 de la boucle E2),
`Extrude1/start`, `Extrude1/end`, `Revolve1/rev[…]`, et après un booléen
`Cut1/in0(Extrude1/side[2:5])`. Changer une cote ne change aucun nom ; les tests le
vérifient (la face du bord inférieur garde son nom et sa normale −Y quand la largeur
change, et se retrouve par descendance après un enlèvement de matière).
`design.face.resolve` applique la résolution du noyau : nom exact → descendance →
correspondance géométrique → échec explicite.

Les **arêtes** sont nommées par leurs deux faces (`design.edge.list`) :
`Extrude1/end & Extrude1/side[2:5]`, avec `#k` quand les deux faces se touchent en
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
`design.repair.list` détaille pour chaque congé / chanfrein comment chaque référence se
résout et, pour les références perdues, les candidats classés (même lignée d'abord, puis
distance) ; `design.repair` reconnecte une référence à une arête ou une face du corps
courant (ou la retire). Annuler la réparation rend l'état à réparer.

Les coordonnées de l'esquisse sont recalées sur une grille de 1 nm avant la construction :
le bruit d'arrondi du solveur ne change ni les solides ni leur `shape_key`
(recalcul déterministe, y compris après enregistrement et rechargement).

## Opérations (`design.*`)

| Opération | Risque | Rôle |
|---|---|---|
| `design.extrude` | write | Extrusion d'une esquisse (nouveau corps ou booléen sur un corps) |
| `design.revolve` | write | Révolution autour de X, Y ou d'une ligne de l'esquisse |
| `design.set_operation` | write | Changer `operation` / `target` d'une fonction |
| `design.material.set` | write | Matériau ou densité d'un corps |
| `design.plate` | write | Paramètres + esquisse rectangulaire entièrement contrainte + 4 trous + extrusion, en un appel |
| `design.export` | write | STL binaire/ASCII, OBJ, GLB, 3MF, STEP (`.step`/`.stp` AP214, `step-ap242`, option `faceted`) — un corps ou tous ; rien n'est écrit en aperçu à blanc |
| `design.import` | write | STEP → un corps `design.import` par solide placé (unités converties, occurrences d'assemblage, surfaces courbes maillées à `tolerance`), entités non prises en charge et solides non fermés signalés |
| `design.fillet` | write | Congé de rayon constant sur des arêtes nommées ou toutes les arêtes de faces (chaînes tangentes, coins sphériques) ; refusé sans rien créer si le congé échoue |
| `design.chamfer` | write | Chanfrein exact (distances égales, ou distance + angle depuis une face) ; refusé sans rien créer s'il échoue |
| `design.edge.list` | read | Arêtes avec nom persistant, longueur, milieu, direction, convexité (filtre par face) |
| `design.repair.list` | read | Congés / chanfreins : résolution de chaque référence, références perdues et candidats |
| `design.repair` | write | Reconnecter (ou retirer) une référence d'arête perdue |
| `design.face.list` | read | Faces avec nom persistant, aire, normale, centre |
| `design.face.resolve` | read | Retrouver une face mémorisée |
| `design.mass_properties` | read | Volume, aire, masse, centre de gravité, inerties, boîte englobante (surcharge de matériau/densité possible) |
| `design.check` | read | Fermé / 2-variété / orienté par corps + objets en erreur |
| `design.profile.check` | read | Pourquoi une esquisse ne fait pas un profil (boucle ouverte localisée, embranchement, sur-contrainte…) |
| `design.body.list`, `design.material.list` | read | Corps et matériaux |
| `design.profile_rebuild` | read | Profileur de reconstruction : temps par objet, part, conseils |

Les opérations qui créent (`design.extrude`, `design.revolve`, `design.plate`) renvoient
la liste uniforme `created` (`{kind, id, name}` pour chaque objet : paramètres, esquisse,
fonction). Une esquisse se trace aussi en une seule opération (`sketch.draw`, une entité et
ses contraintes inférées en un pas d'annulation), et plusieurs opérations se regroupent en
une transaction annulable d'un coup avec `core.batch`.

**STEP.** `design.export` écrit chaque corps comme un solide B-rep (`MANIFOLD_SOLID_BREP`
à faces planes `ADVANCED_FACE` : les facettes coplanaires d'une même face nommée sont
fusionnées, une face latérale d'extrusion reste une seule face ; plusieurs corps forment un
assemblage), via `kernel-step`. `design.import` relit un STEP (AP203/AP214/AP242) : les faces
planes sont reprises exactement, les surfaces courbes maillées à la tolérance demandée ; les
faces du corps importé s'appellent `<corps>/imported[i]` et le corps peut ensuite être
percé, assemblé ou intersecté par des fonctions ordinaires (`target`).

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
poncelet-cli run design.profile_rebuild -d plaque.gustaveproj

# Congés et chanfreins (arêtes nommées, ou toutes les arêtes d'une face)
poncelet-cli run design.edge.list -d plaque.gustaveproj -p '{"face": "Plate/end"}'
poncelet-cli run design.fillet -d plaque.gustaveproj -p '{"faces": ["Plate/end"], "radius": "1.5 mm"}' --dry-run
poncelet-cli run design.fillet -d plaque.gustaveproj -p '{"faces": ["Plate/end"], "radius": "1.5 mm"}'
poncelet-cli run design.chamfer -d plaque.gustaveproj \
  -p '{"edges": ["Plate/start & Plate/side[2:2]"], "distance": 2, "angle": 30, "reference_face": "Plate/start"}'
poncelet-cli run design.repair.list -d plaque.gustaveproj
poncelet-cli run design.repair -d plaque.gustaveproj -p '{"feature": "Fillet1", "reference": 0, "face": "Plate/end"}'
```

## Performances mesurées (release)

| Cas | Temps |
|---|---|
| Plaque 100 × 50 × 10 avec 4 trous (esquisse + extrusion) | < 1 ms |
| Équerre en L (2 extrusions jointes, 2 enlèvements de 2 trous), reconstruction à froid | ≈ 12 ms |
| Suite de tests `poncelet-core` (debug, noyau optimisé) | ≈ 0,3 s |

## Limites connues

- Noyau polyédrique : géométrie facettée (écart ≤ 0,01 mm), pas de coques ni de dépouille ;
  congés facettés (rayon constant, coin sphérique seulement au coin convexe de trois arêtes
  de même rayon, ailleurs coins en onglet), chanfreins exacts. Les références d'un congé
  vivent dans sa propriété `edges` : il n'y a pas encore d'assistant graphique de
  reconnexion (opérations `design.repair.list` / `design.repair` seulement). Le STEP exporté est donc à faces planes (un cylindre devient un
  prisme de facettes) ; un corps importé est maillé (surfaces courbes approchées à la
  tolérance) et n'a pas d'arbre de construction : seuls matériau/densité se modifient,
  et réimporter le fichier crée un nouveau corps.
- Les plans d'esquisse sont `XY`, `XZ`, `YZ` (avec décalage) ; pas encore de plan sur une
  face ni de répétitions.
- Les noms de faces contiennent le nom de la fonction : renommer une fonction renomme ses
  faces (les références stockées passent alors par la correspondance géométrique).
- Une fonction supprimée (`suppressed`) qui est la cible d'une autre bloque celle-ci
  (pas encore de « passage » de la forme précédente, ni de barre de reprise).
- Les opérations lisent le cache global : une session doit utiliser
  `poncelet_core::features()` (c'est le cas de `poncelet-cli`).
