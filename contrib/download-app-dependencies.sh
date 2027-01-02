#!/bin/sh
# The release build treats bravebot's code as untrusted. It therefore
#
#  1. downloads the dependencies with network, running none of their code but Electron's installer,
#     and then
#  2. runs bravebot's build code without network, in an isolated environment.
#
# This script performs step 1 for the Mac and Windows apps, which `make app-tars` and
# `make app-tars-windows` build. It must not run any other file of this repository, and may only use
# node, npm, corepack and POSIX tools. The release build runs only approved versions of this script.
# If you change it, then someone must approve the new version before the release build runs it.
#
# Usage:
#
#   contrib/download-app-dependencies.sh <downloads>
#   make app-tars app-tars-windows APP_DOWNLOADS=<downloads>
#
# where <downloads> is the directory to fill, which `make app-tars` and `make app-tars-windows` then
# build from. The script reads the checkout it is in, and does not write to it.
set -eu

if [ $# -ne 1 ]; then
    echo "usage: $0 <downloads>" >&2
    exit 2
fi
ui="$(dirname -- "$(realpath -- "$0")")/../ui"
mkdir -p "$1"
downloads="$(realpath -- "$1")"

version="$(sed -nE 's/^  electron@([^:(]*):$/\1/p' "$ui/pnpm-lock.yaml")"
case "$version" in
    "" | *[!0-9.]*)
        echo "error: expected one release version of electron in pnpm-lock.yaml, found '$version'" >&2
        exit 1
        ;;
esac

# Each of these variables tells a tool where in <downloads> to keep its files. We set them for the
# tools this script runs, and write them to <downloads>/env.mk, which the Makefile includes for the
# two targets that build the bundles. That way, the offline build looks for the files where this
# script put them.
for setting in COREPACK_HOME=corepack pnpm_config_store_dir=pnpm-store \
    pnpm_config_cache_dir=pnpm-cache electron_config_cache=electron; do
    name="${setting%%=*}"
    subdirectory="${setting#*=}"
    export "$name=$downloads/$subdirectory"
    echo "app-bundles app-bundles-windows: export $name = \$(abspath \$(APP_DOWNLOADS))/$subdirectory"
done > "$downloads/env.mk"
export COREPACK_ENABLE_DOWNLOAD_PROMPT=0

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "$ui/package.json" "$ui/pnpm-lock.yaml" "$ui/pnpm-workspace.yaml" "$work/"
# pnpm-workspace.yaml names these patches, and pnpm fails without them.
cp -R "$ui/patches" "$work/"
# `pnpm fetch` applies the patches in patches/ to the packages' directories under node_modules/. The
# node linker decides how pnpm lays out node_modules/. pnpm-workspace.yaml selects the hoisted
# linker. With it, `pnpm fetch` does not create these directories, and fails. So we use the default,
# isolated linker here. It only changes the layout in $work, not the packages in <downloads>.
(cd "$work" && corepack pnpm fetch --frozen-lockfile --ignore-scripts --ignore-pnpmfile \
    --config.node-linker=isolated)

# Each app is built from Electron's prebuilt runtime: one zip per platform and architecture,
# published with each Electron release. The electron package on npm does not contain these zips.
# Instead, its install.js downloads the zip for one platform and architecture into a cache, where the
# packager finds it when it builds the app. So we install the electron package and run its
# install.js for each architecture of the Mac and of Windows.
#
# We name the package here, at the version the lockfile gives it, instead of installing it from the
# lockfile. That way the install.js that runs is Electron's, and not that of whatever package the
# lockfile calls `electron`. npm resolves the packages install.js uses from their version ranges,
# not from the lockfile. We accept that because the packager later checks each zip against the
# hashes in the electron package that the lockfile pins.
#
# install.js does nothing if it has already unpacked a runtime, and every platform and architecture
# unpacks to the same path. So each is installed into its own directory,
# $work/electron-<platform>-<arch>.
for platform in darwin win32; do
    for arch in arm64 x64; do
        prefix="$work/electron-$platform-$arch"
        npm install --prefix "$prefix" --no-save --no-audit --no-fund --ignore-scripts "electron@$version"
        ELECTRON_INSTALL_PLATFORM="$platform" ELECTRON_INSTALL_ARCH="$arch" \
            node "$prefix/node_modules/electron/install.js"
    done
done
