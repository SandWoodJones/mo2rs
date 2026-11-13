{
  pkgs,
  lib,
  config,
  ...
}:
{
  options.programs.modorganizer2 = {
    release = lib.mkOption {
      type = lib.types.package;
      default = pkgs.stdenvNoCC.mkDerivation (finalAttrs: {
        pname = "modorganizer2";
        version = "2.5.2";

        src = pkgs.fetchurl {
          url = "https://github.com/ModOrganizer2/modorganizer/releases/download/v${finalAttrs.version}/Mod.Organizer-${finalAttrs.version}.7z";
          hash = "sha256-5jdu/Yf9Xd2VrulZQF6PBnr6Um6mwsDFqgPFEIv0qBU=";
        };

        nativeBuildInputs = [ pkgs.p7zip ];
        dontUnpack = true;

        installPhase = ''
          mkdir -p $out
          7z x -y -o$out $src
        '';
      });
      defaultText = lib.literalMD "Mod Organizer 2.5.2, the upstream Windows release";
      description = "The Mod Organizer build instances are installed from.";
    };

    settings = lib.mkOption {
      type = lib.types.submodule {
        options.release = {
          version = lib.mkOption {
            type = lib.types.str;
            readOnly = true;
            description = "The Mod Organizer version, recorded in every instance's ModOrganizer.ini.";
          };

          tree = lib.mkOption {
            type = lib.types.str;
            readOnly = true;
            description = "The unpacked release, the directory holding ModOrganizer.exe.";
          };
        };
      };
    };
  };

  config.programs.modorganizer2.settings.release = {
    inherit (config.programs.modorganizer2.release) version;
    tree = "${config.programs.modorganizer2.release}";
  };
}
