# Scénarios d'interface de Poncelet (`--script`)

Le pilote de scénarios fait utiliser la **vraie application** par un programme ou un agent
relecteur d'ergonomie, sans outil d'automatisation externe : Poncelet lit une liste
d'étapes TOML, injecte de vrais événements egui (souris, molette, clavier, texte) au début
de chaque image, capture la fenêtre en PNG et écrit des vidages texte de l'interface
(widgets visibles et leurs coordonnées, mode, sélection, arbre, dialogue ouvert, toasts).
À la fin du scénario, l'application se ferme.

```sh
# Depuis repos/poncelet : serveur X virtuel privé, binaire de publication, nettoyage.
tools/ux-run.sh tools/scenarios/exemple.toml --demo
tools/ux-run.sh tools/scenarios/plaque.toml               # document vide
tools/ux-run.sh mon-scenario.toml --demo-assembly --size 1280x800 --theme dark

# Directement (un affichage X doit exister) :
poncelet --script scenario.toml [--size 1600x1000] [--demo | --demo-assembly | CHEMIN]
```

`tools/ux-run.sh` construit `poncelet` en mode publication dans
`$CARGO_TARGET_DIR` (défaut `~/.cache/gustave-target/ux-driver`), sauf si `PONCELET_BIN`
désigne un binaire déjà construit ; il lance un `Xvfb` privé (`-displayfd`, plusieurs
scénarios peuvent tourner en parallèle), retire `WAYLAND_DISPLAY` pour forcer X11, impose
`--size 1600x1000` si aucune taille n'est donnée et rend le code de sortie de `poncelet`.

