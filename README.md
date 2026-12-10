# mo2rs

Declarative [Mod Organizer 2](https://github.com/ModOrganizer2/modorganizer) instances on Linux.

`mo2` installs the portable Windows build of Mod Organizer into a directory per game, runs it in that game's Proton prefix, and keeps every instance matching one TOML file: its plugins, run-menu programs, the prefix's winetricks verbs and fonts, and the files seeded into the prefix and profiles.
Editing the file and launching again applies the change.

## What it does

- **`mo2 launch <instance>`** syncs the instance, starts Steam if it isn't running, and starts Mod Organizer in the game's Proton prefix.
- **`mo2 sync`** installs every instance in the config, and tears down the ones removed from it, skipping instances already in sync.
- **`mo2 snapshot <instance>`** records every file of every mod in `<dir>/manifests/`, sorted into files from the mod's installation archive unchanged, files changed since, and files added. Files no archive can restore are backed up.
- **`mo2 verify <instance>`** checks every mod file against its manifest, and every backup against its SHA-256.
- **`mo2 restore <instance> [mod] [path]`** lists the changed or missing files that have a backup, restoring them with `--apply`.
- **`mo2 nexus <url>`** prints the ids, file name and hash that pin a Nexus Mods file, for fetching it reproducibly. Needs a Nexus Mods personal API key.
- **`mo2 check`** parses the config and reports every problem without changing anything.

`nxm://` links go to the instance whose `nxm_domains` lists the link's game, starting its Mod Organizer if none is running.

## Requirements

- Steam with Proton, and each game launched once from Steam, so its Proton prefix exists.
- `protontricks`, `xvfb-run` and `pgrep` on `PATH`.
- An unpacked Mod Organizer 2 release.
- A desktop portal for opening folders and text files from Mod Organizer.

## Installing

### With Home Manager

Add the flake to your inputs:

```nix
inputs.mo2rs.url = "github:SandWoodJones/mo2rs";
```

Add `inputs.mo2rs.homeManagerModules.default` to your Home Manager modules, and declare your instances under `programs.modorganizer2.settings`:

```nix
{ config, ... }:
{
  programs.modorganizer2 = {
    enable = true;
    settings.instances.skyrimspecialedition = {
      display_name = "Skyrim Special Edition";
      game_name = "Skyrim Special Edition";
      dir = "${config.home.homeDirectory}/games/mo2/skyrim_se";
      app_id = 489830;
      nxm_domains = [
        "skyrimspecialedition"
        "skyrim"
      ];
    };
  };
}
```

### Without Nix

Build with Cargo:

```sh
cargo install --path .
```

Then:

1. Unpack a [Mod Organizer 2 release](https://github.com/ModOrganizer2/modorganizer/releases) archive somewhere, and point `[release]` at it.
2. Write `~/.config/mo2rs/config.toml`, starting from [`config.example.toml`](config.example.toml), and run `mo2 check`.
3. To handle `nxm://` links, add a desktop entry that runs `mo2 nxm %u` for `x-scheme-handler/nxm`, and make it the default handler.

## Configuration

`mo2` reads `$XDG_CONFIG_HOME/mo2rs/config.toml`, or the file given with `--config`. [`config.example.toml`](config.example.toml) documents every key.
