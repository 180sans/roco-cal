use crate::{app_data_dir, log_recognition_timing, run_native_data, run_native_inference};
use roco_desktop_native::{base64_encode, decode_base64};
use serde_json::Value;
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

#[cfg(windows)]
fn calibration_image_mime(path: &std::path::Path) -> Result<&'static str, String> {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => Ok("image/png"),
        Some("jpg" | "jpeg") => Ok("image/jpeg"),
        Some("bmp") => Ok("image/bmp"),
        Some("gif") => Ok("image/gif"),
        Some("webp") => Ok("image/webp"),
        _ => Err("请选择 PNG、JPG、BMP、GIF 或 WebP 图片".to_string()),
    }
}

#[cfg(windows)]
struct ComApartment;
#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn pick_calibration_image(owner: usize) -> Result<Option<std::path::PathBuf>, String> {
    pick_calibration_image_inner(owner).map_err(|error| format!("无法打开图片选择窗口：{error}"))
}

#[cfg(windows)]
fn pick_calibration_image_inner(owner: usize) -> windows::core::Result<Option<std::path::PathBuf>> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
        FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
    };

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = ComApartment;
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)? };
    unsafe {
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FILEMUSTEXIST
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_FORCEFILESYSTEM,
        )?;
        dialog.SetTitle(w!("选择校对图片"))?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("图片文件 (*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp)"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp"),
        }])?;
    }

    let shown = unsafe { dialog.Show(Some(HWND(owner as *mut c_void))) };
    if let Err(error) = shown {
        if error.code().0 == 0x800704C7u32 as i32 {
            return Ok(None);
        }
        return Err(error);
    }
    let result = unsafe { dialog.GetResult()? };
    let raw_path = unsafe { result.GetDisplayName(SIGDN_FILESYSPATH)? };
    let length = unsafe { raw_path.len() };
    let path = unsafe { OsString::from_wide(std::slice::from_raw_parts(raw_path.0, length)) };
    unsafe { CoTaskMemFree(Some(raw_path.0.cast())) };
    Ok(Some(PathBuf::from(path)))
}

#[tauri::command]
pub(crate) async fn select_calibration_image(window: tauri::WebviewWindow) -> Result<Option<Value>, String> {
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|error| error.to_string())?.0 as usize;
        return tauri::async_runtime::spawn_blocking(move || {
            let Some(path) = pick_calibration_image(owner)? else { return Ok(None); };
            let mime = calibration_image_mime(&path)?;
            let bytes = std::fs::read(&path).map_err(|error| format!("读取图片失败：{error}"))?;
            let file_name = path.file_name().and_then(|name| name.to_str()).unwrap_or("图片");
            Ok(Some(serde_json::json!({
                "dataUrl": format!("data:{mime};base64,{}", base64_encode(&bytes)),
                "fileName": file_name,
            })))
        }).await.map_err(|error| format!("选择图片失败：{error}"))?;
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err("图片校对仅支持 Windows".to_string())
    }
}

#[tauri::command]
pub(crate) async fn open_config_directory(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let directory = app_data_dir(&app);
        std::fs::create_dir_all(&directory).map_err(|error| format!("Cannot create configuration directory: {error}"))?;
        app.opener().open_path(directory.to_string_lossy().into_owned(), None::<String>)
            .map_err(|error| format!("Cannot open configuration directory: {error}"))
    }).await.map_err(|error| format!("Opening configuration directory failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn external_icons(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = roco_desktop_native::external_icons::prepare_external_icons(&app_data_dir(&app))?;
        app.asset_protocol_scope().allow_directory(&root, true).map_err(|error| error.to_string())?;
        let data_root = crate::resource_root(&app)?.join("data");
        let expected = roco_desktop_native::external_icons::external_icon_expectations(&data_root)?;
        Ok(serde_json::json!({
            "directory": root,
            "groups": roco_desktop_native::external_icons::external_icon_files(&root)?,
            "expected": expected,
        }))
    }).await.map_err(|error| format!("Loading external icons failed: {error}"))?
}

#[tauri::command]
pub(crate) fn record_recognition_timing(app: tauri::AppHandle, message: String) {
    log_recognition_timing(&app, &format!("frontend {message}"));
}

