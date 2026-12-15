"""Builds the bundled five-page sample PDF for Paperlane.

Run from the app folder:  python tools/generate_sample_pdf.py
Needs reportlab (pip install reportlab). The generated sample.pdf is committed
as an asset so the Rust build does not depend on Python.
"""
from pathlib import Path

from reportlab.lib.colors import HexColor
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas

ROOT = Path(__file__).resolve().parent.parent
FONTS = ROOT / "assets" / "fonts"
OUT = ROOT / "assets" / "sample.pdf"

W, H = 612, 792

INK = HexColor("#172330")
INK_SOFT = HexColor("#233244")
PAPER = HexColor("#FCFAF5")
CREAM = HexColor("#F8F1E6")
CREAM_MUTED = HexColor("#C7C0B4")
TERRACOTTA = HexColor("#E2623F")
TERRACOTTA_DARK = HexColor("#C9502F")
SAGE = HexColor("#3F7569")
GOLD = HexColor("#E4AE4A")
MUTED = HexColor("#6D7680")
LINE = HexColor("#E5DDD0")
SAND = HexColor("#F1E8DB")
BLUSH = HexColor("#F7E8E0")
WHITE = HexColor("#FFFFFF")

for name, file in [
    ("Inter", "Inter-Regular.ttf"),
    ("Inter-Medium", "Inter-Medium.ttf"),
    ("Inter-SemiBold", "Inter-SemiBold.ttf"),
    ("Inter-Bold", "Inter-Bold.ttf"),
    ("Display-SemiBold", "InterDisplay-SemiBold.ttf"),
    ("Display-Bold", "InterDisplay-Bold.ttf"),
]:
    pdfmetrics.registerFont(TTFont(name, str(FONTS / file)))


def wrap(text, font, size, width):
    words = text.split()
    lines, current = [], ""
    for word in words:
        trial = word if not current else current + " " + word
        if pdfmetrics.stringWidth(trial, font, size) <= width:
            current = trial
        else:
            if current:
                lines.append(current)
            current = word
    if current:
        lines.append(current)
    return lines


def paragraph(c, text, x, top, width, font="Inter", size=10.3, leading=15.6, color=INK_SOFT):
    c.setFillColor(color)
    c.setFont(font, size)
    y = top - size
    for line in wrap(text, font, size, width):
        c.drawString(x, y, line)
        y -= leading
    return y - (leading - size)


def text(c, x, y, s, font, size, color, align="left", char_space=None):
    c.setFillColor(color)
    c.setFont(font, size)
    if char_space is not None:
        width = pdfmetrics.stringWidth(s, font, size) + char_space * max(len(s) - 1, 0)
        if align == "right":
            x -= width
        elif align == "center":
            x -= width / 2
        t = c.beginText()
        t.setTextOrigin(x, y)
        t.setFont(font, size)
        t.setCharSpace(char_space)
        t.textOut(s)
        # Character spacing is part of the PDF graphics state; clear it so later
        # paragraphs and headings keep their normal metrics.
        t.setCharSpace(0)
        c.drawText(t)
        return
    if align == "right":
        c.drawRightString(x, y, s)
    elif align == "center":
        c.drawCentredString(x, y, s)
    else:
        c.drawString(x, y, s)


def header(c, section, number):
    c.setFillColor(PAPER)
    c.rect(0, 0, W, H, stroke=0, fill=1)
    text(c, 54, 744, "PAPERLANE FIELD NOTES", "Inter-SemiBold", 8, MUTED, char_space=1.2)
    text(c, 558, 744, f"{number}  —  {section}", "Inter-SemiBold", 8, TERRACOTTA, align="right", char_space=1.1)
    c.setStrokeColor(LINE)
    c.setLineWidth(0.8)
    c.line(54, 732, 558, 732)


def footer(c, page):
    c.setStrokeColor(LINE)
    c.setLineWidth(0.8)
    c.line(54, 52, 558, 52)
    text(c, 54, 37, "The Quiet Craft of Reading", "Inter-Medium", 8, MUTED)
    text(c, 558, 37, f"{page:02d}", "Inter-SemiBold", 8.5, TERRACOTTA, align="right")


def circle(c, x, y, r, fill=None, stroke=None, width=1):
    if fill is not None:
        c.setFillColor(fill)
    if stroke is not None:
        c.setStrokeColor(stroke)
        c.setLineWidth(width)
    c.circle(x, y, r, stroke=1 if stroke is not None else 0, fill=1 if fill is not None else 0)


