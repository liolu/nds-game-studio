#!/usr/bin/env python3
"""Ecrit crates/engine/src/ds_catalog.tsv : tous les jeux DS et leurs versions, pour la liste « Jeux compatibles » du launcher.

  python tools/ds_catalog.py <jeux-ds-versions.html> [dossier des roms No-Intro]

Avec le dossier des roms (fichiers « 0553 - LEGO Star Wars II ... (USA).nds »), le code de chaque version est lu dans l'en-tete
de sa rom (16 octets) ; sans, seules les versions decompilees ont leur code.

La source est la page jeux-ds-versions.html (liste No-Intro : titre, numero de sortie, zones, langues, revision, drapeaux),
dont les versions qui ont une decompilation portent leur code de jeu (ex. AL7E). Le launcher croise ce code avec l'index des
jeux natifs (native/games/index.json) et les mods du depot de base. Un mauvais dump est laisse de cote quand la meme sortie
existe en bon dump ; sinon il reste, avec le drapeau « Mauvais dump ».

Une ligne par version, separee par des tabulations :
  titre, numero, zones (virgules), langues, revision, drapeaux (virgules), sorte (jeu, demo, unl), code du jeu (vide si inconnu)
"""
import json
import re
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates" / "engine" / "src" / "ds_catalog.tsv"
SKIP = {"Mauvais dump"}


def clean(text):
    return str(text).replace("\t", " ").replace("\n", " ").strip()


def rom_codes(folder):
    """Nom de fichier sans extension (« 0553 - LEGO ... (USA) ») -> code du jeu lu dans l'en-tete."""
    codes = {}
    for rom in Path(folder).iterdir():
        if rom.suffix.lower() not in (".nds", ".dsi", ".ids"):
            continue
        with open(rom, "rb") as f:
            code = f.read(16)[12:16].decode("ascii", "replace")
        if re.fullmatch(r"[0-9A-Z]{4}", code):
            codes[rom.stem] = code
    return codes


def main():
    page = Path(sys.argv[1]).read_text(encoding="utf8")
    data = json.loads(re.search(r"const DATA\s*=\s*(\[.*?\]);\n", page, re.S).group(1))
    codes = rom_codes(sys.argv[2]) if len(sys.argv) > 2 else {}
    lines = []
    for game in data:
        good_numbers = {v["n"] for v in game["v"] if not SKIP & set(v.get("f", []))}
        for v in game["v"]:
            bad = bool(SKIP & set(v.get("f", [])))
            # Un mauvais dump reste quand c'est la seule copie de cette sortie
            if bad and v["n"] in good_numbers:
                continue
            code = (v.get("dc") or {}).get("gc", "") or codes.get(f"{v['n']} - {v['name']}", "")
            flags = v.get("f", [])
            row = [game["t"], v["n"], ",".join(v["r"]), v.get("l", ""), v.get("rv", ""), ",".join(flags), v.get("k", "jeu"), code]
            lines.append("\t".join(clean(c) for c in row))
    OUT.write_text("\n".join(lines) + "\n", encoding="utf8", newline="\n")
    print(len(data), "jeux,", len(lines), "versions ->", OUT, OUT.stat().st_size // 1024, "Ko")


if __name__ == "__main__":
    main()
