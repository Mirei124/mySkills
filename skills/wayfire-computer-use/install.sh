#!/bin/sh
set -eu

source_dir=$(CDPATH='' cd -P -- "$(dirname -- "$0")" && pwd)
destination="$HOME/.agents/skills/wayfire-computer-use"
binary=target/release/wayfire-computer-use

cd "$source_dir"
./build.sh
"$binary" --help >/dev/null

# Running the installed copy already rebuilt the executable in place.
if [ ! "$source_dir" -ef "$destination" ]; then
    install -d "$destination" "$destination/target/release"
    install -m 644 SKILL.md Cargo.toml Cargo.lock mcp_server.py mcp_actions.py "$destination/"
    install -m 755 build.sh install.sh "$destination/"
    install -d "$destination/agents" "$destination/references" "$destination/src" "$destination/takeover"
    install -m 644 agents/*.yaml "$destination/agents/"
    install -m 644 references/*.md "$destination/references/"
    install -m 644 src/*.rs "$destination/src/"
    install -m 644 takeover/*.cpp "$destination/takeover/"
    install -m 755 takeover/build.sh "$destination/takeover/"
    install -m 755 "$binary" "$destination/$binary"
fi

printf 'Installed Wayfire Computer Use in %s\n' "$destination"
