import io
p = "src/android_bridge.rs"
s = io.open(p, encoding="utf-8").read()
old = """        let element = array.get_element(env, 0)?;
        let element = match element {
        let text = env.call_method(
"""
new = """        let element = array.get_element(env, 0)?;
        let text = env.call_method(
"""
if old not in s:
    raise SystemExit("pattern not found")
s = s.replace(old, new, 1)
io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")