# waity

A waiting lobby for a Paper Minecraft server. waity listens on the public port, starts the server when a whitelisted player joins, and stops it again when nobody is online.

While the server boots, players wait in a lobby that is part of waity itself: a void parkour course with checkpoints, chat, and note block music. When the server is up they are moved over without reconnecting. On the server, `/lobby` takes a player back to the lobby and `/back` returns them.

The lobby speaks Minecraft 26.3 and is a single Rust binary that uses about 20 MB of memory.

## Setup

You need a Paper 26.3 server and Rust 1.88 or newer (install it with [rustup](https://rustup.rs)).

1. Start the Paper server once by hand, accept the EULA, and whitelist yourself from its console with `whitelist add <name>`. waity only lets whitelisted players in, and it runs the server without a console. Later commands go through RCON, for example with `waity-rcon`.

2. Stop the server, move it off the public port, and let waity speak for it. In `server.properties`:

   ```properties
   server-ip=127.0.0.1
   server-port=25570
   online-mode=true
   white-list=true
   accepts-transfers=true
   function-permission-level=3
   ```

   In `config/paper-global.yml`, set `proxies.proxy-protocol` to `true`. This is required: waity announces each player's real address to Paper, and Paper rejects the connection if it does not expect that.

3. Put an executable `start.sh` in the server directory. It must `exec` java so that waity can stop the server. [deploy/start.sh](deploy/start.sh) is an example.

4. Install waity:

   ```sh
   cargo install --git https://github.com/gigantino/waity --bin waity
   ```

   Or build every binary from a checkout with `cargo build --release`; they land in `target/release/`.

5. Run it on the port players connect to. `-public` is the address players type into their game:

   ```sh
   waity -dir /srv/minecraft/server -public play.example.com -name "My Server"
   ```

   `waity -h` lists every flag. [deploy/waity.service](deploy/waity.service) is a systemd unit; it expects the binary in `/usr/local/bin`, while `cargo install` puts it in `~/.cargo/bin`.

6. To give players `/lobby` instead of `/trigger lobby`, add an alias to Paper's `commands.yml`:

   ```yaml
   aliases:
     lobby:
     - trigger lobby
   ```

waity writes the data pack behind `/lobby` into the world folder each time it starts the server.

## Options

- `-hold <file>`: while the file exists, waity does not start the server and players stay in the lobby. A server that is already running keeps running.
- `-idle 10m`: how long the server may sit empty before waity stops it. A player visiting the lobby counts as online.
- `-tips <file>`: one line per tip. waity posts a random one in the server chat every `-tip-every`, and only while somebody is moving. Needs RCON.
- `-players <file>`: waity keeps the file up to date with how many players are on the server and in the lobby. Give the same file to `waity-bot -players` and the bot shows the counts as its Discord status.
- `-lobby-ping <ms>`: the ping shown for every player in the lobby.
- `-denied-hint "..."`: a second line for the kick message that players who are not whitelisted see.

RCON means `enable-rcon=true` and an `rcon.password` in `server.properties`. The port defaults to 25575.

## Discord bot

`waity-bot` lets people whitelist themselves and lets admins edit the tips. It needs RCON to reload the whitelist.

```sh
cargo install --git https://github.com/gigantino/waity --bin waity-bot
DISCORD_TOKEN=... waity-bot -dir /srv/minecraft/server -links /srv/minecraft/links.json -address play.example.com -tips /srv/minecraft/tips.txt
```

- `/whitelist username` adds the Minecraft account, one per Discord member, and sets the member's nickname to it. `-links` is the file that remembers who added which account.
- `/protip add|list|remove` manages the tips file. Administrators only, and only registered when `-tips` is set.

Invite the bot with the `bot` and `applications.commands` scopes and the Manage Nicknames permission. Set `DISCORD_GUILD_ID` to register the commands in one server only. [deploy/waity-bot.service](deploy/waity-bot.service) is a systemd unit that reads `DISCORD_TOKEN` from a `bot.env` file.

## Changing the lobby

The lobby world is a recording of what a real server sends a joining player, embedded in the binary from [src/lobby/world](src/lobby/world).

1. Edit `generate.py` and run it. It writes the course as a data pack in `datapack/` and the checkpoint zones as `course.json`.
2. Set up a second Paper server to build in. In its `server.properties`:

   ```properties
   online-mode=false
   server-port=25572
   gamemode=adventure
   allow-flight=true
   view-distance=16
   network-compression-threshold=-1
   level-type=minecraft\:flat
   generator-settings={"layers"\:[{"block"\:"minecraft\:air","height"\:1}],"biome"\:"minecraft\:the_void"}
   ```

   Copy `sky/` and `datapack/` into the world's `datapacks` folder and start the server.
3. From its console run `forceload add -32 -32 32 200`, `function lobby:build` and `forceload remove all`. Stop the server, delete the copied `datapack/` so only `sky/` stays, and start it again.
4. Record the result and rebuild waity:

   ```sh
   cargo run --release --bin record -- -addr 127.0.0.1:25572
   ```

The songs are written as note names in [src/lobby/music.rs](src/lobby/music.rs).

## Kubernetes

[deploy/k8s](deploy/k8s) holds Kustomize manifests that run waity and Paper in one pod, and [deploy/infra](deploy/infra) has OpenTofu and Flux to run them on a local kind cluster, with tofu state in S3 on an AWS emulator. With [mise](https://mise.jdx.dev):

```sh
mise install
mise run up
mise run e2e
```

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets
cargo fmt --check
```

`waity-rcon` is installed the same way as the other binaries (`--bin waity-rcon`).
