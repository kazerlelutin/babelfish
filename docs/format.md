# Format .babel v1
UTF-8. Première ligne significative : @babel 1. Deuxième : @id IDENTIFIANT. Sections [identifiant] uniques. Les identifiants sont ASCII alphanumériques, point, tiret ou underscore. Lignes vides et commentaires # ignorés. Chaque section possède un seul context (pictogramme) et au moins une réponse par langue zh-TW, ja, ko, th. Répéter une clé pour une variante acceptée. Pas de lettres ASCII dans les contenus pédagogiques (garde-fou imparfait, relecture nécessaire). Pas de normalisation Unicode actuellement. Les espaces externes et la ponctuation finale sont ignorés par le correcteur. Les phrases restent ambiguës en contexte visuel : les variantes doivent être enrichies manuellement.

## Progression
TSV local : timestamp Unix, pack, carte, langue, XP, coût des aides, erreurs. 10 XP, traduction -3, premier caractère -2, audio -1, erreur -2. Une aide répétée ne coûte qu'une fois. Abandon = 0 XP. Pas de synchronisation.

## Suite
GTK4 et IME, images locales, dictée, voix interchangeables, vidéos locales et YouTube embarqué avec transcription fournie, import SRT/VTT, archive .babelpack, SQLite, normalisation NFC, suivi par compétence, révisions espacées.
