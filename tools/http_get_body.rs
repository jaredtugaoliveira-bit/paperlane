/// Asks Java's `HttpURLConnection` for `url` and returns its body as text, or `None` when
/// Java has nothing to say (no activity attached, a non-200 answer, or a failure). Phones
/// whose network silently drops ureq's own sockets still answer here, because this is the
/// same networking stack the browser uses. `timeout_secs` bounds the whole exchange.
pub fn http_get(url: &str, user_agent: &str, timeout_secs: u32) -> Option<String> {
    let app = ANDROID_APP.get()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> Result<Option<String>, jni::errors::Error> {
        let url_string = env.new_string(url)?;
        let agent_string = env.new_string(user_agent)?;
        let agent_key = env.new_string("User-Agent")?;
        let accept_key = env.new_string("Accept")?;
        let accept_value = env.new_string("application/vnd.github+json")?;
        let millis = jni::objects::JValue::Long((timeout_secs as i64) * 1000);

        // new URL(url).openConnection() as HttpURLConnection.
        let url_object = env.new_object(
            env.find_class(jni_str!("java/net/URL"))?,
            jni_sig!("(Ljava/lang/String;)V"),
            &[(&url_string).into()],
        )?;
        let connection = env
            .call_method(
                url_object.as_ref(),
                jni_str!("openConnection"),
                jni_sig!("()Ljava/net/URLConne… (truncated)
            .and_then(|value| value.l())?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setConnectTimeout"),
            jni_sig!("(I)V"),
            &[(&jni::objects::JValue::Int(timeout_secs as i32)).into()],
        )?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setReadTimeout"),
            jni_sig!("(I)V"),
            &[(&jni::objects::JValue::Int(timeout_secs as i32)).into()],
        )?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setRequestProperty"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[(&agent_key).into(), (&agent_string).into()],
        )?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setRequestProperty"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[(&accept_key).into(), (&accept_value).into()],
        )?;
        let status = env.call_method(
            connection.as_ref(),
            jni_str!("getResponseCode"),
            jni_sig!("()I"),
            &[],
        )?;
        if status.i()? != 200 {
            return Ok(None);
        }
        let stream = env
            .call_method(
                connection.as_ref(),
                jni_str!("getInputStream"),
                jni_sig!("()Ljava/io/InputStream;"),
                &[],
            )
            .and_then(|value| value.l())?;

        // Read the stream in chunks through Java's own read(byte[]) method.
        let buffer = env.new_object(
            env.find_class(jni_str!("[B"))?,
            jni_sig!("(I)V"),
            &[(&jni::objects::JValue::Int(8192)).into()],
        )?;
        let buffer_array =
            unsafe { jni::objects::JByteArray::from_raw(env, buffer.as_raw()) };
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let read = env.call_method(
                stream.as_ref(),
                jni_str!("read"),
                jni_sig!("([B)I"),
                &[(&buffer).into()],
            )?;
            let read = read.i()?;
            if read <= 0 {
                break;
            }
            let chunk = env.convert_byte_array(&buffer_array)?;
            bytes.extend(chunk.iter().take(read as usize));
        }
        if bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    });
    result.ok().flatten()
}