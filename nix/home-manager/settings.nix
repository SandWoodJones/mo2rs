{
  config,
  pkgs,
  lib,
  ...
}:
let
  toml = pkgs.formats.toml { };
  generated = toml.generate "mo2rs-config.toml" (
    lib.filterAttrsRecursive (_: value: value != null) config.programs.modorganizer2.settings
  );
in
{
  options.programs.modorganizer2 = {
    enable = lib.mkEnableOption "Mod Organizer 2 instances managed by mo2";

    settings = lib.mkOption {
      type = lib.types.submodule { freeformType = toml.type; };
      default = { };
      description = "Written to {file}`$XDG_CONFIG_HOME/mo2rs/config.toml`.";
    };
  };

  config = lib.mkIf config.programs.modorganizer2.enable {
    xdg.configFile."mo2rs/config.toml".source = pkgs.runCommand "mo2rs-config.toml" { } ''
      ${lib.getExe config.programs.modorganizer2.package} --config ${generated} check
      cp ${generated} $out
    '';
  };
}
