"""Gera pesos fixos da Inter a partir do arquivo variável. Uso: python3 tools/fontes.py inter.woff2 assets/fonts"""
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
for nome, peso in (("r", 440), ("m", 600), ("b", 740)):
    f = TTFont(sys.argv[1]); f.flavor = None
    eixos = {a.axisTag: a.defaultValue for a in f["fvar"].axes}; eixos["wght"] = peso
    f = instantiateVariableFont(f, eixos)
    for t in ("GPOS", "GSUB", "GDEF", "STAT", "HVAR", "MVAR", "gvar"):
        if t in f: del f[t]
    f.save(f"{sys.argv[2]}/inter-{nome}.ttf")
