//! Small bridge between the egui app and the Android `MainActivity`.
//!
//! The system file picker and "open with" intents are Android UI concerns handled in Java.
//! Java hands the chosen PDF's name and bytes back through `nativeOnPdfPicked`; the app
//! drains that queue once per frame. Going the other way, the app asks `MainActivity` to
//! open the document picker through the Java VM that `AndroidApp` already gives us.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use jni::objects::{JByteArray, JObject, JString};
use jni::{jni_sig, jni_str, EnvUnowned, JavaVM};
use winit::platform::android::activity::AndroidApp;

static ANDROID_APP: OnceLock<AndroidApp> = OnceLock::new();
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
static PICKED: Mutex<VecDeque<(String, Vec<u8>)>> = Mutex::new(VecDeque::new());

/// Scan photos the camera has handed back, newest last: `(name, width, height, jpeg)`.
static SCANS: Mutex<VecDeque<(String, u32, u32, Vec<u8>)>> = Mutex::new(VecDeque::new());

/// Set by `MainActivity.takeScan` while the scan screen is open, so Rust knows whether the
/// phone can offer the camera button at all.
static SCAN_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn remember_app(app: &AndroidApp) {
    let _ = ANDROID_APP.set(app.clone());
}

static SAFE_AREA: Mutex<[f32; 4]> = Mutex::new([0.0; 4]);

/// Called from `MainActivity` (pixels: top, left, right, bottom) whenever the system
/// bars or cutout change size. Converted to egui points with the display's pixel ratio.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_paperlane_reader_MainActivity_nativeOnSafeAreaInsets<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _this: JObject<'caller>,
    top: jni::sys::jfloat,
    left: jni::sys::jfloat,
    right: jni::sys::jfloat,
    bottom: jni::sys::jfloat,
) {
    let _ = unowned_env.with_env(|env| -> Result<(), jni::errors::Error> {
        let activity = app_activity(env)?;
        let ratio = display_pixel_ratio(env, &activity)?;
        let scale = if ratio > 0.0 { 1.0 / ratio } else { 1.0 };
        if let Ok(mut area) = SAFE_AREA.lock() {
            *area = [top * scale, left * scale, right * scale, bottom * scale];
        }
        if let Some(ctx) = CONTEXT.get() {
            ctx.request_repaint();
        }
        Ok(())
    });
}

/// The current safe area in egui points (top, left, right, bottom); zeros before Java has
/// reported, which is every platform except Android.
pub fn safe_area() -> (f32, f32, f32, f32) {
    match SAFE_AREA.lock() {
        Ok(area) => (area[0], area[1], area[2], area[3]),
        Err(poisoned) => {
            let area = poisoned.into_inner();
            (area[0], area[1], area[2], area[3])
        }
    }
}

/// The live `MainActivity` object as a local reference, or `None` before Android hands
/// `remember_app` its `AndroidApp`.
fn app_activity<'env>(env: &jni::Env<'env>) -> Result<JObject<'env>, jni::errors::Error> {
    let Some(app) = ANDROID_APP.get() else {
        return Ok(JObject::null());
    };
    let raw = app.activity_as_ptr() as jni::sys::jobject;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let activity = vm.attach_current_thread(|env| {
        // SAFETY: `AndroidApp` owns this global reference for as long as the app is alive.
        unsafe { env.as_cast_raw::<JObject>(&raw) }
    })?;
    Ok(unsafe { JObject::from_raw(env, activity.as_raw()) })
}

/// The phone's display density, so pixel insets can become egui points. Zero on error,
/// which makes the caller fall back to a 1:1 mapping.
fn display_pixel_ratio<'env>(
    env: &mut jni::Env<'env>,
    activity: &JObject<'env>,
) -> Result<f32, jni::errors::Error> {
    let window = env
        .call_method(activity.as_ref(), jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])
        .and_then(|value| value.l())?;
    let metrics = env
        .call_method(
            window.as_ref(),
            jni_str!("getDefaultDisplay"),
            jni_sig!("()Landroid/view/Display;"),
            &[],
        )
        .and_then(|value| value.l())?;
    env.call_method(
        metrics.as_ref(),
        jni_str!("getMetrics"),
        jni_sig!("(Landroid/util/DisplayMetrics;)V"),
        &[],
    )?;
    // android/util/DisplayMetrics.density, read through its name so the field layout is
    // not assumed here.
    let density = env
        .get_field(metrics.as_ref(), jni_str!("density"), jni_sig!("F"))?
        .f()?;
    Ok(if density.is_finite() && density > 0.0 { density } else { 0.0 })
}

