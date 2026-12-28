<div align="center">

<img src="docs/icone.png" width="96" alt="">

# ArloTV

**Un lecteur IPTV pour Windows et macOS, sobre et léger.**<br>
Un seul fichier à télécharger, rien d'autre à installer.

[![Dernière version](https://img.shields.io/github/v/release/Arlonium/ArloTV?label=version&color=ff6a4d)](https://github.com/Arlonium/ArloTV/releases/latest)
[![Construction](https://github.com/Arlonium/ArloTV/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/Arlonium/ArloTV/actions/workflows/release.yml)

### Télécharger pour [Windows](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.exe) ou [macOS](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.dmg)

Windows 10 ou 11, 64 bits · macOS 12 ou plus récent, Apple Silicon ou Intel

<img src="docs/direct.png" width="820" alt="Le direct : liste des chaînes à gauche, vidéo à droite, programme en cours et programmes suivants dessous">

</div>

> [!IMPORTANT]
> ArloTV est un lecteur. Il ne fournit aucune chaîne, aucun film et aucun lien : tu apportes ta propre playlist, et tu
> dois avoir le droit de regarder ce qu'elle contient. Les chaînes et les affiches des captures sont inventées.

## Ce qu'il fait

- **Deux façons de se connecter** : un compte Xtream Codes, ou une playlist M3U (lien ou fichier).
- **Direct** : guide des programmes, favoris, recherche, changement de chaîne au clavier.
- **Films et séries** : une grille d'affiches, et la fiche ne s'ouvre qu'au clic. La lecture reprend où tu l'avais
  laissée, et l'épisode suivant s'enchaîne.
- **Lecture** : pistes audio et sous-titres, plein écran, mini-fenêtre toujours visible, mode sans bandes noires.
- **Coupures** : si le flux s'interrompt, ArloTV se reconnecte tout seul.
- **Mises à jour** : ArloTV te prévient quand une version plus récente existe, et l'installe si tu acceptes.

<table>
  <tr>
    <td><img src="docs/films.png" alt="La grille des films, sur toute la largeur"></td>
    <td><img src="docs/fiche.png" alt="La fiche d'un film ouverte à droite de la grille"></td>
  </tr>
</table>

## Démarrer

### Windows

1. Télécharge [ArloTV.exe](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.exe) et mets-le dans un
   dossier à toi, par exemple `Documents`. La mise à jour a besoin de pouvoir y écrire.
2. Ouvre-le. L'exe n'est pas signé : si Windows affiche « Windows a protégé votre ordinateur », clique sur
   **Informations complémentaires**, puis sur **Exécuter quand même**.

### macOS

1. Télécharge [ArloTV.dmg](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.dmg), ouvre-le et glisse
   ArloTV dans **Applications**. Depuis un autre dossier, la mise à jour peut être impossible.
2. Ouvre ArloTV. L'app n'est pas signée par un compte développeur Apple : macOS la bloque la première fois. Va dans
   **Réglages Système > Confidentialité et sécurité**, descends jusqu'à ArloTV et clique sur **Ouvrir quand même**.

Entre ensuite ton compte Xtream ou ton lien M3U. Un lien qui contient `get.php` est reconnu comme un compte Xtream.

## Raccourcis

| Touche | Direct | Film ou épisode |
| --- | --- | --- |
| <kbd>Espace</kbd> | Pause | Pause |
| <kbd>↑</kbd> <kbd>↓</kbd> | Chaîne précédente, suivante | Volume |
| <kbd>←</kbd> <kbd>→</kbd> | | Reculer, avancer de 10 s |
| <kbd>0</kbd> à <kbd>9</kbd> | Aller à un numéro de chaîne | |
| <kbd>L</kbd> | Afficher ou masquer la liste | |
| <kbd>+</kbd> <kbd>-</kbd> | Volume | Volume |
| <kbd>M</kbd> | Couper le son | Couper le son |
| <kbd>Z</kbd> | Remplir sans bandes noires | Remplir sans bandes noires |
| <kbd>F</kbd> ou <kbd>F11</kbd> | Plein écran | Plein écran |
| <kbd>Échap</kbd> | Quitter le plein écran | Quitter le plein écran, puis le film |

<kbd>Ctrl</kbd> + <kbd>F</kbd>, ou <kbd>⌘</kbd> + <kbd>F</kbd> sur Mac, place le curseur dans la recherche.

## Léger

La vidéo est décodée par la carte graphique et affichée par [mpv](https://mpv.io), sans navigateur embarqué. Mesuré sur
un PC sous Windows 11 et sur un Mac Apple Silicon :

| | Windows | macOS |
| --- | --- | --- |
| Lecture en 1080p à 50 images/s | 9 à 10 % d'un cœur, environ 290 Mo | 14 à 15 % d'un cœur, environ 540 Mo |
| Grille de films, sans lecture | 0,1 % d'un cœur, environ 210 Mo | 0,3 % d'un cœur, environ 290 Mo |

Sur Mac, les chaînes entrelacées (1080i) sont décodées par le processeur : compte 40 à 50 % d'un cœur.

## Tes données

- Tes identifiants et ton catalogue sont chiffrés et liés à ta session : par Windows (DPAPI), ou sur Mac avec une clé
  gardée dans ton trousseau. Ils restent sur ton ordinateur et ne sont envoyés qu'à ton serveur.
- Beaucoup de serveurs IPTV sont en `http://`, sans chiffrement : dans ce cas, tes identifiants circulent en clair entre
  toi et ce serveur, comme avec n'importe quel lecteur.
- Au lancement, ArloTV demande à GitHub le numéro de la dernière version. Pas de statistiques, pas de compte.
- Une mise à jour n'est installée que si son empreinte SHA-256 correspond à celle donnée par GitHub.

Pour tout effacer :

- Windows : supprime les dossiers `%APPDATA%\ArloTV` et `%LOCALAPPDATA%\ArloTV`.
- macOS : supprime les dossiers `~/Library/Application Support/ArloTV` et `~/Library/Caches/ArloTV`, puis l'élément
  `ArloTV` dans Trousseaux d'accès.

## Construire

Il faut [Rust](https://rustup.rs), et les outils de compilation C++ de Visual Studio sous Windows ou Xcode sous macOS.

```sh
cargo test
cargo build --release
```

L'exe est dans `target\release\ArloTV.exe`. Sur Mac, `./macos/dmg.sh` construit l'app complète pour les deux
processeurs, dans `target/ArloTV.dmg` (`rustup target add aarch64-apple-darwin x86_64-apple-darwin` d'abord). libmpv est
déjà dans le dépôt.

| Fichier | Rôle |
| --- | --- |
| `src/app.rs` | État et logique de l'application |
| `src/ui.rs` | Écrans, avec [egui](https://github.com/emilk/egui) |
| `src/source.rs` | Xtream, M3U et guide XMLTV |
| `src/mpv.rs` | Moteur vidéo |
| `src/host/` | Surface où il dessine, pour chaque système |
| `src/sys/` | Dossiers, chiffrement et heure, pour chaque système |
| `src/store.rs` | Réglages et catalogue chiffrés |
| `src/images.rs` | Affiches |
| `src/update/` | Mises à jour |
| `macos/` | Icône et construction de l'app macOS |

### Publier une version

Change `version` dans `Cargo.toml`, lance `cargo build` pour mettre à jour `Cargo.lock`, puis pousse sur `main`. La CI
lance les tests sous Windows et macOS, construit les deux versions et crée la release. Si la version n'a pas changé, elle teste sans publier.

## Composants

- [mpv et FFmpeg](vendor/README.md), LGPL 2.1 ou ultérieure sous Windows, LGPL 3 sous macOS
- Police [Geist](https://github.com/vercel/geist-font), [SIL Open Font License](assets/Geist-OFL.txt)
