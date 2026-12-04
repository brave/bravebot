#!/usr/bin/env bash
# Installs bravebot from the published apt and dnf repositories in a clean container of each
# release the install page names, on amd64 and arm64, and removes it again.
#
# The steps are the ones on docs/website/docs/install.md: the script reads the fenced block after
# "For apt," and the one after "For dnf:" and runs each as root in the container, with a `sudo`
# that runs its arguments, since a minimal image has no sudo. It installs the prerequisites the
# page names for a minimal image, answers yes to the package manager's prompts, and checks what
# the page asks a person to look at:
#
#   * the fingerprint of the key is the one the page gives;
#   * `apt update` reports no NO_PUBKEY, "not signed" or architecture warning;
#   * `bravebot --version` runs after the install;
#   * the package removes cleanly and takes /usr/bin/bravebot with it.
#
# It needs a container runtime and the network, so nothing runs it by default: it is not a
# `check-*` target and no workflow calls it. Where the host has no runtime, or cannot run the other
# architecture (no qemu binfmt), the cells that cannot run are reported as skipped and the exit
# status stays 0. A cell that runs and fails exits 1.
#
# The images are named by tag and not by digest on purpose: the check is of the repositories
# against the releases as their vendors publish them today.

set -u

usage() {
  cat <<'EOF'
usage: contrib/linux-install-check.sh [--dry-run] [IMAGE...]

Installs bravebot from the published apt and dnf repositories in a container of each release on
the install page, on each architecture, then removes it.

  IMAGE       limit the run to these images, for example ubuntu:24.04 (default: every image)
  --dry-run   print the images, architectures and the script each image runs, and run nothing;
              needs no container runtime
  -h, --help  print this text

Environment:
  CONTAINER_RUNTIME  docker or podman (default: the first of them that answers `info`)
  ARCHES             architectures to run (default: "amd64 arm64")
  FEDORA_RELEASE     the Fedora image tag (default: the release the install page names)

Exit status: 0 when every cell that ran passed or no cell could run, 1 when a cell failed,
2 on a usage error or when the install page has no apt or dnf block.
EOF
}

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
page="$root/docs/website/docs/install.md"

dry_run=0
wanted=()
for argument in "$@"; do
  case "$argument" in
    -h | --help)
      usage
      exit 0
      ;;
    --dry-run) dry_run=1 ;;
    -*)
      echo "unknown option: $argument" >&2
      usage >&2
      exit 2
      ;;
    *) wanted+=("$argument") ;;
  esac
done

