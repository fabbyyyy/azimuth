#!/usr/bin/env swift
// Generates crisp 1x (660x400) and 2x (1320x800) macOS DMG installer background PNGs.
// Usage:
//   swift scripts/build-dmg-bg.swift assets/dmg-background.png assets/dmg-background@2x.png

import AppKit
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 3 else {
    fputs("Usage: build-dmg-bg.swift <out-1x.png> <out-2x.png>\n", stderr)
    exit(2)
}

let out1x = URL(fileURLWithPath: CommandLine.arguments[1])
let out2x = URL(fileURLWithPath: CommandLine.arguments[2])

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

    // Flip to top-left coordinate system so y matches Finder DMG coordinates directly.
    ctx.translateBy(x: 0, y: logicalH)
    ctx.scaleBy(x: 1, y: -1)

    // 1. Clean light-neutral vertical gradient (works cleanly under macOS Finder labels).
    let cs = CGColorSpaceCreateDeviceRGB()
    let bgColors = [
        CGColor(colorSpace: cs, components: [0.976, 0.980, 0.988, 1.0])!, // #F9FAFC
        CGColor(colorSpace: cs, components: [0.933, 0.945, 0.961, 1.0])!, // #EEF1F5
    ] as CFArray
    let bgGrad = CGGradient(colorsSpace: cs, colors: bgColors, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(
        bgGrad,
        start: CGPoint(x: 0, y: 0),
        end: CGPoint(x: 0, y: logicalH),
        options: []
    )

    // 2. Very subtle radial ambient light near top-center.
    let glowColors = [
        CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.65])!,
        CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.0])!,
    ] as CFArray
    let glowGrad = CGGradient(colorsSpace: cs, colors: glowColors, locations: [0.0, 1.0])!
    ctx.drawRadialGradient(
        glowGrad,
        startCenter: CGPoint(x: logicalW / 2, y: 110),
        startRadius: 0,
        endCenter: CGPoint(x: logicalW / 2, y: 110),
        endRadius: 340,
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )

    // Icon center coordinates (must match dmgbuild / tauri.conf.json).
    let iconY: CGFloat = 176
    let leftX: CGFloat = 185
    let rightX: CGFloat = 475
    let slotSize: CGFloat = 136
    let slotRadius: CGFloat = 30

    // 3. Subtle frosted card behind Azimuth.app (left).
    let leftRect = CGRect(
        x: leftX - slotSize / 2,
        y: iconY - slotSize / 2,
        width: slotSize,
        height: slotSize
    )
    let leftPath = CGPath(roundedRect: leftRect, cornerWidth: slotRadius, cornerHeight: slotRadius, transform: nil)
    ctx.saveGState()
    ctx.addPath(leftPath)
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.55])!)
    ctx.fillPath()
    ctx.addPath(leftPath)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.80, 0.84, 0.89, 0.75])!)
    ctx.setLineWidth(1.0)
    ctx.strokePath()
    ctx.restoreGState()

    // 4. Subtle dashed drop target behind Applications (right).
    let rightRect = CGRect(
        x: rightX - slotSize / 2,
        y: iconY - slotSize / 2,
        width: slotSize,
        height: slotSize
    )
    let rightPath = CGPath(roundedRect: rightRect, cornerWidth: slotRadius, cornerHeight: slotRadius, transform: nil)
    ctx.saveGState()
    ctx.addPath(rightPath)
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.35])!)
    ctx.fillPath()
    ctx.addPath(rightPath)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.71, 0.76, 0.84, 0.90])!)
    ctx.setLineWidth(1.25)
    ctx.setLineDash(phase: 0, lengths: [6, 5])
    ctx.strokePath()
    ctx.restoreGState()

    // 5. Crisp minimalist right arrow centered between both icons.
    let arrowCenterX: CGFloat = (leftX + rightX) / 2
    let arrowPillR: CGFloat = 20
    let pillRect = CGRect(
        x: arrowCenterX - arrowPillR,
        y: iconY - arrowPillR,
        width: arrowPillR * 2,
        height: arrowPillR * 2
    )
    ctx.saveGState()
    ctx.setFillColor(CGColor(colorSpace: cs, components: [1.0, 1.0, 1.0, 0.82])!)
    ctx.fillEllipse(in: pillRect)
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.82, 0.85, 0.90, 0.9])!)
    ctx.setLineWidth(1.0)
    ctx.strokeEllipse(in: pillRect)

    // Arrow shaft + head inside pill
    ctx.setStrokeColor(CGColor(colorSpace: cs, components: [0.33, 0.39, 0.48, 1.0])!)
    ctx.setLineWidth(2.0)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.beginPath()
    ctx.move(to: CGPoint(x: arrowCenterX - 8, y: iconY))
    ctx.addLine(to: CGPoint(x: arrowCenterX + 7.5, y: iconY))
    ctx.move(to: CGPoint(x: arrowCenterX + 2, y: iconY - 5.5))
    ctx.addLine(to: CGPoint(x: arrowCenterX + 7.5, y: iconY))
    ctx.addLine(to: CGPoint(x: arrowCenterX + 2, y: iconY + 5.5))
    ctx.strokePath()
    ctx.restoreGState()

    // 6. Subtle bottom instruction text (well below Finder icon labels).
    let caption = "Drag Azimuth into Applications to install"
    let attrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 12.5, weight: .medium),
        .foregroundColor: NSColor(calibratedRed: 0.42, green: 0.47, blue: 0.55, alpha: 1.0),
    ]
    let str = NSAttributedString(string: caption, attributes: attrs)
    let textSize = str.size()
    // Draw in unflipped coordinates for NSAttributedString clarity.
    ctx.saveGState()
    ctx.translateBy(x: 0, y: logicalH)
    ctx.scaleBy(x: 1, y: -1)
    let drawPoint = NSPoint(
        x: (logicalW - textSize.width) / 2,
        y: 40 // 40pt from bottom edge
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
