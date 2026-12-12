use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{
    VARIANT, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I4, VT_I8, VT_NULL, VT_UI1, VT_UI2, VT_UI4, VT_UI8,
    VariantClear, VariantInit,
};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemContext, IWbemLocator, IWbemServices,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE,
    WbemLocator,
};
use windows::core::{BSTR, PCWSTR};

use super::com::ComGuard;
use super::normalize_guid;

/// WMI namespace that contains the network adapter CIM provider used by
/// `Get-NetAdapter`.
const ADAPTER_NAMESPACE: &str = "ROOT\\StandardCimv2";

/// Properties needed to reconstruct the default `Get-NetAdapter` output.
///
/// `Hidden = FALSE` mirrors the default behavior of `Get-NetAdapter`: hidden
/// interfaces (WAN Miniports, loopback, filter interfaces, etc.) are not part
/// of the regular adapter list.
const ADAPTER_QUERY: &str = concat!(
    "SELECT Name, InterfaceDescription, InterfaceOperationalStatus, ",
    "InterfaceAdminStatus, InterfaceGuid, Hidden FROM MSFT_NetAdapter WHERE Hidden = FALSE"
);

/// `RPC_C_AUTHN_WINNT`; the `windows` crate version used by the project does
/// not expose this constant.
const RPC_C_AUTHN_WINNT: u32 = 10;
/// `RPC_C_AUTHZ_NONE`.
const RPC_C_AUTHZ_NONE: u32 = 0;

#[derive(Debug, Clone)]
pub struct NetworkAdapter {
    pub name: String,
    pub description: String,
    pub status: AdapterStatus,
    pub guid: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AdapterStatus {
    Up,
    Disconnected,
    Disabled,
    NotPresent,
    Testing,
    Dormant,
    LowerLayerDown,
    Unknown,
}

impl AdapterStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Up => "Up",
            Self::Disconnected => "Disconnected",
            Self::Disabled => "Disabled",
            Self::NotPresent => "Not Present",
            Self::Testing => "Testing",
            Self::Dormant => "Dormant",
            Self::LowerLayerDown => "Lower Layer Down",
            Self::Unknown => "Unknown",
        }
    }

    fn from_oper_status(oper_status: u32, admin_status: Option<u32>) -> Self {
        match oper_status {
            1 => Self::Up,
            // `Get-NetAdapter` reports a disabled adapter separately from a
            // simply disconnected one.
            2 if admin_status == Some(2) => Self::Disabled,
            2 => Self::Disconnected,
            3 => Self::Testing,
            4 => Self::Unknown,
            5 => Self::Dormant,
            6 => Self::NotPresent,
            7 => Self::LowerLayerDown,
            _ => Self::Unknown,
        }
    }
}

/// Returns the adapters shown by `Get-NetAdapter` (without `-IncludeHidden`).
///
/// The data is read directly from the `MSFT_NetAdapter` CIM class through the
/// native WMI COM API. No child PowerShell process is started.
pub fn list_adapters() -> Result<Vec<NetworkAdapter>, String> {
    let com = ComGuard::initialize()?;

    let adapters = (|| {
        let locator: IWbemLocator =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }
                .map_err(|error| format!("CoCreateInstance(IWbemLocator) failed: {error}"))?;

        let namespace = BSTR::from(ADAPTER_NAMESPACE);
        let empty = BSTR::new();

        let services: IWbemServices = unsafe {
            locator.ConnectServer(
                &namespace,
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None::<&IWbemContext>,
            )
        }
        .map_err(|error| format!("WMI ConnectServer({ADAPTER_NAMESPACE}) failed: {error}"))?;

        unsafe {
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
        }
        .map_err(|error| format!("CoSetProxyBlanket failed: {error}"))?;

        let query_language = BSTR::from("WQL");
        let query = BSTR::from(ADAPTER_QUERY);
        let flags =
            WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_RETURN_IMMEDIATELY.0 | WBEM_FLAG_FORWARD_ONLY.0);

        let enumerator: IEnumWbemClassObject =
            unsafe { services.ExecQuery(&query_language, &query, flags, None::<&IWbemContext>) }
                .map_err(|error| format!("WMI ExecQuery(MSFT_NetAdapter) failed: {error}"))?;

        let mut adapters = Vec::new();

        loop {
            let mut objects: [Option<IWbemClassObject>; 16] = std::array::from_fn(|_| None);
            let mut returned = 0u32;

            let result = unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) };

            if result.is_err() {
                return Err(format!("WMI IEnumWbemClassObject::Next failed: {result}"));
            }

            if returned == 0 {
                break;
            }

            for slot in objects.iter_mut().take(returned as usize) {
                if let Some(object) = slot.take()
                    && let Some(adapter) = convert_adapter(&object)
                {
                    adapters.push(adapter);
                }
            }
        }

        Ok(adapters)
    })();

    drop(com);

    adapters
}