# The first fenced block after the first line that starts with $1.
block_after() {
  awk -v start="$1" '
    found == 0 && index($0, start) == 1 { found = 1; next }
    found == 1 && /^```/ { if (inside) exit; inside = 1; next }
    found == 1 && inside { print }
  ' "$page"
}

apt_block=$(block_after "For apt,")
dnf_block=$(block_after "For dnf:")
fingerprint=$(grep -Eo '[0-9A-F]{40}' "$page" | head -n 1)
fedora=${FEDORA_RELEASE:-$(grep -Eo 'Fedora [0-9]+' "$page" | head -n 1 | cut -d' ' -f2)}

for needed in apt_block dnf_block fingerprint fedora; do
  if [ -z "${!needed}" ]; then
    echo "no $needed found in $page" >&2
    exit 2
  fi
done

images=(debian:12 debian:13 ubuntu:22.04 ubuntu:24.04 ubuntu:26.04 "fedora:$fedora")
if [ ${#wanted[@]} -gt 0 ]; then
  for one in "${wanted[@]}"; do
    found=0
    for image in "${images[@]}"; do
      [ "$image" = "$one" ] && found=1
    done
    if [ "$found" = 0 ]; then
      echo "unknown image: $one (the images are ${images[*]})" >&2
      exit 2
    fi
  done
  images=("${wanted[@]}")
fi
read -r -a arches <<<"${ARCHES:-amd64 arm64}"

# What runs in a Debian or Ubuntu container. The page's block is written to a file and run by a
# shell of its own with -e, so a step that fails stops it, and its output is kept and read for the
# warnings the page says a person should not see.
apt_script() {
  cat <<EOF
set -eu
export DEBIAN_FRONTEND=noninteractive
echo 'APT::Get::Assume-Yes "true";' > /etc/apt/apt.conf.d/90assume-yes
apt update
apt install curl gpg ca-certificates
{ echo 'sudo() { "\$@"; }'; cat <<'STEPS'
$apt_block
STEPS
} > /tmp/steps.sh
if sh -eu /tmp/steps.sh > /tmp/steps.log 2>&1; then
  cat /tmp/steps.log
else
  cat /tmp/steps.log
  echo 'the install page apt steps failed' >&2
  exit 1
fi
if grep -Ei "NO_PUBKEY|not signed|doesn't support architecture|Architectures" /tmp/steps.log; then
  echo 'apt reported a key, signature or architecture warning' >&2
  exit 1
fi
got=\$(gpg --show-keys --with-colons /usr/share/keyrings/bravebot-archive-keyring.gpg | awk -F: '\$1 == "fpr" { print \$10; exit }')
if [ "\$got" != '$fingerprint' ]; then
  echo "the keyring holds \$got and the page gives $fingerprint" >&2
  exit 1
fi
echo "container architecture: \$(dpkg --print-architecture)"
dpkg -s bravebot | grep '^Architecture:'
apt remove bravebot
if [ -e /usr/bin/bravebot ]; then
  echo '/usr/bin/bravebot is still there after apt remove' >&2
  exit 1
fi
EOF
}

# What runs in a Fedora container. dnf imports the key with the first command that needs it, and
# the answer is yes, so the fingerprint is read from the key file the repository file names.
dnf_script() {
  cat <<EOF
set -eu
grep -q '^\[main\]' /etc/dnf/dnf.conf 2>/dev/null || echo '[main]' >> /etc/dnf/dnf.conf
echo 'assumeyes=1' >> /etc/dnf/dnf.conf
command -v curl >/dev/null 2>&1 || dnf install curl
command -v gpg >/dev/null 2>&1 || dnf install gnupg2
{ echo 'sudo() { "\$@"; }'; cat <<'STEPS'
$dnf_block
STEPS
} > /tmp/steps.sh
if sh -eu /tmp/steps.sh > /tmp/steps.log 2>&1; then
  cat /tmp/steps.log
else
  cat /tmp/steps.log
  echo 'the install page dnf steps failed' >&2
  exit 1
fi
if grep -Ei 'NO_PUBKEY|not signed|GPG check FAILED' /tmp/steps.log; then
  echo 'dnf reported a key or signature failure' >&2
  exit 1
fi
key_url=\$(sed -n 's/^gpgkey=//p' /etc/yum.repos.d/bravebot.repo | head -n 1)
got=\$(curl -fsSL "\$key_url" | gpg --show-keys --with-colons | awk -F: '\$1 == "fpr" { print \$10; exit }')
if [ "\$got" != '$fingerprint' ]; then
  echo "the key at \$key_url is \$got and the page gives $fingerprint" >&2
  exit 1
fi
echo "container architecture: \$(uname -m)"
rpm -q --qf 'package architecture: %{ARCH}\n' bravebot
dnf remove bravebot
if [ -e /usr/bin/bravebot ]; then
  echo '/usr/bin/bravebot is still there after dnf remove' >&2
  exit 1
fi
EOF
}

script_for() {
  case "$1" in
    fedora:*) dnf_script ;;
    *) apt_script ;;
  esac
}

if [ "$dry_run" = 1 ]; then
  echo "install page: $page"
  echo "fingerprint:  $fingerprint"
  echo "images:       ${images[*]}"
  echo "arches:       ${arches[*]}"
  for image in "${images[@]}"; do
    echo
    echo "== $image =="
    script_for "$image"
  done
  exit 0
fi

runtime=
if [ -n "${CONTAINER_RUNTIME:-}" ]; then
  runtime=$CONTAINER_RUNTIME
else
  for candidate in docker podman; do
    if command -v "$candidate" >/dev/null 2>&1 && "$candidate" info >/dev/null 2>&1; then
      runtime=$candidate
      break
    fi
  done
fi
if [ -z "$runtime" ] || ! command -v "$runtime" >/dev/null 2>&1 || ! "$runtime" info >/dev/null 2>&1; then
  echo "skipped: no container runtime answers (docker or podman, or set CONTAINER_RUNTIME)"
  exit 0
fi

case "$(uname -m)" in
  x86_64 | amd64) native=amd64 ;;
  aarch64 | arm64) native=arm64 ;;
  *) native=unknown ;;
esac

passed=0
failed=0
skipped=0
results=()
record() {
  results+=("$1 $2 $3${4:+ ($4)}")
  case "$1" in
    PASS) passed=$((passed + 1)) ;;
    FAIL) failed=$((failed + 1)) ;;
    SKIP) skipped=$((skipped + 1)) ;;
  esac
}

for image in "${images[@]}"; do
  for arch in "${arches[@]}"; do
    echo
    echo "== $image linux/$arch =="
    if ! "$runtime" pull --quiet --platform "linux/$arch" "$image" >/dev/null; then
      record FAIL "$image" "$arch" "the image could not be pulled"
      continue
    fi
    if ! "$runtime" run --rm --platform "linux/$arch" "$image" true >/dev/null 2>&1; then
      if [ "$arch" = "$native" ]; then
        record FAIL "$image" "$arch" "the native image does not start"
      else
        record SKIP "$image" "$arch" "this host cannot run linux/$arch, so qemu binfmt is missing or not enabled"
      fi
      continue
    fi
    if "$runtime" run --rm --platform "linux/$arch" "$image" sh -eu -c "$(script_for "$image")"; then
      record PASS "$image" "$arch"
    else
      record FAIL "$image" "$arch" "see the output above"
    fi
  done
done

echo
echo "== result =="
for line in "${results[@]}"; do
  echo "$line"
done
echo "passed $passed, failed $failed, skipped $skipped"
if [ "$passed" = 0 ] && [ "$failed" = 0 ]; then
  echo "no cell ran, so nothing was checked"
fi
[ "$failed" = 0 ]
