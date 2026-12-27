use std::sync::{OnceLock, RwLock};

use android_activity::AndroidApp;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::JavaVM;

const BRIDGE_CLASS: &str = "com.h2o.launcher.Bridge";

static ANDROID_APP: OnceLock<RwLock<Option<AndroidApp>>> = OnceLock::new();
static BRIDGE_CLASS_REF: OnceLock<GlobalRef> = OnceLock::new();

fn app_store() -> &'static RwLock<Option<AndroidApp>> {
    ANDROID_APP.get_or_init(|| RwLock::new(None))
}

pub fn init(app: &AndroidApp) {
    if let Ok(mut guard) = app_store().write() {
        *guard = Some(app.clone());
    }
}

fn with_activity<R>(
    f: impl for<'a> FnOnce(&mut jni::JNIEnv<'a>, &JObject<'a>) -> jni::errors::Result<R>,
) -> Result<R, String> {
    with_activity_capacity(64, f)
}

fn with_activity_capacity<R>(
    capacity: i32,
    f: impl for<'a> FnOnce(&mut jni::JNIEnv<'a>, &JObject<'a>) -> jni::errors::Result<R>,
) -> Result<R, String> {
    let app = {
        let guard = app_store()
            .read()
            .map_err(|_| "android bridge lock poisoned".to_string())?;
        guard
            .as_ref()
            .ok_or_else(|| "android bridge not initialized".to_string())?
            .clone()
    };

    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) }
        .map_err(|error| error.to_string())?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| error.to_string())?;
    let activity_ptr = app.activity_as_ptr();

    let result = env.with_local_frame(capacity.max(16), |env| {
        let activity = unsafe { JObject::from_raw(activity_ptr as jni::sys::jobject) };
        f(env, &activity)
    });

    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            let detail = take_exception(&mut env);
            if let Some(detail) = &detail {
                log::warn!("JNI exception: {detail}");
            }
            Err(match detail {
                Some(detail) => format!("{error}: {detail}"),
                None => error.to_string(),
            })
        }
    }
}

fn take_exception(env: &mut jni::JNIEnv) -> Option<String> {
    if !env.exception_check().unwrap_or(false) {
        return None;
    }

    let throwable = env.exception_occurred().ok()?;
    let _ = env.exception_clear();

    let detail = (|| -> jni::errors::Result<String> {
        let value = env.call_method(&throwable, "toString", "()Ljava/lang/String;", &[])?;
        let object = value.l()?;
        let text = JString::from(object);
        let detail: String = env.get_string(&text)?.into();
        Ok(detail)
    })();

    detail.ok()
}

fn bridge_class<'local>(
    env: &mut jni::JNIEnv<'local>,
    activity: &JObject<'local>,
) -> jni::errors::Result<JClass<'local>> {
    if let Some(global) = BRIDGE_CLASS_REF.get() {
        let object = unsafe { JObject::from_raw(global.as_obj().as_raw()) };
        return Ok(JClass::from(object));
    }

    let name = JObject::from(env.new_string(BRIDGE_CLASS)?);

    // ContextWrapper.getClassLoader() returns the app class loader.
    // Calling getClassLoader() on activity.getClass() would return the boot loader.
    let loader = env
        .call_method(
            activity,
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        )?
        .l()?;

    let mut loaded = env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&name)],
    );

    if loaded.is_err() {
        let _ = env.exception_clear();
        let system_loader = env
            .call_static_method(
                "java/lang/ClassLoader",
                "getSystemClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )?
            .l()?;
        loaded = env.call_method(
            &system_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        );
    }

    let class_obj = loaded?.l()?;

    if let Ok(global) = env.new_global_ref(&class_obj) {
        let _ = BRIDGE_CLASS_REF.set(global);
    } else {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        log::warn!("Bridge global ref non creata");
    }

    Ok(JClass::from(class_obj))
}

fn string_result(
    env: &mut jni::JNIEnv,
    value: jni::objects::JValueOwned,
) -> jni::errors::Result<String> {
    let object = value.l()?;
    let jstring = JString::from(object);
    let text: String = env.get_string(&jstring)?.into();
    Ok(text)
}

