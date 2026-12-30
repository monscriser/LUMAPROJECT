# Desenha assets/icon.png (110) e icon_large.png (256) com a marca do topo do app. uso: python tools/icone.py
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter

raiz = Path(__file__).resolve().parent.parent
L = 2048

def curva(a, b, c, n=60):
    return [tuple((1-t)**2*p + 2*t*(1-t)*q + t*t*r for p, q, r in zip(a, b, c)) for t in (i/n for i in range(n + 1))]

def icone():
    # Fundo liso: o atalho do MonsLuma pinta a volta com a mesma cor e o quadrado some.
    im = Image.new('RGB', (L, L), '#0b0f18')
    # A marca: mesma forma do logotipo (caixa 46x46), com o triângulo branco dentro.
    k, x0, y0 = 31, L/2 - 25.2*31, 20
    p = lambda pts: [(x0 + x*k, y0 + y*k) for x, y in pts]
    forma = p(curva((7, 7), (7, 2), (13, 5)) + curva((39, 19), (45, 23), (39, 27)) + curva((13, 41), (7, 44), (7, 39)))
    masc = Image.new('L', (L, L)); ImageDraw.Draw(masc).polygon(forma, fill=255)
    luz = Image.new('RGB', (L, L), '#ff3866')
    im.paste(luz, (0, 0), masc.filter(ImageFilter.GaussianBlur(90)).point(lambda v: v * 26 // 100))
    cor = Image.new('RGB', (1, L))
    for y in range(L):
        t = min(max((y - y0) / (46*k), 0), 1)
        cor.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip((0xff, 0x55, 0x7c), (0xf0, 0x1f, 0x52))))
    im.paste(cor.resize((L, L)), (0, 0), masc)
    d = ImageDraw.Draw(im)
    d.polygon(p([(14, 14), (30, 23), (14, 32)]), fill='white')
    # O nome, com as letras juntas como no topo do app.
    f = ImageFont.truetype(str(raiz / 'assets/fonts/inter-b.ttf'), 470)
    junta = 10
    larg = sum(f.getlength(c) + junta for c in 'LGIPTV') - junta
    x = (L - larg) / 2
    for i, c in enumerate('LGIPTV'):
        d.text((x, 1915), c, font=f, fill='white' if i < 2 else '#ff3866', anchor='ls', stroke_width=10, stroke_fill='white' if i < 2 else '#ff3866')
        x += f.getlength(c) + junta
    return im

im = icone()
for nome, t in (('icon.png', 110), ('icon_large.png', 256)):
    im.resize((t, t), Image.LANCZOS).save(raiz / 'assets' / nome, optimize=True)
