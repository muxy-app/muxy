use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::HSTRING;

use crate::AppIdentity;

pub type Value = (String, &'static str, String);

pub fn set_user_values(values: Vec<Value>) -> Result<(), String> {
    for (key, name, value) in values {
        let key = HSTRING::from(key);
        let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes = u32::try_from(data.len() * 2).map_err(|error| error.to_string())?;
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                &HSTRING::from(name),
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                bytes,
            )
        };
        if result != ERROR_SUCCESS {
            return Err(windows::core::Error::from(result.to_hresult()).message());
        }
    }
    Ok(())
}

pub fn register_url_scheme() -> Result<(), String> {
    let identity = crate::identity::installed().ok_or("the application identity is not set")?;
    set_user_values(url_scheme_values(identity)?)
}

pub fn url_scheme_values(identity: &AppIdentity) -> Result<Vec<Value>, String> {
    let executable = identity.executable.clone()?;
    let executable = executable.to_string_lossy();
    let key = format!(r"Software\Classes\{}", identity.url_scheme);
    Ok(vec![
        (key.clone(), "", format!("URL:{}", identity.display_name)),
        (key.clone(), "URL Protocol", String::new()),
        (
            format!(r"{key}\shell\open\command"),
            "",
            format!("\"{executable}\" \"%1\""),
        ),
    ])
}
