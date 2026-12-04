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
