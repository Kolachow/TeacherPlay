# Konwersja wektorowych PDF z Canva na proste SVG (bez tła, tekst jako krzywe).
# Użycie: python -I pdf_to_svg.py <pdf> <strona_od_1> <wyjście.svg> [--mono] [--crop]
#   --mono  wszystkie kształty jednym kolorem #FFFFFF, viewBox 0 0 24 24 (ikony przycisków)
#   --crop  viewBox przycięty do zawartości (logo)
# Wymaga PyMuPDF (pip --target D:\DevTools\pylib). Nie rysuje nic nowego: bierze kształty z PDF.
import re
import sys

import pymupdf

NUM = r"-?(?:\d+\.?\d*|\.\d+)(?:[eE]-?\d+)?"
TOK = re.compile(r"[MLCHVZmlchvz]|" + NUM)


def parse_matrix(s):
    if not s:
        return (1, 0, 0, 1, 0, 0)
    return tuple(float(x) for x in re.findall(NUM, s))


def mul(a, b):  # a potem b (a wewnątrz, b na zewnątrz)
    return (
        a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5],
    )


def transform_path(d, m):
    """Ścieżka (tylko polecenia bezwzględne M L C H V Z) przeliczona macierzą m; zwraca listę segmentów."""
    toks = TOK.findall(d)
    out, i, cmd, cur = [], 0, None, (0.0, 0.0)

    def pt(x, y):
        return (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])

    while i < len(toks):
        t = toks[i]
        if t.isalpha():
            cmd = t
            i += 1
            if cmd in "Zz":
                out.append(("Z",))
            continue
        if cmd == "M" or cmd == "L":
            cur = (float(toks[i]), float(toks[i + 1]))
            out.append((cmd, pt(*cur)))
            i += 2
            if cmd == "M":
                cmd = "L"
        elif cmd == "H":
            cur = (float(t), cur[1])
            out.append(("L", pt(*cur)))
            i += 1
        elif cmd == "V":
            cur = (cur[0], float(t))
            out.append(("L", pt(*cur)))
            i += 1
        elif cmd == "C":
            p = [float(x) for x in toks[i:i + 6]]
            cur = (p[4], p[5])
            out.append(("C", pt(p[0], p[1]), pt(p[2], p[3]), pt(p[4], p[5])))
            i += 6
        else:
            raise ValueError("nieobsługiwane polecenie " + str(cmd))
    return out


def fmt(v):
    s = f"{v:.2f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def seg_str(segs):
    parts = []
    for s in segs:
        if s[0] == "Z":
            parts.append("Z")
        else:
            parts.append(s[0] + " ".join(f"{fmt(p[0])} {fmt(p[1])}" for p in s[1:]))
    return "".join(parts)


def bbox(segs):
    xs = [p[0] for s in segs for p in s[1:]]
    ys = [p[1] for s in segs for p in s[1:]]
    return (min(xs), min(ys), max(xs), max(ys))


def is_rect(d):
    return re.fullmatch(r"M" + NUM + r" " + NUM + r"H" + NUM + r"V" + NUM + r"H" + NUM + r"Z", d) is not None


def extract(svg, page_w):
    """Zwraca listę (kolor, segmenty) w układzie strony (punkty PDF)."""
    clips = {}
    for cid, body in re.findall(r'<clipPath id="(clip_\d+)">(.*?)</clipPath>', svg, re.S):
        mm = re.search(r'<path (?:transform="([^"]*)" )?d="([^"]*)"', body)
        clips[cid] = (parse_matrix(mm.group(1)), mm.group(2))
    glyphs = dict(re.findall(r'<path id="(font_[^"]+)" d="([^"]*)"', svg))
    body = svg[svg.find("</defs>"):]
    shapes, stack = [], []
    for tag in re.finditer(r"<g(?: clip-path=\"url\(#(clip_\d+)\)\")?>|</g>|<path [^>]*/>|<use [^>]*/>", body):
        s = tag.group(0)
        if s.startswith("<g"):
            stack.append(tag.group(1))
        elif s == "</g>":
            stack.pop()
        else:
            fill = re.search(r'fill="(#[0-9a-f]{6})"', s)
            if not fill:
                continue
            if s.startswith("<use"):
                gid = re.search(r'href="#([^"]+)"', s).group(1)
                m = parse_matrix(re.search(r'transform="([^"]*)"', s).group(1))
                shapes.append((fill.group(1), transform_path(glyphs[gid], m)))
                continue
            chain = [clips[c] for c in stack if c]
            shaped = [c for c in chain if not is_rect(c[1])]
            if shaped:
                if len(shaped) > 1:
                    print("UWAGA: kilka kształtów przycinania, biorę najgłębszy", file=sys.stderr)
                m, d = shaped[-1]
                shapes.append((fill.group(1), transform_path(d, m)))
            else:  # sam prostokąt: przecięcie prostokątów przycinania
                boxes = [bbox(transform_path(d, m)) for m, d in chain]
                x0 = max(b[0] for b in boxes); y0 = max(b[1] for b in boxes)
                x1 = min(b[2] for b in boxes); y1 = min(b[3] for b in boxes)
                if x1 - x0 >= page_w * 0.99:
                    continue  # tło strony
                shapes.append((fill.group(1), [("M", (x0, y0)), ("L", (x1, y0)), ("L", (x1, y1)), ("L", (x0, y1)), ("Z",)]))
    return shapes


def main():
    pdf, page, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    mono, crop = "--mono" in sys.argv, "--crop" in sys.argv
    p = pymupdf.open(pdf)[page - 1]
    w = p.rect.width
    shapes = extract(p.get_svg_image(text_as_path=True), w)
    if mono:
        k = 24.0 / w
        for c, _ in shapes:
            if c != "#ffffff":
                print(f"UWAGA: kształt w kolorze {c} pominięty", file=sys.stderr)
        scaled = [[(s[0],) + tuple((q[0] * k, q[1] * k) for q in s[1:]) for s in segs]
                  for c, segs in shapes if c == "#ffffff"]
        paths = "".join(f'<path d="{seg_str(s)}"/>' for s in scaled)
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">'
               f'<g fill="#FFFFFF">{paths}</g></svg>\n')
    else:
        boxes = [bbox(s) for _, s in shapes]
        x0 = min(b[0] for b in boxes); y0 = min(b[1] for b in boxes)
        x1 = max(b[2] for b in boxes); y1 = max(b[3] for b in boxes)
        vb = f"{fmt(x0)} {fmt(y0)} {fmt(x1 - x0)} {fmt(y1 - y0)}" if crop else f"0 0 {fmt(w)} {fmt(p.rect.height)}"
        paths = "".join(f'<path fill="{c.upper()}" d="{seg_str(s)}"/>' for c, s in shapes)
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}">{paths}</svg>\n'
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(svg)


if __name__ == "__main__":
    main()
