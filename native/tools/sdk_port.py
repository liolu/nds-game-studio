#!/usr/bin/env python3
"""Retrouve dans un nouveau jeu les fonctions du SDK que le runtime remplace, depuis les jeux qui les nomment deja.

  python sdk_port.py <dossier des projets> <projet cible> [--write] [--donors code,code]

Les fonctions du SDK Nitro sont les memes d'un jeu a l'autre quand la version du SDK est la meme. Pour chaque jeu
donneur (un projet dont les symboles ou l'entree de patches.json nomment des fonctions que le runtime connait), chaque
fonction nommee est cherchee dans le jeu cible par sa taille et ses octets, mots relogees et appels masques (la
signature de zone_port.py). Une fonction retenue doit etre unique dans la cible ; quand des donneurs ne sont pas
d'accord, la majorite gagne et l'ecart est signale. Les donnees (OSi_ThreadInfo, OSi_IrqThreadQueue) suivent le
pointeur lu depuis une fonction retrouvee.

Sans --write : affiche l'entree proposee pour patches.json (names, data, arm_stack, lift_parts). Avec --write : l'ajoute
a native/games/patches.json sans toucher aux cles deja la pour ce jeu.
"""
import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import zone_port
from zone_port import DEFAULT, Mapper, Side, hexa, runtime_words

PATCHES = HERE.parent / "games" / "patches.json"
DATA_NAMES = ("OSi_ThreadInfo", "OSi_IrqThreadQueue")
SDK = re.compile(r"(OS|OSi|TP|FS|FSi|RTC|PM|CARD|CARDi|SND|SNDi|MI|WM|PXI|CTRDG)_")


def gamecode(project):
    cfg = next(iter(sorted(Path(project).glob("config/*/arm9/config.yaml"))), None)
    if cfg is None:
        return None
    header = Path(project) / "extract" / cfg.parts[-3] / "header.yaml"
    if not header.exists():
        return None
    m = re.search(r"gamecode: (\w+)", header.read_text(errors="replace"))
    return m.group(1) if m else None


def dtcm_base(project):
    for y in Path(project).glob("extract/*/arm9/dtcm.yaml"):
        m = re.search(r"base_address: (\d+)", y.read_text(errors="replace"))
        if m:
            return int(m.group(1))
    return None


def projects(root):
    """Projets dsd sous root (jusqu'a trois niveaux : games/<L>/<jeu>)."""
    seen = set()
    for depth in ("*", "*/*", "*/*/*"):
        for cfg in sorted(Path(root).glob(depth + "/config/*/arm9/config.yaml")):
            p = cfg.parents[3]
            if p not in seen:
                seen.add(p)
                yield p


LIBC = {"memset", "memcpy", "memmove", "_ll_udiv", "_ll_sdiv", "_ll_mul", "_s32_div_f", "_u32_div_f", "_ull_mod", "_ll_mod"}


GAME_ONLY = {"main", "exit"}


def portable(n):
    """Noms qu'on reporte d'un jeu a l'autre : SDK et aides du compilateur, jamais un nom propre au runtime."""
    return bool(SDK.match(n)) or n in LIBC


def names_in_symbols(project, words, need=4):
    """Lecture rapide de symbols.txt du principal : le projet nomme-t-il au moins `need` fonctions du runtime ?"""
    n = 0
    for s in Path(project).glob("config/*/arm9/symbols.txt"):
        for line in s.read_text(errors="replace").splitlines():
            m = re.match(r"(\S+) kind:function", line)
            if m and m.group(1) in words and SDK.match(m.group(1)):
                n += 1
                if n >= need:
                    return True
    return False


def trusted():
    """Jeux dont l'entree de patches.json a ete verifiee en jeu (PLAYABLE d'export_recipes.py) : seuls donneurs par
    patches.json, pour qu'une entree proposee par cet outil ne serve pas de modele a son tour."""
    import export_recipes
    return set(export_recipes.PLAYABLE)


