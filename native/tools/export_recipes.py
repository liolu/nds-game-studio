#!/usr/bin/env python3
"""Ecrit native/games/<code>.json.gz et index.json depuis les projets de jeux.

  python export_recipes.py <dossier des projets> <dossier des roms> [--only CODE,CODE...]

Avec --only, seuls ces jeux sont refaits ; les autres entrees de index.json restent telles quelles.

Les jeux essayes jusqu'en jeu sont dans PLAYABLE ; les autres restent proposes comme experimentaux.
"""
import json
import re
import struct
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import native_build
import recipe

GAMES = HERE.parent / "games"
PLAYABLE = {"AJTP", "AR5E", "AL7E", "APDE", "ABCE", "AHEP", "ASJP",
            # essai a l'ecran de l'utilisateur, 2026-12-10 : Tomodachi Collection, Cooking Mama, Powerpuff Girls Z
            "CCUJ", "ACCE", "YPPJ",
            # deuxieme essai, 2026-12-11 : DQM Joker 2 Pro, WarioWare D.I.Y., Advance Wars, Sims 2 Animaux, Zoo Keeper, Zoo Tycoon
            "B2JJ", "UORE", "YW2E", "A4OP", "AZKP", "AZTP",
            # troisieme essai, 2026-12-11 : Pokemon Noir, Pokemon Noir 2
            "IRBO", "IREO",
            # zones (versions d'autres pays) portees par zone_port.py
            "AL7P", "AL7J", "ASJE", "ASJJ", "APDJ", "APDP", "APDK"}
# Ou le jeu s'arrete a l'essai de l'utilisateur (page du jeu et « Jeux compatibles ») : (anglais, francais), sans accents
# (polices du launcher). A enlever quand ce n'est plus vrai.
STOPS = {
    "ADAE": ("crashes after the professor's intro, when the game proper begins", "plante apres l'intro du professeur, au passage en jeu"),
    "IPKE": ("stuck in the professor's intro", "bloque pendant l'intro du professeur"),
    "ACVE": ("stuck on a cutscene after starting a game", "bloque sur une cinematique apres le debut de partie"),
    "ANDP": ("crashes after the menu", "plante apres le menu"),
    "ABHE": ("stuck on the first screens (Sofdec logo)", "bloque aux premiers ecrans (logo Sofdec)"),
}
# A augmenter quand le runtime, le traducteur ou les recettes changent : le launcher retelecharge et regenere.
TOOLCHAIN = 23
# Boite commune (GCC, Python, Capstone) des jeux qui ont leur propre runtime : a augmenter quand elle change.
COMMON = 2
# Hote Luau des mods en script (native/luau-host), publie avec la boite a outils.
LUAU_HOST = 1


def game_state(project, version, game):
    """Etat de la decompilation : code et donnees d'apres le rapport du projet, C d'apres ses sources.

    code = part du code identique a l'original ; c = part du code ecrite en C sans assembleur."""
    state = {}
    report = project / "build" / version / "report.json"
    if report.exists():
        m = json.loads(report.read_text(encoding="utf8", errors="replace")).get("measures", {})
        state["code"] = round(float(m.get("matched_code_percent", 0) or 0), 2)
        state["data"] = round(float(m.get("matched_data_percent", 0) or 0), 2)
    # overlays a la meme adresse : chacun compte pour lui, d'ou les fichiers mesures par leurs plages et non par adresse
    total = sum(game.functions[a][1] for a in game.main_addrs) + sum(
        size for funcs in game.ov_functions.values() for _, size, _ in funcs.values()) or 1
    in_c = 0
    for unit, ranges in game.units:
        path = project / unit
        if not unit.startswith("src/") or unit.startswith("src/data/") or not path.exists():
            continue
        if native_build.has_asm(path.read_text(errors="replace")):
            continue
        in_c += sum(e - s for s, e in ranges)
    state["c"] = round(min(100.0, 100.0 * in_c / total), 2)
    return state


def playability(code, runs):
    """Ce qu'a donne l'essai du jeu : jouable, plante, bloque ou demarre (native/GAMES.md)."""
    if code in PLAYABLE:
        return "playable"
    run = runs.get(code, "")
    if run.startswith("plante"):
        return "crash"
    if "affiche" in run and "rien" not in run:
        return "starts"
    return "stuck" if run else "untested"


def main():
    projects, rom_dir = Path(sys.argv[1]), Path(sys.argv[2])
    only = set(sys.argv[sys.argv.index("--only") + 1].split(",")) if "--only" in sys.argv else set()
    GAMES.mkdir(exist_ok=True)
    roms = {}
    for rom in sorted(rom_dir.glob("*.nds")):
        with open(rom, "rb") as f:
            roms.setdefault(f.read(16)[12:16].decode("ascii", "replace"), rom)
    runs = {}
    broken = set()  # construction en echec dans GAMES.md : le launcher ne saurait pas preparer le jeu
    games_md = HERE.parent / "GAMES.md"
    if games_md.exists():
        for line in games_md.read_text(encoding="utf8").splitlines():
            cells = [c.strip() for c in line.split("|")]
            if len(cells) > 5 and len(cells[2]) == 4:
                runs[cells[2]] = cells[5]
                if cells[4].startswith("echec"):
                    broken.add(cells[2])
    index = {}
    for project in native_build.project_dirs(projects):
        vc = native_build.project_code(project)
        if vc is None:
            continue
        version, code = vc
        if code in index or (only and code not in only):
            continue
        if code in broken:
            print(code, project.name, "construction en echec (GAMES.md) : pas de recette")
            continue
        rom = native_build.project_rom(project, roms)
        if rom is None:
            print(code, project.name, "pas de rom : pas de recette")
            continue
        try:
            game = native_build.Game(project, version)
            if not native_build.game_patches(code).get("overlays"):
                game.overlays = []
            game.multi = native_build.game_patches(code).get("overlays") == "multi"
            recipe.export(game, code, recipe.rom_sha1(rom), GAMES / (code + ".json.gz"))
        except Exception as e:
            print(code, project.name, "echec :", e)
            continue
        index[code] = {"status": "ok" if code in PLAYABLE else "experimental", "play": playability(code, runs), **game_state(project, version, game)}
        if code in STOPS:
            index[code]["stops"] = {"en": STOPS[code][0], "fr": STOPS[code][1]}
        print(code, project.name, (GAMES / (code + ".json.gz")).stat().st_size // 1024, "Ko")
    # une zone sans rapport de decompilation (projet fait pour le natif) : les chiffres de la version decompilee du jeu
    for code, entry in index.items():
        if "code" not in entry:
            sibling = next((e for c, e in sorted(index.items()) if c[:3] == code[:3] and c != code and "code" in e), None)
            if sibling:
                entry.update({k: sibling[k] for k in ("code", "data", "c")})
    # "runtime" (depot et version du runtime d'un jeu, release runtime-v<n>) se garde : il ne vient pas des projets
    old = json.loads((GAMES / "index.json").read_text(encoding="utf8")) if (GAMES / "index.json").exists() else {}
    for code, entry in old.get("games", {}).items():
        if code in index and "runtime" in entry:
            index[code]["runtime"] = entry["runtime"]
        if only and code not in only and code not in broken:
            index[code] = entry  # --only : les autres jeux gardent leur entree
    (GAMES / "index.json").write_text(json.dumps({"toolchain": TOOLCHAIN, "common": COMMON, "luau_host": LUAU_HOST, "games": index}, indent=1, sort_keys=True) + "\n", encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