def cover(c):
    c.setFillColor(INK)
    c.rect(0, 0, W, H, stroke=0, fill=1)

    # Warm geometric sun and orbit lines.
    circle(c, 462, 634, 100, stroke=HexColor("#334355"), width=0.9)
    circle(c, 462, 634, 80, fill=TERRACOTTA)
    c.setStrokeColor(INK)
    c.setLineWidth(2.2)
    c.line(382, 634, 542, 634)
    circle(c, 462, 634, 80, stroke=INK, width=2.0)
    circle(c, 540, 700, 5, fill=GOLD)

    text(c, 54, 742, "PAPERLANE PRESS", "Inter-SemiBold", 9, TERRACOTTA, char_space=1.8)
    text(c, 558, 742, "FIELD NOTES  ·  ISSUE 04", "Inter-SemiBold", 8, CREAM_MUTED, align="right", char_space=1.4)
    c.setStrokeColor(HexColor("#334355"))
    c.setLineWidth(0.8)
    c.line(54, 724, 558, 724)

    c.setFillColor(CREAM)
    c.setFont("Display-Bold", 60)
    c.drawString(50, 600, "The Quiet")
    c.drawString(50, 536, "Craft of")
    c.drawString(50, 472, "Reading")

    paragraph(
        c,
        "A short field guide to slower pages, better questions, and the art of paying attention.",
        54, 392, 292, font="Inter", size=13, leading=19.5, color=CREAM_MUTED,
    )

    c.setFillColor(TERRACOTTA)
    c.rect(54, 300, 44, 3, stroke=0, fill=1)
    text(c, 54, 270, "IN THIS ISSUE", "Inter-SemiBold", 8, TERRACOTTA, char_space=1.5)
    items = [
        ("01", "A case for slower pages"),
        ("02", "Five ways to read deeply"),
        ("03", "What stays with us"),
        ("04", "A reading ritual to keep"),
    ]
    y = 244
    for num, label in items:
        text(c, 54, y, num, "Inter-SemiBold", 8.5, TERRACOTTA)
        text(c, 82, y, label, "Inter-Medium", 10, CREAM)
        y -= 22

    text(c, 558, 232, "04", "Display-Bold", 106, TERRACOTTA, align="right")
    text(c, 557, 212, "FIVE PAGES  ·  READ SLOWLY", "Inter-SemiBold", 7, CREAM_MUTED, align="right", char_space=1.1)

    c.setFillColor(CREAM)
    c.rect(0, 0, W, 88, stroke=0, fill=1)
    c.setFillColor(TERRACOTTA)
    c.rect(0, 84, W, 4, stroke=0, fill=1)
    text(c, 54, 50, "A PAPERLANE FIELD GUIDE", "Inter-SemiBold", 8.5, INK, char_space=1.4)
    text(c, 54, 30, "Made to be read slowly.", "Inter", 10, MUTED)
    text(c, 558, 42, "The Quiet Craft of Reading", "Inter-SemiBold", 9.5, INK, align="right")


def essay(c):
    header(c, "ESSAY", "01")
    text(c, 54, 696, "THE PRACTICE", "Inter-SemiBold", 8.5, TERRACOTTA, char_space=1.6)
    text(c, 52, 650, "A case for slower pages", "Display-Bold", 40, INK)
    text(c, 54, 624, "Reading quickly is useful. Reading slowly is transformative.", "Inter", 12.2, MUTED)

    # Quote card.
    c.setFillColor(INK)
    c.roundRect(54, 470, 504, 130, 14, stroke=0, fill=1)
    circle(c, 520, 584, 42, fill=INK_SOFT)
    text(c, 512, 566, "“", "Display-Bold", 54, TERRACOTTA, align="center")
    text(c, 80, 558, "Attention is the rarest and purest", "Display-SemiBold", 17, CREAM)
    text(c, 80, 535, "form of generosity.", "Display-SemiBold", 17, CREAM)
    text(c, 80, 507, "SIMONE WEIL", "Inter-SemiBold", 7.6, TERRACOTTA, char_space=1.4)

    left = (
        "We live in an age of skim. A message arrives, a headline flashes, a document is "
        "scrolled to the bottom before the first paragraph has finished its thought. There "
        "is nothing wrong with moving quickly when the stakes are low. But some pages ask "
        "for something else: a little time, a quiet chair, and the willingness to let an "
        "idea unfold at its own pace."
    )
    left2 = (
        "Slow reading is not a performance. It is simply the decision to stay. When you "
        "stay, details begin to surface — the turn of an argument, the word chosen instead "
        "of its near neighbour, the question hiding beneath the one on the page."
    )
    right = (
        "The good news is that it takes very little to begin. Put the phone in another room. "
        "Read with a pencil in hand. Pause at the end of each section and ask what you would "
        "say if a friend asked you what it meant."
    )
    right2 = (
        "Over time, this small ritual changes the texture of attention. Pages stop being "
        "containers of information and become places to think. You finish a chapter and "
        "find that you have not only read it; you have used it."
    )

    y = paragraph(c, left, 54, 438, 236, size=10.2, leading=15.4)
    y = paragraph(c, left2, 54, y - 12, 236, size=10.2, leading=15.4)
    c.setFillColor(TERRACOTTA)
    c.rect(54, y - 28, 26, 2, stroke=0, fill=1)

    y = paragraph(c, right, 318, 438, 240, size=10.2, leading=15.4)
    paragraph(c, right2, 318, y - 12, 240, size=10.2, leading=15.4)

    # Pull quote.
    c.setFillColor(TERRACOTTA)
    c.rect(54, 104, 4, 72, stroke=0, fill=1)
    text(c, 76, 160, "The point is not to read more pages.", "Display-SemiBold", 18, INK)
    text(c, 76, 135, "It is to let a few pages read you back.", "Display-SemiBold", 18, INK)
    text(c, 76, 110, "FROM THE EDITOR'S DESK", "Inter-SemiBold", 7.4, MUTED, char_space=1.3)
    footer(c, 2)


