# Notes de version (patch notes)

Chaque ajout ou changement s'écrit ici, dans la section « Pas encore publié », au moment où il est fait
(règle de `CLAUDE.md`). À la publication d'une version, la section prend son numéro et sa date.

## Pas encore publié

### Ajouts

- **Les Sims 2 (Europe, ASJP) : runtime version 2 préparé.** Il reprend les améliorations du runtime commun depuis
  novembre, et ses adresses viennent de la décompilation, maintenant à 100 %. Essayé sans fenêtre jusqu'à Strangetown ;
  le launcher prend encore la version 1 tant que la 2 n'est pas publiée. La part de code écrite en C, sur la page du
  jeu, ne compte plus plusieurs fois les overlays rangés à la même adresse.
- **Les Sims 2 : la version japonaise (ASJJ) se joue en natif**, et la version américaine (ASJE) repart de la
  décompilation à 100 %. Les deux sont essayées sans fenêtre jusqu'à Strangetown. La page du jeu montre 100 % pour les
  trois zones.
- **Une rom rangée deux fois ne compte plus que pour une zone** sur la page d'un jeu : même nom, même taille, même
  contenu, par exemple dans un dossier trié et dans la collection complète. Une rom modifiée garde son bouton.
- **Le launcher s'ouvre tout de suite, même avec des milliers de roms.** Il relisait chaque rom et chaque jaquette à
  chaque ouverture, fenêtre figée (jusqu'à plusieurs minutes sur un disque dur). Ce qu'il a lu est maintenant gardé dans
  `roms.cache` (dossier des données) : seules les roms nouvelles ou changées sont relues. La première lecture et les
  jaquettes se font en arrière-plan, avec l'avancement en bas de la fenêtre.
- **Options de lancement, comme sur Steam** : l'onglet Jouer d'un jeu natif a une barre où l'on tape des options,
  gardées pour ce jeu. Un clic pour taper, Entrée ou OK garde, Échap annule ; une ligne vide les retire.
  - `-intro` : le jeu démarre sur son menu. L'option charge le mod Passer l'intro (`skip-intro`, mods de base) pour
    cette partie, même s'il est coupé dans l'onglet Moding ou si l'on joue aux originaux. Si le mod n'est pas
    installé pour ce jeu, ou ne connaît pas encore ce jeu, la page le dit sous la barre.
  - `-mute` : pas de son.
  - `-lang xx` : langue de la console pour ce jeu (`en`, `fr`, `de`, `it`, `es`, `ja`, `game`), avant le réglage
    de l'onglet Parametres.
  - Un ou deux tirets, majuscules ou non (`--Intro`, `-skipintro` marchent aussi). Une option inconnue est montrée
    sous la barre et ignorée : la ligne ne devient jamais la ligne de commande du module.

- **Outil de mod (version 6) : les textes de Heroes of Mana s'exportent et reviennent.** Ils étaient rangés dans
  `data/skana.dat` avec les vidéos, et l'outil ne les voyait pas. Ils sortent maintenant en `.txt`
  (`fichiers/data/skana.dat.textes/`, interface, messages et scènes, une ligne par message). Au retour, les textes vont
  à la fin de l'archive et toutes les langues du jeu les lisent. Un dossier de langue à côté (`skana.dat.textes/fr/`,
  `de/`, `it/`, `es/`) ne change que l'emplacement de cette langue. Les lettres accentuées de la police du jeu sont
  permises. C'est ce qui permet le mod de traductions du dépôt de mods (`mod-langue` : français, allemand, italien,
  espagnol).
- **Outil de mod : des langues que Heroes of Mana n'avait pas.** Un dossier `zh/`, `ko/`, `ar/`, `ru/`... (18 codes de
  langue) ajoute un emplacement de langue au jeu. Son `police.txt` (une lettre par ligne, glyphe 16x16 en hexa) ajoute
  à la police de cet emplacement les lettres qui lui manquent : caractères chinois, hangul, cyrillique, arabe. L'arabe
  et l'hébreu sont mis en forme (lettres liées) et retournés ligne par ligne, puisque le jeu écrit de gauche à droite.
  Le mod langue choisit l'emplacement avec son réglage « Langue ». Une unité de `police.txt` peut aussi être une
  grappe de plusieurs caractères (syllabe thaïe, devanagari...) dessinée d'un bloc, sur un ou plusieurs glyphes : la
  plus longue qui commence à un endroit du texte passe avant ses lettres.

