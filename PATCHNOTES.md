# Notes de version (patch notes)

Chaque ajout ou changement s'écrit ici, dans la section « Pas encore publié », au moment où il est fait
(règle de `CLAUDE.md`). À la publication d'une version, la section prend son numéro et sa date.

## Pas encore publié

### Ajouts

- **Jukebox** (bouton de la barre de gauche) : les musiques des jeux de votre bibliothèque jouent en fond pendant
  que vous êtes dans le launcher, et s'arrêtent quand un jeu démarre. Lecture, pause, précédent, suivant, arrêter,
  ordre aléatoire, volume ; une étoile met un morceau en favori, et « Favoris seulement » ne joue que la playlist
  des favoris. Chaque jeu a son interrupteur (Oui / Non) pour choisir de quels jeux viennent les musiques, avec
  « Tous les jeux » et « Aucun jeu » ; recherche par jeu ou par morceau. Un petit lecteur reste sous le bouton
  Jukebox. Les musiques sont lues dans les roms comme dans la fenêtre Assets (séquences SSEQ avec leurs
  instruments, flux STRM, ADX...), les bruitages laissés de côté ; une rom n'est lue qu'à l'ouverture du jukebox,
  et sa liste est gardée (`jukebox/<code>.json`). Choix gardés dans `jukebox.json`. Pas encore de musique pour
  les jeux du moteur Amaze (Lego Star Wars II, Les Sims 2, Spyro) : leur format de musique n'est pas encore lu.
- **Jukebox façon lecteur de musique** : la page se range comme Spotify. À gauche, votre bibliothèque : le
  **Mix** (les albums choisis), les **Titres favoris**, vos **playlists perso** (« + Playlist », renommer,
  supprimer) et un **album par jeu, avec sa jaquette** comme pochette (une mosaïque de 4 jaquettes pour le mix
  et les playlists). Au milieu, l'album ou la playlist choisi : grande pochette, Lecture, Aléatoire, « Dans le
  mix », et ses morceaux (étoile pour les favoris, « + » pour ajouter à une ou plusieurs playlists, « x » pour
  retirer d'une playlist). Cliquer un morceau joue l'album ou la playlist à partir de lui. En bas, le lecteur :
  pochette et nom du morceau joué, commandes, avancement (temps écoulé / durée), barre de volume (cliquer le pourcentage coupe le son).
  Un album ouvert hors du mix est lu tout de suite. Le petit lecteur de la barre de gauche montre la jaquette.
- **Égaliseur de volume** (bouton « Volume égal » du lecteur, actif par défaut) : chaque morceau est mesuré au
  décodage (puissance moyenne, silences exclus) et ramené au même niveau ; un limiteur doux empêche les morceaux
  remontés de saturer. Le gain appliqué s'affiche sous le morceau. Changer le réglage reprend le morceau joué au
  même endroit. Les choix « Favoris seulement » d'avant deviennent la lecture des Titres favoris.
- **Liste de tous les jeux DS** (bouton « Jeux compatibles » de la vue des jeux) : les 4937 jeux DS et leurs
  6683 versions (zones, révisions, démos). Chaque version est une pastille : verte si elle est jouable, orange si
  elle est expérimentale, grise sinon ; bord doré si elle a des mods ; une version de votre bibliothèque s'ouvre
  d'un clic. Sous chaque jeu, les versions qui tournent disent avec quel runtime (le sien, avec son dépôt et sa
  version, ou le runtime commun de la boîte à outils) et quels mods vont avec. Filtres : jouables, jouables +
  expérimentaux, avec mods, dans ma bibliothèque, tous ; recherche par nom, code du jeu, zone ou numéro de sortie.
  Les mods viennent du dépôt de base (lu seulement quand la page s'ouvre, et seulement si l'option est active)
  et des mods installés. Un jeu qui devient jouable apparaît par l'index téléchargé, sans nouveau launcher.
- **Les Sims 2 (ASJP) jouable en natif**, sans émulateur : intro, Create-a-Sim, puis Strangetown. Le jeu prend son
  runtime dans son propre dépôt (liolu/sims-2-the-decomp, runtime-v1). Pour ce jeu seulement, le traducteur sait
  maintenant fusionner un assembleur écrit à la main que la décompilation avait coupé (`merge`), déclarer une
  fonction collée à la précédente (`entries`), lire les tables de sauts Thumb et les fins de fonction partagées du
  compilateur armcc (`armcc_thumb`), et garder les numéros de commandes de son récents avec un vieux SDK
  (`nds_snd_new_ids`). Pas encore essayés : la sauvegarde, le son ; un écran bleu vu une fois, pas reproduit.