def practice(c):
    header(c, "PRACTICE", "02")
    text(c, 54, 696, "A SHORT FIELD GUIDE", "Inter-SemiBold", 8.5, TERRACOTTA, char_space=1.6)
    text(c, 52, 650, "Five ways to read deeply", "Display-Bold", 40, INK)
    text(c, 54, 624, "Small habits that turn a page into a place to think.", "Inter", 12.2, MUTED)

    rows = [
        ("01", "Set the scene.", "Clear the desk, silence notifications, and keep a pencil within reach. Ritual tells the brain that it is time to settle.", TERRACOTTA),
        ("02", "Read the map first.", "Skim the headings, captions, and the first and last paragraphs. A little orientation makes the journey smoother.", SAGE),
        ("03", "Ask three questions.", "What is the author trying to say? Do I believe it? What would I do with it? Write them in the margin.", GOLD),
        ("04", "Mark, don't highlight.", "Underline only what you would explain to a friend. A short margin note beats a page of colour.", INK),
        ("05", "Close the loop.", "Before moving on, summarise the page in one sentence — out loud if you can. If you can't, read it again.", TERRACOTTA),
    ]
    y_top = 590
    for i, (num, title, body, color) in enumerate(rows):
        base = y_top - i * 104
        circle(c, 78, base - 4, 19, fill=color)
        text(c, 78, base - 7.5, num, "Inter-Bold", 8.8, WHITE if color != GOLD else INK, align="center")
        text(c, 114, base, title, "Inter-SemiBold", 15, INK)
        paragraph(c, body, 114, base - 14, 420, size=10.2, leading=15.5, color=MUTED)
        if i < len(rows) - 1:
            c.setStrokeColor(LINE)
            c.setLineWidth(0.8)
            c.line(114, base - 70, 558, base - 70)
    footer(c, 3)


def chart(c):
    header(c, "EVIDENCE", "03")
    text(c, 54, 696, "THE SHAPE OF A GOOD PAGE", "Inter-SemiBold", 8.5, TERRACOTTA, char_space=1.6)
    text(c, 52, 650, "What stays with us", "Display-Bold", 40, INK)
    text(c, 54, 624, "Readers were asked what they remembered one week after finishing a chapter.", "Inter", 11.2, MUTED)

    # Chart card.
    c.setFillColor(WHITE)
    c.setStrokeColor(LINE)
    c.setLineWidth(0.9)
    c.roundRect(54, 360, 504, 238, 14, stroke=1, fill=1)
    text(c, 78, 568, "RECALL AFTER ONE WEEK", "Inter-SemiBold", 8, MUTED, char_space=1.3)
    text(c, 534, 568, "Share of readers", "Inter", 8.5, MUTED, align="right")

    bars = [
        ("Bookmarked the key idea", 0.86, TERRACOTTA),
        ("Wrote a margin note", 0.72, SAGE),
        ("Highlighted only", 0.48, GOLD),
        ("Skimmed once", 0.22, INK_SOFT),
    ]
    top = 532
    for label, value, color in bars:
        text(c, 78, top, label, "Inter-Medium", 9.6, INK)
        text(c, 534, top, f"{int(value * 100)}%", "Inter-SemiBold", 9.6, INK, align="right")
        c.setFillColor(SAND)
        c.roundRect(78, top - 17, 456, 8, 4, stroke=0, fill=1)
        c.setFillColor(color)
        c.roundRect(78, top - 17, max(10, 456 * value), 8, 4, stroke=0, fill=1)
        top -= 45

    c.setFillColor(TERRACOTTA)
    c.rect(54, 316, 28, 2.5, stroke=0, fill=1)

    paragraph(
        c,
        "Memory is not a recording. It is a reconstruction, rebuilt each time we reach for it. The more hooks we leave — a note in the margin, a question at the top of the page, a spoken summary — the easier it is to find the thread again.",
        54, 290, 240, size=10.3, leading=15.6, color=INK_SOFT,
    )
    paragraph(
        c,
        "Notice that the two strongest habits both involve turning a thought into your own words. A highlighter marks where an idea lives; a note tells you why it mattered.",
        54, 176, 240, size=10.3, leading=15.6, color=INK_SOFT,
    )

    c.setFillColor(BLUSH)
    c.roundRect(318, 146, 240, 158, 14, stroke=0, fill=1)
    text(c, 340, 278, "TRY IT TONIGHT", "Inter-SemiBold", 8.2, TERRACOTTA_DARK, char_space=1.4)
    paragraph(
        c,
        "Finish your next chapter by writing one sentence in your own words. Not a summary of everything — just the one idea you want to keep.",
        340, 252, 196, font="Inter-Medium", size=10.5, leading=16, color=INK,
    )
    footer(c, 4)


