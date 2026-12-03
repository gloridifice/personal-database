<div align="center">

<img src="../frontend/public/library.svg" alt="Icône de Personal Database" width="64">

# Personal Database

</div>

<div align="center">

[English](../README.md) | [简体中文](zh-CN.md) | [日本語](ja-JP.md) | Français

</div>

Une application web locale et mono-utilisateur pour classer articles, liens, illustrations et fichiers dans des collections et des listes. L’interface est en chinois simplifié.

<p align="center">
  <img src="images/cover.jpg" alt="Personal Database affiche une liste de logiciels sous forme de cartes">
</p>

## Démarrage rapide

### Confier le déploiement à un agent

<details>
<summary>Afficher le texte à copier</summary>

Copiez ce texte dans un agent de programmation capable d’exécuter des commandes sur votre machine :

```text
Déploie https://github.com/gloridifice/game-assets-database.git sur cette machine.

Avant de commencer, pose-moi ces questions :
1. Où stocker la base de données et les pièces jointes ? Je peux indiquer un dossier ou un lecteur. (Par défaut : game-assets-database/ dans mon dossier personnel.)
2. Faut-il lancer le service automatiquement au démarrage de la machine ? (Par défaut : non.)
3. Y a-t-il une base de données existante à importer ? Si oui, demande-moi le chemin de son dossier de données. (Par défaut : aucune.)
4. Faut-il activer MCP, et avec quels droits ? (Par défaut : activé, avec les droits de lecture, d’écriture et de suppression.)

Attends que je réponde par numéro ou que je dise « garde les réglages par défaut », puis suis la documentation du dépôt pour compiler et configurer l’application. Limite l’accès à cette machine et n’écrase aucune donnée existante. Une fois le déploiement terminé, donne-moi l’URL locale et le dossier de données. Ne colle pas les jetons MCP dans la conversation.
```

</details>

### Installation

Installez la version stable de Rust et Node.js 24 (avec npm), puis exécutez ces commandes à la racine du dépôt :

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked
```

Ouvrez <http://127.0.0.1:4318/>. Appuyez sur `Ctrl+C` pour arrêter le serveur. L’application web ne dispose pas d’authentification par compte : ne l’exposez pas sur Internet.

### Mise à jour

Arrêtez le serveur et sauvegardez l’ensemble du répertoire de données (`data/` par défaut), pièces jointes comprises. Conservez ce répertoire lors de la mise à jour du code, puis relancez les commandes d’installation.

## Fonctionnalités

- Ajoutez une fiche à plusieurs listes d’une collection, réutilisez les auteurs d’une collection à l’autre et recherchez par titre, description, étiquette ou alias multilingue.
- Parcourez les cartes standard et les cartes d’illustration dans une grille en mosaïque, ou consultez les couvertures et les détails des résultats de recherche un par un.
- Prévisualisez les pièces jointes compatibles à la demande, choisissez une image de couverture et téléchargez les fichiers d’origine.
- Consultez le nombre d’étoiles et le dernier commit de la branche par défaut des dépôts publics GitHub associés.
- Restaurez les collections, listes et fiches depuis la corbeille, ou supprimez-les définitivement après avoir vérifié les conséquences.
- Connectez un client MCP local à la même bibliothèque avec des droits de lecture, d’écriture ou de suppression.

## Compilation depuis les sources

Avec les mêmes prérequis, compilez d’abord l’interface, puis le serveur Rust en mode release :

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release
```

Lancez l’exécutable du serveur depuis la racine du dépôt pour qu’il trouve `frontend/dist/`.

## Licence

Le dépôt ne contient pas de licence couvrant l’ensemble du projet. Pour les composants intégrés, consultez les [mentions d’Astryx](../frontend/vendor/astryx/THIRD_PARTY_NOTICES) et la [notice de Motion UI](../frontend/vendor/motion-ui/NOTICE).

## Développement

- [Développement, tests et données locales](../doco/development.md)
- [Architecture](../doco/architecture.md) et [fonctionnement de la bibliothèque](../doco/specs/personal-library.md)
- [Configuration et droits MCP](../doco/specs/mcp.md) et [guide du client MCP](../skills/personal-database-mcp/SKILL.md)
