#!/usr/bin/env python3
"""Porte un jeu natif vers une autre zone (version d'un autre pays) du meme jeu.

  python zone_port.py <projet connu> <code connu> <projet de la zone> <code de la zone> [--write]

Le code des zones d'un meme jeu est presque le meme, a d'autres adresses. Chaque fonction de la version connue est
retrouvee dans l'autre par ses octets, les mots relogees (appels, pointeurs) masques ; puis ce que patches.json dit de
la version connue (noms du SDK, donnees, accroches, valeurs d'adresses) est traduit aux adresses de la zone :
  - une adresse dans une fonction retrouvee -> meme decalage dans la fonction de la zone ;
  - une adresse de donnee -> la cible du meme pointeur (reloc) lu depuis une fonction retrouvee.
Les noms du projet connu que le runtime remplace (identifiants presents dans nitro-pc) passent aussi dans "names".
Sans --write : affiche l'entree proposee. Avec --write : l'ecrit dans native/games/patches.json.
"""
import argparse
import hashlib
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import native_build

RUNTIME = HERE.parent / "nitro-pc"
DEFAULT = re.compile(r"(func|sub|unk|lbl|data)_[0-9a-f]{8}$")


def version_of(project):
    cfg = next(iter(sorted(Path(project).glob("config/*/arm9/config.yaml"))), None)
    if cfg is None:
        sys.exit("pas de config dsd dans %s" % project)
    return cfg.parts[-3]


class Side:
    """Un projet : ses modules (principal, itcm, dtcm, overlays), leurs fonctions, relocs et octets."""

    def __init__(self, project):
        self.game = native_build.Game(project, version_of(project))
        cfg = self.game.root / "config" / self.game.version / "arm9"
        self.modules = {}  # cle ("main" ou numero d'overlay) -> {"funcs": {addr: (nom, taille, thumb)}, "relocs": {from: (kind, to)}}
        main_relocs = {}
        for m in [cfg] + [p for p in (cfg / "itcm", cfg / "dtcm") if p.exists()]:
            main_relocs.update(self.read_relocs(m / "relocs.txt"))
        self.modules["main"] = {"funcs": {a: self.game.functions[a] for a in self.game.main_addrs}, "relocs": main_relocs}
        for num, funcs in self.game.ov_functions.items():
            self.modules[num] = {"funcs": funcs, "relocs": self.read_relocs(cfg / "overlays" / ("ov%03d" % num) / "relocs.txt")}
        self.ov_images = {}
        if self.game.ov_functions:
            table = self.game.root / "extract" / self.game.version / "arm9_overlays"
            for num, base in re.findall(r"- id: (\d+)\s+base_address: (\d+)", (table / "overlays.yaml").read_text()):
                self.ov_images[int(num)] = (int(base), (table / ("ov%03d.bin" % int(num))).read_bytes())

    @staticmethod
    def read_relocs(path):
        out = {}
        if path.exists():
            for line in path.read_text(errors="replace").splitlines():
                r = re.match(r"from:0x([0-9a-f]+) kind:(\w+) to:0x([0-9a-f]+)", line)
                if r:
                    out[int(r.group(1), 16)] = (r.group(2), int(r.group(3), 16))
        return out

    def read(self, key, addr, n):
        if key != "main":
            base, raw = self.ov_images[key]
            return raw[addr - base : addr - base + n] if base <= addr < base + len(raw) else None
        for base, raw in self.game.image.values():
            if base <= addr < base + len(raw):
                return raw[addr - base : addr - base + n]
        return None

    def signature(self, key, addr, size):
        raw = self.read(key, addr, size)
        if not raw or len(raw) != size:
            return None
        b = bytearray(raw)
        relocs = self.modules[key]["relocs"]
        for at in range(addr, addr + size, 2):
            if at in relocs:
                for i in range(at - addr, min(at - addr + 4, size)):
                    b[i] = 0
        # appels ARM non relogees par dsd (vers une autre zone memoire) : masquer l'immediat de tout bl/blx
        if not self.modules[key]["funcs"].get(addr, ("", 0, False))[2]:
            for i in range(0, size - 3, 4):
                if (b[i + 3] & 0x0E) == 0x0A:
                    b[i] = b[i + 1] = b[i + 2] = 0
        return hashlib.sha1(bytes(b)).digest()