### Changements

- CI du SDK des mods : le modèle se compile de nouveau sous Windows. Le runner Windows de GitHub n'a plus
  `unzip` ; l'archive du SDK s'ouvre avec Python. Rien ne change pour les créateurs de mods.

## 0.4.0 (19 décembre 2026)

### Ajouts

- **Assets (F6) : les formats maison de 10 jeux se regardent** (avant : octets bruts, bruit ou image vide). Chaque
  lecteur ne sert qu'à son jeu, reconnu par le code de la rom ; les autres jeux ne changent pas.
  - Harvest Moon DS : sprites des personnages et animaux animés, visages, images des paquets `cons_obj` /
    `sconmap`, listes de sons et textes d'objets. Le joueur (`boy.bin`), les bâtiments de la ferme (`farm_build`) et
    les fonds photo de `cons_bg` sont en couleur. Les 78 cartes de `map.bin` se dessinent (couleurs de la saison) ;
    rivières, chemins d'hiver, herbe et sols intérieurs ont leurs vraies couleurs. Écrans titre (logos, panneaux de langue), les
    20 chaînes de `television.bin`, polices de `font.bin`, `mapextra.bin` (clôtures, outils, couleurs des
    arbres), bandeaux « You win! » / « Bust! » de `cons_bg` et palettes de `farm_build` se regardent aussi.
  - Castlevania: Order of Ecclesia : pages graphiques (`sc`, `sc2`, `bc`), sprites animés (`so`), squelettes des
    boss (`.jnt`, articulations seules). Les palettes des menus, portraits, cartes, écrans-titre, objets et
    cinématiques sont retrouvées dans les tables du jeu (liste d'ennemis et icônes d'objets avec leur bonne
    couleur, nuages animés, salles de test) : 54 pages sur 2 154 restent grises (avant : 432), surtout les
    vignettes d'ennemis `f_rire` : ce sont des restes de Portrait of Ruin que le jeu ne charge jamais et dont les
    palettes ne sont pas dans la rom. Dracula n'a plus de zones magenta et 14 sprites d'ennemis qui sortaient vides
    se dessinent. Les pages en lignes (menus, boutique, carte) ne
    sortent plus en rayures.
  - Children of Mana : textures `.ntft` / `.nst`, effets `.npap`, et animations `.nsbtp`, `.nsbma`, `.nsbva` jouées
    sur leur modèle.
  - Dementium II : textures `.tex` (aussi celles des mini-roms de langue `.srl`), modèles `.msh`, niveaux `.scn`,
    collisions `.col`, animations `.anm` jouées sur leur modèle, animations 2D `.msa`, défilements `.uva` en texte.
  - Disgaea DS : archives `.dat` découpées en leurs fichiers (avec leurs noms), images `.imy`, décors `.mpb`,
    personnages `.amd` + `.amt` animés, tables de sons `.tbl`, tables du jeu et textes, palettes `chclut.bin`.
    Les personnages tiennent leurs armes (`chtex.bin`) et montrent leurs effets ; on ouvre sur la première
    animation qui dessine quelque chose au lieu de « NO DATA ».
  - Ratatouille : textures `.tex` et leurs palettes `.pal`, modèles `.hsg` (aussi ceux à squelette, en pose de
    repos : 168 sur 168), écrans `.brs` (cinématiques, crédits, menus, portraits, astuces, logos : 417 sur 421, dont
    52 animés) et leurs pinceaux `.bts` (134 sur 134), animations 2D `.ani` (54 sur 54 : personnages, boutons,
    logos ; les yeux de Rémy servent aussi de texture à son modèle), animations de squelette `.hsa` jouées sur
    leur modèle (170 sur 170 : Rémy qui marche, portes, pièges, caisses) avec leurs tables `.hat`, polices `.fnt`
    et leurs tuiles `.sts` (4 sur 4), écrans de cuisine et du menu principal remis dans le bon ordre, textes
    `.ass` / `.bin`, tables `.tc`.
  - Fairy Tail : Gekitotsu! Kardia Daiseidou : archives `arcNNdat.bin` découpées (membres déballés et nommés
    `.plt`, `.img`, `.scr`, `.pat`, `.tim`, `.ton`, `.attr`), fonds, images, sprites animés, animations de
    palette, grilles d'attributs, polices 12x12 et 16x16.
  - Etrian Odyssey III : `Target.bin` découpé en ses 7 644 fichiers avec leurs vrais noms et dossiers (lus dans
    `Target.ndx` et `Target.idx`, qui se lisent aussi en texte) ; les paquets `.nsdat` donnent leurs modèles 3D et
    animations.
  - Call of Duty: Modern Warfare 3 - Defiance (et les autres jeux) : les cellules `.nce` sans en-tête Nitro se
    dessinent avec leurs tuiles `.ncg` et leur palette `.ncl`.
  - Une mini-rom `.srl` sans icône montre son nom, son code et la liste de ses fichiers au lieu d'une image vide.
  - Les messages `.bmg` en coréen s'affichent avec une police coréenne (Malgun Gothic) au lieu de carrés.
  - Les sons `.strm` dont la dernière voix finit au ras du fichier (Harvest Moon : `GC_MINKA2.strm`) ne durent
    plus « 0,0 s ».
