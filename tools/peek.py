import io
s = io.open("README.md", encoding="utf-8").read()
i = s.find("The installer was rebuilt")
print(repr(s[i : i + 560]))