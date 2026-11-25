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
  - tailles de bague (`ring.rs`, doc 22 §6), tirées de formules recoupées ; pour le Japon, la formule donne les tailles traditionnelles ; la norme JIS S 4700 suit l'ISO (voir « Revue critique »).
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
  - coussin 0,00815 ([1] : une seule source retrouvée, une autre donne 0,0080 ; doc 24, F-20)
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
- or 18 ct : jaune 15,5, rose 15,15 ; gris au palladium 16,0 et gris au nickel 14,8 (voir « Revue critique », E-07 ; l'ancienne valeur unique de 14,75 ne valait que pour le gris au nickel)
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

- **Griffe** : diamètre de 13 % de la largeur de la pierre, entre 0,5 mm (0,45 mm sous 2 mm de large : mêlée, Stuller) et 1,3 mm (bornes corrigées : voir « Revue critique » et doc 24, F-19).
  - Repères publiés : 0,6 mm pour une pierre de 0,25 ct, 1,0 à 1,2 mm pour 6 à 8 mm.
  - Minimum de fonte : 0,5 mm.
  - Sources : `ganoksin-prong`, `jck`, `formlabs`, `cookson`, `stuller-cad`.
- **Encoche dans la griffe** : 25 % du diamètre en CAO (Stuller : « 25 % au plus ») ; 40 à 50 % une fois sertie, par le sertisseur (GIA, JCK). Corrigé : voir « Revue critique ».
- **Griffes en V** aux pointes (`ganoksin-prong`).
- **Hauteur de griffe** : 80 % de la couronne au-dessus du rondiste (`jck`, `stuller-cad`).
- **Nombre de griffes** : 4, ou 6 au-delà de 6 mm environ (1 ct).
- **Galerie** :
  - fil à mi-hauteur du pavillon (`ganoksin-prong`) ;
  - jeu de 0,25 mm avec le pavillon : 0,2 à 0,3 mm pour un diamant ;
  - fil de 0,6 × le diamètre de griffe, **au moins 0,6 mm** (corrigé : 0,3 × donnait 0,39 mm, sous le minimum de fonte ; voir « Revue critique »).
- **Serti clos** :
  - paroi de 10 % de la largeur, entre 0,45 et 1,0 mm (`stuller-cad`, `cookson`, `formlabs`) ;
  - hauteur au-dessus du rondiste de 10 % de la largeur, entre 0,4 et 0,8 mm.
- **Jeu pierre / métal** : serti, 0,05 mm (contact ; le jeu n'évite que des faces confondues au calcul) ; ouvert, siège coulé à 98 % de la pierre, 95 % pour le rail d'un rond (corrigé : voir « Revue critique ») ; 98 % du clos [EST] et tension sans siège réduit (doc 24, F-10, F-19).
- **Trou de lumière** : environ 75 % du diamètre pour un serti grain ou pavé (`jck`, `ganoksin`).
- **Grain** : 0,5 mm par défaut, réglable (`bead_diameter`) ; Stuller : 0,4 à 0,5 mm quelle que soit la pierre [1].
- **Rail** : parois de 0,5 / 0,65 / 0,8 mm selon la taille de la pierre (`stuller-cad`, relu par la revue du doc 23), recouvrement de 2,5 % de la largeur par côté (le 0,15 mm valait pour une griffe : voir « Revue critique »).
- **Tension** : encoche de 0,3 mm. **aucune source chiffrée**.

### `setting.rs` — sertis ouverts (avant sertissage)

**Statut : brouillon.** Consultation : **2026-11-20**. Toutes ces valeurs sont des
défauts modifiables. Repères : **[2+]** recoupé sur au moins deux sources, **[1]** une
seule source, **[EST]** estimation d'ingénieur, aucune source chiffrée trouvée.

| Cote (état ouvert) | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Bout des griffes non coupées | 0,8 mm au-dessus de la table | [EST] (Revere : « laisser les griffes plus longues », sans chiffre ; RhinoArtisan : 1,0 mm au-dessus du rondiste par défaut) | `jck-prong`, `jck-six`, `ra-peghead` |
| Évasement des griffes | 5° vers l'extérieur | [EST] (angle fini de 70 à 80° sur l'horizontale : [1]) | `gia-qa` |
| Encoche (« bearing ») préparée | 22 % du diamètre de la griffe (45 % pour une griffe en V) ; le sertisseur l'approfondit à 40–50 % | [2+] pour 40–50 % fini (GIA, JCK, relu par la revue du doc 23) ; « 25 % au plus » en CAO : [1] | `gia-qa`, `ganoksin-mann`, `jck-prong`, `stuller-std` |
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
| Massé ouvert | trou droit, sans lèvre ; serti : lèvre brunie (97 % du contour) ; **table affleurante** (« Poser dans le métal ») | table affleurante [1] (Stuller) ; lèvre 97–98 % [1]. **Corrigé** (doc 23, E-14) : l'ancienne règle « rondiste 0,5 mm sous la surface » n'est pas une constante (la profondeur du rondiste dépend de la couronne) et n'était pas appliquée | `ganoksin-flush`, `ganoksin-flush2`, `stuller-std` |
| Surépaisseur de reprise | 0,1 mm sur les griffes et les parois | [EST] : Stuller dit seulement que la production enlève « jusqu'à 0,2 mm » (doc 24, F-20) ; 0,1 mm est la moitié de ce maximum | `stuller-std` |
| Retrait de fonte | **0 par défaut** (le fondeur le compense souvent : à lui demander), applicable à l'export (`shrink_pct`) ; repères : métal 1 à 1,5 %, environ 3 % avec le polissage (Shapeways) ; moule caoutchouc 0 à 4 %, silicone vulcanisé 2,6 à 3,6 %, RTV 0 % (Ganoksin) | [2+] (pages lues le 2026-11-25). **Corrigé** (doc 23, E-15) : le « 5 à 8 % avec un moule caoutchouc » ne venait que de forums | `shapeways-silver`, `ganoksin-rubber` |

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
| Colette ou quille | quille fréquente sur les tailles allongées et à degrés ; pointe sur les ovales brillants soignés. **Modélisé en phase 2** (`keel_pct`, voir « Phase 2 ») | [2+] | `gia-cs`, `wiki-cut`, `pricescope-ovals` |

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

- le **rond 0,0018** : **[2+]**, confirmé par l'IGS (lu par la seconde revue, doc 24 §3) ;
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

## Revue critique (doc 23), corrections et ajouts de la phase 1 (2026-11-25)

**Statut : brouillon.** Repères : **[2+]** au moins deux sources concordantes, **[1]** une
seule source, **[EST]** estimation d'ingénieur. « Lu par la revue » : relevé par les
agents de recherche du doc 23 ; « lu » : relu pendant cette phase.

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Or gris 18 ct au palladium | 16,0 g/cm³ (fiches de quatre alliages palladiés : 15,8 ; 16,0 ; 16,2 ; 16,3) | [1] (un fabricant, quatre fiches, lues) | `cookson-alloys` |
| Or gris 18 ct au nickel | 14,8 g/cm³ | [2+] (fiche d'alliage au nickel 14,8, lue ; forum 14,6 à 14,75, lu par la revue) | `cookson-alloys`, forum Orchid |
| Siège coulé (état ouvert) | 98 % de la pierre (massé, rail de princesse ou baguette) ; 95 % pour le rail d'un rond (rails coulés à ce pourcentage du rondiste) ; le sertisseur l'ouvre à la fraise par pas de 0,1 mm | rail et massé [2+] (Stuller : « Girdle Scale at 98% » / 95 %, PDF lu ; sertisseurs d'Orchid : sièges « plutôt petits ») | `stuller-std`, `orchid-3d` |
| Siège coulé du clos, du demi-clos, de l'illusion, du grain et du logement | 98 % comme le massé | **[EST]** (doc 24, F-19) : le PDF Stuller ne donne 98 % que pour le rail et le massé | — |
| Tension ouverte | mâchoires écartées de 0,05 mm, pas de siège réduit (100 %) | [EST] (doc 24, F-10) | — |
| Clos serti | lèvre couchée : hauteur = `lip × sin(pente de la couronne)`, environ 35 % de la couronne d'un rond | [EST] (proposition de la revue ; contact de 33 à 50 % de la couronne pour une griffe chez GIA) | `gia-qa` |
| Griffe mini | 0,45 mm pour une pierre de moins de 2 mm (mêlée), 0,5 mm au-delà (minimum de détail de fonte) ; alerte au-delà de 30 % de la largeur de la pierre | 0,45 [1] (Stuller : « Prongs for the pinpoint setting must have a minimum prong diameter of 0.45mm », serti de mêlée seulement ; doc 24, F-19) ; 0,5 [2+] (détail mini, Stuller et Cooksongold) ; seuil de 2 mm [EST] ; 30 % [EST] (Formlabs : 0,7 mm pour 2,5 mm, soit 28 %) | `stuller-std`, `cookson`, `formlabs` |
| Fil de galerie | 0,6 × la griffe, au moins 0,6 mm ; alerte sous 0,5 mm | 0,5 [2+] (Stuller détails 0,5 ; Shapeways fil 0,8) ; 0,6 [EST] | `stuller-std`, `shapeways-silver` |
| Grain | 0,5 mm par défaut, réglable ; alerte hors de 0,4 à 0,7 mm | [1] (Stuller 0,4 à 0,5) | `stuller-std` |
| Encoche CAO | 25 % de la griffe | [1] (Stuller) | `stuller-std` |
| Rail | recouvrement de 2,5 % de la largeur par côté (fraise à 95 %) | [1] (Stuller, lu par la revue) | `stuller-std` |
| Contrôle avant la fonte, « standard » | parois 0,8 mm, détails 0,5 mm, ouvertures 0,4 mm, pointe à 0,5 mm du doigt, 0,15 mm entre pierres, anneau 1,2 mm (alerte) | [2+] (Stuller, Cooksongold, Shapeways : parois 0,6 à 0,8, lu ; Stuller : culasse à 0,5 du doigt, pavé 0,15) | `stuller-std`, `cookson-design`, `shapeways-silver` |
| Préréglages « fine » et « robuste » | fine : 0,6 / 0,4 / 0,3 ; robuste : 1,0 / 0,8 / 0,5 | [EST] (Formlabs : 0,3 se déforme, 0,5 se remplit ; Shapeways : fil 0,8 soutenu, 1,0 libre) | `formlabs`, `shapeways-silver` |
| Mesure d'épaisseur | rayon vers l'intérieur depuis chaque triangle ; tolérance de 30 µm (facettes des fils et des grains) ; zones de moins de 0,02 mm² ignorées | [EST] | — |
| Cire et résine | cire 0,97 g/cm³ (des rapports cire/métal de l'IGS : argent 10,5, or 18 ct 16, platine 22) ; résine calcinable 1,18 g/cm³ | cire [EST] d'après [1] ; résine [1] (Formlabs) | `igs-wax`, `formlabs-density` |
| Masselotte | non comptée ; « environ 10 % de plus » est rappelé | [1] (extrait de recherche de la revue) | — |
| Tailles calibrées ajoutées | rond 7,5 ; mêlé de 1,0 à 3,0 mm par 0,1 ; ovales (et émeraudes) 4 × 3 et 5 × 4 | [1] (tableau mm / carats d'un négociant de diamants, lu ; le tableau d'un négociant de pierres de couleur, lu, ne les a pas) | `stuller-mmct`, `gemselect` |
| Repères du rond | 0,50 ct = 5,2 mm, 1 ct = 6,4 mm, 2 ct = 8,0 mm (tests à ±0,1 mm) | [1] (lu) | `stuller-mmct` |
| Cabochon | 0,0026 (dôme haut, 40 % et plus) à 0,0029 (dôme bas, 25 % et moins), interpolé | valeurs [1] (IGS, lu par la revue) ; seuils [EST] | `igs-weight` |
| Facteur des pierres de couleur | jamais sous le facteur du diamant × densité / 3,52 | [EST] (cohérence : une pierre de couleur est taillée plus pleine) ; le coussin diamant reste à 0,00815 **[1]** (une seule source retrouvée, Omni ; une autre donne 0,0080 : doc 24, F-20) | `omni`, `goodcalc` |
| Domaine de la formule du commerce | ovale 1,2 à 1,6 ; poire 1,25 à 2 ; navette 1,5 à 3 ; émeraude 1 à 2,5 ; radiant 1 à 1,5 ; coussin 1 à 1,25 ; cœur 0,85 à 1,15 ; baguettes 1,5 à 4 | [EST] (bornes des tables de facteurs et rapports usuels ci-dessus) | — |
| Japon | la norme JIS S 4700 existe et suit l'ISO ; la formule donne les tailles traditionnelles | [1] (Wikipedia japonais, lu par la revue ; norme non lue) | `wiki-ja` |
| Chant du demi-jonc | 35 % de l'épaisseur (le bord ne finit plus en lame) | [EST] (Umicore : demi-jonc mini 0,8 × 1,5 mm, lu par la revue) | `umicore` |

Sources de cette section (titres, consultées le 2026-11-25 sauf mention) :

| Id | Source |
|---|---|
| `cookson-alloys` | Cooksongold, fiches de propriétés d'alliages 18 ct gris (18ctMW, 18ctSW, 18ctNF, 18ctAA225, 18ctWNC) |
| `cookson-design` | Cooksongold, règles de conception pour la fonte (lu par la revue) |
| `shapeways-silver` | Shapeways, page du matériau argent (retrait, épaisseurs) |
| `ganoksin-rubber` | Ganoksin, *Natural rubber, silicone rubber* (retrait des moules) |
| `stuller-mmct` | Stuller, tableau millimètres / carats (PDF, 2025) |
| `stuller-std` | Stuller, *Production Standards – Best Practices for CAD/CAM Services* (lu par la revue) |
| `orchid-3d` | Forum Orchid, sertir dans un modèle 3D (lu par la revue) |
| `igs-wax` | IGS, formules cire / métal (lu par la revue) |
| `formlabs-density` | Formlabs, densité des résines (lu par la revue) |
| `wiki-ja` | Wikipedia japonais, 指輪 (lu par la revue) |
| `umicore` | Umicore, spécifications des alliances (lu par la revue) |
| `omni`, `goodcalc` | Omni Calculator et Good Calculators, poids du diamant (extraits de recherche) |


## Ajouts de la phase 2 (doc 23, P2 ; 2026-11-25)

**Statut : brouillon.** Mêmes repères : **[2+]** au moins deux sources concordantes,
**[1]** une seule source, **[EST]** estimation d'ingénieur (choix ou calcul, aucune source
chiffrée). « Lu » : page ou PDF lu pendant cette phase par un agent de recherche ;
« extrait » : vu seulement dans un résultat de recherche.

### Rangs de pierres (A-08) et halo (A-16) — `row.rs`, `ops_row.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Écart mini entre rondistes | 0,15 mm, mesuré de rondiste à rondiste (refusé en dessous) | [1] (Stuller, PDF lu) ; RhinoArtisan donne 0,25 mm pour garder des griffes de 0,45 mm (extrait) | `stuller-std`, `ra-pave` |
| Écart par défaut | 0,2 mm (« entraxe = diamètre + 0,1 à 0,3 mm », milieu de la plage) | [EST] (la plage elle-même n'a pas été retrouvée telle quelle) | — |
| Nombre de pierres d'une alliance | tour au niveau du bas des rondistes ÷ (pierre + écart), arrondi par défaut ; alliance complète à pas égal | règle [EST] (calcul) ; ordre de grandeur [1] : 18 à 24 pierres pour **1 ct au total** en taille 6–7, soit des pierres d'environ 2,2 à 2,5 mm (Washington Diamond, lu : aucun diamètre cité ; corrigé, doc 24, F-19) ; en 2 mm, les annonces comptent 25 à 34 pierres (extraits), cohérent avec le calcul (28 en taille 54) ; 26 pierres pour 1,3 ct en taille 6 (Ring Concierge, extrait) | `wd-eternity`, `rc-band` |
| Éternité complète non remettable à taille | note `not_resizable` | [2+] (Blue Nile, extrait ; Washington Diamond, lu ; d'autres joailliers, extraits) | `bn-resize`, `wd-eternity` |
| Rang sur un anneau bombé | note `domed_band` : à côté des pierres, le métal finit en bords minces | [EST] (constaté sur nos essais : arêtes de quelques µm au contrôle avant la fonte) | — |
| Grains partagés | deux grains dans chaque intervalle entre voisines, deux aux bouts d'un rang ouvert ; serti, chaque grain recule jusqu'au contact de la couronne sans y entrer | principe [1] (pavé : grains partagés, Stuller) ; placement [EST] | `stuller-std` |
| Trous de lumière d'un rang | réduits pour garder 0,5 mm de cloison entre trous voisins (vers le doigt sur un anneau), supprimés sous 0,5 mm | [EST] (déduit du détail mini de 0,5 mm et du trou mini de 0,5 mm) | `stuller-std`, `formlabs` |
| Pavé en quinconce | rangs à `pas × √3 / 2` pour des pierres rondes | [EST] (géométrie) | — |
| Rails d'un rang | rails prolongés de `écart / 2 + 0,05 mm` au-delà de chaque pierre (au plus 0,3 mm) | [EST] (recouvrement sans entrer dans le siège voisin) | — |
| Métal mince au bord d'un siège ou entre deux pierres | avertissement (`seat_edge`, `stone_web`) au lieu d'une erreur, à moins de 0,35 mm d'un rondiste | [EST] (l'écart de 0,15 mm entre rondistes donne par nature une cloison plus mince que le détail mini ; le sertisseur la forme) | `stuller-std` |
| Halo | pierres sur le contour de la centrale décalé de l'écart et d'un rayon de pierre, à pas égal ; cadre = plaque illusion élargie de `écart + 2 × rayon + 0,35 mm` | [EST] ; repères de forum seulement : mêlé de 1,5 mm autour d'une pierre de 6 mm, 20 × 1 mm ou 16 × 1,35 mm autour d'une pierre de 0,9 ct (PriceScope, extraits) | `ps-halo` |

### Corps de bague, tête et panier (A-09) — `ring.rs`, `setting.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Épaulements | largeur et épaisseur vont du bas (`width`, `thickness`) au haut (`top_width`, `top_thickness`) selon `((1 + cos a) / 2)²` | loi [EST] ; aucune cote bas/haut publiée trouvée. Corps mini 1,2 à 1,7 mm [1] (Stuller, PDF lu, schéma) ; 1,5 mm fini (Ganoksin, exemple, extrait) | `stuller-std`, `ganoksin-shank` |
| Siège de la tête | dessus mis de niveau sur `seat` mm, puis pente à 45° | [EST] | — |
| Cathédrale | arches nulles sous la tête, à leur hauteur au bord de l'ouverture `cathedral_gap` (4 mm par défaut), revenues à l'anneau 35° plus loin | [EST] (aucune hauteur d'arche publiée trouvée) | — |
| Panier à deux galeries | seconde galerie à mi-hauteur entre le fil haut et le fil de base, si les fils gardent 0,4 mm entre eux (sinon alerte `gallery_close`) | 0,4 mm [1] (Stuller, PDF lu : « between the gallery rails ») | `stuller-std` |
| Culasse au-dessus du doigt | 0,5 mm (contrôle avant la fonte, inchangé) | [1] (Stuller, PDF lu, relu en phase 2) | `stuller-std` |

### Quille (A-10) — `facets.rs`, `shape.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Quille | colette en ligne le long de la longueur, `keel_pct` % de la longueur (0 par défaut, 40 au plus) ; chaque principale passe par le point de la quille le plus proche de son point de contact ; ovale, poire, navette, coussin, radiant | existence [2+] (GIA, Gem Society : « keel line », extraits) ; longueur **à mesurer** : aucune longueur typique publiée trouvée ; borne de 40 % [EST] | `gia-vf`, `gs-glossary` |

### Fourchette de poids et profondeur des pierres de couleur (A-11) — `estimate.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Profondeur usuelle des pierres de couleur | 60 à 70 % de la largeur ; poids au commerce aux deux bornes (`carats_depth_range`), retiré quand la profondeur est mesurée | [1] (JCK, extrait ; un forum dit pareil) | `jck-colored` |
| Qualité par défaut d'une pierre de couleur | « commerciale » (profondeur d'environ 70 % sur un ovale), écrite dans la fonction | proposition de la revue ; [EST] pour le choix du préréglage existant | — |
| Contrôle : saphir ovale 7 × 5 | annonces de 0,67 à 1,04 ct ; tableau du négociant : 1,00 ct (rubis 1,06, émeraude 0,85) ; la fourchette du modèle tombe dedans (test) | [1] (GemSelect, tableau lu, annonces extraites) | `gemselect` |

### Bord sur la photo (A-12) — `photo.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Détection | rayons depuis un point de la pierre ; bord au dernier passage à mi-chemin entre la pierre et le papier avant 6 px de papier ; profil lissé sur 3 px ; bord écarté s'il s'éloigne de plus de 15 % de ses voisins ; fond = médiane de l'image | [EST] (algorithme maison, vérifié sur photos de synthèse : à un pixel près) | — |

### Ajours (A-13) — `setting.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Trou de lumière mini | 0,5 mm (alerte `hole_small` en dessous ; avant : 0,4 mm) | [2+] (Formlabs, PDF lu ; Cooksongold, extrait) | `formlabs`, `cookson-design` |
| Trou sous une pierre | plutôt 1,5 mm (rappelé dans le dialogue) | [1] (Formlabs, PDF lu) | `formlabs` |
| Formes | contour réduit (défaut), rond, carré, conique (demi-angle de 15°, plus large vers le dos) | formes [EST] ; angle [EST] | — |

### Apprêts (A-15) — `finding.rs`

| Valeur | Retenu | Repère | Sources |
|---|---|---|---|
| Bélière | diamètre intérieur = partie la plus large de la chaîne ou du fermoir + 1,75 mm (milieu de 1,5 à 2 mm) ; alerte sous + 1,5 mm | **[EST]** : le chiffre « + 1,5 à 2 mm » n'a pas été retrouvé par la seconde revue (doc 24, F-20) ; un autre site donne 0,5 à 1,5 mm de marge (extrait) | `hep-bail`, `usaj-bail` |
| Fil de bélière | 1,0 mm par défaut, alerte sous 0,8 mm | [EST] d'après [2+] (Shapeways : fil 0,8 soutenu, 1,0 libre ; Cooksongold : parois 0,8) ; « 0,8 à 1,5 mm » non retrouvé | `shapeways-silver`, `cookson-design` |
| Tige de boucle d'oreille | 0,8 mm (calibre 20) | [2+] (trois pages, extraits) ; longueur 10,5 mm [1] (non modélisée : la tige s'achète) | `ear-gauge` |
| Plot et trou d'amorce | trou du diamètre de la tige, profond de 2 fois ce diamètre, le **maximum** de la règle (Stuller : « no more than double the diameter » ; doc 24, F-20) ; paroi de 0,5 mm (paroi de décor mini) ; la tige se soude après la fonte | règles [1] (Stuller, PDF lu) ; soudure après fonte [1] (Cooksongold, relu par la revue) ; cotes du plot [EST] (déduites) | `stuller-std`, `cookson-design` |
| Poids d'une boucle d'oreille | au-delà de 4 g : tire sur le lobe ; 8 g et plus : lourde | [2+] faibles (1 à 4 g confortable, 5 à 7 g moyen, 8 g et plus lourd : deux joailliers, extraits ; forum Orchid : 5 g idéal, 10 g au plus) | `robinsons-ear`, `ajluxe-ear`, `orchid-ear` |

### Texte gravé (A-14) — non fait

Le modeleur n'a pas de texte 3D. Règles relevées pour le jour où il en aura : lettres en
relief de 0,3 mm d'épaisseur au moins et 0,6 mm de haut au plus, espacées de 0,3 mm ;
lettres en creux de 0,3 mm de large au moins, profondes de 2 fois leur largeur au plus
(Stuller, PDF lu) ; Shapeways : or 0,4 mm en relief, 0,35 mm en creux, rapport 1:1
(extraits) ; Formlabs : gravures de 0,3 et 0,5 mm essayées (lu).

Sources de cette section (consultées le 2026-11-25) :

| Id | Source |
|---|---|
| `stuller-std` | Stuller, *Production Standards – Best Practices for CAD/CAM Services* (PDF, copie hébergée sur cdn.hackaday.io, lu) |
| `ra-pave` | RhinoArtisan, *Master secrets for a perfect pavé* (extrait) |
| `wd-eternity` | Washington Diamond, guide des alliances éternité 2 ct (lu) |
| `rc-band` | Ring Concierge, alliance classique de 2,5 mm (extrait) |
| `bn-resize` | Blue Nile, mise à taille gratuite et bagues non remettables à taille (extraits) |
| `ps-halo` | PriceScope, fils « melee size for halo » et « ideal halo ratio » (extraits) |
| `ganoksin-shank` | Ganoksin, *Forged ring shank* (extrait) |
| `gia-vf` | GIA, *Value factors : gem cutting styles definitions* (extrait) |
| `gs-glossary` | International Gem Society, glossaire de la taille (extrait) |
| `jck-colored` | JCK, *Techniques for grading colored gemstones* (extrait) |
| `gemselect` | GemSelect, tableau des tailles calibrées (lu) et saphirs calibrés 7 × 5 (extraits) |
| `formlabs` | Formlabs, *Jewelry 3D printing: basic design parameters, supports, orientation* (PDF, lu) |
| `cookson-design` | Cooksongold, règles de conception pour la fonte (extrait) |
| `shapeways-silver` | Shapeways, matériaux argent et or (extraits) |
| `hep-bail` | H.E. Phillips, choisir la taille d'une bélière (extrait) |
| `usaj-bail` | USA Jewels, taille de bélière (extrait) |
| `ear-gauge` | Ana Luisa, Atolea : calibre des tiges de boucles d'oreilles (extraits) |
| `robinsons-ear`, `ajluxe-ear` | Robinsons Jewelers, AJ Luxe : poids des boucles d'oreilles (extraits) |
| `orchid-ear` | Forum Orchid (Ganoksin), *Earrings – how heavy is too heavy* (extrait) |

## Phase 3 de la revue (doc 23, P3 ; 2026-11-25)

**Statut : brouillon.** Repères : **[2+]** au moins deux sources concordantes, **[1]** une
seule source, **[EST]** choix d'ingénieur ou calcul, sans source chiffrée. Pages consultées
le 2026-11-25 par un agent de recherche ; « lu » : page ou PDF lu, « extrait » : vu dans un
résultat de recherche seulement.

### Mise à taille (A-24) — `ops_resize.rs`

Aucune valeur saisie : le diamètre vient des formules de tailles (`ring.rs`), le
déplacement des pierres est la moitié de la variation du diamètre (calcul). Une alliance
complète ne se remet pas à taille une fois coulée (`bn-resize`, déjà cité en phase 2).

### Titres légaux et poinçons (A-23) — `legal.rs`

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Code en vigueur | Code de commerce, art. L.831-1 à L.835-6, depuis le 1er juillet 2025 (ordonnance n° 2023-1210) ; plus le Code général des impôts | [2+] (lu) | `lf-ccom`, `douane-champ`, `douane-concord` |
| Titres légaux (‰, sans tolérance en dessous) | or 999, 916, 750, 585, 375 ; argent 999, 925, 800 ; platine 999, 950, 900, 850 ; palladium absent | [2+] (C. com. L.832-2, lu ; douane, lu) | `lf-ccom`, `douane-marque` |
| Dispense du poinçon de garantie | sous 3 g (or, platine) et 30 g (argent) ; l'ouvrage reste au titre légal et porte le poinçon du fabricant | seuils [2+] (douane, lu ; C. com. L.833-2 renvoie au décret) ; **art. 186 ter de l'annexe III du CGI : [1]**, non relu par la seconde revue, son maintien après le 2025-07-01 n'est pas confirmé (doc 24, F-20) | `lf-ccom`, `lf-186ter`, `douane-poincon` |
| Poinçon du fabricant (ou de responsabilité) | exigé pour mettre l'ouvrage sur le marché | [1] (C. com. L.833-7 à L.833-11, lu) | `lf-ccom` |
| Masse comparée au seuil | masse finie de l'alliage dans la pièce (sertis fermés) | [EST] | — |
| Méplat réservé au poinçon | **non fait** : la forme et la taille des poinçons sont fixées par un arrêté introuvable (la douane dit seulement des tiges « de la taille d'un stylo ») ; aucune cote inventée | — | `douane-marque` |

### Impression du modèle (A-20) — `print.rs`

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Îles (minima locaux) | chacune doit être supportée | [1] (Formlabs, PDF lu) | `formlabs` |
| Surplomb sans support | à partir de 19° sur l'horizontale (Form 2, résine Clear) ; les guides récents disent 10° (extrait) : 19° est le plus prudent | [1] (lu) | `formlabs-specs` |
| Dépouille des griffes et parois | 5° « suffisent typiquement » | [1] (Formlabs, PDF lu) | `formlabs` |
| Pointe de support | 0,3 mm au plus fin (PreForm) | [1] (lu) | `formlabs` |
| Orientation | inclinée plutôt qu'à plat, sans grandes surfaces parallèles au plateau | [1] (lu) | `formlabs` |
| Directions essayées et classement | 26 directions (faces, arêtes, coins d'un cube) ; griffes sans dépouille d'abord, puis surplomb (mm²) + 1 mm² par île | [EST] | — |

Aucune seconde source indépendante (Asiga, Phrozen, B9) n'a été lue.

### Tige de coulée (A-19) — `finding.rs`, `ops_finding.rs`

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Section de la tige | 70 à 150 % de celle de l'attache, « selon les auteurs » ; 100 % par défaut | [1] (E. Bell, Ganoksin, lu) | `ganoksin-sprue` |
| Attache | sur la partie la plus épaisse | [2+] (lu) | `ganoksin-sprue`, `orchid-runner` |
| Conicité d'une tige droite | 1,1:1 (plus large au bout) | [1] (lu) | `ganoksin-sprue` |
| Place et largeur de la tige d'une bague | radiale, au bas de l'anneau (à l'opposé de la tête) ; diamètre au plus 75 % de la largeur de la face d'attache | [EST] (doc 24, F-13 : la tige restait sur le chant ou traversait la tête) | — |
| Section de la pièce à l'attache | épaisseur selon la normale × largeur la plus étroite (4 directions) | [EST] | — |
| Longueur | 6 mm par défaut, modifiable : aucune source ne donne de longueur | [EST] | — |
| Diamètres pratiqués | 3,2 à 4,8 mm pour des bagues (forum) : non utilisés, la section suit la pièce | [1] (lu) | `orchid-runner` |
| Réservoir (≥ 2 × la tige), arbre à 45° | **non faits** : forum seulement, et l'arbre se monte chez le fondeur | [1] / extrait | `orchid-sprue`, — |

### Pierre vue de dessus (A-18) — `render.rs`

| Fait | Valeur retenue | Repère | Sources |
|---|---|---|---|
| Dispersion B–G | diamant 0,044 ; corindon 0,018 ; béryl 0,014 ; spinelle 0,020 ; pyrope 0,022 ; almandin 0,027 ; zircone cubique 0,060 ; moissanite 0,104 ; topaze 0,014 ; tourmaline 0,017 ; péridot 0,020 | [2+] (lu) | `wiki-disp`, `24carat-disp` |
| Dispersion B–G | grossulaire (tsavorite) 0,020 ; quartz 0,013 | [1] (lu) ; **à vérifier** pour la tsavorite : hessonite 0,027, tsavorite 0,028 (extrait, doc 24, F-21), valeur gardée faute d'une seconde source lue | `wiki-disp` |
| Matières sans valeur | zircon, tanzanite, opale, chrysobéryl : une seule longueur d'onde | — | — |
| Indices par longueur d'onde | n ± dispersion / 2 autour de l'indice typique (rouge, vert, bleu) | [EST] (approximation linéaire) | — |
| Physique | Snell-Descartes, réflexion totale, Fresnel non polarisé | lois physiques | — |
| Éclairage de l'image | ciel clair au-dessus de l'horizon, cône sombre de 15° autour de l'œil (luminosité 0,12), fond noir | [EST] | — |

### Princesse à chevrons, radiant, tailles anciennes (A-21) — non fait

Faits relevés : 2, 3 ou 4 rangs de chevrons en « V » du pavillon d'une princesse [2+]
(`whiteflash-ags`, `gavin-chev`) ; radiant de 70 facettes, 25 à la couronne, 8 au rondiste,
37 au pavillon [1] (`skyjems`) ; taille européenne ancienne selon le GIA : table de 53 %
au plus, couronne de 40° au moins, demi-facettes inférieures de 60 % au plus, grande
colette [1] (extrait) ; taille ancienne de mine : qualitatif seulement (GIA, lu). **Aucun
angle de pavillon publié** pour les chevrons, le radiant ou les tailles anciennes : les
nombres de facettes ne suffisent pas à construire la pierre sans inventer ses angles.

### Cœur (A-22) — `mesh.rs`, `setting.rs`

Aucune valeur saisie : décalage de polygone (géométrie).

Sources de cette section (consultées le 2026-11-25) :

| Id | Source |
|---|---|
| `lf-ccom` | Légifrance, Code de commerce, livre VIII, titre III (garantie des métaux précieux), version du 2025-07-01 (lu) |
| `lf-186ter` | Légifrance, CGI, annexe III, art. 186 ter (lu par la première revue ; non relu par la seconde, doc 24) |
| `douane-champ` | douane.gouv.fr, *Champ d'application de la garantie des métaux précieux* (lu, mise à jour du 2025-12-11) |
| `douane-concord` | douane.gouv.fr, table de concordance CGI → Code de commerce (PDF, lu) |
| `douane-marque` | douane.gouv.fr, *Règles de marque pour la garantie des métaux précieux* (lu) |
| `douane-poincon` | douane.gouv.fr, *Faire marquer ou marquer vos ouvrages d'un poinçon de garantie* (lu) |
| `formlabs-specs` | Formlabs, *Design specifications* (Form 2, résine Clear, lu) |
| `ganoksin-sprue` | E. Bell, Ganoksin, *The Sprue System Design* (lu) |
| `orchid-runner` | Forum Orchid (Ganoksin), *Casting rings: ideal runner size* (lu) |
| `orchid-sprue` | Forum Orchid (Ganoksin), *Sprues and gates* (lu) |
| `wiki-disp` | Wikipedia (en), *Dispersion (optics)* (lu) |
| `24carat-disp` | 24carat.co.uk, *Dispersion* (lu) |
| `whiteflash-ags` | Whiteflash, *AGS princess cut grading* (lu) |
| `gavin-chev` | Brian Gavin, *Count the chevron facets of a princess cut diamond* (lu) |
| `skyjems` | Skyjems, *Encyclopedia: radiant cut* (lu) |
