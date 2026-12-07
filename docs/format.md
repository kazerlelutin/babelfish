# Format .babel v1
UTF-8. Première ligne significative : @babel 1. Deuxième : @id IDENTIFIANT. Sections [identifiant] uniques. Les identifiants sont ASCII alphanumériques, point, tiret ou underscore. Lignes vides et commentaires # ignorés. Chaque section possède un seul context (pictogramme) et au moins une réponse dans une des langues zh-TW, ja, ko, th. Répéter une clé pour une variante acceptée. Pas de lettres ASCII dans les contenus pédagogiques (garde-fou imparfait, relecture nécessaire). Comparaison Unicode NFC. Les espaces externes et la ponctuation finale sont ignorés par le correcteur. Les phrases restent ambiguës en contexte visuel : les variantes doivent être enrichies manuellement.

## Progression
TSV local : timestamp Unix, pack, carte, langue, XP, coût des aides, erreurs. 10 XP, traduction -3, premier caractère -2, audio -1, erreur -2. Une aide répétée ne coûte qu'une fois. Abandon = 0 XP. Pas de synchronisation.

## Suite
GTK4 et IME, images locales, dictée, voix interchangeables, vidéos locales et YouTube embarqué avec transcription fournie, import SRT/VTT, archive .babelpack, SQLite, normalisation NFC, suivi par compétence, révisions espacées.

## Extensions v1 (GTK)

`kind: production` (défaut), `kind: dictation` ou `kind: script`. Les deux derniers utilisent le son comme consigne, sans malus audio. Une carte peut ne contenir qu'une langue. `image: assets/rice.png` permet une image relative au fichier pack. Le CLI ne rend pas les images. La normalisation NFC est utilisée pour la comparaison ; elle ne corrige pas toutes les variantes orthographiques. Le premier indice affiche un graphème Unicode. Les médias vidéo et le dessin manuscrit restent à implémenter.

## Parcours vidéo web

Une carte `kind: video` peut contenir plusieurs langues et doit contenir `youtube: ID` (11 caractères), `start: 12`, `end: 18` en secondes et les variantes de transcription relues. Les cartes sont présentées dans l'ordre du pack. Le lecteur YouTube embarqué permet de rejouer le segment, sans import automatique de sous-titres. La vidéo doit autoriser l'intégration. Le CLI et GTK ne lisent pas les vidéos. Ne pas publier de transcription non autorisée. Les identifiants et temps doivent être vérifiés avant publication.

Les 12 illustrations SVG originales de starter.food sont intégrées au serveur et utilisées même si le pack historique est déjà sur le volume. Les images personnalisées PNG/JPEG/WebP restent prioritaires. Les SVG externes ne sont pas acceptés.

## Atelier web

Accessible depuis l'accueil. Création, import, édition et export .babel ; validation serveur, prévisualisation des cartes et formulaire d'ajout. L'identifiant d'un pack existant est immuable pour préserver les statistiques ; conserver aussi les identifiants de cartes. Enregistrement atomique et contrôle de révision. Les packs sont immédiatement disponibles sans redémarrage. Modifier un pack interrompt les exercices actifs de ce pack. Les images PNG/JPEG/WebP (2 Mio) sont stockées dans assets/ par empreinte. Préparer les audios après enregistrement, une première variante par langue et carte ; le navigateur lance les demandes séquentiellement, peut les interrompre entre deux fichiers et afficher les erreurs. Aucun audio n'est régénéré si le cache existe. L'atelier ne fournit pas de recherche de médias externes, d'import de sous-titres ou d'édition visuelle bidirectionnelle complète. Export .babel seul, médias à sauvegarder séparément.

## Parcours pédagogiques v1

Une carte peut déclarer une étape facultative : `stage: discovery`, `vocabulary`, `comprehension`, `transcription`, `production` ou `review`. Les cartes sont toujours exécutées dans l'ordre du fichier ; une étape est une indication pédagogique et visuelle, pas un nouveau type d'exercice ni un prérequis automatique.

