use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

#[no_mangle]
pub extern "system" fn Java_com_rustydoc_Core_nativeAnalyze(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let path: String = env.get_string(&path).map(|s| s.into()).unwrap_or_default();
    let out = crate::analyze::analyze(&path).to_string();
    env.new_string(out)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn extract_archive(archive: &str, entry: &str, out_dir: &str) -> Result<String, String> {
    let lower = archive.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        crate::office::extract_entry(archive, entry, out_dir)
    } else if lower.ends_with(".tar") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        crate::office::extract_tar_entry(archive, entry, out_dir)
    } else if lower.ends_with(".7z") {
        crate::office::extract_7z_entry(archive, entry, out_dir)
    } else {
        Err("Unsupported archive type".into())
    }
}

#[no_mangle]
pub extern "system" fn Java_com_rustydoc_Core_nativeZipExtract(
    mut env: JNIEnv,
    _class: JClass,
    zip: JString,
    entry: JString,
    out_dir: JString,
) -> jstring {
    let zip: String = env.get_string(&zip).map(|s| s.into()).unwrap_or_default();
    let entry: String = env.get_string(&entry).map(|s| s.into()).unwrap_or_default();
    let out_dir: String = env.get_string(&out_dir).map(|s| s.into()).unwrap_or_default();
    let out = extract_archive(&zip, &entry, &out_dir).unwrap_or_default();
    env.new_string(out)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_rustydoc_Core_nativeArchiveExtract(
    mut env: JNIEnv,
    _class: JClass,
    archive: JString,
    entry: JString,
    out_dir: JString,
) -> jstring {
    let archive: String = env.get_string(&archive).map(|s| s.into()).unwrap_or_default();
    let entry: String = env.get_string(&entry).map(|s| s.into()).unwrap_or_default();
    let out_dir: String = env.get_string(&out_dir).map(|s| s.into()).unwrap_or_default();
    let out = extract_archive(&archive, &entry, &out_dir).unwrap_or_default();
    env.new_string(out)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_rustydoc_Core_nativePdfText(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let path: String = env.get_string(&path).map(|s| s.into()).unwrap_or_default();
    let pages = crate::pdftext::extract_pages(&path);
    let out = serde_json::to_string(&pages).unwrap_or_else(|_| "[]".into());
    env.new_string(out)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
