#!/usr/bin/env python3
"""Ecrit la recette d'un seul jeu (une zone), sans toucher aux autres recettes ni a l'index.

  python export_zone.py <projet> <rom>
"""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import native_build
import recipe
import zone_port


def main():
    project, rom = Path(sys.argv[1]), Path(sys.argv[2])
    with open(rom, "rb") as f:
        code = f.read(16)[12:16].decode("ascii")
    game = native_build.Game(project, zone_port.version_of(project))
    patches = native_build.game_patches(code)
    if not patches:
        sys.exit("%s : pas d'entree dans patches.json (zone_port.py --write d'abord)" % code)
    if not patches.get("overlays"):
        game.overlays = []
    game.multi = patches.get("overlays") == "multi"
    out = HERE.parent / "games" / (code + ".json.gz")
    recipe.export(game, code, recipe.rom_sha1(rom), out)
    print(code, out.stat().st_size // 1024, "Ko")


if __name__ == "__main__":
    main()
