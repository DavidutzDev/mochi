# The fonts the shell's `Theme` loads, under the names it looks for: Inter
# for text, and Material Symbols Rounded for icons. mochid finds them
# through `MOCHI_FONTS`, which the package and the dev shell set.
#
# The GPUI interface draws variable fonts at their default instance only,
# so it also gets static ones: Inter's weights in `Inter.ttc`, and the
# filled icons as `MaterialSymbolsRoundedFilled.ttf`, made here.
{
  runCommand,
  inter,
  material-symbols,
  python3,
}:

runCommand "mochi-fonts"
  {
    nativeBuildInputs = [ (python3.withPackages (ps: [ ps.fonttools ])) ];
  }
  ''
    mkdir $out
    ln -s ${inter}/share/fonts/truetype/InterVariable.ttf $out/InterVariable.ttf
    ln -s ${inter}/share/fonts/truetype/Inter.ttc $out/Inter.ttc
    symbols="${material-symbols}/share/fonts/truetype/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf"
    ln -s "$symbols" $out/MaterialSymbolsRounded.ttf
    python3 ${./fonts-filled.py} "$symbols" $out/MaterialSymbolsRoundedFilled.ttf
  ''