pub fn remember_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

/// Ask `MainActivity` to open the system PDF picker.
pub fn open_pdf_picker() {
    let Some(app) = ANDROID_APP.get() else {
        return;
    };
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let _ = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        let raw_activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: `AndroidApp` owns this global reference for as long as the app is alive.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity)? };
        env.call_method(
            activity.as_ref(),
            jni_str!("openPdfPicker"),
            jni_sig!("()V"),
            &[],
        )?;
        Ok(())
    });
}

/// Ask `MainActivity` to open the phone's camera so the person can scan a document.
/// Works only on Android; other platforms simply never call it.
pub fn open_camera() {
    let Some(app) = ANDROID_APP.get() else {
        return;
    };
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let _ = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        let raw_activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: `AndroidApp` owns this global reference for as long as the app is alive.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity)? };
        env.call_method(
            activity.as_ref(),
            jni_str!("openCamera"),
            jni_sig!("()V"),
            &[],
        )?;
        Ok(())
    });
}

/// Scan photos taken since the last call, newest last. Each item is
/// `(name, width, height, jpeg bytes)`.
pub fn take_scans() -> Vec<(String, u32, u32, Vec<u8>)> {
    let mut queue = match SCANS.lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.drain(..).collect()
}

/// Called from `MainActivity.nativeOnScanPhoto(String name, int width, int height, byte[] data)`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_paperlane_reader_MainActivity_nativeOnScanPhoto<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _this: JObject<'caller>,
    name: JString<'caller>,
    width: jni::sys::jint,
    height: jni::sys::jint,
    data: JByteArray<'caller>,
) {
    let _ = unowned_env.with_env(|env| -> Result<(), jni::errors::Error> {
        let name = name
            .try_to_string(env)
            .ok()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Scan.pdf".to_owned());
        let bytes = env.convert_byte_array(&data)?;
        if !bytes.is_empty() {
            let width = if width > 0 { width as u32 } else { 1 };
            let height = if height > 0 { height as u32 } else { 1 };
            match SCANS.lock() {
                Ok(mut queue) => queue.push_back((name, width, height, bytes)),
                Err(poisoned) => poisoned.into_inner().push_back((name, width, height, bytes)),
            }
            if let Some(ctx) = CONTEXT.get() {
                ctx.request_repaint();
            }
        }
        Ok(())
    });
}

