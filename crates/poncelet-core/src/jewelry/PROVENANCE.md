# Provenance des données de bijouterie de `poncelet-core`

> Licence de ce document : CC-BY-4.0. Statut : **données compilées avec l'aide d'un agent
> IA, revue humaine à faire**. Consultation des sources : **2026-11-18**.

## Règles suivies (doc 05 §3)

- Les proportions de taille, les densités, les indices de réfraction, les facteurs de poids
  et les tailles calibrées sont des **faits**. Nous ne reproduisons ni le texte, ni la mise
  en page, ni les tableaux d'un site, d'un laboratoire ou d'une norme. Les valeurs ont été
  relevées une à une et reformulées. Aucune page n'a été aspirée en masse.
- **Ce qui se déduit est calculé, jamais saisi** :
  - hauteur de couronne, profondeur de pavillon et profondeur totale d'un brillant, tirées
    de la table et des angles ;
  - angle critique : `asin(1/n)` ;
  - poids d'une autre pierre que le diamant : le facteur « diamant » est multiplié par
    `densité / 3,52` ;
  - poids du modèle : volume × densité, avec 1 ct = 0,2 g ;
  - tailles de bague (`ring.rs`, doc 22 §6), tirées de formules recoupées ; le Japon reste **brouillon** (pas de règle officielle).
- Chaque valeur saisie a été **recoupée sur au moins deux sources**. Une valeur qui n'en a
  qu'une porte la mention **brouillon** ci-dessous.
- Les statuts possibles sont `brouillon`, `recoupé`, `revu` et `validé physiquement`. Aucune
  valeur n'est encore `revu`.

## Sources

| Id | Source |
|---|---|
| `wiki-brilliant` | Wikipedia (en), *Brilliant (diamond cut)*, *Diamond cut*, *Rose cut* |
| `pricescope-tolk` | PriceScope wiki, *Tolkowsky ideal cut* |
| `gavin` | Brian Gavin Diamonds, *Marcel Tolkowsky's diamond design of 1919* |
| `beyond4cs` | Beyond4Cs, *Ideal proportions* (rond) |
| `igs-cut` | International Gem Society, *Evaluating Diamond Cuts* |
| `gia-anatomy` | GIA, *Diamond Cut Anatomy: Round Brilliant* |
| `whiteflash` | Whiteflash, *Diamond Cut* (tailles fantaisie) ; *Mm to Carat Weight* |
| `bluenile` | Blue Nile, *Ideal diamond proportions* ; Petra Gems, *Depth and table* |
| `esslinger` | Esslinger, *Diamond Weight Estimation Chart* |
| `goodcalc` | GoodCalculators, *Diamond Weight Calculator* ; Omni Calculator, *Diamond weight* |
| `igs-weight` | International Gem Society, *How to Estimate Gem Weight in a Jewelry Setting* |
| `igs-sg` | International Gem Society, *Specific Gravity Values of Selected Gems* |
| `igs-ri` | International Gem Society, *Table of Refractive Indices* |
| `juwelo` | Juwelo, *Gemstone Facts & Figures* |
| `gemselect` | GemSelect, *Calibrated Size Charts* |
| `firemountain` | Fire Mountain Gems, *Gemstone Weights Chart* |
| `krikawa` | Krikawa, *Stone Size* (glossaire) |
| `igs-sizes` | International Gem Society, *Standard Gem Sizes Chart* |
| `brilliantearth` | Brilliant Earth, *MM to Carat* |
| `sobling` | Sobling, *Jewelry Metal Weight Conversion* |
| `ganoksin` | Ganoksin Orchid, *Conversion table* ; *Weighing models for casting* |
| `stuller-density` | Stuller, *How to Estimate the Density of a Gold Alloy* |
| `stuller-cad` | Stuller, *Production Standards – Best Practices for CAD/CAM Services* |
| `ganoksin-prong` | Ganoksin, *CAD Modeling Prong Settings* ; *V Prong Setting* |
| `jck` | JCK, *Practical Stone Setting* (griffes, pavé, serti affleurant) |
| `formlabs` | Formlabs, *Jewelry 3D Printing: Basic Design Parameters* |
| `cookson` | Cooksongold, *Top design tips for our precious metal casting service* |
| `materialise` | Materialise, *Design guidelines – Gold* |