def donor_names(side, code, patches, words):
    """{adresse principale: nom} des fonctions que le runtime connait, symboles du projet puis patches.json."""
    out = {}
    for a, (n, size, _) in side.modules["main"]["funcs"].items():
        if not DEFAULT.match(n) and n in words and portable(n):
            out[a] = n
    if code in TRUSTED:
        for a, n in patches.get(code, {}).get("names", {}).items():
            if not n.startswith("nds_") and n not in GAME_ONLY:  # choix propres a ce jeu (exceptions C++, point d'entree)
                out[int(a, 16)] = n
    return out


def donor_data(side, code, patches):
    out = {}
    for n in DATA_NAMES:
        v = patches.get(code, {}).get("data", {}).get(n) if code in TRUSTED else None
        if v:
            out[n] = int(v, 16)
        elif n in side.game.data:
            out[n] = side.game.data[n]
    return out


PXI_TAG_TP = 6
# mot envoye a l'ARM7 (spi/common/type.h) : START 0x02000000 | END 0x01000000 | commande << 8
TP_COMMANDS = {0x03000000: "TP_RequestSamplingAsync", 0x02000100: "TP_RequestAutoSamplingStartAsync",
               0x03000200: "TP_RequestAutoSamplingStopAsync", 0x03000300: "TP_RequestSetStabilityAsync"}


def arm_insns(side, addr, size):
    import capstone
    raw = side.read("main", addr, size)
    if not raw:
        return []
    md = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_ARM)
    md.detail = True
    return list(md.disasm(raw, addr))


def constants(side, insns):
    """Valeurs que la fonction met dans un registre : litteraux (ldr rX, [pc, #]) et immediats (mov rX, #)."""
    import capstone.arm as A
    out = []
    for i in insns:
        ops = i.operands
        if i.mnemonic == "ldr" and len(ops) == 2 and ops[1].type == A.ARM_OP_MEM and ops[1].mem.base == A.ARM_REG_PC:
            at = (i.address + 8 + ops[1].mem.disp) & ~3
            w = side.read("main", at, 4)
            if w:
                out.append((i.address, int.from_bytes(w, "little")))
        elif i.mnemonic == "mov" and len(ops) == 2 and ops[1].type == A.ARM_OP_IMM:
            out.append((i.address, ops[1].imm & 0xFFFFFFFF))
    return out


def rtc_by_layout(dst, names):
    """RTC_GetDate, RTC_GetTime, RTC_GetDateTime d'apres leur place apres RTC_Init (meme unite de compilation, meme
    ordre dans tous les SDK vus) : lecture asynchrone puis son enveloppe synchrone, qui l'appelle en premier.
    Seulement si chaque enveloppe appelle bien la fonction juste avant elle."""
    have = {n: a for a, n in names.items()}
    init = have.get("RTC_Init")
    if init is None:
        return {}
    funcs = sorted(a for a, (_, size, thumb) in dst.modules["main"]["funcs"].items() if size and not thumb)
    if init not in funcs:
        return {}
    k = funcs.index(init)
    seq = funcs[k + 1:k + 7]
    if len(seq) < 6:
        return {}
    out = {}
    for n, (asy, syn) in zip(("RTC_GetDate", "RTC_GetTime", "RTC_GetDateTime"), (seq[0:2], seq[2:4], seq[4:6])):
        size = dst.modules["main"]["funcs"][syn][1]
        calls = [i.operands[0].imm for i in arm_insns(dst, syn, size) if i.mnemonic == "bl"]
        if size > 0x40 or not calls or calls[0] != asy:
            return {}
        out[n] = syn
    if "RTC_GetDateTimeAsync" in have and have["RTC_GetDateTimeAsync"] != seq[4]:
        return {}
    return {n: a for n, a in out.items() if n not in have}


