"""
Build crisp Apple CoreGraphics Retina Side-by-Side A/B Comparison Plates,
Multi-AOV AI Director Sheet, and H.264 MP4 Showcase Reels comparing official
Blender 5.3.1 Cycles (Metal GPU) vs Bary Studio v2.0 Cinema Engine (Metal Compute)
on the exact same Apple M1!
"""
import json
import os
import subprocess
import tempfile


SWIFT_COMPOSITOR = r'''
import AppKit
import Foundation

func loadImage(_ path: String) -> NSImage {
    guard let img = NSImage(contentsOfFile: path) else {
        fputs("Failed to load image: \(path)\n", stderr)
        exit(1)
    }
    return img
}

func savePNG(_ rep: NSBitmapImageRep, to path: String) {
    guard let data = rep.representation(using: .png, properties: [:]) else {
        fputs("Failed to encode PNG: \(path)\n", stderr)
        exit(1)
    }
    try! data.write(to: URL(fileURLWithPath: path))
}

func makeCanvas(_ w: Int, _ h: Int) -> (NSBitmapImageRep, NSGraphicsContext) {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
    )!
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = ctx
    ctx.imageInterpolation = .high
    return (rep, ctx)
}

func drawText(_ text: String, x: CGFloat, y: CGFloat, size: CGFloat, bold: Bool, color: NSColor, centerWidth: CGFloat = 0) {
    let font = bold ? NSFont.boldSystemFont(ofSize: size) : NSFont.systemFont(ofSize: size)
    let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
    let str = NSAttributedString(string: text, attributes: attrs)
    let sz = str.size()
    let drawX = centerWidth > 0 ? x + (centerWidth - sz.width) * 0.5 : x
    str.draw(at: NSPoint(x: drawX, y: y))
}

let args = CommandLine.arguments
let mode = args[1]

if mode == "ab" {
    // args: ab left_img right_img out_img left_lbl right_lbl bottom_title
    let leftImg = loadImage(args[2])
    let rightImg = loadImage(args[3])
    let outPath = args[4]
    let leftLbl = args[5]
    let rightLbl = args[6]
    let bottomLbl = args[7]

    let W = 1920, H = 640
    let (rep, _) = makeCanvas(W, H)
    NSColor(calibratedRed: 0.06, green: 0.07, blue: 0.09, alpha: 1.0).setFill()
    NSRect(x: 0, y: 0, width: W, height: H).fill()

    // Draw Left (Blender Cycles) & Right (Bary Studio v2.0) at 960x540 (y = 46..586)
    leftImg.draw(in: NSRect(x: 0, y: 46, width: 960, height: 540))
    rightImg.draw(in: NSRect(x: 960, y: 46, width: 960, height: 540))

    // Center divider accent line
    NSColor(calibratedRed: 0.22, green: 0.74, blue: 0.97, alpha: 0.95).setFill()
    NSRect(x: 959, y: 46, width: 2, height: 594).fill()

    // Top bar labels (y = 598)
    drawText(leftLbl, x: 24, y: 600, size: 22, bold: true, color: NSColor(calibratedRed: 0.90, green: 0.92, blue: 0.95, alpha: 1.0))
    drawText(rightLbl, x: 984, y: 600, size: 22, bold: true, color: NSColor(calibratedRed: 0.25, green: 0.78, blue: 0.98, alpha: 1.0))

    // Bottom caption bar
    drawText(bottomLbl, x: 0, y: 12, size: 19, bold: false, color: NSColor(calibratedRed: 0.82, green: 0.86, blue: 0.92, alpha: 1.0), centerWidth: CGFloat(W))

    NSGraphicsContext.restoreGraphicsState()
    savePNG(rep, to: outPath)
} else if mode == "aov" {
    // args: aov out_path img0 lbl0 img1 lbl1 ... img5 lbl5
    let outPath = args[2]
    let W = 1920, H = 780
    let (rep, _) = makeCanvas(W, H)
    NSColor(calibratedRed: 0.05, green: 0.06, blue: 0.08, alpha: 1.0).setFill()
    NSRect(x: 0, y: 0, width: W, height: H).fill()

    drawText("Bary Studio v2.0 Cinema Engine — 原生多通道 AOV 输出（赋能 AI 视觉自检与混合视频生成管线）", x: 0, y: 736, size: 24, bold: true, color: .white, centerWidth: CGFloat(W))

    for i in 0..<6 {
        let img = loadImage(args[3 + i * 2])
        let lbl = args[4 + i * 2]
        let col = i % 3
        let row = 1 - (i / 3)
        let x = CGFloat(col * 640)
        let y = CGFloat(row * 360)
        img.draw(in: NSRect(x: x + 2, y: y + 2, width: 636, height: 356))
        NSColor(calibratedRed: 0.04, green: 0.05, blue: 0.07, alpha: 0.78).setFill()
        NSRect(x: x + 10, y: y + 322, width: 280, height: 28).fill()
        drawText(lbl, x: x + 18, y: y + 326, size: 15, bold: true, color: NSColor(calibratedRed: 0.35, green: 0.85, blue: 1.0, alpha: 1.0))
    }
    NSGraphicsContext.restoreGraphicsState()
    savePNG(rep, to: outPath)
} else if mode == "banner" {
    // args: banner out_png text
    let outPath = args[2]
    let text = args[3]
    let W = 1920, H = 64
    let (rep, _) = makeCanvas(W, H)
    NSColor(calibratedRed: 0.04, green: 0.05, blue: 0.08, alpha: 0.82).setFill()
    NSRect(x: 0, y: 0, width: W, height: H).fill()
    NSColor(calibratedRed: 0.22, green: 0.74, blue: 0.97, alpha: 0.9).setFill()
    NSRect(x: 0, y: H - 2, width: W, height: 2).fill()
    drawText(text, x: 0, y: 18, size: 22, bold: true, color: NSColor(calibratedRed: 0.35, green: 0.85, blue: 1.0, alpha: 1.0), centerWidth: CGFloat(W))
    NSGraphicsContext.restoreGraphicsState()
    savePNG(rep, to: outPath)
}
'''


