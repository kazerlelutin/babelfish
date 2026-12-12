# Format Babelfish v1

Fichiers UTF-8, éditables à la main. Les lignes vides et commentaires commençant par # sont ignorés. Les champs sont écrits sur une seule ligne.

```text
@babel 1
@id example.water
@title 水

[water]
kind: production
concept: food.water
context: 💧
image: builtin/water.svg
zh-TW: 水
ja: みず
ja: 水
ko: 물
th: น้ำ
```

Les identifiants de pack et de carte utilisent les lettres ASCII, chiffres, point, tiret et underscore. Garder les identifiants stables pour conserver la progression. Le titre est facultatif (160 caractères). Chaque carte doit avoir au moins une réponse ; les variantes répètent le champ de langue. Langues : zh-TW, ja, ko, th. Les lettres ASCII sont interdites dans les réponses et le contexte.

## Types

| kind | Fonction |
| --- | --- |
| production | Écrire à partir du contexte visuel (texte ou image requis). |
| dictation | Écouter puis écrire. |
| script | Saisie de caractères. |
| discovery | Découverte sans notation. |
| recognize | Choisir une réponse parmi 2 à 24 tuiles. |
| compose | Assembler 2 à 24 tuiles, chacune utilisée au plus une fois. |
| trace | Tracer un caractère selon un modèle ordonné. |
| video | Transcrire un extrait YouTube. |

Le type par défaut est production. Les cartes recognize, compose et trace sont monolingues. Les tuiles sont répétées avec tile: ; au moins une variante doit pouvoir être formée. Pour trace, répéter stroke: x,y x,y ; coordonnées de 0 à 1000, 2 à 128 points par trait, maximum 32 traits, une seule réponse. Pour video, youtube: identifiant de 11 caractères, start: et end: secondes entières, fin strictement supérieure au début.

## Médias et pédagogie

image: chemin relatif au dossier des packs, sans segment . ou .. ; les illustrations embarquées utilisent builtin/. image_brief: description facultative (1000 caractères) réservée aux cartes ayant une image attendue.

concept: identifiant stable de notion (160 caractères maximum). skill: recognition, listening, writing, handwriting ou context ; sinon déduit du type. stage: discovery, vocabulary, comprehension, transcription, production, review.

La maîtrise est enregistrée par pack/carte/langue et par notion/langue/compétence. Les cartes sans média attendu disponible sont exclues de la pratique web. Les réponses sont comparées en NFC après suppression des espaces périphériques et de la ponctuation finale usuelle.

## Validation

```sh
cargo run -- validate packs/starter.babel
```

Les variantes acceptées et les médias restent à contrôler pédagogiquement. Les fichiers vidéo ne sont pas inclus dans les packs ; seul leur identifiant YouTube et leur intervalle sont stockés.
