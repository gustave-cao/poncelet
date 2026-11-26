# Provenance des tables de filetages de `poncelet-core`

> Licence de ce document : CC-BY-4.0. Statut : **tables compilées avec l'aide d'un agent IA**
> (`ai_assisted = true` sur chaque table), **relues en partie par un humain** le
> 2026-11-26 : 74 lignes sur 251 au statut `revu`, les 177 autres restent `recoupé`
> (section « Relecture humaine du 2026-11-26 » en fin de document).
>
> **Vérification du 2026-11-18** : une vérification ligne à ligne a été **pré-remplie par
> une IA** (Claude), à partir de sources web et d'un recalcul des formules des normes. Ses
> corrections sourcées sont reportées ci-dessous (section « Vérification IA sourcée du
> 2026-11-18 ») ; la fiche de vérification (`resultats-verification-2026-11-18`) reste
> hors dépôt. Le 2026-11-26, le mainteneur en a validé les résultats : les lignes de la
> fiche sont passées au statut `revu`.

## Règles suivies (doc 05 §3, doc 16 §6)

- Les dimensions normalisées sont des **faits**. Nous ne reproduisons ni le texte, ni la mise
  en page des tableaux, ni les figures des normes ISO, ASME, JIS ou GB (documents payants),
  ni la présentation d'un catalogue.
