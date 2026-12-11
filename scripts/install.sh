#!/usr/bin/env sh
# Install the Azimuth CLI binary from GitHub Releases (macOS & Linux).
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/fabbyyyy/azimuth/main/scripts/install.sh | sh
#   AZIMUTH_VERSION=0.1.0 curl -fsSL ... | sh

set -eu

REPO="${AZIMUTH_REPO:-fabbyyyy/azimuth}"
INSTALL_DIR="${AZIMUTH_INSTALL_DIR:-$HOME/.local/bin}"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin) PLATFORM="darwin" ;;
  Linux)  PLATFORM="linux" ;;
  *)
    echo "Unsupported OS: $OS" >&2
    exit 1
    ;;
esac

case "$ARCH" in
  arm64|aarch64) ARCH_NAME="arm64" ;;
  x86_64|amd64)  ARCH_NAME="x64" ;;
  *)
    echo "Unsupported architecture: $ARCH" >&2
    exit 1
    ;;
esac

if [ "$PLATFORM" = "darwin" ] && [ "$ARCH_NAME" != "arm64" ]; then
  echo "Prebuilt macOS CLI binaries currently target Apple Silicon (arm64). Install via: cargo install --git https://github.com/$REPO azimuth-cli" >&2
  exit 1
fi

if [ "$PLATFORM" = "linux" ] && [ "$ARCH_NAME" != "x64" ]; then
  echo "Prebuilt Linux CLI binaries currently target x86_64. Install via: cargo install --git https://github.com/$REPO azimuth-cli" >&2
  exit 1
fi

if [ -n "${AZIMUTH_VERSION:-}" ]; then
  VERSION="${AZIMUTH_VERSION#v}"
  TAG="v$VERSION"
else
  TAG="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)"
  if [ -z "$TAG" ]; then
    echo "Could not determine latest release for $REPO" >&2
    exit 1
  fi
  VERSION="${TAG#v}"
fi

ARCHIVE="azimuth-cli-${VERSION}-${PLATFORM}-${ARCH_NAME}.tar.gz"
BASE_URL="https://github.com/$REPO/releases/download/$TAG"

TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT INT TERM

echo "Downloading $ARCHIVE ($TAG)..."
curl -fsSL "$BASE_URL/$ARCHIVE" -o "$TMPDIR/$ARCHIVE"
curl -fsSL "$BASE_URL/SHA256SUMS" -o "$TMPDIR/SHA256SUMS"

EXPECTED_SHA="$(awk -v f="$ARCHIVE" '$2 == f {print $1}' "$TMPDIR/SHA256SUMS")"
if [ -z "$EXPECTED_SHA" ]; then
  echo "Checksum entry for $ARCHIVE not found in SHA256SUMS" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_SHA="$(sha256sum "$TMPDIR/$ARCHIVE" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL_SHA="$(shasum -a 256 "$TMPDIR/$ARCHIVE" | awk '{print $1}')"
else
  echo "Warning: neither sha256sum nor shasum found; skipping checksum verification." >&2
  ACTUAL_SHA="$EXPECTED_SHA"
fi

if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
  echo "Checksum mismatch for $ARCHIVE" >&2
  exit 1
fi

tar -xzf "$TMPDIR/$ARCHIVE" -C "$TMPDIR"
mkdir -p "$INSTALL_DIR"
install -m 755 "$TMPDIR/azimuth-cli-${VERSION}-${PLATFORM}-${ARCH_NAME}/azimuth" "$INSTALL_DIR/azimuth"

echo "Installed azimuth $VERSION to $INSTALL_DIR/azimuth"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    echo "Add $INSTALL_DIR to your PATH to run 'azimuth' from anywhere:"
    echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
    ;;
esac