fn convert_adapter(object: &IWbemClassObject) -> Option<NetworkAdapter> {
    // The WQL query already excludes hidden adapters; this is a defensive
    // check in case the provider returns an unexpected instance.
    if get_bool(object, "Hidden") == Some(true) {
        return None;
    }

    let description = get_string(object, "InterfaceDescription").unwrap_or_default();

    // `Get-NetAdapter`'s `Name` is the interface alias (`InterfaceAlias`).
    let name = get_string(object, "Name")
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| description.clone());

    let oper_status = get_u64(object, "InterfaceOperationalStatus").unwrap_or(0) as u32;
    let admin_status = get_u64(object, "InterfaceAdminStatus").map(|value| value as u32);
    let status = AdapterStatus::from_oper_status(oper_status, admin_status);

    let guid = get_string(object, "InterfaceGuid")
        .map(|guid| normalize_guid(&guid))
        .unwrap_or_default();

    Some(NetworkAdapter {
        name,
        description,
        status,
        guid,
    })
}

/// Owned `VARIANT` that clears itself on drop, releasing strings and arrays
/// allocated by WMI.
struct OwnedVariant(VARIANT);

impl Drop for OwnedVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

fn get_property(object: &IWbemClassObject, name: &str) -> Option<OwnedVariant> {
    let mut wide_name: Vec<u16> = name.encode_utf16().collect();
    wide_name.push(0);

    let mut value = unsafe { VariantInit() };

    let result = unsafe { object.Get(PCWSTR(wide_name.as_ptr()), 0, &mut value, None, None) };

    if result.is_ok() {
        Some(OwnedVariant(value))
    } else {
        unsafe {
            let _ = VariantClear(&mut value);
        }
        None
    }
}

fn get_string(object: &IWbemClassObject, name: &str) -> Option<String> {
    let value = get_property(object, name)?;
    variant_to_string(&value.0)
}

fn get_u64(object: &IWbemClassObject, name: &str) -> Option<u64> {
    let value = get_property(object, name)?;
    variant_to_u64(&value.0)
}

fn get_bool(object: &IWbemClassObject, name: &str) -> Option<bool> {
    let value = get_property(object, name)?;

    unsafe {
        let variant = &value.0.Anonymous.Anonymous;

        match variant.vt {
            VT_BOOL => Some(variant.Anonymous.boolVal == VARIANT_TRUE),
            VT_BSTR => {
                let text = bstr_to_string(&variant.Anonymous.bstrVal)?;

                match text.trim().to_ascii_lowercase().as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn variant_to_string(variant: &VARIANT) -> Option<String> {
    unsafe {
        let value = &variant.Anonymous.Anonymous;

        match value.vt {
            VT_BSTR => bstr_to_string(&value.Anonymous.bstrVal),
            VT_NULL | VT_EMPTY => None,
            _ => None,
        }
    }
}

fn variant_to_u64(variant: &VARIANT) -> Option<u64> {
    unsafe {
        let value = &variant.Anonymous.Anonymous;

        match value.vt {
            VT_UI1 => Some(value.Anonymous.bVal as u64),
            VT_UI2 => Some(value.Anonymous.uiVal as u64),
            VT_UI4 => Some(value.Anonymous.ulVal as u64),
            VT_I4 => u64::try_from(value.Anonymous.lVal).ok(),
            VT_UI8 => Some(value.Anonymous.ullVal),
            VT_I8 => u64::try_from(value.Anonymous.llVal).ok(),
            VT_BSTR => bstr_to_string(&value.Anonymous.bstrVal)?
                .trim()
                .parse()
                .ok(),
            _ => None,
        }
    }
}

fn bstr_to_string(bstr: &windows::core::BSTR) -> Option<String> {
    if bstr.is_empty() {
        None
    } else {
        Some(String::from_utf16_lossy(bstr))
    }
}