def match(src, dst):
    """(cle, adresse connue) -> adresse dans la zone, pour les fonctions retrouvees sans ambiguite."""
    found = {}
    for key, mod in src.modules.items():
        dkey = key
        if dkey not in dst.modules:
            continue
        index = defaultdict(list)
        for a, (_, size, _) in dst.modules[dkey]["funcs"].items():
            if size:
                index[(size, dst.signature(dkey, a, size))].append(a)
        pending = []
        for a, (_, size, _) in sorted(mod["funcs"].items()):
            if not size:
                # taille inconnue (assembleur de la bibliotheque) : seulement par le decalage des voisins
                pending.append((a, size, []))
                continue
            hits = index.get((size, src.signature(key, a, size)), [])
            if len(hits) == 1:
                found[(key, a)] = hits[0]
            else:
                pending.append((a, size, hits))
        # ambigus ou differents : meme decalage que les voisins retrouves avant et apres, et meme taille la-bas
        anchors = sorted((a, d) for (k, a), d in found.items() if k == key)
        import bisect
        keys = [a for a, _ in anchors]
        for a, size, hits in pending:
            i = bisect.bisect_left(keys, a)
            if hits and 0 < i < len(keys):
                # plusieurs fonctions identiques : celle qui tombe entre les memes voisins, la plus proche du decalage
                lo, hi = anchors[i - 1][1], anchors[i][1]
                inside = [h for h in hits if lo < h < hi]
                if inside:
                    want = a + anchors[i - 1][1] - anchors[i - 1][0]
                    found[(key, a)] = min(inside, key=lambda h: abs(h - want))
                    continue
            if 0 < i < len(keys):
                d1 = anchors[i - 1][1] - anchors[i - 1][0]
                d2 = anchors[i][1] - anchors[i][0]
                if d1 == d2:
                    cand = a + d1
                    entry = dst.modules[dkey]["funcs"].get(cand)
                    if entry and entry[1] == size and (not hits or cand in hits):
                        found[(key, a)] = cand
    return found


def runtime_words():
    words = set()
    for p in list(RUNTIME.rglob("*.c")) + list(RUNTIME.rglob("*.h")):
        words |= set(re.findall(r"\b[A-Za-z_]\w*\b", p.read_text(errors="replace")))
    return words


class Mapper:
    def __init__(self, src, dst, found):
        self.src, self.dst, self.found = src, dst, found
        self.misses = []

    def func_at(self, addr):
        """(cle, debut, decalage) de la fonction connue qui contient addr, principal d'abord."""
        for key, mod in self.src.modules.items():
            for f, (_, size, _) in mod["funcs"].items():
                if f <= addr < f + max(size, 1) and (key, f) in self.found:
                    return key, f, addr - f
        return None

    def code(self, addr):
        hit = self.func_at(addr)
        if hit is None:
            return None
        key, f, off = hit
        return self.found[(key, f)] + off

    def data(self, addr):
        """Adresse de donnee : suivre un pointeur vers elle depuis une fonction retrouvee."""
        votes = defaultdict(int)
        for key, mod in self.src.modules.items():
            for frm, (kind, to) in mod["relocs"].items():
                if kind != "load" or to != addr:
                    continue
                for f, (_, size, _) in mod["funcs"].items():
                    if f <= frm < f + size and (key, f) in self.found:
                        dfrm = self.found[(key, f)] + (frm - f)
                        r = self.dst.modules[key]["relocs"].get(dfrm)
                        if r:
                            votes[r[1]] += 1
                        break
        if not votes:
            # pas de pointeur direct : base d'une table voisine (pointeur vers addr - k)
            for key, mod in self.src.modules.items():
                for frm, (kind, to) in mod["relocs"].items():
                    if kind == "load" and 0 < addr - to <= 0x40:
                        for f, (_, size, _) in mod["funcs"].items():
                            if f <= frm < f + size and (key, f) in self.found:
                                r = self.dst.modules[key]["relocs"].get(self.found[(key, f)] + (frm - f))
                                if r:
                                    votes[r[1] + (addr - to)] += 1
                                break
        if not votes:
            return None
        best = max(votes.items(), key=lambda kv: kv[1])
        if len(votes) > 1:
            self.misses.append("donnee 0x%08x : plusieurs cibles %s" % (addr, {hex(k): v for k, v in votes.items()}))
        return best[0]

    def any(self, addr):
        if 0x027E0000 <= addr < 0x02800000 or 0x023C0000 <= addr < 0x02400000:
            return addr  # DTCM / fin de memoire : la meme dans toutes les zones
        return self.code(addr) or self.data(addr)


