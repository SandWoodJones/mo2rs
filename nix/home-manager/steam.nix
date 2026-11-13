{
  lib,
  config,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.steam.dir = lib.mkOption {
        type = lib.types.str;
        default = "${config.home.homeDirectory}/.steam";
        defaultText = lib.literalExpression ''"''${config.home.homeDirectory}/.steam"'';
        description = "Steam's control directory, holding steam.pid and the client's logs.";
      };
    };
  };
}