def ge_wait_loops(dst):
    """Attentes de la fin d'envoi d'une liste 3D (NNS_G3dGeWaitSendDL) : ldr r0, =drapeau ; ldr r1, [r0, #k] ;
    cmp r1, #0 ; bne (le ldr) ; bx lr. Le drapeau tombe dans l'interruption de la FIFO 3D, que cette boucle sans
    registre ne laisse jamais passer ici : une accroche a l'entree la delivre."""
    found = []
    for a, (_, size, thumb) in dst.modules["main"]["funcs"].items():
        if thumb or size != 0x18:
            continue
        i = arm_insns(dst, a, 0x14)
        if (len(i) == 5 and i[0].mnemonic == "ldr" and "pc" in i[0].op_str and i[1].mnemonic == "ldr"
                and i[2].mnemonic == "cmp" and i[2].op_str.endswith("#0") and i[3].mnemonic == "bne"
                and i[3].operands[0].imm == i[1].address and i[4].mnemonic == "bx"):
            found.append(a)
    return found


def twl_shared(dst):
    """TwlSDK : PXI_IsCallbackReady lit les drapeaux de l'ARM7 dans la zone systeme a 0x02FFFC00 (+0x388), pas 0x027FFC00."""
    for a, (_, size, thumb) in dst.modules["main"]["funcs"].items():
        if thumb or not size or size > 0x40:
            continue
        insns = arm_insns(dst, a, size)
        if 0x02FFFC00 in [v for _, v in constants(dst, insns)] and any(i.op_str.endswith("#0x388]") for i in insns):
            return True
    return False


def thread_info_from_select(dst, sel, old_sdk):
    """OSi_ThreadInfo lu dans OS_SelectThread du jeu, forme du TwlSDK seulement : ldr r0, =X ; ldr r0, [r0, #0x24] (la
    liste des fils, a +8 de OSi_ThreadInfo), donc OSi_ThreadInfo = X + 0x1c ; les donneurs recopient X tel quel."""
    e = dst.modules["main"]["funcs"].get(sel)
    if not e or e[2] or not e[1]:
        return None
    insns = arm_insns(dst, sel, e[1])
    lits = [v for _, v in constants(dst, insns)]
    if len(insns) < 2 or not lits or insns[1].mnemonic != "ldr" or insns[1].operands[1].mem.base != insns[0].operands[0].reg:
        return None
    if insns[1].operands[1].mem.disp != 0x24:
        return None  # forme du TwlSDK seulement : les autres SDK chargent deja OSi_ThreadInfo (donneurs fiables)
    return lits[0] + 0x24 - 8


def dsprot_gates(target):
    """Fonctions de DS Protect (dsd : dsprot_range=...) : leurs octets sont chiffres dans la rom, le jeu les dechiffre en
    tournant ; rien de juste a traduire. Une porte les saute (verifications anti-copie, sans objet ici)."""
    out = []
    for f in Path(target).glob("config/*/arm9/symbols.txt"):
        for line in f.read_text(errors="replace").splitlines():
            m = re.match(r"\S+ kind:function\(.*dsprot_range=.* addr:0x([0-9a-f]+)", line)
            if m:
                out.append(int(m.group(1), 16))
    return out


def tp_by_command(dst, names):
    """Fonctions TP_Request* reconnues par le mot qu'elles envoient a l'ARM7 (etiquette PXI 6), quelle que soit la
    version du SDK ; puis TP_WaitCalibratedResult (attente brute puis TP_GetCalibratedPoint). Seulement pres des
    fonctions TP deja trouvees (la meme unite de compilation)."""
    have = {n: a for a, n in names.items()}
    anchors = [have[n] for n in have if n.startswith("TP_")]
    if not anchors:
        return {}
    lo, hi = min(anchors) - 0x1000, max(anchors) + 0x1000
    found = {}
    for a, (_, size, thumb) in sorted(dst.modules["main"]["funcs"].items()):
        if not (lo <= a < hi) or thumb or not size or size > 0x400 or a in names:
            continue
        insns = arm_insns(dst, a, size)
        vals = [v for _, v in constants(dst, insns)]
        if PXI_TAG_TP not in vals:
            continue
        hits = {TP_COMMANDS[v] for v in vals if v in TP_COMMANDS}
        if len(hits) == 1:
            found.setdefault(hits.pop(), []).append(a)
    out = {n: v[0] for n, v in found.items() if len(v) == 1 and n not in have}
    taken = set(names)
    cal, busy = have.get("TP_GetCalibratedPoint"), have.get("TP_WaitBusy")
    if cal and busy:
        cands, auto = [], []
        for a, (_, size, thumb) in dst.modules["main"]["funcs"].items():
            if not (lo <= a < hi) or thumb or not size or size > 0x40 or a in taken:
                continue
            calls = [i.operands[0].imm for i in arm_insns(dst, a, size) if i.mnemonic == "bl"]
            if len(calls) == 2 and calls[1] == cal:
                inner = dst.modules["main"]["funcs"].get(calls[0])
                if not (inner and inner[1]) or inner[2]:
                    continue
                inner_calls = [i.operands[0].imm for i in arm_insns(dst, calls[0], inner[1]) if i.mnemonic == "bl"]
                if busy in inner_calls:
                    cands.append(a)
                elif not inner_calls:
                    # attente brute sans TP_WaitBusy ni appel : lecture du dernier echantillon automatique
                    auto.append((a, calls[0]))
        if len(cands) == 1:
            out["TP_WaitCalibratedResult"] = cands[0]
        if len(auto) == 1:
            out["hle_tp_latest_calibrated"], out["hle_tp_latest_raw"] = auto[0]
    return out


