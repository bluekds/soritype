"""Build the Windows dictation icons and their review sheet with Pillow."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


OUTPUT = Path(__file__).resolve().parent
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
TRAY_FILES = {
    "idle": "tray_idle.png",
    "listening": "tray_rec.png",
    "transcribing": "tray_busy.png",
}
COLORS = {
    "idle": ("#3D66EA", "#FFFFFF"),
    "listening": ("#D5304B", "#FFFFFF"),
    "transcribing": ("#F7AF36", "#2C200C"),
}


def render_icon(size, state):
    background, ink = COLORS[state]
    supersample = 8
    scale = size * supersample / 64
    image = Image.new("RGBA", (size * supersample, size * supersample))
    draw = ImageDraw.Draw(image)

    def bounds(left, top, right, bottom):
        return (
            round(left * scale),
            round(top * scale),
            round(right * scale) - 1,
            round(bottom * scale) - 1,
        )

    def rounded(box, radius, fill):
        draw.rounded_rectangle(bounds(*box), round(radius * scale), fill=fill)

    if state == "transcribing":
        rounded((1, 1, 63, 63), 15, "#A96515")
        rounded((3, 3, 61, 61), 13, background)
    else:
        rounded((1, 1, 63, 63), 15, background)

    # The capsule and cradle keep a gap at the bottom of the microphone.
    rounded((17, 12, 33, 36), 8, ink)
    draw.arc(bounds(10, 15, 40, 45), 0, 180, fill=ink, width=round(5 * scale))
    rounded((10, 26, 15, 33), 2.5, ink)
    rounded((35, 26, 40, 33), 2.5, ink)
    draw.rectangle(bounds(22.5, 43, 27.5, 50), fill=ink)
    rounded((16, 48, 34, 53), 2.5, ink)

    if state == "idle":
        draw.rectangle(bounds(48, 25, 53, 43), fill=ink)
        rounded((44, 24, 57, 29), 1.5, ink)
        rounded((44, 39, 57, 44), 1.5, ink)
    elif state == "listening":
        draw.ellipse(bounds(44, 27, 57, 40), fill=ink)
    else:
        rounded((44, 26, 57, 31), 2.5, ink)
        rounded((44, 35, 53, 40), 2.5, ink)

    return image.resize((size, size), Image.Resampling.BOX)


def preview_font(size, bold=False):
    filename = "segoeuib.ttf" if bold else "segoeui.ttf"
    try:
        return ImageFont.truetype(filename, size)
    except OSError:
        return ImageFont.load_default(size=size)


def make_preview(icon, tray_icons):
    sheet = Image.new("RGB", (768, 454), "#FFFFFF")
    draw = ImageDraw.Draw(sheet)
    title = preview_font(28, bold=True)
    heading = preview_font(15, bold=True)
    label = preview_font(13)
    small = preview_font(12)
    ink = "#192337"
    muted = "#4C5B71"
    items = (
        ("App", "icon.ico", icon.ico.getimage((64, 64))),
        ("Idle", "tray_idle.png", tray_icons["idle"]),
        ("Listening", "tray_rec.png", tray_icons["listening"]),
        ("Transcribing", "tray_busy.png", tray_icons["transcribing"]),
    )

    def place(asset, x, y):
        sheet.paste(asset, (x - asset.width // 2, y - asset.height // 2), asset)

    draw.text((24, 21), "Korean dictation", font=title, fill=ink)
    draw.text((24, 59), "Windows app and tray icons", font=label, fill=muted)

    for index, (state, filename, asset) in enumerate(items):
        left = 24 + index * 183
        center = left + 85
        draw.rounded_rectangle((left, 94, left + 171, 223), radius=12, fill="#EFF3F8")
        place(asset, center, 140)
        draw.text((center, 184), state, font=heading, fill=ink, anchor="mt")
        draw.text((center, 203), filename, font=small, fill=muted, anchor="mt")

    draw.text((24, 245), "Taskbar preview at actual size", font=heading, fill=ink)
    for left, name, background, foreground in (
        (24, "Light", "#F3F3F3", ink),
        (396, "Dark", "#202020", "#F3F3F3"),
    ):
        draw.rounded_rectangle(
            (left, 275, left + 347, 429), radius=12, fill=background, outline="#DBE1E9"
        )
        draw.text((left + 14, 286), name, font=heading, fill=foreground)

        for index, (state, _, asset) in enumerate(items):
            center = left + 76 + index * 74
            draw.text((center, 315), state, font=small, fill=foreground, anchor="mt")
            for size, y in ((16, 352), (32, 399)):
                if index == 0:
                    sample = icon.ico.getimage((size, size))
                else:
                    sample = asset.resize((size, size), Image.Resampling.LANCZOS)
                place(sample, center, y)

        for size, y in ((16, 352), (32, 399)):
            draw.text((left + 14, y), f"{size} px", font=small, fill=foreground, anchor="lm")

    sheet.save(OUTPUT / "preview.png", optimize=True)


def main():
    frames = [render_icon(size, "idle") for size in ICO_SIZES]
    icon_path = OUTPUT / "icon.ico"
    frames[-1].save(
        icon_path, sizes=[frame.size for frame in frames], append_images=frames[:-1]
    )

    tray_icons = {}
    for state, filename in TRAY_FILES.items():
        icon = render_icon(64, state)
        icon.save(OUTPUT / filename, optimize=True)
        tray_icons[state] = icon

    with Image.open(icon_path) as icon:
        make_preview(icon, tray_icons)


if __name__ == "__main__":
    main()