Les URL complètes figurent dans le doc 22 §9.

## Tables

### `cut.rs` — proportions par défaut

**Statut : recoupé, sauf mention.**

| Taille | Valeurs | Sources |
|---|---|---|
| Rond brillant | Table 53 %, couronne 34,5°, pavillon 40,75° (Tolkowsky 1919). Ces valeurs donnent une couronne de 16,2 % et un pavillon de 43,1 %. Rondiste de 2,5 % : Tolkowsky supposait une arête vive, et un rondiste moderne « mince à moyen » fait 2,5 à 4,5 %. Étoiles 50 %, demi-facettes inférieures 77 %. | `wiki-brilliant`, `pricescope-tolk`, `gavin`, `beyond4cs`, `gia-anatomy` |
| Ovale, poire, navette, cœur | Profondeur usuelle 58 à 63 %, table 53 à 63 %. Rapports L/l : ovale 1,35 à 1,50, poire 1,50 à 1,75, navette 1,8 à 2,1, cœur environ 1. Nous prenons table 58 %, couronne 34°, pavillon 41°, rondiste 3 %. | `whiteflash`, `bluenile` |
| Coussin | Profondeur 59 à 69 %, table 53 à 67 %. Nous prenons table 60 %, couronne 35°, pavillon 41°. | `whiteflash`, `bluenile` |
| Princesse | Profondeur 64 à 75 %, table 67 à 72 %. Nous prenons table 68 %, couronne 35°, pavillon 45°, ce qui donne une profondeur d'environ 64 %. | `whiteflash`, `bluenile` |
| Radiant | Profondeur 61 à 69 %, coins coupés. Nous prenons table 65 %, pavillon 43°, coins 12 %. | `whiteflash`, `bluenile` |
| Émeraude, asscher | Profondeur 60 à 70 %, table 56 à 69 %, 3 gradins en couronne et 3 en pavillon. Nous prenons pour l'émeraude table 64 %, couronne 12 %, pavillon 50 % et coins 15 % ; pour l'asscher, coins 22 %. | `wiki-brilliant`, `whiteflash` |
| Triangle (trillion), baguette | **brouillon** : une seule source, sans chiffre sûr. | `whiteflash` |
| Cabochon | Dôme de 40 % de la largeur (« moyen » : 33 à 50 %). **brouillon** : une seule source. | site encyclopédique de gemmologie |
| Rose | Rose hollandaise : 24 facettes (6 étoiles et 18 facettes de côté), hauteur de 30 à 50 % du diamètre. Nous prenons 40 %. | `wiki-brilliant`, GIA *Gems & Gemology* (hiver 2020) |
| Briolette | Goutte entièrement facettée, sans table. **brouillon** : aucune proportion publiée. | `wiki-brilliant` |

### `estimate.rs` — facteurs de poids (diamant, mm → ct)

**Statut : recoupé** (`esslinger`, `goodcalc`, `igs-weight`).

- Rond : `((L + l)/2)² × P × 0,0061`.
- Ovale : la même forme, avec 0,0062.
- Émeraude : `L × l × P` multiplié par un facteur qui dépend du rapport L/l : 0,0080 à 1,0 ; 0,0092 à 1,5 ; 0,0100 à 2,0 ; 0,0106 à 2,5.
- Navette : de 0,00565 à 1,5 jusqu'à 0,00595 à 3,0.
- Poire : de 0,00615 à 1,25 jusqu'à 0,00575 à 2,0.
- Facteurs fixes :
  - princesse 0,0083
  - asscher 0,0080
  - coussin 0,00815
  - cœur 0,0059
  - triangle 0,0057
  - baguette 0,00915 (baguette conique : largeur moyenne)