FUZZY = ("OS_SelectThread", "OS_InitContext", "OS_SaveContext", "OS_LoadContext", "FSi_ReadRomCallback")


def skeleton(side, addr, size):
    """Instructions sans leurs immediats (mnemonique + registres), et les litteraux charges par indice."""
    insns = arm_insns(side, addr, size)
    sk = [i.mnemonic + " " + re.sub(r"#-?0x[0-9a-f]+|#-?\d+", "#", i.op_str) for i in insns]
    lits = {}
    for k, i in enumerate(insns):
        for at, v in constants(side, [i]):
            if i.mnemonic == "ldr":
                lits[k] = v
    return sk, lits


def fuzzy(dst, kept, wanted, data_votes):
    """Fonctions indispensables pas retrouvees a l'octet pres (SDK un peu different) : la fonction du jeu dont la suite
    d'instructions ressemble le plus a celle du donneur (>= 80 %, nettement devant la deuxieme). Les donnees lues par
    un litteral (OSi_ThreadInfo) suivent l'alignement des deux suites."""
    import difflib
    if not wanted:
        return {}
    cache = {}
    def tsk(a, size):
        if a not in cache:
            cache[a] = skeleton(dst, a, size)
        return cache[a]
    votes = defaultdict(Counter)
    why = {}
    for code, src, names in kept:
        inv = {n: a for a, n in names.items()}
        ddata = donor_data(src, code, {})  # symboles du projet seulement
        try:
            pd = json.loads(PATCHES.read_text(encoding="utf8")).get(code, {}).get("data", {}) if code in TRUSTED else {}
        except Exception:
            pd = {}
        for k, v in pd.items():
            ddata[k] = int(v, 16)
        for n in wanted:
            a = inv.get(n)
            entry = src.modules["main"]["funcs"].get(a) if a else None
            if not entry or not entry[1] or entry[2]:
                continue
            sk, lits = skeleton(src, a, entry[1])
            scored = []
            for t, (_, size, thumb) in dst.modules["main"]["funcs"].items():
                if thumb or not size or not (0.7 * entry[1] <= size <= 1.4 * entry[1]):
                    continue
                tk, tl = tsk(t, size)
                sm = difflib.SequenceMatcher(None, sk, tk, autojunk=False)
                if sm.real_quick_ratio() < 0.8 or sm.quick_ratio() < 0.8:
                    continue
                scored.append((sm.ratio(), t, sm, tl))
            scored.sort(key=lambda x: -x[0])
            if not scored or scored[0][0] < 0.8 or (len(scored) > 1 and scored[1][0] > scored[0][0] - 0.08):
                continue
            r, t, sm, tl = scored[0]
            votes[n][t] += 1
            why[n] = "%s %.0f %%" % (code, r * 100)
            # donnees : litteral du donneur egal (ou proche) a une donnee connue -> litteral aligne de la cible
            for i1, j1, size in sm.get_matching_blocks():
                for d in range(size):
                    v = lits.get(i1 + d)
                    tv = tl.get(j1 + d)
                    if v is None or tv is None:
                        continue
                    for dn, da in ddata.items():
                        if 0 <= da - v <= 0x40 and dn not in data_votes:
                            votes["@" + dn][tv + da - v] += 1
    out = {}
    for n, c in votes.items():
        (addr, k), *rest = c.most_common()
        if rest and rest[0][1] == k:
            continue
        if n.startswith("@"):
            data_votes.setdefault(n[1:], Counter())[addr] += k
        else:
            out[n] = (addr, k, why.get(n, ""))
    return out