/// Called from `CameraScanActivity.analyseFrame`: runs the paper detector on one preview
/// frame and returns ten numbers — a found flag, the four corners in the frame's pixels,
/// and the confidence. Java packs them into its DetectionResult.
///
/// The bridge's `EnvUnowned::with_env` returns an `EnvOutcome` this crate cannot name,
/// so the numbers are computed first (no env needed) and the array is built in a single
/// `with_env` whose closure returns the object directly.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_paperlane_reader_CameraScanActivity_nativeDetectFrame<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _this: JObject<'caller>,
    data: JByteArray<'caller>,
    width: jni::sys::jint,
    height: jni::sys::jint,
) -> jni::objects::JObject<'caller> {
    let _ = (width, height);
    // Convert the JPEG and run the detector inside one `with_env`, stashing the numbers.
    let _ = unowned_env.with_env(|env| -> Result<(), jni::errors::Error> {
        let bytes = env.convert_byte_array(&data)?;
        let mut numbers = [0.0f32; 10];
        if let Some(detection) = crate::scanfix::detect_document(&bytes) {
            numbers[0] = 1.0;
            numbers[1] = detection.quad.top_left.x;
            numbers[2] = detection.quad.top_left.y;
            numbers[3] = detection.quad.top_right.x;
            numbers[4] = detection.quad.top_right.y;
            numbers[5] = detection.quad.bottom_right.x;
            numbers[6] = detection.quad.bottom_right.y;
            numbers[7] = detection.quad.bottom_left.x;
            numbers[8] = detection.quad.bottom_left.y;
            numbers[9] = detection.confidence;
        }
        if let Ok(mut slot) = DETECT_NUMBERS.lock() {
            *slot = numbers;
        }
        Ok(())
    });
    // Build and return the float[10]. The bridge hands the closure's Result back as an
    // `EnvOutcome`, which resolves to the value with the crate's "throw and default"
    // policy — the same pattern its own examples use for object-returning native methods.
    unowned_env
        .with_env(|env| -> Result<jni::objects::JObject<'caller>, jni::errors::Error> {
            let numbers = DETECT_NUMBERS.lock().map(|slot| *slot).unwrap_or([0.0f32; 10]);
            let array = env.new_float_array(10)?;
            array.set_region(env, 0, &numbers)?;
            Ok(array.into())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

static DETECT_NUMBERS: Mutex<[f32; 10]> = Mutex::new([0.0f32; 10]);

/// Ask `MainActivity` to open an https link (the GitHub release page) in the phone's browser.
pub fn open_url(url: &str) {
    let Some(app) = ANDROID_APP.get() else {
        return;
    };
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let _ = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        let raw_activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: `AndroidApp` owns this global reference for as long as the app is alive.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity)? };
        let url = env.new_string(url)?;
        env.call_method(
            activity.as_ref(),
            jni_str!("openReleasePage"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[(&url).into()],
        )?;
        Ok(())
    });
}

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
        // new URL(url).openConnection() as HttpURLConnection.
        let url_class = env.find_class(jni_str!("java/net/URL"))?;
        let url_object = env.new_object(
            url_class,
            jni_sig!("(Ljava/lang/String;)V"),
            &[(&url_string).into()],
        )?;
        let connection = env
            .call_method(
                url_object.as_ref(),
                jni_str!("openConnection"),
                jni_sig!("()Ljava/net/URLConnection;"),
                &[],
            )
            .and_then(|value| value.l())?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setConnectTimeout"),
            jni_sig!("(I)V"),
            &[jni::objects::JValue::Int(timeout_secs as i32).into()],
        )?;
        env.call_method(
            connection.as_ref(),
            jni_str!("setReadTimeout"),
            jni_sig!("(I)V"),
            &[jni::objects::JValue::Int(timeout_secs as i32).into()],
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
        let buffer_class = env.find_class(jni_str!("[B"))?;
        let buffer = env.new_object(
            buffer_class,
            jni_sig!("(I)V"),
            &[jni::objects::JValue::Int(8192).into()],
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
/// Files chosen in the system picker since the last call, newest last.
pub fn take_picked_files() -> Vec<(String, Vec<u8>)> {
    let mut queue = match PICKED.lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.drain(..).collect()
}
/// Asks Android's own resolver (through Java's `InetAddress.getAllByName`) for `host` and
/// returns its first address as text. Phones whose system C resolver cannot see a name —
/// common on Wi-Fi networks with flaky DNS, where the browser still works — get a second
/// chance this way. `None` when Java has not resolved it or no activity is attached yet.
pub fn resolve_host(host: &str) -> Option<String> {
    let app = ANDROID_APP.get()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> Result<Option<String>, jni::errors::Error> {
        let name = env.new_string(host)?;
        let addresses = env.call_static_method(
            jni_str!("java/net/InetAddress"),
            jni_str!("getAllByName"),
            jni_sig!("([Ljava/lang/String;)[Ljava/net/InetAddress;"),
            &[(&name).into()],
        );
        let Ok(addresses) = addresses else {
            return Ok(None);
        };
        let array = addresses.l()?;
        if array.is_null() {
            return Ok(None);
        }
        let array = unsafe { jni::objects::JObjectArray::<jni::objects::JObject<'_>>::from_raw(env, array.as_raw()) };
        let length = array.len(env)?;
        if length <= 0 {
            return Ok(None);
        }
        let element = array.get_element(env, 0)?;
        let text = env.call_method(
            element.as_ref(),
            jni_str!("getHostAddress"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?;
        let text = text.l()?;
        if text.is_null() {
            return Ok(None);
        }
        let text = unsafe { jni::objects::JString::from_raw(env, text.as_raw()) };
        let value = text.try_to_string(env)?;
        Ok(Some(value))
    });
    result.ok().flatten()
}

/// Called from `MainActivity.nativeOnPdfPicked(String name, byte[] data)` on the UI thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_paperlane_reader_MainActivity_nativeOnPdfPicked<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _this: JObject<'caller>,
    name: JString<'caller>,
    data: JByteArray<'caller>,
) {
    let _ = unowned_env.with_env(|env| -> Result<(), jni::errors::Error> {
        let name = name
            .try_to_string(env)
            .ok()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Document.pdf".to_owned());
        let bytes = env.convert_byte_array(&data)?;
        if !bytes.is_empty() {
            match PICKED.lock() {
                Ok(mut queue) => queue.push_back((name, bytes)),
                Err(poisoned) => poisoned.into_inner().push_back((name, bytes)),
            }
            if let Some(ctx) = CONTEXT.get() {
                ctx.request_repaint();
            }
        }
        Ok(())
    });
}
