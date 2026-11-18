{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.executables = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              tree = lib.mkOption {
                type = lib.types.nullOr lib.types.path;
                default = null;
                example = lib.literalExpression "./bethini-pie";
                description = "The program's files, copied into each instance's `tools/<title>` directory. Null means none.";
              };

              binary = lib.mkOption {
                type = lib.types.str;
                example = "{tree}/Bethini.exe";
                description = "The program started from the run menu.";
              };

              arguments = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                example = [
                  "--game={game_name}"
                  "--game-path={game}"
                ];
                description = "Arguments passed to the program.";
              };

              working_directory = lib.mkOption {
                type = lib.types.nullOr lib.types.str;
                default = null;
                example = "{game}";
                description = "The directory the program is started in. Null means `binary`'s parent directory.";
              };

              toolbar = lib.mkOption {
                type = lib.types.bool;
                default = false;
                description = "Whether the program is pinned to Mod Organizer's toolbar.";
              };

              own_icon = lib.mkOption {
                type = lib.types.bool;
                default = true;
                description = "Whether the run menu shows the program's own icon rather than Mod Organizer's.";
              };

              hide = lib.mkOption {
                type = lib.types.bool;
                default = false;
                description = "Whether the program is hidden from the run menu.";
              };

              steam_app_id = lib.mkOption {
                type = lib.types.nullOr lib.types.ints.u32;
                default = null;
                example = 489830;
                description = "The Steam app id passed to the program as `SteamAppId`. Null means none.";
              };
            };
          }
        );
        default = { };
        description = "Programs added to Mod Organizer's run menu in the instances that list them, keyed by title.\nIn their paths and arguments, `{game}` is expanded to the game's directory, `{instance}` to the instance's directory, `{game_name}` to the instance's `game_name` and `{tree}` to the directory `tree` is copied into.";
      };
    };
  };
}
