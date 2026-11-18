{
  lib,
  config,
  ...
}:
{
  options.programs.modorganizer2.package = lib.mkOption {
    type = lib.types.package;
    defaultText = lib.literalExpression "mo2rs.packages.\${pkgs.stdenv.hostPlatform.system}.default";
    description = "The mo2 package added to {option}`home.packages`.";
  };

  config = lib.mkIf config.programs.modorganizer2.enable {
    home.packages = [ config.programs.modorganizer2.package ];
  };
}
