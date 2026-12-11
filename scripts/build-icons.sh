#!/usr/bin/env bash
# Build native macOS (Liquid Glass Assets.car + HIG-padded icon.icns),
# Windows (full-bleed icon.ico) and Linux/Web PNG icons from assets/azimuth.icon.
#
# Requirements (macOS with Xcode):
#   - xcrun actool
#   - Xcode Icon Composer's ictool
#   - swift, sips, iconutil
#   - pnpm (for `tauri icon`)
#
# Usage:
#   ./scripts/build-icons.sh

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ICON_SRC="${ROOT}/assets/azimuth.icon"
ICONS_OUT="${ROOT}/apps/desktop/src-tauri/icons"
PUBLIC_ICON="${ROOT}/apps/desktop/public/azimuth.png"

ICTOOL="/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool"
if [ ! -x "${ICTOOL}" ]; then
  echo "Error: Icon Composer ictool not found at ${ICTOOL}" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "${TMP}"' EXIT

echo "==> 1. Compiling macOS Liquid Glass Asset Catalog (Assets.car)..."
mkdir -p "${TMP}/actool"
xcrun actool "${ICON_SRC}" \
  --compile "${TMP}/actool" \
  --output-format human-readable-text \
  --notices --warnings --errors \
  --output-partial-info-plist "${TMP}/assetcatalog_info.plist" \
  --app-icon azimuth \
  --include-all-app-icons \
  --enable-on-demand-resources NO \
  --development-region en \
  --target-device mac \
  --minimum-deployment-target 11.0 \
  --platform macosx

echo "==> 2. Exporting 1024x1024 master render from azimuth.icon..."
"${ICTOOL}" "${ICON_SRC}" \
  --export-image \
  --output-file "${TMP}/master-1024.png" \
  --platform macOS \
  --rendition Default \
  --width 1024 \
  --height 1024 \
  --scale 1 >/dev/null

echo "==> 3. Framing platform-native masters (macOS HIG inset + Windows/Linux full-bleed)..."
swift - "${TMP}/master-1024.png" "${TMP}/macos-padded-1024.png" "${TMP}/win-linux-1024.png" <<'SWIFT'
import AppKit
import CoreGraphics
import Foundation

let args = CommandLine.arguments
let srcURL = URL(fileURLWithPath: args[1])
let macOutURL = URL(fileURLWithPath: args[2])
let winOutURL = URL(fileURLWithPath: args[3])

guard let srcData = CGDataProvider(url: srcURL as CFURL),
      let srcImg = CGImage(pngDataProviderSource: srcData, decode: nil, shouldInterpolate: true, intent: .defaultIntent) else {
    fputs("Failed to load source PNG\n", stderr)
    exit(1)
}

func renderFramed(to url: URL, drawSize: CGFloat, shadow: Bool) {
    let canvas: CGFloat = 1024
    let cs = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(
        data: nil,
        width: Int(canvas),
        height: Int(canvas),
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: cs,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        fputs("Failed to create CGContext\n", stderr)
        exit(1)
    }

    ctx.interpolationQuality = .high
    ctx.setShouldAntialias(true)
    ctx.setAllowsAntialiasing(true)

    let origin = (canvas - drawSize) / 2.0
    if shadow {
        let shadowColor = CGColor(colorSpace: cs, components: [0, 0, 0, 0.32])!
        ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 26, color: shadowColor)
    }
    ctx.draw(srcImg, in: CGRect(x: origin, y: origin, width: drawSize, height: drawSize))

    guard let outImg = ctx.makeImage() else {
        fputs("Failed to create output image\n", stderr)
        exit(1)
    }
    let rep = NSBitmapImageRep(cgImage: outImg)
    guard let png = rep.representation(using: .png, properties: [:]) else {
        fputs("Failed to encode PNG\n", stderr)
        exit(1)
    }
    try! png.write(to: url)
}

// macOS 11-15 HIG: 824x824 squircle centered on 1024x1024 canvas with subtle drop shadow
renderFramed(to: macOutURL, drawSize: 824, shadow: true)
// Windows 11 & Linux: nearly full-bleed (960x960 on 1024x1024) for native taskbar weight
renderFramed(to: winOutURL, drawSize: 960, shadow: false)
SWIFT

echo "==> 4. Generating Windows icon.ico and Linux/Web PNGs via tauri icon..."
mkdir -p "${TMP}/tauri-icons"
pnpm --dir "${ROOT}/apps/desktop" tauri icon "${TMP}/win-linux-1024.png" -o "${TMP}/tauri-icons"

echo "==> 5. Generating full-resolution macOS fallback icon.icns..."
ICONSET="${TMP}/azimuth.iconset"
mkdir -p "${ICONSET}"
for spec in \
  "16:icon_16x16.png" \
  "32:icon_16x16@2x.png" \
  "32:icon_32x32.png" \
  "64:icon_32x32@2x.png" \
  "128:icon_128x128.png" \
  "256:icon_128x128@2x.png" \
  "256:icon_256x256.png" \
  "512:icon_256x256@2x.png" \
  "512:icon_512x512.png" \
  "1024:icon_512x512@2x.png"
do
  px="${spec%%:*}"
  name="${spec#*:}"
  sips -z "${px}" "${px}" "${TMP}/macos-padded-1024.png" --out "${ICONSET}/${name}" >/dev/null
done
iconutil --convert icns "${ICONSET}" -o "${TMP}/icon.icns"

echo "==> 6. Installing generated assets into ${ICONS_OUT}..."
mkdir -p "${ICONS_OUT}"
cp "${TMP}/tauri-icons/32x32.png" "${ICONS_OUT}/32x32.png"
cp "${TMP}/tauri-icons/128x128.png" "${ICONS_OUT}/128x128.png"
cp "${TMP}/tauri-icons/128x128@2x.png" "${ICONS_OUT}/128x128@2x.png"
cp "${TMP}/tauri-icons/icon.png" "${ICONS_OUT}/icon.png"
cp "${TMP}/tauri-icons/icon.ico" "${ICONS_OUT}/icon.ico"
cp "${TMP}/icon.icns" "${ICONS_OUT}/icon.icns"
cp "${TMP}/actool/Assets.car" "${ICONS_OUT}/Assets.car"

# Webview favicon (crisp 256x256 PNG)
cp "${TMP}/tauri-icons/128x128@2x.png" "${PUBLIC_ICON}"

ls -lh "${ICONS_OUT}" "${PUBLIC_ICON}"
echo "Done."