- **Ce qui se déduit du profil de base est calculé, jamais saisi** :
  - diamètres sur flancs et intérieurs (ISO 68-1, Whitworth 55°, NPT 60°) ;
  - diamètres des tailles numérotées UN, `d = 0,060 + 0,013·N` pouce ;
  - limites Unified (formules d'ASME B1.1) ;
  - tolérances d'ISO 7 (tours × pas) ;
  - `E0`, `E1`, `L2`, `L3` du NPT ;
  - longueurs utiles.
- Seuls sont saisis :
  - les couples (taille, pas) ;
  - les cellules de tolérance d'ISO 965-1 en µm, à l'arrondi de série non reproductible ;
  - les tolérances G par groupe de pas ;
  - les longueurs de jauge et les tours d'ISO 7 ;
  - `L1` du NPT ;
  - les forets usuels.
- Chaque valeur saisie est **recoupée entre au moins deux sources publiques**. Une ligne qui
  n'a qu'une source a le statut **brouillon** et le dit dans son champ `note`.
- Les statuts sont `brouillon`, `recoupé`, `revu` et `validé physiquement`. Sont `revu`
  les lignes de la fiche validée le 2026-11-26 (`REVIEWED_ROWS` dans `family.rs`) ; les
  autres attendent leur relecture. Le statut d'une table est le plus faible de ses lignes
  (vérifié par les tests).
- Toute modification d'une valeur incrémente la `revision` de la table.
- Les avant-trous sont une **pratique d'atelier**, pas une valeur normalisée. Chaque ligne
  dit d'où vient son foret (`tap_drill_practice`).

Date de consultation des sources de la révision 1 : **2026-10-22**. Sources ajoutées par la
vérification IA sourcée : **2026-11-18** (`CONSULTED_VERIFICATION` dans `family.rs`).

## Sources

| Id | Source | URL |
|---|---|---|
| `wiki-iso` | Wikipedia (en), ISO metric screw thread | <https://en.wikipedia.org/wiki/ISO_metric_screw_thread> |
| `feu-965` | fasteners.eu, ISO 965-2 | <https://www.fasteners.eu/tech-info/ISO/965-2/> |
| `ee-metric` | Engineers Edge, filetages métriques (ASME B1.13M) | <https://www.engineersedge.com/hardware/metric-external-thread-sizes1.htm> |
| `ames-metric` | AMES, filetages métriques | <https://www.amesweb.info/Screws/External-Metric-Thread-Dimensions-Chart.aspx> |
| `etb-metric` | Engineering ToolBox, filetages métriques | <https://www.engineeringtoolbox.com/metric-threads-d_777.html> |
| `gn` | gewinde-normen.de | <https://www.gewinde-normen.de/en/index.html> |
| `wiki-uts` | Wikipedia (en), Unified Thread Standard | <https://en.wikipedia.org/wiki/Unified_Thread_Standard> |
| `af-2a` | American Fastener, classe 2A (PDF) | <https://www.americanfastener.com/wp-content/uploads/2020/03/CAP-SCREWS-Screws-Bolts-Class-2A.pdf> |
| `af-2b` | American Fastener, classe 2B (PDF) | <https://www.americanfastener.com/wp-content/uploads/2020/06/NUTS-INTERNAL-THREADS-%E2%80%93-CLASS-2B-AMERICAN-FASTENER.pdf> |
| `ee-un` | Engineers Edge, screw threads chart | <https://www.engineersedge.com/screw_threads_chart.htm> |
| `md-un` | Machining Doctor, filetages unifiés | <https://www.machiningdoctor.com/charts/unified-inch-threads-charts/> |
| `ames-g` | AMES, BSPP / ISO 228-1 | <https://amesweb.info/Screws/bspp-thread-chart-calculator.aspx> |
| `md-g` | Machining Doctor, BSPP (G) | <https://www.machiningdoctor.com/threadinfo-bspp/?tid=4704> |
| `wiki-bsp` | Wikipedia (en), British standard pipe thread | <https://en.wikipedia.org/wiki/British_standard_pipe_thread> |
| `etb-g` | Engineering ToolBox, ISO 228 | <https://www.engineeringtoolbox.com/iso-228-pipe-threads-d_2037.html> |
| `ames-r` | AMES, BSPT / ISO 7-1 | <https://amesweb.info/Screws/bspt-thread-chart-calculator.aspx> |
| `md-r` | Machining Doctor, BSPT (R / Rc) | <https://www.machiningdoctor.com/threadinfo-bspt?tid=4504> |
| `wiki-npt` | Wikipedia (en), National pipe thread | <https://en.wikipedia.org/wiki/National_pipe_thread> |
| `ames-npt` | AMES, NPT | <https://amesweb.info/Screws/NPT-Thread-Chart.aspx> |
| `etb-npt` | Engineering ToolBox, NPT | <https://www.engineeringtoolbox.com/npt-national-pipe-taper-threads-d_750.html> |
| `md-npt` | Machining Doctor, NPT | <https://www.machiningdoctor.com/threadinfo-npt?tid=4004> |
| `ames-un` (2026-11-18) | AMES, tailles UNC / UNF / UNEF / UN | <https://amesweb.info/Screws/Tables/Thread-Pitch-Chart-UNC-UNF-UNEF-UN.aspx> |
| `mh-un` (2026-11-18) | Machinery's Handbook (visionneuse en ligne), limites Unified, p. 541, 546, 557 | <https://online.flippingbook.com/view/954046886/546> |
| `iso7-1` (2026-11-18) | ISO 7-1:1994, extrait public de la norme | <https://cdn.standards.iteh.ai/samples/20819/7860e4c71b9647f68baf76cd62d6e320/ISO-7-1-1994.pdf> |
| `ee-npt` (2026-11-18) | Engineers Edge, taper pipe threads (NPT) | <https://engineersedge.com/hardware/taper-pipe-threads.htm> |

La liste qui fait foi, avec les URL complètes, est `SOURCES` dans `family.rs`. Les tests
vérifient que chaque source citée par une ligne y figure.

Les pages Machining Doctor ont été consultées une à une : une page par taille, 8 s
d'intervalle. Il n'y a pas eu d'extraction en masse.

## Tables

### `iso_metric.rs` — métrique ISO, pas gros et fins, 6H / 6g

**Statut : recoupé.**

Ce qui est saisi :

- couples (d, P) : ISO 261, de M1 à M64 en pas gros et pour les pas fins usuels. Sources :
  `wiki-iso`, `gn`, `etb-metric` ;
- cellules d'ISO 965-1 en µm :
  - par pas : `es` de la position g, `Td(6)` et `TD1(6)` ;
  - par pas et gamme de diamètres : `Td2(6)` et `TD2(6)`.

  Elles sont recoupées entre `feu-965`, `ee-metric` (ASME B1.13M, mêmes valeurs pour
  6g / 6H) et `ames-metric`. Chaque cellule porte ses sources dans le code.

Ce qui est calculé : `d max = d + es`, `d2 max = d2 + es`, `D1 min = D1`,
`D2 max = D2 + TD2`, etc., arrondis à 0,001 mm.

Lignes sans limites (données de base seulement) :

- M1 à M1.4 : ISO 965 ne leur donne pas de classe 6H / 6g, mais 5H / 6h ;
- les petits pas fins (`FINE_BASIC`) : aucune cellule 6H / 6g n'a pu être recoupée.

Écart relevé :

- fasteners.eu imprime 18,944 pour `d2 max` de M20×1,5-6g. Le calcul (`d2 − 0,032`) et
  Engineers Edge donnent 18,994 : coquille de la source, valeur retenue 18,994.

Avant-trous : `d − P` (règle d'ISO 2306, environ 77 % de filet), sauf M8 = 6,8 et
M12 = 10,2, valeurs d'atelier usuelles (`etb-metric`).

### `unified.rs` — UNC / UNF / UNEF, classes 2A / 2B / 3A / 3B

**Statut : brouillon** pour la table (UNEF, #12, UNC de 2 à 4 pouces). Les autres lignes
UNC / UNF sont recoupées.

Ce qui est saisi : taille et nombre de filets au pouce (`wiki-uts`, `gn`).

Les limites sont **calculées** par les formules publiques d'ASME B1.1, avec une longueur
d'engagement `LE = D` en UNC / UNF et `LE = min(D ; 9P)` en UNEF (révision 2 de la table
UNEF, 2026-11-18). Le détail est en tête de `unified.rs`. Elles reproduisent au
0,0001 pouce près les tables publiées par American Fastener (2A, 2B) et Engineers Edge
(UNC / UNF), et Machinery's Handbook (UNEF).

Douze cellules (`OVERRIDES`) suivent les tables publiées contre la formule, parce que deux
sources concordent (arrondis historiques) :

- 5/8-11 2A : écart 0,0016 au lieu de 0,0017, et les quatre limites qui en dépendent ;
- 1-1/8-7 2A : `d2 min` ;
- `D1 max` de #10-24, 5/8-18 et 7/8-14 en 2B ;
- `D1 min` et `D1 max` de 1-3/4-5 en 2B ;
- `D2 max` de 1/4-20 en 2B.

Lignes UNC / UNF :

- les limites 2A / 2B sont confirmées par American Fastener **et** Engineers Edge, deux
  éditeurs indépendants (statut recoupé) ;
- exceptions : #12-24 UNC, #12-28 UNF et les UNC de 2 à 4 pouces ne figurent que dans les
  deux tables d'American Fastener. Un seul éditeur : statut **brouillon**, note sur la
  ligne ;
- les classes 3A / 3B suivent les mêmes formules (facteurs 0,75 et 0,975). Elles ne sont
  vérifiées contre une valeur publiée que pour 1/4-20.

Lignes UNEF : aucune table publique accessible ne donnait, en révision 1, les limites de
la série complète. Elles sont calculées mais **non recoupées** (statut brouillon, note sur
chaque ligne). La vérification du 2026-11-18 a corrigé la règle de longueur d'engagement
(voir plus bas) ; les limites de 1/4-32, 1/2-28 et 1-20 sont identiques à Machinery's
Handbook (`mh-un`), un seul éditeur : elles restent en brouillon.

Machining Doctor (`threadinfo?tid=…`, 82 pages) a été consulté comme troisième source. Il
n'a **pas** été retenu comme confirmation :

- sur environ la moitié des 432 cellules comparées, ses valeurs s'écartent de 0,0002 à
  0,0005 pouce des formules d'ASME B1.1 et des deux autres sources : écart 2A différent,
  et `D1 max` 2B des tailles numérotées plus grand ;
- certaines pages sont mal étiquetées : la page « 9/16-12 » donne les valeurs de
  7/16-20, la page « 3/4-10 » celles de 9/16-18.

Seule la cellule `D2 max` 1/4-20 2B y est citée, parce qu'elle concorde avec American
Fastener.

Avant-trous : forets usuels de Wikipedia (environ 75 % de filet), jusqu'à 1 pouce. Les
cas suivants prennent le milieu de la zone `D1` de la classe 2B, arrondi à 0,1 mm :

- les cinq forets qui tombent **sous** `D1 min` 2B (9/16-18 UNF, 5/8-18 UNF, 7/8-14 UNF,
  9/16-24 UNEF et 5/8-24 UNEF) ;
- les tailles sans foret usuel.

### `pipe.rs` — G (ISO 228-1), classes A / B

**Statut : recoupé.**

Ce qui est saisi :

- diamètre extérieur et filets au pouce (`wiki-bsp`, `etb-g`, `ames-g`) ;
- tolérances `TD2`, `TD1` et `Td` par groupe de pas : AMES et Machining Doctor
  (tid 4700 à 4723).

Les tailles 2¼ à 6 n'avaient qu'une source au départ ; elles sont désormais confirmées par
Machining Doctor (`TD2` 0,217, `TD1` 0,640, `Td` 0,434).

Ce qui est calculé : classe A `Td2 = TD2`, classe B `Td2 = 2·TD2`.

Avant-trous : `D − 0,8 × 2h`, arrondi à 0,1 mm (règle de Wikipedia, recalculée).

### `pipe.rs` — R / Rc / Rp (ISO 7-1)

**Statut : recoupé** (révision 2, 2026-11-18). En révision 1, 1/16 et les Rp étaient en
brouillon ; ils sont recoupés avec l'extrait public d'ISO 7-1 (`iso7-1`), voir la section
« Vérification IA sourcée du 2026-11-18 ».

Ce qui est saisi :

- longueur de jauge : AMES et Wikipedia ;
- tolérance en tours (mâle ±1 ou ±1½, plan de jauge femelle ±1¼ ou ±1½) et surlongueur
  de montage en tours : AMES et Machining Doctor (tid 4501 à 4516) pour 1/8 à 6.

Machining Doctor donne aussi la longueur utile minimale. Elle concorde avec notre calcul
`Lg − T1 + F` pour toutes les tailles de 1/8 à 6.

Valeurs non recoupées :

- **1/16** : la page Machining Doctor du mâle manque (le tid attendu renvoie la page
  « 4" »). Ses tolérances viennent d'AMES seul. La page femelle (tid 4515) confirme
  seulement la longueur de jauge (4,0) et `T2` = 1¼ tour ;
- **Rp** : la tolérance ± sur le diamètre sur flancs vient d'AMES seul. Valeurs : 0,071,
  0,104, 0,142, 0,180 et 0,216 ;
- longueur utile minimale du **taraudage** Rc : Machining Doctor donne 4,5 mm pour 1/16
  et 1/8. Nous ne savons pas la recalculer, elle n'est pas utilisée.

Avant-trous :

- R (mâle seul) : **aucun foret proposé** depuis la révision 2 ; `design.thread.sizes`
  omet `tap_drill_mm` pour cette famille (la valeur interne ne sert qu'aux contrôles) ;
- Rp : `D − 0,8 × 2h` ;
- Rc : `D − 0,95 × 2h`, foret droit, le taraud conique fait le reste. Machining Doctor
  propose des forets plus petits (6,4 pour 1/16, 8,4 pour 1/8, contre 6,6 et 8,6 ici) :
  c'est une autre pratique, la nôtre est documentée sur chaque ligne ;
- `drill_practice = taper_ream` (perçage taraudé) alèse le cône 1:16 au lieu d'un foret
  droit.

### `npt.rs` — NPT (ASME B1.20.1)

**Statut : recoupé.**

Ce qui est saisi : diamètre extérieur du tube, filets au pouce et `L1`. Sources :
`wiki-npt`, `ames-npt`, `etb-npt`. Machining Doctor confirme `L1`, `E0` et `E1` pour 1/16
à 6, 12, 14, 18, 20 et 24. Les pages de 8, 10 et 16 n'ont pas été obtenues.

Ce qui est calculé : `E0`, `E1`, `L2`, `L3` (formules de B1.20.1). Ils sont vérifiés
contre les valeurs publiées pour 1/2, 1 et 24.

Diamètres : `major_mm` d'une ligne NPT est le **diamètre extérieur du tube** ; le diamètre
majeur au plan de jauge (`E1 + 0,8 p`) est `TaperSpec::gauge_major_mm`, exposé par
`design.thread.sizes` dans `gauge_major_mm`.

Avant-trous : forets de Wikipedia et d'Engineering ToolBox. Pour 1/16 et au-delà de 6,
qui n'ont pas de foret recoupé : diamètre intérieur au plan de jauge, arrondi par défaut
à 0,1 mm.

### Alias JIS / GB

Les désignations JIS et GB sont des **alias** des mêmes lignes, sans valeur propre :

| Alias | Ligne |
|---|---|
| JIS B 0205, GB/T 193 / 196 | métrique |
| JIS B 0202 (`PF`), GB/T 7307 | G |
| JIS B 0203 (`PT` pour R ou Rc, `PS` pour Rp), GB/T 7306.1 / 7306.2 | R / Rc / Rp |
| GB/T 12716 | NPT |

Les désignations `PT 1/2`, `PF 1/4` et `PS 3/8` sont lues. `PT` désigne le mâle R ; un
taraudage conique se désigne Rc (un R sur une face intérieure est refusé, avec Rc ou Rp
proposés).

### Filetages personnalisés (`custom`, ADR-0020)

Ce ne sont **pas** des données de table : diamètre, pas, angle, conicité et profondeur
viennent de l'utilisateur. Aucune source, aucune révision, aucune ligne dans
`design.thread.sizes` ni dans `design.thread.report`. Seuls sont calculés par nos soins :
la profondeur par défaut (`5H/8`, comme ISO 68-1), l'avant-trou (milieu de la zone
indicative `D1` à `D1 + 0,25 P`, arrondi à 0,1 mm) et des zones de diamètres
**indicatives** (`d − 0,2 P` à `d` ; `D1` à `D1 + 0,25 P`), sans valeur normative. Le
contrôle de pièce le rappelle (code `custom`).

## Contrôles automatiques

- `threads/invariants.rs` est exécuté par `cargo test` et par `design.thread.report`.
  Sur **chaque ligne**, il vérifie :
  - `d1 < d2 < d` ;
  - un avant-trou dans la zone du diamètre intérieur de la classe par défaut ;
  - des sources connues, au moins deux pour `recoupé` ;
  - une conicité 1:16 ;
  - des désignations qui se relisent sur la même ligne ;
  - des limites ordonnées qui ne dépassent pas le profil de base.
- `threads/tests.rs` compare des valeurs publiées, citées dans le code, pour chaque
  famille.
- `tests/threads.rs` fait la vérification géométrique du doc 16 §6.3 sur un échantillon
  par famille (M10 extérieur et intérieur, 1/4-20 UNC, G 1/2 A, R 1/2, Rp et Rc 1/2,
  1/2-14 NPT) :
  - sections axiales du solide modélisé : angle de flanc, pas, fond ;
  - mesure trois fils, `E = M − W(1 + 1/sin(α/2)) + (P/2)·cot(α/2)` ;
  - calibres virtuels ENTRE / N'ENTRE PAS sur le diamètre sur flancs mesuré ;
  - écart au plan de jauge en tours.

  Un balayage modélise aussi quatre tailles par famille, en mâle et en femelle.

## Vérification IA sourcée du 2026-11-18

Pré-remplie par une IA (Claude) à partir de sources web et d'un recalcul des formules ;
**pas une relecture humaine**. Rien n'est passé au statut `revu`. Ce qui a été reporté :

### UNEF : longueur d'engagement `LE = 9P` (table UNEF, révision 2)

- **Écart** : en UNEF, la tolérance sur flancs se calcule avec `LE = 9P`, pas `LE = D`
  (constaté dans Machinery's Handbook, `mh-un`, pages 546 et 557). La règle codée est
  `LE = min(D ; 9P)` : elle reproduit toutes les lignes de la fiche, y compris les petites
  tailles (#12-32 à 3/8-32) déjà jugées conformes, où `9P` ≥ `D` (3/8-32 : écart
  ≤ 0,0001" sur `d2 min` et `D2 max`, admis comme arrondi par la fiche).
- La formule a été corrigée, pas les valeurs : de 7/16-28 à 1-11/16-18, les limites
  recalculées retrouvent les valeurs « Corriger » de la fiche à 0,0001" près (exactement
  pour 7/16-28, 1/2-28, 1-20, 1-1/16-18 et 1-11/16-18 ; test
  `unef_limits_use_nine_pitches_of_engagement`). `D1` ne dépend pas de `LE` : inchangé.
- **UNC / UNF** gardent `LE = D`. ASME B1.1 lui-même n'a pas pu être consulté (norme
  payante) ; ce choix repose sur les tables UNC / UNF d'American Fastener et d'Engineers
  Edge, reproduites avec `LE = D` (lignes recoupées, jugées conformes par la fiche, y
  compris 1-12 UNF où `9P < D`). À confirmer sur la norme lors de la relecture humaine.
- Taille et pas des lignes UNEF : confirmés par AMES (`ames-un`).
- **9/16-24 UNEF** : la fiche relève que le statut « recoupé » côté limites (ligne
  confirmée par Engineers Edge, `ee-un`, en révision 1) contredit Machinery's Handbook.
  La source qui l'avait confirmée est Engineers Edge, dont les valeurs suivaient `LE = D`
  (`D2 max` 0,5408, `d2 min` 0,5300). Avec `LE = 9P`, nos limites (`D2 max` 0,5405,
  `d2 min` 0,5302) ne concordent plus avec Engineers Edge : `ee-un` est retiré des sources
  de la ligne, qui reste en brouillon. À trancher sur ASME B1.1.
- #12-24 UNC, #12-28 UNF et UNC de 2 à 4" : conformes au recalcul et à American
  Fastener ; toujours une seule table publiée, la fiche ne cite pas de seconde source de
  limites : **restent en brouillon**.

### ISO 7-1 : R / Rc / Rp (table ISO 7, révision 2)

Source : extrait public d'ISO 7-1:1994 (`iso7-1`).

- **R 1/16** : longueur de jauge 4,0 et ±0,9 (1 tour) confirmés ; **Rc 1/16** : plan de
  jauge femelle ±1,1 (1¼ tour) confirmé. Avec AMES, deux sources : **recoupé**.
- **Rp**, toutes les tailles de 1/16 à 6 : `d`, `D2` de base et tolérance ± sur flancs
  (0,071 ; 0,104 ; 0,142 ; 0,180 ; 0,216) confirmés. Avec AMES : **recoupé**.
- **R 1/2, R 1** : 8,2 ±1,8 et 10,4 ±2,3, filet utile 13,2 et 16,8 confirmés.
- **Foret sur un R** : sans objet sur un filetage mâle. Retiré de ce que l'on propose
  (`design.thread.sizes`) ; le modèle garde un champ interne pour ses contrôles.
- **Rc, plan de jauge ±1¼ tour** : la fiche signalait « Rc 1/2 : ±1,8 au lieu de ±2,3 ».
  La table avait déjà la bonne valeur (`internal_gauge_tolerance_mm` : 2,3 pour Rc 1/2,
  2,9 pour Rc 1 ; ±1¼ tour jusqu'à 2, ±1½ de 2½ à 6, vérifié pour toutes les tailles par
  `iso7_female_gauge_plane_tolerance_and_male_without_drill`) ; l'export qui a servi à la
  fiche montrait la colonne du mâle. En revanche, le contrôle de face d'un taraudage
  conique (`check::accepted_diameters`) prenait la tolérance du mâle : corrigé, il prend
  celle du plan de jauge femelle.

### NPT : libellé du diamètre au plan de jauge

Source : Engineers Edge, taper pipe threads (`ee-npt`). `E1`, `L1`, `L2` et la tolérance
±1 tour de 1/2 et 1 sont confirmés. **Écart de libellé** : la colonne « d au plan de
jauge » de la fiche portait 21,336 (1/2) et 33,401 (1), le Ø extérieur du tube, alors que
le Ø majeur au plan de jauge vaut `E1 + 0,8P` ≈ 21,22 et 33,23. Le code utilisait déjà la
bonne valeur pour la géométrie et les contrôles (`TaperSpec::gauge_major_mm`) ; la
colonne venait de `major_mm`, documenté à tort comme « au plan de jauge ». Corrigé : la
documentation de `major_mm` dit « Ø extérieur du tube » pour NPT et `design.thread.sizes`
donne en plus `gauge_major_mm`. Aucune valeur de table ne change (révision NPT inchangée).

## Relecture humaine du 2026-11-26

Le mainteneur a validé les résultats de la fiche de vérification du 2026-11-18 (y compris
les écarts déjà reportés ci-dessus). Ce registre tient lieu du `REVIEW.md` prévu par le
doc 16 §6.4. Base de la relecture : les sources citées par la fiche (extraits publics
d'ISO 7-1:1994, ISO 4762, Machinery's Handbook, American Fastener, AMES…) et le recalcul
des formules ; ASME B1.1, ISO 965-2 et ISO 228-1 n'ont pas été consultés dans leur
édition intégrale.

Les lignes de la fiche passent au statut `revu` (`REVIEWED_ROWS` dans `family.rs`, test
`reviewed_rows_are_those_of_the_verification_sheet`). `ai_assisted` reste `true` : il dit
comment les tables ont été constituées. Aucune valeur ne change ; la révision des tables
touchées est incrémentée.

| Table | Révision | Lignes `revu` | Statut de la table |
|---|---|---|---|
| ISO métrique (gros et fin) | 2 | M3, M6, M8, M10, M12, M20 ; M10×1,25, M12×1,5, M20×1,5 | recoupé |
| UNC / UNF | 2 | #12-24, 2 à 4 UNC (9 lignes), 1/4-20, 1/2-13 ; #12-28, 1/4-28, 3/8-24 UNF | recoupé (plus aucun brouillon) |
| UNEF | 3 | les 25 lignes | **revu** |
| G | 2 | 1/4, 1/2, 1 | recoupé |
| ISO 7 (R / Rc / Rp) | 3 | R 1/16, 1/2, 1 ; Rc 1/16, 1/2 ; les 15 Rp | recoupé |
| NPT | 2 | 1/2-14, 1-11,5 | recoupé |

**Restent en attente** (statut `recoupé`, aucune ligne en brouillon) : les 177 lignes
recoupées que la fiche n'échantillonnait pas — métrique gros (28) et fin (39), UNC (21),
UNF (21), G (21), R (12), Rc (13), NPT (22). La fiche validait la méthode (cellules
saisies + calcul) sur un échantillon par famille ; elle ne relisait pas ces lignes.

Points tranchés par la validation : `LE = min(D ; 9P)` en UNEF (9/16-24 compris, qui ne
s'appuie plus sur Engineers Edge) ; #12 et UNC de 2 à 4", une seule table publiée mais
conformes au recalcul. Toujours à confirmer sur ASME B1.1 intégrale : `LE = D` en UNC /
UNF.
