# Makes the static filled instance of Material Symbols Rounded, for GPUI,
# which draws a variable font at its default instance only (outlined).
# usage: fonts-filled.py VARIABLE.ttf OUT.ttf
import sys

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FAMILY = "Material Symbols Rounded Filled"
POSTSCRIPT = "MaterialSymbolsRoundedFilled-Regular"

source, out = sys.argv[1:]
font = instancer.instantiateVariableFont(
    TTFont(source), {"FILL": 1, "wght": 400, "GRAD": 0, "opsz": 24}
)
# A family of its own, so it sits beside the outlined font.
names = font["name"]
for record in list(names.names):
    if record.nameID in (16, 17, 21, 22, 25):
        names.removeNames(nameID=record.nameID)
for platform in ((3, 1, 0x409), (1, 0, 0)):
    names.setName(FAMILY, 1, *platform)
    names.setName("Regular", 2, *platform)
    names.setName(FAMILY, 4, *platform)
    names.setName(POSTSCRIPT, 6, *platform)
if "STAT" in font:
    del font["STAT"]
font.save(out)