pub fn apps_json() -> Result<String, String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "loadApps",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        string_result(env, value)
    });
    if let Err(error) = &result {
        log::warn!("apps_json failed: {error}");
    }
    result
}

pub fn icons_png(apps: &[(String, String)]) -> Vec<Option<Vec<u8>>> {
    if apps.is_empty() {
        return Vec::new();
    }

    let capacity = ((apps.len() * 8) as i32 + 64).min(20_000);
    with_activity_capacity(capacity, |env, activity| {
        let class = bridge_class(env, activity)?;
        let mut result = Vec::with_capacity(apps.len());

        for (package, activity_name) in apps {
            let package_obj = JObject::from(env.new_string(package)?);
            let activity_obj = JObject::from(env.new_string(activity_name)?);
            let value = env.call_static_method(
                &class,
                "iconPng",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)[B",
                &[
                    JValue::Object(activity),
                    JValue::Object(&package_obj),
                    JValue::Object(&activity_obj),
                ],
            )?;
            let object = value.l()?;
            if object.is_null() {
                result.push(None);
                continue;
            }

            let array = JByteArray::from(object);
            let length = env.get_array_length(&array)? as usize;
            let mut buffer = vec![0i8; length];
            env.get_byte_array_region(&array, 0, &mut buffer)?;
            result.push(Some(buffer.into_iter().map(|byte| byte as u8).collect()));
        }

        Ok(result)
    })
    .unwrap_or_else(|_| vec![None; apps.len()])
}

pub fn wallpaper_png() -> Option<Vec<u8>> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "wallpaperPng",
            "(Landroid/content/Context;)[B",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }

        let array = JByteArray::from(object);
        let length = env.get_array_length(&array)? as usize;
        let mut buffer = vec![0i8; length];
        env.get_byte_array_region(&array, 0, &mut buffer)?;
        Ok(Some(buffer.into_iter().map(|byte| byte as u8).collect()))
    })
    .ok()
    .flatten()
}

pub fn launch(package: &str, activity_name: &str) -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let package_obj = JObject::from(env.new_string(package)?);
        let activity_obj = JObject::from(env.new_string(activity_name)?);
        let value = env.call_static_method(
            &class,
            "launch",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Z",
            &[
                JValue::Object(activity),
                JValue::Object(&package_obj),
                JValue::Object(&activity_obj),
            ],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn time_string() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "timeString",
            "()Ljava/lang/String;",
            &[],
        )?;
        string_result(env, value)
    });
    if let Err(error) = &result {
        log::warn!("time_string failed: {error}");
    }
    result.ok()
}

pub fn files_dir() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "filesDir",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        string_result(env, value)
    });
    if let Err(error) = &result {
        log::warn!("files_dir failed: {error}");
    }
    result.ok()
}

pub fn external_files_dir() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "externalFilesDir",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(object);
        let dir: String = env.get_string(&text)?.into();
        Ok(dir)
    });
    if let Err(error) = &result {
        log::warn!("external_files_dir failed: {error}");
    }
    result.ok().filter(|value| !value.is_empty())
}

pub fn insets() -> Option<String> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "insets",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        string_result(env, value)
    })
    .ok()
}

pub fn keyboard_inset() -> Option<i32> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "keyboardInset",
            "(Landroid/content/Context;)I",
            &[JValue::Object(activity)],
        )?;
        Ok(value.i()?)
    })
    .ok()
}

pub fn pick_background() {
    let _ = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "pickBackground",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
}

pub fn has_all_files_access() -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "hasAllFilesAccess",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(activity)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn request_all_files_access() {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "requestAllFilesAccess",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
    if let Err(error) = &result {
        log::warn!("request_all_files_access failed: {error}");
    }
}

pub fn storage_root() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "storageRoot",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = JString::from(object);
        let root: String = env.get_string(&text)?.into();
        Ok(Some(root))
    });
    if let Err(error) = &result {
        log::warn!("storage_root failed: {error}");
    }
    result.ok().flatten()
}

