#!/bin/bash
# Makes the packages of berth, .deb and .rpm, as the releases have them.
#
#   tools/package.sh            into target/package/
#
# berth is built in a container with an older Ubuntu, for a program runs only where the C library is at least as new
# as where it was built: these need glibc 2.35 (Ubuntu 22.04, Debian 12, Fedora 36, and later). The Action for
# releases runs this same script. It needs podman, or docker with CONTAINER=docker.
set -euo pipefail
here=$(dirname "$(dirname "$(realpath "$0")")")
run=${CONTAINER:-podman}
base=docker.io/library/ubuntu:22.04@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f
nfpm=docker.io/goreleaser/nfpm:v2.49.2@sha256:e99e1949b642d2062086ad5d26e83259ff063ee5e05d7dfec2d031af6d3e9c61
rust=1.100.1

out=$here/target/package
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/Cargo.toml" | head -1)
mkdir -p "$out/build" "$out/cargo" "$out/rustup"
rm -f "$out"/*.deb "$out"/*.rpm

"$run" run --rm --security-opt label=disable -v "$here:/berth:ro" -v "$out:/out" -w /berth \
    -e CARGO_HOME=/out/cargo -e RUSTUP_HOME=/out/rustup -e CARGO_TARGET_DIR=/out/build -e RUST="$rust" "$base" sh -euc '
        export DEBIAN_FRONTEND=noninteractive
        apt-get -qq update
        apt-get -qq install -y --no-install-recommends build-essential ca-certificates curl pkg-config \
            libwayland-dev libxkbcommon-dev libfontconfig1-dev > /dev/null
        [ -x "$CARGO_HOME/bin/cargo" ] || curl -fsS https://sh.rustup.rs | sh -s -- -q -y --profile minimal --no-modify-path --default-toolchain "$RUST"
        "$CARGO_HOME/bin/cargo" "+$RUST" build --release --locked
    '

for kind in deb rpm; do
    "$run" run --rm --security-opt label=disable -v "$here:/berth:ro" -v "$out:/out" -w /berth -e VERSION="$version" "$nfpm" \
        package --config assets/desktop/nfpm.yaml --packager "$kind" --target /out/
done
ls -l "$out"/*.deb "$out"/*.rpm