def run(cmd):
    print("+", " ".join(cmd))
    subprocess.run(cmd, check=True)


def main():
    out = os.path.abspath("benchmarks/out")
    rec = os.path.abspath("recordings")
    os.makedirs(rec, exist_ok=True)

    with open(os.path.join(out, "bary_studio_metrics.json")) as f:
        pm = json.load(f)
    with open(os.path.join(out, "blender_cycles_metrics.json")) as f:
        bm = json.load(f)

    # Compile tiny Swift CoreGraphics compositor once
    swift_src = os.path.join(out, "_ab_comp.swift")
    swift_bin = os.path.join(out, "_ab_comp")
    with open(swift_src, "w") as f:
        f.write(SWIFT_COMPOSITOR)
    run(["swiftc", "-O", swift_src, "-o", swift_bin])

    # 1. Build 3 Side-by-Side 1920x640 A/B Comparison Plates
    cases = [
        ("case_a_perfume", "case_a_perfume_studio", "案例 A：奢华商业香水棚拍（1280×720 @ 96 SPP · 同资产 .glb / 同柔光箱 / AgX Punchy · Apple M1）"),
        ("case_b_archviz", "case_b_archviz_interior", "案例 B：阳光极简建筑画廊（1280×720 @ 96 SPP · 物理天空 + 体积雾 + SSS 翡翠 · Apple M1）"),
        ("case_c_cyberpunk", "case_c_cyberpunk_alley", "案例 C：32 盏霓虹雨夜街景（1280×720 @ 64 SPP · 32 面光源 + 湿润积水反射 + 体积雾 · Apple M1）"),
    ]
    ab_plates = []
    for short, pm_key, title in cases:
        b_img = os.path.join(out, f"{short}_blender_cycles.png")
        p_img = os.path.join(out, f"{short}_bary_studio.png")
        b_s = bm[short]["render_ms"] / 1000.0
        p_s = pm[pm_key]["render_ms"] / 1000.0
        speedup = b_s / max(p_s, 0.001)
        plate = os.path.join(out, f"ab_{short}.png")
        ab_plates.append(plate)
        run([
            swift_bin, "ab", b_img, p_img, plate,
            f"Blender 5.3.1 Cycles (Apple M1 Metal GPU)  ·  {b_s:.2f}s",
            f"Bary Studio v2.0 Cinema (Apple M1 Metal)  ·  {p_s:.2f}s  ({speedup:.2f}× 更快)",
            title,
        ])

    # 2. Build Multi-AOV AI Director Contact Sheet
    aov_dir = os.path.join(out, "case_a_perfume_aovs")
    aov_sheet = os.path.join(out, "aov_ai_director_sheet.png")
    run([
        swift_bin, "aov", aov_sheet,
        os.path.join(aov_dir, "beauty.png"), "AOV 1 · Beauty (AgX Punchy)",
        os.path.join(aov_dir, "albedo.png"), "AOV 2 · Demodulated Albedo",
        os.path.join(aov_dir, "normal.png"), "AOV 3 · World Normal + Micro-Bump",
        os.path.join(aov_dir, "depth.png"), "AOV 4 · Linear Depth",
        os.path.join(aov_dir, "entity_id.png"), "AOV 5 · Entity ID Segmentation",
        os.path.join(out, "case_c_cyberpunk_aovs", "depth.png"), "AOV 6 · 32-Neon Alley Depth",
    ])

    # 3. Encode 60-Frame 30fps Full-HD Path-Traced Case C Cyberpunk Tracking Video MP4!
    vid_frames = os.path.join(out, "case_c_bary_studio_frames", "frame_%04d.png")
    cyber_mp4 = os.path.join(rec, "04_bary_studio_v2_cyberpunk_60f_pathtrace.mp4")
    run([
        "ffmpeg", "-y", "-framerate", "30", "-i", vid_frames,
        "-vf", "split[a][b];[b]reverse[r];[a][r]concat=n=2:v=1:a=0,format=yuv420p",
        "-c:v", "libx264", "-crf", "16", "-preset", "slow", "-movflags", "+faststart",
        cyber_mp4,
    ])

    # 4. Build Full 1920x1080 @ 30fps A/B Benchmark Cinema Reel MP4
    vid_p_ms = pm["case_c_cyberpunk_alley"]["video"]["avg_render_ms_per_frame"]
    vid_b_ms = bm["case_c_cyberpunk"]["video"]["avg_ms_per_frame"]
    vid_spd = vid_b_ms / max(vid_p_ms, 1.0)
    banner_png = os.path.join(out, "_cyber_banner.png")
    run([
        swift_bin, "banner", banner_png,
        f"Bary Studio v2.0 30fps 全程光追视频（32 盏霓虹面光源 + SVGF 时空降噪）：{vid_p_ms/1000.0:.2f}s/帧 vs Cycles {vid_b_ms/1000.0:.2f}s/帧（{vid_spd:.2f}× 更快）",
    ])

    ab_mp4 = os.path.join(rec, "03_bary_studio_v2_cinema_vs_blender_cycles_ab.mp4")
    flt_reel = (
        "[0:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x0B0D12,fps=30[s0];"
        "[1:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x0B0D12,fps=30[s1];"
        "[2:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x0B0D12,fps=30[s2];"
        "[3:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x0B0D12,fps=30[s3];"
        "[4:v]scale=1920:1080,fps=30[vid];"
        "[vid][5:v]overlay=0:H-h[s4];"
        "[s0][s1][s2][s3][s4]concat=n=5:v=1:a=0,format=yuv420p"
    )
    run([
        "ffmpeg", "-y",
        "-loop", "1", "-t", "3.5", "-i", ab_plates[0],
        "-loop", "1", "-t", "3.5", "-i", ab_plates[1],
        "-loop", "1", "-t", "3.5", "-i", ab_plates[2],
        "-loop", "1", "-t", "2.5", "-i", aov_sheet,
        "-i", cyber_mp4,
        "-i", banner_png,
        "-filter_complex", flt_reel,
        "-c:v", "libx264", "-crf", "17", "-preset", "slow", "-movflags", "+faststart",
        ab_mp4,
    ])
    for tmp in (swift_src, swift_bin, banner_png):
        if os.path.exists(tmp):
            os.remove(tmp)
    print("\nALL A/B COMPARISON PLATES & CINEMA REELS GENERATED SUCCESSFULLY!")


if __name__ == "__main__":
    main()
