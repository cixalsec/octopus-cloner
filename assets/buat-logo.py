#!/usr/bin/env python3
"""Gambar logo OCTOPUS CLONER: gurita ungu glossy efek plastik bening."""
import math
from PIL import Image, ImageDraw, ImageFilter

S = 2048  # supersampling, hasil akhir 1024


def vertical_gradient(size, top, bottom):
    w, h = size
    img = Image.new("RGBA", size)
    draw = ImageDraw.Draw(img)
    for y in range(h):
        t = y / max(h - 1, 1)
        color = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        draw.line([(0, y), (w, y)], fill=color)
    return img


def bezier(p0, p1, p2, steps=40):
    pts = []
    for i in range(steps + 1):
        t = i / steps
        x = (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0]
        y = (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]
        pts.append((x, y))
    return pts


def draw_octopus(size=S):
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    cx = size / 2
    head_top = size * 0.10
    head_bottom = size * 0.56
    head_w = size * 0.68
    left = cx - head_w / 2
    right = cx + head_w / 2

    # --- Tentakel (8) di belakang kepala ---
    tentacle_colors = [(124, 58, 237), (147, 51, 234), (168, 85, 247), (126, 34, 206)]
    for i in range(8):
        t = i / 7
        start_x = left + head_w * (0.08 + 0.84 * t)
        start = (start_x, head_bottom - size * 0.03)
        sway = (t - 0.5) * size * 0.30
        end = (start_x + sway, size * 0.88)
        ctrl = (start_x + sway * 0.2 + (size * 0.05 if i % 2 else -size * 0.05), size * 0.80)
        pts = bezier(start, ctrl, end)
        color = tentacle_colors[i % len(tentacle_colors)] + (255,)
        width = int(size * 0.066)
        draw.line(pts, fill=color, width=width, joint="curve")
        r = width / 2
        draw.ellipse([end[0] - r, end[1] - r, end[0] + r, end[1] + r], fill=color)
        # Garis kilau plastik di tentakel
        shine_pts = [(x - width * 0.18, y) for x, y in pts[4:-4]]
        draw.line(shine_pts, fill=(255, 255, 255, 70), width=int(width * 0.28), joint="curve")
        # Bintik pengisap
        for s in (0.45, 0.65, 0.85):
            idx = int(s * (len(pts) - 1))
            px, py = pts[idx]
            pr = size * 0.016
            draw.ellipse([px - pr, py - pr, px + pr, py + pr], fill=(233, 213, 255, 200))

    # --- Kepala dengan gradasi ungu ---
    mask = Image.new("L", (size, size), 0)
    md = ImageDraw.Draw(mask)
    md.ellipse([left, head_top, right, head_bottom + size * 0.14], fill=255)
    # Tepi bawah bergelombang
    for i in range(6):
        x = left + head_w * (i + 0.5) / 6
        r = head_w / 12
        md.ellipse([x - r, head_bottom - r, x + r, head_bottom + r], fill=255)

    gradient = vertical_gradient((size, size), (216, 180, 254), (109, 40, 217))
    img.paste(gradient, (0, 0), mask)
    draw = ImageDraw.Draw(img)

    # Bintik terang di kepala (terpotong mask)
    spots = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    sd = ImageDraw.Draw(spots)
    for fx, fy, fr in [(0.30, 0.24, 0.045), (0.68, 0.20, 0.035), (0.76, 0.34, 0.05), (0.24, 0.40, 0.03)]:
        x, y, r = size * fx, size * fy, size * fr
        sd.ellipse([x - r, y - r, x + r, y + r], fill=(255, 255, 255, 55))
    spots.putalpha(Image.composite(spots.split()[3], Image.new("L", (size, size), 0), mask))
    img.alpha_composite(spots)
    draw = ImageDraw.Draw(img)

    # --- Wajah ---
    eye_y = size * 0.40
    for dx in (-0.13, 0.13):
        ex = cx + size * dx
        er = size * 0.085
        draw.ellipse([ex - er, eye_y - er, ex + er, eye_y + er], fill=(255, 255, 255, 255))
        pr = er * 0.52
        draw.ellipse(
            [ex - pr + er * 0.15, eye_y - pr + er * 0.1, ex + pr + er * 0.15, eye_y + pr + er * 0.1],
            fill=(30, 27, 75, 255),
        )
        hr = pr * 0.38
        draw.ellipse(
            [ex - hr, eye_y - pr * 0.55 - hr, ex + hr, eye_y - pr * 0.55 + hr],
            fill=(255, 255, 255, 255),
        )
    # Pipi merona
    for dx in (-0.21, 0.21):
        bx, by, br = cx + size * dx, size * 0.50, size * 0.045
        draw.ellipse([bx - br, by - br * 0.6, bx + br, by + br * 0.6], fill=(244, 114, 182, 140))
    # Senyum
    draw.arc(
        [cx - size * 0.07, size * 0.44, cx + size * 0.07, size * 0.56],
        start=15, end=165, fill=(30, 27, 75, 255), width=int(size * 0.014),
    )

    # --- Kilau plastik bening di kepala ---
    gloss = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(gloss)
    gd.ellipse(
        [left + head_w * 0.10, head_top + size * 0.03, left + head_w * 0.52, head_top + size * 0.20],
        fill=(255, 255, 255, 85),
    )
    gloss = gloss.rotate(18, resample=Image.BICUBIC, center=(cx, size * 0.3))
    gloss = gloss.filter(ImageFilter.GaussianBlur(size * 0.012))
    gloss.putalpha(Image.composite(gloss.split()[3], Image.new("L", (size, size), 0), mask))
    img.alpha_composite(gloss)

    return img


def main():
    octopus = draw_octopus()
    logo = octopus.resize((1024, 1024), Image.LANCZOS)
    logo.save("assets/logo.png")

    # Ikon aplikasi: kotak membulat ungu glossy + gurita
    icon = vertical_gradient((S, S), (168, 85, 247), (76, 29, 149))
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S, S], radius=int(S * 0.22), fill=255)
    base = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    base.paste(icon, (0, 0), mask)
    # Kilau plastik bening diagonal di ikon
    gloss = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    gd = ImageDraw.Draw(gloss)
    gd.ellipse([-S * 0.3, -S * 0.55, S * 0.9, S * 0.25], fill=(255, 255, 255, 90))
    gloss = gloss.filter(ImageFilter.GaussianBlur(S * 0.03))
    gloss.putalpha(Image.composite(gloss.split()[3], Image.new("L", (S, S), 0), mask))
    base.alpha_composite(gloss)
    small = octopus.resize((int(S * 0.86), int(S * 0.86)), Image.LANCZOS)
    base.alpha_composite(small, (int(S * 0.07), int(S * 0.09)))
    base.resize((1024, 1024), Image.LANCZOS).save("assets/icon.png")
    # .ico multi-ukuran untuk Windows
    base.resize((256, 256), Image.LANCZOS).save(
        "assets/icon.ico", sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
    )
    print("logo.png, icon.png, icon.ico selesai")


if __name__ == "__main__":
    main()