#[tauri::command]
pub(crate) async fn database_summary(app: tauri::AppHandle) -> Result<Value, String> {
    run_native_data(app, "summary", serde_json::json!({})).await
}

#[tauri::command]
pub(crate) async fn search_pets(app: tauri::AppHandle, query: String) -> Result<Value, String> {
    run_native_data(app, "list-pets", serde_json::json!({ "query": query })).await
}

#[tauri::command]
pub(crate) async fn list_presets(app: tauri::AppHandle) -> Result<Value, String> {
    run_native_data(app, "presets", serde_json::json!({})).await
}

#[tauri::command]
pub(crate) async fn app_state(app: tauri::AppHandle) -> Result<Value, String> {
    run_native_data(app, "app-state", serde_json::json!({})).await
}

#[tauri::command]
pub(crate) async fn list_pets(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "list-pets", payload).await
}

#[tauri::command]
pub(crate) async fn list_skills(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "list-skills", payload).await
}

#[tauri::command]
pub(crate) async fn list_buff_skills(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "list-buff-skills", payload).await
}

#[tauri::command]
pub(crate) async fn list_traits(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "list-traits", payload).await
}

#[tauri::command]
pub(crate) async fn list_burst_effects(app: tauri::AppHandle) -> Result<Value, String> {
    run_native_data(app, "list-burst-effects", serde_json::json!({})).await
}

#[tauri::command]
pub(crate) async fn apply_skill_buffs(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "apply-skill-buffs", payload).await
}

#[tauri::command]
pub(crate) async fn skill_trigger_info(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "skill-trigger-info", payload).await
}

#[tauri::command]
pub(crate) async fn save_preset(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "save-preset", payload).await
}

#[tauri::command]
pub(crate) async fn manage_preset(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "manage-preset", payload).await
}

#[tauri::command]
pub(crate) async fn import_team_code(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "import-team-code", payload).await
}

#[tauri::command]
pub(crate) async fn save_picker_config(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_data(app, "save-picker-config", payload).await
}

#[tauri::command]
pub(crate) async fn classify_image_samples(app: tauri::AppHandle, payload: Value) -> Result<Value, String> {
    run_native_inference(app, payload, true).await
}

#[tauri::command]
pub(crate) async fn recognize_images(app: tauri::AppHandle, images: Value) -> Result<Value, String> {
    run_native_inference(app, images, false).await
}

#[tauri::command]
pub(crate) async fn save_ocr_debug_images(app: tauri::AppHandle, category: String, images: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let image_items = images.as_array().ok_or_else(|| "OCR debug images must be a list".to_string())?;
        let safe_category = category.chars()
            .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
            .collect::<String>();
        if safe_category.is_empty() { return Err("OCR debug image category is invalid".to_string()); }
        let directory = app_data_dir(&app).join("ocr-debug-inputs").join(safe_category);
        std::fs::create_dir_all(&directory).map_err(|error| format!("Cannot create OCR debug image directory: {error}"))?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|error| error.to_string())?.as_millis();
        let mut saved = 0usize;
        for (index, image) in image_items.iter().enumerate() {
            let data_url = image.get("imageDataUrl").and_then(Value::as_str).ok_or_else(|| "OCR debug image is missing imageDataUrl".to_string())?;
            let (metadata, encoded) = data_url.split_once(',').ok_or_else(|| "OCR debug image must be a data URL".to_string())?;
            let extension = if metadata.starts_with("data:image/bmp") { "bmp" } else { "png" };
            let key = image.get("key").and_then(Value::as_str).unwrap_or("image").chars()
                .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
                .collect::<String>();
            let name = if key.is_empty() { "image" } else { &key };
            std::fs::write(directory.join(format!("{stamp}-{index}-{name}.{extension}")), decode_base64(encoded)?)
                .map_err(|error| format!("Cannot save OCR debug image: {error}"))?;
            saved += 1;
        }
        Ok(serde_json::json!({ "saved": saved, "directory": directory.to_string_lossy() }))
    }).await.map_err(|error| format!("Saving OCR debug images failed: {error}"))?
}
