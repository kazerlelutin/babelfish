import bz2
import json
import unicodedata
from collections import defaultdict

INITIALS=dict(zip("b p m f d t n l g k h j q x zh ch sh r z c s".split(),"ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙ"))
FINALS=dict(zip("a o e ê ai ei ao ou an en ang eng er i ia io ie iao iu ian in iang ing u ua uo uai ui uan un uang ueng ong ü üe üan ün iong".split(),"ㄚ ㄛ ㄜ ㄝ ㄞ ㄟ ㄠ ㄡ ㄢ ㄣ ㄤ ㄥ ㄦ ㄧ ㄧㄚ ㄧㄛ ㄧㄝ ㄧㄠ ㄧㄡ ㄧㄢ ㄧㄣ ㄧㄤ ㄧㄥ ㄨ ㄨㄚ ㄨㄛ ㄨㄞ ㄨㄟ ㄨㄢ ㄨㄣ ㄨㄤ ㄨㄥ ㄨㄥ ㄩ ㄩㄝ ㄩㄢ ㄩㄣ ㄩㄥ".split()))
def convert(s):
    tone=""
    letters=""
    for c in unicodedata.normalize("NFD",s.lower()):
        if c in "\u0304\u0301\u030c\u0300":
            tone=dict(zip("\u0304\u0301\u030c\u0300",["","ˊ","ˇ","ˋ"]))[c]
        elif c=="\u0308" and letters.endswith("u"):
            letters=letters[:-1]+"ü"
        elif c=="\u0302" and letters.endswith("e"):
            letters=letters[:-1]+"ê"
        else:
            letters+=c
    if letters.startswith("y"):
        rest=letters[1:]
        letters={"u":"ü","ue":"üe","uan":"üan","un":"ün","i":"i","in":"in","ing":"ing","ong":"iong"}.get(rest,"i"+rest)
    elif letters.startswith("w"):
        rest=letters[1:]
        letters={"u":"u","eng":"ueng"}.get(rest,"u"+rest)
    initial=next((x for x in sorted(INITIALS,key=len,reverse=True) if letters.startswith(x)),"")
    final=letters[len(initial):]
    if initial in ("j","q","x") and final.startswith("u"):
        final="ü"+final[1:]
    if initial in ("zh","ch","sh","r","z","c","s") and final=="i":
        return INITIALS[initial]+tone
    if final not in FINALS:
        return None
    return INITIALS.get(initial,"")+FINALS[final]+tone

def build():
    index=defaultdict(set)
    with bz2.open("/usr/share/unicode/Unihan_Readings.txt.bz2","rt",encoding="utf-8") as file:
        for line in file:
            if "\tkMandarin\t" not in line:
                continue
            code,_,readings=line.strip().split("\t")
            char=chr(int(code[2:],16))
            # Big5 provides a useful traditional-character subset.
            try:
                char.encode("big5")
            except UnicodeEncodeError:
                continue
            for reading in readings.split():
                key=convert(reading)
                if key:
                    index[key].add(char)
    return {key:sorted(chars) for key,chars in index.items()}

if __name__=="__main__":
    print(json.dumps(build(),ensure_ascii=False))
