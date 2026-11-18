{
  lib,
  pkgs,
  config,
  ...
}:
{
  options.programs.modorganizer2.icon = lib.mkOption {
    type = lib.types.path;
    default = pkgs.runCommand "mo2-icon.png" { nativeBuildInputs = [ pkgs.icoutils ]; } ''
      # extracts the exe's icon group.
      wrestool -x -t 14 ${config.programs.modorganizer2.release}/ModOrganizer.exe > group.ico
      icotool -x -w 256 -o $out group.ico
    '';
    defaultText = lib.literalMD "the 256 pixel icon in the release's `ModOrganizer.exe`";
    description = "The icon shown on every instance's desktop launcher.";
  };

  config = lib.mkIf config.programs.modorganizer2.enable {
    xdg = {
      desktopEntries = {
        mo2-nxm-handler = {
          name = "Mod Organizer 2 NXM Handler";
          exec = "${lib.getExe config.programs.modorganizer2.package} nxm %u";
          mimeType = [ "x-scheme-handler/nxm" ];
          categories = [ "Game" ];
          terminal = false;
          noDisplay = true;
        };
      }
      # one launcher per instance, named after its slug, like `mo2-skyrimspecialedition.desktop`
      // lib.mapAttrs' (
        slug: instance:
        lib.nameValuePair "mo2-${slug}" {
          name = "Mod Organizer 2 (${instance.display_name})";
          exec = "${lib.getExe config.programs.modorganizer2.package} launch ${slug}";
          icon = "${config.programs.modorganizer2.icon}";
          categories = [ "Game" ];
          terminal = false;
        }
      ) config.programs.modorganizer2.settings.instances;

      mimeApps = {
        defaultApplications."x-scheme-handler/nxm" = [ "mo2-nxm-handler.desktop" ];
        associations.added."x-scheme-handler/nxm" = [ "mo2-nxm-handler.desktop" ];
      };
    };
  };
}
