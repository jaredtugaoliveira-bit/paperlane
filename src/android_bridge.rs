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

pub fn remember_app(app: &AndroidApp) {
    let _ = ANDROID_APP.set(app.clone());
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

/// Files chosen in the system picker since the last call, newest last.
pub fn take_picked_files() -> Vec<(String, Vec<u8>)> {
    let mut queue = match PICKED.lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.drain(..).collect()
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
