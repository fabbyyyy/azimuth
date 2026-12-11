#!/usr/bin/env swift
// Generates crisp 1x (660x400) and 2x (1320x800) macOS DMG installer background PNGs
// composited over assets/dmg-sky-base.jpg.
//
// Usage:
//   swift scripts/build-dmg-bg.swift assets/dmg-sky-base.jpg assets/dmg-background.png assets/dmg-background@2x.png

import AppKit
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 4 else {
    fputs("Usage: build-dmg-bg.swift <sky-base.jpg> <out-1x.png> <out-2x.png>\n", stderr)
    exit(2)
}

let skyURL = URL(fileURLWithPath: CommandLine.arguments[1])
let out1x = URL(fileURLWithPath: CommandLine.arguments[2])
let out2x = URL(fileURLWithPath: CommandLine.arguments[3])

guard let skyImage = NSImage(contentsOf: skyURL),
      let skyCG = skyImage.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    fputs("Failed to load sky base image at \(skyURL.path)\n", stderr)
    exit(1)
}

func render(scale: CGFloat, to url: URL) {
    let logicalW: CGFloat = 660
    let logicalH: CGFloat = 400
    let pxW = Int(logicalW * scale)
    let pxH = Int(logicalH * scale)

    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: pxW,
        pixelsHigh: pxH,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .calibratedRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    rep.size = NSSize(width: logicalW, height: logicalH)

    NSGraphicsContext.saveGraphicsState()
    let nsCtx = NSGraphicsContext(bitmapImageRep: rep)!
    nsCtx.imageInterpolation = .high
    NSGraphicsContext.current = nsCtx
    let ctx = nsCtx.cgContext

    // 1. Draw the daylight sky + sector antenna photograph (aspect-fill, anchored to bottom-right
    // so the antenna mast rises cleanly from the lower-right edge).
    let srcW = CGFloat(skyCG.width)
    let srcH = CGFloat(skyCG.height)
    let fillScale = max(logicalW / srcW, logicalH / srcH)
    let drawW = srcW * fillScale
    let drawH = srcH * fillScale
    let drawRect = CGRect(
        x: logicalW - drawW, // anchor right
        y: 0,                // anchor bottom in AppKit bottom-left coordinates
        width: drawW,
        height: drawH
    )
    ctx.draw(skyCG, in: drawRect)

    // Flip to top-left coordinate system so y matches Finder DMG coordinates directly.
    ctx.translateBy(x: 0, y: logicalH)
    ctx.scaleBy(x: 1, y: -1)

    let cs = CGColorSpaceCreateDeviceRGB()

    // 2. Gentle bottom-left luminous veil so macOS black Finder labels and bottom caption
    // remain effortlessly crisp while preserving the blue sky and antenna contrast.
    let veilColors = [
        CGColor(colorSpace: cs, components: [0.97, 0.985, 1.0, 0.0])!,
        CGColor(colorSpace: cs, components: [0.97, 0.985, 1.0, 0.28])!,
    ] as CFArray
    let veilGrad = CGGradient(colorsSpace: cs, colors: veilColors, locations: [0.45, 1.0])!
    ctx.drawLinearGradient(
        veilGrad,
        start: CGPoint(x: 0, y: 0),
        end: CGPoint(x: 0, y: logicalH),
        options: []
    )

    // Icon center coordinates (must match dmgbuild-settings.py & tauri.conf.json).
    // Positioned slightly left of center so the cellular antenna rises cleanly on the far right.
    let iconY: CGFloat = 174
    let leftX: CGFloat = 165
    let rightX: CGFloat = 415
    let pairCenterX: CGFloat = (leftX + rightX) / 2.0
    let slotSize: CGFloat = 136
    let slotRadius: CGFloat = 30

    // 3. Frosted glass card behind Azimuth.app (left).
    let leftRect = CGRect(
        x: leftX - slotSize / 2,
        y: iconY - slotSize / 2,
        width: slotSize,
        height: slotSize
    )
    let leftPath = CGPath(roundedRect: leftRect, cornerWidth: slotRadius, cornerHeight: slotRadius, transform: nil)
    ctx.saveGState()
    ctx.addPath(leftPath)
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.42])!)
    ctx.fillPath()
    ctx.addPath(leftPath)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.78])!)
    ctx.setLineWidth(1.25)
    ctx.strokePath()
    ctx.restoreGState()

    // 4. Frosted dashed drop target behind Applications (right).
    let rightRect = CGRect(
        x: rightX - slotSize / 2,
        y: iconY - slotSize / 2,
        width: slotSize,
        height: slotSize
    )
    let rightPath = CGPath(roundedRect: rightRect, cornerWidth: slotRadius, cornerHeight: slotRadius, transform: nil)
    ctx.saveGState()
    ctx.addPath(rightPath)
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.28])!)
    ctx.fillPath()
    ctx.addPath(rightPath)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.34, 0.44, 0.58, 0.55])!)
    ctx.setLineWidth(1.35)
    ctx.setLineDash(phase: 0, lengths: [6, 5])
    ctx.strokePath()
    ctx.restoreGState()

    // 5. Crisp translucent arrow pill centered between both icons.
    let arrowPillR: CGFloat = 20
    let pillRect = CGRect(
        x: pairCenterX - arrowPillR,
        y: iconY - arrowPillR,
        width: arrowPillR * 2,
        height: arrowPillR * 2
    )
    ctx.saveGState()
    let shadowColor = CGColor(colorSpace: cs, components: [0.06, 0.14, 0.26, 0.12])!
    ctx.setShadow(offset: CGSize(width: 0, height: 3), blur: 10, color: shadowColor)
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.82])!)
    ctx.fillEllipse(in: pillRect)
    ctx.setShadow(offset: .zero, blur: 0, color: nil)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.95])!)
    ctx.setLineWidth(1.0)
    ctx.strokeEllipse(in: pillRect)

    // Arrow shaft + head inside pill
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.14, 0.21, 0.31, 0.92])!)
    ctx.setLineWidth(2.1)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.beginPath()
    ctx.move(to: CGPoint(x: pairCenterX - 8, y: iconY))
    ctx.addLine(to: CGPoint(x: pairCenterX + 7.5, y: iconY))
    ctx.move(to: CGPoint(x: pairCenterX + 2, y: iconY - 5.5))
    ctx.addLine(to: CGPoint(x: pairCenterX + 7.5, y: iconY))
    ctx.addLine(to: CGPoint(x: pairCenterX + 2, y: iconY + 5.5))
    ctx.strokePath()
    ctx.restoreGState()

    // 6. Clean bottom caption centered under the icon pair (away from the right antenna mast).
    let caption = "Drag Azimuth into Applications to install"
    let attrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 12.5, weight: .medium),
        .foregroundColor: NSColor(calibratedRed: 0.16, green: 0.23, blue: 0.33, alpha: 0.88),
    ]
    let str = NSAttributedString(string: caption, attributes: attrs)
    let textSize = str.size()
    ctx.saveGState()
    ctx.translateBy(x: 0, y: logicalH)
    ctx.scaleBy(x: 1, y: -1)
    let drawPoint = NSPoint(
        x: pairCenterX - textSize.width / 2,
        y: 66 // 66pt from bottom edge so it stays clear even if Finder's Path Bar is visible
    )
    str.draw(at: drawPoint)
    ctx.restoreGState()

    NSGraphicsContext.restoreGraphicsState()

    let png = rep.representation(using: .png, properties: [:])!
    try! png.write(to: url)
}

render(scale: 1.0, to: out1x)
render(scale: 2.0, to: out2x)
print("Generated \(out1x.path) (660x400) and \(out2x.path) (1320x800)")
