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
    # one launcher per instance, named after its slug, like `mo2-skyrimspecialedition.desktop`
    xdg.desktopEntries = lib.mapAttrs' (
      slug: instance:
      lib.nameValuePair "mo2-${slug}" {
        name = "Mod Organizer 2 (${instance.display_name})";
        exec = "${lib.getExe config.programs.modorganizer2.package} launch ${slug}";
        icon = "${config.programs.modorganizer2.icon}";
        categories = [ "Game" ];
        terminal = false;
      }
    ) config.programs.modorganizer2.settings.instances;
  };
}