**Codes de sortie** : `0` scénario terminé ; `1` échec d'une étape (message sur stderr :
`poncelet: script: step 9 (click label "Lissage"): label "Lissage" not found…`) ou fenêtre
fermée avant la fin ; `2` scénario illisible (syntaxe, action inconnue, option sans
action : le message nomme l'étape) ou arguments invalides. Les captures et vidages déjà
écrits restent sur le disque. Une étape vide (`[[step]]` seul, ou avec un `comment` seul,
par exemple en fin de fichier ou comme titre de section) est ignorée ; les numéros
d'étape restent ceux du fichier.

Les préférences de l'utilisateur ne sont ni lues ni écrites (comme `--screenshot`) : un
scénario se rejoue à l'identique.

## Syntaxe

Un scénario est une suite de tables `[[step]]` exécutées dans l'ordre. **Chaque étape
contient exactement une action**, plus d'éventuelles options. Les coordonnées sont en
points egui (pixels logiques ; avec `pixels_per_point = 1`, ce sont des pixels de la
capture), origine en haut à gauche de la fenêtre.

| Action | Effet |
|---|---|
| `move = [x, y]` | déplace le pointeur |
| `click = [x, y]` | clic (déplacement, appui, relâchement sur trois images) |
| `double_click = [x, y]` | double clic |
| `drag = { from = [x, y], to = [x, y], button = "left", steps = 10 }` | glisser : appui, `steps` déplacements intermédiaires, relâchement |
| `scroll = { at = [x, y], delta = [dx, dy] }` | molette en points ; `dy > 0` fait « descendre le contenu » (dans la vue 3D : zoom avant) |
| `key = "S"` | appui puis relâchement d'une touche (noms egui : `A`…`Z`, `Num0`…`Num9`, `Enter`, `Escape`, `Tab`, `Delete`, `Backspace`, `Space`, `F1`…, `ArrowUp`… ; alias `Esc`, `Echap`, `Entrée`, `Suppr`) |
| `text = "80"` | événement de saisie de texte (ce que produit la frappe de caractères) |
| `click_label = "Esquisse"` | clic au centre du widget dont le nom accessible correspond |
| `double_click_label = "…"` | double clic sur un widget désigné par son nom |
| `hover_label = "…"` | survol d'un widget (infobulles : faire suivre d'un `wait_frames = 40`) |
| `wait_frames = n` | laisse passer `n` images |
| `wait_idle = true` | attend que le travailleur de calcul, l'aperçu du dialogue et les commandes en attente soient au repos (trois images de suite) ; délai maximal `timeout` (60 s par défaut) |
| `capture = "sortie/etape.png"` | capture PNG de la fenêtre |
| `dump = "sortie/etape.txt"` | vidage texte de l'état de l'interface (voir plus bas) |
| `close_window = true` | demande de fermeture de la fenêtre, comme sa croix : document modifié → la question « Enregistrer / Ne pas enregistrer / Annuler » s'affiche (capturable) ; document non modifié → la fenêtre se ferme et le scénario s'arrête avant son terme |
| `follow_parts = true` | à partir de cette étape, « Ouvrir la pièce » (assemblage) ouvre la pièce **dans cette fenêtre**, comme Ouvrir (question des modifications si l'assemblage est modifié), au lieu d'un nouveau processus que le pilote ne voit pas ; `false` arrête de suivre. Sans cette étape, l'ouverture n'est que notée (toast) |

| Option | Valeurs |
|---|---|
| `button` | `"left"` (défaut), `"right"`, `"middle"` (clics et glisser) |
| `mods` | liste parmi `"ctrl"`, `"shift"`, `"alt"` ; tenus pendant toute l'étape (`click` avec `mods = ["shift"]` : Maj+clic ; `key = "Z"` avec `mods = ["ctrl"]` : Ctrl+Z). Toujours au niveau de l'étape, jamais dans la table `drag` : `drag = { … }` puis `mods = ["shift"]` sur la même étape |
| `nth` | rang de la correspondance pour `*_label` (0 par défaut) |
| `role` | restreint `*_label` à un rôle AccessKit (`"Button"`, `"TextInput"`, `"CheckBox"`, `"ComboBox"`, `"Label"`, `"TreeItem"`…) |
| `exact` | `true` : `*_label` ne retient que le nom exact (niveaux 1 et 2 ci-dessous), jamais une sous-chaîne ni une infobulle |
| `timeout` | délai maximal de `wait_idle`, en secondes |
| `comment` | texte libre, ignoré |

Les chemins relatifs de `capture` et `dump` partent du **dossier courant** ; les dossiers
manquants sont créés. Après chaque étape d'entrée, le pilote laisse passer deux images
pour que l'interface se mette à jour avant l'étape suivante.

### Désignation par libellé

`click_label`, `double_click_label` et `hover_label` cherchent parmi les widgets visibles
de l'arbre d'accessibilité (AccessKit) produit par egui, dans cet ordre :

1. nom exact (première ligne du nom accessible : le libellé visible) ;
2. même nom sans tenir compte de la casse ;
3. nom contenant le texte (sans casse) ;
4. infobulle contenant le texte (sans casse), par exemple `"Raccourci : F"`.

Les niveaux 3 et 4 ignorent les widgets au rôle `Unknown` (conteneurs sans rôle propre) et
sont sautés avec `exact = true`. Le premier niveau qui trouve quelque chose l'emporte ;
`nth` choisit parmi ses correspondances : d'abord celles des fenêtres flottantes
(dialogues, fenêtres surgissantes, menus ouverts, marquées `FLOATING` dans le vidage),
dessinées par-dessus les panneaux, puis les autres dans l'ordre du vidage (barre de titre,
barre d'outils, panneaux, vue). Ainsi `click_label = "Exporter"` atteint le bouton du
dialogue ouvert plutôt que celui du ruban. Un widget hors de la fenêtre est ignoré ; un widget désactivé est cliqué quand
même, avec un avertissement sur stderr. Un champ de saisie sans libellé propre porte son
texte d'aide (`"valeur avec unité ou = expression"`).

## Le vidage (`dump`)

```text
# Poncelet: interface state (step 7, frame 26)
window: 1600x1000 points, pixels_per_point=1, pointer=[405, 68]
mode: part (Pièce)                         ← part | sketch | assembly
active_tool: none                          ← outil de tracé du shell (rectangle, line…)
document: support-moteur (modified) revision=15 busy=false
selection: Conge1 (id …)
workbench.mode: Model
workbench.picks: [Face Plaque/end]         ← faces/arêtes cliquées dans la vue 3D
workbench.active_field: design.fillet Some("edges")
viewport.highlighted: [Plaque · Plaque/end]   ← éléments surlignés dans la vue 3D
viewport.hover_point: Plaque · Plaque/side[0] at [12.000, 0.000, 4.500]
sketch.tool: Rectangle                     ← en esquisse seulement
sketch.dynamic_input: Width="80", Height="50"
sketch.selected: 2 entities, 1 dimensions, 0 constraints   ← symboles de contrainte à part
dialog: design.fillet computing=false needs_confirmation=false
dialog.params: {"target":"Plaque","edges":[],"faces":[]}
dialog.preview_error: …                    ← erreur de l'aperçu à blanc
dialog.preview_changes: + Extrude1 (design.extrude) added

## Toasts (1)
- [Success] Extrusion : appliqué

## Document tree
- Objets — 2
  - Plaque — design.extrude
  - Conge1 — design.fillet [ERROR: …]

## Visible widgets (87; coordinates in points, click at `center`)
#13  Button         "Congé" rect=[384, 46, 42, 44] center=[405, 68] tip="Arrondit les arêtes…"
#86  TextInput      "valeur avec unité ou = expression" rect=[…] center=[1396, 353]
#83  CheckBox       "Masqué" rect=[…] center=[1360, 710] checked=false
#28  Button         "Rien à rétablir" rect=[…] center=[1480, 74] DISABLED
```

Chaque widget indique son rôle, son nom, son rectangle `[x, y, largeur, hauteur]`, son
centre (le point à cliquer), et selon le cas `tip=` (infobulle), `value=` (contenu d'un
champ), `checked=` (bouton enfoncé, case cochée, section dépliée), `DISABLED`, `FOCUSED`,
`OFFSCREEN`, `FLOATING` (dans une fenêtre flottante).

## Conseils

- **Commencer par un `dump`** (et une `capture`) pour connaître les libellés et les
  coordonnées, puis écrire la suite. Préférer `click_label` aux coordonnées : il survit
  aux changements de mise en page et de taille de fenêtre.
- Mettre un `wait_idle = true` après tout ce qui recalcule (ouverture d'un document,
  validation d'un dialogue, saisie d'une valeur dans un dialogue avec aperçu), avant une
  capture ou un vidage.
- La vue 3D et la vue d'esquisse ne sont pas décrites widget par widget : y cliquer par
  coordonnées, en s'aidant de la capture. Les coordonnées dépendent de `--size` ; garder
  la même taille (1600x1000 par défaut avec `ux-run.sh`) entre l'exploration et le
  scénario final.
- La saisie dynamique des outils d'esquisse se fait avec `text` (un nombre tapé remplit
  le premier champ), `key = "Tab"` pour passer au champ suivant, `key = "Enter"` pour
  valider (voir `scenarios/plaque.toml`).