def irq_queue(dst, dbase):
    """OSi_IrqThreadQueue d'apres OS_WaitIrq : la fonction qui lit les drapeaux d'interruption (DTCM + 0x3ff8, en un ou
    deux litteraux) et passe une autre adresse de la DTCM a OS_SleepThread. Une seule adresse trouvee, sinon rien."""
    if dbase is None:
        return None, False
    found = set()
    for a, (_, size, thumb) in dst.modules["main"]["funcs"].items():
        if thumb or not size or size > 0xC0:
            continue
        insns = arm_insns(dst, a, size)
        vals = {v for _, v in constants(dst, insns)}
        flags = bool({dbase + 0x3FF8, 0x3FF8} & vals) or (
            any(i.mnemonic == "add" and i.op_str.endswith("#0x3000") for i in insns)
            and any(i.mnemonic.startswith("ldr") and i.op_str.endswith("#0xff8]") for i in insns))
        # boucle d'attente : bl OS_SleepThread ; ldr ; ands ; beq en arriere
        loop = any(insns[k].mnemonic == "bl" and insns[k + 2].mnemonic in ("ands", "tst") and insns[k + 3].mnemonic == "beq"
                   and insns[k + 3].operands[0].imm < insns[k].address for k in range(len(insns) - 3))
        if not flags or not loop:
            continue
        # la file est le dernier litteral de la DTCM charge (il part a OS_SleepThread), parfois le debut meme de la DTCM
        dtcm = [v for at, v in constants(dst, insns) if dbase <= v < dbase + 0x3FF8]
        if dtcm:
            sleeps = [i.operands[0].imm for i in insns if i.mnemonic == "bl"]
            found.add((dtcm[-1], tuple(sleeps)))
    if len({q for q, _ in found}) > 1:
        # une autre attente (VBlank par OS_Halt...) ne charge que le debut de la DTCM pour ses drapeaux : pas la file
        found = {f for f in found if f[0] != dbase}
    if len({q for q, _ in found}) != 1:
        return None, False
    q, sleeps = found.pop()
    # vieux SDK : OS_SleepThread(queue) range le numero du fil en masque de 16 bits (ldrh / orr / strh dans la file)
    old = False
    for t in sleeps:
        e = dst.modules["main"]["funcs"].get(t)
        if e and e[1] and not e[2] and e[1] <= 0x80:
            mn = [i.mnemonic for i in arm_insns(dst, t, e[1])]
            if "ldrh" in mn and "strh" in mn:
                old = True
    return q, old


