# Babelfish

Application personnelle de pratique écrite du chinois traditionnel, du japonais, du coréen et du thaï. Aucun français, anglais ou romanisation dans les exercices.

## MVP terminal
Rust stable, sans dépendance Cargo. Pour l'audio local facultatif : installer `espeak-ng` (qualité variable selon la langue).

```sh
cargo run -- validate packs/starter.babel
cargo run -- practice packs/starter.babel ja
cargo run -- practice packs/starter.babel th
cargo run -- stats
cargo test
```

Langues : zh-TW, ja, ko, th. Utiliser les méthodes de saisie du système. Pendant une session, /? affiche les commandes sous forme symbolique, /zh-TW, /ja, /ko, /th révèlent une traduction, /1 révèle le premier caractère, /audio lit la réponse, /skip passe, /quit termine. Les scores sont enregistrés dans progress.tsv (ou BABElFISH_PROGRESS, voir code pour le nom exact).

Le MVP utilise des pictogrammes Unicode comme contexte visuel, un journal TSV et une correction par variantes exactes. GTK4, images externes, vidéos, archives .babelpack, SQLite, normalisation Unicode et répétition espacée sont des évolutions prévues.
