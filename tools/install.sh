#!/bin/bash
# Puts berth among your programs, in your own folders and without sudo; or takes it away again.
#
#   tools/install.sh            builds it, and installs to ~/.local
#   tools/install.sh --remove   takes away what the first one put there; settings stay
#
# PREFIX=/usr/local tools/install.sh installs elsewhere.
set -euo pipefail
here=$(dirname "$(dirname "$(realpath "$0")")")
prefix=${PREFIX:-$HOME/.local}
bin=$prefix/bin/berth
entry=$prefix/share/applications/berth.desktop
icon=$prefix/share/icons/hicolor/scalable/apps/berth.svg

case ${1-} in
    "") ;;
    --remove)
        rm -fv -- "${bin:?}" "${entry:?}" "${icon:?}"
        exit ;;
    *) sed -n '2,/^set /{/^#/p}' "$0"; exit 2 ;;
esac

cargo build --release --locked --manifest-path "$here/Cargo.toml"
target=${CARGO_TARGET_DIR:-$here/target}
install -Dm755 "$target/release/berth" "$bin"
install -Dm644 "$here/assets/desktop/berth.svg" "$icon"
# With its whole path, for a menu may not look into ~/.local/bin.
install -d "$(dirname "$entry")"
sed "s|^Exec=berth$|Exec=\"$bin\"|" "$here/assets/desktop/berth.desktop" > "$entry"
echo "berth is in $bin, and in your menu."
case :$PATH: in *":$prefix/bin:"*) ;; *) echo "$prefix/bin is not in your PATH, so a terminal does not find it by name." ;; esac
