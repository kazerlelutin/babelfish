# Babelfish

Application personnelle de pratique écrite du chinois traditionnel, du japonais, du coréen et du thaï. Aucun français, anglais ou romanisation dans les exercices.

## MVP terminal
Rust stable. Pour l'audio local facultatif : installer `espeak-ng` (qualité variable selon la langue).

```sh
cargo run -- validate packs/starter.babel
cargo run -- practice packs/starter.babel ja
cargo run -- practice packs/starter.babel th
cargo run -- stats
cargo test
```

Langues : zh-TW, ja, ko, th. Utiliser les méthodes de saisie du système. Pendant une session, /? affiche les commandes sous forme symbolique, /zh-TW, /ja, /ko, /th révèlent une traduction, /1 révèle le premier caractère, /audio lit la réponse, /skip passe, /quit termine. Les scores sont enregistrés dans progress.tsv (ou BABELFISH_PROGRESS).

Le MVP utilise des pictogrammes Unicode comme contexte visuel, un journal TSV et une correction par variantes exactes. Vidéos, archives .babelpack, SQLite et répétition espacée sont des évolutions prévues.

## Interface GTK4

Depuis la racine du dépôt :

```sh
sudo apt install libgtk-4-dev pkg-config espeak-ng
cargo run --features desktop --bin babelfish-desktop
```

Sélection des packs intégrés ou ouverture d'un fichier .babel local. Bouton audio et vitesse réglable. Les cartes de dictée et d'écriture ont un audio gratuit. Les exercices script sont pour l'instant des transcriptions au clavier, pas des tracés manuscrits. L'image locale est optionnelle (chemin relatif au pack). Les packs importés ne sont pas copiés ni mémorisés. Le CLI reste utilisable avec cargo run. Les réponses sont comparées en NFC, sans romanisation. Les voix eSpeak peuvent être ambiguës pour les caractères isolés.

## Web / VPS

Voir [déploiement CapRover](docs/deployment.md). Serveur Rust Axum, SQLite, compte unique avec mot de passe Argon2id et TOTP, audio neuronal mis en cache. Dockerfile fourni.


## Roadmap pédagogique

- V0.7.4 : mode Apprentissage avec découverte non notée avant restitution des cartes inconnues ou en difficulté ; langue cible mise en évidence pendant les révisions mixtes.
- V0.7.5 : clavier virtuel facultatif, en priorité PC. Clavier thaï Kedmanee, hangul avec composition des syllabes, kana et signes japonais ; pour le chinois traditionnel, étudier une méthode de saisie avec composition et candidats (zhuyin notamment). Ne pas limiter les réponses aux caractères proposés, ni afficher de romanisation dans les exercices. Conserver la saisie native, le curseur, les IME et les raccourcis ; ne pas pénaliser l'usage du clavier.
- V0.7.6 : parcours progressifs par langue, médias originaux réutilisables, catalogue des SVG embarqués, découverte éditoriale explicite et répétition différée des nouveaux mots.
- V0.8 : PWA, préchargement et pratique hors ligne.

Le mode Apprentissage présente les variantes acceptées et permet d'écouter le mot avant de passer à l'exercice. La découverte seule n'attribue ni XP ni maîtrise ; la restitution utilise les règles habituelles. La première restitution guidée reste un exercice de consolidation, non une preuve de maîtrise durable. Les révisions espacées restent nécessaires.

### Clavier virtuel V0.7.5

Claviers facultatifs thaï (Kedmanee), coréen (composition hangul) et japonais (kana). Préférence locale, changement de langue automatique, respect de la sélection et des IME natifs. Le chinois traditionnel conserve l'IME du système ; une composition zhuyin avec dictionnaire de candidats et un véritable moteur kana-kanji restent à ajouter. Aucun clavier ne dépend de la réponse attendue.

### V0.7.8 — Sessions adaptatives

Le mode Apprendre sélectionne au maximum quatre notions comportant des cartes inédites, conserve leur ordre éditorial et complète avec les cartes faibles arrivées à échéance. La cible de douze cartes n'est pas une limite stricte pour les groupes de nouvelles notions. Une carte difficile peut être ajoutée une fois en fin de session si deux cartes intermédiaires restent disponibles. La file et le curseur sont persistés par pack et langue dans SQLite ; la carte en cours peut être recommencée après interruption. Les autres modes restent inchangés. La progression et les XP de chaque réponse validée sont enregistrés atomiquement avec l'avance du curseur.
