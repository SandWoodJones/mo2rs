{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.instances = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              display_name = lib.mkOption {
                type = lib.types.str;
                example = "Skyrim Special Edition";
                description = "The name shown beside this instance's slug in shell completions and on its desktop launcher.";
              };

              game_name = lib.mkOption {
                type = lib.types.str;
                example = "Skyrim Special Edition";
                description = "Mod Organizer's own name for the game.";
              };

              dir = lib.mkOption {
                type = lib.types.str;
                example = lib.literalExpression ''"''${config.home.homeDirectory}/games/mo2/skyrim_se"'';
                description = "The directory this instance's Mod Organizer is installed into.";
              };

              app_id = lib.mkOption {
                type = lib.types.ints.u32;
                example = 489830;
                description = "The game's Steam app id.";
              };

              tricks = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                example = [
                  "xaudio2_7=native"
                  "xact"
                  "d3dcompiler_43"
                  "d3dcompiler_47"
                ];
                description = "winetricks verbs installed into this game's Proton prefix.";
              };

              plugins = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                example = [ "notes" ];
                description = "Names of the plugins installed into this instance.";
              };

              executables = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                example = [
                  "LOOT"
                  "SKSE"
                  "Bethini Pie"
                ];
                description = "Titles of the executables added to this instance's run menu.";
              };

              nxm_domains = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                example = [
                  "skyrimspecialedition"
                  "skyrim"
                ];
                description = "Nexus Mods game domains whose nxm:// links are downloaded by this instance, compared without case.";
              };

              seeds = {
                prefix = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  example = lib.literalExpression ''{ "users/steamuser/AppData/Local/LOOT/settings.toml" = ./loot-settings.toml; }'';
                  description = "Files copied into this game's Proton prefix when nothing is at their path yet, keyed by that path under drive_c.";
                };

                profile = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  example = lib.literalExpression ''{ "SkyrimCustom.ini" = ./SkyrimCustom.ini; }'';
                  description = "Files copied for every Mod Organizer profile in this instance when nothing is at their path yet, keyed by that path in the profile.";
                };
              };
            };
          }
        );
        default = { };
        description = "Mod Organizer instances, keyed by the game's Nexus domain.";
      };
    };
  };
}
