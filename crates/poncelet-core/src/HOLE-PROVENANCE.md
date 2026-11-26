# Provenance des tables de perçage de `poncelet-core` (`hole_std.rs`)

> Licence de ce document : CC-BY-4.0. Statut : **tables relues par un humain le
> 2026-11-26** (`TABLES_REVIEWED = true`), révision 3 (`TABLES_REVISION`).

## Historique

- **Révision 1** (lot E, puis K3) : valeurs écrites **de mémoire** par un agent IA, sans
  aucune source. Le code le disait (`TABLES_REVIEWED = false`).
- **Révision 2** (2026-11-18) : corrections d'après une vérification ligne à ligne
  **pré-remplie par une IA** (Claude) à partir de sources web citées ci-dessous. Ce n'est
  **pas** la relecture humaine contre la norme : `TABLES_REVIEWED` restait `false`.
- **Révision 3** (2026-11-26) : **relecture humaine**. Le mainteneur a validé les résultats
  de la fiche de vérification (`resultats-verification-2026-11-18`, hors dépôt) pour toutes
  les tailles de M2 à M24 et les quatre colonnes : `TABLES_REVIEWED = true`. Aucune valeur
  ne change.

## Règles suivies (doc 05 §3)

- Les dimensions normalisées sont des **faits** ; ni texte, ni tableau, ni figure des
  normes ne sont reproduits, seulement les quelques cotes utiles au perçage.
- Chaque valeur n'est qu'une **proposition** : le perçage la prend quand le champ est vide,
  l'utilisateur la remplace (`cbore_diameter`, `cbore_depth`, `csink_diameter`).

## Sources (consultées le 2026-11-18)

| Id | Source | URL | Colonnes |
|---|---|---|---|
| `is-1821` | IS 1821:1987 (norme indienne des trous de passage, alignée sur ISO 273), Public.Resource.Org | <https://law.resource.org/pub/in/bis/S01/is.1821.1987.pdf> | passages fin / moyen / large |
| `din-tb` | Aperçu public d'un DIN-Taschenbuch (Beuth) : DIN 974-1, ISO 15065, DIN 74 | <https://api.pageplace.de/preview/DT0400.9783410231622_A34075842/preview-9783410231622_A34075842.pdf> | Ø lamage, Ø fraisure ISO 15065, Ø fraisure DIN 74 F |
| `iso4762-1997` | ISO 4762:1997, extrait public | <https://cdn.standards.iteh.ai/samples/24643/ff479778e7af4f3eb742ad5ca38881f2/ISO-4762-1997.pdf> | `k` max = `d`, M14 « à éviter » |
| `fuller-10642` | Fuller Fasteners, ISO 10642 | <https://fullerfasteners.com/tech/iso-10642-specifications-hex-socket-countersunk-head-screws/> | Ø de tête théorique ISO 10642 |

## Colonnes

### Passages (ISO 273)

Séries fine / moyenne / large : **conformes** à `is-1821` pour M2 à M24. Inchangées.

### Lamages (DIN 974-1)

- Série : **DIN 974-1, Reihe 1** (vis ISO 4762, ISO 1207, DIN 7984… sans rondelle).
- **Écart corrigé** : M2, M2,5 et M3 venaient d'une table de site marchand (4,3 ; 5,0 ;
  6,0) ; la norme donne **4,4 ; 5,5 ; 6,5** (`din-tb`). M4 à M24 : conformes.

### Profondeur de lamage

- DIN 974-1 **ne fixe aucune profondeur** (« Werte sind jedoch nicht festgelegt »,
  `din-tb`). La pratique d'atelier est `k` + 0,4 à 0,8 mm, plus l'épaisseur d'une rondelle
  s'il y en a une.
- **Règle retenue** : `k` + 0,5 mm (`CBORE_DEPTH_ALLOWANCE`), milieu de la plage
  `k` + 0,4 à 0,6 proposée par la fiche : la tête reste légèrement sous la face. Avant :
  `k` seul (tête affleurante).
- `k` = hauteur de tête max d'ISO 4762 = `d` : confirmé (`iso4762-1997`) de M2 à M24
  sauf **M18 et M22, absentes d'ISO 4762** (DIN 912 seulement) : leur `k = d` **n'est pas
  sourcé**.

### Fraisures à 90°

La colonne unique de la révision 1 **mélangeait deux familles de vis**. Elle est séparée
en deux colonnes, choisies par la famille de tête (`csink_head` du perçage) :

| Taille | ISO 15065 (têtes ISO 7721 : ISO 2009, ISO 7046) | DIN 74 forme F (vis CHC ISO 10642) | Révision 1 |
|---|---|---|---|
| M2 | 4,4 | — | 4,6 |
| M2,5 | 5,5 | — | 5,7 |
| M3 | 6,3 | 6,94 | 6,5 |
| M4 | 9,4 | 9,18 | 8,6 |
| M5 | 10,4 | 11,47 | 10,4 |
| M6 | 12,6 | 13,71 | 12,4 |
| M8 | 17,3 | 18,25 | 16,4 |
| M10 | 20,0 | 22,73 | 20,4 |
| M12 | — | 27,21 | 26,88 |
| M14 | — | 31,19 | — |
| M16 | — | 33,99 | 33,6 |
| M20 | — | 40,71 | 40,32 |

- ISO 15065 : valeur **minimale** de la plage tabulée (M3 : 6,3 – 6,5 ; M5 : 10,40 –
  10,65 ; M8 : max 17,55…), `din-tb`.
- DIN 74 F, `din-tb`. Les valeurs M12, M16 et M20 de la révision 1 (26,88 ; 33,6 ; 40,32)
  étaient le Ø de tête **théorique** max d'ISO 10642 (`fuller-10642`), pas le Ø de
  fraisure normalisé.
- M14 : DIN 74 F donne 31,19, mais la taille est « à éviter » dans ISO 4762
  (`iso4762-1997`) ; gardée parce que le perçage la propose déjà en passage et en lamage.
- M18, M22, M24 : pas de fraisure 90° normalisée pour ces familles (ISO 10642 s'arrête à
  M20).
- **Famille par défaut** : ISO 10642 (`CsinkHead::DEFAULT`). C'est la famille annoncée
  depuis le lot K3 (« fraisure, tête fraisée ISO 10642 »), cohérente avec le lamage pour
  vis CHC ISO 4762. Les têtes ISO 2009 / ISO 7046 se choisissent dans le dialogue
  (« Tête de vis fraisée ») ou par `csink_head = "iso7721"`.

## Conséquence pour les documents existants

Un perçage dont les champs sont vides prend les nouvelles propositions à la reconstruction :
lamage plus profond de 0,5 mm, Ø de lamage M2 à M3 et Ø de fraisure modifiés (une fraisure
sans `csink_head` suit désormais DIN 74 F). Les valeurs saisies ne changent pas.

## À faire valider par un humain

- [x] Relecture des quatre colonnes contre ISO 273, DIN 974-1, ISO 15065 et DIN 74 :
      résultats de la fiche validés le 2026-11-26 (`TABLES_REVIEWED = true`).
- [ ] `k` de M18 et M22 (DIN 912) : tailles absentes d'ISO 4762, `k = d` toujours sans
      source primaire.
- [x] Règle de profondeur `k` + 0,5 mm : validée avec la fiche le 2026-11-26.
