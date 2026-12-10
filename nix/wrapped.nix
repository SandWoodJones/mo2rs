{
  lib,
  symlinkJoin,
  makeWrapper,
  protontricks,
  steam,
  procps,
  xvfb-run,
  mo2rs-unwrapped,
}:
symlinkJoin {
  inherit (mo2rs-unwrapped) version;

  pname = "mo2rs";
  paths = [ mo2rs-unwrapped ];
  nativeBuildInputs = [ makeWrapper ];
  postBuild = ''
    wrapProgram $out/bin/mo2 --prefix PATH : ${
      lib.makeBinPath [
        # Steam's sandbox hides `/tmp` by default and `mo2 nxm` needs it to reach the wineserver of a running MO2.
        (protontricks.override { steam = steam.override { privateTmp = false; }; })
        procps
        xvfb-run
      ]
    }
  '';
  meta.mainProgram = "mo2";
}