pub fn pick_search_folder() {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "pickSearchFolder",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
    if let Err(error) = &result {
        log::warn!("pick_search_folder failed: {error}");
    }
}

pub fn open_file_folder(path: &str) -> bool {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let path_obj = JObject::from(env.new_string(path)?);
        let value = env.call_static_method(
            &class,
            "openFileFolder",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(activity), JValue::Object(&path_obj)],
        )?;
        Ok(value.z()?)
    });
    if let Err(error) = &result {
        log::warn!("open_file_folder failed: {error}");
    }
    result.unwrap_or(false)
}

pub fn take_picked_search_folder() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "takePickedSearchFolder",
            "()Ljava/lang/String;",
            &[],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = JString::from(object);
        let path: String = env.get_string(&text)?.into();
        Ok(Some(path))
    });
    if let Err(error) = &result {
        log::warn!("take_picked_search_folder failed: {error}");
    }
    result.ok().flatten()
}

pub fn apply_builtin_background(name: &str) -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let name_obj = JObject::from(env.new_string(name)?);
        let value = env.call_static_method(
            &class,
            "applyBuiltinBackground",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(activity), JValue::Object(&name_obj)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn resource_snapshot() -> Option<String> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "resourceSnapshot",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        string_result(env, value)
    })
    .ok()
}

pub fn set_microphone_mute(mute: bool) -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "setMicrophoneMute",
            "(Landroid/content/Context;Z)Z",
            &[JValue::Object(activity), JValue::Bool(mute as u8)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn set_camera_disabled(disabled: bool) -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "setCameraDisabled",
            "(Landroid/content/Context;Z)Z",
            &[JValue::Object(activity), JValue::Bool(disabled as u8)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn request_camera_admin() {
    let _ = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "requestCameraAdmin",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
}

pub fn open_usage_access() {
    let _ = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "openUsageAccess",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
}

pub fn open_camera_privacy() {
    let _ = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "openCameraPrivacy",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity)],
        )?;
        Ok(())
    });
}

pub fn custom_background() -> Option<Vec<u8>> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "customBackground",
            "(Landroid/content/Context;)[B",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let array = JByteArray::from(object);
        let length = env.get_array_length(&array)? as usize;
        let mut buffer = vec![0i8; length];
        env.get_byte_array_region(&array, 0, &mut buffer)?;
        Ok(Some(buffer.into_iter().map(|byte| byte as u8).collect()))
    })
    .ok()
    .flatten()
}

pub fn background_stamp() -> Option<u64> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "backgroundStamp",
            "(Landroid/content/Context;)J",
            &[JValue::Object(activity)],
        )?;
        Ok(value.j()? as u64)
    })
    .ok()
}

pub fn home_request_count() -> Option<u64> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(&class, "homeRequestCount", "()J", &[])?;
        Ok(value.j()? as u64)
    })
    .ok()
}

pub fn start_audio_recording() -> Option<String> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "startAudioRecording",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = JString::from(object);
        let name: String = env.get_string(&text)?.into();
        Ok(Some(name))
    })
    .ok()
    .flatten()
}

pub fn stop_audio_recording() -> Option<String> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "stopAudioRecording",
            "()Ljava/lang/String;",
            &[],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = JString::from(object);
        let name: String = env.get_string(&text)?.into();
        Ok(Some(name))
    })
    .ok()
    .flatten()
}

pub fn list_audio_notes() -> Option<String> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "listAudioNotes",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        string_result(env, value)
    })
    .ok()
}

pub fn toggle_audio_note(name: &str) -> Option<i32> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let name_obj = JObject::from(env.new_string(name)?);
        let value = env.call_static_method(
            &class,
            "toggleAudioNote",
            "(Landroid/content/Context;Ljava/lang/String;)I",
            &[JValue::Object(activity), JValue::Object(&name_obj)],
        )?;
        Ok(value.i()?)
    })
    .ok()
}

pub fn audio_playback_state(name: &str) -> Option<i32> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let name_obj = JObject::from(env.new_string(name)?);
        let value = env.call_static_method(
            &class,
            "audioPlaybackState",
            "(Ljava/lang/String;)I",
            &[JValue::Object(&name_obj)],
        )?;
        Ok(value.i()?)
    })
    .ok()
}

