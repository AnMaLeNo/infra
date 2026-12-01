# infra

Ce qui tourne en production sur une machine, et qui peut y entrer : une page.

infra ne déploie rien et ne note rien. Il montre ce que [lookout](https://github.com/AnMaLeNo/lookout) lit de
la machine (les apps, ce qui les fait tourner, leurs adresses, les écarts), et il passe à
[portier](https://github.com/AnMaLeNo/portier) les ordres d'accès de la personne connectée (ouvrir une adresse à
tous, la protéger, inviter quelqu'un).

```
            la page d'infra
              │         │
   ce qui tourne       qui peut entrer
              │         │
          lookout     portier        deux briques sans interface, chacune avec son API sur un socket Unix
              │
   Traefik, les ports, systemd, Docker, les clones git
```

Mettre une app en production n'est pas son affaire : une session Claude le fait, en suivant les règles de la
machine (tout ce qui est servi passe par le proxy, tout ce qui est en production a son dossier sous une racine).
lookout dit ensuite ce qui est réellement là.

> **Avant la version 2**, infra était un outil de déploiement : un registre, un runner, des skills, tout en
> conteneurs. Il est dans l'historique, au tag `v0.2.15`.

## Ce que la page montre

- Chaque **app** : son commit, ses adresses (où elle répond, d'où on la joint, qui peut entrer), ses unités
  (service systemd, conteneur…), ses ports ouverts hors du proxy, ses écarts.
- Ce qui tient une adresse ou un port **hors des dossiers de production**, les routes qui ne mènent à aucune
  unité, les ports que personne ne réclame.
- Pour le propriétaire de portier, **le réglage de chaque adresse** : ouvrir à tous ou protéger, donner ou
  retirer l'accès à un compte, créer ou retirer un lien d'invitation.

Le rapport de lookout est rendu tel quel : infra ne recoupe rien. Si lookout ne répond pas, la page le dit.

## Qui est connecté

infra est servi derrière portier, comme une app. Pour savoir qui est là, il ne croit aucun en-tête : il
présente à portier le cookie de la requête (`POST /session` sur son API locale), **pour le nom sous lequel le
front est servi** (`hote`, dans les réglages), et jamais pour celui que la requête prétend viser. Un cookie pris
sur une autre app ne vaut donc rien ici.

- Un ordre part chez portier au nom de la personne que portier a reconnue. C'est portier qui décide si elle a
  le droit : seul un de ses propriétaires est obéi.
- Le détail des comptes invités n'est montré qu'à un propriétaire.
- Une requête qui change quelque chose doit porter l'origine de la page (`Origin`) : une autre page ouverte dans
  le même navigateur ne peut pas donner d'ordre.
- La page ne charge ni script ni style d'un autre site.

## Installer sur une machine

Il faut `cargo` (Rust 1.88 ou plus) et `git`, lookout en service, et de préférence portier. Aucune étape de
construction pour le front : il est embarqué dans le binaire.

```
~/prod/infra/
├── repo/    clone du dépôt, sur main, sans modification locale (le binaire est dans target/)
└── data/    infra.toml (les réglages de la machine)
```

```bash
mkdir -p ~/prod/infra/data && cd ~/prod/infra
git clone https://github.com/AnMaLeNo/infra.git repo
(cd repo && cargo build --release --locked)
cp repo/deploy/infra.exemple.toml data/infra.toml        # puis règle la machine (ci-dessous)
cp repo/deploy/infra.service ~/.config/systemd/user/
systemctl --user daemon-reload && systemctl --user enable --now infra
```

Le compte qui lance infra doit pouvoir ouvrir le socket de lookout et celui de portier.

Mettre à jour : `deploy/update.sh` (`git pull --ff-only`, compilation, relance).

### Régler une machine

`data/infra.toml`, commenté dans [`deploy/infra.exemple.toml`](deploy/infra.exemple.toml) :

- `ecoute` : où le front écoute (`127.0.0.1:3160`) ;
- `[lookout] socket` : le socket de l'API de lookout ;
- `[portier] socket` et `hote` : l'API locale de portier, et le nom sous lequel ce front est servi.

Puis une route chez le proxy vers `ecoute`, derrière le middleware de portier. Le front naît protégé, réservé
au propriétaire ; c'est lui qui invite.

## L'API du front

Pour la page. Tout est en JSON ; une erreur est `{"erreur": "…"}`.

| Appel | Ce qu'il fait |
|---|---|
| `GET /api/page` | le rapport de lookout tel quel (`rapport`), l'état de lookout, la personne connectée (`moi`), si elle peut régler |
| `GET /api/acces?hote=` | le détail des accès d'une adresse, pour un propriétaire |
| `POST /api/acces/proteger` | `{hote, protegee}` |
| `POST /api/acces/ajouter`, `/api/acces/retirer` | `{hote, email}` |
| `POST /api/invitations` | `{hote, note}` → `{lien}`, montré une seule fois |
| `POST /api/invitations/retirer` | `{hote, id}` |
| `GET /sante` | `ok` |

## Pas encore fait

- **La sauvegarde** : récolter ce qu'il faut pour reconstruire une machine (le rapport de lookout, l'adresse du
  dépôt de chaque clone, les fichiers qui lancent chaque app, les secrets chiffrés) dans un dépôt à part, d'où
  rien ne se lance.
- Les règles d'une machine de production, écrites pour la session qui met en production.

## Développer

```bash
cargo test          # le front de bout en bout, contre un faux lookout et un faux portier sur des sockets Unix
```

```
src/main.rs       la ligne de commande
src/serveur.rs    la page et son API ; qui est connecté ; les ordres à portier
src/reglages.rs   les réglages
src/unix.rs       une requête HTTP sur un socket Unix
front/            la page : HTML, CSS et JavaScript sans dépendance, embarqués dans le binaire
deploy/           le service, les réglages d'exemple, la mise à jour
```