Dans l'atelier, importer un fichier SRT ou WebVTT UTF-8 (512 Kio, 1000 cues maximum), indiquer un ID YouTube et une langue, sélectionner les extraits puis les ajouter au brouillon. Les identifiants sont dérivés de la vidéo et des temps originaux en millisecondes. Les doublons d'identifiant sont ignorés. Les temps de début sont arrondis à la seconde inférieure, les fins à la seconde supérieure pour le lecteur actuel. Les balises, les lettres ASCII et les indications de locuteur écrites en lettres latines doivent être retirées manuellement. Les lignes d'une même cue sont jointes par un espace. Relire les transcriptions et vérifier les intervalles avant de sauvegarder. Pas de récupération automatique de sous-titres depuis YouTube, ni de vérification automatique des droits ou de l'intégration. Utiliser uniquement des sous-titres que l'on est autorisé à employer.

Exemple de structure : des cartes production avec images (stage vocabulary), puis des cartes vidéo (stage transcription), puis de nouvelles cartes de production et de révision. Les autres étapes restent des annotations tant que leurs types d'exercices spécifiques ne sont pas implémentés.

## Exercices d'écriture (web)

`kind: trace` : une seule langue et réponse, lignes `stroke: 150,500 850,500` (coordonnées entières normalisées 0–1000, un trait par ligne). La correction compare le nombre, l'ordre, la direction et la géométrie des traits avec une tolérance fixe. Le modèle visuel coûte 2 XP. Ce n'est pas un moteur OCR ni un modèle exhaustif de calligraphie. Le modèle est fourni au navigateur et peut être inspecté par un utilisateur technique, comme les ressources pédagogiques. 

`kind: recognize` : une langue et 2–24 lignes `tile:` contenant la réponse et des distracteurs. `kind: compose` : une langue et des tuiles dont une combinaison ordonnée forme une variante acceptée ; chaque tuile est utilisable une fois. Les tuiles sont mélangées par le serveur. Les trois modes utilisent l'audio comme consigne gratuite. Les tuiles composent une chaîne Unicode, sans moteur de composition jamo. Le pack starter.glyphs contient des modèles originaux simples, à vérifier pédagogiquement. Les nouveaux modes interactifs sont web uniquement ; le CLI et GTK ne présentent pas leurs contrôles dédiés.

## Titres et sous-titres multilingues

`@title` est facultatif, après `@id`, avant les cartes (160 caractères maximum). Il est modifiable sans changer les identifiants de progression. Dans l’atelier, importer les sous-titres d’une autre langue pour la même vidéo en mode association : un chevauchement unique d’au moins 65 % (rapport à la durée maximale des deux intervalles) est nécessaire. Vérifier les associations, notamment les découpages différents ; les passages non associés ne sont pas ajoutés automatiquement. Les autres langues deviennent des réponses de pratique et des indices, pas des pistes de sous-titres incrustées au lecteur YouTube.

## Illustrations à produire

Une carte peut déclarer `image_brief: Un verre d’eau sur fond neutre` (description de production, non affichée pendant la pratique) et un chemin `image: pending/mon.pack/card.123.png` qui n’existe pas encore. Le parser autorise cette référence et l’atelier détecte les fichiers absents. La modale permet de choisir ou déposer une image, ou de renseigner la description pour la produire plus tard. Le fichier texte des médias manquants contient le nom attendu (`identifiant-de-carte.png`) et la description. L’import groupé associe les fichiers par nom sans extension (PNG/JPEG/WebP), en les stockant via le mécanisme existant par empreinte. Enregistrer ensuite le brouillon. Les références manquantes ne bloquent pas la sauvegarde : ne pas utiliser en pratique les cartes dont la consigne visuelle est encore absente. La modale peut modifier les cartes existantes ; les annotations textuelles libres dans le bloc remplacé ne sont pas conservées. Les images téléversées mais non enregistrées peuvent rester sur le volume.
