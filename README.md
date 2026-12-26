<div align="center">

<img src="docs/icone.png" width="96" alt="">

# ArloTV

**Un lecteur IPTV pour Windows, sobre et léger.**<br>
Un seul fichier `.exe`, rien à installer.

[![Dernière version](https://img.shields.io/github/v/release/Arlonium/ArloTV?label=version&color=ff6a4d)](https://github.com/Arlonium/ArloTV/releases/latest)
[![Construction](https://github.com/Arlonium/ArloTV/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/Arlonium/ArloTV/actions/workflows/release.yml)

### [Télécharger ArloTV.exe](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.exe)

Windows 10 ou 11, 64 bits

<img src="docs/direct.png" width="820" alt="Le direct : liste des chaînes à gauche, vidéo à droite, programme en cours et programmes suivants dessous">

</div>

> [!IMPORTANT]
> ArloTV est un lecteur. Il ne fournit aucune chaîne, aucun film et aucun lien : tu apportes ta propre playlist, et tu
> dois avoir le droit de regarder ce qu'elle contient. Les chaînes et les affiches des captures sont inventées.

## Ce qu'il fait

- **Deux façons de se connecter** : un compte Xtream Codes, ou une playlist M3U (lien ou fichier du PC).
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

1. Télécharge [ArloTV.exe](https://github.com/Arlonium/ArloTV/releases/latest/download/ArloTV.exe) et mets-le dans un
   dossier à toi, par exemple `Documents`. La mise à jour a besoin de pouvoir y écrire.
2. Ouvre-le. L'exe n'est pas signé : si Windows affiche « Windows a protégé votre ordinateur », clique sur
   **Informations complémentaires**, puis sur **Exécuter quand même**.
3. Entre ton compte Xtream ou ton lien M3U. Un lien qui contient `get.php` est reconnu comme un compte Xtream.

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

<kbd>Ctrl</kbd> + <kbd>F</kbd> place le curseur dans la recherche.

## Léger

La vidéo est décodée par la carte graphique et affichée par [mpv](https://mpv.io), sans navigateur embarqué. Mesuré sur
un PC sous Windows 11 :

| | Processeur | Mémoire |
| --- | --- | --- |
| Lecture en 1080p à 50 images/s | 9 à 10 % d'un cœur | environ 290 Mo |
| Grille de films, sans lecture | 0,1 % d'un cœur | environ 210 Mo |

## Tes données

- Tes identifiants et ton catalogue sont chiffrés par Windows (DPAPI) et liés à ta session. Ils restent sur ton PC et ne
  sont envoyés qu'à ton serveur.
- Beaucoup de serveurs IPTV sont en `http://`, sans chiffrement : dans ce cas, tes identifiants circulent en clair entre
  toi et ce serveur, comme avec n'importe quel lecteur.
- Au lancement, ArloTV demande à GitHub le numéro de la dernière version. Pas de statistiques, pas de compte.
- Une mise à jour n'est installée que si son empreinte SHA-256 correspond à celle donnée par GitHub.

Pour tout effacer, supprime les dossiers `%APPDATA%\ArloTV` et `%LOCALAPPDATA%\ArloTV`.

## Construire

Il faut [Rust](https://rustup.rs) et les outils de compilation C++ de Visual Studio.

```sh
cargo test
cargo build --release
```

L'exe est dans `target\release\ArloTV.exe`. libmpv est déjà dans le dépôt.

| Fichier | Rôle |
| --- | --- |
| `src/app.rs` | État et logique de l'application |
| `src/ui.rs` | Écrans, avec [egui](https://github.com/emilk/egui) |
| `src/source.rs` | Xtream, M3U et guide XMLTV |
| `src/mpv.rs`, `src/host.rs` | Moteur vidéo et sa fenêtre |
| `src/store.rs` | Réglages et catalogue chiffrés |
| `src/images.rs` | Affiches |
| `src/update.rs` | Mises à jour |

### Publier une version

Change `version` dans `Cargo.toml`, lance `cargo build` pour mettre à jour `Cargo.lock`, puis pousse sur `main`. La CI
lance les tests, construit l'exe et crée la release. Si la version n'a pas changé, elle teste sans publier.

## Composants

- [mpv et FFmpeg](vendor/README.md), LGPL 2.1 ou ultérieure
- Police [Geist](https://github.com/vercel/geist-font), [SIL Open Font License](assets/Geist-OFL.txt)
