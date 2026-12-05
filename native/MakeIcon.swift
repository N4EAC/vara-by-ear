// Vector-drawn ear icon, rendered at every standard macOS icon size.
import AppKit

func stroke(_ points: (NSBezierPath) -> Void, color: NSColor, width: CGFloat) {
    let path = NSBezierPath()
    path.lineWidth = width
    path.lineCapStyle = .round
    path.lineJoinStyle = .round
    points(path)
    color.setStroke()
    path.stroke()
}

func render(_ size: Int) -> NSBitmapImageRep {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    let transform = NSAffineTransform()
    transform.scale(by: CGFloat(size) / 1024)
    transform.concat()
    let background = NSBezierPath(roundedRect: NSRect(x: 64, y: 64, width: 896, height: 896), xRadius: 202, yRadius: 202)
    NSGradient(starting: NSColor(srgbRed: 0.10, green: 0.17, blue: 0.23, alpha: 1),
               ending: NSColor(srgbRed: 0.035, green: 0.065, blue: 0.10, alpha: 1))!.draw(in: background, angle: -90)
    let cyan = NSColor(srgbRed: 0.42, green: 0.82, blue: 1.0, alpha: 1)
    let green = NSColor(srgbRed: 0.44, green: 0.90, blue: 0.67, alpha: 1)
    // Outer ear: rounded helix, inward lower fold, and a distinct rounded lobe.
    stroke({ p in
        p.move(to: NSPoint(x: 340, y: 620))
        p.curve(to: NSPoint(x: 510, y: 794), controlPoint1: NSPoint(x: 329, y: 725), controlPoint2: NSPoint(x: 403, y: 794))
        p.curve(to: NSPoint(x: 678, y: 610), controlPoint1: NSPoint(x: 623, y: 794), controlPoint2: NSPoint(x: 697, y: 721))
        p.curve(to: NSPoint(x: 581, y: 430), controlPoint1: NSPoint(x: 669, y: 524), controlPoint2: NSPoint(x: 612, y: 492))
        p.curve(to: NSPoint(x: 539, y: 322), controlPoint1: NSPoint(x: 557, y: 389), controlPoint2: NSPoint(x: 574, y: 346))
        p.curve(to: NSPoint(x: 386, y: 336), controlPoint1: NSPoint(x: 488, y: 282), controlPoint2: NSPoint(x: 408, y: 278))
    }, color: cyan, width: 57)
    // Antihelix and concha: make the symbol read as an ear at small sizes.
    stroke({ p in
        p.move(to: NSPoint(x: 432, y: 615))
        p.curve(to: NSPoint(x: 525, y: 699), controlPoint1: NSPoint(x: 424, y: 668), controlPoint2: NSPoint(x: 471, y: 704))
        p.curve(to: NSPoint(x: 575, y: 577), controlPoint1: NSPoint(x: 593, y: 692), controlPoint2: NSPoint(x: 616, y: 624))
        p.curve(to: NSPoint(x: 478, y: 508), controlPoint1: NSPoint(x: 549, y: 545), controlPoint2: NSPoint(x: 498, y: 552))
        p.curve(to: NSPoint(x: 488, y: 444), controlPoint1: NSPoint(x: 464, y: 481), controlPoint2: NSPoint(x: 476, y: 461))
    }, color: green, width: 43)
    // Incoming sound: two short arcs on the open side of the ear.
    stroke({ p in
        p.move(to: NSPoint(x: 254, y: 506))
        p.curve(to: NSPoint(x: 254, y: 635), controlPoint1: NSPoint(x: 279, y: 544), controlPoint2: NSPoint(x: 279, y: 594))
    }, color: green.withAlphaComponent(0.95), width: 31)
    stroke({ p in
        p.move(to: NSPoint(x: 184, y: 470))
        p.curve(to: NSPoint(x: 184, y: 670), controlPoint1: NSPoint(x: 224, y: 527), controlPoint2: NSPoint(x: 224, y: 611))
    }, color: green.withAlphaComponent(0.55), width: 27)
    NSGraphicsContext.restoreGraphicsState()
    return bitmap
}

let directory = CommandLine.arguments[1]
try FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let filename = "icon_\(size)x\(size)" + (scale == 2 ? "@2x" : "") + ".png"
        let data = render(size * scale).representation(using: .png, properties: [:])!
        try data.write(to: URL(fileURLWithPath: directory).appendingPathComponent(filename))
    }
}
