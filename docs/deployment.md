# Déploiement personnel CapRover

Construire l'image localement pour générer les identifiants :
```sh
docker build -t babelfish .
read -rs -p 'Mot de passe (12 caractères minimum): ' PW; echo
printf '%s' "$PW" | docker run --rm -i babelfish setup admin
unset PW
```
Conserver le hash et le secret dans un gestionnaire de mots de passe. Scanner le QR code affiché dans le terminal, ou ajouter un compte TOTP manuel dans l'application d'authentification (secret Base32, SHA1, six chiffres, 30 secondes). Ne jamais committer ces valeurs.

CapRover : créer une app persistante, port HTTP interne 8080, volume /data, une seule instance. Activer HTTPS et forcer HTTPS avant d'exposer le service. Configurer BABEL_USER, BABEL_PASSWORD_HASH et BABEL_TOTP_SECRET dans les variables d'environnement, sans guillemets. Déployer via captain-definition. La configuration incomplète empêche le démarrage. /health ne révèle aucune donnée. Sessions persistantes de 30 jours dans SQLite (empreintes SHA-256 des jetons), cookies Secure/HttpOnly/SameSite Strict. Pas d'inscription ni récupération publique. Limitation globale des tentatives (3 secondes), rejet de réutilisation d'un code TOTP. Le redémarrage conserve la connexion mais pas l'exercice en cours. Les anciens cookies nécessitent une reconnexion unique. Le changement des identifiants invalide les sessions. Rotation : générer un nouveau secret et hash, mettre à jour les variables et redémarrer.

Les packs sont chargés au démarrage depuis /data/packs (fichiers .babel au premier niveau, images relatives), les deux packs intégrés sont initialisés sans écraser les fichiers existants. Progression SQLite /data/babelfish.sqlite, médias audio /data/audio. Sauvegarder le volume via snapshot cohérent ou arrêter le service avant copie. Les historiques TSV ne sont pas importés automatiquement.

Audio : Edge TTS non officiel, génération à la demande puis cache serveur. Nécessite Internet pour les nouvelles phrases. Pas de garantie de disponibilité, ni de fonctionnement hors connexion côté navigateur. Ne pas redistribuer les audios sans vérifier les conditions applicables. Interface HTML native sans build JS ; PWA, atelier, vidéo et dessin à venir. BABEL_INSECURE_LOCAL=1 uniquement pour test local HTTP, jamais sur VPS.

## QR code pour un compte existant
```sh
docker run --rm --env-file .env babelfish qr
```
Cette commande conserve le secret existant. Ne pas relancer setup pour un compte déjà configuré : setup génère un nouveau secret. Le QR est écrit sur stderr, les variables sur stdout. Ne pas partager le QR ni le journal de cette commande.


## Sauvegarde portable (ZIP)

Arrêter l'instance avant l'export et la restauration. Utiliser une image Babelfish contenant la commande `babelfish-backup`. Remplacer les noms de volumes et d'image ci-dessous par ceux du déploiement.

```sh
mkdir -p backups
docker run --rm --entrypoint babelfish-backup \
  -v babelfish-data:/data -v "$PWD/backups:/backup" \
  babelfish export /backup/babelfish.zip
docker run --rm --entrypoint babelfish-backup \
  -v "$PWD/backups:/backup:ro" babelfish check /backup/babelfish.zip
docker volume create babelfish-restored
docker run --rm --entrypoint babelfish-backup \
  -v babelfish-restored:/data -v "$PWD/backups:/backup:ro" \
  babelfish restore /backup/babelfish.zip
```

Configurer ensuite l'instance avec le nouveau volume et des identifiants valides. Garder l'ancien volume intact jusqu'à validation du fonctionnement.

L'archive versionnée contient les fichiers de packs, médias associés, métadonnées, tentatives/XP, maîtrise, objectifs et files d'apprentissage persistantes. Les sessions d'authentification, état TOTP, variables d'environnement et cache audio régénérable ne sont pas exportés. Les secrets placés manuellement dans les fichiers de packs ne sont pas détectés. L'archive n'est pas chiffrée : la conserver dans un emplacement privé. Limite de 2 Gio de contenu et 20 000 fichiers. La validation contrôle les chemins, tailles, empreintes SHA-256, tables et intégrité SQLite ; elle ne garantit pas la validité pédagogique ni syntaxique des packs. La restauration refuse tout volume non vide et ne fusionne pas les données. Ne jamais restaurer sur un volume utilisé par un serveur en cours d'exécution. En cas d'interruption brutale, conserver l'ancien volume et recommencer sur un volume neuf.

## Conversion des sous-titres chinois

L'import zh-TW utilise OpenCC localement avec le profil `s2twp.json` (traditionnel taïwanais et expressions régionales). Le paquet `opencc` est installé dans l'image Docker ; pour un serveur lancé directement sur Debian, installer `sudo apt install opencc`. Aucun appel à un service externe. Le texte original et les horodatages restent disponibles dans l'aperçu d'import. Relire les conversions contextuelles avant d'enregistrer : elles ne garantissent pas une adaptation parfaite du vocabulaire oral. Les autres langues et les packs déjà enregistrés restent inchangés. Le nettoyage générique du CLI ne réalise pas cette conversion.


## PWA et pratique hors connexion

Sur une instance HTTPS, installer Babelfish depuis le menu du navigateur compatible. L'installation et le téléchargement des parcours sont distincts : ouvrir Hors connexion, sélectionner un parcours et une langue, puis précharger les cartes. Attendre la confirmation avant de quitter le réseau. Les cartes de production, script et dictée sont disponibles dans cette version, avec leurs images et les audios de dictée. Limites : 100 cartes et 100 Mio de médias par préchargement. Les vidéos, tracés, tuiles et IME intégrés nécessitant le serveur restent en ligne ; utiliser les IME natifs hors connexion.

IndexedDB conserve les réponses, médias et tentatives sur l'appareil, sans chiffrement applicatif. Utiliser uniquement un appareil privé. Une déconnexion du serveur ne supprime pas automatiquement ces données ; le bouton Effacer les données locales supprime aussi les tentatives non synchronisées. Un navigateur peut évincer le stockage local. Les sauvegardes serveur ne comprennent que les tentatives déjà synchronisées.

La synchronisation s'effectue à l'ouverture de la page hors connexion et au retour du réseau pendant que cette page est ouverte, ou via le bouton Synchroniser. Une session valide est requise. Chaque tentative est identifiée par un UUID, et les reçus sont sauvegardés dans SQLite et dans les archives portables. Les cartes modifiées ou supprimées sont refusées sans effacer la tentative locale. Les tentatives anciennes ne remplacent pas une maîtrise plus récente. Les tentatives de plus de 90 jours sont refusées. La file adaptative en ligne reste indépendante.

## Vérification avant V1

- CI Rust, validation des packs et sauvegarde/restauration sur un volume neuf.
- Vérification Docker des dictionnaires Unihan et SKK.
- Test manuel sur PC et mobile : connexion, téléchargement, coupure réseau, dictée, fermeture et réouverture de la PWA, retour réseau, synchronisation répétée sans doublons.
- Vérifier le refus d'une carte modifiée et la conservation de la tentative locale.
- Vérifier les mises à jour du service worker, les quotas et l'effacement local.
- Tester les claviers virtuels et IME natifs dans les quatre langues.
- Contrôler les permissions du volume, HTTPS, sauvegardes privées et dépendances avant exposition.
- La refonte UI/UX et la validation complète de bout en bout restent des chantiers séparés.