- **Réglages des jeux, généraux et par jeu** : touches, vitesse, son et langue. Les réglages généraux sont dans
  Options > Jeux (l'ancienne page Clavier). Chaque jeu a les siens dans son onglet Paramètres : une valeur choisie
  pour un jeu passe avant la générale, « Comme le général » la retire, et une ligne dit d'où vient chaque valeur
  (ce jeu, général, par défaut). Tout est gardé dans `game_options.toml`.
- **Touches modifiables** : cliquer la touche d'un bouton DS, puis appuyer sur la nouvelle (Échap annule).
  Par position : pareil en AZERTY et en QWERTY. Un bouton changé pour un jeu garde les autres boutons généraux.
  Les touches s'affichent avec la lettre du clavier de l'ordinateur (A, Z, Q, W sur un AZERTY), et non plus avec
  les noms QWERTY.
- **Vitesse du jeu** : interrupteur du launcher, actif par défaut, qui ne joue qu'en jouant avec des mods
  (rien à installer, ce n'est pas un mod). En jeu : Tab passe de la vitesse normale à la vitesse rapide
  (x2 par défaut, x1,5 à x8 au choix) ; Page haut accélère, Page bas ralentit (x0,25 à x8). Les trois touches
  se changent comme les autres. L'interrupteur est aussi dans l'onglet Jouer des jeux qui ont des mods.
- **Volume** général et par jeu, de 0 (coupé) à 200 %.
- **Langue de la console** vue par le jeu, générale et par jeu : celle du jeu (comme avant), anglais,
  français, allemand, italien, espagnol, japonais. Un jeu ne propose que les langues qu'il contient.
- **Interrupteurs pour les mods** : chaque mod installé a un interrupteur Actif / Inactif.
- **Jeux à plusieurs versions ou zones** (comme les Nintendogs) : une seule carte dans la grille, avec les
  jaquettes des autres versions empilées derrière, sans changer la taille de la carte. Sur la page du jeu,
  des onglets Version et Zone passent de l'une à l'autre et changent la jaquette ; la dernière ouverte est
  celle de la grille. Sans autre version ou zone, les onglets ne s'affichent pas mais leur place reste :
  la page a la même mise en page pour tous les jeux. Le nom d'une version vient du titre de la rom, ou de son nom
  de fichier quand le titre n'en dit rien (roms japonaises).
- **Caméra libre sur les modèles 3D** (fenêtre Assets, F6) : bouton « Caméra libre » sous l'aperçu.
  ZQSD (WASD en QWERTY) pour se déplacer, A / E (Q / E en QWERTY) pour monter et descendre, Maj pour aller
  4 fois plus vite, glisser pour regarder autour, molette pour la vitesse, Échap pour revenir à l'orbite.

### Runtime natif (source commune, `TOOLCHAIN` 19)

- Traducteur : les jeux à vraies exceptions C++ (Pokémon Dash, Les Sims 2) ne compilaient plus avec la source
  commune (`\&\&` écrit à la place de `&&`). Le code traduit des autres jeux ne change pas.
- Débogage, dans les modules instrumentés seulement : `--ringat <image>` donne les derniers appels à cette image,
  avec l'endroit d'où chacun vient ; `--watch` ne note plus que les valeurs non nulles.

- Le paquet des touches porte la vitesse (mot 14) et le volume (mot 15), et `--ds-lang` donne la langue de la
  console. Sans ces valeurs, le runtime fait exactement comme avant. Un jeu les reçoit quand son runtime suit
  la source commune (`runtime_sync.py`) ; avant, le launcher dit que la vitesse n'est pas encore gérée.
- À vitesse rapide, la musique garde son tempo : le son peut se décaler ou grésiller.
- Les six jeux natifs suivent cette source : Harvest Moon DS, Heroes of Mana, Tom et Jerry, Lego Star Wars II
  et Rayman passent à leur runtime v3, Pokémon Dash à son runtime v2. Vitesse, volume et langue y marchent donc
  en jeu.
- **Runtimes venus d'un dépôt de plusieurs jeux** : une entrée de l'index peut donner l'étiquette de sa release
  (`"tag": "heroes-of-mana/runtime-v4"`). Harvest Moon, Heroes of Mana, Pokémon Dash, Rayman et Tom et Jerry
  vivent maintenant dans liolu/All-nds-decomp-games, qui publie `<jeu>/runtime-v<n>` : leurs prochaines versions
  arriveront ainsi, sans autre mise à jour du launcher. Sans `"tag"`, rien ne change : les versions déjà
  installées et les anciens dépôts restent comme avant. `runtime_sync.py` accepte le dossier d'un jeu dans
  ce dépôt (`games/<L>/<jeu>`) et affiche l'étiquette et l'entrée de l'index à écrire.
- Une mise à jour du runtime se télécharge depuis le dépôt de l'index qui l'annonce, et non plus depuis celui
  de la version d'avant (un jeu qui change de dépôt).

### Changements

- La page de la zone du bas d'un jeu garde sa position quand elle se refait (réglages changés un par un).
