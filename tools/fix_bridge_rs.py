import io
p = "src/android_bridge.rs"
s = io.open(p, encoding="utf-8").read()

# jni 0.22 borrows Env mutably for each call: hoist the class lookups into locals.
s = s.replace(
    """        let millis = jni::objects::JValue::Long((timeout_secs as i64) * 1000);

        // new URL(url).openConnection() as HttpURLConnection.
        let url_object = env.new_object(
            env.find_class(jni_str!("java/net/URL"))?,
            jni_sig!("(Ljava/lang/String;)V"),
            &[(&url_string).into()],
        )?;
""",
    """        // new URL(url).openConnection() as HttpURLConnection.
        let url_class = env.find_class(jni_str!("java/net/URL"))?;
        let url_object = env.new_object(
            url_class,
            jni_sig!("(Ljava/lang/String;)V"),
            &[(&url_string).into()],
        )?;
""",
    1,
)

s = s.replace(
    """        let buffer = env.new_object(
            env.find_class(jni_str!("[B"))?,
            jni_sig!("(I)V"),
            &[jni::objects::JValue::Int(8192).into()],
        )?;
""",
    """        let buffer_class = env.find_class(jni_str!("[B"))?;
        let buffer = env.new_object(
            buffer_class,
            jni_sig!("(I)V"),
            &[jni::objects::JValue::Int(8192).into()],
        )?;
""",
    1,
)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")