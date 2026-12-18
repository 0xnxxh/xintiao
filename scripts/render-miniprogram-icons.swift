import AppKit
import Foundation

let output = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
    .appendingPathComponent("miniprogram/assets/tabbar")
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

let variants: [(String, CGFloat, CGFloat, CGFloat, CGFloat)] = [
    ("light", 0.39, 0.40, 0.42, 4.5),
    ("light-selected", 0.15, 0.16, 0.17, 5.2),
    ("dark", 0.76, 0.77, 0.78, 4.5),
    ("dark-selected", 0.95, 0.95, 0.95, 5.2),
]

func line(_ points: [(CGFloat, CGFloat)], width: CGFloat, closed: Bool = false) {
    let path = NSBezierPath()
    path.lineWidth = width
    path.lineCapStyle = .round
    path.lineJoinStyle = .round
    path.move(to: NSPoint(x: points[0].0, y: points[0].1))
    for point in points.dropFirst() { path.line(to: NSPoint(x: point.0, y: point.1)) }
    if closed { path.close() }
    path.stroke()
}

func rounded(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat, _ radius: CGFloat, stroke: CGFloat) {
    let path = NSBezierPath(roundedRect: NSRect(x: x, y: y, width: width, height: height), xRadius: radius, yRadius: radius)
    path.lineWidth = stroke
    path.stroke()
}

func circle(_ x: CGFloat, _ y: CGFloat, _ radius: CGFloat, stroke: CGFloat) {
    let path = NSBezierPath(ovalIn: NSRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2))
    path.lineWidth = stroke
    path.stroke()
}

func draw(_ name: String, width: CGFloat) {
    switch name {
    case "today":
        let heart = NSBezierPath()
        heart.lineWidth = width
        heart.lineJoinStyle = .round
        heart.move(to: NSPoint(x: 40.5, y: 12))
        heart.curve(to: NSPoint(x: 14, y: 47), controlPoint1: NSPoint(x: 29, y: 21), controlPoint2: NSPoint(x: 14, y: 32))
        heart.curve(to: NSPoint(x: 40.5, y: 60), controlPoint1: NSPoint(x: 14, y: 64), controlPoint2: NSPoint(x: 31, y: 70))
        heart.curve(to: NSPoint(x: 67, y: 47), controlPoint1: NSPoint(x: 50, y: 70), controlPoint2: NSPoint(x: 67, y: 64))
        heart.curve(to: NSPoint(x: 40.5, y: 12), controlPoint1: NSPoint(x: 67, y: 32), controlPoint2: NSPoint(x: 52, y: 21))
        heart.stroke()
        line([(21, 41), (30, 41), (35, 50), (41, 32), (46, 41), (59, 41)], width: width - 0.5)
    case "detail":
        rounded(18, 12, 45, 57, 6, stroke: width)
        line([(28, 54), (52, 54)], width: width)
        line([(28, 42), (52, 42)], width: width)
        line([(28, 30), (45, 30)], width: width)
    case "calendar":
        rounded(13, 14, 55, 50, 7, stroke: width)
        line([(14, 49), (67, 49)], width: width)
        line([(26, 57), (26, 69)], width: width)
        line([(55, 57), (55, 69)], width: width)
        for x: CGFloat in [27, 40.5, 54] {
            for y: CGFloat in [25, 37] { circle(x, y, 1.2, stroke: width) }
        }
    case "bonus":
        rounded(15, 14, 51, 40, 5, stroke: width)
        line([(13, 54), (68, 54)], width: width)
        line([(40.5, 15), (40.5, 62)], width: width)
        let bow = NSBezierPath()
        bow.lineWidth = width
        bow.lineCapStyle = .round
        bow.move(to: NSPoint(x: 40.5, y: 54))
        bow.curve(to: NSPoint(x: 24, y: 66), controlPoint1: NSPoint(x: 34, y: 71), controlPoint2: NSPoint(x: 24, y: 74))
        bow.curve(to: NSPoint(x: 40.5, y: 54), controlPoint1: NSPoint(x: 24, y: 57), controlPoint2: NSPoint(x: 32, y: 54))
        bow.curve(to: NSPoint(x: 57, y: 66), controlPoint1: NSPoint(x: 49, y: 54), controlPoint2: NSPoint(x: 57, y: 57))
        bow.curve(to: NSPoint(x: 40.5, y: 54), controlPoint1: NSPoint(x: 57, y: 74), controlPoint2: NSPoint(x: 47, y: 71))
        bow.stroke()
    default:
        circle(40.5, 40.5, 21, stroke: width)
        circle(40.5, 40.5, 7, stroke: width)
        for index in 0..<8 {
            let angle = CGFloat(index) * .pi / 4
            line([(40.5 + cos(angle) * 25, 40.5 + sin(angle) * 25),
                  (40.5 + cos(angle) * 30, 40.5 + sin(angle) * 30)], width: width + 1)
        }
    }
}

for name in ["today", "detail", "calendar", "bonus", "settings"] {
    for (variant, red, green, blue, width) in variants {
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 81, pixelsHigh: 81, bitsPerSample: 8,
                                      samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                      colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        bitmap.size = NSSize(width: 81, height: 81)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.shouldAntialias = true
        NSColor(calibratedRed: red, green: green, blue: blue, alpha: 1).setStroke()
        draw(name, width: width)
        NSGraphicsContext.restoreGraphicsState()
        let data = bitmap.representation(using: .png, properties: [:])!
        try data.write(to: output.appendingPathComponent("\(name)-\(variant).png"))
    }
}