def ritual(c):
    c.setFillColor(INK)
    c.rect(0, 0, W, H, stroke=0, fill=1)
    text(c, 54, 742, "PAPERLANE FIELD NOTES", "Inter-SemiBold", 8, CREAM_MUTED, char_space=1.2)
    text(c, 558, 742, "04  —  RITUAL", "Inter-SemiBold", 8, TERRACOTTA, align="right", char_space=1.1)
    c.setStrokeColor(HexColor("#334355"))
    c.setLineWidth(0.8)
    c.line(54, 724, 558, 724)

    text(c, 54, 688, "A READING RITUAL", "Inter-SemiBold", 8.5, TERRACOTTA, char_space=1.6)
    c.setFillColor(CREAM)
    c.setFont("Display-Bold", 43)
    c.drawString(51, 634, "Make room for")
    c.drawString(51, 585, "the quiet page")
    paragraph(
        c,
        "You do not need a study, a silent house, or a free afternoon. Ten minutes with one page is enough to begin. Choose a time you already keep — the first coffee, the last train, the hour before sleep — and let it become yours.",
        54, 548, 262, font="Inter", size=11.2, leading=17.2, color=CREAM_MUTED,
    )

    # Ritual card.
    c.setFillColor(CREAM)
    c.roundRect(348, 332, 210, 244, 16, stroke=0, fill=1)
    text(c, 372, 544, "YOUR READING RITUAL", "Inter-SemiBold", 7.6, TERRACOTTA_DARK, char_space=1.2)
    text(c, 372, 514, "Ten quiet minutes", "Display-SemiBold", 19, INK)
    checks = [
        "One page, chosen slowly",
        "Phone in another room",
        "Pencil in hand",
        "One sentence at the end",
    ]
    y = 474
    for item in checks:
        circle(c, 382, y + 3.5, 9, fill=TERRACOTTA)
        c.setStrokeColor(WHITE)
        c.setLineWidth(1.6)
        c.setLineCap(1)
        c.line(378, y + 3.5, 381, y + 0.5)
        c.line(381, y + 0.5, 386.5, y + 7)
        text(c, 400, y, item, "Inter-Medium", 9.8, INK)
        y -= 33

    # Big closing quote.
    text(c, 54, 252, "“", "Display-Bold", 58, TERRACOTTA)
    text(c, 86, 242, "Read not to turn the page,", "Display-SemiBold", 23, CREAM)
    text(c, 86, 212, "but to let the page turn", "Display-SemiBold", 23, CREAM)
    text(c, 86, 182, "something in you.", "Display-SemiBold", 23, CREAM)
    text(c, 86, 146, "PAPERLANE FIELD NOTES  ·  ISSUE 04", "Inter-SemiBold", 7.4, TERRACOTTA, char_space=1.3)

    c.setFillColor(TERRACOTTA)
    c.rect(0, 0, W, 88, stroke=0, fill=1)
    text(c, 54, 50, "PAPERLANE PRESS", "Inter-Bold", 8.5, INK, char_space=1.5)
    text(c, 54, 30, "For curious minds and slower afternoons.", "Inter-Medium", 10, INK)
    text(c, 558, 42, "The Quiet Craft of Reading", "Inter-SemiBold", 9.5, INK, align="right")


def main():
    OUT.parent.mkdir(parents=True, exist_ok=True)
    c = canvas.Canvas(str(OUT), pagesize=(W, H), pageCompression=1)
    c.setTitle("The Quiet Craft of Reading")
    c.setAuthor("Paperlane Press")
    c.setSubject("A short field guide to slower pages, better questions, and the art of paying attention.")
    c.setCreator("Paperlane Field Notes")
    c.setKeywords("reading, attention, field guide, sample document")
    cover(c)
    c.showPage()
    essay(c)
    c.showPage()
    practice(c)
    c.showPage()
    chart(c)
    c.showPage()
    ritual(c)
    c.showPage()
    c.save()
    print(f"Wrote {OUT} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