- **Bouton Formats** : nouvelle colonne « dessinés » (fichiers vraiment montrés en image, son, 3D ou texte) et
  marque **[r]** pour un format qui ne donne qu'un résumé (tables, données) ; une légende explique les deux.
- **Runtime natif : plus de jeux qui démarrent** (essais sans fenêtre, pas encore à l'écran par un joueur, ni
  sauvegarde ni son) : Pokémon Diamant USA et HeartGold USA (intro jusqu'aux scènes de la ville), Pokémon Noir et
  Noir 2 (intro), Advance Wars: Days of Ruin USA (écran-titre puis intro), Dragon Quest Monsters Joker 2
  Professional (menu-titre), WarioWare D.I.Y. (intro), Tomodachi Collection (premier écran), Cooking Mama (menus au stylet), Castlevania: Dawn of
  Sorrow, Les Sims 2 : Animaux, Brain Training, Resident Evil DS, Zoo Keeper, Zoo Tycoon DS, Sudokumaniacs,
  Powerpuff Girls Z (premiers écrans). Nouvel outil `native/tools/sdk_port.py` : trouve les fonctions du SDK que le
  runtime remplace par comparaison avec les jeux déjà jouables (`--extra` : noms tirés d'une décompilation de la
  même rom) ; il reconnaît aussi les lectures d'horloge, l'attente des listes 3D, les jeux du TwlSDK et les fonctions
  chiffrées de DS Protect (sautées). Le traducteur lit maintenant les fonctions DS Protect de symbols.txt, qu'il
  ignorait. Nouveaux réglages par jeu, désactivés par défaut : `nds_nvram` (mémoire flash du firmware),
  `nds_twl_shared` (jeux du TwlSDK : zone système à 0x02FFF000, changement de fil en mode IRQ), `nds_gxfifo_irq`
  (interruption de la FIFO 3D), `stubs` (code que le jeu copie lui-même en mémoire), `mwcc_thumb_switch`
  (aiguillages Thumb de mwcc). Les jeux déjà jouables ne changent pas.
- **Runtime natif : corrections après le premier essai à l'écran** (essais sans fenêtre avec Start, A et des
  appuis au stylet) :
  - Le stylet levé est maintenant « invalide », comme sur la console (`nds_tp_validity`). Des jeux croyaient le
    stylet toujours posé et ne voyaient jamais un appui : Advance Wars: Days of Ruin passe l'écran-titre.
  - Trois lectures du stylet attendaient l'ARM7 pour rien et sont maintenant remplacées : `TP_WaitRawResult`,
    `TP_GetLatestRawPointInAuto`, et `TP_WaitCalibratedResult` en deux temps. `sdk_port.py` les reconnaît ; 35 jeux
    de la session les gagnent, dont Pokémon Noir, Platine et SoulSilver, Les Sims 2 : Animaux et Code Lyoko.
  - Le traducteur reconnaît deux formes d'aiguillage Thumb de plus (`mwcc_thumb_switch` : borne en registre, borne
    basse `adds rI, rS, #k`). Pokémon Diamant et HeartGold ne plantent plus après l'écran-titre.
  - Les overlays qui partagent une adresse sont traduits chacun à part (`"overlays": "multi"`, posé par
    `sdk_port.py`) dans 52 jeux de la session. Castlevania: Dawn of Sorrow lance une partie.
  - L'attente de la fin d'une liste 3D est accrochée dans 53 jeux de plus, y compris sous sa forme Thumb.
    Pokémon Noir et Noir 2 dépassent l'écran-titre.
  - Les accroches `nds_hook_spin` se posent aussi à l'intérieur d'une fonction, sur une boucle d'attente.
    Brain Training passe le choix de la langue.
  - Une liste de commandes du son hors de la mémoire est ignorée au lieu de planter : Dragon Quest Monsters Joker 2
    Professional lance une partie.
  - Nouveau réglage `nds_snd_old_ids` : numéros du son des premiers SDK dans un jeu au SDK récent. Zoo Keeper et
    Zoo Tycoon DS lancent une partie.
  - Nouveau réglage `nds_capture_3d` : capture de l'image du moteur principal vers la banque qu'il affiche
    (DISPCAPCNT), montrée directement à la résolution du PC. L'écran du haut de Zoo Tycoon DS s'affiche.
  - Nouveau réglage `nds_vblank_count` : le compteur d'images de la zone système (`OS_GetVBlankCount`) avance à
    chaque image. Pokémon Noir 2 ne tourne plus sans fin après l'écran-titre.
  - Nouveau réglage `nds_irq_mode` : pendant une interruption, le processeur est en mode IRQ, comme sur la console. Le
    changement de fil attend donc la fin du gestionnaire. Brain Training ne se fige plus après le menu : un fil réveillé
    par une alarme écrasait cette alarme, posée sur sa pile, avant que le gestionnaire ne la relise.
  - Traducteur : une écriture dans `pc` par un chargement ou une écriture avec réécriture de l'adresse, venue de données
    lues comme du code, devient « instruction non traduite » au lieu d'empêcher la compilation (les deux Fairy Tail).
  - Launcher : la page d'un jeu et la page « Jeux compatibles » disent où le jeu s'arrête quand un essai l'a noté
    (« Où ça s'arrête : plante après l'intro du professeur… »). La valeur vient de l'index (`stops`, tenu dans
    `export_recipes.py`).
  - Jouables après l'essai à l'écran : Tomodachi Collection, Cooking Mama, Powerpuff Girls Z, DQM Joker 2 Pro,
    WarioWare D.I.Y., Advance Wars: Days of Ruin, Les Sims 2 : Animaux, Zoo Keeper, Zoo Tycoon DS.
  - Nouveau réglage `nds_snd_src_check` (les quatre Pokémon) : une séquence, une banque ou une onde placée hors de la
    mémoire (adresse jamais initialisée, 0xAAAA…) est ignorée au lieu de faire planter le son. Pokémon Noir ne plante
    plus à la fin de l'intro de la professeure.
  - DS Protect dans les overlays : `sdk_port.py` pose aussi des portes (`nds_gate_skip`) sur les fonctions chiffrées
    des overlays, et sur les points d'entrée d'un overlay qui n'est que la bibliothèque anti-copie. Une porte peut
    viser un seul overlay (`"ovNNN:0x…"` dans `gates`) quand un autre overlay a une fonction à la même adresse. Le
    nouveau `overlay_fallback` fait prendre cet overlay par l'aiguillage quand la mémoire ne ressemble à aucun
    candidat : son code est déchiffré pendant le jeu. Concerne Pokémon Noir, Noir 2, HeartGold, SoulSilver,
    Blue Dragon, Crafting Mama, les deux Fairy Tail, Professeur Layton et le Spectre, Radiant Historia, SaGa 3 et
    Toy Story 3. Pokémon Noir 2 et HeartGold plantaient au passage en jeu, dans cette bibliothèque.
  - Overlays : nouvelle clé `ov_missing_calls` (Pokémon HeartGold, SoulSilver). Un appel que dsd n'a rattaché à aucun
    module, qui tombe pile à la fin d'une fonction d'un overlay et sur un `push`, devient une fonction de cet overlay.
    HeartGold s'arrêtait pendant l'intro du professeur : dsd range la fin du code d'ov002 en `.rodata`, et 9 fonctions
    y manquaient (recherche jusqu'au début de `.data`).
  - Jouables après le troisième essai : Pokémon Noir, Pokémon Noir 2.
  - Journal : quand aucun overlay chargé ne correspond à une adresse appelée, `runtime.log` donne les mots en mémoire à
    cette adresse, pour retrouver l'overlay vraiment chargé.
  - Essais : `--keys @fichier` lit le script des touches dans un fichier (la ligne de commande est coupée à 2047
    caractères sous Windows : les longs essais perdaient leurs appuis).
  - Essais : `--snd-log` (commandes du son) et `--spin-log` (état des interruptions dans une boucle d'attente).
  Les jeux qui ne prennent pas ces réglages ne changent pas.
- **Jeux compatibles : 43 jeux de plus dans la liste** (111 au lieu de 68), en expérimental : ceux portés ci-dessus
  et ceux qui se construisent mais ne vont pas encore loin. Les 50 qui y étaient déjà ont leur recette refaite avec
  leurs réglages. `build_all.py` et `export_recipes.py` lisent les jeux rangés par lettre (All-nds-decomp-games) et
  prennent `--only` sans toucher aux autres ; un jeu qui ne se construit pas n'entre plus dans la liste.
- **Versions d'autres pays jouables en natif** : Lego Star Wars II Europe (AL7P) et Japon (AL7J), Les Sims 2
  USA (ASJE), Pokémon Dash Japon (APDJ), Europe (APDP) et Corée (APDK). Chaque version prend le runtime du dépôt
  de son jeu (une seule archive pour toutes les versions d'un jeu) ; les versions déjà jouables gardent le leur.
  Essayées sans fenêtre : Lego jusqu'à la cantina, Les Sims 2 jusqu'à Create-a-Sim, Pokémon Dash jusqu'à
  l'entraînement. Pas encore essayées à l'écran par un joueur, ni la sauvegarde, ni le son. Pour Pokémon Dash
  Corée seulement, le runtime sait lire la carte avec le pilote propre au jeu sans le reste du vieux SDK
  (`nds_card_bus`, `nds_dma_edge`).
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

- Page GitHub : README en anglais (`README.md`) et en français (`README.fr.md`), avec un lien pour passer de l'un à
  l'autre en haut de chaque page.

- Page GitHub : nouveau README, avec des GIF du studio (dix jeux DS en natif, la bibliothèque, le jukebox, les
  modèles 3D de la fenêtre Assets) ; la documentation détaillée est rangée en sections repliables.

- Jeux natifs : la boîte à outils publiée contient le SDK des mods (`native/sdk`), dont le runtime a besoin. Sans lui,
  la boîte 22 téléchargée ne compilait aucun jeu (« nds_mod.h: No such file or directory »). Boîte 23.

- Jeux natifs : une boîte à outils `native-toolchain` posée à côté du launcher sans `index.json` (vieux paquets) n'est
  plus prise pour la bonne version. Elle compilait les recettes du jour avec le runtime de novembre : des jeux restaient
  figés au démarrage. Le launcher télécharge maintenant la boîte qu'attend l'index.

- Runtimes : les versions d'autres pays de Lego Star Wars II (Europe, Japon), Pokémon Dash (Europe, Japon, Corée) et
  Les Sims 2 (USA) prennent leur runtime dans leur dossier de liolu/All-nds-decomp-games (`<jeu>/runtime-v1`). Les
  releases attendues dans les dépôts de ces jeux n'avaient jamais été publiées : ces versions ne se téléchargeaient pas.

- La page de la zone du bas d'un jeu garde sa position quand elle se refait (réglages changés un par un).
