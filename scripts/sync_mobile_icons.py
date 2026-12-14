#!/usr/bin/env python3
"""Synchronizes official Strata Account Manager (SAM) icons into generated iOS and Android projects.

Eliminates every default Tauri placeholder icon across AppIcon.appiconset, launch images,
and Android mipmap/drawable resources.

@version 1.0.0
Changelog:
- 1.0.0 (2026-12-14): Initial 5-OS mobile icon synchronizer for iOS AppIcon.appiconset and Android mipmap adaptive icons.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
from PIL import Image

BG_HEX = (0x0B, 0x0E, 0x14)


def load_opaque_square(src: pathlib.Path, size: int) -> Image.Image:
    """Composites transparent rounded source icon onto solid dark #0b0e14 background."""
    base = Image.new("RGBA", (size, size), (*BG_HEX, 255))
    fg = Image.open(src).convert("RGBA").resize((size, size), Image.Resampling.LANCZOS)
    base.alpha_composite(fg)
    return base.convert("RGB")


def load_adaptive_foreground(src: pathlib.Path, canvas_size: int) -> Image.Image:
    """Renders centered SAM icon inside Android's 66% adaptive icon safe zone."""
    canvas = Image.new("RGBA", (canvas_size, canvas_size), (0, 0, 0, 0))
    inner = max(1, int(round(canvas_size * 0.68)))
    fg = Image.open(src).convert("RGBA").resize((inner, inner), Image.Resampling.LANCZOS)
    offset = (canvas_size - inner) // 2
    canvas.alpha_composite(fg, (offset, offset))
    return canvas


def sync_ios(src: pathlib.Path, apple_root: pathlib.Path) -> None:
    appiconsets = list(apple_root.rglob("*.appiconset"))
    if not appiconsets:
        raise RuntimeError(f"No .appiconset found under {apple_root}")

    specs = [
        ("iphone", "20x20", "2x", 40, "AppIcon-20x20@2x.png"),
        ("iphone", "20x20", "3x", 60, "AppIcon-20x20@3x.png"),
        ("iphone", "29x29", "2x", 58, "AppIcon-29x29@2x.png"),
        ("iphone", "29x29", "3x", 87, "AppIcon-29x29@3x.png"),
        ("iphone", "40x40", "2x", 80, "AppIcon-40x40@2x.png"),
        ("iphone", "40x40", "3x", 120, "AppIcon-40x40@3x.png"),
        ("iphone", "60x60", "2x", 120, "AppIcon-60x60@2x.png"),
        ("iphone", "60x60", "3x", 180, "AppIcon-60x60@3x.png"),
        ("ipad", "20x20", "1x", 20, "AppIcon-20x20@1x.png"),
        ("ipad", "20x20", "2x", 40, "AppIcon-20x20@2x-1.png"),
        ("ipad", "29x29", "1x", 29, "AppIcon-29x29@1x.png"),
        ("ipad", "29x29", "2x", 58, "AppIcon-29x29@2x-1.png"),
        ("ipad", "40x40", "1x", 40, "AppIcon-40x40@1x.png"),
        ("ipad", "40x40", "2x", 80, "AppIcon-40x40@2x-1.png"),
        ("ipad", "76x76", "1x", 76, "AppIcon-76x76@1x.png"),
        ("ipad", "76x76", "2x", 152, "AppIcon-76x76@2x.png"),
        ("ipad", "83.5x83.5", "2x", 167, "AppIcon-83.5x83.5@2x.png"),
        ("ios-marketing", "1024x1024", "1x", 1024, "AppIcon-512@2x.png"),
    ]

    for iconset in appiconsets:
        for stale in iconset.glob("*.png"):
            stale.unlink()
        images = []
        for idiom, size_label, scale, px, filename in specs:
            out_path = iconset / filename
            load_opaque_square(src, px).save(out_path, format="PNG")
            images.append(
                {
                    "idiom": idiom,
                    "size": size_label,
                    "scale": scale,
                    "filename": filename,
                }
            )
        contents = {
            "images": images,
            "info": {"version": 1, "author": "xcode"},
        }
        (iconset / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n", encoding="utf-8")
        print(f"[SAM] Synced {len(specs)} opaque iOS icons into {iconset}")

    # Replace any leftover default Tauri PNGs in Xcode asset catalogs (e.g. Splash/Launch).
    for png in apple_root.rglob("*.png"):
        if png.parent.suffix == ".appiconset":
            continue
        with Image.open(png) as existing:
            w, h = existing.size
        side = max(w, h, 128)
        load_opaque_square(src, side).resize((w, h), Image.Resampling.LANCZOS).save(png, format="PNG")
        print(f"[SAM] Replaced residual Apple PNG asset: {png}")


def sync_android(src: pathlib.Path, android_res: pathlib.Path) -> None:
    densities = [
        ("mipmap-mdpi", 48, 108),
        ("mipmap-hdpi", 72, 162),
        ("mipmap-xhdpi", 96, 216),
        ("mipmap-xxhdpi", 144, 324),
        ("mipmap-xxxhdpi", 192, 432),
    ]
    for folder, launcher_px, fg_px in densities:
        d = android_res / folder
        d.mkdir(parents=True, exist_ok=True)
        opaque = load_opaque_square(src, launcher_px)
        opaque.save(d / "ic_launcher.png", format="PNG")
        opaque.save(d / "ic_launcher_round.png", format="PNG")
        load_adaptive_foreground(src, fg_px).save(d / "ic_launcher_foreground.png", format="PNG")
        print(f"[SAM] Synced Android launcher icons in {d}")

    # Remove default Tauri vector foreground XMLs that override PNG adaptive foregrounds.
    for xml in android_res.rglob("ic_launcher_foreground.xml"):
        xml.unlink()
        print(f"[SAM] Removed conflicting default vector: {xml}")

    bg_xml = android_res / "values" / "ic_launcher_background.xml"
    bg_xml.parent.mkdir(parents=True, exist_ok=True)
    bg_xml.write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<resources>\n"
        '    <color name="ic_launcher_background">#0b0e14</color>\n'
        "</resources>\n",
        encoding="utf-8",
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--platform", choices=["ios", "android"], required=True)
    parser.add_argument("--source", default="assets/branding/icons/icon-1024x1024.png")
    args = parser.parse_args()

    src = pathlib.Path(args.source)
    if not src.is_file():
        print(f"Missing source icon: {src}", file=sys.stderr)
        return 1

    if args.platform == "ios":
        sync_ios(src, pathlib.Path("src-tauri/gen/apple"))
    else:
        sync_android(src, pathlib.Path("src-tauri/gen/android/app/src/main/res"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
