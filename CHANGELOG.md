# Journal des modifications

Toutes les modifications notables de Poncelet sont consignées ici. Le format suit
[Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) et le projet adopte le
[versionnage sémantique](https://semver.org/lang/fr/). Tant que la version majeure est 0,
une version mineure peut rompre la compatibilité.

## [Non publié]

## [0.1.1] — 2026-11-27

Deuxième publication publique de Poncelet, toujours en **version alpha**. Trois
nouveautés : piloter Poncelet avec une IA (MCP), les outils de bijouterie et l'onglet
Bijouterie du ruban, avec son second bandeau.

> **Avertissement — version alpha.** Poncelet est utilisable pour essayer et faire des
> retours, pas pour un travail de production. Le format des fichiers `.gustave` peut encore
> changer, les tables de filetage, de perçage et de visserie ont été relues par le
> mainteneur mais pas validées physiquement, celles de la bijouterie (tailles, densités,
> tours de doigt, titres) sont compilées avec l'aide d'une IA à partir de sources citées
> et restent à relire, les
> plugins sont une première version (protocole v0 : n'installer que des plugins de
> confiance), et le noyau géométrique est polyédrique (surfaces courbes facettées).
> Gardez une copie de vos fichiers.

### Notes de version

- **Piloter Poncelet avec une IA (MCP).** Une seule commande :
  `claude mcp add poncelet -- poncelet-cli mcp connect`. Si Poncelet est ouvert, l'agent
  travaille en direct sur les documents de la fenêtre : chaque opération est un pas
  d'annulation marqué « IA · », la vue se met à jour aussitôt, l'indicateur « IA
  connectée » ouvre le journal. Poncelet fermé, le même pont sert les fichiers sans
  interface (`--root`, `--profile`, `--no-autosave`). Plusieurs documents par session
  (`documents_list`, `documents_open`, `documents_create`, `documents_save`…), chemins
  confinés aux dossiers de travail. **Autorisations** réglées par vous seul (Ctrl+K
  « Autorisations de l'IA… ») : lecture, écriture, destructions, réseau, processus
  externes, listes d'opérations ; ce qui dépasse demande une confirmation (une fois,
  pour la session, refuser). Le modèle peut lire ses droits, jamais les changer. Un
  fichier modifié hors de Poncelet est rechargé, ou la question est posée s'il a des
  changements non enregistrés.
- **Bijouterie.** Pierres taillées paramétriques (17 tailles, proportions d'une source
  citée), estimation avant l'achat (dimensions, carats, tailles calibrées), ajustement du
  modèle à sa vraie pierre (mesures, poids pesé, photo) et comparaison (feuille 1:1,
  gabarits 3D, mire photo) ; sertis (griffes, clos, demi-clos, rail, tension, illusion,
  grain, affleurant, logement ; rangs et pavés à grains partagés ; états « serti » et
  « ouvert ») ; bagues (tour de doigt, épaulements, siège, cathédrale), changement de
  taille, apprêts ; **vérifier avant la fonte** (erreurs bloquantes, avertissements par
  pierre), export STL du métal pour la fonte, tige de coulée, récapitulatif (poids du
  métal, cire, résine, titre légal) et conseils d'impression 3D. Deux revues critiques
  indépendantes ont été traitées avant la publication. Toutes ces fonctions sont des
  opérations du registre : la ligne de commande et une IA connectée s'en servent comme
  l'interface (`design_gem`, `design_setting`, `design_ring`…).
- **Ruban à onglets.** Un onglet **Bijouterie** rejoint Solide, Inspecter et Outils dans
  une pièce. C'est le seul onglet à sous-onglets : un second bandeau y montre ses pages
  Pierres, Sertis, Bagues et apprêts, Fabrication, et disparaît sous les autres onglets.
  La page choisie est mémorisée par onglet ; `--ribbon jewelry/settings` et la palette
  (« Onglet du ruban : Bijouterie › Sertis ») y mènent directement.
- **Numérotation.** Poncelet passe en 0.1.1. Les crates partagées modifiées passent en
  0.1.1 (`gustave-core`, `gustave-ui`) ; `gustave-kernel` et `cuvier`, inchangés, restent
  en 0.1.0. Les cinq dépôts portent l'étiquette `v0.1.1`, à laquelle Poncelet prend ses
  dépendances Git.
- **Plateformes et binaires non signés** : comme la 0.1.0-alpha.1 (Linux `.tar.gz` et
  AppImage, Windows `.zip`, macOS `.app` Apple Silicon et Intel, `SHA256SUMS.txt` ; voir
  ses notes pour le contournement de SmartScreen et de Gatekeeper). Les paquets
  contiennent désormais le fichier `NOTICE` (Copyright 2026 Gustave contributors,
  Apache-2.0) à côté de `LICENSE`.

<!-- fin des notes de version -->

### Piloter Poncelet avec une IA (MCP, ADR-0043) : ajouté
- **Piloter Poncelet avec une IA (MCP, ADR-0043)** : `claude mcp add poncelet --
  poncelet-cli mcp connect` suffit. Poncelet ouvert héberge le serveur MCP (socket local
  à jeton, réservé à l'utilisateur) : l'agent travaille sur les documents ouverts, chaque
  opération est un pas d'annulation marqué « IA · », la vue se rafraîchit aussitôt ;
  indicateur « IA connectée » et journal des opérations de l'IA. Poncelet fermé, le même
  pont sert les fichiers sans interface (`--profile`, `--root`, `--no-autosave`).
- Plusieurs documents par session MCP : `documents_list`, `documents_active`,
  `documents_open`, `documents_create`, `documents_save`, `documents_close`, paramètre
  `document` sur chaque opération, une ressource par document ouvert ; chemins confinés
  aux dossiers de travail (`..`, liens qui sortent, `.git` refusés).
- **Autorisations de l'IA** (Ctrl+K, menu ☰) : lecture, écriture, destructions, réseau,
  processus externes, listes d'opérations toujours autorisées ou interdites, dossiers de
  travail ; ce qui dépasse demande une confirmation (une fois, toujours pour cette
  session, refuser). Enregistrées dans les préférences ; le modèle peut les lire
  (`permissions_get`), jamais les changer.
- Un fichier ouvert modifié hors de Poncelet est rechargé s'il n'a pas de changements non
  enregistrés ; sinon « Recharger / Garder ma version ».

### Piloter Poncelet avec une IA (MCP, ADR-0043) : modifié
- `poncelet-cli mcp serve` : `--doc` facultatif, plusieurs documents, `--root` ; les outils
  `core_history_*` ne sont plus proposés aux modèles (l'historique reste un geste de
  l'utilisateur, ADR-0014).

### Bijouterie : corrections de la seconde revue (doc 24)

- **Vérifier avant la fonte n'accepte plus un bijou impossible** (F-02 à F-07) : un
  fichier à plusieurs corps de métal (tête à part, flottante ou posée sur l'anneau ;
  cadre de halo), une paroi ou une griffe mince près d'une pierre, une plaque sous la
  paroi minimale (mesurée loin des pierres), une pierre sans serti, dans le métal ou dont
  la pointe sort au dos, un rondiste au-dessus du métal, une griffe ou une paroi sous le
  minimum de fonte sont des **erreurs**. Restent des avertissements, regroupés par
  pierre : les arêtes effilées au bord d'un siège et les cloisons entre pierres d'un rang
  (0,15 mm entre rondistes, Stuller). L'ouverture minimale vaut pour les trous de
  lumière. Une tige de coulée modélisée est signalée.
- **L'export pour la fonte suit le contrôle** (F-07) : refusé dès la première erreur,
  citée dans le message (`force` passe outre).
- **Grains partagés des rangs** (F-01) : deux par intervalle, deux à chaque bout d'une
  ligne, un au creux de trois pierres dans un pavé en quinconce ; un serti grain sans
  grain est une erreur. Avant, une alliance sortait sans un seul grain.
- **Halo** (F-05) : cadre de 0,8 mm au moins, assez épais pour les culasses, bord de
  0,6 mm ; le dialogue et le résultat disent que le cadre est à relier à l'anneau.
- **Serti** : le dialogue propose d'office l'anneau comme corps à fusionner (F-02) ; les
  cotes de la fonte (siège, reprise, évasement) restent réglables à l'état serti (F-16) ;
  les alertes de la construction s'affichent (F-15). Griffe de 0,5 mm au moins (0,45 mm
  sous 2 mm : mêlée, Stuller) (F-19). Chaton à griffes d'un cabochon ou d'une rose en
  une pièce (F-08). Demi-clos coupé d'équerre, plaque d'illusion de 0,8 mm, rebord de
  0,6 mm sous un dos plat, trou de lumière qui traverse plutôt que de laisser une peau
  mince (F-09). Rail ouvert coulé à 95 / 98 % du rondiste ; tension sans siège réduit
  (F-10). Grains : alerte hors de 0,4 à 0,5 mm (F-24).
- **Résultats affichés** après « Changer la taille », « Rang de pierres », « Poser dans
  le métal », « Tige de coulée » (F-12). Une mise à taille qui ferait se chevaucher les
  pierres d'un rang est refusée (F-14). Un rang trop profond ou trop large pour
  l'anneau est signalé (F-18).
- **Surépaisseur de finition** : ni l'intérieur de l'anneau ni les sièges ne bougent,
  elle ne se cumule plus avec la reprise des sertis ouverts, le volume écrit est donné
  (F-11).
- **Tige de coulée** radiale au bas d'une bague, pas plus large que sa face d'attache,
  hors des poids du récapitulatif (F-13).
- Messages : un code par cas avec le champ et la plage (F-17) ; textes et unités revus
  (F-22, F-23, F-25 à F-27) ; marqueurs effacés à la fermeture du dialogue, case « Sans
  les pierres » grisée pour la fonte (F-29). PROVENANCE : attributions corrigées (F-19 à
  F-21).

### Bijouterie : ajouts « plus tard » de la revue critique (doc 23, phase 3)

- **Changer la taille** d'une bague (A-24) : `design.ring.resize` ; les pierres posées
  sur l'anneau suivent, la liste dit ce qui ne suit pas et ce que le contrôle avant la
  fonte voit à la nouvelle taille. Bagues › Changer la taille.
- **Titre et poinçons** (A-23) : le récapitulatif rappelle le titre légal en France,
  le poinçon de garantie (dès 3 g d'or ou de platine, 30 g d'argent) et le poinçon du
  fabricant (Code de commerce, depuis le 1er juillet 2025), aussi sur la fiche PDF.
- **Conseils d'impression** (A-20) : `design.print.advice` ; meilleure orientation, îles
  à soutenir marquées dans la vue, surplombs, griffes sans dépouille, STL tourné.
  Fabrication › Impression 3D › Conseils d'impression.
- **Cœur** (A-22) : clos, demi-clos et sièges suivent le creux de la pierre.
- **Tige de coulée** (A-19) : `design.casting.sprue` pose une tige sur la partie la plus
  épaisse, de section proportionnée ; apprêt `sprue` modifiable. Fabrication › Fonte › Tige
  de coulée.
- **Voir la pierre briller** (A-18) : `design.gem.render` ; la pierre vue de dessus,
  tracée dans ses facettes avec sa dispersion, lumière rendue et fuite par le pavillon.
  Pierres › Voir la pierre briller.
- Le type d'un apprêt s'affiche en clair dans les propriétés.
- **Onglet Fabrication** : l'onglet Bijouterie était plein à 1280 px ; la fonte
  (export, contrôle, récapitulatif, tige) et l'impression ont leur onglet.
- Non faits : princesse à chevrons, radiant et tailles anciennes (angles non publiés),
  arbre de coulée, méplat de poinçon, rendu du métal.

### Bijouterie : ajouts utiles de la revue critique (doc 23, phase 2)

- **Rangs de pierres** (A-08, A-16) : `design.gem.row` pose une alliance (complète ou
  demi), un rail, un pavé ou un halo, avec un serti par pierre, en une étape. Nombre de
  pierres tiré du tour et de l'écart (0,15 mm au moins), grains partagés, trous de
  lumière qui gardent leur cloison, notes (éternité non remettable à taille, anneau
  bombé, serti à confier). Sertis › Rang de pierres.
- **Bague** (A-09) : épaulements (largeur et épaisseur sous la tête), siège de la tête,
  cathédrale ; chaton en panier à deux galeries.
- **Quille** (A-10) des ovales, poires, navettes, coussins et radiants du commerce.
- **Pierres de couleur** (A-11) : qualité « commerciale » d'office, poids selon la
  profondeur (60 à 70 %).
- **Photo** (A-12) : `design.gem.photo_edge`, bouton « Détecter le bord ».
- **Ajours** (A-13) : contour, rond, carré ou conique ; trou mini de 0,5 mm.
- **Apprêts** (A-15) : `design.finding`, bélière et plot de tige ; boucle d'oreille de
  plus de 4 g signalée au récapitulatif.
- Grains sertis au contact de la couronne, sans y entrer ; métal mince entre deux
  pierres d'un rang en avertissement au contrôle avant la fonte.
- Restes de la phase 1 : l'émeraude 27 × 20 sertie et la navette de 1,5 × 0,75 mm à
  griffes se construisent.

### Bijouterie : corrections de la revue critique et ajouts indispensables (doc 23, phase 1)

- **Sièges justes** (E-01, E-02, E-06, E-13, E-22, A-02).
  - Sous une pierre à dos plat (cabochon, rose), la fraise a une portée plate : elle ne
    coupe plus la pierre.
  - Le clos serti d'un cabochon passe au-dessus du bord de la pierre et la tient.
  - La lèvre sertie d'un clos est couchée sur la couronne : environ 35 % de la couronne
    d'un rond, au lieu de 62 %.
  - À l'état ouvert, le siège est coulé à 98 % de la pierre (95 % pour le rail d'un
    rond) : le sertisseur l'ouvre à la fraise (`seat_pct`). Serti : au contact.
  - Les griffes ouvertes ne recouvrent plus la couronne ; le rail du triangle suit son
    vrai contour.
- **Grains posés sur le métal** (E-03) : leur hauteur suit la surface de la cible ; une
  pierre qui dépasse ou trop enfoncée est signalée.
- **Chaton fiable** (E-04, E-05, A-04) : fils de galerie aux coins arrondis, griffes
  décalées des fils, autres découpages essayés si le noyau échoue. Le chaton se construit
  sur toutes les tailles calibrées dans les deux états, sauf l'émeraude 27 × 20 sertie
  (message clair). L'autre état est calculé dès la création (`other_state`).
- **Alertes de sertis** (E-09 à E-11, E-17, E-18, A-07) : griffe trop grosse pour sa
  pierre, griffe, fil, paroi ou trou de lumière sous le minimum de fonte, grains hors de
  0,4–0,5 mm, pierre qui dépasse ou trop enfoncée. Griffe mini 0,45 mm, fil de galerie
  d'au moins 0,6 mm, grain réglable (`bead_diameter`), encoche à 25 %, recouvrement du
  rail à 2,5 %. Sortie `alerts`, affichées dans le dialogue avant la validation.
- **Données** : or gris 18 ct au palladium (16,0 g/cm³) et au nickel (14,8 g/cm³)
  (E-07) ; longueur et largeur échangées quand la largeur est le grand côté (E-08) ; un
  rond n'accepte qu'un diamètre (E-24) ; la pierre a exactement la largeur demandée
  (E-21) ; fourchette de poids, alerte quand modèle et formule divergent ou que le
  rapport sort de l'usage, facteur couleur jamais sous celui du diamant (E-12, E-20) ;
  cabochon selon la hauteur du dôme (E-35) ; mêlé au 0,1 mm, rond 7,5, ovales 4 × 3 et
  5 × 4 (E-34).
- **Textes** : feuille 1:1 en français sans identifiant anglais, pied de page traduit,
  poids pesé et écart imprimés (E-25, E-26, E-28) ; « mm » en double retiré (E-27) ;
  Propriétés d'une pierre, d'un serti, d'une bague en clair (E-29, E-30) ; erreurs dans
  les mots de l'utilisateur (E-31) ; un dessin et une ligne d'usage par type de serti
  (E-39) ; `poncelet-cli … | head` ne panique plus (E-38).
- **Vérifier avant la fonte** (A-01, `design.casting.check`) : coques flottantes,
  maillage ouvert, métal plus fin que le minimum de détail, pointe de pierre trop près du
  doigt, pierres qui se touchent, anneau mince, alertes de sertis ; préréglages
  `standard`, `fine`, `robust`. Les endroits fautifs sont marqués dans la vue.
- **Poser dans le métal** (A-03, `design.gem.place`) : table au ras de la surface
  (grain, massé, logement) ou pointe juste au-dessus de l'anneau (chaton).
- **Récapitulatif du bijou** (A-05, `design.jewel.summary`) : poids à couler et fini par
  alliage, cire, résine, prix au gramme, pierres groupées ; fiche PDF pour le sertisseur.
- **Export pour la fonte** (A-06) : `for_casting` refuse un corps ouvert ou en
  plusieurs morceaux ; retrait à compenser (`shrink_pct`) et surépaisseur de polissage
  (`finish_allowance`).
- Interface : onglet Bijouterie › Sertis › **Poser dans le métal** ; Fabrication ›
  **Vérifier avant la fonte**, **Récapitulatif** ; le dialogue d'export pour la fonte
  propose le retrait et la surépaisseur.

### Bijouterie : formes réelles, faire correspondre et comparer sa pierre (doc 22 §3.4–3.8, ADR-0040 §9)

- **Formes réelles.**
  - Les brillants à contour convexe sont taillés comme sur une machine à facetter :
    rond, ovale, poire, navette, coussin, radiant, triangle.
  - Chaque facette est un plan posé sur le contour. Les facettes sont exactement planes,
    le rondiste est festonné, et les angles varient le long du contour.
  - L'**ovale** est une superellipse : un peu plus pleine aux épaules qu'une ellipse.
  - La poire et la navette ont des épaules et une asymétrie réglables.
  - Le pavillon peut avoir de 3 à 16 principales, être à gradins (taille mixte) et être
    bombé.
  - Le préréglage **Commerciale** décrit les pierres de couleur du commerce : plus
    profondes, rondiste épais, pavillon bombé.
  - Ovale 7 × 5 bien taillé :
    - volume 38,2 mm³ au lieu de 36,5 (+4,7 %) ;
    - 0,673 ct en diamant au lieu de 0,642 ;
    - écart avec la formule du commerce de −0,6 % au lieu de −5,1 %.
- **Poids au commerce des pierres de couleur.**
  - Une pierre qui n'est pas un diamant prend les facteurs « couleur » des guides : un
    saphir ovale 7 × 5 fait 0,87 ct au lieu de 0,77.
  - Un poids **corrigé** s'y ajoute : rondiste épais, bombé, épaules.
- **Mode avancé** : section « Avancé : ajuster à ma pierre » des dialogues Pierre et
  Estimer, et de Modifier….
  - Forme du contour et du pavillon.
  - **Mesures au pied à coulisse** : profondeur, couronne, table. La forme s'y ajuste
    exactement.
  - **Poids pesé**, avec l'écart et la confiance.
  - Chaque réglage a une infobulle avec un petit schéma.
- **Ajuster sur une photo.**
  - Photo PNG ou JPEG sur la **mire Gustave**. L'échelle vient du carré noir de 20 mm,
    repéré automatiquement, ou de deux clics.
  - On clique 6 à 12 points du bord. Gustave affiche le contour ajusté, l'écart de chaque
    point en couleur, le maximum et la moyenne en mm.
  - **Appliquer** reporte les cotes. La vue de profil ajuste couronne, pavillon et
    rondiste.
  - La photo de démonstration s'obtient en tapant « demo ».
- **Comparer**, depuis Bijouterie › Pierres ou le menu de la pierre dans l'arbre :
  - **Comparer 1:1** : une feuille A4 à taille réelle, en PDF ou SVG. Elle porte les
    vues, les cotes, un carré de 10 mm et une règle, une vue agrandie et une carte de
    calibres à découper. Un aperçu est proposé ;
  - **Gabarits 3D** : des STL de la pierre agrandie, de plaques de calibres (−0,2 à
    +0,2 mm) et d'une cale de profil ;
  - **Mire photo**.
- **Nouvelles opérations** :
  - `design.gem.fit_outline`, `design.gem.fit_profile` ;
  - `design.gem.print`, `design.gem.target`, `design.gem.print3d`.
- **Nouvelles propriétés de `design.gem`** :
  - forme : `quality`, `shoulders`, `ends`, `asymmetry`, `pavilion`, `pavilion_mains`,
    `pavilion_rows`, `bulge` ;
  - mesures : `depth`, `crown_height`, `table_width`, `carats_measured` ;
  - nouvelles sorties : `spec` et `fit`.
- **Changements d'API** :
  - le paramètre `depth` de `design.gem.estimate` résout maintenant l'angle du pavillon,
    au lieu d'étirer le modèle en hauteur ;
  - `image` lit aussi le JPEG.

### Bijouterie (lot BJ, doc 22, ADR-0040)

- **Onglet « Bijouterie » du ruban** (ADR-0041, entre Solide et Inspecter, aussi dans la
  palette Ctrl+K) : Pierres › Pierre, Estimer une pierre ; Sertis › Serti, Ouvrir /
  sertir ; Bagues › **Bague**, **Tailles de bague** ; Fabrication › **Exporter pour la
  fonte** (export STL prérempli : sertis ouverts, sans les pierres). Pierre et Serti
  quittent l'onglet Solide ; à 1280 px, aucun groupe n'est replié.
- **Dialogue « Bague »** (`design.ring`) : système de taille (France = tour de doigt,
  États-Unis, Royaume-Uni, Suisse/Italie/Espagne, Allemagne = diamètre, Japon) et taille
  (54 proposé), conversion de la taille au changement de système, équivalences et
  diamètre intérieur en direct ; profil, largeur, épaisseur, métal ; **poids du métal**
  et hauteur du dessus de l'anneau en direct.
- **Dialogue « Tailles de bague »** (`design.ring.size`) : conversion entre tous les
  systèmes, sans rien créer ; résultat rédigé (plus de JSON).
- **Modifier… une bague** : la taille est montrée en tour de doigt et rendue en diamètre
  intérieur à la validation (une étape d'annulation). La modification d'une pierre et
  d'un serti est vérifiée par des tests : les cotes stockées (« 6.5 mm ») et les valeurs
  avec unité (« 7 mm ») passent désormais dans les champs de la pierre, et l'opération
  d'une fonction que le dialogue ne montre pas n'est plus « retirée ».
- **« Poser sur la bague »** dans le dialogue « Pierre » : la pierre se place au centre,
  au-dessus de l'anneau, assez bas pour qu'un chaton fusionné s'y ancre.
- **Menu de l'arbre** : « Sertir cette pierre… » sur une pierre ; « Exporter pour la fonte
  (STL)… » sur une bague ou un serti (dialogue d'export en STL sur ce corps). Le dialogue
  d'export rappelle d'exporter le métal sans les pierres.
- Le serti s'ouvre sur la pierre sélectionnée.
- **Deux états du serti** : « Serti » (bijou fini) et « Ouvert » (avant sertissage, tel
  qu'il sort de la fonte : griffes longues et évasées, clos droit qui dépasse, grains
  levés, rail et tension écartés, surépaisseur de reprise). Propriété `state` de
  `design.setting`, choix « État » du dialogue Serti (et de Modifier…), bascule de tous
  les sertis par **Bijouterie › Sertis › Ouvrir / sertir** (`design.setting.state`).
- **Export pour la fonte** : `design.export` accepte `setting_state` (exporte un état
  sans modifier la pièce) et `exclude_stones` (métal seul) ; le dialogue d'export les
  propose, « Exporter pour la fonte (STL)… » choisit l'état ouvert sans les pierres, et
  un avertissement signale des sertis fermés envoyés à la fonte.
- Le clos serti est désormais bruni sur la couronne (haut de la paroi rabattu).
- Scénario `tools/scenarios/bijouterie.toml` (pierre → serti → bague → pose → tailles →
  export → sertis ouverts), rejoué par le test `script_mode_builds_a_jewel`.

## [0.1.0-alpha.1] — 2026-11-26

Première publication publique de Poncelet, en **version alpha**. Elle reprend la version
candidate interne 1.0.0-rc.1 (jamais publiée), toutes les corrections de la revue
d'ergonomie qui l'a suivie (lots 1a à K, vague 2 close) et les nouveautés des lots L
(vissage en assemblage, éléments enregistrés), M (constructeur de plans, documents en
onglets) et PL0 (plugins) : le détail est dans le journal, sous cette section et sous celle
de la 1.0.0-rc.1.

> **Avertissement — version alpha.** Poncelet est utilisable pour essayer et faire des
> retours, pas pour un travail de production. Le format des fichiers `.gustave` peut encore
> changer (les migrations sont prévues mais non garanties entre deux alphas), les tables de
> filetage, de perçage et de visserie ont été relues par le mainteneur mais pas validées
> physiquement (calibres, pièces), les
> plugins sont une première version (protocole v0 ; un plugin est un processus qui a les
> droits de l'utilisateur : n'installer que des plugins de confiance), et le noyau
> géométrique est polyédrique (surfaces courbes facettées). Gardez une copie de vos
> fichiers.

### Notes de version

- **Numérotation.** La version candidate 1.0.0-rc.1 n'a jamais quitté le dépôt de
  développement. La première publication repart de **0.1.0-alpha.1** : la V1 annoncée par
  la feuille de route n'est pas encore atteinte. Les crates partagées dont Poncelet dépend
  (`gustave-core`, `gustave-kernel`, `cuvier`, `gustave-ui`) sont en version 0.1.0 et
  sont prises par dépendances Git, à l'étiquette `v0.1.0-alpha.1` de leurs dépôts.
- **Plateformes.** Binaires pour Linux x86_64 (archive `.tar.gz` avec le script
  d'installation utilisateur, et AppImage), Windows x86_64 (archive `.zip`) et macOS
  (Apple Silicon et Intel, application `.app` dans une archive `.zip`). Sommes SHA-256 dans
  `SHA256SUMS.txt`.
- **Binaires non signés.** Ni l'exécutable Windows ni l'application macOS ne sont signés :
  Windows SmartScreen affiche un avertissement (« Informations complémentaires », puis
  « Exécuter quand même ») ; sous macOS, ouvrir l'application par clic droit, « Ouvrir »,
  ou retirer l'attribut de quarantaine (`xattr -dr com.apple.quarantine Poncelet.app`).
- **Construire depuis les sources** : Rust ≥ 1.95, `cargo build --release -p
  poncelet-app` (voir « Installer / construire » dans le `README.md`).
- **Nouveautés de dernière minute** (lots I et J) : plusieurs façons de tracer chaque forme
  d'esquisse (barre « Tracer par », touche M), cotes nommées qu'une autre cote reprend d'un
  clic (`d1 / 2`), valeur tapée au clavier sans cliquer de champ pendant qu'on sélectionne,
  région d'une esquisse posée sur une face choisie avant la face et surfaces modifiées
  rayées, lissage sans stries, outil Filetage mâle ou femelle modélisé par défaut (depuis
  des points ou des faces cylindriques et coniques) et pièce d'étalonnage du jeu
  d'impression 3D.
- **Et aussi** (lot K) :
  - une fonction qui ajoute de la matière (extrusion…) et touche un corps existant fusionne
    avec lui (« Fusion automatique », opération par défaut) ;
  - filetages : vraies gorges de dégagement (DIN 76), longueurs justes, chanfreins fiables, y
    compris sur les filetages normalisés, et jeu d'impression borné ;
  - perçages : lamage ou fraisure combinables avec un taraudage ;
  - choix par pictogrammes dans les dialogues et passe d'ergonomie ;
  - bloc-notes rapide (F9, export en `.txt`) et capture de l'état pour analyser un défaut
    (Maj+F9, `poncelet-cli analyse`).
- **Ruban à onglets** : outils rangés en onglets (Solide, Inspecter, Outils ; Esquisse et
  Assemblage selon le contexte), boutons à menu pour les variantes d'un même geste, qui
  retiennent le dernier choix ; disposition décrite dans un fichier, première étape vers
  des bandeaux personnalisables.
- **Tables relues** : toutes les tables de filetage, de perçage et de visserie ont été
  relues par le mainteneur (statut `revu`).
- **Nouveautés des lots L, M et PL0** :
  - **Visser** en assemblage : vis normalisée (ISO 4762, ISO 4017) proposée d'après le
    perçage, rondelle et écrou en option, liaison hélicoïdale, nomenclature ; visserie
    générée depuis les tables de Cuvier ;
  - **éléments enregistrés** : enregistrer un corps (ou un gabarit paramétrique) dans une
    bibliothèque, l'insérer sur une face, une arête ou un sommet, le partager en archive
    `.cuvpkg` licenciée et signée ;
  - **constructeur de plans** complet (tangent, arête et point, médian, normal à une
    courbe ; plans qui suivent leurs références) et **documents en onglets** dans une
    seule fenêtre ;
  - **plugins** en processus externe : commandes ajoutées à la palette et à
    `poncelet-cli` (SDK Python dans le dépôt `gustave-plugin-sdk`, pas encore public).
- **Limites connues** : celles de la 1.0.0-rc.1 (journal) restent valables, sauf les
  paquets : l'AppImage, l'archive Windows et l'application macOS sont désormais fournies.
  Pas encore de Flatpak, d'installateur Windows ni d'association des fichiers `.gustave`.
  Windows et macOS ne sont vérifiés que par la compilation en intégration continue ; les
  tests d'interface tournent sous Linux.

<!-- fin des notes de version -->

### Ruban à onglets (ADR-0041, ADR-0042)

- Le ruban n'est plus une seule rangée de sections : une rangée d'onglets, puis les
  groupes de l'onglet actif. Pièce : **Solide** (Créer, Modifier, Répétitions,
  Construire), **Inspecter** (Mesurer, Contrôler), **Outils** (Paramètres, Fichier,
  Plugins). Assemblage : **Assemblage** (Composants, Liaisons, Modifier), **Inspecter**
  (Mesurer, Contrôler, Rapports), **Outils**. Esquisse : onglet contextuel **Esquisse**
  (Créer, Modifier, Contraindre, Terminer).
- Boutons à menu : un bouton porte l'outil principal, sa flèche ouvre les variantes du même
  geste (Extrusion ▾ Enlèvement, Révolution ▾ Balayage, Lissage, Perçage ▾ Filetage,
  Congé ▾ Chanfrein, Répétition ▾ Symétrie, Plan ▾ Axe, Point 3D ; en esquisse Rectangle ▾
  Polygone, Rainure, Cercle ▾ Arc, Ajuster ▾ Prolonger). Le bouton retient le dernier outil
  choisi ; les raccourcis marchent pour tous les outils, rangés ou non.
- Second bandeau de sous-onglets, montré seulement quand l'onglet actif en a plusieurs.
- La disposition du ruban est une donnée (`ribbon.toml`, outils désignés par leur
  identifiant), première étape vers des bandeaux personnalisables.
- L'onglet et la page choisis sont gardés dans les préférences ; terminer l'esquisse ramène
  à l'onglet qu'on avait. Raccourcis et palette (Ctrl+K) trouvent tout, quel que soit
  l'onglet ; la palette propose aussi les onglets et les pages.
- `--ribbon <onglet>[/<page>]` : onglet montré au démarrage, non enregistré (captures de
  documentation).

### Tables normalisées : relecture humaine du 2026-11-26

Le mainteneur a validé les résultats de la vérification du 2026-11-18. Aucune valeur ne
change.

- Filetages : le mainteneur a validé toutes les tables ; les 251 lignes et toutes les
  tables normalisées passent au statut `revu`. Révisions : métrique 3, UNC / UNF 3, UNEF 3,
  G 3, ISO 7 4, NPT 3. `ai_assisted` reste vrai (mode de constitution des tables).
- Perçage : `TABLES_REVIEWED = true`, révision 3 ; la note du dialogue de perçage ne dit
  plus « tables non relues ».

### Tables normalisées : report de la vérification IA sourcée du 2026-11-18

Vérification pré-remplie par une IA à partir de sources web citées, **pas une relecture
humaine** (la relecture humaine a suivi, section précédente) ; `ai_assisted` reste vrai. Sources et
détail : `poncelet-core/src/threads/PROVENANCE.md` et `poncelet-core/src/HOLE-PROVENANCE.md`.

- UNEF : la tolérance sur flancs prend la longueur d'engagement `LE = min(D ; 9P)` au lieu
  de `D` (Machinery's Handbook) ; limites corrigées de 7/16-28 à 1-11/16-18, table UNEF en
  révision 2 ; 9/16-24 ne cite plus Engineers Edge, qui suit l'ancienne règle.
- ISO 7 : R 1/16 et les Rp sont recoupés avec l'extrait public d'ISO 7-1 (table en
  révision 2, statut recoupé) ; `design.thread.sizes` ne propose plus de foret pour un R
  mâle.
- Rc : le contrôle de la face d'un taraudage conique prend la tolérance du plan de jauge
  femelle (±1¼ tour, ±2,3 mm pour Rc 1/2) au lieu de celle du mâle.
- NPT : `major_mm` est documenté comme le Ø extérieur du tube ; `design.thread.sizes`
  donne en plus le Ø majeur au plan de jauge (`gauge_major_mm`, `E1 + 0,8P`).
- Perçage, lamages DIN 974-1 (série 1) : M2 Ø 4,4, M2,5 Ø 5,5, M3 Ø 6,5 (au lieu de 4,3,
  5,0, 6,0).
- Perçage, profondeur de lamage proposée : `k` + 0,5 mm (DIN 974-1 n'en fixe pas ; avant :
  `k`, tête affleurante).
- Perçage, fraisures : une colonne par famille de tête, ISO 15065 pour les têtes ISO 7721
  (ISO 2009, ISO 7046, M2 à M10 ; M2 4,4, M4 9,4, M6 12,6, M8 17,3, M10 20,0…) et DIN 74
  forme F pour les vis CHC fraisées ISO 10642 (M3 à M20 ; M8 18,25, M12 27,21, M16 33,99,
  M20 40,71…) ; nouvelle propriété `csink_head` (`iso10642` par défaut, ou `iso7721`) et
  choix « Tête de vis fraisée » dans le dialogue de perçage. Un perçage existant aux champs
  vides prend les nouvelles valeurs à la reconstruction.

### Lot M (constructeur de plans et documents en onglets, R-2351 à R-2364, ADR-0034, ADR-0035)

- **Constructeur de plans complet** (lot M1 du doc 19, ADR-0034) : le plan de
  construction gagne quatre méthodes — **tangent** à une face cylindrique ou conique, ou à
  un arc ou un cercle d'esquisse (repéré par un point ou un angle), **arête et point**,
  **médian** entre deux faces ou plans (bissecteur s'ils se coupent), **normal à une
  courbe** (arête ou courbe d'esquisse) en un point ou à une position le long d'elle ; la
  méthode « Incliné » tourne aussi une face autour d'une de ses arêtes. Les plans suivent
  leurs références et passent « à réparer » quand elles disparaissent.
- Plan par trois points : un point d'esquisse ou un sommet cliqué reste une **référence**
  (le plan suit l'esquisse ou la pièce) au lieu de coordonnées figées.
- **Modifier un plan** le redéfinit en place, méthode comprise, en une étape
  d'annulation : ce qui est posé dessus suit (`design.plane` avec `replace`).
- **Plusieurs documents en onglets** (lot M2, ADR-0035) : « Ouvrir », les fichiers
  récents et « Ouvrir la pièce » d'un assemblage ouvrent un onglet dans la même fenêtre
  (avant : un second Poncelet) ; chaque onglet garde son historique, sa sélection et sa
  vue ; Ctrl+Tab / Ctrl+Maj+Tab pour passer de l'un à l'autre, Ctrl+W ou × pour fermer
  (question « Enregistrer ? » pour cet onglet seul) ; quitter pose la question pour
  chaque document modifié.

### Plugins (jalon PL0, ADR-0031)

- **Modules complémentaires en processus externe.** Les plugins installés (dossier de
  l'utilisateur ou `GUSTAVE_PLUGIN_PATH`) ajoutent leurs commandes à la palette (dialogue
  généré depuis leur schéma) et à `poncelet-cli` (`ops list`, `run`, `mcp serve`,
  `plugin list|install|remove|dirs`). Une commande de plugin est une seule étape
  d'annulation, prévisualisable ; un plugin en panne est signalé et n'arrête jamais
  Poncelet. SDK Python, gabarit et exemples : dépôt `gustave-plugin-sdk`.

### Revue doc 19, vague 2 close : pilote de scénarios (`--script`, P-11 à P-20)

- `click_label` et apparentés cherchent d'abord dans les fenêtres flottantes (dialogues,
  fenêtres surgissantes, menus) ; les correspondances partielles ignorent les widgets sans
  rôle (`Unknown`) ; option `exact = true` (P-11).
- Une étape vide (`[[step]]` seul, ou avec un `comment` seul) est ignorée au lieu de faire
  échouer le scénario (P-14).
- Les libellés de la colonne de gauche de Propriétés sont exposés à l'accessibilité, à
  leur texte entier (P-15).
- Le vidage donne les éléments surlignés de la vue 3D (`viewport.highlighted`) et
  l'élément survolé avec son point (`viewport.hover_point`) (P-16), et compte à part les
  symboles de contrainte sélectionnés en esquisse (`… dimensions, K constraints`, P-20).
- Un bouton du ruban replié en icône garde son libellé entier comme nom accessible
  (lecteurs d'écran et pilote, P-18).
- Étape `follow_parts = true` : « Ouvrir la pièce » ouvre la pièce dans la même fenêtre,
  pilotable, au lieu d'un nouveau processus (P-19).

### Lot L, L3 (éléments enregistrés, suite : gabarits, repères, gestion, partage, R-2401 à R-2410, ADR-0032)

- **Gabarits paramétriques** (R-2401 à R-2403) : « Enregistrer comme élément… » propose
  la nature « Gabarit paramétrique » et la liste des paramètres de la pièce à cocher :
  l'élément garde les fonctions du corps (et de sa partie à enlever) au lieu de sa
  seule forme. À l'insertion, chaque paramètre coché a son champ (un nombre, une
  quantité ou une expression de la pièce hôte, comme `épaisseur * 2`) ; vide, la valeur
  enregistrée s'applique ; les bornes données à l'enregistrement sont vérifiées. La
  pièce reste autonome : le gabarit est copié dedans et rejoué à part à chaque recalcul.
  La mise à jour depuis la bibliothèque garde les valeurs des paramètres qui existent
  encore.
- **Repères sur une arête ou un sommet** (R-2404, R-2405) : nouveaux choix « Une arête du
  corps » (le bord d'un trou : au centre, selon son axe ; une arête droite : au milieu,
  le long de l'arête, l'élément sur la bissectrice des faces) et « Un sommet du corps ».
  En ligne de commande, `anchors` enregistre plusieurs repères nommés (et un point de
  construction ou des coordonnées). Pour un gabarit, les repères suivent la forme
  produite avec les valeurs de l'insertion.
- **Bibliothèque** (R-2406, R-2407) : une catégorie par élément, filtre « Catégorie » à
  côté de la recherche (qui cherche aussi dans les catégories) ; clic droit sur un
  élément de la liste : « Renommer, décrire… », « Partager… », « Copier dans « Ce
  projet » » (ou « Mes éléments »), « Supprimer de la bibliothèque ». Un élément renommé
  ou déplacé est retrouvé par la mise à jour d'après son identifiant.
- **Partage par Cuvier** (R-2408, R-2409) : « Partager… » écrit une archive `.cuvpkg`
  avec la licence choisie (CC-BY-4.0, CC0-1.0…), les auteurs, l'espace de noms et, avec
  une clé `cuvier keygen`, une signature ; le même élément donne la même archive. Une
  licence privée ou inconnue est refusée : un élément privé ne quitte pas le poste.
  « Installer un élément partagé… » vérifie les empreintes et la signature (clés de
  confiance) avant d'ajouter l'élément à une bibliothèque.
- **Opérations** : `design.element.describe`, `.copy`, `.delete`, `.share`, `.install` ;
  `design.element.save` (`nature`, `parameters`, `anchors`, `anchor_edge`,
  `anchor_point`, `category`), `design.element` (`parameters`), `design.element.list`
  (`category`, `categories`), `design.element.update` (`dirs`). Codes
  `element.anchor_lost`, `element.anchor_duplicate`, `element.param_unknown`,
  `element.param_invalid`, `element.template_failed`, `element.license_invalid`,
  `element.key_invalid`, `element.package_rejected`, `library.not_redistributable`.
- **Format** : définition d'élément version 2 pour un gabarit (`template`), règle de
  chaque repère, catégorie ; une forme figée reste au format 1. Le document natif du
  paquet a des identifiants stables (archives reproductibles).
- **Pour plus tard** (R-2410, doc 21 §9) : poser sur une face courbe, répéter un élément
  sur des points d'esquisse, avertir à l'ouverture quand la bibliothèque a une version
  plus récente, glisser un élément de la liste vers la vue, publier directement sur un
  serveur Cuvier.

### Lot L, L2 (vissage en assemblage, R-2301 à R-2310, ADR-0033)

- **Visser** (R-2304, R-2309) : nouvelle commande de l'onglet Assemblage. Cliquer la
  paroi d'un trou (ou choisir la pièce percée, le perçage et le trou dans les listes) :
  Poncelet propose la vis d'après le perçage (taille du taraudage ou du trou de passage,
  longueur dans la série usuelle), pose la tête sur la face ou au fond du lamage et lie la
  vis au taraudage. « Tous les trous du perçage » visse chaque trou en une seule étape
  d'annulation. Taille et longueur restent des champs libres : la proposition s'y affiche
  en grisé.
- **Rondelles et écrou** (R-2306) : cases « Rondelle sous la tête » et « Écrou de l'autre
  côté » pour un trou qui traverse les pièces ; la longueur tient compte de l'empilage.
- **Avertissements** (R-2305) : vis trop longue pour un trou borgne, trop courte pour
  tenir, écrou impossible, trou fraisé sans vis à tête fraisée — dits en clair, sans
  bloquer.
- **Liaison hélicoïdale** (R-2301) : nouveau type de liaison « Hélicoïdale (vis dans
  écrou) » : la pièce tourne et avance ensemble ; le pas est lu sur le filetage, ou donné.
- **Visserie normalisée** (R-2303) : vis à tête cylindrique (ISO 4762) ou hexagonale
  (ISO 4017), écrous (ISO 4032) et rondelles (ISO 7089) générés depuis les tables de
  Cuvier, sans fichier de pièce ; `design.fastener.insert` en insère une seule.
- **Nomenclature** (R-2308) : commande « Nomenclature » : chaque pièce et chaque vis, écrou
  ou rondelle avec sa quantité et sa désignation normalisée (`design.assembly.bom`).
- Une vis dans son taraudage ne compte plus comme une interférence (R-2307).
- Format : liaison `screw`, composants `standard` sans fichier, liste `holes` des pièces
  insérées et sortie `hole_info` des perçages. Une pièce insérée avant cette version doit
  être rechargée (« Recharger les pièces ») pour qu'on puisse visser dans ses trous.
- Limites (R-2310) : les trous d'une répétition ne sont pas encore suivis ; pas de vis à
  tête fraisée.

### Lot L, L1 (éléments enregistrés : une bibliothèque de corps réutilisables, R-2251 à R-2258, ADR-0032)

- **Enregistrer un corps comme élément** (R-2251, R-2252) : clic droit sur un corps, dans
  l'arbre ou dans la vue 3D › « Enregistrer comme élément… ». On choisit le nom, une
  description, des mots-clés, la bibliothèque (« Mes éléments » ou « Ce projet »), le
  repère d'accroche (dessous au centre, origine de la pièce, ou une face du corps) et,
  en option, une **partie à enlever** : un autre corps de la pièce (la fente d'un clip, le
  logement d'une attache). La pièce n'est pas modifiée.
- **Insérer un élément** (R-2253, R-2254) : outil « Élément » de la barre. La liste montre
  les éléments avec leur vignette et se filtre par une recherche (nom, description,
  mots-clés). Un clic sur une face plane y pose l'élément à l'endroit cliqué ; position,
  décalage, rotation (avec quarts de tour) et « Retourner » s'ajustent ensuite. Par
  défaut l'élément fusionne avec le corps qu'il touche ; la partie à enlever est creusée
  dans le même geste, une seule étape d'annulation (R-2255).
- **Une fonction comme les autres** (R-2256) : « Élément inséré » se modifie dans l'arbre
  (position, rotation, opération).
- **La pièce reste autonome** (R-2257) : l'élément est copié dans la pièce, qui s'ouvre et
  se recalcule à l'identique même si la bibliothèque a disparu. Le panneau des propriétés
  dit si la bibliothèque a une autre version et propose « Mettre à jour depuis la
  bibliothèque ».
- **Format** : un élément est un dossier `.cuvpkg` (disposition des paquets Cuvier :
  manifeste, document, STEP, vignette PNG), privé par défaut. Opérations
  `design.element.save`, `design.element.list`, `design.element`, `design.element.update`
  (aussi en ligne de commande) ; codes d'erreur `element.*` (ADR-0021).
- **Pour plus tard** (R-2258, doc 21 §9) : gabarits paramétriques, repères sur une arête ou
  un point, partage par Cuvier.

### Lot K, K5 (bloc-notes rapide et instantanés d'état, R-2201 à R-2209, ADR-0030)

- **Bloc-notes** (R-2201, R-2202) : F9 ou ☰ › « Bloc-notes » ouvre un panneau flottant
  pour noter une idée ou un problème sans quitter ce qu'on fait (Ctrl+Entrée pour
  ajouter). Chaque note garde sa date et le contexte (mode, outil, dialogue, document,
  version) ; la liste se modifie et se vide note par note ; « Exporter en .txt » écrit un
  texte lisible, trié par date et groupé par catégorie. Les notes restent d'une session à
  l'autre (dossier de configuration, jamais dans le document). Échap ferme le panneau.
- **Capturer l'état** (R-2203) : Maj+F9 ou ☰ › « Capturer l'état » enregistre un
  instantané (document, historique d'annulation, opération échouée et ses valeurs,
  dernières opérations, version) pour analyser un défaut plus tard. Une note
  « Problème » peut joindre l'état d'un clic.
- **Boîte noire et capture automatique** (R-2204, R-2205) : Poncelet garde la trace
  récente de la session (opérations, erreurs, temps de reconstruction), aussi dans un
  petit fichier borné ; à chaque échec d'opération, un instantané est gardé (les 10
  derniers ; préférence « Diagnostic »).
- **Analyse** (R-2206) : `poncelet-cli analyse INSTANTANÉ` rejoue l'état et vérifie
  qu'il se reconstruit à l'identique, que les solides sont fermés et de volume positif,
  sans face dégénérée, que les esquisses sont résolues et que l'erreur se reproduit ;
  rapport en français (ou `--json`), code de sortie 1 en cas d'anomalie.
- **Confidentialité** (R-2207) : un instantané ne contient ni dossier personnel (écrit
  `~`), ni nom d'utilisateur, ni adresse électronique ; il reste sur l'ordinateur, rien
  n'est envoyé.
- gustave-shell (R-2208) : une application peut ajouter ses entrées au menu ☰, avec un
  raccourci global, et suivre chaque opération exécutée.
### Lot K, K3 (perçage aux modificateurs cumulables, R-2101 à R-2106, ADR-0028)

- **Lamage + taraudage, fraisure + passage de vis…** (R-2101) : un perçage se décrit par
  trois choix indépendants, l'entrée (simple, lamage, fraisure, lamage + fraisure de
  l'arête, chanfrein à 45°), le trou (simple, passage de vis, taraudé) et le fond
  (débouchant, borgne, jusqu'à une face). Toutes les combinaisons font une seule fonction
  et une seule étape d'annulation. La longueur filetée se compte depuis le bas de
  l'entrée ; un taraudage modélisé commence au fond du lamage.
- **Valeurs proposées d'après la taille de vis** (R-2102) : lamage pour tête cylindrique
  ISO 4762, fraisure pour tête fraisée ISO 10642, passage ISO 273 (serré, moyen, large),
  aussi pour un trou taraudé (un M6x1 lamé propose le lamage de la vis M6). Elles
  s'affichent dans le champ vide (« 11 mm d'après M6 ») ; tout champ reste libre. Tables
  signalées « non relues contre la norme ».
- **Fond plat ou pointe de foret, jusqu'à une face** (R-2103) : choix « Pointe de foret /
  Fond plat » pour un trou borgne ; nouveau fond « Jusqu'à une face » (face plane de la
  pièce : le trou s'arrête à son niveau, ou débouche si la face est une sortie de
  matière).
- **Dialogue Perçage réordonné** (R-2104) : Position → Entrée du trou → Trou → Fond, une
  rangée d'options par choix, un seul champ par grandeur.
- **Combinaisons impossibles expliquées** (R-2105) : longueur filetée plus longue que le
  trou sous son entrée, fraisure du lamage plus petite que le lamage, entrée aussi
  profonde que le trou, face d'arrêt mal placée ; à côté des champs et au pied du
  dialogue (codes `hole.thread_too_long`, `hole.up_to_face`).
- **Anciens documents** (R-2106) : un perçage « Lamé » ou « Fraisé » d'avant se relit à
  l'identique (même solide) et se montre « Lamage » ou « Fraisure » + « Passage de vis » ;
  le rouvrir sans rien changer ne le modifie pas.
### Lot K, K4 (symboles et passe d'ergonomie, R-2151 à R-2163)

- **Choix à icônes** (R-2151 à R-2154) : opération (nouveau corps, ajouter, enlever,
  intersection ; « Automatique » dès que le cœur la connaît, lot K1), étendue de
  l'extrusion (« Distance » remplace « Borgne »), méthodes de plan, d'axe, de point et de
  chanfrein, type de répétition : rangées de tuiles avec icône, libellé court et
  infobulle, au clavier par les flèches.
- **Icônes justes** (R-2155 à R-2157) : polygone, rainure et construction ont leurs
  propres icônes dans le ruban ; enlèvement, répétition circulaire, balayage et lissage
  dans l'arbre ; chaque mode de construction d'esquisse et chaque contrainte a son dessin.
- **Disposition commune** (R-2158) : Répétition, Symétrie et Coque mettent leurs
  sélections en tête, comme les autres dialogues.
- **Textes plus clairs** (R-2159 à R-2162) : une seule aide sous l'axe d'une révolution,
  sans identifiant interne ; un point sur un sommet dit quoi cliquer ; le balayage nomme
  son « Profil » ; le menu des contraintes se ferme par « Fermer », à droite.
- **Point sur un sommet** (R-2163) : le mode « Sommet » se choisit enfin (il retombait sur
  « Coordonnées »).
### Lot K, K2 (filetage : gorges, longueurs, chanfrein, jeu d'impression, R-2051 à R-2058)

- **Vraie gorge de dégagement** (R-2051) : case « Gorge de dégagement » pour tous les
  filetages ; gorge DIN 76 / ISO 4755 (flanc à 30°, fond, raccord) en bout de filet d'un
  arbre ou d'une tige, ou au fond d'un taraudage borgne. Cotes d'une table par pas (non
  relue contre la norme, c'est dit) ou saisies librement. Le filet incomplet reste
  proposé quand il n'y a pas de gorge. Les anciennes gorges de tige se reconstruisent.
- **Longueurs justes** (R-2052, R-2053) : la longueur filetée part de l'extrémité libre,
  chanfrein compris ; trop longue pour la face, elle est refusée avec le détail
  (`thread.too_long`).
- **Chanfrein** (R-2054) : s'applique aussi en dessiné et après un décalage du départ ;
  une extrémité bloquée ou un chanfrein trop grand sont refusés clairement
  (`thread.chamfer_invalid`).
- **Jeu radial d'impression** (R-2055) : de 0 à la limite de la taille (M3 0,12 ; M12
  0,42 ; M20 0,60 mm), mâle ou femelle, sur faces, points et cônes, la géométrie se
  construit ; au-delà, refus avec le maximum (`thread.clearance_too_large`), dit aussi
  dans le dialogue.
- **Dialogue Filetage** (R-2056 à R-2058) : sections Type et taille, Longueur,
  Extrémités, Impression 3D ; un seul champ par grandeur ; profil dans la liste
  Représentation ; tient dans un écran de 1000 px.
### Lot K, K1 (opération « Fusion automatique » : fusion au contact, R-2001 à R-2004)

- **Les fonctions additives fusionnent avec ce qu'elles touchent** (R-2001, ADR-0026) :
  l'opération par défaut des extrusions, révolutions, balayages et lissages est
  « Fusion automatique ». Une extrusion posée sur la face d'un bloc, ou dessinée sur un plan
  d'origine à cheval sur le bloc ou collée à sa face, s'unit au bloc au lieu de créer un
  corps séparé ; un volume qui ne touche rien crée un nouveau corps. Les choix
  « Nouveau corps », « Ajouter », « Enlever » et « Intersection » restent et sont
  respectés. Création et décision : une seule étape d'annulation.
- **Plusieurs corps touchés : un seul corps** (R-2002) : un pont entre deux blocs les
  fusionne tous ; le plus ancien garde son nom. Supprimer un des corps fusionnés garde la
  jointure.
- **Décision stable** (R-2003) : prise à la création et à la modification de la fonction,
  jamais à la reconstruction ; changer une cote amont ne fait pas basculer un corps. Les
  documents enregistrés gardent leur comportement (une opération absente reste « Nouveau
  corps », y compris quand on modifie la fonction).
- **Ce qui a été fait est dit** (R-2004) : « Extrusion2 : fusionné avec Plaque » ou
  « … : nouveau corps, il ne touche aucun corps existant » après validation ; le panneau
  des propriétés montre « Fusionné avec … (fusion automatique) ». En « Fusion automatique », le dialogue
  ne demande pas de corps cible et rappelle la règle.
- API : `operation` accepte `auto` (défaut des opérations de création) ; le résultat porte
  `auto: {result: "merged" | "new", bodies}` ; `design.set_operation` avec `auto` décide
  de nouveau ; propriété `merge` (corps fusionnés), sorties `auto` et `merged_bodies`.

### Lot J, J1 (saisie au clavier et esquisse, R-1901 à R-1912)

- **Tab remplace au lieu d'ajouter** (R-1901) : partout (dialogues de la pièce et saisie
  de l'esquisse), Tab passe au champ de valeur suivant, ou reboucle sur le même s'il est
  seul, et sélectionne tout son texte. « 2 Tab 1 » dans la Coque donne 1 mm (et non
  21 mm), « 12 Tab 5 » dans l'Extrusion 5 mm, « 40 Tab 10 » dans la rainure 10. Le champ
  principal ayant le focus implicite de la frappe directe, le premier Tab, avant toute
  saisie, va déjà au champ suivant (hauteur du rectangle, angle du chanfrein « Distance et
  angle »).
- **Arc tangent depuis l'origine** (R-1902) : une ligne qui finit sur l'origine sert de
  départ à l'arc tangent ; l'extrémité d'une ligne ou d'un arc l'emporte sur le point de
  référence confondu.
- **Clic sur le texte d'une cote pendant un tracé** (R-1903) : il insère toujours le nom
  de la cote dans le champ actif (le premier si aucun n'a le focus), sans saisie
  préalable ; il ne place plus de point. Ailleurs, le clic place le point.
- **Frappe directe sur un filetage posé sur une face** (R-1904) : le chiffre va à la
  longueur filetée (en « Toute la face », l'étendue passe en « Longueur ») ou à la longueur
  de la tige d'un mâle sur face plane. Une fonction ouverte sans valeur à taper
  (« À travers tout », Symétrie…) ne bascule plus la vue sur un chiffre : un court message
  le dit.
- **Virgule décimale en tête** (R-1905) : `,5` vaut 0,5 comme `.5`, dans les dialogues,
  l'esquisse et les expressions.
- **Cycle de cotes signalé dès l'aperçu** (R-1906), avec le même message qu'à la
  validation.
- **Polygone** (R-1907) : le diamètre en premier champ, le nombre de côtés ensuite ; le
  mode « par un côté » prend la longueur du côté (cote pilotante).
- **Rectangles** : l'aperçu du rectangle 3 points suit la longueur et l'angle tapés
  (R-1908) ; le rectangle centre et 2 points prend la hauteur dès la première étape
  (R-1909).
- **Barre « Tracer par »** à gauche de la colonne des notifications (R-1910) ; bulle de
  saisie raccourcie (une ligne d'aide).
- **Historique** (R-1911) : les modes de tracé gardent le libellé de leur forme (« Tracer
  un rectangle », etc.).
- **Aide des raccourcis** (R-1912) : M (mode de tracé suivant) avec l'esquisse, et un
  groupe « Saisie des valeurs » (chiffres, Tab).
### Lot J, J3 (perçage et filetage, vague 4 : R-1961 à R-1968)

- **Tige au centre de la face** : sur une face plane, la tige filetée se pose au centre
  de la face (associatif), plus au coin de la pièce ; pied sur un trou ou hors de la face
  refusé (`thread.stud_off_face`), pied en porte-à-faux averti. Mâle choisi d'office.
- **M12 dans un trou de Ø 12** : en modélisé, « Mettre la face aux cotes » rebouche et
  reperce le trou au diamètre de taraudage ; la liste des propositions le dit.
- **Pièce d'étalonnage** : chaque tige porte le jeu de son écrou (profil Impression 3D),
  comme les vraies pièces.
- **Perçage taraudé modélisé** : le Perçage propose « Modélisé / Dessiné » comme le
  Filetage, d'après la préférence ; un taraudage modélisé sur des points est un seul
  perçage, qui se rouvre avec ses points.
- **Messages** : refus de création rédigé pour le dialogue (plus « à réparer avec
  Réparer… »), débouchant sans « À travers tout », note « cône conservé » neutre,
  chanfrein dit « cône trop ouvert ».
- **Divers** : tailles courantes en tête de liste, esquisse de points sélectionnée
  reprise, libellés des propriétés de tige, Préférences › Filetages avant « Développeur »
  et défilantes.
### Lot J, J2 (modélisation de pièce, rendu de la sélection, messages, R-1931 à R-1940)

- **Coque impossible refusée** (R-1931, PIE4-2) : une coque qui ne laisserait aucune paroi
  n'est plus annoncée « appliquée » ; le dialogue dit « Épaisseur (21 mm) trop grande pour
  cette pièce… Maximum ≈ 11,9 mm » (nouveau code `shell.too_thick`).
- **Ce que la fonction reprend, selon son rôle** (R-1932, PIE4-3) : dialogue ouvert, seule la
  sélection reprise reste en évidence, rayée si elle est modifiée, unie si c'est une
  référence ; le profil choisi est quadrillé en vert, bien distinct d'une face.
- **Formulaire incomplet sans rouge** (R-1933, ENV4-3, ENV3-9, PIE3-6) : Congé, Chanfrein,
  Perçage, Filetage et Répétition disent en gris ce qui manque (« Choisir les arêtes à
  arrondir… ») ; le rouge reste pour les vrais échecs.
- **Rendu** : une face rayée garde ses rayures au survol (R-1934, PIE4-4) ; un plan de
  construction ne strie plus la face qui lui est confondue (R-1935, PIE4-8).
- **Lissage** : un clic sur une esquisse l'ajoute aux sections (R-1936, PIE4-6).
- **Panneau de droite** : il garde sa largeur, Perçage et Filetage ne recouvrent plus la vue
  ni ne repoussent Annuler / Valider hors de l'écran (R-1937, PIE4-9, ENV4-10).
- **Assemblage** : le bandeau d'état ne cache plus le X du trièdre (R-1938, ENV4-14).
- **Export STL, OBJ, 3MF** : l'aperçu ne reste plus « en calcul » sans fin (R-1939, ENV4-11).

### Lot I, I3 (lissage strié, R-1801)

- **Lissage propre** (R-1801) : un lissage d'un profil à coins vifs vers un profil arrondi
  ne montre plus de stries. La forme elle-même était fausse. Les coins et les raccords des
  sections sont maintenant gardés exactement (ils étaient rognés jusqu'à 0,9 mm). Les
  sections se correspondent segment à segment quand elles ont le même nombre de segments.
  Des anneaux intermédiaires suivent la torsion de la surface réglée : chaque facette se
  plie de 3° au plus, contre 40 à 60° avant. Un pli qui s'efface (du coin vif vers
  l'arrondi) est ombré sans cassure.
### Lot I, I2 (saisie directe, esquisse posée sur une face, surface modifiée hachurée, R-1751 à R-1753)

- **Taper la cote sans cliquer** (R-1751) : pendant qu'une fonction est ouverte, un chiffre
  (ou `-`, `.`, `,`, `=`) tapé hors de tout champ va dans son champ principal (distance de
  l'extrusion et de l'enlèvement, angle de la révolution, rayon du congé, distance du
  chanfrein, épaisseur de la coque, diamètre ou profondeur du perçage, nombre de la
  répétition, distance ou angle du plan, X du point), mis en évidence par un contour ;
  l'aperçu suit, les clics dans la vue continuent de choisir, Entrée valide. Tab donne le
  focus au champ principal puis passe au champ de valeur suivant. Une lettre seule ne
  démarre pas la saisie (`=` puis le nom pour un paramètre) ; les touches de vue 1, 3, 7,
  0, 5 cèdent la place aux chiffres tant que la fonction est ouverte.
- **Esquisse posée sur une face** (R-1752) : dans l'extrusion, l'enlèvement, la révolution
  et le balayage, la région d'une esquisse passe avant la face qu'elle recouvre : le survol
  la hachure, un clic en fait le profil (ou ajoute / retire la région). La face se choisit
  toujours en activant son champ (« Jusqu'à », plan d'esquisse).
- **Ce qui sera modifié est hachuré** (R-1753) : le profil choisi (régions, ou tout le
  profil) et les faces que la fonction modifie (coque, congé, chanfrein, perçage,
  filetage) sont rayés de la couleur de sélection, aussi pendant l'aperçu ; une face de
  référence reste une sélection unie.
### Revue doc 19, lot I, I1 (modes de construction, cotes nommées, R-1701 et R-1702)

- **Modes de construction** (R-1701) : barre « Tracer par » au bas du canevas et touche M
  pour passer au mode suivant, même au milieu d'une forme. Rectangle par le centre, par
  3 points (incliné) ou centre et 2 points ; cercle par 2 ou 3 points (les points
  existants cliqués restent sur le cercle) ; arc tangent au bout d'une ligne ou d'un arc ;
  polygone circonscrit (coté sur plats) ou par un côté ; rainure hors tout ou en arc ;
  ligne depuis le milieu. Chaque mode pose ses contraintes et reste une seule étape
  d'annulation ; le dernier mode de chaque outil est retenu. L'arc 3 points devient un
  mode de l'outil Arc.
- **Cote reprise par une autre** (R-1702) : pendant la saisie d'une valeur, un clic sur
  une autre cote insère son nom (`d1`, ou le nom saisi dans le champ « Nom ») ; la cote
  suit ensuite sa source (`fx d1 / 2 = 40 mm`, `d1 = 80 mm`). Boucles, source de
  référence et noms déjà pris sont refusés avec un message clair ; supprimer la source
  garde la dernière valeur dans les cotes qui l'utilisaient.
### Lot I, I4 (outil Filetage : mâle ou femelle, modélisé par défaut, R-1851 à R-1858)

- **Dialogue Filetage en sections** (R-1851) : « Où », « Filetage », « Dimensions »,
  « Représentation » ; libellés explicites avec infobulles et valeur prise quand le champ
  est vide ; plus de champs « (points) » ni de champs de face pour des points seuls.
- **Modélisé par défaut** (R-1852) : préférence « Filetages : modélisés / dessinés par
  défaut » (Préférences › Filetages) ; taraudage modélisé depuis un point (perçage simple
  puis filetage modélisé de la paroi, une étape d'annulation).
- **Filetage mâle depuis un point ou une face plane** (R-1853) : tige filetée (longueur,
  longueur filetée, chanfrein d'entrée, gorge de dégagement), type « Femelle / Mâle »
  demandé seulement quand la géométrie ne le dit pas.
- **Trou ou perçage hors cotes** (R-1854) : code `thread.size_mismatch`, dit dans le
  dialogue avec « Percer au diamètre de taraudage ».
- **Cône d'une autre conicité** (R-1855) : code `thread.cone_mismatch` et option
  « Conserver le cône modélisé » (avertissement `cone_kept` dans Vérifier).
- **Gorge sur une face en retrait** (R-1856) : le contrôle « gorge aussi large que le pas »
  part du niveau de la face.
- **Pièce d'étalonnage du jeu d'impression** (R-1857) : sous le profil Impression 3D,
  explication du jeu radial et « Créer la pièce d'étalonnage… » (nouveau document,
  taraudages aux jeux 0,10 à 0,30 mm, tiges, jeux gravés ; exportable). Décision :
  ADR-0025.

### Revue doc 19, lot H3 (modélisation de pièce, R-1601 à R-1613)

- **Échap dans un champ** (R-1601) : quitte le champ au lieu de fermer le dialogue ; un
  second Échap sur un dialogue modifié demande « Abandonner les modifications ? ».
- **Enlèvement depuis un plan au-dessus de la pièce** (R-1602) : le sens « Automatique »
  part vers la matière ; dans un sens qui ne la rencontre pas, l'erreur le dit (code
  `extent.misses_body`) et propose l'autre sens.
- **Propagation aux arêtes tangentes** (R-1603) : Congé et Chanfrein suivent les arêtes
  tangentes (option cochée par défaut) ; un chanfrein du bord fait le tour des congés.
- **Export STEP** (R-1604) : les congés décalés par une coque et les chanfreins de congés
  restent des cylindres et des cônes exacts (pièce de la revue : plus aucune surface
  facettée).
- **Esquisse sur un plan** (R-1605) : la pièce est dessinée en arrière-plan (arêtes
  grisées) et ses coins accrochent le curseur, sans contrainte.
- **Dialogues** : « À compléter » dit une seule fois après un premier choix (R-1606) ;
  arête en cause d'un chanfrein nommée lisiblement (R-1607) ; noms des listes de sélection
  à la ligne au lieu d'être coupés (R-1608) ; Importer a son « Parcourir… » (R-1609) ;
  Exporter montre ses 7 formats et retient le dernier choisi (R-1610).
- **Vue 3D** : pendant un aperçu, les arêtes vues à travers le corps estompé se prennent
  (R-1611) ; une face sélectionnée désigne la fonction qui l'a créée (R-1612).
- **Notifications** : plus de cadre vide rogné au-dessus d'un toast (R-1613).


### Revue doc 19, lot H2

Perçage et filetage avant la 0.1 alpha (R-1551 à R-1563, rapport FIL du testeur).

- **Modifier un filetage posé sur des points** (R-1551) : le perçage taraudé se rouvre tel
  quel, normalisé ou personnalisé (`design.hole` accepte les propriétés du taraudage
  personnalisé), sur ses points.
- **Vérifier juge l'appariement choisi** (R-1552) : `design.check` accepte `pair`, rend
  `pairing` ; plus de « aucun problème » sous une interférence.
- **Jeu par défaut 0,05 mm, « sans jeu » distinct de l'interférence** (R-1553) : code
  d'appariement `no_clearance` ; la mise aux cotes n'est plus cochée d'office.
- **Raisons précises** (R-1554) : cotes manquantes du perçage et désignation d'un filetage
  sur points en `object.missing_property` ; codes `hole.recess_too_small`,
  `hole.recess_too_deep` ; raisons du Valider grisé à côté des champs ; face de congé dite
  non filetable, nommée en clair.
- **Propriétés en français** (R-1555), **deux conventions nommées** pour la proposition
  d'un trou : avant-trou et nominal (R-1556).
- **Ø de perçage qui suit la désignation** en Taraudé, ou signalé avec « Utiliser »
  (R-1557) ; **points numérotés comme l'arbre** (R-1558) ; **perçage débouchant** signalé
  (sortie `breaks_through`, R-1559).
- **Filetage personnalisé** (R-1560) : « 20 tpi » dans le pas (`ValueField::literal` de
  gustave-widgets), conicité en français, un seul nom, état oublié après Annuler,
  propositions masquées.
- **Verdict d'appariement en vue** (R-1561), **anneaux dans l'aperçu mis aux cotes**
  (R-1562), **export : filetages cosmétiques annoncés** (`cosmetic_threads`, R-1563).
- gustave-ui (sans CHANGELOG) : textes du lot dans le bloc « lot H2 » de `i18n.rs` et de
  `messages.rs`, `ValueField::literal`.

### Revue doc 19, lot H1

Changements de Poncelet et du socle `gustave-ui` (qui n'a pas de journal propre).

- **Esquisse** (R-1502) : une Entrée ou un Échap de trop ne quittent plus l'esquisse ; seul
  « Terminer l'esquisse » (Ctrl+Entrée) y ramène, un rappel s'affiche une fois.
- **Noms par défaut** (R-1501) : une esquisse créée depuis la vue s'appelle « Esquisse1 » ;
  un fichier d'un seul solide importé prend le nom du fichier.
- **Suppression en esquisse** (R-1503) : la boîte d'impact annonce les fonctions réellement à
  réparer pendant l'édition d'une esquisse utilisée.
- **Interférences** (R-1504) : les pièces en interférence restent ombrées et translucides
  (nouveau style `ItemStyle::Translucent` de `gustave-viewport`), lisibles dans tous les
  thèmes.
- **Fichiers illisibles** (R-1505) : codes stables `import.unknown_format`,
  `import.unreadable`, `import.no_solid`, `assembly.part_unreadable`,
  `assembly.subassembly`, `assembly.part_unusable` et leurs phrases ; « Pièces du dossier »
  ne liste que les pièces insérables.
- **Import en assemblage** (R-1506) : « Importer » ouvre « Insérer une pièce », qui accepte
  STEP, STL, OBJ, 3MF et glTF comme composants ; `design.import` sur un assemblage est
  refusé (`import.in_assembly`).
- **Mineurs** (R-1507) : sélecteur de fichiers (clic sur un dossier : sélection, double-clic :
  entrée ; Entrée et Échap ne traversent plus ; nom du fichier seul dans les erreurs), « Suppr »
  dans les menus repliés du ruban, plus d'erreur rouge après la première face d'une liaison,
  recadrage après insertion ou import, F2 sélectionne le nom, volumes groupés par milliers,
  bouton œil nommé « Masquer <objet> », longueur à 0 refusée, menu Contrainte refermé quand
  l'esquisse change.

### Revue doc 19, lot G

- **Raccourci du Congé** (R-1401) : Maj+F ouvre le Congé dans une pièce (F seul reste
  « Tout voir » partout) ; sans effet pendant une saisie, quand un dialogue est ouvert ou en
  esquisse. Infobulle, aide des raccourcis et palette l'affichent.

### Revue doc 19, lot F (reliquat de la vague de contrôle)

Changements de Poncelet, du socle `gustave-ui`, de `gustave-features` (gustave-core) et de
`kernel-step` (gustave-kernel), qui n'ont pas de journal propre.

- **Valeur manquante nommée** (R-1301) : Extrusion ou Enlèvement validés sans distance
  disent « À compléter : Distance » (code `object.missing_property`, clé `distance`), en
  gris, au lieu de « Opération impossible ».
- **Chanfrein** (R-1302) : un champ obligatoire vide n'est plus signalé deux fois.
- **Congé ou chanfrein refusé** (R-1145) : l'arête en cause est tracée en rouge et le
  dialogue propose « Retirer cette arête » ; une arête venue d'une face choisie remplace la
  face par ses autres arêtes. L'aperçu d'`OpDialog` garde le `Fault` (`preview_fault`).
- **Références d'esquisse** (R-1115) : un document ancien reçoit ses références à
  l'ouverture, hors historique (`DocumentHost::with_open_migration`) ; plus d'étape
  « Références » ni de document modifié à la première édition d'une esquisse.
- **Cotes tapées** (R-1118) : du côté du curseur, et de l'autre côté quand celui-ci sort de
  la vue (`DrawParams::dimension_toward`, `dimension_within`).
- **Notifications** (R-1124) : la pile reste dans la vue (largeur et hauteur bornées).
- **Accessibilité et pilote** (R-1304, P-7, P-12, P-13, P-16, P-17) : lignes de l'arbre
  `TreeItem` au nom de l'objet, points de la frise « Historique : … », champ « Valeur de la
  cote », touches `Num0`…`Num9`, `workbench.failing_edge` dans le vidage.
- **Textes** (restes de R-1127 à R-1132) : profil à plusieurs régions (« cliquez dans la
  vue celles à utiliser »), erreurs après recalcul de l'aperçu en français, axe de
  révolution « Ligne de l'esquisse », plus de « Fichier de la … » coupé, infobulle de
  Vérifier en assemblage, groupe « Composants » d'un assemblage vide.
- **Export STEP** (R-1137) : un trou qui débouche dans une paroi parallèle à son axe reste
  un `CYLINDRICAL_SURFACE` exact. Une pointe de foret coupée par la paroi (bord
  hyperbolique) reste en facettes, comptées.
### Revue doc 19, lot E (perçage et filetage, R-1201 à R-1206)

Ce lot répond aux demandes de l'utilisateur et suit l'ADR-0023. Il touche Poncelet et le
socle `gustave-ui` : les textes français sont dans le bloc lot E de `i18n.rs`, et la
phrase de `thread.point_refused` dans `messages.rs`. `gustave-ui` n'a pas de journal
propre.

- **Perçage à cotes libres** (R-1201)
  - Champs du dialogue : diamètre, profondeur, lamage (Ø, profondeur), fraisure (Ø,
    angle) et pointe. Ils sont libres et vides par défaut, et acceptent une valeur, une
    expression ou un paramètre.
  - La taille normalisée (« Passage de vis », « Ø de perçage ») n'est qu'une suggestion
    qui remplit ces champs.
  - Valider reste grisé tant que le diamètre ou la profondeur manque, et la raison est
    donnée en français.
  - Un document ancien (`size` seul) se relit à l'identique.
- **Filetage depuis des points** (R-1202)
  - `design.thread` accepte `points` : points d'esquisse, sommets, points de
    construction ou coordonnées.
  - Chaque point devient un perçage taraudé au diamètre de taraudage, avec un filet de
    1,5 d et une marge de trois pas. La longueur, la profondeur et le Ø se règlent.
  - Tout se fait en une seule étape d'annulation.
  - Un filetage modélisé depuis un point est refusé (`thread.point_refused`).
  - Les perçages prennent le préfixe `hole_prefix` (« Perçage » dans l'interface
    française).
- **Plusieurs faces** (R-1203)
  - `design.thread` accepte `faces`, avec une fonction par face.
  - Une face d'un autre diamètre reçoit sa propre désignation (`{face, designation,
    sizing}`).
  - Le dialogue liste les faces et les points. Un clic ajoute un élément, un nouveau
    clic le retire, et la sélection courante peut être reprise.
  - Les fonctions créées ensemble partagent le préfixe du premier nom (Filetage1,
    Filetage2).
- **Filetage personnalisé** (R-1204)
  - Une bascule « Normalisé / Personnalisé » est en tête du dialogue.
  - En personnalisé, la section est ouverte : entrées, limites facultatives des
    diamètres (`major_min` … `minor_max`, enregistrées dans l'attribut) et nom.
- **Bibliothèque de filetages** (R-1205)
  - « Enregistrer ce filetage… » écrit dans
    `<configuration>/poncelet/thread-library.toml`.
  - La liste « Filetages enregistrés » remplit le dialogue.
  - Le document garde toujours la définition complète.
  - En mode capture ou script, la bibliothèque reste en mémoire seulement.
- **Appariement sur les cotes** (R-1206)
  - Dès qu'un côté est personnalisé, le verdict porte sur l'angle, le pas et la
    conicité, puis sur le jeu des diamètres majeur, moyen et mineur et sur l'engagement.
    Il nomme la cote fautive et donne l'écart.
  - « Apparier avec… » reprend les cotes de l'autre filetage avec le jeu choisi
    (`mating_thread`) et affiche le verdict en direct. Vérifier donne le même verdict.
- Pilote de scénarios : `tools/scenarios/lot-e` (documents et quatre scénarios).

### Revue doc 19, vague de contrôle, lot A (régressions et bloquants)

Changements de Poncelet et du socle `gustave-ui` (qui n'a pas de journal propre).

- **Modifier un filetage** (R-1101) : la face enregistrée en liste d'un élément se relit
  comme un nom (préremplissage des dialogues de modification, sélecteur d'élément, mesure
  de la face) ; en modification, la face est mesurée sur le solide d'entrée du filetage
  (elle n'existe plus dans le solide final après la mise aux cotes) : « Face mesurée »,
  « Filetages proposés » et la case de mise aux cotes reviennent, Valider est actif. Un
  clic sur une face produite par la fonction modifiée reprend sa face d'entrée.
- **Défauts décimaux des formulaires** (R-1102) : un formulaire incomplet donne ses
  valeurs typées comme la validation les lit (`FormModel::draft_json`) : « 0,01 » reste le
  nombre 0,01, plus jamais la chaîne `"0,01"` (import STL / OBJ bloqué). Un champ refusé
  que le dialogue dédié ne dessine pas apparaît sous lui, « À corriger », et se corrige
  sur place. La tolérance des surfaces courbes, masquée pour un maillage, quitte les
  paramètres.
- **Prise d'arête** (R-1103, régression de R-203) : en perspective, le test de visibilité
  d'une arête utilise le point 3D exact sous le curseur (intersection du rayon et de
  l'arête) au lieu du point interpolé à l'écran : les arêtes intérieures entre deux faces
  visibles se prennent et se pré-surlignent de nouveau, en filtres Tout et Arêtes. Les
  arêtes et faces retenues par le dialogue ouvert (chanfrein au rectangle…) restent
  surlignées.
- **Esquisses hors XY** (R-1104) : une esquisse libre est dessinée dans la vue 3D sur son
  propre support (plan, face, plan de construction), plus à plat sur XY.
- **Échap sur « Abandonner … ? »** (R-1105) : vaut « Continuer » ; le dialogue de dessous
  ne lit plus Entrée ni Échap tant que la question est posée.
- **Bulle de cote** (R-1106, régression de R-113) : la valeur calculée ou l'erreur du champ
  passe sous la rangée « Valeur de la cote », repliée à la largeur de la bulle, et la
  bulle reste dans le canevas.
- **Cote de référence puis Entrée** (R-1107) : le focus revient au champ après un clic sur
  la case, et Entrée est lue au niveau de la bulle.
### Revue doc 19, vague de contrôle, lot C (textes et formats, R-1126 à R-1135)

Changements de Poncelet, du socle `gustave-ui` et du cœur `gustave-core` (qui n'ont pas de
journal propre).

- **Format décimal** (R-1126) : « 12,5 » est accepté dans les champs à flèches (Déplacer,
  rotation, départs de filet : `numfmt::drag_value`) au lieu de revenir à 0 ; éditeur de cote,
  champs à expression, Propriétés, coordonnées d'occurrence, écarts de liaison, mesures et
  résumés affichent la virgule. Un nombre sans unité tapé dans une longueur ou un angle de
  Propriétés reçoit son unité.
- **Anglais restant** (R-1127) : erreurs d'expression (« référence inconnue »), valeur nulle,
  fichier qui n'est pas un document Gustave, « Impossible de prolonger », libellés d'annulation
  de l'esquisse et de l'assemblage, toast « Enlèvement : appliqué », types Balayage et Lissage.
  Nouveaux codes ADR-0021 `sketch.nothing_to_extend` et `value.zero`.
- **Propriétés** (R-1128) : « À droite », « Toute la face », « Cosmétique » ; « Désignation »
  pour le filetage ; entités de liaison résumées (« Face de Axe »).
- **Vérifier et Interférences** (R-1129) : résultat rédigé, verdict en tête puis une ligne par
  problème ; JSON au mode développeur ; formulaire sans section de filetage quand il n'y en a
  pas, « Tous les corps » par défaut.
- **Noms par défaut français** (R-1130) : Esquisse1, Extrusion1, Congé1, Liaison1, Plan1… pour
  ce que crée l'interface ; les documents existants et les scripts gardent leurs noms.
- **Ouverture des dialogues** (R-1131) : plus d'erreur rouge tant qu'un champ obligatoire est
  vide ; indication neutre à la place. Le message générique ne conseille plus Ctrl+Z.
- **Vue vide** (R-1132) : message propre à l'assemblage (« Insérer une pièce ») et conseil
  réalisable en pièce.
- **Notifications** (R-1133) : nom du fichier seul et chemin en infobulle (export, ouverture,
  pièce ouverte) ; notifications vidées au changement de document.
- **Touches et accessibilité** (R-1134, R-1135) : Suppr, Retour arrière, Entrée, Échap, Maj
  dans les raccourcis affichés ; noms accessibles d'egui en français.
- Test de garde `session_tests_vagueC.rs` : chaque dialogue de la barre, les erreurs
  courantes, Propriétés d'une pièce riche et d'un assemblage, sans mot anglais ni nombre à point.
### Revue doc 19, vague de contrôle, lot D

Fichiers, assemblage, STEP, filetage cosmétique, mise en page. Changements de Poncelet,
du socle `gustave-ui` et du noyau (`kernel-api`, `kernel-mesh`, `kernel-step`), qui n'ont
pas de journal propre.

- **Export STEP** (R-1137) : cônes exacts (`CONICAL_SURFACE` : pointe de foret, fraisure,
  chanfrein de révolution) ; les cylindres voisins d'un chanfrein ou d'un trou borgne
  restent exacts. Le message de fin compte les cônes, la note du dialogue est à jour.
- **Insérer une pièce** (R-1136) : bouton « Parcourir… », pièces du dossier listées ;
  seule la première occurrence est fixée par défaut, et le dialogue ne le dit que dans
  ce cas. Chemins préremplis absolus même pour un document ouvert par un chemin
  relatif (R-1138).
- **Ouvrir** (R-1139) : un fichier qui n'est pas un document Gustave est refusé dans le
  sélecteur, qui reste ouvert, avec le nom seul ; la fin d'un long chemin reste visible.
- **Liaison** (R-1140) : faces rédigées en clair ; un côté manquant est nommé par son
  libellé (« Seconde entité »).
- **Arbre** (R-1141) : le clic droit sélectionne la ligne ; « Placer la barre de reprise
  ici » n'est proposé que pour les fonctions.
- **Filetage cosmétique** (R-1142) : anneaux sur chaque position d'un perçage taraudé,
  conservés après un congé, un chanfrein ou une poche en aval.
- **Ruban** (R-1143) : plus aucun libellé coupé ; en manque de place, les dernières
  sections se replient en boutons à menu titrés, puis en icônes avec infobulle.
- **Paramètres** (R-1144) : panneau de largeur stable, carte sur deux lignes ; définition
  circulaire et mot réservé expliqués sous la ligne.
- **Congé, chanfrein** (R-1145, partiel) : l'erreur du noyau désigne l'arête en échec
  (`KernelError::BlendFailed`, paramètre `edge`), nommée en clair dans l'arbre.
- **Champs de sélection** (R-1146) : cliquer un champ actif le laisse actif.
- **Balayage** (R-1147) : profil et trajectoire repris de l'esquisse sélectionnée.
- **Boîte d'impact** (R-1148) : un bouton par colonne, texte aligné à gauche.
- **Listes de sélection** (R-1149) : croix de retrait dans une colonne fixe, nom coupé à
  sa place, nom complet en infobulle.
- **Modification** (R-1150) : plus de changement fantôme « extent set to blind ».
- **Assemblage** (R-1151) : le bandeau d'état reste au-dessus de l'encadré de tâche.
- **Vue 3D** (R-1152) : la grille du sol ne se dessine plus sur les corps situés sous
  z = 0 ; (R-1153) normales lissées sans franchir les plis de plus de 40° : plus
  d'ombrage strié sur un lissage carré → carré.
### Revue doc 19, vague de contrôle, lot B

Esquisse (R-1108 à R-1125). Changements de Poncelet, du socle `gustave-ui` et du cœur
`gustave-core` (qui n'ont pas de journal propre).

- **Outil Cote** : les axes X et Y se pointent comme des lignes infinies ; un clic sur un
  axe n'est jamais pris pour le vide (R-1108). Le clic de pose pose la cote, même sur une
  entité (R-1109). Nouvelle cote de longueur d'arc, contrainte `arc-length` du solveur
  et type `ArcLength` (R-1121). Le fantôme de la cote à poser est dessiné comme une cote
  pilotante, sans parenthèses (R-1125). Les 34 paires du tableau de la revue (35 tests)
  (`ux-esquisse.md`) sont des tests automatisés, axes compris.
- **Références** : origine et axes hors des compteurs, de l'arbre et de la numérotation ;
  une esquisse sans géométrie est « Vide » (R-1110). La démo crée ses esquisses avec leurs
  références : les ouvrir n'ajoute plus d'étape (R-1115, partiel : les anciens documents
  la reçoivent encore).
- **Ajuster** : les axes ne limitent plus la coupe ; ils arrêtent toujours un Prolonger
  (R-1112).
- **Tracé** : horizontale et verticale déduites à 3° près, alignement sur les points
  survolés (R-1113) ; polygone : nombre de côtés en texte d'aide, le dernier retenu
  (R-1116) ; deux Échap abandonnent la forme en cours de saisie (R-1117) ; cotes tapées
  posées à 30 px de la forme quel que soit le zoom (R-1118, partiel).
- **Cadrage** : une esquisse neuve montre 100 mm ; le premier solide est recadré sous la
  barre de vue (R-1111).
- **Menu Contrainte** : la raison réelle d'une contrainte grisée (déjà présente,
  redondante, en conflit, écraserait la géométrie, sélection inadaptée) (R-1114).
- **Affichage** : esquisses inactives opaques, contraste 3:1 (R-1119) ; égalités d'une
  forme regroupées en un symbole « =n », symboles écartés des étiquettes de cote, bouton
  « Coïncidences » pour masquer leurs symboles (R-1123) ; bulles, barres et menus gardés
  dans le canevas, champs élargis pour une expression (R-1124, partiel).
- **Propriétés** : section du symbole de contrainte sélectionné (R-1120).
- **Profil** : un segment relié à rien est signalé comme tel, extrémités surlignées, avant
  toute proposition de régions ; code `profile.free_curve` (R-1122).

### Revue doc 19, lot 9 (nouvelles fonctions)

Changements de Poncelet, du socle `gustave-ui` et du noyau `kernel-mesh` (qui n'ont pas
de journal propre).

- **Mesurer** (R-901) : opération en lecture `design.measure` (distance minimale entre
  points, sommets, arêtes, faces et corps avec ses deux points et ses composantes ;
  angle entre arêtes droites ou faces planes ; rayon et diamètre d'une arête
  circulaire ou d'une face cylindrique ; entraxe ; longueur, aire, volume) et outil non
  modal « Mesurer » de la section Contrôle (touche M) : panneau dans la vue et cote
  temporaire, aucune étape d'annulation. Mesure dans l'esquisse : non faite.
- **Régions de profil** (R-902) : arrangement planaire des courbes d'une esquisse
  (découpe aux croisements et jonctions en T), propriété `regions` des extrusions,
  révolutions et balayages, régions choisies d'un clic dans la vue (survol hachuré) ;
  sans `regions`, comportement inchangé. Une ligne qui traverse un rectangle donne deux
  régions extrudables séparément. `contours` inconnu refusé dès la création ; faux
  « contour ouvert » remplacés par la proposition des régions, vrais bouts ouverts
  toujours signalés. Opération `design.profile.regions`. Codes `profile.unknown_contours`,
  `profile.region_lost`, `profile.regions_available`.
- **Axe de révolution par clic, balayage, lissage** (R-903) : axe pris sur une ligne de
  l'esquisse ou une arête droite d'un corps (référence persistante) ; `design.sweep`
  (profil le long d'un chemin de lignes et d'arcs tangents, ouvert ou fermé) et
  `design.loft` (faces réglées entre sections), dialogues dédiés avec aperçu, entrées
  Balayage et Lissage de la section Fonctions. Noyau : `MeshKernel::sweep_path`
  (repère à rotation minimale) et `MeshKernel::loft`. Codes `revolve.axis_not_straight`,
  `sweep.path_invalid`, `sweep.not_tangent`, `loft.section_invalid`.
- **Filtres de sélection** (R-904) : filtres « Sommets » (sommets nommés des maillages
  affichés) et « Corps », option « Visibles seulement » des rectangles de sélection.
- **Ruban** : marge des boutons ramenée à 3 px et densité intermédiaire (libellés
  raccourcis à 4 lettres) avant les icônes seules, pour garder des libellés à 1280 px.
### Revue doc 19, lot 8 (cœur, reconstruction et performance)

Changements de Poncelet et des socles `gustave-core` et `gustave-ui` (sans journal
propre).

- **Erreurs isolées** (R-801) : une fonction en erreur ne bloque plus que ce qui dépend
  vraiment d'elle ; les fonctions suivantes du corps sont « calculées sans » elle
  (avertissement dans l'arbre) ; la masse se calcule sur la dernière version valide des
  corps. Nouveau `Feature::passes_failed_input` dans `gustave-document`.
- **Esquisse utilisée** (R-115) : pendant l'édition d'une esquisse, son aval est différé
  (forme et état conservés, « à recalculer ») et recalculé à la sortie de l'esquisse
  (`Document::defer_dependants`, `DocumentHost::defer_dependants`).
- **Modification d'une fonction** (R-807) : des arêtes ou des faces s'ajoutent à un congé,
  un chanfrein… en une étape (`design.repair` avec `add: true`).
- **Solveur** (R-802, R-803) : un grand changement de cote est suivi par paliers ; une
  contrainte redondante mais cohérente n'arrête plus l'extrusion.
- **Perçage, congés, corps** (R-804, R-805, R-806) : perçage sur les centres de cercles par
  défaut (`isolated_and_centers`) ; noms d'arêtes renvoyés sans guillemets ; corps qui ne
  font que se toucher : code `kernel.bodies_touching` et message dédié ; code
  `hole.no_points` traduit.
- **Performance** (R-808, R-809, R-810) : esquisse résolue et cibles d'accrochage en cache
  (un trait dans une esquisse utilisée : 208 → 0,3 ms sur une pièce de 22 fonctions) ;
  pick de survol mémorisé, libellés d'historique et erreurs calculés une fois par
  instantané ; cache de formes borné en mémoire (1 Gio, `GUSTAVE_SHAPE_CACHE_MB`) ;
  `design.remove.impact` pour un seul mode (`mode`).

### Revue doc 19, lot 5 (vue, navigation, mise en page)

Changements de Poncelet et du socle `gustave-ui` (qui n'a pas de journal propre).

- **Sortie d'esquisse** (R-501) : « Terminer l'esquisse » revient en vue isométrique
  cadrée ; Extrusion / Révolution ouvertes dans une vue alignée sur un axe passent en
  isométrique ; les points isolés d'esquisse sont dessinés (croix).
- **Dialogue ancré** (R-502) : dessiné dans la colonne de droite à la place de
  Propriétés (`Placement::Panel`), vue et cube dégagés ; barre de défilement visible au
  repos, « Valider » collé en bas ; Perçage : type, taille, profondeur avant la liste
  des positions.
- **Raccourcis** (R-503) : F = Tout voir partout (Ctrl+0 retiré, Congé sans touche) ;
  Retour arrière = Suppr en 3D ; aide générée et groupée (Général, contexte, Vue 3D avec
  souris et touches de vue), une ligne par commande ; touches de vue actives sans
  survoler la vue.
- **Navigation** (R-504, R-505, R-509, R-510) : zoom à la molette vers le point de la
  pièce sous le curseur et orbite autour du point visé ; même vitesse de zoom en 2D et
  en 3D (15 % par cran, `design_tokens::navigation`) ; zoom clavier d'egui désactivé ;
  étendue minimale de cadrage (10 mm) en 2D et en 3D ; le bouton d'orbite de la
  préférence fait le panoramique en esquisse.
- **Vues** (R-506) : cube avec arêtes, flèches vers les faces voisines quand une face est
  vue de face, bouton d'accueil ; Ctrl+1/3/7 (arrière, gauche, dessous) ; transition de
  200 ms ; menu « Vues ▾ » avec touches et bascule Perspective / Orthographique ; barre
  de vue limitée à gauche du cube.
- **Ruban** (R-507) : largeurs mesurées par (langue, contexte, densité) ; palier
  intermédiaire à libellés tronqués ; titres de sections toujours affichés ; Cotes,
  Grille, Tout voir, Annuler, Rétablir libellés ; icône distincte pour « afficher les
  cotes ».
- **Notifications** (R-508) : trois toasts au plus, fusion « (×n) », pause au survol,
  nom de fichier seul (chemin en infobulle), journal dans la barre d'état, toasts dans
  le coin de la vue au-dessus de la ligne d'aide.
- **Palette** (R-511) : actions de la barre (contexte courant d'abord) et commandes de
  l'interface, en français, avec raccourcis ; identifiants et opérations brutes en mode
  développeur seulement.
- **Propriétés** (R-512) : un seul titre ; Désactiver / Supprimer sous le nom.
- **Chemins morts** (R-513) : bibliothèque de composants « bientôt » retirée du panneau.
- **Retour d'état** (R-514) : la ligne du bas de la vue 3D dit ce qui est attendu (face
  support, arêtes, faces, réglage du dialogue, sélection courante) ; boutons de la
  bannière de support encadrés ; filtre actif visible.
- **Barre d'état** (R-515) : « Rendu » avec le détail en infobulle.
- **Filetage cosmétique** (R-516) : anneaux au pas et cercles de fond dessinés sur la
  face filetée.
### Revue doc 19, lot 4 (textes et erreurs)

- **Erreurs en français, rédigées à partir des codes** (R-402) : toasts, aperçus, éditeur
  de cote, arbre, barre de reprise, panneau de paramètres, réparation et boîte de
  suppression affichent une phrase française qui dit quoi faire, construite à partir du
  code et des valeurs de l'erreur (ADR-0021 §6), jamais le message anglais du cœur
  (gardé pour les journaux, la ligne de commande et l'assistant). Nouveaux codes
  `kernel.empty_result`, `kernel.boolean_failed`, `kernel.feature_failed` (congé,
  chanfrein, coque, perçage), `face.not_planar`, notes `remove.*` de
  `design.remove.impact` ; liaisons incompatibles nommées (`mate_names`). Contrôles de
  filetage et verdicts d'appariement portent un code et des valeurs (`ThreadIssue::params`,
  `Pairing::code`).
- **Historique en français** (R-403) : chaque étape d'annulation garde son appel
  (`TransactionRecord.call`) ; libellés « Tracer une ligne (Esquisse1) », « Modifier le
  paramètre largeur » dans les toasts Annulé/Rétabli, les infobulles, la liste et la frise ;
  toutes les opérations ont un titre français.
- **Propriétés sans clé interne ni JSON** (R-404, R-405) : type en nom métier, libellés
  pour toutes les clés, sélections résumées (« 1 face »), listes fermées traduites, nom du
  corps (et non de sa dernière fonction), libellés coupés avec infobulle ; cotes nommées
  « Distance 2 » au lieu de « C8 » ; suggestions de contraintes sans numéro d'entité ;
  support d'esquisse lisible dans le toast de création.
- **Unités** (R-406) : longueurs affichées dans l'unité du document ; « 30° » au lieu de
  « 30 deg ».
- **Filetage** (R-407) : « Nombre d'entrées », champ entier (1 par défaut) sous « Options ».
- **Vocabulaire et icônes** (R-408) : « Symétrie », « Nouvelle esquisse », « Afficher les
  interférences », « Avancer la barre à la fin » ; icônes Enlèvement, Interférences,
  Vérifier ; glossaire dans le doc 19.
- **Aides** (R-409) : infinitif partout ; aide des filetages gaz ISO 7 en une phrase.

### Revue doc 19, lot 1b (esquisse : références, accrochages, outils, saisie)

- **Références d'esquisse** (R-102, R-107) : origine, axes et arêtes de la face support
  projetées sont des entités ordinaires de l'esquisse, de construction et fixes
  (`Entity::external`), qu'on accroche, contraint et cote sans cas particulier ; à
  chaque recalcul, chaque arête projetée suit l'arête de même nom (une cote vers un
  bord suit la pièce). `design.sketch.references` (idempotente) ;
  `design.sketch.create` accepte `references: true` (même étape d'annulation) ; la
  nouvelle esquisse de l'interface les reçoit, une esquisse existante les reçoit à
  l'entrée. Suppression, ajustement et glisser refusés avec le code
  `sketch.reference_geometry` (ADR-0021).
- **Esquisse active seule utilisable** (R-103) : celles du même repère sont grisées et
  non pointables, les autres masquées.
- **Accrochages** (R-107) : milieu, quadrant, intersection, sur courbe, origine ; le
  clic accroché crée la contrainte (`Midpoint`, `PointOnLine`, `PointOnCircle`) ;
  grille affichée ≠ accrochée (bascule « Accrocher à la grille », désactivée par
  défaut) ; Alt suspend l'accrochage.
- **Glisser** (R-108) : `sketch.drag_entity` (ligne translatée, rayon d'un cercle ou
  d'un arc) ; `sketch.drag_point` accepte `coincident_with` : un point lâché sur un
  autre y devient coïncident.
- **Outils** (R-109) : Arc 3 points, Polygone (côtés égaux, cercle de construction),
  Rainure, Ajuster (`sketch.trim`, T), Prolonger (`sketch.extend`), bascule
  Construction (X).
- **Saisie** : lettres et « ( » vont au premier champ pendant une forme, Tab aussi
  (R-111, `Workbench::keyboard_captured`) ; valeur préremplie de la bulle de cote
  sélectionnée, rayon et ouverture d'arc à la même étape (R-112) ; bulle de cote de
  largeur fixe (R-113) ; Échap dans un champ le vide, l'Échap d'un dialogue ne quitte
  plus l'esquisse, polyligne refermée terminée (R-114).
- **Entrée et sortie** : outil Ligne actif dans une nouvelle esquisse (R-119) ;
  « Vue 3D » termine l'esquisse, un dialogue `design.*` ramène au modèle (R-120).

### Ajouté

- **Filetages : proposition, mise aux cotes, filetage personnalisé** (doc 19, lot 10 ;
  ADR 0020). `design.thread.suggest` (lecture) mesure une face et classe les filetages
  par écart (arbre Ø11 → M10 avec enlèvement, trou Ø8,5 → M10, cône 1:16 → R / Rc / NPT) ;
  le dialogue préremplit la désignation et liste les candidats. `design.thread` accepte
  `sizing` (faux par défaut) : la face est ramenée aux cotes du filetage (tournage,
  ajout de matière, alésage, rebouchage) en une seule étape, sortie `face_sizing` et
  résumé dans le dialogue. `standard: custom` (`major_diameter`, `pitch` / `tpi`,
  `flank_angle`, `taper`, `depth`, `base`) décrit un filetage hors tables (désignation
  `Ø10x1.1`, signalé par le contrôle de pièce) ; famille « Personnalisé » et section
  « Dimensions » dans le dialogue.
- **Pilote de scénarios d'interface** (`poncelet --script scenario.toml`) : étapes TOML
  injectant de vrais événements egui (clics, glisser, molette, touches, texte, clic sur
  un widget désigné par son nom accessible), attente du calcul, captures PNG et vidages
  texte de l'état (widgets visibles et coordonnées, mode, sélection, arbre, dialogue,
  toasts) ; `tools/ux-run.sh` lance un Xvfb privé ; doc `tools/README-scenarios.md`.
  Les boutons, éléments de menu et sections repliables de `gustave-widgets` exposent
  désormais leur nom à l'accessibilité.
- **Suppression avec reconstruction** (doc 17, E-50 ; ADR 0019) : `design.remove`
  (modes `rebuild` et `cascade`, une étape d'annulation) et la requête à blanc
  `design.remove.impact` ; suppression d'entités d'esquisse ; fonctions désactivées
  transparentes dans leur corps (`disabled_reason`), réparées et réactivées par
  `design.repair`.
- **Esquisse sur un support** (E-10) : `design.sketch.create`, `design.sketch.place`,
  `design.sketch.support` (support valide, repère, sens de vue) ; l'esquisse suit sa face.
- **Points d'esquisse comme références** (E-15) : `design.sketch.points`, perçages sur
  des points d'esquisse (`points`, règle `sketch_points`), point de construction
  `sketch_point`.
- **Paramètres** (E-21 à E-23) : table « utilisé par », renommage, suppression gardée,
  création depuis une valeur, erreurs d'expression en clair (`gustave-api`).
- **Interface (doc 17)** : barre d'outils contextuelle par sections (pièce, esquisse,
  assemblage), un seul « Terminer l'esquisse » mis en avant (Ctrl+Entrée ; Entrée ou
  Échap hors saisie) ; sélection 3D au rectangle (fenêtre / capture) et filtres ;
  dialogues structurés (boîtes de sélection, sections repliables, aperçu à chaque
  champ) ; saisie dynamique et éditeur de cote à expressions et paramètres ; outil
  Cote (D).
- **Esquisse sur un support dans l'interface** (E-10) : « Esquisse » (S) sur la face
  plane ou le plan sélectionné, sinon choix du support dans la vue (plans de base,
  faces planes), vue orientée normale au plan ; « Changer le support » dans l'arbre et
  les propriétés.
- **Points d'esquisse en 3D** (E-15) : affichés et cliquables quand un dialogue en
  demande ; perçage par points cliqués ou par tous les points d'une esquisse (règle),
  la face venant du support de l'esquisse.
- **Suppression avec impact dans l'interface** (E-50) : Suppr dans la vue 3D, l'arbre
  ou l'esquisse ouvre la boîte d'impact (supprimer et reconstruire, supprimer aussi
  les dépendantes, annuler) ; suppression multiple ; fonctions désactivées visibles
  avec leur raison.
- **Table des paramètres sur le cœur** : `core.parameter.list` (« utilisé par » en
  langage métier, liens vers les utilisateurs), `core.parameter.rename`,
  `core.parameter.delete`, `core.parameter.create_from` depuis un champ.
- Noms lisibles des faces et arêtes dans les dialogues et la vue (« Face d'extrémité
  de Plaque », « 4 arêtes de Plaque ») ; propriétés d'occurrence, de composant et de
  liaison en langage métier.
- Captures : commandes de script `support`, `remove=<objet>`,
  `edit=<esquisse>:<entité>`.

### Modifié

- **Codes d'erreur stables** (doc 19, R-401 ; ADR 0021) : les erreurs portent un code
  (`profile.invalid_region`, `feature.needs_repair`, `sketch.over_constrained`…), des
  paramètres nommés et le message anglais (`Fault`, dans `OpError`, `ObjectState::Error`
  / `Blocked` et les erreurs d'esquisse ; `gustave-core`, `gustave-ui`). Plus aucune
  décision n'est prise sur le texte : garde des contours de `design.remove`, promotion
  en nouveau corps, état « à réparer », proposition de cote de référence, statut
  d'esquisse (`status_code`) et d'assemblage (`status_code`), axe de révolution,
  candidats de filetage, réactivation des fonctions désactivées. Les sorties JSON
  (`errors`, `design.check`, `design.profile.check.issues`) donnent des objets
  `{code, params, message}` ; les fonctions désactivées enregistrent aussi
  `disabled_fault`. Les anciens fichiers (états et raisons en texte) se relisent. Test
  garde-fou `no_text_decisions` dans chaque dépôt.
- **Taraudage gaz ISO 7** (E-60) : une désignation `R …` pour un perçage taraudé ou un
  taraudage donne **Rp** par défaut (EN 10226-1), Rc sur demande (`Rc`, `R2`, `BSPT`,
  `PT`) ; phrase d'aide et taraudage par défaut dans `design.thread.sizes`.
- Dialogues de filetage et de perçage taraudé : note d'aide sur les filetages gaz,
  Rp proposé avant Rc.

### Corrigé

- **Revue doc 19, lot 2 (sélection, arbre, suppression)** :
  - La sélection 3D et 2D est revalidée à chaque révision : après une annulation, un
    congé validé ou une réparation, plus de face, d'arête, de corps ni d'entité
    d'esquisse disparus dans la sélection ni dans un dialogue prérempli (R-201).
  - Clic sur une face : l'arbre, les propriétés et Suppr visent la même fonction (celle
    qui a créé la face) ; Échap vide la sélection 3D et celle de l'arbre (R-202).
  - Arêtes : prises à quelques pixels de leur trait même quand une face voisine est vue
    de biais (test de visibilité au point de l'arête) ; l'arête survolée est surlignée
    même avec l'affichage des arêtes coupé (R-203).
  - Une seule suppression interactive : le bouton « Supprimer » des propriétés et la
    palette (« Supprimer une fonction ») ouvrent la boîte d'impact de `design.remove` ;
    une entité d'esquisse sélectionnée est supprimée seule, sans l'esquisse, et
    « Désactiver » n'est plus proposé pour elle (R-204).
  - Boîte de suppression : impact calculé sur le fil de calcul (l'interface ne se fige
    plus), Entrée désactivée tant qu'il n'est pas connu ou s'il a échoué, deux colonnes
    « si je reconstruis » / « si je supprime tout » avec la raison courte, boutons sur
    une ligne, sélection synchronisée et toast « n reconstruites, m à réparer » (R-205).
  - Filtre « Corps » + Suppr : toutes les fonctions du corps (R-206).
  - Congé / chanfrein ouvert : un clic sans arête ni face (corps, plan) ne vide plus la
    liste du dialogue, et les arêtes cliquées s'ajoutent au lieu de remplacer (R-207).
  - Choix du support d'esquisse : un clic sur un axe, un point ou le vide dit « Choisissez
    une face plane ou un plan » (R-208).
  - Sélection multiple en esquisse : section « Sélection : n entités » par type, avec
    l'accord du pluriel, dans les propriétés (R-209).
  - « Modifier… » en tête du menu de l'arbre et dans les propriétés d'une fonction ;
    clic droit dans la vue 3D : l'élément survolé est sélectionné et un menu propose les
    actions applicables (modifier, congé, chanfrein, esquisse sur la face, perçage,
    filetage, coque, masquer le corps, supprimer, tout désélectionner) (R-210).
  - Barre de reprise : prise sur toute la largeur et ±9 px, y compris en commençant le
    glisser sur la ligne voisine ; libellé en infobulle ; pendant le glisser d'une
    fonction, les emplacements interdits par une dépendance sont marqués en rouge avec
    la raison, et y lâcher la ligne ne lance rien et l'explique en français (R-211).
- **Fichiers et préférences (revue doc 19, lot 6)** :
  - Menu ☰ : Nouvelle pièce (Ctrl+N), Nouvel assemblage, fichiers récents, Importer…,
    Exporter… ; section « Fichier » aussi dans la barre de la pièce ; l'entrée
    « Assemblage » du sélecteur de mode crée un assemblage (la question des
    modifications non enregistrées est posée d'abord) ; « Insérer » n'est plus proposé
    dans une pièce (R-601).
  - Ouvrir / Enregistrer sous : sélecteur de fichiers intégré (dossiers, dossier
    parent et personnel, filtre `.gustave` / `.gustaveproj`, `~` développé, chemins
    relatifs au dossier affiché), `.gustave` ajouté au besoin, dossier inexistant
    signalé, confirmation avant d'écraser, Entrée valide, nom prérempli sélectionné ;
    départ dans le dossier du document ou le dernier dossier utilisé (R-602, R-603).
  - Export : dialogue dédié (liste de formats, chemin absolu au nom et dans le dossier
    du document, « Parcourir… », corps), toast avec le chemin absolu écrit ; le corps
    prérempli ignore les plans de construction (R-604).
  - Export STEP : perçages, cercles extrudés et congés d'arêtes droites écrits en
    cylindres exacts (`CYLINDRICAL_SURFACE`, `CIRCLE`) ; les autres surfaces courbes
    restent en facettes, annoncé dans le dialogue et par un avertissement après l'export
    (`design.export` renvoie `cylindrical_faces` et `faceted_curved` ; ADR 0022, R-605).
  - Préférences : taille, position et maximisation de la fenêtre, projection 3D et
    dernier dossier mémorisés ; un fichier illisible est renommé `preferences.toml.bak`
    avant toute réécriture, avec un avertissement exact (R-606).
  - Pilote de scénarios : action `close_window` (croix de la fenêtre sans arrêter le
    scénario, revue doc 19 P-3) ; scénario `tools/scenarios/fichiers.toml`.
- **Revue doc 19, lot 7** (assemblage) :
  - Double-clic sur une occurrence ou un composant, menu contextuel et Propriétés :
    « Ouvrir la pièce » (nouvelle fenêtre sur le fichier source, « Fichier introuvable »
    sinon) et « Déplacer… » ; plus de dialogue d'édition d'occurrence vide en erreur (R-701).
  - Liaison : un corps en fil de fer ne masque plus la pièce du dessous ; survol
    « occurrence · face » ; une 2ᵉ face de la même occurrence est refusée au clic (R-702).
  - Glisser d'occurrence : l'occurrence sous le curseur suit le pointeur dans le plan de
    ses degrés de liberté, sans rotation parasite (le solveur garde d'abord
    l'orientation) (R-703) ; erreur d'aperçu affichée près du curseur, seule la dernière
    requête réussie est exécutée au relâchement (R-709).
  - Dialogues dédiés en français pour les interférences (tableau cliquable), l'import,
    l'export, l'insertion et le déplacement d'occurrence ; tolérance d'import 0,01 mm
    par défaut (R-704).
  - Statut d'assemblage cohérent : DDL en orange, problèmes comptés dans la barre d'état
    (« 1 problème », cliquable), accord du pluriel (R-705).
  - Arbre d'assemblage : groupes « Composants » (occurrences en retrait) et « Liaisons » (R-706).
  - `design.check` contrôle aussi l'assemblage : interférences, fichiers source absents
    (`missing_parts`), liaisons non résolues dans le dialogue (R-707).
  - Insertion : l'occurrence créée est sélectionnée ; fichier absent → code
    `assembly.part_not_found`, chemin cité une fois (R-708).
- **Revue doc 19, lot 3 (dialogues et saisie)** :
  - Virgule décimale acceptée partout (champs, expressions, cotes, saisie dynamique, table
    des paramètres) : une virgule entre deux chiffres est décimale, les arguments se
    séparent par `;` (ou par une virgule non suivie d'un chiffre) ; nombres affichés selon
    la langue (`12,5 mm`, `(x ; y)`) (R-301).
  - Complétion au curseur, sans confusion d'unités ; Entrée et Tab ne sont plus volés
    (R-302) ; panneau Propriétés avec le champ de valeur (complétion, `fx`, « Créer un
    paramètre », rayon négatif refusé), saisie gardée en rouge au lieu d'être perdue
    (R-303, R-315).
  - « Valider » désactivé tant qu'un champ ou l'aperçu est en erreur ; l'erreur d'aperçu
    s'efface à la modification (R-304). Un dialogue modifié n'est plus remplacé sans
    question ; un clic dehors ne le ferme plus ; les raccourcis à une touche (et Maj+E,
    Alt+F) n'agissent plus pendant un dialogue ou une saisie (R-305, R-306) ; champ actif
    et brouillon oubliés à la fermeture (R-307).
  - Formulaires générés sans JSON ni anglais : valeurs de liste traduites, listes de
    nombres « 0 ; 20 », descriptions anglaises masquées, section technique « Développeur »
    derrière une préférence (R-308).
  - Valider une modification sans changement n'écrit rien (R-311).
  - Table des paramètres vérifiée à la frappe (définition circulaire, unité) ; nombre nu
    pris dans l'unité ; erreurs oubliées quand le document change ; tampons propres à
    chaque vue ; liste d'unités (R-312, R-313). Angle refusé dans une longueur,
    avertissement au-delà de 10 m, distance négative → « Sens » inversé (R-314).
  - Renommer avec un nom déjà pris : refusé dans le champ, saisie gardée (R-316).
  - Perçage : « Points libres sur la face » / « Points d'esquisse », points numérotés
    depuis 1, profondeur par défaut 2 × D (R-317, partiel).
  - Extrusion d'une esquisse posée sur une face : « Ajouter » au corps porteur par défaut ;
    section « Plan d'esquisse » masquée quand l'esquisse a un support (R-318, R-322).
  - Répétition et symétrie reprennent la fonction sélectionnée ; « Fonctions à
    symétriser » ; seconde direction « Aucune » (R-319, partiel).
  - Résultat de « Vérifier » en clair, effacé quand un paramètre change (R-320, partiel).
- **Intégrité de l'interface (revue doc 19, lot 0a)** :
  - « Enlèvement » ouvre bien un enlèvement (titre « Enlèvement », `operation = cut`,
    cible = corps de la face d'esquisse) et non une extrusion « Nouveau corps » : chaque
    action de la barre a son propre identifiant (R-001).
  - Quitter, la croix de la fenêtre, Ouvrir et les fichiers récents demandent
    « Enregistrer / Ne pas enregistrer / Annuler » quand le document est modifié (R-002).
  - Après un clic dans la frise d'historique : bandeau « État antérieur — Revenir au
    présent », et une modification faite depuis cet état est confirmée avant de perdre
    les étapes suivantes (R-003).
  - Dialogues dédiés : la valeur affichée par une liste est celle écrite (axe de
    révolution, taille de perçage, méthode…) ; la taille est conservée au passage en
    Taraudé ; le plan d'esquisse vide affiche « — plan de l'esquisse — », le sens d'une
    extrusion non choisi « Automatique » (R-006).
  - Saisie dynamique : Entrée est refusée tant qu'un champ tapé est invalide, avec la
    raison sous le champ (R-009).
  - « Esquisse 2D » et les outils de tracé sans esquisse ciblée lancent une nouvelle
    esquisse (choix du support) au lieu de dessiner dans la première esquisse du
    document (R-013).
  - La barre de contraintes ne propose plus une contrainte redondante, contradictoire
    ou qui réduit une courbe à un point (essai à blanc, R-015).
  - Choix du support d'une esquisse : la face visible l'emporte sur le bord d'un plan
    de référence situé derrière la pièce (R-016).
- La frise de l'historique ne passe plus sous la zone d'état de la barre du bas.
- Tests de capture : un serveur Xvfb privé par capture (`-displayfd`), plus d'échec
  quand les tests tournent en parallèle.
- **Intégrité du modèle (revue doc 19, lot 0, cœur)** — plus de géométrie fausse annoncée
  comme valide :
  - contours d'esquisse qui se croisent ou se chevauchent refusés avec un message
    (le volume était compté deux fois) (R-004) ;
  - renommer une fonction réécrit, dans la même étape d'annulation, les références à ses
    faces et arêtes (`Extrude1/end` → `Plaque/end`) ; une référence perdue dont un seul
    candidat est exactement à sa place (0 mm, même direction) est reprise sans
    réparation manuelle (R-005) ;
  - congés ou chanfreins séparés qui se recouvrent sur une face (« lentille ») refusés
    par le noyau ; rayon négatif en erreur (R-007) ;
  - un enlèvement sans sens explicite part vers la matière (esquisse sur une face) ; un
    enlèvement ou un perçage qui ne retire rien est une erreur « sans effet » (R-008) ;
  - un nombre sans unité dans un angle de fonction (révolution, dépouille, chanfrein,
    répétition…) est lu en degrés, comme pour les cotes d'esquisse (R-010) ;
  - le repère d'une esquisse sur face ne pivote plus de 90° quand un paramètre incline
    la face (axe x reprojeté depuis la normale mémorisée) (R-014).
  - `gustave-core` : une cote d'angle sans unité (nombre, expression `90/2`, paramètre
    sans unité) est en degrés, y compris par `sketch.set_dimension` (R-010) ; les cotes
    d'angle et d'inclinaison créées désormais sont orientées (même valeur ⇒ même forme,
    quel que soit l'historique des saisies) et un angle entre deux droites est borné à
    ]0, 180[ ° avec un message (R-011) ; les noms réservés du langage d'expression
    (`pi`, `mm`, `in`, `deg`, `sin`…) sont refusés et un renommage dont une réécriture
    échoue est annulé (R-012) ; horizontale + verticale sur une même ligne (et les
    contraintes qui réduisent une ligne à un point) refusées avec un message (R-015).

### Revue doc 19, lot 1a (esquisse : cotes et contraintes)

- **Outil Cote : toutes les paires se cotent par des clics naturels** (R-101). En mode
  Cote, les entités passent avant les cotes et les symboles, avec une tolérance de 10 px ;
  la ligne d'une cote Ø/R qui traverse le centre n'est plus pointable ; un simple clic sur
  une cote ne l'ouvre plus (double-clic seulement) ; la cote n'est posée qu'une fois son
  fantôme affiché et le curseur éloigné du dernier choix ; l'entité survolée est marquée en
  couleur de sélection ; aide par étape (0, 1 point, 1 entité, 2 entités) ; entrer dans
  l'outil (D ou « Coter ») reprend la sélection. Interface d'une cible « externe »
  (origine, axes, arêtes de la pièce, autre esquisse : `ExternalTarget`,
  `DimTool::pick_external`) prête pour la projection du lot 1b.
- **Types de cote** (R-110, R-117) : barre « Type de cote » pendant le placement (selon le
  curseur, alignée, horizontale, verticale, angle, rayon, diamètre, bord le plus proche ou
  le plus éloigné) ; inclinaison d'une ligne, angle d'ouverture d'un arc (curseur dans son
  secteur), rayon ou diamètre au choix ; secteur de l'angle de deux lignes selon le
  curseur ; distances bord à bord min/max d'un cercle ou d'un arc vers un point, une ligne
  ou un autre cercle (`Constraint::EdgeDistance`, `min_distance` / `max_distance`) ; une
  ligne et sa propre extrémité donnent la longueur de la ligne.
- **Cote de référence** (R-116) : case « Cote de référence » dans l'éditeur de valeur, menu
  du clic droit sur une cote (modifier, passer en référence / pilotante, supprimer) ; une
  bascule est une étape d'annulation ; Entrée sans changement referme l'éditeur ; refus
  traduit.
- **Contraintes affichées** (R-104) : symboles des contraintes géométriques sur le canevas
  (H, V, //, ⊥, =, tangente, coïncidence, sur courbe, milieu, symétrie, fixe), pointables
  et sélectionnables comme les cotes, Suppr les retire ; bouton « Symboles des
  contraintes » pour les masquer ; liste des contraintes de l'entité sélectionnée, avec
  « Retirer », dans Propriétés.
- **Sur-contrainte** (R-105) : l'objet esquisse publie `redundant` et `conflicting` ; les
  contraintes et cotes en trop sont surlignées et listées dans Propriétés ; « Terminer
  l'esquisse » avertit quand l'esquisse reste sur-contrainte.
- **Bouton « Contrainte »** (R-106) : plus de formulaire JSON ; menu des dix contraintes
  pour la sélection 2D, celles qui ne s'appliquent pas grisées avec la sélection attendue ;
  sans sélection, un message explique quoi sélectionner.
- **Rendu des cotes** (R-118) : attaches en pointillés jusqu'au sommet virtuel d'un angle
  entre lignes disjointes, arc d'angle dans le secteur du texte ; les cotes tapées au tracé
  sont placées contre la forme.
- **Suppression** (R-121) : les contraintes et cotes sélectionnées avec des entités d'une
  esquisse utilisée partent avec elles (`design.remove` accepte `constraints`).

## [1.0.0-rc.1] — 2026-10-23

> Version candidate **interne**, jamais publiée ni étiquetée dans un dépôt public ;
> son contenu fait partie de la 0.1.0-alpha.1.

Première version candidate de **Poncelet V1** : pièces paramétriques et assemblages
simples, conformément à la liste « MVP » de Poncelet (`docs/04-APPLICATIONS.md` du dépôt
méta). Les notes de version, avec les limites connues, figurent sous la liste des ajouts.

### Ajouté

- **Esquisses** : esquisses 2D contraintes (solveur de `gustave-sketch`), diagnostic des
  degrés de liberté en couleurs (sous-contrainte, complète, sur-contrainte) dans la vue 2D
  et dans le panneau de propriétés, **suggestions de contraintes manquantes** (points
  presque confondus, lignes presque horizontales ou verticales, ancrage, longueurs,
  diamètres et rayons, positions) avec boutons « Ajouter » et « Tout ajouter » (une étape
  d'annulation) ; sortie `suggestions` de `sketch.status`. Tracé à la souris (point,
  polyligne, rectangle, cercle, arc) avec accrochage, inférence et aperçu fantôme.
- **Fonctions** : extrusion (borne, symétrique, à travers tout, jusqu'à, jusqu'à la
  suivante, dépouille ; nouveau corps, jonction, enlèvement de matière, intersection),
  révolution, congés et chanfreins sur arêtes nommées, coque (y compris faces trouées),
  assistant de perçage ISO (simple, lamé, fraisé, taraudé, toutes familles de filetage),
  répétitions linéaires et circulaires, symétrie, plans / axes / points de construction,
  esquisse sur plan de construction ou face plane.
- **Filetages** (doc 16) : métrique ISO pas gros et fin, UNC / UNF / UNEF, G (ISO 228),
  R / Rc / Rp (ISO 7) et NPT, alias JIS / GB ; cosmétiques ou modélisés (hélice exacte,
  multi-filets, pas à gauche), cône 1:16 créé à la demande, plan de jauge, contrôles
  d'appariement mâle / femelle, rapport de conformité des tables (`design.thread.report`).
- **Arbre de construction** : barre de reprise glissable, insertion au milieu de l'arbre,
  suppression avec raccord, réordonnancement par glisser-déposer, désactivation, masquage
  persistant, état « à réparer » explicite avec assistant graphique de reconnexion.
- **Paramètres** : expressions avec unités, table de paramètres (une étape d'annulation
  par modification).
- **Propriétés physiques** : volume, aire, masse, centre de gravité, inerties, boîte
  englobante ; table de matériaux et densité personnalisée ; section « Matériau et
  propriétés physiques » du panneau de propriétés (choix du matériau, valeurs calculées
  par le fil de calcul).
- **Échanges** : export STEP AP214 / AP242, STL binaire et ASCII, OBJ, GLB, 3MF ; import
  STEP et, nouveau, **import de maillages STL, OBJ, 3MF et glTF** (`.glb`, `.gltf`) en
  corps non paramétriques (unités 3MF et glTF converties, `unit` pour STL et OBJ, faces
  planes reconstituées à partir des triangles coplanaires, maillages non fermés refusés
  avec la raison). Lecteurs OBJ / 3MF / glTF dans `kernel-api` (limites de taille, jamais
  de panique sur données malformées).
- **Assemblages simples** (ADR-0018) : insertion de pièces `.gustave` / `.gustaveproj`
  en occurrences, liaisons fixe, pivot, glissière, rotule, plan sur plan et coaxiale,
  solveur déterministe avec degrés de liberté, redondances et conflits, glisser d'une
  occurrence selon ses ddl restants, détection d'interférences, export STEP des
  occurrences.
- **Application de bureau** `poncelet` : vue 3D (wgpu ou OpenGL), dialogues dédiés,
  aperçus « le dernier gagne » calculés hors du fil d'interface (ADR-0017), palette de
  commandes, thèmes clair / sombre / contraste élevé, interface en français et en anglais.
- **Ligne de commande** `poncelet-cli` : toutes les opérations `design.*`, `sketch.*` et
  `core.*`, aperçus à blanc, transactions `core.batch`.
- **Publication Linux** : entrée de menu freedesktop, icônes hicolor, métadonnées
  AppStream et script d'installation utilisateur `packaging/linux/install.sh`
  (installation et désinstallation dans `~/.local`, sans droits administrateur).
- Test de fumée « parcours V1 » (`poncelet-core/tests/v1_parcours.rs`) : esquisse,
  extrusion, perçage taraudé, filetage, congés, coque, exports STEP / STL, réimport,
  assemblage coaxial, interférences, sauvegarde / chargement, exécuté deux fois avec
  comparaison octet par octet des exports.

### Modifié

- Versions des crates `poncelet-core`, `poncelet-cli` et `poncelet-app` : 1.0.0-rc.1
  (renumérotées 0.1.0-alpha.1 pour la première publication).
- Outil « Importer » de la barre d'outils : STEP et maillages.

## Notes de version V1 (1.0.0-rc.1)

### Installer

Voir « Installer / construire » dans le `README.md` : `cargo build --release -p
poncelet-app`, puis `packaging/linux/install.sh`. Linux est la première plateforme
publiée ; les autres systèmes se construisent depuis les sources sans paquet dédié.

### Limites connues

- **Tables de filetage en attente de revue humaine** : chaque ligne a le statut
  `brouillon` (une seule source ou valeurs non recoupées : UNEF, petits pas fins, classes
  3A / 3B, 1/16 et Rp…) ou `recoupé` (au moins deux sources publiques) ; aucune n'est
  encore `revu` contre les normes primaires (voir `crates/poncelet-core/src/threads/
  PROVENANCE.md` et `design.thread.report`). Les avant-trous sont des pratiques d'atelier.
- **Perçages** : les lamages (série DIN 974-1 pour ISO 4762) et les fraisures (ISO 15065)
  de `hole_std.rs` restent à revoir par un humain contre les normes.
- **Noyau polyédrique** : pas de B-rep exact ; surfaces courbes facettées (écart
  ≤ 0,01 mm), STEP exporté à faces planes (un cylindre devient un prisme de facettes),
  booléens fragiles sur les contacts presque dégénérés (un filetage modélisé peut échouer :
  la représentation cosmétique reste disponible), coque refusée aux sommets où plus de
  trois plans se rejoignent, congés facettés à rayon constant.
- **Corps importés** (STEP ou maillages) : non paramétriques, sans arbre ; seuls
  matériau et densité se modifient ; un maillage importé n'a de faces que planes (une
  surface courbe reste une face par facette) ; glTF : primitives triangulaires seulement,
  accesseurs épars non pris en charge, tampons externes d'un `.gltf` lus seulement dans
  le même dossier.
- **Assemblages** : pas de sous-assemblages, de composants flexibles, de motifs ni de vues
  éclatées ; les pièces insérées sont des copies figées (rechargement explicite).
- **Pas de mises en plan** (vues, cotes, nomenclatures) ni de tôlerie, de mécano-soudé, de
  balayage / lissage ou de fonctions surfaciques : prévus après la V1.
- **Esquisses** : les suggestions portent sur les contraintes simples (coïncidence,
  horizontale / verticale, ancrage, cotes) ; pas encore de suggestions de tangence, de
  parallélisme ni d'égalité, ni d'outil graphique de cotation à la souris (les contraintes
  se posent par les suggestions, l'outil « Contrainte » ou la palette).
- Une fonction désactivée qui est la cible d'une autre la bloque ; réordonner ne raccorde
  pas les chaînes de corps ; renommer une fonction renomme ses faces.
- **Application** : un perçage n'affiche pas son repère en 3D ; pas d'association des
  fichiers `.gustave` dans le gestionnaire de fichiers (type MIME commun à la suite à
  définir) ; pas encore de paquet Flatpak, AppImage, Windows ni macOS.
- Les fichiers `.gustave` portent des identifiants d'objets horodatés : deux sauvegardes
  d'un même modèle diffèrent octet par octet, alors que la géométrie recalculée et les
  exports sont identiques (hors horodatage de l'en-tête STEP).

[Non publié]: https://github.com/gustave-cao/poncelet/compare/v0.1.0-alpha.1...HEAD
[0.1.0-alpha.1]: https://github.com/gustave-cao/poncelet/releases/tag/v0.1.0-alpha.1
