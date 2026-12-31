#!/bin/sh
set -eu

source_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
output=${1:-"$source_dir/../target/wayfire-plugin"}
mkdir -p "$output"

# Wayfire's SDK supplies the matching wlroots headers and compiler flags.
# Word splitting is required for pkg-config's list of flags.
# shellcheck disable=SC2046
"${CXX:-c++}" -std=c++20 -fPIC -shared -Wall -Wextra \
    $(pkg-config --cflags wayfire) "$source_dir/input-activity.cpp" \
    -o "$output/libcomputer_use_input_activity.so" $(pkg-config --libs wayfire)
printf '%s\n' "$output/libcomputer_use_input_activity.so"