- Radiant : 0,0081 à 1,0 et 0,0084 à 1,5. **brouillon** : une seule source (`goodcalc`).
- Cabochon : `L × l × P × densité × 0,0026` (dôme haut), d'après `igs-weight`. **brouillon**.
- Le facteur est interpolé linéairement entre les rapports L/l. Les corrections d'épaisseur
  de rondiste et de « ventre » (+2 à +18 %) ne sont pas appliquées ; elles sont citées dans
  le doc 22 §4.
- Contrôles :
  - 6,5 mm donne environ 1 ct (`whiteflash`, `brilliantearth`, `igs-sizes`) ;
  - 4,1 mm donne 0,25 ct, 5,15 mm 0,5 ct et 8,1 mm 2 ct (même sources).

### `stones.rs` et `material.rs` — densités (g/cm³) et indices

**Statut : recoupé** (`igs-sg`, `igs-ri`, `juwelo`, Wikipedia), sauf mention. La valeur
retenue est typique, au milieu de la plage publiée.

- diamant 3,52 / 2,418
- corindon 4,00 / 1,77
- émeraude 2,72 / 1,58
- aigue-marine 2,70 / 1,58
- morganite 2,80 / 1,59
- quartz 2,65 / 1,548
- oxyde de zirconium 5,80 / 2,16
- zircon (haut) 4,70 / 1,95
- moissanite 3,22 / 2,65
- spinelle 3,60 / 1,718
- topaze 3,53 / 1,62
- almandin 4,05 / 1,79
- pyrope 3,75 / 1,74
- tsavorite 3,61 / 1,74
- tourmaline 3,06 / 1,63
- péridot 3,34 / 1,67
- tanzanite 3,35 / 1,695
- opale 2,10 / 1,45
- chrysobéryl 3,73 / 1,75

Métaux (`sobling`, `ganoksin`, `stuller-density`) :

- or 24 ct : 19,32
- or 22 ct : 17,75
- or 18 ct : jaune 15,5, gris 14,75, rose 15,15
- or 14 ct : jaune 13,1, gris 12,7
- or 9 ct : 11,1
- argent 925 : 10,4
- platine 950 au ruthénium : 20,7. **brouillon** : valeur calculée par loi des mélanges. Les sources donnent 20,1 à 21,0 selon l'alliage.
- palladium 950 : 11,8. **brouillon**.
- titane : 4,51. **brouillon** (Wikipedia seulement).

### `estimate.rs` — tailles calibrées (mm)

**Statut : recoupé** (`gemselect`, `firemountain`, `krikawa`, `igs-sizes`). Les tailles
citées par une seule source ont été écartées (ovale 4×2, poire 4×2,5…).

- Ronds : 1 à 7 mm par 0,5, puis 8 à 15 par 1.
- Ovales : de 5×3 à 20×15.
- Émeraudes : de 5×3 à 30×22.
- Poires : de 5×3 à 20×15.
- Navettes : de 4×2 à 20×10.
- Carrés : 1,5 à 5 par 0,5, puis 6 à 14.
- Coussins : carrés de 2 à 10, et rectangles.
- Cœurs : 3,5 à 12.
- Triangles : 2 à 16.
- Baguettes (de 2×1 à 7×3,5) et baguettes coniques (4×2×1,5, 5×2,5×1,5) : **brouillon**.

### `setting.rs` — cotes par défaut des sertis

**Statut : brouillon.** Ces cotes sont des pratiques d'atelier, pas des normes. Elles ont
été recoupées quand c'était possible :

- **Griffe** : diamètre de 13 % de la largeur de la pierre, entre 0,6 et 1,3 mm.
  - Repères publiés : 0,6 mm pour une pierre de 0,25 ct, 1,0 à 1,2 mm pour 6 à 8 mm.
  - Minimum de fonte : 0,5 mm.
  - Sources : `ganoksin-prong`, `jck`, `formlabs`, `cookson`, `stuller-cad`.
