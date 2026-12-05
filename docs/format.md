# Format .babel v1
UTF-8. Première ligne significative : @babel 1. Deuxième : @id IDENTIFIANT. Sections [identifiant] uniques. Les identifiants sont ASCII alphanumériques, point, tiret ou underscore. Lignes vides et commentaires # ignorés. Chaque section possède un seul context (pictogramme) et au moins une réponse dans une des langues zh-TW, ja, ko, th. Répéter une clé pour une variante acceptée. Pas de lettres ASCII dans les contenus pédagogiques (garde-fou imparfait, relecture nécessaire). Comparaison Unicode NFC. Les espaces externes et la ponctuation finale sont ignorés par le correcteur. Les phrases restent ambiguës en contexte visuel : les variantes doivent être enrichies manuellement.

## Progression
TSV local : timestamp Unix, pack, carte, langue, XP, coût des aides, erreurs. 10 XP, traduction -3, premier caractère -2, audio -1, erreur -2. Une aide répétée ne coûte qu'une fois. Abandon = 0 XP. Pas de synchronisation.

## Suite
GTK4 et IME, images locales, dictée, voix interchangeables, vidéos locales et YouTube embarqué avec transcription fournie, import SRT/VTT, archive .babelpack, SQLite, normalisation NFC, suivi par compétence, révisions espacées.

## Extensions v1 (GTK)

`kind: production` (défaut), `kind: dictation` ou `kind: script`. Les deux derniers utilisent le son comme consigne, sans malus audio. Une carte peut ne contenir qu'une langue. `image: assets/rice.png` permet une image relative au fichier pack. Le CLI ne rend pas les images. La normalisation NFC est utilisée pour la comparaison ; elle ne corrige pas toutes les variantes orthographiques. Le premier indice affiche un graphème Unicode. Les médias vidéo et le dessin manuscrit restent à implémenter.

## Parcours vidéo web

Une carte `kind: video` est monolingue et doit contenir `youtube: ID` (11 caractères), `start: 12`, `end: 18` en secondes et les variantes de transcription relues. Les cartes sont présentées dans l'ordre du pack. Le lecteur YouTube embarqué permet de rejouer le segment, sans import automatique de sous-titres. La vidéo doit autoriser l'intégration. Le CLI et GTK ne lisent pas les vidéos. Ne pas publier de transcription non autorisée. Les identifiants et temps doivent être vérifiés avant publication.

Les 12 illustrations SVG originales de starter.food sont intégrées au serveur et utilisées même si le pack historique est déjà sur le volume. Les images personnalisées PNG/JPEG/WebP restent prioritaires. Les SVG externes ne sont pas acceptés.

## Atelier web

Accessible depuis l'accueil. Création, import, édition et export .babel ; validation serveur, prévisualisation des cartes et formulaire d'ajout. L'identifiant d'un pack existant est immuable pour préserver les statistiques ; conserver aussi les identifiants de cartes. Enregistrement atomique et contrôle de révision. Les packs sont immédiatement disponibles sans redémarrage. Modifier un pack interrompt les exercices actifs de ce pack. Les images PNG/JPEG/WebP (2 Mio) sont stockées dans assets/ par empreinte. Préparer les audios après enregistrement, une première variante par langue et carte ; le navigateur lance les demandes séquentiellement, peut les interrompre entre deux fichiers et afficher les erreurs. Aucun audio n'est régénéré si le cache existe. L'atelier ne fournit pas de recherche de médias externes, d'import de sous-titres ou d'édition visuelle bidirectionnelle complète. Export .babel seul, médias à sauvegarder séparément.
