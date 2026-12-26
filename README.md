<div align="center">

<img src="docs/banniere.png" alt="X85 : ton clavier Attack Shark X85, réglé sans le logiciel officiel" width="100%">

# Attack Shark X85, le logiciel libre

[![Rust](https://img.shields.io/badge/Rust-16181b?style=for-the-badge&logo=rust&logoColor=c8f560)](https://rustup.rs)
[![Slint](https://img.shields.io/badge/Slint-16181b?style=for-the-badge)](https://slint.dev)
[![HIDAPI](https://img.shields.io/badge/HIDAPI-16181b?style=for-the-badge)](https://github.com/ruabmbua/hidapi-rs)
![Windows](https://img.shields.io/badge/Windows-16181b?style=for-the-badge)
[![Licence MIT](https://img.shields.io/badge/licence-MIT-c8f560?style=for-the-badge&labelColor=16181b)](LICENSE)

[**Télécharger**](../../releases/latest) &nbsp;·&nbsp; [Compatibilité](#compatibilité) &nbsp;·&nbsp; [La molette](#la-molette) &nbsp;·&nbsp; [Limites](#limites) &nbsp;·&nbsp; [Compiler](#compiler)

</div>

<br>

Le logiciel officiel est lourd et, sur mon clavier, il ne voyait pas le dongle 2.4G. J'ai donc voulu le mien : un seul
`.exe` de 9 Mo, rien à installer, qui marche en câble comme en 2.4G. Les réglages sont enregistrés dans le clavier, tu
peux fermer l'appli une fois qu'ils sont envoyés.

> **In English:** a lightweight, open-source alternative to the official Attack Shark X85 software and driver for
> Windows. It handles RGB lighting, key remapping, macros and the knob, over USB or the 2.4G dongle. The interface is in
> French for now.

<br>

<table>
  <tr>
    <td width="50%"><img src="docs/eclairage.png" alt="Onglet Éclairage"></td>
    <td width="50%"><img src="docs/touches.png" alt="Onglet Touches"></td>
  </tr>
  <tr>
    <td valign="top"><b>Éclairage</b><br>Un effet du clavier, un thème, ou chaque touche peinte à la souris.</td>
    <td valign="top"><b>Touches</b><br>Raccourcis, médias, souris ou macros, avec ou sans Fn. La molette aussi.</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/macros.png" alt="Onglet Macros"></td>
    <td width="50%"><img src="docs/test.png" alt="Onglet Test"></td>
  </tr>
  <tr>
    <td valign="top"><b>Macros</b><br>Tu tapes ta séquence, elle s'enregistre, puis tu ajustes les délais.</td>
    <td valign="top"><b>Test</b><br>Touches qui répondent, doubles frappes et temps de réaction.</td>
  </tr>
</table>

## Compatibilité

Deux claviers différents au moins sont vendus sous le nom X85. Pour savoir lequel tu as, branche-le en câble et regarde
dans le Gestionnaire de périphériques, sous Propriétés > Détails > Numéros d'identification du matériel.

| Identifiant | Verdict |
|---|---|
| `VID_0C45&PID_8006` | C'est le bon. |
| `VID_3151&PID_502D` | Autre électronique, regarde plutôt [sharkfin](https://github.com/dniminenn/sharkfin). |

Je n'ai qu'un seul X85 pour tester, et pas de X85 Pro. Si le tien se comporte autrement, ouvre une issue avec le fichier donné par
Réglages > Diagnostic USB.

## La molette

D'origine, elle règle la lumière sans rien dire au PC. Maintiens-la 3 secondes et elle passe en mode son : elle envoie
alors les touches de volume, que l'appli intercepte pour jouer ton action à la place.

Il faut pour ça un petit programme en fond (`x85.exe --molette`). Il ne tourne que si la molette a une action, et ne
démarre avec Windows que si tu le demandes.

> [!NOTE]
> Windows ne dit pas quel appareil a envoyé la touche. Les boutons de volume d'un autre clavier feront donc la même chose.

## Limites

En Bluetooth, l'appli affiche le mode mais ne peut rien régler : passe en 2.4G ou en câble. La touche Fn ne se remappe
pas.

Le clavier ne permet pas de relire ses réglages. L'appli montre les derniers qu'elle a enregistrés, pas ceux faits
ailleurs.

Le test de réaction compte aussi ton réflexe et ton écran. La latence réelle d'une touche ne se mesure pas sans matériel.

## Compiler

Avec [Rust](https://rustup.rs) installé :

```
cargo build --release
```

Le programme sort dans `target/release/x85.exe`, et `cargo test` vérifie les trames envoyées au clavier. Tes profils
sont dans `%APPDATA%\x85\config.json`.

<br>

<div align="center">

Protocole vérifié grâce au travail de [x85ctl](https://github.com/dlxarl/x85ctl) et
[Aula-F75-Max-Driver](https://github.com/VitalyArt/Aula-F75-Max-Driver).

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" height="60"></a>

<sub>Licence <a href="LICENSE">MIT</a>. Projet indépendant, sans lien avec Attack Shark. À utiliser à tes risques.</sub>

</div>