- `key = "A"` n'envoie que la touche, pas le caractère : pour écrire dans un champ, le
  cliquer puis utiliser `text`. Inversement, les raccourcis (`S`, `E`, `R`…) sont ignorés
  tant qu'un champ de texte a le focus : `key = "Escape"` ou un clic dans la vue le lui
  retire.
- Les infobulles apparaissent après un délai : `hover_label` puis `wait_frames = 40`.
- Les libellés suivent la langue de l'interface (`--lang fr|en`) ; un scénario écrit en
  français ne trouve pas ses libellés en anglais.

## Pièges et limites

- Le pilote ne voit que ce qu'egui expose à l'accessibilité : un widget dessiné à la main
  sans information d'accessibilité n'a pas de nom (il n'apparaît pas dans le vidage). Les
  boutons, éléments de menu, sections repliables et boutons de la barre d'outils de
  `gustave-widgets` en ont. Les lignes de l'arbre ont le rôle `TreeItem` et le nom de
  l'objet (`checked=true` : ligne sélectionnée) ; les points de la frise de l'historique
  sont des boutons « Historique : <étape> » (`click_label = "Profil"` atteint l'arbre, pas
  la frise). Le champ de l'éditeur de cote s'appelle « Valeur de la cote ». Les
  libellés de la colonne de gauche de Propriétés (« Plan de base », « Première entité »…)
  sont des `Label` à leur texte entier, même coupé à l'écran. Un bouton du ruban replié
  en icône garde son libellé entier comme nom (`click_label = "Paramètres"`). Les onglets
  du ruban (ADR-0041) ont le rôle `Tab` (`toggled=true` : onglet actif) ; un outil d'un
  autre onglet se clique après son onglet (`click_label = "Inspecter"`, `role = "Tab"`),
  ou s'atteint par son raccourci ou la palette, qui ne dépendent pas de l'onglet.
- Le vidage écrit `workbench.failing_edge: …` quand un congé ou un chanfrein est refusé :
  c'est l'arête tracée en rouge dans la vue. Hors esquisse, `viewport.highlighted` liste
  les éléments surlignés (sélection, éléments retenus par le dialogue ; `corps · nom
  persistant`, ou le corps seul) et `viewport.hover_point` l'élément sous le curseur et son
  point 3D (ou `none`).
- L'arbre d'accessibilité et l'état sont ceux de l'image précédente : après une action qui
  ouvre une fenêtre animée, laisser passer quelques images (`wait_frames`) avant de
  chercher ses widgets.
- Le double clic repose sur l'horloge réelle (deux clics à moins de 0,3 s) : sur une
  machine très chargée, il peut être vu comme deux clics simples.
- Sous Xvfb, le rendu passe par le pilote logiciel ou le GPU disponible : les captures ne
  sont pas comparables au pixel près d'une machine à l'autre.