- **Encoche dans la griffe** : 30 % du diamètre. Les sources donnent 25 à 33 % (`stuller-cad`, `ganoksin-prong`).
- **Griffes en V** aux pointes (`ganoksin-prong`).
- **Hauteur de griffe** : 80 % de la couronne au-dessus du rondiste (`jck`, `stuller-cad`).
- **Nombre de griffes** : 4, ou 6 au-delà de 6 mm environ (1 ct).
- **Galerie** :
  - fil à mi-hauteur du pavillon (`ganoksin-prong`) ;
  - jeu de 0,25 mm avec le pavillon : 0,2 à 0,3 mm pour un diamant ;
  - fil de 0,3 × le diamètre de griffe. Ce choix est le nôtre, pour éviter les contacts tangents dans le noyau.
- **Serti clos** :
  - paroi de 10 % de la largeur, entre 0,45 et 1,0 mm (`stuller-cad`, `cookson`, `formlabs`) ;
  - hauteur au-dessus du rondiste de 10 % de la largeur, entre 0,4 et 0,8 mm.
- **Jeu pierre / métal** : 0,05 mm. **une source** (documentation d'un logiciel de CAO de bijouterie).
- **Trou de lumière** : environ 75 % du diamètre pour un serti grain ou pavé (`jck`, `ganoksin`).
- **Grain** : 0,4 à 0,7 mm. Les sources donnent 0,4 à 0,5 mm, une seule source (`stuller-cad`).
- **Rail** : parois de 0,5 / 0,65 / 0,8 mm selon la taille de la pierre (`stuller-cad`, à vérifier sur la fiche d'origine), recouvrement de 0,15 mm.
- **Tension** : encoche de 0,3 mm. **aucune source chiffrée**.

### `setting.rs` — sertis ouverts (avant sertissage)

**Statut : brouillon.** Consultation : **2026-11-20**. Toutes ces valeurs sont des
défauts modifiables. Repères : **[2+]** recoupé sur au moins deux sources, **[1]** une
seule source, **[EST]** estimation d'ingénieur, aucune source chiffrée trouvée.

| Cote (état ouvert) | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Bout des griffes non coupées | 0,8 mm au-dessus de la table | [EST] (Revere : « laisser les griffes plus longues », sans chiffre ; RhinoArtisan : 1,0 mm au-dessus du rondiste par défaut) | `jck-prong`, `jck-six`, `ra-peghead` |
| Évasement des griffes | 5° vers l'extérieur | [EST] (angle fini de 70 à 80° sur l'horizontale : [1]) | `gia-qa` |
| Encoche (« bearing ») préparée | 22 % du diamètre de la griffe (45 % pour une griffe en V) ; le sertisseur l'approfondit à 33–50 % | [2+] pour 33–50 % fini ; « 25 % au plus » en CAO : [1] | `gia-qa`, `ganoksin-mann`, `jck-prong`, `stuller-std` |
| Hauteur de l'encoche | 25 % de la couronne au-dessus du rondiste | [EST] | — |
| Griffe sertie | coupée à 80 % de la couronne, 30 à 50 % de la couronne couverte | [2+] | `gia-qa`, `ganoksin-mann`, `jck-prong` |
| Clos : hauteur au-dessus du rondiste | 10 % de la largeur, 0,4 à 0,8 mm (inchangé ; tutoriels de CAO : 0,4 à 0,6 mm) | [2+] (faible : tutoriels et forum) | `ra-bezel-tuto`, `jck-square`, `pricescope` |
| Clos : épaisseur | 10 % de la largeur, au moins 0,45 mm, plus la surépaisseur | [2+] | `stuller-std`, `orchid-bezel` |
| Clos serti | haut de la paroi rabattu sur la couronne (son contour suit la couronne) | principe [2+] : la couronne dépasse de 25 à 50 % | `jck-square`, `gia-bezel` |
| Demi-clos | comme le clos, sur deux côtés | [EST] | — |
| Rail ouvert | parois droites écartées de 0,05 mm du rondiste ; serti : recouvrement de 0,15 mm | largeur de fraise 95–98 % du diamètre [2+] ; écart ouvert [EST] | `stuller-std`, `ganoksin-channel`, `orchid-channel` |
| Tension ouverte | mâchoires écartées de 0,05 mm au-delà du rondiste (plus le jeu) ; encoche de 0,3 mm | principe [2+] (on ouvre l'anneau juste assez pour que la pierre passe) ; chiffres [EST] | `kretchmer`, `wiki-tension` |
| Illusion ouverte | bord de plaque droit, pas rabattu | [EST] | `ottofrei` (principe) |
| Grain ouvert | grain levé contre le rondiste, pas dessus ; serti : rabattu d'environ 0,1 mm | principe [1] ; chiffre [EST] | `ganoksin-lewy` |
| Massé ouvert | trou droit, sans lèvre ; serti : lèvre brunie (97 % du contour) ; rondiste 0,5 mm sous la surface | 0,5 mm [2+] ; lèvre 97–98 % [1] | `ganoksin-flush`, `ganoksin-flush2`, `stuller-std` |
| Surépaisseur de reprise | 0,1 mm sur les griffes et les parois | [1] (la production enlève jusqu'à 0,2 mm) | `stuller-std` |
| Retrait de fonte | **non appliqué** ; repères : environ 1 % en fonte directe (cire ou résine imprimée), 5 à 8 % avec un moule caoutchouc | [2+] | `orchid-shrink`, `orchid-pt`, `imaterialise` |

Sources (titres, consultées le 2026-11-20) :

| Id | Source |
|---|---|
| `gia-qa` | GIA, *Bench Tip: Avoid Stone Loss with Quality Assurance Benchmarks* |
| `gia-bezel` | GIA, *Bench Tip: Modified Tool to Bezel Set Round Faceted Stones* |
| `ganoksin-mann` | M. B. Mann, Ganoksin, *Prong Setting Round Brilliant Gemstones* |
| `jck-prong` | A. Revere, JCK, *Practical Stone Setting Part V: Beginning Prong Setting* |
| `jck-six` | A. Revere, JCK, *Cast Six-Prong Setting* |
| `jck-square` | A. Revere, JCK, *Square Bezel Setting* |
| `ra-peghead` | RhinoArtisan, documentation de script, *Peghead* (valeurs par défaut) |
| `ra-bezel-tuto` | RhinoArtisan, tutoriels *Bezel Setting* (hauteur au-dessus du rondiste) |
| `stuller-std` | Stuller, *Production Standards – Best Practices for CAD/CAM Services* |
| `orchid-bezel` | Forum Orchid (Ganoksin), *Thickness of bezels* |
| `pricescope` | Forum PriceScope, hauteur de clos pour une petite pierre |
| `ganoksin-channel` | T. Weishaar, Ganoksin, *Channel Setting Round Diamonds* |
| `orchid-channel` | Forum Orchid, *Width of channel and walls for 1mm stones* |
| `kretchmer` | Brevet US 5 084 108 (anneau à tension) |
| `wiki-tension` | Wikipedia (en), *Tension ring* |
| `ottofrei` | Otto Frei, plaque de modèles de sertissage (principe du grain levé) |
| `ganoksin-lewy` | G. Lewy, Ganoksin, *Bead Setting Method – Part 1* |
| `ganoksin-flush` | C. Lewton-Brain, Ganoksin, *Basic Gypsy or Flush Mount Setting* |
| `ganoksin-flush2` | Ganoksin, *Flush Mount Diamond Setting* |
| `orchid-shrink` | Forum Orchid, *Approximating casting shrinkage in Rhino* ; *Shrinkage in casting* |
| `orchid-pt` | Forum Orchid, *Platinum casting % shrinkage* |
| `imaterialise` | Forum i.materialise, *Shrinkage in silver* |


## Contours, dispositions de facettes, pierres du commerce (2026-11-23)

**Statut : brouillon** (recherche documentaire par un agent ; aucune valeur `revu`).
Consultation : **2026-11-23**. Repères : **[2+]** au moins deux sources concordantes,
**[1]** une seule source, **[EST]** estimation (calcul ou choix d'ingénieur, pas de source
chiffrée). Règle suivie (doc 05) : on reprend des **faits** (nombres de facettes, plages
de rapports, angles, principes géométriques), jamais un diagramme de taille ni un fichier
GemCad, qui peuvent être des œuvres protégées. Aucun diagramme n'a été copié ni
reproduit ; les pages de diagrammes n'ont servi qu'à relever des nombres (rapport L/l,
nombre de facettes).

### Sources

| Id | Source | Licence / conditions |
|---|---|---|
| `gg-2024` | GIA, *Gems & Gemology*, automne 2024, « Fancy-shaped diamonds: oval, pear, and marquise » (PDF, lu en entier pour les pages utiles) | © GIA, tous droits réservés : faits seulement |
| `gia-cs` | GIA, « Colored stone cut quality: what to look for » ; « Gem cutting styles definitions » (extraits de recherche) | © GIA |
| `gia-4cs-oval` | GIA 4Cs, « Oval cut diamond guide » | © GIA |
| `wogc-2017` | A. Gilbertson (GIA), « Challenges of Building a Fancy Shape Cut Grading System », World of Gems Conference 2017 | sans licence déclarée |
| `igs-weight` | International Gem Society, « How to Estimate Gem Weight » | © IGS |
| `igs-angles` | IGS, « Faceting made easy, part 1 » (table d'angles de T. Hannam) | © IGS |
| `igs-mixed` | IGS, « Mixed and Fancy Cuts » | © IGS |
| `igs-poor` | IGS, « Guide to identifying and correcting poor gemstone cuts » | © IGS |
| `igs-sizes` | IGS, « Standard Gem Sizes Chart » | © IGS |
| `igs-factory` | IGS, « Factory cut vs custom cut » | © IGS |
| `igs-designs` | IGS, pages de diagrammes d'ovales (J. Graham) : **nombres seulement** (L/l, table/l, facettes) | © IGS et auteur : diagrammes non copiés |
| `esslinger-w` | Esslinger, « Stone weight estimation formula » | © |
| `omni` | Omni Calculator, « Diamond weight » | © |
| `wiki-cut` | Wikipedia (en), « Diamond cut » | CC BY-SA 4.0 |
| `wiki-se` | Wikipedia (en), « Superellipse » | CC BY-SA 4.0 |
| `be-ratio` | Brilliant Earth, guide des rapports L/l | © |
| `b4c-oval` | Beyond4Cs, « Oval » | © |
| `gemselect-native` | GemSelect, « Native cut gems » | © SETT Co. |
| `gemcad-readme` | R. Strickland, README de GemCad (1990-1991) : principes du logiciel | programme librement redistribuable ; manuel non copiable sans accord : rien n'en est repris |
| `pricescope-ovals` | PriceScope, « Cutting Ovals » (extraits de recherche seulement, page bloquée) | © |
| `princess-chev` | Brian Gavin, nombre de chevrons d'une princesse ; fil PriceScope sur le même sujet | © |

Les pages de facetdiagrams.org n'ont pas été lues (conditions d'utilisation introuvables) :
aucune donnée n'en vient.

### Ovale

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Le contour n'est pas une ellipse | « un peu plus large aux épaules qu'une ellipse, plus arrondi qu'un coussin » ; continuum ovale → coussin quand les épaules grossissent | [2+] | `gg-2024`, `wogc-2017` |
| Courbe du contour | superellipse de Lamé `|x/a|^n + |y/b|^n = 1` : n = 2 ellipse, n > 2 épaules pleines. **n = 2,3** par défaut (aire +5 % sur l'ellipse) | principe [2+] ; exposant **[EST]** : aucune source ne publie d'exposant. Les guides de poids donnent « jusqu'à +10 % » pour des épaules hautes, cohérent avec n ≈ 2,2 à 2,6 | `wiki-se`, `igs-weight`, `esslinger-w` |
| Épaules et bouts séparés | courbe de Lamé par moitié, exposant `p` des flancs et `q` des bouts (`p = q` : superellipse) | **[EST]** (le GIA décrit le contour par la courbure, le rapport L/l et des sommets de rondiste, sans formule publiée) | `gg-2024` (principe) |
| Rapport L/l | 1,30 à 1,50, classique 1,33 à 1,40 ; calibrés de couleur : 7×5 = 1,40, 8×6 = 1,33, 10×8 = 1,25 (les grands calibres sont plus ronds) ; défaut gardé : **1,40** | [2+] | `gg-2024`, `gia-4cs-oval`, `be-ratio`, `wiki-cut`, `igs-sizes` |
| Facettes | 8 bezels, **8 principales de pavillon** (4 ou 6 sur certaines pierres), 16 + 16 demi-facettes : 56 à 58 facettes | [2+] | `gg-2024`, `gia-4cs-oval`, `wiki-cut`, `igs-mixed` |
| Principales « de ventre » (nœud papillon) | en recul : plus de 50 % des ovales avant 2014, environ 10 % en 2023 | [1] (GIA, faisant autorité) | `gg-2024` |
| Angles | un angle de couronne et un angle de pavillon donnés ; les autres se déduisent des points de rencontre : **les angles varient autour de la pierre** | [1] | `gg-2024` |
| Étirer un rond ne suffit pas | l'étirement d'un rond déforme la table et serre les facettes des bouts ; à profondeur gardée, les bouts tombent à `atan(tan θ / (L/l))` : 41° sur les côtés → 33° aux bouts pour L/l = 1,33 (fenêtre pour le quartz) | principe [1] ; chiffres **[EST]** (calcul) | `pricescope-ovals`, `gemcad-readme` |
| Diamant ovale | profondeur 60 à 68 %, table 54 à 58 % | [1] | `b4c-oval` |
| Taille mixte | couronne brillant, pavillon à gradins (« Ceylan ») : fréquente sur les ovales et coussins de couleur | [2+] | `gia-cs`, `igs-mixed` |
| Colette ou quille | quille fréquente sur les tailles allongées et à degrés ; pointe sur les ovales brillants soignés. **Non modélisé** : la colette reste une pointe | [2+] | `gia-cs`, `wiki-cut`, `pricescope-ovals` |

### Autres tailles

| Taille | Contour | L/l | Facettes | Repère | Sources |
|---|---|---|---|---|---|
| Poire | « navette + ovale » : tête ronde et pointe indépendantes ; ailes pleines ou plates ; modèle : Lamé par moitié, tête ronde (q = 2, demi-cercle), pointe (q = 1), point le plus large à `b` de la tête | 1,45 à 1,75 (idéal 1,5) | 7 à 8 bezels, 3 à 9 principales, environ 58 | [2+] | `gg-2024`, `be-ratio`, `wiki-cut`, `igs-mixed` |
| Navette | deux arcs de cercle (classique) : gardé par défaut ; épaules réglables (Lamé, q = 1) | 1,75 à 2,25 | 6 à 8 bezels, 4, 6 ou 8 principales | [2+] | `gg-2024`, `be-ratio`, `igs-mixed` |
| Coussin | carré ou rectangle arrondi (superellipse ; n ≈ 3 à 4 **[EST]**, défaut 3,2) | 1,00 à 1,05 ; 1,10 à 1,20 | 58 (ancien) à 64 ; souvent mixte | [2+] / [EST] | `wogc-2017`, `igs-mixed`, `be-ratio` |
| Cœur | poire à encoche | 0,90 à 1,10 (une source : jusqu'à 1,3) | 56 à 58, 6 à 8 principales | [2+] / [1] | `be-ratio` et guides de détaillants |
| Émeraude | rectangle à pans coupés, 3 gradins + 3, quille | 1,30 à 1,50 (classique 1,5) | 50 à 58 | [2+] | `wiki-cut`, `be-ratio`, `gia-cs` |
| Princesse | carré à pointes vives ; pavillon en X et 2 à 4 rangs de chevrons (2 chevrons = 24 facettes de pavillon) | 1,00 à 1,05 | **non modélisé** : toujours « carré brillant » | [2+] | `princess-chev`, `be-ratio` |
| Radiant | rectangle à pans coupés ; couronne brillant, pavillon à gradins | 1,00 à 1,05 ; 1,20 à 1,35 | 70 | [2+] | `wiki-cut`, `igs-mixed`, `be-ratio` |
| Triangle | côtés bombés (solitaire) ou droits | ≈ 1 [EST] | 31 (petit) à 50 (grand) | [2+] (détaillants) | `igs-weight` |
| Asscher | carré émeraude, presque octogonal | 1,00 à 1,05 | 58, 3 + 3 rangs | [1] | `gia-4cs-oval`, `be-ratio` |

### Pierres du commerce (préréglage `commercial`)

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Taille « native » ou de commerce | taillée pour le poids : pavillon profond et bombé, rondiste épais, facettes irrégulières, colette parfois décentrée | [2+] | `gia-cs`, `gemselect-native`, `igs-factory` |
| Profondeur d'un saphir du commerce | « 60 % ou plus », « 60 à un peu plus de 70 % » (forums) | [1] (anecdotique) | fils PriceScope |
| Préréglage | couronne −4°, pavillon +6°, table +2 points, rondiste 5 %, bombé 8° : ovale 7 × 5 à **70 %** de profondeur | **[EST]** fondé sur les plages ci-dessus | — |
| Corrections du poids au commerce | rondiste mince −1 à −2 %, un peu épais +1 à 2, épais +3 à 4, très épais +5 à 6, extrêmement épais +7 à 10 ; bombé léger +3 à 5, net +6 à 8, marqué +9 à 12, extrême +13 à 18 ; épaules hautes jusqu'à +10 %, droites −1 à −5 % | [2+] | `igs-weight`, `esslinger-w` |
| Correction appliquée | rondiste : milieu de la classe ; épaules : interpolée de 0 (p = 2) à +10 % (p = 2,6), seulement quand les épaules sont données ; bombé : **le supplément de volume que le bombé donne au modèle** (et non la classe des guides) | **[EST]** | — |

### Formule du commerce des pierres de couleur

Une pierre qui n'est pas un diamant prend le facteur « couleur » de sa taille,
`ct = facteur × densité × dimensions × profondeur`, et non plus le facteur diamant ×
densité / 3,52. Les pierres de couleur sont taillées plus pleines.

- ovale 0,0020 ; poire et triangle 0,0018 ; navette 0,0017 ; cœur 0,0021 ;
- coussin carré 0,0018, rectangulaire 0,0022 ; carré (princesse) 0,0024 ; asscher 0,0023 ;
- émeraude et baguettes 0,0025 ; radiant 0,0026 ; cabochon 0,0026.

Repère : [2+] (`igs-weight`, `esslinger-w`).

Exceptions :

- le **rond 0,0018** n'a pas été relu par la recherche : **[1]**, à vérifier ;
- le **diamant** garde 0,0062 pour l'ovale (`((L + l)/2)² × P`) : [2+] (`esslinger-w`, `omni`).

### Angles conseillés par matière (non appliqués automatiquement)

Pavillon / couronne / angle critique :

- quartz 42° / 41° / 40° ;
- béryl 43° / 42° / 39° ;
- corindon 42° / 38° / 34° ;
- spinelle 41° / 40° / 35° ;
- tourmaline 42° / 39° / 38° ;
- topaze 41° / 39° / 37° ;
- almandin 41° / 38° / 33,5°.

Repères :

- la table : [1] (`igs-angles`) ;
- le quartz à 43° : [2+] (`igs-poor`) ;
- pour le corindon, une autre page IGS donne 35 à 37° : les sources se contredisent.

### Moyens de comparer (doc 22 §3.8)

- **Pied à coulisse et balance**, à comparer au poids prévu : [2+].
  - Le calibre Leveridge mesure au 0,1 mm.
  - Sources : Stuller, Beverly's, Micromat.
- **Pochoirs à trous ovales** (gabarits de dessin) et **calibreurs de pierres** : [2+].
  - La carte de calibres et les plaques imprimées en 3D en sont la version sur mesure.
  - Sources : fabricants de gabarits, Esslinger, IGS.
- **Feuille 1:1, photo sur papier millimétré, profil photographié et maquette imprimée en
  3D** : **[EST]**, aucune source publiée.