def port(root, target, donors_only=None, verbose=False, extra=None):
    global TRUSTED
    TRUSTED = trusted()
    patches = json.loads(PATCHES.read_text(encoding="utf8"))
    words = runtime_words()
    dst = Side(target)
    dcode = gamecode(target)
    index = defaultdict(list)
    for a, (_, size, _) in dst.modules["main"]["funcs"].items():
        if size:
            index[(size, dst.signature("main", a, size))].append(a)
    votes = defaultdict(Counter)  # nom -> Counter(adresse)
    data_votes = defaultdict(Counter)
    dtcm_votes = defaultdict(Counter)  # repli : meme decalage depuis le debut de la DTCM que chez les donneurs
    dbase = dtcm_base(target)
    used = []
    kept = []  # (code, Side, noms) des donneurs, pour la comparaison approchee
    for proj in projects(root):
        code = gamecode(proj)
        if not code or code == dcode or (donors_only and code not in donors_only):
            continue
        if Path(proj).resolve() == Path(target).resolve():
            continue
        if not (code in TRUSTED and patches.get(code, {}).get("names")) and not names_in_symbols(proj, words):
            continue  # rien a donner : ne pas charger le projet
        try:
            src = Side(proj)
        except (SystemExit, Exception) as e:  # projet incomplet : on passe
            if verbose:
                print("donneur %s illisible : %s" % (proj.name, e), file=sys.stderr)
            continue
        names = donor_names(src, code, patches, words)
        if len(names) < 4:
            continue
        found = {}
        hits = 0
        for a, n in names.items():
            entry = src.modules["main"]["funcs"].get(a)
            if not entry or not entry[1]:
                continue
            cand = index.get((entry[1], src.signature("main", a, entry[1])), [])
            if len(cand) == 1:
                votes[n][cand[0]] += 1
                found[("main", a)] = cand[0]
                hits += 1
        if not hits:
            continue
        used.append("%s %s (%d/%d)" % (code, proj.name, hits, len(names)))
        kept.append((code, src, names))
        m = Mapper(src, dst, found)
        sbase = dtcm_base(proj)
        for n, a in donor_data(src, code, patches).items():
            v = m.data(a)
            if v is not None:
                data_votes[n][v] += 1
            elif sbase is not None and dbase is not None and 0 <= a - sbase < 0x4000:
                dtcm_votes[n][dbase + a - sbase] += 1
    out_names, notes = {}, []
    for n, c in sorted(votes.items()):
        (addr, k), *rest = c.most_common()
        if rest:
            notes.append("%s : donneurs en desaccord %s" % (n, {hexa(a): v for a, v in c.items()}))
            if rest[0][1] == k:
                continue
        out_names[hexa(addr)] = n
    have = set(out_names.values())
    for n, (addr, k, why) in fuzzy(dst, kept, [n for n in FUZZY if n not in have], data_votes).items():
        out_names[hexa(addr)] = n
        notes.append("%s 0x%08x : comparaison approchee (%s)" % (n, addr, why))
    for n, a in tp_by_command(dst, {int(k, 16): v for k, v in out_names.items()}).items():
        out_names[hexa(a)] = n
        notes.append("%s 0x%08x : reconnue par sa commande ARM7" % (n, a))
    for n, a in rtc_by_layout(dst, {int(k, 16): v for k, v in out_names.items()}).items():
        out_names[hexa(a)] = n
        notes.append("%s 0x%08x : place apres RTC_Init (enveloppe de la lecture qui la precede)" % (n, a))
    q, old_sdk = irq_queue(dst, dbase)
    if old_sdk:
        notes.append("vieux SDK : file d'interruption en masque de numeros de fils -> nds_old_sdk")
    if q is not None:
        # lue dans le code meme du jeu : passe avant les donneurs (leur litteral recopie peut etre le debut de la DTCM)
        prev = data_votes.get("OSi_IrqThreadQueue")
        if prev and prev.most_common(1)[0][0] != q:
            notes.append("OSi_IrqThreadQueue : donneurs %s remplaces" % {hexa(a): v for a, v in prev.items()})
        data_votes["OSi_IrqThreadQueue"] = Counter({q: 1})
        notes.append("OSi_IrqThreadQueue 0x%08x : lue dans OS_WaitIrq (drapeaux en DTCM+0x3ff8)" % q)
    data = {}
    for n, c in dtcm_votes.items():
        if n not in data_votes:
            data_votes[n] = c
            notes.append("%s : pris au meme decalage de la DTCM que chez les donneurs" % n)
    for n, c in data_votes.items():
        (addr, k), *rest = c.most_common()
        if rest:
            notes.append("%s : donneurs en desaccord %s" % (n, {hexa(a): v for a, v in c.items()}))
        data[n] = hexa(addr)
    if extra:
        # noms d'une decompilation de la meme rom (adresse exacte) : ils l'emportent, seulement les noms que le runtime connait
        funcs = dst.modules["main"]["funcs"]
        for a, n in extra.items():
            if n in DATA_NAMES:
                data[n] = hexa(a)
            elif n in words and a in funcs:
                for k in [k for k, v in out_names.items() if v == n]:
                    del out_names[k]
                out_names[hexa(a)] = n
    sel = [int(k, 16) for k, v in out_names.items() if v == "OS_SelectThread"]
    t = thread_info_from_select(dst, sel[0], old_sdk) if sel else None
    if t is not None and data.get("OSi_ThreadInfo") != hexa(t) and "OSi_ThreadInfo" not in (extra or {}).values():
        notes.append("OSi_ThreadInfo 0x%08x : lu dans OS_SelectThread (au lieu de %s)" % (t, data.get("OSi_ThreadInfo")))
        data["OSi_ThreadInfo"] = hexa(t)
    entry = {"names": dict(sorted(out_names.items(), key=lambda kv: kv[0]))}
    if old_sdk:
        entry["values"] = {"nds_old_sdk": "1"}
    if twl_shared(dst):
        entry.setdefault("values", {})["nds_twl_shared"] = "1"
        notes.append("TwlSDK : zone systeme a 0x02FFFC00 -> nds_twl_shared")
    prot = dsprot_gates(target)
    if prot:
        entry["gates"] = {hexa(a): "nds_gate_skip" for a in prot}
        notes.append("DS Protect : %d fonctions chiffrees sautees (gates)" % len(prot))
    waits = ge_wait_loops(dst)
    if waits:
        entry["hooks"] = {hexa(a): "nds_hook_spin" for a in waits}
        entry.setdefault("values", {})["nds_gxfifo_irq"] = "1"
        notes.append("attente de liste 3D %s : accroche nds_hook_spin + nds_gxfifo_irq" % ", ".join(hexa(a) for a in waits))
    if data:
        entry["data"] = data
    return dcode, entry, used, notes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("projects", help="dossier des projets (donneurs)")
    ap.add_argument("target", help="projet du jeu a porter")
    ap.add_argument("--donors", default="", help="codes des donneurs, separes par des virgules")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("-v", "--verbose", action="store_true")
    ap.add_argument("--extra", help="fichier 'adresse nom' par ligne, tire d'une decompilation de cette rom")
    a = ap.parse_args()
    only = set(filter(None, a.donors.split(",")))
    extra = {}
    if a.extra:
        for line in Path(a.extra).read_text(encoding="utf8").splitlines():
            parts = line.split()
            if len(parts) >= 2:
                extra[int(parts[0], 16)] = parts[1]
    code, entry, used, notes = port(a.projects, a.target, only or None, a.verbose, extra)
    for u in used:
        print("donneur :", u, file=sys.stderr)
    for n in notes:
        print("A VOIR :", n, file=sys.stderr)
    want = {"OS_SelectThread", "OS_SaveContext", "OS_LoadContext", "OS_InitContext", "FSi_ReadRomCallback"}
    missing = sorted(want - set(entry["names"].values())) + [d for d in DATA_NAMES if d not in entry.get("data", {})]
    if missing:
        print("MANQUE :", ", ".join(missing), file=sys.stderr)
    print(json.dumps({code: entry}, indent=1))
    if a.write:
        patches = json.loads(PATCHES.read_text(encoding="utf8"))
        cur = patches.setdefault(code, {})
        if code not in trusted():
            for k in ("names", "data"):  # entree proposee par cet outil : refaite en entier
                cur.pop(k, None)
        if "values" in entry:
            cur.setdefault("values", {}).update(entry["values"])
        for k in ("names", "data", "hooks", "gates"):
            if k in entry:
                cur.setdefault(k, {}).update({x: y for x, y in entry[k].items() if x not in cur.get(k, {})})
        cur.setdefault("arm_stack", True)
        cur.setdefault("lift_parts", 4)
        if code not in trusted():
            cur.setdefault("mwcc_thumb_switch", True)
        PATCHES.write_text(json.dumps(patches, indent=1) + "\n", encoding="utf8", newline="\n")
        print("ecrit :", code, file=sys.stderr)


if __name__ == "__main__":
    main()
