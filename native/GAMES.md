# Jeux natifs : ce que donne chaque jeu

Relevé automatique de `native/tools/build_all.py`, sans aucune touche pressée : un essai court ne dit pas qu'un jeu est jouable.
Les modules restent sur le PC (`target/release/native`), jamais dans git.
La colonne « Essai » vient d'un relevé sous Windows ; la colonne « macOS » est tenue à la main (`MACOS` dans `build_all.py`).

| Jeu | Code | Overlays | Construction | Essai (Windows) | macOS |
|---|---|---|---|---|---|
| advance-wars-days-of-ruin | YW2E | 12 | ok | tourne, image 1740, affiche | pas essaye |
| advance-wars-dual-strike | AWRP | 12 | ok | plante : acces memoire invalide 80000065 (ecriture) eip=1000ddc0 esp=20fffe7c a, rien a l'ecran | pas essaye |
| age-of-empires-mythologies | CEPP | 2 | ok | plante : saut vers une adresse DS sans fonction : e8b00420, rien a l'ecran | pas essaye |
| battle-of-giants-dinosaurs | CD5E | 12 | ok | plante : acces memoire invalide 103cc29e (ecriture) eip=1000de01 esp=210fff3c a, rien a l'ecran | pas essaye |
| blue-dragon-awakened-shadow | YBUD | 16 | ok | plante : instruction non traduite __sinit_ov000_021e751c__o @21e751c, rien a l'ecran | pas essaye |
| blue-dragon-awakened-shadow-usa | YBUE | 16 | ok | plante : instruction non traduite __sinit_ov000_021e72e4__o @21e72e4, rien a l'ecran | pas essaye |
| blue-dragon-plus | YYBP | 123 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| castlevania-dawn-of-sorrow | ACVE | 41 | ok | tourne, image 1740, affiche | pas essaye |
| castlevania-order-of-ecclesia | YR9E | 86 | ok | plante : instruction non traduite func_ov027_022ba230__o @22ba230, rien a l'ecran | pas essaye |
| castlevania-portrait-of-ruin | ACBE | 119 | ok | plante : instruction non traduite func_ov026_022e01a0__o @22e01a0, rien a l'ecran | pas essaye |
| children-of-mana | ASEE | 16 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| club-house-games | ATDE | 363 | ok | plante : saut vers une adresse DS sans fonction : 205faad, rien a l'ecran | pas essaye |
| code-lyoko | AL5E | 16 | ok | plante : instruction non traduite __sinit_ov001_02149750__o @2149750, rien a l'ecran | pas essaye |
| cooking-mama | ACCE | 0 | ok | tourne, image 1740, affiche | pas essaye |
| crafting-mama | BQ8E | 164 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| dawn-of-heroes | CIEE | 12 | ok | tourne, image 1680, rien a l'ecran | pas essaye |
| disgaea-ds | CDGE | 0 | ok | plante : instruction non traduite func_0203b8f0__o @203b916, rien a l'ecran | pas essaye |
| dr-kawashima-s-brain-training-how-old-is | ANDP | 0 | ok | tourne, image 1740, affiche | pas essaye |
| dragon-ball-origins | CDZP | 0 | ok | tourne, image 1680, rien a l'ecran | pas essaye |
| dragon-ball-z-attack-of-the-saiyans | BRPP | 0 | ok | plante : saut vers une adresse DS sans fonction : 2160040, rien a l'ecran | pas essaye |
| dragon-quest-monsters-joker-2-pro | B2JJ | 8 | ok | tourne, image 1620, affiche | pas essaye |
| eyeshield-21 | AE4J | 10 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| fairy-tail-kardia | TFTJ | 241 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| fairy-tail-madoushi | BH6J | 68 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| farm-frenzy | BFZE | 0 | ok | plante : saut vers une adresse DS sans fonction : 20993b8, rien a l'ecran | pas essaye |
| harry-potter-and-the-deathly-hallows-par | B7HE | 4 | ok | plante : acces memoire invalide 0 (ecriture) eip=0 esp=20fff864 arm=0, rien a l'ecran | pas essaye |
| harry-potter-and-the-goblet-of-fire | AHPP | 1 | ok | plante : saut vers une adresse DS sans fonction : 20023a1, rien a l'ecran | pas essaye |
| harvest-moon-ds | ABCE | 0 | ok | essaye jusqu'en jeu par le launcher : intro, nom, ferme, sauvegarde (Diary) ; noms SDK dans patches.json | pas essaye |
| heroes-of-mana | AHEP | 124 | ok | essaye jusqu'en jeu par le launcher : chapitre 1, bataille, lasso ; overlays multi, stack_args 32, video d'intro sautee | pas essaye |
| heroes-of-mana-usa | AHEE | 124 | ok | plante : instruction non traduite Ds_initBeforeOverLay__o @20421a0, affiche | pas essaye |
| higurashi-no-naku-koro-ni-kizuna-iii-dai | CHIJ | 0 | ok | fin 3, image 0, rien a l'ecran | pas essaye |
| how-to-train-your-dragon | BHDP | 0 | ok | plante : acces memoire invalide 12800cc (ecriture) eip=1000ddc0 esp=20fffde0 ar, rien a l'ecran | pas essaye |
| iron-man-2 | B2IE | 2 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| legend-of-zelda-the-phantom-hourglass | AZEP | 62 | ok | plante : instruction non traduite func_ov016_0211f9bc__o @211f9bc, rien a l'ecran | pas essaye |
| lego-star-wars-ii-the-original-trilogy | AL7E | 0 | ok | tourne, image 1080, affiche | demarre sans fenetre jusqu'a l'ecran titre (arm64 et x86_64) ; ecran du launcher : pas verifie |
| livly-garden | BLIJ | 27 | ok | plante : saut vers une adresse DS sans fonction : 2055a84, rien a l'ecran | pas essaye |
| luminous-arc-2 | YL2P | 4 | ok | tourne, image 1680, rien a l'ecran | pas essaye |
| madagascar | AMGP | 0 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| mario-luigi-partners-in-time | ARMP | 37 | ok | plante : instruction non traduite __sinit_ov005_02069d6c__o @2069d6c, rien a l'ecran | pas essaye |
| mysims | AQIE | 17 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| myst | YMYE | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| need-for-speed-underground-2 | AUGE | 0 | echec : lifted_3.c : erreur |  | pas essaye |
| nintendogs-chihuahua-friends | AD2J | 28 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| nintendogs-dachshund | ADGE | 30 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| nintendogs-miniature-dachshund-friends | ADGJ | 28 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| nintendogs-shiba-friends | AD3J | 28 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| penguins-of-madagascar-the | VPEV | 0 | ok | plante : saut vers une adresse DS sans fonction : 1ff8000, rien a l'ecran | pas essaye |
| plants-vs-zombies | BWBE | 3 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| plants-vs-zombies-eu | BWBY | 3 | ok | plante : saut vers une adresse DS sans fonction : 8, rien a l'ecran | pas essaye |
| plants-vs-zombies-eu-2 | BWBX | 3 | ok | plante : saut vers une adresse DS sans fonction : 17, rien a l'ecran | pas essaye |
| pokemon-black | IRBO | 237 | ok | tourne, image 1620, affiche | pas essaye |
| pokemon-black-version-2 | IREO | 344 | ok | tourne, image 1560, affiche | pas essaye |
| pokemon-dash | APDE | 2 | ok | essaye jusqu'en course, 60 images/s, stylet ; une course entiere et la sauvegarde pas encore essayees | pas essaye |
| pokemon-diamond-usa | ADAE | 87 | ok | tourne, image 1740, affiche | pas essaye |
| pokemon-heartgold-usa | IPKE | 129 | ok | tourne, image 1680, affiche | pas essaye |
| pokemon-mystery-dungeon-blue-rescue-team | APHP | 145 | ok | plante : instruction non traduite func_ov000_02138da8__o @2138da8, rien a l'ecran | pas essaye |
| pokemon-mystery-dungeon-explorers-of-tim | YFTP | 8 | ok | plante : instruction non traduite func_ov004_022d90c0__o @22d90c0, rien a l'ecran | pas essaye |
| pokemon-ranger | ARGE | 16 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| pokemon-version-argent-soulsilver | IPGF | 129 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| pokemon-version-platine | CPUF | 122 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| powerpuff-girls-z | YPPJ | 0 | ok | tourne, image 1740, affiche | pas essaye |
| professor-layton-and-the-spectre-s-call | BLFP | 47 | ok | fin 3, image 0, rien a l'ecran | pas essaye |
| radiant-historia | BRJE | 1 | ok | plante : acces memoire invalide 28b78760 (lecture) eip=100f0958 esp=20fffda0 ar, rien a l'ecran | pas essaye |
| rayman-ds | ARYP | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| rayman-raving-rabbids-2 | YRRE | 16 | ok | plante : saut vers une adresse DS sans fonction : 20a7650, rien a l'ecran | pas essaye |
| rayman-rr | AR5E | 0 | ok | tourne, image 1140, affiche | pas essaye |
| resident-evil-deadly-silence | ABHE | 0 | ok | tourne, image 1680, affiche | pas essaye |
| saga-3-jikuu-no-hasha-shadow-or-light | BZ3J | 6 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| sakura-note-ima-ni-tsunagaru-mirai | BSAJ | 2 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| seiken-densetsu-heroes-of-mana | AHEJ | 124 | ok | plante : instruction non traduite Ds_initBeforeOverLay__o @203e520, affiche | pas essaye |
| shrek-forever-after | VSKV | 2 | ok | plante : saut vers une adresse DS sans fonction : 1ff8000, rien a l'ecran | pas essaye |
| simanimals | CM3P | 0 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| simcity-creator | YC2P | 16 | ok | tourne, image 1680, rien a l'ecran | pas essaye |
| simpsons-game | YSZE | 2 | ok | plante : saut vers une adresse DS sans fonction : 2002c28, rien a l'ecran | pas essaye |
| sims-2-the | ASJP | 19 | ok | essaye jusqu'en jeu : Create-a-Sim, Strangetown, dialogues ; vieux SDK, exceptions C++, overlays multi, decompresseur ITCM fusionne (merge), tables Thumb d'armcc ; un ecran bleu vu une fois par le joueur, pas reproduit | pas essaye |
| sims-2-the-castaway | YS2E | 0 | ok | plante : saut vers une adresse DS sans fonction : 20da8bc, rien a l'ecran | pas essaye |
| sims-2-the-pets | A4OP | 0 | ok | tourne, image 1740, affiche | pas essaye |
| spider-man-2-eu | AS2P | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| spider-man-2-usa | AS2E | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| spider-man-shattered-dimensions | B3PP | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| spider-man-web-of-shadows | CS5X | 0 | ok | plante : saut vers une adresse DS sans fonction : 200453c, rien a l'ecran | pas essaye |
| spore-creatures | YSPE | 7 | ok | plante : instruction non traduite __sinit_ov000_02130e7c__o @2130e7c, rien a l'ecran | pas essaye |
| spyro-shadow-legacy | ASSE | 0 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| star-wars-episode-iii-revenge-of-the-sit | ASTP | 30 | ok | plante : instruction non traduite __sinit_ov010_0217fa10__o @217fa10, rien a l'ecran | pas essaye |
| star-wars-lethal-alliance | AWUP | 30 | ok | plante : instruction non traduite __sinit_ov010_0210e7d8__o @210e7d8, rien a l'ecran | pas essaye |
| star-wars-the-clone-wars-republic-heroes | BW9E | 0 | ok | plante : acces memoire invalide 38604185 (ecriture) eip=1000ddc0 esp=210fff3c a, rien a l'ecran | pas essaye |
| sudokumaniacs | AQMP | 0 | ok | tourne, image 1740, rien a l'ecran | pas essaye |
| super-mario-64-ds | ASMP | 103 | ok | plante : instruction non traduite func_ov000_020aa420__o @20aa420, rien a l'ecran | pas essaye |
| super-princess-peach | ASPJ | 29 | ok | plante : acces memoire invalide 5 (lecture) eip=100011c4 esp=20fffe1c arm=0, rien a l'ecran | pas essaye |
| tales-of-innocence | AYTJ | 3 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| the-settlers | AUZE | 2 | ok | plante : instruction non traduite func_ov000_020b5bc0__o @20b5bc0, affiche | pas essaye |
| thrillville-off-the-rails | YTVE | 26 | ok | plante : instruction non traduite sub_0208f264__o @208f9b4, rien a l'ecran | pas essaye |
| tom-and-jerry-tales | AJTP | 0 | ok | tourne, image 1140, affiche | pas essaye |
| tomodachi-collection | CCUJ | 111 | ok | tourne, image 1740, affiche | pas essaye |
| toy-shop-tycoon | YYTP | 0 | ok | plante : saut vers une adresse DS sans fonction : 20b3d58, rien a l'ecran | pas essaye |
| toy-story-3-eu | VT3V | 1 | ok | plante : saut vers une adresse DS sans fonction : 1ff8000, rien a l'ecran | pas essaye |
| ultimate-spider-man | AUSF | 105 | ok | plante : instruction non traduite __sinit_ov000_02156220__o @2156220, rien a l'ecran | pas essaye |
| urbz-the-sims-in-the-city | ASIE | 0 | ok | plante : acces memoire invalide 4dd0000 (lecture) eip=1000f100 esp=20fffc14 arm, rien a l'ecran | pas essaye |
| valkyrie-profile-toga-o-seou-mono | YVPJ | 10 | ok | tourne, image 1680, rien a l'ecran | pas essaye |
| viva-pinata-pocket-paradise | CP3E | 12 | ok | plante : acces memoire invalide 63 (ecriture) eip=1000ddc0 esp=20fffdcc arm=0, rien a l'ecran | pas essaye |
| warioware-diy | UORE | 31 | ok | tourne, image 1680, affiche | pas essaye |
| warioware-touched | AZWP | 263 | ok | plante : instruction non traduite __sinit_ov012_0227460c__o @227460c, affiche | pas essaye |
| wheel-of-fortune | BW7E | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| z085-pokemon-card-game-asobikata-ds | TBWJ | 0 | ok | tourne, image 0, rien a l'ecran | pas essaye |
| zoo-keeper | AZKP | 0 | ok | tourne, image 1740, affiche | pas essaye |
| zoo-tycoon-ds | AZTP | 0 | ok | tourne, image 1740, affiche | pas essaye |