def hexa(v):
    return "0x%08x" % v


def port(src_proj, src_code, dst_proj, dst_code):
    src, dst = Side(src_proj), Side(dst_proj)
    patches = json.loads((HERE.parent / "games" / "patches.json").read_text(encoding="utf8"))
    sp = patches.get(src_code, {})
    for a, n in sp.get("names", {}).items():
        a = int(a, 16)
        for mod in src.modules.values():
            if a in mod["funcs"]:
                mod["funcs"][a] = (n, *mod["funcs"][a][1:])
    found = match(src, dst)
    total = sum(1 for mod in src.modules.values() for _, s, _ in mod["funcs"].values() if s)
    print("fonctions retrouvees : %d / %d" % (len(found), total), file=sys.stderr)
    m = Mapper(src, dst, found)
    out = {}
    fails = []

    def conv(a, kind="any"):
        v = int(a, 16)
        r = {"code": m.code, "data": m.data, "any": m.any}[kind](v)
        if r is None:
            fails.append("%s 0x%08x" % (kind, v))
            return None
        return hexa(r)

    # noms : ceux de patches.json, puis ceux du projet que le runtime connait
    words = runtime_words()
    names = {}
    for key, mod in src.modules.items():
        for a, (n, size, _) in mod["funcs"].items():
            if DEFAULT.match(n) or n not in words:
                continue
            if (key, a) in found:
                names[hexa(found[(key, a)])] = n
            elif key == "main":
                fails.append("nom %s (0x%08x) pas retrouve" % (n, a))
    if names:
        out["names"] = dict(sorted(names.items()))
    data = {}
    for n, a in sp.get("data", {}).items():
        v = conv(a, "any")
        if v:
            data[n] = v
    # donnees du projet que le runtime lit (OSi_ThreadInfo...) : de patches.json ou des symboles du projet connu
    for n in ("OSi_ThreadInfo", "OSi_IrqThreadQueue"):
        if n not in data and n in src.game.data:
            v = m.any(src.game.data[n])
            if v is None:
                fails.append("donnee %s pas retrouvee" % n)
            else:
                data[n] = hexa(v)
    if data:
        out["data"] = data
    for k in ("hooks", "exit_hooks", "gates"):
        if k in sp:
            out[k] = {}
            for a, fn in sp[k].items():
                v = conv(a, "code")
                if v:
                    out[k][v] = fn
    if "eh_end_catch" in sp:
        out["eh_end_catch"] = conv(sp["eh_end_catch"], "code")
    for k in ("entries", "merge"):
        if k in sp:
            out[k] = {}
            for a, size in sp[k].items():
                v = conv(a, "code")
                if v:
                    out[k][v] = size
    if "shared_regs" in sp:
        out["shared_regs"] = [[conv(lo, "code"), conv(hi, "code")] for lo, hi in sp["shared_regs"]]
    if "values" in sp:
        out["values"] = {}
        for k, v in sp["values"].items():
            if isinstance(v, str) and re.fullmatch(r"0x0[12][0-9a-f]{6}", v) and int(v, 16) > 0x02000000:
                out["values"][k] = conv(v, "any")
            else:
                out["values"][k] = v
    if "functions" in sp:
        out["functions"] = {}
        for k, n in sp["functions"].items():
            r = re.fullmatch(r"func_([0-9a-f]{8})", n)
            v = conv("0x" + r.group(1), "code") if r else n
            out["functions"][k] = "func_" + v[2:] if r and v else v
    for k, v in sp.items():
        if k not in out and k not in ("names", "data"):
            out[k] = v
    return out, fails + m.misses


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src_project")
    ap.add_argument("src_code")
    ap.add_argument("dst_project")
    ap.add_argument("dst_code")
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args()
    entry, fails = port(a.src_project, a.src_code, a.dst_project, a.dst_code)
    for f in fails:
        print("A VOIR :", f, file=sys.stderr)
    print(json.dumps({a.dst_code: entry}, indent=1))
    if a.write:
        path = HERE.parent / "games" / "patches.json"
        patches = json.loads(path.read_text(encoding="utf8"))
        patches[a.dst_code] = entry
        path.write_text(json.dumps(patches, indent=1) + "\n", encoding="utf8", newline="\n")
        print("ecrit :", a.dst_code, file=sys.stderr)


if __name__ == "__main__":
    main()