pub fn is_audio_recording() -> Option<bool> {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(&class, "isAudioRecording", "()Z", &[])?;
        Ok(value.z()?)
    })
    .ok()
}

pub fn download_embedding_model() -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "downloadEmbeddingModel",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(activity)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}

pub fn start_dictation_pcm() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "startDictationPcm",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(object);
        let name: String = env.get_string(&text)?.into();
        Ok(name)
    });
    if let Err(error) = &result {
        log::warn!("start_dictation_pcm failed: {error}");
    }
    result.ok().filter(|value| !value.is_empty())
}

pub fn stop_dictation_pcm() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "stopDictationPcm",
            "()Ljava/lang/String;",
            &[],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(object);
        let name: String = env.get_string(&text)?.into();
        Ok(name)
    });
    if let Err(error) = &result {
        log::warn!("stop_dictation_pcm failed: {error}");
    }
    result.ok().filter(|value| !value.is_empty())
}

pub fn set_system_bars_light(light: bool) {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        env.call_static_method(
            &class,
            "setSystemBarsLight",
            "(Landroid/content/Context;Z)V",
            &[JValue::Object(activity), JValue::Bool(light as u8)],
        )?;
        Ok(())
    });
    if let Err(error) = &result {
        log::warn!("set_system_bars_light failed: {error}");
    }
}

pub fn analyze_image(path: &str) -> Option<String> {
    let result = with_activity_capacity(128, |env, activity| {
        let class = bridge_class(env, activity)?;
        let path_obj = JObject::from(env.new_string(path)?);
        let value = env.call_static_method(
            &class,
            "analyzeImage",
            "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(activity), JValue::Object(&path_obj)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = JString::from(object);
        let analysis: String = env.get_string(&text)?.into();
        Ok(Some(analysis))
    });
    if let Err(error) = &result {
        log::warn!("analyze_image failed: {error}");
    }
    result.ok().flatten()
}

pub fn ensure_whisper_model() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "ensureWhisperModel",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(object);
        let path: String = env.get_string(&text)?.into();
        Ok(path)
    });
    if let Err(error) = &result {
        log::warn!("ensure_whisper_model failed: {error}");
    }
    result.ok().filter(|value| !value.is_empty())
}

pub fn audio_note_pcm(name: &str) -> Option<Vec<u8>> {
    let result = with_activity_capacity(256, |env, activity| {
        let class = bridge_class(env, activity)?;
        let name_obj = JObject::from(env.new_string(name)?);
        let value = env.call_static_method(
            &class,
            "audioNotePcm",
            "(Landroid/content/Context;Ljava/lang/String;)[B",
            &[JValue::Object(activity), JValue::Object(&name_obj)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let array = JByteArray::from(object);
        let length = env.get_array_length(&array)? as usize;
        let mut buffer = vec![0i8; length];
        env.get_byte_array_region(&array, 0, &mut buffer)?;
        Ok(Some(buffer.into_iter().map(|byte| byte as u8).collect()))
    });
    if let Err(error) = &result {
        log::warn!("audio_note_pcm failed: {error}");
    }
    result.ok().flatten()
}

pub fn ensure_tinyasr_dir() -> Option<String> {
    let result = with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let value = env.call_static_method(
            &class,
            "ensureTinyAsr",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(activity)],
        )?;
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(object);
        let dir: String = env.get_string(&text)?.into();
        Ok(dir)
    });
    if let Err(error) = &result {
        log::warn!("ensure_tinyasr_dir failed: {error}");
    }
    result.ok().filter(|value| !value.is_empty())
}

pub fn delete_audio_note(name: &str) -> bool {
    with_activity(|env, activity| {
        let class = bridge_class(env, activity)?;
        let name_obj = JObject::from(env.new_string(name)?);
        let value = env.call_static_method(
            &class,
            "deleteAudioNote",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(activity), JValue::Object(&name_obj)],
        )?;
        Ok(value.z()?)
    })
    .unwrap_or(false)
}
