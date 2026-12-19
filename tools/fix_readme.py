import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = "Paperlane is currently **v0.3.1**."
new = "Paperlane is currently **v0.3.2**."
if old not in s:
    raise SystemExit("version line not found")
s = s.replace(old, new, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")