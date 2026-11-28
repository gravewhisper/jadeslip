#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
image=jadeslip-linuxbuild:2
cache="${JADESLIP_LINUX_CACHE:-$HOME/.cache/jadeslip-linux}"
mkdir -p "$cache/target" "$cache/registry"

if ! docker image inspect "$image" >/dev/null 2>&1; then
    docker build --platform linux/amd64 -t "$image" - <<'EOF'
FROM --platform=linux/amd64 ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates curl wget file git xdg-utils \
    libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev && rm -rf /var/lib/apt/lists/*
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
RUN cargo install --locked tauri-cli@2.12.5 && rm -rf /opt/cargo/registry && chmod -R a+rwX /opt/cargo /opt/rustup
RUN apt-get update && apt-get install -y --no-install-recommends squashfs-tools && rm -rf /var/lib/apt/lists/* \
    && cd /opt && curl -fsSL -o plugin.AppImage \
        https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/continuous/linuxdeploy-plugin-appimage-x86_64.AppImage \
    && offset=$(( $(od -An -j40 -N8 -tu8 plugin.AppImage) + $(od -An -j58 -N2 -tu2 plugin.AppImage) * $(od -An -j60 -N2 -tu2 plugin.AppImage) )) \
    && unsquashfs -q -o "$offset" -d /opt/linuxdeploy-plugin-appimage plugin.AppImage && rm plugin.AppImage \
    && printf '#!/bin/sh\nexec /opt/linuxdeploy-plugin-appimage/AppRun "$@"\n' > /opt/linuxdeploy-plugin-appimage.sh \
    && chmod -R a+rX /opt/linuxdeploy-plugin-appimage && chmod 755 /opt/linuxdeploy-plugin-appimage.sh \
    && /opt/linuxdeploy-plugin-appimage.sh --plugin-api-version
EOF
fi

rm -rf target/linux
mkdir -p target/linux
docker run --platform linux/amd64 --rm -m "${JADESLIP_LINUX_MEMORY:-8g}" --cpus 6 -e CARGO_BUILD_JOBS="${JADESLIP_LINUX_JOBS:-6}" --user "$(id -u):$(id -g)" \
    -e HOME=/tmp -e APPIMAGE_EXTRACT_AND_RUN=1 -e NO_STRIP=1 \
    -v "$PWD:/src:ro" -v "$PWD/target/linux:/out" \
    -v "$cache/target:/cache/target" -v "$cache/registry:/opt/cargo/registry" \
    "$image" bash -euc "
        git config --global --add safe.directory '*'
        git clone -q /src /tmp/w
        ln -s /cache/target /tmp/w/target
        cd /tmp/w
        mkdir -p /tmp/.cache/tauri
        cp /opt/linuxdeploy-plugin-appimage.sh /tmp/.cache/tauri/linuxdeploy-plugin-appimage.AppImage
        scripts/package.sh
        cp target/linux/* /out/
    "
ls -l target/linux
